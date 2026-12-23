//! The documents open now: the key each has, and which of the ink waiting under a key is whose.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use engine::DocHandle;
use ink::NOTEBOOK;
use notes::{Status, StoredStroke};

use crate::ink_state::Note;

struct OpenDoc {
    path: PathBuf,
    /// Changed by every save of the file.
    key: String,
    /// The page strokes last drawn on or erased from this document, and no other.
    strokes: HashSet<String>,
}

/// Every document opened and not yet closed. Two identical files have the same key until one is
/// saved, so a key alone does not say which file a stroke is to be written into.
#[derive(Default)]
pub(super) struct OpenDocs(HashMap<DocHandle, OpenDoc>);

/// The same for every way of writing the path of one file.
fn one_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}

impl OpenDocs {
    pub fn key(&self, doc: DocHandle) -> Option<&str> {
        self.0.get(&doc).map(|open| open.key.as_str())
    }

    /// Takes up a document just opened, whose `ink` came from the database.
    pub fn insert(&mut self, doc: DocHandle, path: &Path, key: String, ink: &[StoredStroke]) {
        let waiting = ink.iter().filter(|s| s.status != Status::Saved);
        let open = OpenDoc {
            path: one_path(path),
            key,
            strokes: waiting.map(|s| s.id.clone()).collect(),
        };
        self.0.insert(doc, open);
    }

    pub fn set_key(&mut self, doc: DocHandle, key: String) {
        if let Some(open) = self.0.get_mut(&doc) {
            open.key = key;
        }
    }

    pub fn remove(&mut self, doc: DocHandle) {
        self.0.remove(&doc);
    }

    /// The handles the file at `path` is open under.
    pub fn at(&self, path: &Path) -> Vec<DocHandle> {
        let path = one_path(path);
        let open = self.0.iter().filter(|(_, open)| open.path == path);
        open.map(|(doc, _)| *doc).collect()
    }

    /// Records that the strokes in `notes` are `doc`'s to write into its file.
    pub fn claim(&mut self, doc: DocHandle, notes: &[Note]) {
        for note in notes {
            let id = match note {
                Note::Drew { page, id, .. } if *page < NOTEBOOK => id,
                Note::Erased { id, in_file: true } => id,
                _ => continue,
            };
            for (other, open) in &mut self.0 {
                if *other == doc {
                    open.strokes.insert(id.clone());
                } else {
                    open.strokes.remove(id);
                }
            }
        }
    }

    /// The strokes under `key` that belong to files other than the one at `path`.
    pub fn others(&self, key: &str, path: &Path) -> Vec<&str> {
        let path = one_path(path);
        let twins = self.0.values();
        let twins = twins.filter(|open| open.key == key && open.path != path);
        let strokes = twins.flat_map(|open| &open.strokes);
        strokes.map(String::as_str).collect()
    }

    /// Leaves of `ink`, read for the file at `path`, what is that file's own: a stroke only
    /// drawn on a twin is not in it, and one only erased from a twin still is.
    pub fn own(&self, key: &str, path: &Path, ink: &mut Vec<StoredStroke>) {
        let others = self.others(key, path);
        ink.retain_mut(|stroke| {
            if others.contains(&stroke.id.as_str()) {
                if stroke.status == Status::New {
                    return false;
                }
                stroke.status = Status::Saved;
            }
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke() -> ink::Stroke {
        ink::Stroke {
            brush: ink::Brush::new(ink::Kind::Pen, [0; 3]),
            samples: Vec::new(),
        }
    }

    #[test]
    fn a_stroke_is_the_file_s_it_was_last_drawn_on_or_erased_from() {
        let (a, b) = (Path::new("a.pdf"), Path::new("b.pdf"));
        let mut docs = OpenDocs::default();
        docs.insert(1, a, "k".into(), &[]);
        docs.insert(2, b, "k".into(), &[]);
        let drew = |id: &str, page| Note::Drew {
            page,
            id: id.into(),
            stroke: stroke(),
        };
        docs.claim(1, &[drew("one", 0), drew("notebook", NOTEBOOK)]);
        assert_eq!(docs.others("k", b), ["one"]);
        assert!(docs.others("k", a).is_empty());
        let erased = Note::Erased {
            id: "one".into(),
            in_file: true,
        };
        docs.claim(2, &[erased]);
        assert_eq!(docs.others("k", a), ["one"]);
        assert!(docs.others("k", b).is_empty());
        // Once one is saved they are twins no longer.
        docs.set_key(2, "new".into());
        assert!(docs.others("k", a).is_empty());
    }

    #[test]
    fn a_twin_opened_later_gets_neither_the_ink_nor_the_erasing() {
        let kept = |id: &str, status| StoredStroke {
            id: id.into(),
            page: 0,
            stroke: stroke(),
            status,
        };
        let rows = || {
            vec![
                kept("drawn", Status::New),
                kept("erased", Status::Erased),
                kept("saved", Status::Saved),
            ]
        };
        let mut docs = OpenDocs::default();
        docs.insert(1, Path::new("a.pdf"), "k".into(), &rows());

        let mut twin = rows();
        docs.own("k", Path::new("b.pdf"), &mut twin);
        let twin: Vec<_> = twin.iter().map(|s| (s.id.as_str(), s.status)).collect();
        assert_eq!(twin, [("erased", Status::Saved), ("saved", Status::Saved)]);

        // The same file read again has all of it.
        let mut again = rows();
        docs.own("k", Path::new("a.pdf"), &mut again);
        assert_eq!(again, rows());
    }
}
