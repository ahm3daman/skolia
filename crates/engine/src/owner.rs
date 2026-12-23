//! The Pdfium owner thread: what it can be asked, and the loop that answers.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;

use pdfium_render::prelude::*;

use crate::geometry::Frame;
use crate::{outline, render, save, search, text};
use crate::{
    BeforeReplace, Change, DocHandle, DocInfo, EngineError, Inversion, PagesText, RenderedPage,
    SearchUpdate,
};

pub(crate) enum Request {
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
        hide: Arc<HashSet<String>>,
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
        before_replace: BeforeReplace,
        reply: Sender<Result<(), EngineError>>,
    },
    CloseDocument {
        doc: DocHandle,
    },
}

/// Binds pdfium from `lib_path`, says on `ready` how that went, then answers requests until
/// every sender is gone.
pub(crate) fn run(
    lib_path: &Path,
    ready: &Sender<Result<(), EngineError>>,
    requests: Receiver<Request>,
) {
    let bindings = match Pdfium::bind_to_library(lib_path) {
        Ok(bindings) => bindings,
        Err(e) => {
            let _ = ready.send(Err(EngineError::LoadLibrary(e.to_string())));
            return;
        }
    };
    let pdfium = Pdfium::new(bindings);
    let _ = ready.send(Ok(()));

    let mut documents: HashMap<DocHandle, PdfDocument> = HashMap::new();
    // Saving only touches annotations, so these outlive it.
    let mut frames: HashMap<DocHandle, Vec<Option<Frame>>> = HashMap::new();
    let mut next_handle: DocHandle = 1;

    for request in requests {
        match request {
            Request::Open { path, reply } => {
                let result = pdfium
                    .load_pdf_from_file(&path, None)
                    .map_err(|e| EngineError::Open(e.to_string()))
                    .map(|doc| {
                        save::discard_backup(&path);
                        let (info, pages) = doc_info(&doc);
                        let handle = next_handle;
                        next_handle += 1;
                        documents.insert(handle, doc);
                        frames.insert(handle, pages);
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
                hide,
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
                    &hide,
                    frames.get(&doc).map_or(&[], Vec::as_slice),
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
                before_replace,
                reply,
            } => {
                let result =
                    save::save(&pdfium, &mut documents, doc, &path, &change, before_replace);
                let _ = reply.send(result);
            }
            Request::CloseDocument { doc } => {
                documents.remove(&doc);
                frames.remove(&doc);
            }
        }
    }
}

/// The document's basic facts, and how each page lies as displayed.
fn doc_info(doc: &PdfDocument) -> (DocInfo, Vec<Option<Frame>>) {
    let (page_sizes, frames) = doc
        .pages()
        .iter()
        .map(|page| (render::effective_size(&page), Frame::of(&page)))
        .unzip();
    let outline = outline::build_outline(doc.bookmarks().root());
    let info = DocInfo {
        page_count: doc.pages().len() as u32,
        page_sizes,
        outline,
        title: doc
            .metadata()
            .get(PdfDocumentMetadataTagType::Title)
            .map(|tag| tag.value().trim().to_owned())
            // "untitled" is what many tools write for none.
            .filter(|title| !title.is_empty() && !title.eq_ignore_ascii_case("untitled")),
    };
    (info, frames)
}
