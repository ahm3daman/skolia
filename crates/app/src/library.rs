//! The worker that owns the database: opens documents (hashing the file, asking the engine,
//! looking up where it was left), saves annotations and positions, so the UI thread never waits
//! on disk.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use eframe::egui::Context;
use engine::{DocHandle, EngineError, EngineHandle};
use notes::{
    Listing, NoteFilter, PaletteColor, Paper, PlaceMark, Position, Query, SideNote, StoredStroke,
};

use crate::app::DocContents;
use crate::clips::Picture;
use crate::ink_state::Note;
use crate::notes_state::NoteChange;

mod change;
mod clips;
mod ink;
mod open_docs;
mod opening;
mod worker;

pub use change::{Edit, Origin, Saving, Written};
pub use clips::Cut;

/// A document the worker has finished opening, or failed to.
pub struct Opened {
    pub path: PathBuf,
    /// The view that asked for it; `None` for whichever is in use.
    pub view: Option<u64>,
    /// The handles this same file was open under already.
    pub twins: Vec<DocHandle>,
    pub doc: Result<DocContents, EngineError>,
    /// `None` if the file could not be read to identify it.
    pub key: Option<String>,
    pub position: Option<Position>,
    /// Pages the reader has turned, as `(page, quarter turns clockwise)`.
    pub rotations: Vec<(u32, u8)>,
    /// The pen strokes drawn on it before.
    pub ink: Vec<StoredStroke>,
    /// The key this path had before another program changed it, if its notes are to be asked
    /// about.
    pub changed_from: Option<String>,
    /// Its side notes; `None` if there is no database to keep any in.
    pub notes: Option<Vec<SideNote>>,
    /// What its notebook pages are printed with.
    pub paper: Paper,
    /// Which side notes were listed when it was last open.
    pub filter: NoteFilter,
    /// The pictures on its notebook pages.
    pub pictures: Vec<Picture>,
    /// The places the reader has given a letter.
    pub marks: Vec<PlaceMark>,
}

/// What the worker sends back.
pub enum Reply {
    Opened(Box<Opened>),
    /// Files opened before that still exist, most recent first.
    Recent(Vec<PathBuf>),
    /// The library as last asked for.
    Listing(Listing),
    /// The highlight colours the reader chose before.
    Palette(Vec<PaletteColor>),
    /// A side note could not be written, and why.
    NoteFailed(String),
    /// A picture cut from the document `doc`, or why there is none.
    Clipped {
        doc: DocHandle,
        picture: Result<Box<Picture>, String>,
    },
    Saved {
        doc: DocHandle,
        origin: Origin,
        pages: Vec<u32>,
        /// Or why nothing was written.
        written: Result<Written, String>,
    },
}

/// Jobs on an open document name it by its handle, never by its key: a save changes the key, and
/// two identical files have the same one.
enum Job {
    Open(PathBuf, Option<u64>),
    Close(DocHandle),
    Save(DocHandle, PathBuf, Position),
    Recent,
    List(Query),
    /// Path, folder, tags.
    Label(PathBuf, String, String),
    Forget(PathBuf),
    Rotate(DocHandle, u32, u8),
    Change(Box<Saving>),
    Ink(DocHandle, Vec<Note>),
    SideNote(DocHandle, NoteChange),
    SetPaper(DocHandle, Paper),
    Cut(Box<Cut>),
    /// The picture's id, and its new page and corner.
    MoveClip(DocHandle, String, u32, (f32, f32)),
    DeleteClip(DocHandle, String),
    Palette,
    SetPalette(Vec<PaletteColor>),
    /// The answer to whether a changed file gets the notes of its old content.
    Bring(DocHandle, PathBuf, Option<String>),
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
            .spawn(move || worker::run(engine, db, job_rx, reply_tx, ctx))?;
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
        self.send(Job::Open(path, None));
    }

    /// Opens the file for the view with this id.
    pub fn open_in(&self, path: PathBuf, view: u64) {
        self.send(Job::Open(path, Some(view)));
    }

    /// Closes the document, once everything asked for it before has been done.
    pub fn close(&self, doc: DocHandle) {
        self.send(Job::Close(doc));
    }

    pub fn save(&self, doc: DocHandle, path: PathBuf, position: Position) {
        self.send(Job::Save(doc, path, position));
    }

    pub fn save_rotation(&self, doc: DocHandle, page: u32, quarter_turns: u8) {
        self.send(Job::Rotate(doc, page, quarter_turns));
    }

    pub fn request_recent(&self) {
        self.send(Job::Recent);
    }

    /// Asks for the files matching `query`.
    pub fn request_listing(&self, query: Query) {
        self.send(Job::List(query));
    }

    /// Files the document at `path` under `folder` and gives it `tags`.
    pub fn label(&self, path: PathBuf, folder: String, tags: String) {
        self.send(Job::Label(path, folder, tags));
    }

    /// Takes the file at `path` out of the library.
    pub fn forget(&self, path: PathBuf) {
        self.send(Job::Forget(path));
    }

    pub fn change(&self, saving: Saving) {
        self.send(Job::Change(Box::new(saving)));
    }

    /// Keeps what happened to the document's ink.
    pub fn note_ink(&self, doc: DocHandle, notes: Vec<Note>) {
        self.send(Job::Ink(doc, notes));
    }

    /// Writes a change to the document's side notes or marks.
    pub fn side_note(&self, doc: DocHandle, change: NoteChange) {
        self.send(Job::SideNote(doc, change));
    }

    /// Keeps the paper chosen for the document's notebook.
    pub fn set_paper(&self, doc: DocHandle, paper: Paper) {
        self.send(Job::SetPaper(doc, paper));
    }

    /// Makes a picture for the notebook and keeps it; a [`Reply::Clipped`] follows.
    pub fn cut(&self, cut: Cut) {
        self.send(Job::Cut(Box::new(cut)));
    }

    pub fn move_clip(&self, doc: DocHandle, id: String, page: u32, at: (f32, f32)) {
        self.send(Job::MoveClip(doc, id, page, at));
    }

    pub fn delete_clip(&self, doc: DocHandle, id: String) {
        self.send(Job::DeleteClip(doc, id));
    }

    /// Answers for the changed file at `path`: with `from`, it takes that key's notes; without,
    /// it starts with none.
    pub fn bring(&self, doc: DocHandle, path: PathBuf, from: Option<String>) {
        self.send(Job::Bring(doc, path, from));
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

#[cfg(test)]
pub(crate) mod tests {
    use notes::Store;

    use super::*;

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
        let dir = tempfile::tempdir().unwrap();
        let (path, db) = (dir.path().join("a.pdf"), dir.path().join("test.db"));
        let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/plain.pdf");
        std::fs::copy(corpus, &path).unwrap();
        let position = Position { page: 4, zoom: 0.0 };

        let library = Library::spawn(engine, Some(db.clone()), Context::default()).unwrap();
        library.open(path.clone());
        let Ok(Reply::Opened(opened)) = library.replies.recv() else {
            panic!("not opened");
        };
        let (doc, ..) = opened.doc.unwrap();
        library.save(doc, path.clone(), position);
        library.close(doc);
        drop(library);

        let key = notes::doc_key(&path).unwrap();
        let saved = Store::open(&db).unwrap().position(&key).unwrap();
        assert_eq!(saved, Some(position));
    }
}
