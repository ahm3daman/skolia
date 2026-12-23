//! Lettered marks: places in a document to jump back to.

use rusqlite::params;

use crate::{NotesError, Store};

/// A letter and the place it stands for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaceMark {
    pub letter: char,
    pub page: u32,
    /// In the engine's page points.
    pub at: (f32, f32),
}

impl Store {
    /// Sets a mark, moving it if the document has one of that letter.
    pub fn set_mark(&self, doc: &str, mark: PlaceMark) -> Result<(), NotesError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO marks (doc_hash, letter, page, x, y)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                doc,
                mark.letter.to_string(),
                mark.page,
                mark.at.0,
                mark.at.1
            ],
        )?;
        Ok(())
    }

    /// A document's marks, by letter.
    pub fn marks(&self, doc: &str) -> Result<Vec<PlaceMark>, NotesError> {
        let mut statement = self
            .conn
            .prepare("SELECT letter, page, x, y FROM marks WHERE doc_hash = ?1 ORDER BY letter")?;
        let rows = statement.query_map([doc], |row| {
            Ok(PlaceMark {
                letter: row.get::<_, String>(0)?.chars().next().unwrap_or_default(),
                page: row.get(1)?,
                at: (row.get(2)?, row.get(3)?),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_survives_reopening_and_setting_it_again_moves_it() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("test.db");
        let store = Store::open(&db).unwrap();
        let mark = |letter, page| PlaceMark {
            letter,
            page,
            at: (10.5, 700.25),
        };
        store.set_mark("a", mark('B', 1)).unwrap();
        store.set_mark("a", mark('A', 2)).unwrap();
        store.set_mark("a", mark('B', 3)).unwrap();
        store.set_mark("other", mark('A', 9)).unwrap();
        drop(store);
        let store = Store::open(&db).unwrap();
        assert_eq!(store.marks("a").unwrap(), [mark('A', 2), mark('B', 3)]);
    }
}
