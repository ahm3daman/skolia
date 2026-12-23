//! The worker's side of the ink: what goes into the database, and when, and what into the file.
//! A database failure is said. It costs a page stroke only its copy, as that goes into the PDF
//! too; a notebook stroke stays on screen but is lost on closing.

use std::path::Path;

use engine::{BeforeReplace, Change, InkStroke};
use notes::{Store, StoredStroke};

use super::Edit;
use crate::ink_state::{Batch, Note};

/// The strokes of the document with this key.
pub fn load(store: &Store, key: &str) -> Vec<StoredStroke> {
    store.strokes(key).unwrap_or_else(|e| {
        eprintln!("could not read the ink: {e}");
        Vec::new()
    })
}

/// Returns why something could not be kept: for the notebook this is the only copy.
pub fn keep(store: &Store, key: &str, notes: Vec<Note>) -> Result<(), String> {
    let mut failed = Ok(());
    for note in notes {
        let kept = match note {
            Note::Drew { page, id, stroke } => store.keep_stroke(key, &id, page, &stroke),
            Note::Erased { id, in_file } => store.erase_stroke(key, &id, in_file),
        };
        if let Err(e) = kept {
            eprintln!("could not keep the ink: {e}");
            failed = Err(format!("Handwriting not kept: {e}"));
        }
    }
    failed
}

/// The names a change adds to the file and takes out of it, if it is ink's.
pub fn names(edit: &Edit) -> Option<Batch> {
    match edit {
        Edit::Ink(batch) => Some(batch.clone()),
        _ => None,
    }
}

/// After a save has turned the file at `path` from `old` into `new`: brings the database along,
/// and records that `batch`, if the save was ink's, is in the file. `theirs` are the strokes of
/// identical files that are open too.
pub fn follow(
    store: &Store,
    old: &str,
    new: &str,
    path: &Path,
    batch: Option<&Batch>,
    theirs: &[&str],
) {
    let add = batch.into_iter().flat_map(|b| &b.add);
    let added: Vec<&str> = add.map(|(_, id, _)| id.as_str()).collect();
    if let Err(e) = store.carry_beside_a_twin(old, new, path, &added, theirs) {
        eprintln!("could not move what is kept for the file: {e}");
        return;
    }
    let remove = batch.into_iter().flat_map(|b| &b.remove);
    let removed = remove.map(|(_, id)| id.as_str());
    if let Err(e) = store.ink_saved(new, added, removed) {
        eprintln!("could not record that the ink is saved: {e}");
    }
}

/// The strokes of `batch` as the file is to hold them: smoothed, outlined and thinned.
pub fn drawn(batch: Batch) -> Change {
    let add = batch.add.into_iter().filter_map(|(page, id, stroke)| {
        let brush = stroke.brush;
        let line = ink::centerline(&brush, &stroke.samples);
        let points: Vec<_> = line.iter().map(|n| (n.x, n.y, n.radius)).collect();
        let marker = brush.kind == ink::Kind::Marker;
        annot::ink_stroke(&id, page, &points, brush.color, brush.opacity, marker)
    });
    let add: Vec<InkStroke> = add.collect();
    Change::Ink {
        add,
        remove: batch.remove,
    }
}

/// Before the file with key `old` is replaced, notes in the database what its key will be, so
/// that its ink is not lost if the program dies before the database has followed.
pub fn noting(db: Option<&Path>, old: &str) -> BeforeReplace {
    let (db, old) = (db.map(Path::to_owned), old.to_owned());
    Box::new(move |new_file| {
        let Some(db) = db else { return };
        let noted = notes::doc_key(new_file)
            .map_err(notes::NotesError::from)
            .and_then(|new| Store::open(&db)?.note_move(&old, &new));
        if let Err(e) = noted {
            eprintln!("could not note the file's new key: {e}");
        }
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::library::change::write_change;
    use crate::library::tests::engine;
    use crate::library::{Origin, Saving};

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn ink_follows_its_file_even_if_the_database_is_not_told_of_the_new_key() {
        let dir = tempfile::tempdir().unwrap();
        let (path, db) = (dir.path().join("paper.pdf"), dir.path().join("test.db"));
        let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/plain.pdf");
        std::fs::copy(corpus, &path).unwrap();
        let engine = engine();
        let (doc, _info) = engine.open(path.clone()).unwrap();
        let key = notes::doc_key(&path).unwrap();
        let sample = ink::Sample {
            x: 100.0,
            y: 100.0,
            pressure: 0.5,
            time: 0.0,
        };
        let stroke = ink::Stroke {
            brush: ink::Brush::new(ink::Kind::Pen, [0; 3]),
            samples: vec![sample],
        };
        let store = Store::open(&db).unwrap();
        store.keep_stroke(&key, "a", 0, &stroke).unwrap();
        let batch = Batch {
            add: vec![(0, "a".into(), stroke)],
            remove: Vec::new(),
        };
        let job = Saving {
            doc,
            path: path.clone(),
            edit: Edit::Ink(batch),
            origin: Origin::Ink,
        };

        // Written, and then nothing more: as if the program died there.
        let mut waited = 0;
        let written = write_change(&engine, &key, job, &mut None, Some(&db), || waited += 1);

        let new = written.unwrap().key.expect("a new file");
        assert!(waited > 0, "no chance to keep strokes drawn meanwhile");
        assert!(store.strokes(&new).unwrap().is_empty());
        store.recover_move(&new, &path).unwrap();
        assert_eq!(store.strokes(&new).unwrap().len(), 1);
        engine.close(doc);
    }
}
