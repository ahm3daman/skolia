//! SQLite storage for reading state, keyed by document content hash. Never reads PDF structure,
//! only raw bytes to identify a file.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use sha2::{Digest, Sha256};

mod ink;

pub use crate::ink::{Status, StoredStroke};

/// Why the database could not be opened, read or written.
#[derive(Debug, thiserror::Error)]
pub enum NotesError {
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("file error: {0}")]
    Io(#[from] io::Error),
}

/// Applied in order; `PRAGMA user_version` counts how many have run.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_positions.sql"),
    include_str!("../migrations/0002_paths.sql"),
    include_str!("../migrations/0003_rotations.sql"),
    include_str!("../migrations/0004_palette.sql"),
    include_str!("../migrations/0005_ink.sql"),
];

/// A highlight colour under the name the reader gave it.
#[derive(Debug, Clone, PartialEq)]
pub struct PaletteColor {
    pub name: String,
    pub rgb: [u8; 3],
}

/// How much of each end of a file goes into its key.
const KEY_CHUNK: u64 = 1024 * 1024;

/// Where a document was left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub page: u32,
    /// The viewer's zoom, encoded by the caller.
    pub zoom: f64,
}

/// The open database.
pub struct Store {
    conn: Connection,
}

/// `%APPDATA%/Skolia/skolia.db`, or `None` if Windows gives no app data folder.
pub fn default_db_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("Skolia").join("skolia.db"))
}

/// A document's identity across renames and moves: SHA-256 of its size and first and last MB.
pub fn doc_key(path: &Path) -> io::Result<String> {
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

    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

impl Store {
    /// Opens (creating if needed) the database at `path` and brings its schema up to date.
    pub fn open(path: &Path) -> Result<Self, NotesError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut conn = Connection::open(path)?;
        // storage.md: WAL mode, so a write no longer blocks readers or waits on a full sync.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // Immediate, so two instances starting at once cannot both run a migration.
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let done: i64 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        for (sql, version) in MIGRATIONS.iter().zip(1i64..).skip(done.max(0) as usize) {
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", version)?;
        }
        tx.commit()?;
        Ok(Self { conn })
    }

    /// Where the document with this key was left, if it has been opened before.
    pub fn position(&self, key: &str) -> Result<Option<Position>, NotesError> {
        Ok(self
            .conn
            .query_row(
                "SELECT page, zoom FROM positions WHERE doc_hash = ?1",
                [key],
                |row| {
                    Ok(Position {
                        page: row.get(0)?,
                        zoom: row.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    /// Records where a document is and where its file was last seen.
    pub fn save(&self, key: &str, path: &Path, position: Position) -> Result<(), NotesError> {
        // shortcut: a path that is not valid Unicode is stored lossily and drops out of quick
        // open; store the raw OS string if one ever turns up.
        self.conn.execute(
            "INSERT INTO positions (doc_hash, page, zoom, path, updated_at)
             VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%d %H:%M:%f', 'now'))
             ON CONFLICT (doc_hash) DO UPDATE SET
               page = excluded.page, zoom = excluded.zoom,
               path = excluded.path, updated_at = excluded.updated_at",
            params![key, position.page, position.zoom, path.to_string_lossy()],
        )?;
        Ok(())
    }

    /// The pages of a document the reader has turned, as `(page, quarter turns clockwise)`.
    pub fn rotations(&self, key: &str) -> Result<Vec<(u32, u8)>, NotesError> {
        let mut statement = self.conn.prepare(
            "SELECT page, quarter_turns FROM rotations WHERE doc_hash = ?1 ORDER BY page",
        )?;
        let rows = statement.query_map([key], |row| Ok((row.get(0)?, row.get::<_, i64>(1)?)))?;
        let mut rotations = Vec::new();
        for row in rows {
            let (page, turns) = row?;
            // Whatever is in the file, callers only ever see 1, 2 or 3.
            let turns = turns.rem_euclid(4) as u8;
            if turns != 0 {
                rotations.push((page, turns));
            }
        }
        Ok(rotations)
    }

    /// Records how far one page is turned; zero forgets it.
    pub fn set_rotation(&self, key: &str, page: u32, quarter_turns: u8) -> Result<(), NotesError> {
        if quarter_turns == 0 {
            self.conn.execute(
                "DELETE FROM rotations WHERE doc_hash = ?1 AND page = ?2",
                params![key, page],
            )?;
        } else {
            self.conn.execute(
                "INSERT OR REPLACE INTO rotations (doc_hash, page, quarter_turns)
                 VALUES (?1, ?2, ?3)",
                params![key, page, quarter_turns],
            )?;
        }
        Ok(())
    }

    /// Moves a document's position, rotations and ink to the key its changed content has.
    pub fn rekey(&self, old: &str, new: &str) -> Result<(), NotesError> {
        if old == new {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM positions WHERE doc_hash = ?1", [new])?;
        tx.execute("DELETE FROM rotations WHERE doc_hash = ?1", [new])?;
        let moved = params![old, new];
        tx.execute(
            "UPDATE positions SET doc_hash = ?2 WHERE doc_hash = ?1",
            moved,
        )?;
        tx.execute(
            "UPDATE rotations SET doc_hash = ?2 WHERE doc_hash = ?1",
            moved,
        )?;
        // Added to whatever the new key has: ink is never thrown away for a key's sake.
        tx.execute("UPDATE ink SET doc_hash = ?2 WHERE doc_hash = ?1", moved)?;
        tx.execute("DELETE FROM moves WHERE old_hash = ?1", [old])?;
        tx.commit()?;
        Ok(())
    }

    /// The highlight colours in key order; empty if the reader never changed them.
    pub fn palette(&self) -> Result<Vec<PaletteColor>, NotesError> {
        let mut statement = self
            .conn
            .prepare("SELECT name, color FROM palette ORDER BY slot")?;
        let rows = statement.query_map([], |row| {
            let color: u32 = row.get(1)?;
            let [_, r, g, b] = color.to_be_bytes();
            Ok(PaletteColor {
                name: row.get(0)?,
                rgb: [r, g, b],
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Replaces the stored highlight colours.
    pub fn set_palette(&self, palette: &[PaletteColor]) -> Result<(), NotesError> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM palette", [])?;
        for (slot, entry) in palette.iter().enumerate() {
            let [r, g, b] = entry.rgb;
            tx.execute(
                "INSERT INTO palette (slot, name, color) VALUES (?1, ?2, ?3)",
                params![slot as i64, entry.name, u32::from_be_bytes([0, r, g, b])],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Every file opened before, most recently used first.
    pub fn recent(&self) -> Result<Vec<PathBuf>, NotesError> {
        let mut statement = self.conn.prepare(
            // Grouped: a file whose content changed has one row per version.
            "SELECT path FROM positions WHERE path IS NOT NULL
             GROUP BY path ORDER BY MAX(updated_at) DESC",
        )?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut paths = Vec::new();
        for row in rows {
            paths.push(PathBuf::from(row?));
        }
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(page: u32, zoom: f64) -> Position {
        Position { page, zoom }
    }

    #[test]
    fn a_position_survives_reopening_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sub").join("test.db");
        let store = Store::open(&db).unwrap();
        let mode: String = store
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        assert_eq!(store.position("a").unwrap(), None);
        store.save("a", Path::new("a.pdf"), at(3, 1.5)).unwrap();
        store.save("a", Path::new("a.pdf"), at(7, 0.0)).unwrap();
        drop(store);
        let store = Store::open(&db).unwrap();
        assert_eq!(store.position("a").unwrap(), Some(at(7, 0.0)));
    }

    #[test]
    fn recent_lists_each_document_once_newest_first_at_its_last_path() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.db")).unwrap();
        let pause = || std::thread::sleep(std::time::Duration::from_millis(5));
        store.save("a", Path::new("a.pdf"), at(0, 0.0)).unwrap();
        pause();
        store.save("b", Path::new("b.pdf"), at(0, 0.0)).unwrap();
        pause();
        store.save("a", Path::new("moved.pdf"), at(0, 0.0)).unwrap();
        pause();
        store.save("c", Path::new("moved.pdf"), at(0, 0.0)).unwrap();
        assert_eq!(
            store.recent().unwrap(),
            [PathBuf::from("moved.pdf"), PathBuf::from("b.pdf")]
        );
    }

    #[test]
    fn page_rotations_are_kept_per_document_and_zero_forgets() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.db")).unwrap();
        store.set_rotation("a", 4, 1).unwrap();
        store.set_rotation("a", 2, 3).unwrap();
        store.set_rotation("a", 4, 2).unwrap();
        store.set_rotation("b", 0, 1).unwrap();
        assert_eq!(store.rotations("a").unwrap(), [(2, 3), (4, 2)]);
        store.set_rotation("a", 2, 0).unwrap();
        assert_eq!(store.rotations("a").unwrap(), [(4, 2)]);
        store
            .conn
            .execute_batch("INSERT INTO rotations VALUES ('c', 1, 255), ('c', 2, -4)")
            .unwrap();
        assert_eq!(store.rotations("c").unwrap(), [(1, 3)]);
    }

    #[test]
    fn a_new_key_takes_over_the_position_and_rotations() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.db")).unwrap();
        store.save("old", Path::new("a.pdf"), at(3, 1.5)).unwrap();
        store.set_rotation("old", 2, 1).unwrap();
        // Left over from a time the file had this content before.
        store.save("new", Path::new("a.pdf"), at(9, 0.0)).unwrap();
        store.set_rotation("new", 7, 2).unwrap();
        store.rekey("old", "new").unwrap();
        assert_eq!(store.position("new").unwrap(), Some(at(3, 1.5)));
        assert_eq!(store.rotations("new").unwrap(), [(2, 1)]);
        assert_eq!(store.position("old").unwrap(), None);
        assert_eq!(store.rotations("old").unwrap(), []);
        store.rekey("new", "new").unwrap();
        assert_eq!(store.position("new").unwrap(), Some(at(3, 1.5)));
    }

    #[test]
    fn the_palette_is_kept_in_key_order() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.db")).unwrap();
        assert_eq!(store.palette().unwrap(), []);
        let color = |name: &str, rgb| PaletteColor {
            name: name.into(),
            rgb,
        };
        let palette = [color("Doubt", [255, 178, 188]), color("é", [0, 1, 2])];
        store.set_palette(&palette).unwrap();
        assert_eq!(store.palette().unwrap(), palette);
        store.set_palette(&palette[1..]).unwrap();
        assert_eq!(store.palette().unwrap(), palette[1..]);
    }

    #[test]
    fn the_key_follows_content_not_name() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            doc_key(&path).unwrap()
        };
        let mut big = vec![0u8; 3 * KEY_CHUNK as usize];
        let original = write("a.pdf", &big);
        assert_eq!(write("renamed.pdf", &big), original);
        *big.last_mut().unwrap() = 1;
        assert_ne!(write("tail_edit.pdf", &big), original);
    }
}
