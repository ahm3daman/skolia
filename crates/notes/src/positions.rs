//! Where each document was left: page, zoom, turned pages, and the files opened before.

use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension};

use crate::{NotesError, Store};

/// Where a document was left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub page: u32,
    /// The viewer's zoom, encoded by the caller.
    pub zoom: f64,
}

impl Store {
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
}
