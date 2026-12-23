//! Pictures cut from a document's pages into its notebook (ADR-0016).

use rusqlite::params;

use crate::{NotesError, Store};

/// One picture and the place it was cut from.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub id: String,
    /// The notebook page it is on, counting from 0.
    pub page: u32,
    /// Its top left corner and size, in notebook page points.
    pub at: (f32, f32),
    pub size: (f32, f32),
    /// The document page it shows, and the box on it: `(left, bottom, right, top)` in the
    /// engine's page points.
    pub source_page: u32,
    pub source: (f32, f32, f32, f32),
    pub png: Vec<u8>,
}

impl Store {
    /// Adds a picture to a document's notebook.
    pub fn keep_clip(&self, doc: &str, clip: &Clip) -> Result<(), NotesError> {
        let (left, bottom, right, top) = clip.source;
        self.conn.execute(
            r#"INSERT OR REPLACE INTO clips
                 (doc_hash, id, page, x, y, width, height, source_page,
                  "left", bottom, "right", top, png)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"#,
            params![
                doc,
                clip.id,
                clip.page,
                clip.at.0,
                clip.at.1,
                clip.size.0,
                clip.size.1,
                clip.source_page,
                left,
                bottom,
                right,
                top,
                clip.png
            ],
        )?;
        Ok(())
    }

    pub fn move_clip(
        &self,
        doc: &str,
        id: &str,
        page: u32,
        (x, y): (f32, f32),
    ) -> Result<(), NotesError> {
        self.conn.execute(
            "UPDATE clips SET page = ?3, x = ?4, y = ?5 WHERE doc_hash = ?1 AND id = ?2",
            params![doc, id, page, x, y],
        )?;
        Ok(())
    }

    pub fn delete_clip(&self, doc: &str, id: &str) -> Result<(), NotesError> {
        self.conn.execute(
            "DELETE FROM clips WHERE doc_hash = ?1 AND id = ?2",
            [doc, id],
        )?;
        Ok(())
    }

    /// A document's pictures in the order made.
    pub fn clips(&self, doc: &str) -> Result<Vec<Clip>, NotesError> {
        let mut statement = self.conn.prepare(
            r#"SELECT id, page, x, y, width, height, source_page, "left", bottom, "right", top, png
               FROM clips WHERE doc_hash = ?1 ORDER BY rowid"#,
        )?;
        let rows = statement.query_map([doc], |row| {
            Ok(Clip {
                id: row.get(0)?,
                page: row.get(1)?,
                at: (row.get(2)?, row.get(3)?),
                size: (row.get(4)?, row.get(5)?),
                source_page: row.get(6)?,
                source: (row.get(7)?, row.get(8)?, row.get(9)?, row.get(10)?),
                png: row.get(11)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(id: &str) -> Clip {
        Clip {
            id: id.into(),
            page: 1,
            at: (20.0, 30.5),
            size: (100.0, 40.0),
            source_page: 3,
            source: (10.0, 200.0, 110.0, 240.0),
            png: vec![1, 2, 3],
        }
    }

    #[test]
    fn a_picture_survives_reopening_moves_and_goes() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("test.db");
        let store = Store::open(&db).unwrap();
        store.keep_clip("a", &clip("1")).unwrap();
        store.keep_clip("a", &clip("2")).unwrap();
        store.move_clip("a", "1", 2, (5.0, 6.0)).unwrap();
        drop(store);

        let store = Store::open(&db).unwrap();
        let moved = Clip {
            page: 2,
            at: (5.0, 6.0),
            ..clip("1")
        };
        assert_eq!(store.clips("a").unwrap(), [moved, clip("2")]);
        store.delete_clip("a", "1").unwrap();
        assert_eq!(store.clips("a").unwrap(), [clip("2")]);
        assert!(store.clips("b").unwrap().is_empty());
    }

    #[test]
    fn pictures_follow_a_save_and_an_unchanged_copy_keeps_its_own() {
        for copied in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open(&dir.path().join("test.db")).unwrap();
            let (path, copy) = (dir.path().join("a.pdf"), dir.path().join("copy.pdf"));
            std::fs::write(&path, "one").unwrap();
            let old = store.open_document(&path).unwrap().key;
            if copied {
                std::fs::copy(&path, &copy).unwrap();
                store.open_document(&copy).unwrap();
            }
            store.keep_clip(&old, &clip("1")).unwrap();
            std::fs::write(&path, "one, saved").unwrap();
            let new = crate::doc_key(&path).unwrap();
            store.carry(&old, &new, &path, &[]).unwrap();

            assert_eq!(store.clips(&new).unwrap(), [clip("1")]);
            assert_eq!(store.clips(&old).unwrap().len(), usize::from(copied));
        }
    }
}
