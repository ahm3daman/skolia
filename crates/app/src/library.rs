//! The worker that owns the database: opens documents (hashing the file, asking the engine,
//! looking up where it was left), saves highlights and positions, so the UI thread never waits
//! on disk.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use eframe::egui::Context;
use engine::{Change, DocHandle, EngineError, EngineHandle};
use notes::{PaletteColor, Position, Store};

use crate::app::DocContents;
use crate::selection::Selection;
use crate::ui::quick_open::file_name;

/// Highlights to be added to or removed from a document's file.
pub struct Highlighting {
    pub doc: DocHandle,
    pub path: PathBuf,
    /// The file's identity when this was asked for.
    pub key: String,
    pub change: Change,
    /// The selection being highlighted, handed back with the reply.
    pub selection: Option<Selection>,
}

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

/// What a save that reached the file left behind.
pub struct Written {
    /// The file's new identity, if it could be read.
    pub key: Option<String>,
    /// What to tell the reader if the document has to be opened again.
    pub reopen: Option<String>,
}

/// What the worker sends back.
pub enum Reply {
    Opened(Box<Opened>),
    /// Files opened before that still exist, most recent first.
    Recent(Vec<PathBuf>),
    /// The highlight colours the reader chose before.
    Palette(Vec<PaletteColor>),
    Highlighted {
        doc: DocHandle,
        selection: Option<Selection>,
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
    Highlight(Box<Highlighting>),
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

    pub fn highlight(&self, highlighting: Highlighting) {
        self.send(Job::Highlight(Box::new(highlighting)));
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
            Job::Highlight(job) => {
                let old = current(&renamed, &job.key).to_owned();
                let pages: Vec<u32> = job.change.pages().into_iter().collect();
                let (doc, selection) = (job.doc, job.selection);
                let written = write_highlights(&engine, &old, *job);
                if let Ok(Written { key: Some(new), .. }) = &written {
                    if let Some(store) = &store {
                        if let Err(e) = store.rekey(&old, new) {
                            eprintln!("could not move the reading position: {e}");
                        }
                    }
                    rename(&mut renamed, old, new.clone());
                }
                Reply::Highlighted {
                    doc,
                    selection,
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

/// Makes the change if the file is still the one it was asked for on. Once it is written,
/// nothing that follows may call it unsaved.
fn write_highlights(
    engine: &EngineHandle,
    key: &str,
    job: Highlighting,
) -> Result<Written, String> {
    // Named, because another file may be on screen by the time this is read.
    let name = file_name(&job.path);
    let (saved, not_saved) = match job.change {
        Change::Add(_) => ("saved in", "not saved in"),
        Change::Remove { .. } => ("removed from", "not removed from"),
    };
    let not_saved = |e: String| format!("Highlight {not_saved} {name}: {e}");
    let key_of_file = || notes::doc_key(&job.path).map_err(|e| e.to_string());
    if key_of_file().map_err(not_saved)? != key {
        return Err(not_saved(
            "the file has changed on disk; open it again".into(),
        ));
    }
    let reload = match engine.save(job.doc, job.path.clone(), job.change) {
        Ok(()) => None,
        Err(e @ EngineError::SavedNotReopened(_)) => Some(e.to_string()),
        Err(e) => return Err(not_saved(e.to_string())),
    };
    let new = key_of_file();
    let reopen = reload
        .or_else(|| new.as_ref().err().cloned())
        .map(|e| format!("Highlight {saved} {name}, but open it again: {e}"));
    Ok(Written {
        key: new.ok(),
        reopen,
    })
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
    fn engine() -> EngineHandle {
        static ENGINE: std::sync::OnceLock<EngineHandle> = std::sync::OnceLock::new();
        let dll =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/pdfium.dll");
        ENGINE
            .get_or_init(|| EngineHandle::spawn(&dll).unwrap())
            .clone()
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_file_that_changed_on_disk_is_not_written() {
        let dir = std::env::temp_dir().join(format!("skolia-changed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("paper.pdf");
        let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/plain.pdf");
        std::fs::copy(corpus, &path).unwrap();
        let original = std::fs::read(&path).unwrap();
        let engine = engine();
        let (doc, _info) = engine.open(path.clone()).unwrap();
        let job = Highlighting {
            doc,
            path: path.clone(),
            key: String::new(),
            change: Change::Add(Vec::new()),
            selection: None,
        };

        let refused = write_highlights(&engine, "the key it had", job).err();

        assert!(refused.is_some_and(|e| e.contains("paper.pdf") && e.contains("changed on disk")));
        assert_eq!(std::fs::read(&path).unwrap(), original);
        engine.close(doc);
        std::fs::remove_dir_all(dir).unwrap();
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
