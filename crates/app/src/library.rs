//! The worker that owns the database: opens documents (hashing the file, asking the engine,
//! looking up where it was left), saves annotations and positions, so the UI thread never waits
//! on disk.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use eframe::egui::Context;
use engine::{DocHandle, EngineError, EngineHandle};
use notes::{PaletteColor, Position, Store, StoredStroke};

use crate::app::DocContents;
use crate::ink_state::Note;

mod change;
mod ink;

use change::write_change;
pub use change::{Edit, Origin, Saving, Written};

/// A document the worker has finished opening, or failed to.
pub struct Opened {
    pub path: PathBuf,
    pub doc: Result<DocContents, EngineError>,
    /// `None` if the file could not be read to identify it.
    pub key: Option<String>,
    pub position: Option<Position>,
    /// Pages the reader has turned, as `(page, quarter turns clockwise)`.
    pub rotations: Vec<(u32, u8)>,
    /// The pen strokes drawn on it before.
    pub ink: Vec<StoredStroke>,
}

/// What the worker sends back.
pub enum Reply {
    Opened(Box<Opened>),
    /// Files opened before that still exist, most recent first.
    Recent(Vec<PathBuf>),
    /// The highlight colours the reader chose before.
    Palette(Vec<PaletteColor>),
    Saved {
        doc: DocHandle,
        origin: Origin,
        pages: Vec<u32>,
        /// Or why nothing was written.
        written: Result<Written, String>,
    },
}

enum Job {
    Open(PathBuf),
    Save(String, PathBuf, Position),
    Recent,
    Rotate(String, u32, u8),
    Change(Box<Saving>),
    Ink(String, Vec<Note>),
    Palette,
    SetPalette(Vec<PaletteColor>),
}

/// Handle to the worker. Dropping it waits for pending saves to be written.
pub struct Library {
    jobs: Option<Sender<Job>>,
    replies: Receiver<Reply>,
    thread: Option<JoinHandle<()>>,
}

impl Library {
    /// Starts the worker. Without a usable database, files still open but nothing is remembered.
    pub fn spawn(engine: EngineHandle, db: Option<PathBuf>, ctx: Context) -> std::io::Result<Self> {
        let (jobs, job_rx) = mpsc::channel();
        let (reply_tx, replies) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("library".into())
            .spawn(move || run(engine, db, job_rx, reply_tx, ctx))?;
        Ok(Self {
            jobs: Some(jobs),
            replies,
            thread: Some(thread),
        })
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }

    pub fn open(&self, path: PathBuf) {
        self.send(Job::Open(path));
    }

    pub fn save(&self, key: String, path: PathBuf, position: Position) {
        self.send(Job::Save(key, path, position));
    }

    pub fn save_rotation(&self, key: String, page: u32, quarter_turns: u8) {
        self.send(Job::Rotate(key, page, quarter_turns));
    }

    pub fn request_recent(&self) {
        self.send(Job::Recent);
    }

    pub fn change(&self, saving: Saving) {
        self.send(Job::Change(Box::new(saving)));
    }

    /// Keeps what happened to the ink of the document with this key.
    pub fn note_ink(&self, key: String, notes: Vec<Note>) {
        self.send(Job::Ink(key, notes));
    }

    pub fn request_palette(&self) {
        self.send(Job::Palette);
    }

    pub fn save_palette(&self, palette: Vec<PaletteColor>) {
        self.send(Job::SetPalette(palette));
    }

    /// The next finished reply, if any.
    pub fn poll(&self) -> Option<Reply> {
        self.replies.try_recv().ok()
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(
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
                let key = notes::doc_key(&path).ok();
                // This file is what is on disk now, whatever it was called before. The other old
                // keys stay: ink drawn while this one opens still carries one.
                if let Some(key) = &key {
                    renamed.remove(key);
                }
                // Before anything is looked up by the key: a save may have been cut short.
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
                let doc = engine
                    .open(path.clone())
                    .map(|(handle, info)| (handle, info.page_sizes, info.outline));
                Reply::Opened(Box::new(Opened {
                    path,
                    doc,
                    key,
                    position,
                    rotations,
                    ink,
                }))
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
            Job::Ink(key, notes) => {
                if let Some(store) = &store {
                    ink::keep(store, current(&renamed, &key), notes);
                }
                continue;
            }
            Job::Change(job) => {
                let old = current(&renamed, &job.key).to_owned();
                let pages = job.edit.pages();
                let (doc, origin) = (job.doc, job.origin);
                let saved = ink::names(&job.edit);
                let db = store.as_ref().and(db.as_deref());
                let meanwhile =
                    || keep_ink_meanwhile(&jobs, &mut waiting, store.as_ref(), &renamed);
                let written = write_change(&engine, &old, *job, &mut font, db, meanwhile);
                if let (Ok(_), Some(store), Some(saved)) = (&written, &store, &saved) {
                    ink::saved(store, saved);
                }
                if let Ok(Written { key: Some(new), .. }) = &written {
                    if let Some(store) = &store {
                        if let Err(e) = store.rekey(&old, new) {
                            eprintln!("could not move the reading position: {e}");
                        }
                    }
                    rename(&mut renamed, old, new.clone());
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

/// Keeps the ink that has come in while a save holds the worker, so that a crash during it loses
/// none; every other job is put in `waiting`.
fn keep_ink_meanwhile(
    jobs: &Receiver<Job>,
    waiting: &mut VecDeque<Job>,
    store: Option<&Store>,
    renamed: &HashMap<String, String>,
) {
    while let Ok(job) = jobs.try_recv() {
        match job {
            Job::Ink(key, notes) => {
                if let Some(store) = store {
                    ink::keep(store, current(renamed, &key), notes);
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
pub(crate) mod tests {
    use super::*;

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

        keep_ink_meanwhile(&jobs, &mut waiting, Some(&store), &renamed);

        assert_eq!(store.strokes("new").unwrap().len(), 2);
        assert!(matches!(waiting.make_contiguous(), [Job::Recent]));
    }

    /// Pdfium can only be initialised once per process.
    pub(crate) fn engine() -> EngineHandle {
        static ENGINE: std::sync::OnceLock<EngineHandle> = std::sync::OnceLock::new();
        let dll =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/pdfium.dll");
        ENGINE
            .get_or_init(|| EngineHandle::spawn(&dll).unwrap())
            .clone()
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_save_queued_just_before_exit_is_written() {
        let engine = engine();
        let dir = std::env::temp_dir().join(format!("skolia-test-{}", std::process::id()));
        let db = dir.join("test.db");
        let position = Position { page: 4, zoom: 0.0 };

        let library = Library::spawn(engine, Some(db.clone()), Context::default()).unwrap();
        library.save("key".into(), PathBuf::from("a.pdf"), position);
        drop(library);

        let saved = Store::open(&db).unwrap().position("key").unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(saved, Some(position));
    }
}
