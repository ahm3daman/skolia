//! Which side notes are listed, kept per document.

use rusqlite::{params, OptionalExtension};

use crate::side::{color_from, color_number};
use crate::{NotesError, SideNote, Store};

/// What a note must have to be listed: every part that is set.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NoteFilter {
    pub color: Option<[u8; 3]>,
    /// Empty for any.
    pub tag: String,
    /// Counted from 0, as in [`SideNote`].
    pub page: Option<u32>,
}

impl NoteFilter {
    pub fn matches(&self, note: &SideNote) -> bool {
        let wanted = self.tag.to_lowercase();
        self.color.is_none_or(|c| note.color == Some(c))
            && self.page.is_none_or(|p| note.page == p)
            && (wanted.is_empty() || note.tags().any(|t| t.to_lowercase() == wanted))
    }
}

impl Store {
    pub fn note_filter(&self, doc: &str) -> Result<NoteFilter, NotesError> {
        let filter = self
            .conn
            .query_row(
                "SELECT color, tag, page FROM note_filters WHERE doc_hash = ?1",
                [doc],
                |row| {
                    Ok(NoteFilter {
                        color: row.get::<_, Option<u32>>(0)?.map(color_from),
                        tag: row.get(1)?,
                        page: row.get(2)?,
                    })
                },
            )
            .optional()?;
        Ok(filter.unwrap_or_default())
    }

    pub fn set_note_filter(&self, doc: &str, filter: &NoteFilter) -> Result<(), NotesError> {
        if *filter == NoteFilter::default() {
            self.conn
                .execute("DELETE FROM note_filters WHERE doc_hash = ?1", [doc])?;
            return Ok(());
        }
        self.conn.execute(
            "INSERT OR REPLACE INTO note_filters (doc_hash, color, tag, page)
             VALUES (?1, ?2, ?3, ?4)",
            params![doc, filter.color.map(color_number), filter.tag, filter.page],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 3] = [200, 10, 20];
    const BLUE: [u8; 3] = [1, 2, 255];

    fn note(color: Option<[u8; 3]>, tags: &str, page: u32) -> SideNote {
        SideNote {
            id: "1".into(),
            page,
            rect: None,
            quote: String::new(),
            body: "words".into(),
            color,
            tags: tags.into(),
        }
    }

    fn filter(color: Option<[u8; 3]>, tag: &str, page: Option<u32>) -> NoteFilter {
        NoteFilter {
            color,
            tag: tag.into(),
            page,
        }
    }

    #[test]
    fn colour_tag_and_page_each_narrow_the_list_and_combine() {
        let notes = [
            note(Some(RED), "Proof, idea", 0),
            note(Some(BLUE), "proof", 2),
            note(None, "", 2),
            note(Some(RED), "Énoncé", 2),
        ];
        let listed = |f: NoteFilter| -> Vec<usize> {
            (0..notes.len()).filter(|i| f.matches(&notes[*i])).collect()
        };
        assert_eq!(listed(NoteFilter::default()), [0, 1, 2, 3]);
        assert_eq!(listed(filter(Some(RED), "", None)), [0, 3]);
        assert_eq!(listed(filter(None, "PROOF", None)), [0, 1]);
        assert_eq!(listed(filter(None, "énoncé", None)), [3]);
        assert_eq!(listed(filter(None, "pro", None)), [0usize; 0]);
        assert_eq!(listed(filter(None, "", Some(2))), [1, 2, 3]);
        assert_eq!(listed(filter(Some(RED), "", Some(2))), [3]);
        assert_eq!(listed(filter(Some(BLUE), "proof", Some(2))), [1]);
        assert_eq!(listed(filter(Some(BLUE), "idea", Some(2))), [0usize; 0]);
    }

    #[test]
    fn each_file_keeps_its_own_filter_and_it_follows_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("test.db");
        let store = Store::open(&db).unwrap();
        let one = filter(Some(RED), "proof", Some(3));
        let two = filter(None, "idea", None);
        store.set_note_filter("a", &one).unwrap();
        store.set_note_filter("b", &two).unwrap();
        drop(store);

        let store = Store::open(&db).unwrap();
        assert_eq!(store.note_filter("a").unwrap(), one);
        assert_eq!(store.note_filter("b").unwrap(), two);
        assert_eq!(store.note_filter("c").unwrap(), NoteFilter::default());

        // Moved when no file has the old content any more.
        store
            .carry("a", "new", &dir.path().join("a.pdf"), &[])
            .unwrap();
        assert_eq!(store.note_filter("new").unwrap(), one);
        assert_eq!(store.note_filter("a").unwrap(), NoteFilter::default());

        // Copied while another file still has it.
        let copy = dir.path().join("copy.pdf");
        std::fs::write(&copy, "same").unwrap();
        let old = crate::doc_key(&copy).unwrap();
        store.see(&old, &copy).unwrap();
        store.set_note_filter(&old, &two).unwrap();
        store
            .carry(&old, "saved", &dir.path().join("b.pdf"), &[])
            .unwrap();
        assert_eq!(store.note_filter("saved").unwrap(), two);
        assert_eq!(store.note_filter(&old).unwrap(), two);

        store
            .set_note_filter("saved", &NoteFilter::default())
            .unwrap();
        assert_eq!(store.note_filter("saved").unwrap(), NoteFilter::default());
    }
}
