//! The handwriting notebook's paper. Its strokes are kept with the other ink, on pages numbered
//! from `ink::NOTEBOOK` (ADR-0013).

use rusqlite::{params, OptionalExtension};

use crate::{NotesError, Store};

/// What a document's notebook pages are printed with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Paper {
    #[default]
    Ruled,
    Grid,
    Dotted,
    Blank,
}

impl Paper {
    /// In the order stored.
    pub const ALL: [Paper; 4] = [Paper::Ruled, Paper::Grid, Paper::Dotted, Paper::Blank];
}

impl Store {
    /// The paper chosen for a document's notebook; ruled until one is.
    pub fn paper(&self, doc: &str) -> Result<Paper, NotesError> {
        let stored: Option<i64> = self
            .conn
            .query_row(
                "SELECT paper FROM notebook WHERE doc_hash = ?1",
                [doc],
                |row| row.get(0),
            )
            .optional()?;
        let at = stored.and_then(|at| usize::try_from(at).ok());
        Ok(at
            .and_then(|at| Paper::ALL.get(at).copied())
            .unwrap_or_default())
    }

    pub fn set_paper(&self, doc: &str, paper: Paper) -> Result<(), NotesError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO notebook (doc_hash, paper) VALUES (?1, ?2)",
            params![doc, paper as i64],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ink::{Brush, Kind, Sample, Stroke, NOTEBOOK};

    use super::*;
    use crate::Status;

    fn stroke() -> Stroke {
        let sample = |x, pressure, time| Sample {
            x,
            y: 300.5,
            pressure,
            time,
        };
        Stroke {
            brush: Brush::new(Kind::Pencil, [92, 92, 100]),
            samples: vec![sample(10.0, 0.2, 1.5), sample(11.0, 0.9, 1.6)],
        }
    }

    #[test]
    fn handwriting_and_paper_come_back_after_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("test.db");
        let store = Store::open(&db).unwrap();
        assert_eq!(store.paper("a").unwrap(), Paper::Ruled);
        store.set_paper("a", Paper::Dotted).unwrap();
        store
            .keep_stroke("a", "1", NOTEBOOK + 2, &stroke())
            .unwrap();
        drop(store);

        let store = Store::open(&db).unwrap();
        assert_eq!(store.paper("a").unwrap(), Paper::Dotted);
        assert_eq!(store.paper("b").unwrap(), Paper::Ruled);
        let kept = store.strokes("a").unwrap();
        assert_eq!((kept[0].page, &kept[0].stroke), (NOTEBOOK + 2, &stroke()));
    }

    #[test]
    fn a_save_takes_the_notebook_along_and_leaves_an_unchanged_copy_its_own() {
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
            store.set_paper(&old, Paper::Grid).unwrap();
            store.keep_stroke(&old, "1", NOTEBOOK, &stroke()).unwrap();
            std::fs::write(&path, "one, saved").unwrap();
            let new = crate::doc_key(&path).unwrap();
            store.carry(&old, &new, &path, &[]).unwrap();

            let both: &[&str] = if copied { &[&old, &new] } else { &[&new] };
            for key in both {
                assert_eq!(store.paper(key).unwrap(), Paper::Grid, "{copied}");
                let kept = store.strokes(key).unwrap();
                assert_eq!(kept.len(), 1, "{copied}");
                assert_eq!(kept[0].status, Status::New);
            }
            if !copied {
                assert!(store.strokes(&old).unwrap().is_empty());
                assert_eq!(store.paper(&old).unwrap(), Paper::Ruled);
            }
        }
    }

    #[test]
    fn an_unknown_paper_reads_as_ruled() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(Path::new(&dir.path().join("test.db"))).unwrap();
        store
            .conn
            .execute_batch("INSERT INTO notebook VALUES ('a', -1), ('b', 9)")
            .unwrap();
        assert_eq!(store.paper("a").unwrap(), Paper::Ruled);
        assert_eq!(store.paper("b").unwrap(), Paper::Ruled);
    }
}
