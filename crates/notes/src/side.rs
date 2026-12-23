//! Side notes. F4.2 builds on this.

use rusqlite::params;

use crate::{NotesError, Store};

/// One typed note.
#[derive(Debug, Clone, PartialEq)]
pub struct SideNote {
    pub id: String,
    pub page: u32,
    pub body: String,
}

impl Store {
    /// Adds a note to a document, or replaces the one of the same id.
    pub fn keep_note(&self, doc: &str, note: &SideNote) -> Result<(), NotesError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO notes (doc_hash, id, page, body) VALUES (?1, ?2, ?3, ?4)",
            params![doc, note.id, note.page, note.body],
        )?;
        Ok(())
    }

    /// A document's notes, by page.
    pub fn notes(&self, doc: &str) -> Result<Vec<SideNote>, NotesError> {
        let mut statement = self
            .conn
            .prepare("SELECT id, page, body FROM notes WHERE doc_hash = ?1 ORDER BY page, rowid")?;
        let rows = statement.query_map([doc], |row| {
            Ok(SideNote {
                id: row.get(0)?,
                page: row.get(1)?,
                body: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}
