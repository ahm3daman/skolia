//! The worker's loop: one job at a time, in the order asked.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};

use eframe::egui::Context;
use engine::EngineHandle;
use notes::Store;

use super::change::{write_change, Written};
use super::{clips, ink, Job, Opened, Reply};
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

    // Keys that saves have replaced, for requests sent before the UI heard of it.
    let mut renamed: HashMap<String, String> = HashMap::new();
    // The text boxes' font, read when first needed.
    let mut font = None;
    // Jobs taken off the channel during a save, to be done after it.
    let mut waiting = VecDeque::new();
    while let Some(job) = waiting.pop_front().or_else(|| jobs.recv().ok()) {
        let reply = match job {
            Job::Open(path) => {
                // Before anything is looked up by the key: this finishes a save cut short.
                let (key, changed_from) = identify(store.as_ref(), &path);
                // This file is what is on disk now, whatever it was called before. The other old
                // keys stay: ink drawn while this one opens still carries one.
                if let Some(key) = &key {
                    renamed.remove(key);
                }
                let ink = match (&store, &key) {
                    (Some(store), Some(key)) => ink::load(store, key),
                    _ => Vec::new(),
                };
                let position = match (&store, &key) {
                    (Some(store), Some(key)) => store.position(key).unwrap_or_else(|e| {
                        eprintln!("could not read the reading position: {e}");
                        None
                    }),
                    _ => None,
                };
                let rotations = match (&store, &key) {
                    (Some(store), Some(key)) => store.rotations(key).unwrap_or_else(|e| {
                        eprintln!("could not read the page rotations: {e}");
                        Vec::new()
                    }),
                    _ => Vec::new(),
                };
                let notes = match (&store, &key) {
                    (Some(store), Some(key)) => store
                        .notes(key)
                        .map_err(|e| eprintln!("could not read the side notes: {e}"))
                        .ok(),
                    _ => None,
                };
                let paper = match (&store, &key) {
                    (Some(store), Some(key)) => store.paper(key).unwrap_or_else(|e| {
                        eprintln!("could not read the paper style: {e}");
                        Default::default()
                    }),
                    _ => Default::default(),
                };
                let filter = match (&store, &key) {
                    (Some(store), Some(key)) => store.note_filter(key).unwrap_or_else(|e| {
                        eprintln!("could not read the note filter: {e}");
                        Default::default()
                    }),
                    _ => Default::default(),
                };
                let pictures = match (&store, &key) {
                    (Some(store), Some(key)) => clips::load(store, key),
                    _ => Vec::new(),
                };
                let marks = match (&store, &key) {
                    (Some(store), Some(key)) => store.marks(key).unwrap_or_else(|e| {
                        eprintln!("could not read the marks: {e}");
                        Vec::new()
                    }),
                    _ => Vec::new(),
                };
                let doc = engine.open(path.clone()).map(|(handle, info)| {
                    if let (Some(store), Some(key)) = (&store, &key) {
                        let title = info.title.as_deref().unwrap_or_default();
                        if let Err(e) = store.set_title(key, title) {
                            eprintln!("could not keep the title: {e}");
                        }
                    }
                    (handle, info.page_sizes, info.outline)
                });
                Reply::Opened(Box::new(Opened {
                    path,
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
                }))
            }
            Job::Cut(job) => {
                let key = current(&renamed, &job.key).to_owned();
                let doc = job.doc;
                let picture = clips::cut(&engine, store.as_ref(), *job, &key).map(Box::new);
                Reply::Clipped { doc, picture }
            }
            Job::MoveClip(key, id, page, at) => {
                let Some(store) = &store else {
                    continue;
                };
                match store.move_clip(current(&renamed, &key), &id, page, at) {
                    Ok(()) => continue,
                    Err(e) => Reply::NoteFailed(format!("Picture not moved: {e}")),
                }
            }
            Job::DeleteClip(key, id) => {
                let Some(store) = &store else {
                    continue;
                };
                match store.delete_clip(current(&renamed, &key), &id) {
                    Ok(()) => continue,
                    Err(e) => Reply::NoteFailed(format!("Picture not removed: {e}")),
                }
            }
            Job::SideNote(key, change) => {
                let key = current(&renamed, &key);
                match write_note(store.as_ref(), key, change) {
                    Ok(()) => continue,
                    Err(e) => Reply::NoteFailed(e),
                }
            }
            Job::Bring(key, path, from) => {
                if let Some(store) = &store {
                    let key = current(&renamed, &key);
                    if let Err(e) = store.answer(key, &path, from.as_deref()) {
                        eprintln!("could not bring the notes along: {e}");
                    }
                }
                continue;
            }
            Job::Save(key, path, position) => {
                if let Some(store) = &store {
                    let key = current(&renamed, &key);
                    if let Err(e) = store.save(key, &path, position) {
                        eprintln!("could not save the reading position: {e}");
                    }
                }
                continue;
            }
            Job::Rotate(key, page, quarter_turns) => {
                if let Some(store) = &store {
                    let key = current(&renamed, &key);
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
            Job::Ink(key, notes) => {
                let Some(store) = &store else {
                    continue;
                };
                match ink::keep(store, current(&renamed, &key), notes) {
                    Ok(()) => continue,
                    Err(e) => Reply::NoteFailed(e),
                }
            }
            Job::SetPaper(key, paper) => {
                if let Some(store) = &store {
                    if let Err(e) = store.set_paper(current(&renamed, &key), paper) {
                        eprintln!("could not save the paper style: {e}");
                    }
                }
                continue;
            }
            Job::Change(job) => {
                let old = current(&renamed, &job.key).to_owned();
                let pages = job.edit.pages();
                let (doc, origin) = (job.doc, job.origin);
                let saved = ink::names(&job.edit);
                let path = job.path.clone();
                let db = store.as_ref().and(db.as_deref());
                let meanwhile =
                    || keep_meanwhile(&jobs, &mut waiting, &replies, store.as_ref(), &renamed);
                let written = write_change(&engine, &old, *job, &mut font, db, meanwhile);
                if let Ok(Written { key: new, .. }) = &written {
                    // A file that was written but cannot be read back keeps its old key.
                    let new = new.clone().unwrap_or_else(|| old.clone());
                    if let Some(store) = &store {
                        ink::follow(store, &old, &new, &path, saved.as_ref());
                    }
                    rename(&mut renamed, old, new);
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

fn write_note(store: Option<&Store>, key: &str, change: NoteChange) -> Result<(), String> {
    let what = change.name();
    let store = store.ok_or_else(|| format!("{what} not saved: there is no database."))?;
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
    renamed: &HashMap<String, String>,
) {
    while let Ok(job) = jobs.try_recv() {
        match job {
            Job::Ink(key, notes) => {
                if let Some(store) = store {
                    if let Err(e) = ink::keep(store, current(renamed, &key), notes) {
                        let _ = replies.send(Reply::NoteFailed(e));
                    }
                }
            }
            Job::SideNote(key, change) => {
                if let Err(e) = write_note(store, current(renamed, &key), change) {
                    // The save's own reply, sent next, wakes the window.
                    let _ = replies.send(Reply::NoteFailed(e));
                }
            }
            other => waiting.push_back(other),
        }
    }
}

/// The key a document has now, given one it may have had before a save.
fn current<'a>(renamed: &'a HashMap<String, String>, key: &'a str) -> &'a str {
    renamed.get(key).map_or(key, String::as_str)
}

fn rename(renamed: &mut HashMap<String, String>, old: String, new: String) {
    for key in renamed.values_mut().filter(|key| **key == old) {
        key.clone_from(&new);
    }
    renamed.remove(&new);
    if old != new {
        renamed.insert(old, new);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::ink_state::Note;

    #[test]
    fn a_key_from_before_any_number_of_saves_leads_to_the_newest() {
        let mut renamed = HashMap::new();
        rename(&mut renamed, "a".into(), "b".into());
        rename(&mut renamed, "b".into(), "c".into());
        for key in ["a", "b", "c"] {
            assert_eq!(current(&renamed, key), "c");
        }
        assert_eq!(current(&renamed, "other"), "other");
    }

    #[test]
    fn during_a_save_ink_is_kept_and_other_jobs_wait() {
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
        tx.send(Job::Ink("old".into(), vec![drew("a")])).unwrap();
        tx.send(Job::Recent).unwrap();
        tx.send(Job::Ink("old".into(), vec![drew("b")])).unwrap();
        let renamed = HashMap::from([("old".to_owned(), "new".to_owned())]);
        let mut waiting = VecDeque::new();

        let (replies, _) = mpsc::channel();
        keep_meanwhile(&jobs, &mut waiting, &replies, Some(&store), &renamed);

        assert_eq!(store.strokes("new").unwrap().len(), 2);
        assert!(matches!(waiting.make_contiguous(), [Job::Recent]));
    }
}
