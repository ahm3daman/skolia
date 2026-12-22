//! The only crate that touches Pdfium. One owner thread; all access goes over a channel.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;

use pdfium_render::prelude::*;
use thiserror::Error;

mod annots;
mod dark;
mod ffi;
mod geometry;
mod marks;
mod order;
mod outline;
mod render;
mod save;
mod search;
#[cfg(test)]
mod test_support;
mod text;

pub use annots::{Change, Highlight, Ink, Markup, Note, Quad, Rect, Square, TextBox};
pub use dark::Inversion;
pub use marks::{Mark, MarkKind};

/// An error opening or reading a document through the engine thread.
#[derive(Debug, Error)]
pub enum EngineError {
    #[error("could not load pdfium library: {0}")]
    LoadLibrary(String),
    #[error("could not open document: {0}")]
    Open(String),
    #[error("could not render page: {0}")]
    Render(String),
    #[error("{0}")]
    Save(String),
    /// The new version is on disk, but the engine no longer has the document.
    #[error("could not reopen the file: {0}")]
    SavedNotReopened(String),
    #[error("document handle is no longer open")]
    UnknownDocument,
    #[error("engine thread is gone")]
    Disconnected,
}

/// Opaque reference to a document kept open on the engine thread.
pub type DocHandle = u64;

/// Basic facts about an opened document: page count and each page's size in PDF points
/// (1/72 inch), so the UI can lay out the scroll area before any page is rendered.
#[derive(Debug, Clone)]
pub struct DocInfo {
    pub page_count: u32,
    pub page_sizes: Vec<(f32, f32)>,
    pub outline: Vec<OutlineNode>,
}

/// One entry in a document's bookmark tree (the PDF's `/Outlines`).
#[derive(Debug, Clone)]
pub struct OutlineNode {
    pub title: String,
    /// The page it jumps to, if its destination resolved to one (some bookmarks only group
    /// their children and have no destination of their own).
    pub page_index: Option<u32>,
    pub children: Vec<OutlineNode>,
}

/// One rendered page, as straight-alpha RGBA8 pixels.
pub struct RenderedPage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// The page's clickable links to other places in the same document.
    pub links: Vec<PageLink>,
    /// The page's text, for selecting it.
    pub chars: Vec<TextChar>,
    /// The highlights, comments and text boxes already on the page, for working on them.
    pub marks: Vec<Mark>,
}

/// One character of a page and the box it covers, placed like [`SearchHit::rects`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextChar {
    pub ch: char,
    /// `None` for a character that takes no room, such as a line break Pdfium adds.
    pub rect: Option<(f32, f32, f32, f32)>,
}

/// An internal link: its clickable area, placed like [`SearchHit::rects`], and the page it goes
/// to.
#[derive(Debug, Clone, PartialEq)]
pub struct PageLink {
    pub rect: (f32, f32, f32, f32),
    pub page_index: u32,
}

/// One match's location: the page it's on, and the rect(s) it covers on the page as displayed
/// (points from its bottom-left, as `(left, bottom, right, top)`) — more than one rect when the
/// match spans a line break.
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub page_index: u32,
    pub rects: Vec<(f32, f32, f32, f32)>,
}

/// One message from a streaming search (performance.md: results stream in, never all at once).
pub enum SearchUpdate {
    Hit(SearchHit),
    /// The search reached the end of the document (or was cancelled).
    Done,
}

enum Request {
    Open {
        path: PathBuf,
        reply: Sender<Result<(DocHandle, DocInfo), EngineError>>,
    },
    RenderPage {
        doc: DocHandle,
        page_index: u32,
        target_width: u32,
        invert: Option<Inversion>,
        quarter_turns: u8,
        cancel: Arc<AtomicBool>,
        reply: Sender<Result<RenderedPage, EngineError>>,
    },
    Search {
        doc: DocHandle,
        query: String,
        cancel: Arc<AtomicBool>,
        reply: Sender<SearchUpdate>,
    },
    Text {
        doc: DocHandle,
        pages: Vec<u32>,
        cancel: Arc<AtomicBool>,
        reply: Sender<PagesText>,
    },
    Save {
        doc: DocHandle,
        path: PathBuf,
        change: Change,
        reply: Sender<Result<(), EngineError>>,
    },
    CloseDocument {
        doc: DocHandle,
    },
}

/// Pages' characters, as `(page index, characters)`.
pub type PagesText = Vec<(u32, Vec<TextChar>)>;

/// Handle to the Pdfium owner thread. Cheap to clone.
#[derive(Clone)]
pub struct EngineHandle {
    tx: Sender<Request>,
}

impl EngineHandle {
    /// Starts the owner thread, binding pdfium from `pdfium_lib_path`.
    pub fn spawn(pdfium_lib_path: &Path) -> Result<Self, EngineError> {
        let (tx, rx) = mpsc::channel::<Request>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), EngineError>>();
        let lib_path = pdfium_lib_path.to_owned();

        thread::Builder::new()
            .name("engine-pdfium".into())
            .spawn(move || {
                let bindings = match Pdfium::bind_to_library(&lib_path) {
                    Ok(bindings) => bindings,
                    Err(e) => {
                        let _ = ready_tx.send(Err(EngineError::LoadLibrary(e.to_string())));
                        return;
                    }
                };
                let pdfium = Pdfium::new(bindings);
                let _ = ready_tx.send(Ok(()));

                let mut documents: HashMap<DocHandle, PdfDocument> = HashMap::new();
                let mut next_handle: DocHandle = 1;

                for request in rx {
                    match request {
                        Request::Open { path, reply } => {
                            let result = pdfium
                                .load_pdf_from_file(&path, None)
                                .map_err(|e| EngineError::Open(e.to_string()))
                                .map(|doc| {
                                    save::discard_backup(&path);
                                    let page_sizes = doc
                                        .pages()
                                        .iter()
                                        .map(|page| render::effective_size(&page))
                                        .collect();
                                    let outline = outline::build_outline(doc.bookmarks().root());
                                    let info = DocInfo {
                                        page_count: doc.pages().len() as u32,
                                        page_sizes,
                                        outline,
                                    };
                                    let handle = next_handle;
                                    next_handle += 1;
                                    documents.insert(handle, doc);
                                    (handle, info)
                                });
                            let _ = reply.send(result);
                        }
                        Request::RenderPage {
                            doc,
                            page_index,
                            target_width,
                            invert,
                            quarter_turns,
                            cancel,
                            reply,
                        } => {
                            if cancel.load(Ordering::Relaxed) {
                                continue; // no longer visible; don't spend time rendering it
                            }
                            let result = render::render_page(
                                &documents,
                                doc,
                                page_index,
                                target_width,
                                invert,
                                quarter_turns,
                            );
                            if !cancel.load(Ordering::Relaxed) {
                                let _ = reply.send(result);
                            }
                        }
                        Request::Search {
                            doc,
                            query,
                            cancel,
                            reply,
                        } => {
                            search::search_document(&documents, doc, &query, &cancel, &reply);
                        }
                        Request::Text {
                            doc,
                            pages,
                            cancel,
                            reply,
                        } => {
                            let _ = reply.send(text::read_pages(&documents, doc, &pages, &cancel));
                        }
                        Request::Save {
                            doc,
                            path,
                            change,
                            reply,
                        } => {
                            let result = save::save(&pdfium, &mut documents, doc, &path, &change);
                            let _ = reply.send(result);
                        }
                        Request::CloseDocument { doc } => {
                            documents.remove(&doc);
                        }
                    }
                }
            })
            .map_err(|e| EngineError::LoadLibrary(e.to_string()))?;

        ready_rx.recv().map_err(|_| EngineError::Disconnected)??;

        Ok(Self { tx })
    }

    /// Opens `path`, keeping it open on the engine thread, and returns a handle plus basic
    /// facts about it. Blocks until the engine thread replies.
    pub fn open(&self, path: PathBuf) -> Result<(DocHandle, DocInfo), EngineError> {
        let (reply, result_rx) = mpsc::channel();
        self.tx
            .send(Request::Open { path, reply })
            .map_err(|_| EngineError::Disconnected)?;
        result_rx.recv().map_err(|_| EngineError::Disconnected)?
    }

    /// Makes `change` in `doc`'s file at `path` and reloads it under the same handle. Blocks
    /// until done, so call it from a worker.
    pub fn save(&self, doc: DocHandle, path: PathBuf, change: Change) -> Result<(), EngineError> {
        let (reply, result_rx) = mpsc::channel();
        self.tx
            .send(Request::Save {
                doc,
                path,
                change,
                reply,
            })
            .map_err(|_| EngineError::Disconnected)?;
        result_rx.recv().map_err(|_| EngineError::Disconnected)?
    }

    /// [`save`](Self::save) with highlights to add.
    pub fn save_highlights(
        &self,
        doc: DocHandle,
        path: PathBuf,
        highlights: Vec<Highlight>,
    ) -> Result<(), EngineError> {
        self.save(doc, path, Change::Add(highlights))
    }

    /// Closes a document opened with [`open`](Self::open), freeing it on the engine thread.
    pub fn close(&self, doc: DocHandle) {
        let _ = self.tx.send(Request::CloseDocument { doc });
    }

    /// Submits a render request and returns immediately; the result arrives on the returned
    /// receiver, which the caller should poll (e.g. with `try_recv()`) rather than block on,
    /// per `ui-egui.md`. Setting `cancel` lets a page that scrolled out of view be dropped
    /// before (or, if already rendering, after) the work is done. `invert` asks for the dark
    /// page mode, and `quarter_turns` turns the bitmap clockwise (the reader's own rotation);
    /// `target_width` is the width after turning.
    pub fn request_render(
        &self,
        doc: DocHandle,
        page_index: u32,
        target_width: u32,
        invert: Option<Inversion>,
        quarter_turns: u8,
        cancel: Arc<AtomicBool>,
    ) -> Receiver<Result<RenderedPage, EngineError>> {
        let (reply, result_rx) = mpsc::channel();
        let _ = self.tx.send(Request::RenderPage {
            doc,
            page_index,
            target_width,
            invert,
            quarter_turns,
            cancel,
            reply,
        });
        result_rx
    }

    /// Submits a search request and returns immediately; hits arrive one at a time on the
    /// returned receiver (performance.md: results stream in), followed by `SearchUpdate::Done`.
    /// Setting `cancel` stops the search, e.g. because the query changed again.
    pub fn request_search(
        &self,
        doc: DocHandle,
        query: String,
        cancel: Arc<AtomicBool>,
    ) -> Receiver<SearchUpdate> {
        let (reply, result_rx) = mpsc::channel();
        let _ = self.tx.send(Request::Search {
            doc,
            query,
            cancel,
            reply,
        });
        result_rx
    }

    /// Asks for the characters of `pages` without rendering them; they arrive together on the
    /// returned receiver. Setting `cancel` stops the reading.
    pub fn request_text(
        &self,
        doc: DocHandle,
        pages: Vec<u32>,
        cancel: Arc<AtomicBool>,
    ) -> Receiver<PagesText> {
        let (reply, result_rx) = mpsc::channel();
        let _ = self.tx.send(Request::Text {
            doc,
            pages,
            cancel,
            reply,
        });
        result_rx
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{minimal_pdf, try_engine, write_fixture};

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn opens_a_minimal_pdf_and_reports_its_page_count() {
        let handle = try_engine().expect("engine thread should start");
        let file = write_fixture(&minimal_pdf(1));

        let (_doc, info) = handle
            .open(file.path().to_owned())
            .expect("minimal PDF should open");
        assert_eq!(info.page_count, 1);
        assert_eq!(info.page_sizes, vec![(200.0, 260.0)]);
    }

    #[test]
    fn reports_an_error_for_a_missing_file() {
        let Some(handle) = try_engine() else { return };
        let result = handle.open(PathBuf::from("does-not-exist.pdf"));
        assert!(result.is_err());
    }
}
