//! The worker that owns the database: opens documents (hashing the file, asking the engine,
//! looking up where it was left), saves annotations and positions, so the UI thread never waits
//! on disk.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use eframe::egui::Context;
use engine::{DocHandle, EngineError, EngineHandle};
use notes::{PaletteColor, Position, Store};

use crate::app::DocContents;

mod change;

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
    let store = db.and_then(|path| {
        Store::open(&path)
            .map_err(|e| eprintln!("reading positions are off: {e}"))
            .ok()
    });

    // Keys that saves have replaced, for requests sent before the UI heard of it.
    let mut renamed: HashMap<String, String> = HashMap::new();
    // The text boxes' font, read when first needed.
    let mut font = None;
    for job in jobs {
        let reply = match job {
            Job::Open(path) => {
                renamed.clear();
                let key = notes::doc_key(&path).ok();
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
            Job::Change(job) => {
                let old = current(&renamed, &job.key).to_owned();
                let pages = job.edit.pages();
                let (doc, origin) = (job.doc, job.origin);
                let written = write_change(&engine, &old, *job, &mut font);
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
