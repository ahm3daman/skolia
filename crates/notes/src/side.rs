//! Side notes: typed, tied to a page or to words on it.

use rusqlite::params;

use crate::{NotesError, Store};

/// One typed note.
#[derive(Debug, Clone, PartialEq)]
pub struct SideNote {
    pub id: String,
    pub page: u32,
    /// The box round the words it is about, `(left, bottom, right, top)` in the engine's page
    /// points; `None` for a note on the page.
    pub rect: Option<(f32, f32, f32, f32)>,
    /// Those words.
    pub quote: String,
    pub body: String,
    /// The colour the reader gave it, if any.
    pub color: Option<[u8; 3]>,
    /// As typed, separated by commas.
    pub tags: String,
}

impl SideNote {
    /// The tags one by one.
    pub fn tags(&self) -> impl Iterator<Item = &str> {
        split_tags(&self.tags)
    }
}

/// The tags in a comma-separated list, as typed.
pub fn split_tags(tags: &str) -> impl Iterator<Item = &str> {
    tags.split(',').map(str::trim).filter(|t| !t.is_empty())
}

/// A colour as stored: `0x00RRGGBB`.
pub(crate) fn color_number([r, g, b]: [u8; 3]) -> u32 {
    u32::from_be_bytes([0, r, g, b])
}

pub(crate) fn color_from(number: u32) -> [u8; 3] {
    let [_, r, g, b] = number.to_be_bytes();
    [r, g, b]
}

impl Store {
    /// Adds a note to a document, or replaces the one of the same id where it stands.
    pub fn keep_note(&self, doc: &str, note: &SideNote) -> Result<(), NotesError> {
        let (left, bottom, right, top) = match note.rect {
            Some((l, b, r, t)) => (Some(l), Some(b), Some(r), Some(t)),
            None => (None, None, None, None),
        };
        self.conn.execute(
            r#"INSERT INTO notes
                 (doc_hash, id, page, body, quote, "left", bottom, "right", top, color, tags)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
               ON CONFLICT (doc_hash, id) DO UPDATE SET
                 page = excluded.page, body = excluded.body, quote = excluded.quote,
                 "left" = excluded."left", bottom = excluded.bottom,
                 "right" = excluded."right", top = excluded.top,
                 color = excluded.color, tags = excluded.tags"#,
            params![
                doc,
                note.id,
                note.page,
                note.body,
                note.quote,
                left,
                bottom,
                right,
                top,
                note.color.map(color_number),
                note.tags
            ],
        )?;
        Ok(())
    }

    pub fn delete_note(&self, doc: &str, id: &str) -> Result<(), NotesError> {
        self.conn.execute(
            "DELETE FROM notes WHERE doc_hash = ?1 AND id = ?2",
            [doc, id],
        )?;
        Ok(())
    }

    /// A document's notes by page, and on a page in the order written.
    pub fn notes(&self, doc: &str) -> Result<Vec<SideNote>, NotesError> {
        let mut statement = self.conn.prepare(
            r#"SELECT id, page, body, quote, "left", bottom, "right", top, color, tags FROM notes
               WHERE doc_hash = ?1 ORDER BY page, rowid"#,
        )?;
        let rows = statement.query_map([doc], |row| {
            let sides: [Option<f32>; 4] = [row.get(4)?, row.get(5)?, row.get(6)?, row.get(7)?];
            Ok(SideNote {
                id: row.get(0)?,
                page: row.get(1)?,
                body: row.get(2)?,
                quote: row.get(3)?,
                rect: match sides {
                    [Some(l), Some(b), Some(r), Some(t)] => Some((l, b, r, t)),
                    _ => None,
                },
                color: row.get::<_, Option<u32>>(8)?.map(color_from),
                tags: row.get(9)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, page: u32, body: &str) -> SideNote {
        SideNote {
            id: id.into(),
            page,
            rect: (page > 0).then_some((10.0, 20.5, 30.0, 40.0)),
            quote: "words".into(),
            body: body.into(),
            color: (page > 0).then_some([1, 2, 255]),
            tags: "proof, idea".into(),
        }
    }

    #[test]
    fn a_note_survives_reopening_is_edited_in_place_and_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("test.db");
        let store = Store::open(&db).unwrap();
        store.keep_note("a", &note("2", 1, "second page")).unwrap();
        store.keep_note("a", &note("1", 0, "first")).unwrap();
        store.keep_note("a", &note("3", 1, "also")).unwrap();
        store.keep_note("a", &note("2", 1, "edited")).unwrap();
        store.keep_note("b", &note("1", 0, "other file")).unwrap();
        drop(store);

        let store = Store::open(&db).unwrap();
        let expected = [
            note("1", 0, "first"),
            note("2", 1, "edited"),
            note("3", 1, "also"),
        ];
        assert_eq!(store.notes("a").unwrap(), expected);
        store.delete_note("a", "1").unwrap();
        assert_eq!(store.notes("a").unwrap(), expected[1..]);
        assert_eq!(store.notes("b").unwrap().len(), 1);
    }

    #[test]
    fn a_database_from_before_anchors_keeps_its_notes() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("test.db");
        let conn = rusqlite::Connection::open(&db).unwrap();
        for sql in &crate::MIGRATIONS[..6] {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute_batch(
            "PRAGMA user_version = 6; INSERT INTO notes VALUES ('a', '1', 2, 'old')",
        )
        .unwrap();
        drop(conn);

        let store = Store::open(&db).unwrap();
        let old = SideNote {
            id: "1".into(),
            page: 2,
            rect: None,
            quote: String::new(),
            body: "old".into(),
            color: None,
            tags: String::new(),
        };
        assert_eq!(store.notes("a").unwrap(), [old]);
    }
}
