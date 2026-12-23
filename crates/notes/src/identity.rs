//! Which document a file is, and keeping what is known of it with it (ADR-0012).

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::{NotesError, Store};

/// How much of each end of a small file goes into its key.
const KEY_CHUNK: u64 = 1024 * 1024;
/// Up to this size the two ends are the whole file.
const ENDS_COVER: u64 = 2 * KEY_CHUNK;

/// What a file is, on opening it.
#[derive(Debug, Clone, PartialEq)]
pub struct Identity {
    pub key: String,
    /// This path held other content before, with notes of its own, and the reader has not yet
    /// said whether they belong to this one. Answer with [`Store::answer`].
    pub changed_from: Option<String>,
}

fn hex(hasher: Sha256) -> String {
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A document's identity across renames and moves: SHA-256 of its size and content.
pub fn doc_key(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    if len <= ENDS_COVER {
        return ends_key(path);
    }
    let mut hasher = Sha256::new();
    hasher.update(len.to_le_bytes());
    let mut chunk = vec![0; KEY_CHUNK as usize];
    loop {
        match file.read(&mut chunk)? {
            0 => return Ok(hex(hasher)),
            read => hasher.update(&chunk[..read]),
        }
    }
}

/// The key from the size and both ends only: every small file's, and what large ones had before.
fn ends_key(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let mut hasher = Sha256::new();
    hasher.update(len.to_le_bytes());

    let mut chunk = Vec::new();
    (&mut file).take(KEY_CHUNK).read_to_end(&mut chunk)?;
    hasher.update(&chunk);

    file.seek(SeekFrom::Start(len.saturating_sub(KEY_CHUNK)))?;
    chunk.clear();
    file.take(KEY_CHUNK).read_to_end(&mut chunk)?;
    hasher.update(&chunk);

    Ok(hex(hasher))
}

/// As stored: full, so that it means the same from any working folder.
fn full_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

impl Store {
    /// Identifies the file at `path`, first finishing whatever was left unfinished for it.
    pub fn open_document(&self, path: &Path) -> Result<Identity, NotesError> {
        let key = doc_key(path)?;
        if std::fs::metadata(path)?.len() > ENDS_COVER {
            // A database from before large files were hashed whole.
            let old = ends_key(path)?;
            self.recover_move(&old, path)?;
            if self.known(&old)? && !self.known(&key)? {
                self.carry(&old, &key, path, &[])?;
            }
        }
        self.recover_move(&key, path)?;

        let before: Option<String> = self
            .conn
            .query_row(
                "SELECT doc_hash FROM files WHERE path = ?1",
                [full_path(path).to_string_lossy()],
                |row| row.get(0),
            )
            .optional()?;
        let stored = full_path(path).to_string_lossy().into_owned();
        if let Some(old) = before {
            // Kept apart from `files`, which a save before the answer would bring up to date.
            if old != key && self.annotated(&old)? && !self.annotated(&key)? {
                self.conn.execute(
                    "INSERT OR REPLACE INTO asks (path, old_hash) VALUES (?1, ?2)",
                    [&stored, &old],
                )?;
            }
        }
        self.see(&key, path)?;
        let asked: Option<String> = self
            .conn
            .query_row(
                "SELECT old_hash FROM asks WHERE path = ?1",
                [&stored],
                |row| row.get(0),
            )
            .optional()?;
        let changed_from = match asked {
            Some(old) if old != key && self.annotated(&old)? => Some(old),
            _ => None,
        };
        Ok(Identity { key, changed_from })
    }

    /// The reader's answer for the changed file at `path`, now `key`: with `from`, it takes what
    /// that key has; without, it does not.
    pub fn answer(&self, key: &str, path: &Path, from: Option<&str>) -> Result<(), NotesError> {
        if let Some(old) = from {
            self.carry(old, key, path, &[])?;
            // The changed file may not hold our ink, so write it all again. Each stroke replaces
            // the one of its name, so none is doubled.
            self.conn.execute(
                "UPDATE ink SET status = 0 WHERE doc_hash = ?1 AND status = 1 AND page < ?2",
                params![key, ink::NOTEBOOK],
            )?;
        }
        self.conn.execute(
            "DELETE FROM asks WHERE path = ?1",
            [full_path(path).to_string_lossy()],
        )?;
        Ok(())
    }

    /// Records that the file at `path` has the content `key`.
    pub fn see(&self, key: &str, path: &Path) -> Result<(), NotesError> {
        let path = full_path(path);
        self.conn.execute(
            "INSERT OR REPLACE INTO files (path, doc_hash) VALUES (?1, ?2)",
            params![path.to_string_lossy(), key],
        )?;
        // A path this file was renamed or moved from, so that what turns up there is not taken
        // for a new version of it. One on a drive that is not there is left.
        for old in self.paths(key)? {
            if !old.is_file() && old.parent().is_some_and(Path::is_dir) {
                self.conn
                    .execute("DELETE FROM files WHERE path = ?1", [old.to_string_lossy()])?;
            }
        }
        Ok(())
    }

    fn paths(&self, key: &str) -> Result<Vec<PathBuf>, NotesError> {
        let mut statement = self
            .conn
            .prepare("SELECT path FROM files WHERE doc_hash = ?1")?;
        let rows = statement.query_map([key], |row| row.get::<_, String>(0))?;
        let mut paths = Vec::new();
        for row in rows {
            paths.push(PathBuf::from(row?));
        }
        Ok(paths)
    }

    /// Whether the reader has put something on the document.
    fn annotated(&self, key: &str) -> Result<bool, NotesError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM ink WHERE doc_hash = ?1 AND status != 2)
                 OR EXISTS (SELECT 1 FROM notes WHERE doc_hash = ?1)
                 OR EXISTS (SELECT 1 FROM rotations WHERE doc_hash = ?1)
                 OR EXISTS (SELECT 1 FROM clips WHERE doc_hash = ?1)
                 OR EXISTS (SELECT 1 FROM marks WHERE doc_hash = ?1)
                 OR EXISTS (SELECT 1 FROM library
                            WHERE doc_hash = ?1 AND (folder != '' OR tags != ''))",
            [key],
            |row| row.get(0),
        )?)
    }

    /// Whether there is anything at all under this key.
    fn known(&self, key: &str) -> Result<bool, NotesError> {
        Ok(self.annotated(key)? || self.position(key)?.is_some())
    }

    /// The file at `path` had content `old` and now has `new`: brings what is known along. It is
    /// copied if another file still has the old content, moved otherwise. The strokes named in
    /// `added`, and any not yet written, were never in the old content and only move.
    pub fn carry(
        &self,
        old: &str,
        new: &str,
        path: &Path,
        added: &[&str],
    ) -> Result<(), NotesError> {
        self.carry_beside_a_twin(old, new, path, added, &[])
    }

    /// [`Self::carry`] while an identical file is open too: `theirs` are the page strokes drawn
    /// on that one or erased from it. What waits to be written of them is for its file alone, so
    /// it stays under `old`.
    pub fn carry_beside_a_twin(
        &self,
        old: &str,
        new: &str,
        path: &Path,
        added: &[&str],
        theirs: &[&str],
    ) -> Result<(), NotesError> {
        if old == new {
            return self.see(new, path);
        }
        let shared = self.still_held(old, new)?;
        let tx = self.conn.unchecked_transaction()?;
        let both = [old, new];
        // Out of the way of all that follows with a status below zero, until the end.
        for id in theirs {
            tx.execute(
                "UPDATE ink SET status = -1 - status
                 WHERE doc_hash = ?1 AND id = ?2 AND status != 1 AND page < ?3",
                params![old, id, ::ink::NOTEBOOK],
            )?;
        }
        // One erased from the twin is still in this file.
        tx.execute(
            "INSERT OR REPLACE INTO ink
               (id, doc_hash, page, kind, color, width, opacity, curve, samples, status)
             SELECT id, ?2, page, kind, color, width, opacity, curve, samples, 1
             FROM ink WHERE doc_hash = ?1 AND status = -3 ORDER BY rowid",
            both,
        )?;
        // What `old` has wins; a page turned only under `new`, before an answer, stays.
        tx.execute(
            "DELETE FROM positions WHERE doc_hash = ?2
               AND EXISTS (SELECT 1 FROM positions WHERE doc_hash = ?1)",
            both,
        )?;
        tx.execute(
            "DELETE FROM rotations WHERE doc_hash = ?2
               AND page IN (SELECT page FROM rotations WHERE doc_hash = ?1)",
            both,
        )?;
        tx.execute(
            "DELETE FROM notebook WHERE doc_hash = ?2
               AND EXISTS (SELECT 1 FROM notebook WHERE doc_hash = ?1)",
            both,
        )?;
        tx.execute(
            "DELETE FROM note_filters WHERE doc_hash = ?2
               AND EXISTS (SELECT 1 FROM note_filters WHERE doc_hash = ?1)",
            both,
        )?;
        // The folder and tags of `old` win; the title stays the one read from the new content.
        tx.execute(
            "INSERT INTO library (doc_hash, title, folder, tags)
             SELECT ?2, title, folder, tags FROM library WHERE doc_hash = ?1
             ON CONFLICT (doc_hash) DO UPDATE SET
               folder = CASE WHEN excluded.folder != '' THEN excluded.folder ELSE folder END,
               tags = CASE WHEN excluded.tags != '' THEN excluded.tags ELSE tags END",
            both,
        )?;
        if shared {
            tx.execute(
                "INSERT INTO note_filters (doc_hash, color, tag, page)
                 SELECT ?2, color, tag, page FROM note_filters WHERE doc_hash = ?1",
                both,
            )?;
            tx.execute(
                "INSERT INTO notebook (doc_hash, paper)
                 SELECT ?2, paper FROM notebook WHERE doc_hash = ?1",
                both,
            )?;
            tx.execute(
                "INSERT INTO positions (doc_hash, page, zoom, path, updated_at)
                 SELECT ?2, page, zoom, path, updated_at FROM positions WHERE doc_hash = ?1",
                both,
            )?;
            tx.execute(
                "INSERT INTO rotations (doc_hash, page, quarter_turns)
                 SELECT ?2, page, quarter_turns FROM rotations WHERE doc_hash = ?1",
                both,
            )?;
            tx.execute(
                r#"INSERT OR REPLACE INTO notes
                   (doc_hash, id, page, body, quote, "left", bottom, "right", top, color, tags)
                 SELECT ?2, id, page, body, quote, "left", bottom, "right", top, color, tags
                 FROM notes WHERE doc_hash = ?1 ORDER BY rowid"#,
                both,
            )?;
            tx.execute(
                r#"INSERT OR REPLACE INTO clips
                   (doc_hash, id, page, x, y, width, height, source_page,
                    "left", bottom, "right", top, png)
                 SELECT ?2, id, page, x, y, width, height, source_page,
                    "left", bottom, "right", top, png
                 FROM clips WHERE doc_hash = ?1 ORDER BY rowid"#,
                both,
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO marks (doc_hash, letter, page, x, y)
                 SELECT ?2, letter, page, x, y FROM marks WHERE doc_hash = ?1",
                both,
            )?;
            // In the order drawn, which is the order they are read back in.
            tx.execute(
                "INSERT OR REPLACE INTO ink
                   (id, doc_hash, page, kind, color, width, opacity, curve, samples, status)
                 SELECT id, ?2, page, kind, color, width, opacity, curve, samples, status
                 FROM ink WHERE doc_hash = ?1 AND status >= 0 ORDER BY rowid",
                both,
            )?;
            // What the unchanged copies are left with is what their file holds, and their
            // notebook, which no file ever does.
            tx.execute(
                "DELETE FROM ink WHERE doc_hash = ?1 AND status = 0 AND page < ?2",
                params![old, ::ink::NOTEBOOK],
            )?;
            for id in added {
                tx.execute("DELETE FROM ink WHERE doc_hash = ?1 AND id = ?2", [old, id])?;
            }
            tx.execute(
                "UPDATE ink SET status = 1 WHERE doc_hash = ?1 AND page < ?2 AND status >= 0",
                params![old, ::ink::NOTEBOOK],
            )?;
        } else {
            for sql in [
                "UPDATE positions SET doc_hash = ?2 WHERE doc_hash = ?1",
                "UPDATE rotations SET doc_hash = ?2 WHERE doc_hash = ?1",
                // Added to whatever the new key has: nothing is thrown away for a key's sake.
                "UPDATE OR REPLACE ink SET doc_hash = ?2 WHERE doc_hash = ?1 AND status >= 0",
                "UPDATE OR REPLACE notes SET doc_hash = ?2 WHERE doc_hash = ?1",
                "UPDATE notebook SET doc_hash = ?2 WHERE doc_hash = ?1",
                "UPDATE OR REPLACE clips SET doc_hash = ?2 WHERE doc_hash = ?1",
                "UPDATE OR REPLACE marks SET doc_hash = ?2 WHERE doc_hash = ?1",
                "UPDATE note_filters SET doc_hash = ?2 WHERE doc_hash = ?1",
            ] {
                tx.execute(sql, both)?;
            }
            tx.execute("DELETE FROM library WHERE doc_hash = ?1", [old])?;
        }
        tx.execute(
            "UPDATE ink SET status = -1 - status WHERE doc_hash = ?1 AND status < 0",
            [old],
        )?;
        tx.execute(
            "DELETE FROM moves WHERE old_hash = ?1 AND new_hash = ?2",
            both,
        )?;
        tx.commit()?;
        self.see(new, path)
    }

    /// Whether another file may still need what is under `old`: one with that content, one that
    /// a save cut short turned into something not yet recovered, or one that cannot be read and
    /// is not known to be gone.
    fn still_held(&self, old: &str, new: &str) -> Result<bool, NotesError> {
        let mut statement = self
            .conn
            .prepare("SELECT new_hash FROM moves WHERE old_hash = ?1 AND new_hash != ?2")?;
        let rows = statement.query_map([old, new], |row| row.get::<_, String>(0))?;
        let pending = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(self.paths(old)?.iter().any(|path| match doc_key(path) {
            Ok(key) => key == old || pending.contains(&key),
            Err(e) => {
                e.kind() != io::ErrorKind::NotFound || !path.parent().is_some_and(Path::is_dir)
            }
        }))
    }
}

#[cfg(test)]
#[path = "identity_tests.rs"]
mod tests;
