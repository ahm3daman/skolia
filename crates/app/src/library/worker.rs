//! The worker's loop: one job at a time, in the order asked.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

use eframe::egui::Context;
use engine::EngineHandle;
use notes::Store;

use super::change::{write_change, Written};
use super::open_docs::OpenDocs;
use super::{clips, ink, opening, Job, Opened, Reply};
use crate::notes_state::NoteChange;

pub(super) fn run(
    engine: EngineHandle,
    db: Option<PathBuf>,
    jobs: Receiver<Job>,
    replies: Sender<Reply>,
    ctx: Context,
) {
    let store = db.as_deref().and_then(|path| {
        Store::open(path)
            .map_err(|e| eprintln!("reading positions are off: {e}"))
            .ok()
    });

    let mut docs = OpenDocs::default();
    // The text boxes' font, read when first needed.
    let mut font = None;
    // Jobs taken off the channel during a save, to be done after it.
    let mut waiting = VecDeque::new();
    while let Some(job) = waiting.pop_front().or_else(|| jobs.recv().ok()) {
        let known = |doc| store.as_ref().zip(docs.key(doc));
        let reply = match job {
            Job::Open(path, view) => {
                let opened = opening::open(&engine, store.as_ref(), &mut docs, path);
                Reply::Opened(Box::new(Opened { view, ..opened }))
            }
            Job::Close(doc) => {
                engine.close(doc);
                docs.remove(doc);
                continue;
            }
            Job::Cut(job) => {
                let doc = job.doc;
                let picture = clips::cut(&engine, known(doc), *job).map(Box::new);
                Reply::Clipped { doc, picture }
            }
            Job::MoveClip(doc, id, page, at) => {
                let Some((store, key)) = known(doc) else {
                    continue;
                };
                match store.move_clip(key, &id, page, at) {
                    Ok(()) => continue,
                    Err(e) => Reply::NoteFailed(format!("Picture not moved: {e}")),
                }
            }
            Job::DeleteClip(doc, id) => {
                let Some((store, key)) = known(doc) else {
                    continue;
                };
                match store.delete_clip(key, &id) {
                    Ok(()) => continue,
                    Err(e) => Reply::NoteFailed(format!("Picture not removed: {e}")),
                }
            }
            Job::SideNote(doc, change) => match write_note(known(doc), change) {
                Ok(()) => continue,
                Err(e) => Reply::NoteFailed(e),
            },
            Job::Bring(doc, path, from) => {
                if let Some((store, key)) = known(doc) {
                    if let Err(e) = store.answer(key, &path, from.as_deref()) {
                        eprintln!("could not bring the notes along: {e}");
                    }
                }
                continue;
            }
            Job::Save(doc, path, position) => {
                if let Some((store, key)) = known(doc) {
                    if let Err(e) = store.save(key, &path, position) {
                        eprintln!("could not save the reading position: {e}");
                    }
                }
                continue;
            }
            Job::Rotate(doc, page, quarter_turns) => {
                if let Some((store, key)) = known(doc) {
                    if let Err(e) = store.set_rotation(key, page, quarter_turns) {
                        eprintln!("could not save the page rotation: {e}");
                    }
                }
                continue;
            }
            Job::Recent => {
                let mut files = store
                    .as_ref()
                    .and_then(|s| s.recent().ok())
                    .unwrap_or_default();
                files.retain(|path| path.is_file());
                Reply::Recent(files)
            }
            Job::List(mut query) => {
                // Typing queues one for every letter; only the newest of a run matters.
                while let Some(next) = waiting.pop_front().or_else(|| jobs.try_recv().ok()) {
                    match next {
                        Job::List(newer) => query = newer,
                        other => {
                            waiting.push_front(other);
                            break;
                        }
                    }
                }
                match store.as_ref().map(|s| s.library(&query)) {
                    Some(Err(e)) => Reply::NoteFailed(format!("Could not read the library: {e}")),
                    listing => Reply::Listing(listing.and_then(Result::ok).unwrap_or_default()),
                }
            }
            Job::Label(path, folder, tags) => {
                let Some(store) = &store else {
                    continue;
                };
                // By path: two identical copies share a key until a save changes one.
                let kept = store.key_at(&path).and_then(|key| match key {
                    Some(key) => store.set_labels(&key, &folder, &tags),
                    None => Ok(()),
                });
                match kept {
                    Ok(()) => continue,
                    Err(e) => Reply::NoteFailed(format!("Folder and tags not saved: {e}")),
                }
            }
            Job::Forget(path) => {
                if let Some(store) = &store {
                    if let Err(e) = store.forget(&path) {
                        eprintln!("could not remove the file from the library: {e}");
                    }
                }
                continue;
            }
            Job::Ink(doc, notes) => {
                docs.claim(doc, &notes);
                let Some((store, key)) = store.as_ref().zip(docs.key(doc)) else {
                    continue;
                };
                match ink::keep(store, key, notes) {
                    Ok(()) => continue,
                    Err(e) => Reply::NoteFailed(e),
                }
            }
            Job::SetPaper(doc, paper) => {
                if let Some((store, key)) = known(doc) {
                    if let Err(e) = store.set_paper(key, paper) {
                        eprintln!("could not save the paper style: {e}");
                    }
                }
                continue;
            }
            Job::Change(job) => {
                let pages = job.edit.pages();
                let (doc, origin) = (job.doc, job.origin);
                let saved = ink::names(&job.edit);
                let path = job.path.clone();
                // Empty is no file's key, so the change is refused.
                let old = docs.key(doc).unwrap_or_default().to_owned();
                let db = store.as_ref().and(db.as_deref());
                let meanwhile =
                    || keep_meanwhile(&jobs, &mut waiting, &replies, store.as_ref(), &mut docs);
                let written = write_change(&engine, &old, *job, &mut font, db, meanwhile);
                if let Ok(Written { key: new, .. }) = &written {
                    // A file that was written but cannot be read back keeps its old key.
                    let new = new.clone().unwrap_or_else(|| old.clone());
                    if let Some(store) = &store {
                        let theirs = docs.others(&old, &path);
                        ink::follow(store, &old, &new, &path, saved.as_ref(), &theirs);
                    }
                    docs.set_key(doc, new);
                }
                Reply::Saved {
                    doc,
                    origin,
                    pages,
                    written,
                }
            }
            Job::Palette => {
                let palette = store.as_ref().and_then(|s| {
                    s.palette()
                        .map_err(|e| eprintln!("could not read the highlight colours: {e}"))
                        .ok()
                });
                Reply::Palette(palette.unwrap_or_default())
            }
            Job::SetPalette(palette) => {
                if let Some(store) = &store {
                    if let Err(e) = store.set_palette(&palette) {
                        eprintln!("could not save the highlight colours: {e}");
                    }
                }
                continue;
            }
        };
        if replies.send(reply).is_err() {
            break;
        }
        ctx.request_repaint();
    }
}

fn write_note(known: Option<(&Store, &str)>, change: NoteChange) -> Result<(), String> {
    let what = change.name();
    let (store, key) = known.ok_or_else(|| format!("{what} not saved: there is no database."))?;
    match change {
        NoteChange::Keep(note) => store.keep_note(key, &note),
        NoteChange::Delete(id) => store.delete_note(key, &id),
        NoteChange::Filter(filter) => store.set_note_filter(key, &filter),
        NoteChange::Mark(mark) => store.set_mark(key, mark),
    }
    .map_err(|e| format!("{what} not saved: {e}"))
}

/// Keeps the ink and side notes that have come in while a save holds the worker, so that a crash
/// during it loses none; every other job is put in `waiting`.
fn keep_meanwhile(
    jobs: &Receiver<Job>,
    waiting: &mut VecDeque<Job>,
    replies: &Sender<Reply>,
    store: Option<&Store>,
    docs: &mut OpenDocs,
) {
    while let Ok(job) = jobs.try_recv() {
        // The save's own reply, sent next, wakes the window.
        match job {
            Job::Ink(doc, notes) => {
                docs.claim(doc, &notes);
                if let Some((store, key)) = store.zip(docs.key(doc)) {
                    if let Err(e) = ink::keep(store, key, notes) {
                        let _ = replies.send(Reply::NoteFailed(e));
                    }
                }
            }
            Job::SideNote(doc, change) => {
                if let Err(e) = write_note(store.zip(docs.key(doc)), change) {
                    let _ = replies.send(Reply::NoteFailed(e));
                }
            }
            other => waiting.push_back(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::ink_state::Note;

    #[test]
    fn during_a_save_ink_is_kept_for_its_own_document_and_other_jobs_wait() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("test.db")).unwrap();
        let sample = ::ink::Sample {
            x: 1.0,
            y: 1.0,
            pressure: 0.5,
            time: 0.0,
        };
        let stroke = ::ink::Stroke {
            brush: ::ink::Brush::new(::ink::Kind::Pen, [0; 3]),
            samples: vec![sample],
        };
        let drew = |id: &str| Note::Drew {
            page: 0,
            id: id.into(),
            stroke: stroke.clone(),
        };
        let (tx, jobs) = mpsc::channel();
        tx.send(Job::Ink(1, vec![drew("a")])).unwrap();
        tx.send(Job::Recent).unwrap();
        tx.send(Job::Ink(2, vec![drew("b")])).unwrap();
        tx.send(Job::Ink(1, vec![drew("c")])).unwrap();
        let mut docs = OpenDocs::default();
        docs.insert(1, &dir.path().join("1.pdf"), "one".into(), &[]);
        docs.insert(2, &dir.path().join("2.pdf"), "two".into(), &[]);
        let mut waiting = VecDeque::new();

        let (replies, _) = mpsc::channel();
        keep_meanwhile(&jobs, &mut waiting, &replies, Some(&store), &mut docs);

        let ids = |key| {
            let strokes = store.strokes(key).unwrap().into_iter();
            strokes.map(|s| s.id).collect::<Vec<_>>()
        };
        assert_eq!(
            (ids("one"), ids("two")),
            (vec!["a".into(), "c".into()], vec!["b".to_owned()])
        );
        assert!(matches!(waiting.make_contiguous(), [Job::Recent]));
    }
}
