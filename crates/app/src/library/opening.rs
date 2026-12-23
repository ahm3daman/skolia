//! Opening a file: which document it is, what the database keeps of it, and the PDF itself.

use std::path::{Path, PathBuf};

use engine::EngineHandle;
use notes::{NotesError, Store};

use super::open_docs::OpenDocs;
use super::{clips, ink, Opened};

/// Opens the file at `path` and adds it to `docs`.
pub(super) fn open(
    engine: &EngineHandle,
    store: Option<&Store>,
    docs: &mut OpenDocs,
    path: PathBuf,
) -> Opened {
    // Before anything is looked up by the key: this finishes a save cut short.
    let (key, changed_from) = identify(store, &path);
    let known = store.zip(key.as_deref());
    let mut ink = known.map_or_else(Vec::new, |(store, key)| ink::load(store, key));
    if let Some(key) = &key {
        docs.own(key, &path, &mut ink);
    }
    let position = kept(known, "the reading position", Store::position);
    let rotations = kept(known, "the page rotations", Store::rotations);
    let notes = kept(known, "the side notes", |store, key| {
        store.notes(key).map(Some)
    });
    let paper = kept(known, "the paper style", Store::paper);
    let filter = kept(known, "the note filter", Store::note_filter);
    let pictures = known.map_or_else(Vec::new, |(store, key)| clips::load(store, key));
    let marks = kept(known, "the marks", Store::marks);
    let doc = engine.open(path.clone()).map(|(handle, info)| {
        if let Some((store, key)) = known {
            let title = info.title.as_deref().unwrap_or_default();
            if let Err(e) = store.set_title(key, title) {
                eprintln!("could not keep the title: {e}");
            }
        }
        (handle, info.page_sizes, info.outline)
    });
    let twins = docs.at(&path);
    if let (Ok((handle, ..)), Some(key)) = (&doc, &key) {
        docs.insert(*handle, &path, key.clone(), &ink);
    }
    Opened {
        path,
        view: None,
        twins,
        doc,
        key,
        position,
        rotations,
        ink,
        changed_from,
        notes,
        paper,
        filter,
        pictures,
        marks,
    }
}

/// What the database has of `what`, or nothing if it cannot be read.
fn kept<T: Default>(
    known: Option<(&Store, &str)>,
    what: &str,
    read: impl FnOnce(&Store, &str) -> Result<T, NotesError>,
) -> T {
    let Some((store, key)) = known else {
        return T::default();
    };
    read(store, key).unwrap_or_else(|e| {
        eprintln!("could not read {what}: {e}");
        T::default()
    })
}

/// The file's key, and the old key to ask about if another program changed it.
fn identify(store: Option<&Store>, path: &Path) -> (Option<String>, Option<String>) {
    if let Some(store) = store {
        match store.open_document(path) {
            Ok(found) => return (Some(found.key), found.changed_from),
            Err(e) => eprintln!("could not look the file up: {e}"),
        }
    }
    (notes::doc_key(path).ok(), None)
}
