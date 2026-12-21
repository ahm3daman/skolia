//! The only crate that touches Pdfium. One owner thread; all access goes over a channel.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;

use pdfium_render::prelude::*;
use thiserror::Error;

mod dark;
mod geometry;
pub use dark::Inversion;

/// An error opening or reading a document through the engine thread.
#[derive(Debug, Error)]
pub enum EngineError {
    #[error("could not load pdfium library: {0}")]
    LoadLibrary(String),
    #[error("could not open document: {0}")]
    Open(String),
    #[error("could not render page: {0}")]
    Render(String),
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
    CloseDocument {
        doc: DocHandle,
    },
}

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
                                    let page_sizes = doc
                                        .pages()
                                        .iter()
                                        .map(|page| effective_size(&page))
                                        .collect();
                                    let outline = build_outline(doc.bookmarks().root());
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
                            let result = render_page(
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
                            search_document(&documents, doc, &query, &cancel, &reply);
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
}

/// Searches every page of `doc` for `query`, sending each hit as it's found and then `Done`.
/// Stops early if `cancel` is set or the receiving end has gone away.
///
/// shortcut: runs to completion (or cancellation) on the engine thread before the next queued
/// request (e.g. a render for the page the first hit just jumped to) is served, so a search on
/// a very large document can delay rendering until it finishes; the UI thread itself never
/// blocks. Upgrade by having the engine thread poll for waiting render requests between pages,
/// if a document large enough to make this noticeable shows up.
fn search_document(
    documents: &HashMap<DocHandle, PdfDocument>,
    doc: DocHandle,
    query: &str,
    cancel: &AtomicBool,
    reply: &Sender<SearchUpdate>,
) {
    let Some(document) = documents.get(&doc) else {
        let _ = reply.send(SearchUpdate::Done);
        return;
    };
    if query.is_empty() {
        let _ = reply.send(SearchUpdate::Done);
        return;
    }

    let options = PdfSearchOptions::new();
    for (page_index, page) in document.pages().iter().enumerate() {
        // No `Done` is sent on a cancelled return: dropping `reply` closes the channel, and
        // `SearchState::poll`'s `Disconnected` arm treats that the same as a cancel-ack.
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(text) = page.text() else { continue };
        let Ok(search) = text.search(query, &options) else {
            continue;
        };
        for segments in search.iter(PdfSearchDirection::SearchForward) {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let rects = segments
                .iter()
                .filter_map(|segment| geometry::shown_rect(&page, segment.bounds()))
                .collect();
            let hit = SearchHit {
                page_index: page_index as u32,
                rects,
            };
            if reply.send(SearchUpdate::Hit(hit)).is_err() {
                return;
            }
        }
    }
    let _ = reply.send(SearchUpdate::Done);
}

const MAX_BITMAP_SIDE: f32 = 8192.0;

fn render_page(
    documents: &HashMap<DocHandle, PdfDocument>,
    doc: DocHandle,
    page_index: u32,
    target_width: u32,
    invert: Option<Inversion>,
    quarter_turns: u8,
) -> Result<RenderedPage, EngineError> {
    let document = documents.get(&doc).ok_or(EngineError::UnknownDocument)?;
    let page = document
        .pages()
        .get(page_index as PdfPageIndex)
        .map_err(|e| EngineError::Render(e.to_string()))?;

    let (width_pts, height_pts) = effective_size(&page);
    let target_width = target_width.max(1) as i32;
    let aspect = height_pts / width_pts.max(1.0);
    // On its side, the bitmap's height is what becomes the requested width.
    let (target_width, target_height) = if quarter_turns % 2 == 1 {
        let across = (target_width as f32 / aspect.max(f32::EPSILON)).round();
        (across.max(1.0) as i32, target_width)
    } else {
        let down = (target_width as f32 * aspect).round();
        (target_width, down.max(1.0) as i32)
    };

    // Neither side may pass the usual GPU texture limit, however odd the page's shape.
    let shrink = (MAX_BITMAP_SIDE / target_width.max(target_height) as f32).min(1.0);
    let fit = |side: i32| ((side as f32 * shrink) as i32).max(1);
    let (target_width, target_height) = (fit(target_width), fit(target_height));

    let config = PdfRenderConfig::new().set_target_size(target_width, target_height);
    let bitmap = page
        .render_with_config(&config)
        .map_err(|e| EngineError::Render(e.to_string()))?;
    let mut rgba = bitmap.as_rgba_bytes();
    if let Some(levels) = invert {
        dark::invert(&page, &config, &mut rgba, bitmap.width() as usize, levels);
    }

    let (width, rgba) = geometry::turn(rgba, bitmap.width() as usize, quarter_turns);
    let height = (rgba.len() / 4 / width.max(1)) as u32;
    Ok(RenderedPage {
        width: width as u32,
        height,
        rgba,
        links: page_links(&page),
    })
}

/// The page's links that resolve to a page of this document. Web and other-file links are left
/// out: the app never goes online.
///
/// shortcut: the destination's position within its page is ignored.
fn page_links(page: &PdfPage) -> Vec<PageLink> {
    let mut links = Vec::new();
    for link in page.links().iter() {
        // Any other kind of action is skipped outright: pdfium would report a link to another
        // file's page number as a destination in this one.
        let target = match link.action() {
            Some(action) => action
                .as_local_destination_action()
                .and_then(|a| a.destination().ok())
                .and_then(|dest| dest.page_index().ok()),
            None => link.destination().and_then(|dest| dest.page_index().ok()),
        }
        .and_then(|idx| u32::try_from(idx).ok());
        let (Some(page_index), Ok(rect)) = (target, link.rect()) else {
            continue;
        };
        let Some(rect) = geometry::shown_rect(page, rect) else {
            continue;
        };
        let link = PageLink { rect, page_index };
        // pdfium-render's iterator repeats a link when other annotations precede it.
        if !links.contains(&link) {
            links.push(link);
        }
    }
    links
}

/// Walks a bookmark level (one node plus its `next_sibling()` chain), recursing into each
/// node's children. Guards against a cyclic bookmark graph (seen in some malformed PDFs) with
/// a `visited` set, since `PdfBookmark` itself is just an opaque, cheaply-compared handle.
/// Outline trees are shallow in practice (a handful of levels); this is just a backstop against
/// a pathologically deep one, same spirit as `visited` below.
const MAX_OUTLINE_DEPTH: u32 = 64;

fn build_outline(first: Option<PdfBookmark>) -> Vec<OutlineNode> {
    let mut visited = HashSet::new();
    build_outline_level(first, &mut visited, 0)
}

/// Walks one bookmark level (`first` plus its `next_sibling()` chain), recursing into each
/// node's children. `visited` is shared across the *whole* walk (not just one level), and
/// `depth` is capped, so a cyclic or pathologically deep bookmark graph (seen in some malformed
/// PDFs) can't recurse forever — `PdfBookmark` is just an opaque, cheaply-compared handle, so
/// checking it costs nothing a real reader wouldn't already pay for next_sibling()/first_child().
fn build_outline_level<'a>(
    first: Option<PdfBookmark<'a>>,
    visited: &mut HashSet<PdfBookmark<'a>>,
    depth: u32,
) -> Vec<OutlineNode> {
    if depth >= MAX_OUTLINE_DEPTH {
        return Vec::new();
    }
    let mut nodes = Vec::new();
    let mut next = first;
    while let Some(bookmark) = next {
        if !visited.insert(bookmark.clone()) {
            break;
        }
        let title = bookmark.title().unwrap_or_default();
        // A bookmark's target is either a direct /Dest, or (per FPDFBookmark_GetDest's own doc
        // comment) a /GoTo action's /D, checked first since a bookmark with an action has no
        // /Dest of its own.
        let action_page_index = bookmark.action().and_then(|action| {
            action
                .as_local_destination_action()
                .and_then(|a| a.destination().ok())
                .and_then(|dest| dest.page_index().ok())
        });
        let page_index = action_page_index
            .or_else(|| {
                bookmark
                    .destination()
                    .and_then(|dest| dest.page_index().ok())
            })
            .and_then(|idx| u32::try_from(idx).ok());
        let children = build_outline_level(bookmark.first_child(), visited, depth + 1);
        next = bookmark.next_sibling();
        nodes.push(OutlineNode {
            title,
            page_index,
            children,
        });
    }
    nodes
}

/// A page's width and height in PDF points as it is actually displayed. Pdfium's own
/// `FPDF_GetPageWidthF`/`FPDF_GetPageHeightF` already account for the page's `/Rotate`
/// entry (its header says so explicitly), so no manual swap is needed even for a page
/// rotated 90 or 270 degrees.
fn effective_size(page: &PdfPage) -> (f32, f32) {
    (page.width().value, page.height().value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::{Duration, Instant};

    /// The one engine every test shares: Pdfium can only be initialised once per process.
    fn engine() -> EngineHandle {
        try_engine().expect("engine thread should start")
    }

    /// `engine`, or `None` where pdfium.dll is missing.
    fn try_engine() -> Option<EngineHandle> {
        static ENGINE: std::sync::OnceLock<Option<EngineHandle>> = std::sync::OnceLock::new();
        ENGINE
            .get_or_init(|| EngineHandle::spawn(&pdfium_dll_path()).ok())
            .clone()
    }

    /// A hand-built PDF whose pages are given by `page_dicts` (one `/Page` dict body each,
    /// without its enclosing `<<`/`>>`... no, *with* them, e.g. `"<< /Type /Page ... >>"`),
    /// with correct xref offsets computed at runtime so the fixture can't drift out of sync
    /// with itself.
    fn build_pdf(page_dicts: &[String]) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0usize]; // object 0 is the free-list head

        let push_object = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &str| {
            let id = offsets.len();
            offsets.push(out.len());
            out.extend(format!("{id} 0 obj\n{body}\nendobj\n").into_bytes());
        };

        // Object 1: catalog. Object 2: page tree. Objects 3..: one per page.
        push_object(&mut out, &mut offsets, "<< /Type /Catalog /Pages 2 0 R >>");
        let kids: String = (0..page_dicts.len())
            .map(|i| format!("{} 0 R", i + 3))
            .collect::<Vec<_>>()
            .join(" ");
        push_object(
            &mut out,
            &mut offsets,
            &format!(
                "<< /Type /Pages /Kids [{kids}] /Count {} >>",
                page_dicts.len()
            ),
        );
        for dict in page_dicts {
            push_object(&mut out, &mut offsets, dict);
        }

        let xref_offset = out.len();
        out.extend(format!("xref\n0 {}\n", offsets.len()).into_bytes());
        out.extend(b"0000000000 65535 f \n");
        for &offset in &offsets[1..] {
            out.extend(format!("{offset:010} 00000 n \n").into_bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF",
                offsets.len(),
                xref_offset
            )
            .into_bytes(),
        );

        out
    }

    /// A PDF of `page_count` identical, unrotated 200x260-point pages.
    fn minimal_pdf(page_count: u32) -> Vec<u8> {
        let dict = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] >>".to_string();
        build_pdf(&vec![dict; page_count as usize])
    }

    /// A 100x100-point page with a black square, and a red 1x1 image stretched over `image`
    /// (a `cm` matrix). `extra` goes into the page dictionary.
    fn picture_pdf(image: &str, extra: &str) -> Vec<u8> {
        let content = format!("0 0 0 rg 10 70 20 20 re f q {image} cm /Im0 Do Q");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] {extra} \
                 /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>"
            ),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ),
            "<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceRGB \
             /BitsPerComponent 8 /Filter /ASCIIHexDecode /Length 7 >>\nstream\nFF0000>\nendstream"
                .to_string(),
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).into_bytes());
        }
        let xref = out.len();
        out.extend(b"xref\n0 6\n0000000000 65535 f \n");
        for offset in offsets {
            out.extend(format!("{offset:010} 00000 n \n").into_bytes());
        }
        out.extend(
            format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF").into_bytes(),
        );
        out
    }

    /// Renders `pdf` dark at 100x100 and returns the RGB at each of `points` (from top-left).
    fn dark_pixels(pdf: &[u8], points: &[(usize, usize)]) -> Vec<[u8; 3]> {
        let handle = engine();
        let file = write_fixture(pdf);
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");
        let levels = Inversion {
            background: 30,
            foreground: 210,
        };
        let page = handle
            .request_render(
                doc,
                0,
                100,
                Some(levels),
                0,
                Arc::new(AtomicBool::new(false)),
            )
            .recv()
            .expect("engine should reply")
            .expect("should render");
        points
            .iter()
            .map(|&(x, y)| {
                let i = (y * page.width as usize + x) * 4;
                [page.rgba[i], page.rgba[i + 1], page.rgba[i + 2]]
            })
            .collect()
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_dark_render_flips_the_page_but_not_its_pictures() {
        // The picture covers x 60..90, y 10..40 from the bottom.
        let pdf = picture_pdf("30 0 0 30 60 10", "");
        assert_eq!(
            dark_pixels(&pdf, &[(5, 50), (20, 20), (75, 75)]),
            [[30, 30, 30], [210, 210, 210], [255, 0, 0]]
        );
        // Turned a quarter clockwise, the picture is in the bottom-left.
        let rotated = picture_pdf("30 0 0 30 60 10", "/Rotate 90");
        assert_eq!(
            dark_pixels(&rotated, &[(25, 75), (75, 75)]),
            [[255, 0, 0], [30, 30, 30]]
        );
        // Cropped to x 10..100, y 0..90, everything scales up and shifts.
        let cropped = picture_pdf("30 0 0 30 60 10", "/CropBox [10 0 100 90]");
        assert_eq!(
            dark_pixels(&cropped, &[(75, 75), (30, 75)]),
            [[255, 0, 0], [30, 30, 30]]
        );
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_full_page_scan_is_darkened_and_keeps_its_hue() {
        let pdf = picture_pdf("100 0 0 100 0 0", "");
        // Pure red flips to itself in lightness, then lands on the dark levels.
        assert_eq!(dark_pixels(&pdf, &[(50, 50)]), [[210, 30, 30]]);
    }

    #[test]
    #[ignore = "timing; run with --release --nocapture"]
    fn times_a_dark_render_at_the_largest_tile_width() {
        let handle = engine();
        let file = write_fixture(&picture_pdf("30 0 0 30 60 10", ""));
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");
        for invert in [
            None,
            Some(Inversion {
                background: 30,
                foreground: 210,
            }),
        ] {
            let start = Instant::now();
            handle
                .request_render(doc, 0, 4096, invert, 0, Arc::new(AtomicBool::new(false)))
                .recv()
                .expect("engine should reply")
                .expect("should render");
            println!("dark={} {:?}", invert.is_some(), start.elapsed());
        }
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_quarter_turn_keeps_the_requested_width_and_swaps_the_shape() {
        let handle = engine();
        let file = write_fixture(&minimal_pdf(1));
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");
        let page = handle
            .request_render(doc, 0, 520, None, 1, Arc::new(AtomicBool::new(false)))
            .recv()
            .expect("engine should reply")
            .expect("should render");
        // 200x260 points on its side is 260x200.
        assert_eq!((page.width, page.height), (520, 400));
        assert_eq!(page.rgba.len(), 520 * 400 * 4);
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_link_on_a_cropped_rotated_page_is_where_it_is_displayed() {
        let page = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] \
                    /CropBox [20 30 180 230] /Rotate 90 /Annots [<< /Type /Annot \
                    /Subtype /Link /Rect [30 200 70 220] /Dest [3 0 R /Fit] >>] >>";
        let handle = engine();
        let file = write_fixture(&build_pdf(&[page.to_string()]));
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");
        let rendered = handle
            .request_render(doc, 0, 100, None, 0, Arc::new(AtomicBool::new(false)))
            .recv()
            .expect("engine should reply")
            .expect("should render");
        // Cropped, the link is x 10..50, y 170..190 on a 160x200 page; turned clockwise
        // that page is 200x160 and the link runs down its right side.
        assert_eq!(rendered.links[0].rect, (170.0, 110.0, 190.0, 150.0));
    }

    /// A single page, `width` x `height` points, with its own `/Rotate` entry.
    fn rotated_page_pdf(width: u32, height: u32, rotate_degrees: u32) -> Vec<u8> {
        let dict = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Rotate {rotate_degrees} >>"
        );
        build_pdf(&[dict])
    }

    /// A single Letter-size page whose content stream prints "hello world" in a base-14 font
    /// (no embedding needed), for exercising text search.
    fn text_pdf() -> Vec<u8> {
        text_pdf_rotated(0)
    }

    /// A single-page PDF whose bookmark tree is cyclic across *levels*, not just siblings:
    /// "Section A1"'s `/First` points back up to its own parent, "Chapter A", rather than to
    /// a sibling. A cycle guard that only covers one level's sibling chain (not the whole walk)
    /// would recurse into this forever.
    fn cyclic_outline_pdf() -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0usize];

        let push_object = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &str| {
            let id = offsets.len();
            offsets.push(out.len());
            out.extend(format!("{id} 0 obj\n{body}\nendobj\n").into_bytes());
        };

        // 1: catalog, 2: page tree, 3: page, 4: outline root, 5: Chapter A, 6: Section A1
        // (whose /First points back to Chapter A, object 5).
        push_object(
            &mut out,
            &mut offsets,
            "<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R >>",
        );
        push_object(
            &mut out,
            &mut offsets,
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        );
        push_object(
            &mut out,
            &mut offsets,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] >>",
        );
        push_object(
            &mut out,
            &mut offsets,
            "<< /Type /Outlines /First 5 0 R /Last 5 0 R /Count 1 >>",
        );
        push_object(
            &mut out,
            &mut offsets,
            "<< /Title (Chapter A) /Parent 4 0 R /First 6 0 R /Last 6 0 R /Count 1 \
             /Dest [3 0 R /Fit] >>",
        );
        push_object(
            &mut out,
            &mut offsets,
            "<< /Title (Section A1) /Parent 5 0 R /First 5 0 R /Last 5 0 R /Count 1 \
             /Dest [3 0 R /Fit] >>",
        );

        let xref_offset = out.len();
        out.extend(format!("xref\n0 {}\n", offsets.len()).into_bytes());
        out.extend(b"0000000000 65535 f \n");
        for &offset in &offsets[1..] {
            out.extend(format!("{offset:010} 00000 n \n").into_bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF",
                offsets.len(),
                xref_offset
            )
            .into_bytes(),
        );

        out
    }

    /// A 3-page PDF with a two-level `/Outlines` tree: "Chapter 1" (-> page 0) with a child
    /// "Section 1.1" (-> page 1), and a sibling "Chapter 2" (-> page 2, via a `/GoTo` action
    /// rather than a direct `/Dest`, like Chapter 1 uses).
    fn outline_pdf() -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0usize];

        let push_object = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &str| {
            let id = offsets.len();
            offsets.push(out.len());
            out.extend(format!("{id} 0 obj\n{body}\nendobj\n").into_bytes());
        };

        // 1: catalog, 2: page tree, 3-5: pages, 6: outline root, 7: Chapter 1, 8: Section 1.1,
        // 9: Chapter 2's /GoTo action, 10: Chapter 2.
        push_object(
            &mut out,
            &mut offsets,
            "<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R >>",
        );
        push_object(
            &mut out,
            &mut offsets,
            "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>",
        );
        for _ in 0..3 {
            push_object(
                &mut out,
                &mut offsets,
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] >>",
            );
        }
        push_object(
            &mut out,
            &mut offsets,
            "<< /Type /Outlines /First 7 0 R /Last 10 0 R /Count 2 >>",
        );
        push_object(
            &mut out,
            &mut offsets,
            "<< /Title (Chapter 1) /Parent 6 0 R /Next 10 0 R /First 8 0 R /Last 8 0 R \
             /Count 1 /Dest [3 0 R /Fit] >>",
        );
        push_object(
            &mut out,
            &mut offsets,
            "<< /Title (Section 1.1) /Parent 7 0 R /Dest [4 0 R /Fit] >>",
        );
        push_object(&mut out, &mut offsets, "<< /S /GoTo /D [5 0 R /Fit] >>");
        push_object(
            &mut out,
            &mut offsets,
            "<< /Title (Chapter 2) /Parent 6 0 R /Prev 7 0 R /A 9 0 R >>",
        );

        let xref_offset = out.len();
        out.extend(format!("xref\n0 {}\n", offsets.len()).into_bytes());
        out.extend(b"0000000000 65535 f \n");
        for &offset in &offsets[1..] {
            out.extend(format!("{offset:010} 00000 n \n").into_bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF",
                offsets.len(),
                xref_offset
            )
            .into_bytes(),
        );

        out
    }

    /// `text_pdf`, with the page additionally carrying a `/Rotate` entry — for checking whether
    /// a search hit's rect is reported in the page's own (unrotated) content-stream space or
    /// already rotated to match the displayed orientation.
    fn text_pdf_rotated(rotate_degrees: u32) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0usize];

        let push_object = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &str| {
            let id = offsets.len();
            offsets.push(out.len());
            out.extend(format!("{id} 0 obj\n{body}\nendobj\n").into_bytes());
        };

        let content = "BT /F1 24 Tf 72 700 Td (hello world) Tj ET";
        push_object(&mut out, &mut offsets, "<< /Type /Catalog /Pages 2 0 R >>");
        push_object(
            &mut out,
            &mut offsets,
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        );
        push_object(
            &mut out,
            &mut offsets,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Rotate {rotate_degrees} \
                 /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>"
            ),
        );
        push_object(
            &mut out,
            &mut offsets,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        );
        push_object(
            &mut out,
            &mut offsets,
            &format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ),
        );

        let xref_offset = out.len();
        out.extend(format!("xref\n0 {}\n", offsets.len()).into_bytes());
        out.extend(b"0000000000 65535 f \n");
        for &offset in &offsets[1..] {
            out.extend(format!("{offset:010} 00000 n \n").into_bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF",
                offsets.len(),
                xref_offset
            )
            .into_bytes(),
        );

        out
    }

    fn pdfium_dll_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/pdfium.dll")
    }

    fn write_fixture(bytes: &[u8]) -> tempfile::NamedTempFile {
        let mut file = tempfile::NamedTempFile::new().expect("temp file");
        file.write_all(bytes).expect("write fixture");
        file
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn opens_a_minimal_pdf_and_reports_its_page_count() {
        let handle = engine();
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

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn renders_a_page_to_the_requested_width() {
        let handle = engine();
        let file = write_fixture(&minimal_pdf(1));
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");

        let cancel = Arc::new(AtomicBool::new(false));
        let rx = handle.request_render(doc, 0, 400, None, 0, cancel);
        let page = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("should receive a render result")
            .expect("render should succeed");

        assert_eq!(page.width, 400);
        // Page is 200x260 points, so width:height stays 200:260 at any target width.
        assert_eq!(page.height, 520);
        assert_eq!(page.rgba.len(), (page.width * page.height * 4) as usize);
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn renders_a_90_degree_rotated_page_at_the_swapped_aspect_ratio() {
        let handle = engine();
        // A 200x260 portrait page rotated 90 degrees displays as 260x200 landscape.
        let file = write_fixture(&rotated_page_pdf(200, 260, 90));
        let (doc, info) = handle.open(file.path().to_owned()).expect("should open");
        assert_eq!(info.page_sizes, vec![(260.0, 200.0)]);

        let cancel = Arc::new(AtomicBool::new(false));
        let rx = handle.request_render(doc, 0, 520, None, 0, cancel);
        let page = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("should receive a render result")
            .expect("render should succeed");

        // Width:height should follow the rotated (landscape) aspect ratio, 260:200, not the
        // page's raw, unrotated MediaBox aspect ratio of 200:260.
        assert_eq!(page.width, 520);
        assert_eq!(page.height, 400);
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; perf measurement, not a correctness check"]
    fn opens_and_renders_the_first_page_of_a_500_page_document_under_a_second() {
        let handle = engine();
        let file = write_fixture(&minimal_pdf(500));

        let start = Instant::now();
        let (doc, info) = handle
            .open(file.path().to_owned())
            .expect("500-page PDF should open");
        assert_eq!(info.page_count, 500);

        let cancel = Arc::new(AtomicBool::new(false));
        let rx = handle.request_render(doc, 0, 800, None, 0, cancel);
        let _page = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("should receive a render result")
            .expect("render should succeed");
        let elapsed = start.elapsed();
        eprintln!("open + first page render of a 500-page doc: {elapsed:?}");

        // performance.md: first page visible in under 1s.
        assert!(
            elapsed < Duration::from_secs(1),
            "open + first page render took {elapsed:?}, budget is 1s"
        );
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn search_finds_text_and_reports_its_page_and_rect() {
        let handle = engine();
        let file = write_fixture(&text_pdf());
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");

        let cancel = Arc::new(AtomicBool::new(false));
        let rx = handle.request_search(doc, "world".to_string(), cancel);

        let mut hits = Vec::new();
        while let SearchUpdate::Hit(hit) = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("should receive a search update")
        {
            hits.push(hit);
        }

        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page_index, 0);
        assert_eq!(hits[0].rects.len(), 1);
        let (left, bottom, right, top) = hits[0].rects[0];
        assert!(right > left, "match should have positive width");
        assert!(top > bottom, "match should have positive height");
        // The content stream places the baseline at y=700 with `BT /F1 24 Tf 72 700 Td`, and
        // "world" starts only after "hello " (about 57pt at 24pt Helvetica), so a correct rect
        // sits close to that baseline and well clear of the left margin.
        assert!(
            (680.0..=715.0).contains(&bottom),
            "bottom {bottom} should be near the y=700 baseline"
        );
        assert!(
            left > 72.0 + 40.0,
            "left {left} should start after \"hello \", not at the line's own left margin"
        );
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn search_hit_rect_on_a_rotated_page_is_where_the_text_is_displayed() {
        let handle = engine();
        let unrotated = write_fixture(&text_pdf_rotated(0));
        let rotated = write_fixture(&text_pdf_rotated(90));

        let (doc_a, _) = handle
            .open(unrotated.path().to_owned())
            .expect("should open");
        let (doc_b, _) = handle.open(rotated.path().to_owned()).expect("should open");

        let find = |doc: DocHandle| {
            let cancel = Arc::new(AtomicBool::new(false));
            let rx = handle.request_search(doc, "world".to_string(), cancel);
            let mut hits = Vec::new();
            while let SearchUpdate::Hit(hit) = rx
                .recv_timeout(Duration::from_secs(5))
                .expect("should receive a search update")
            {
                hits.push(hit);
            }
            hits
        };

        let unrotated_hits = find(doc_a);
        let rotated_hits = find(doc_b);

        assert_eq!(unrotated_hits.len(), 1);
        assert_eq!(rotated_hits.len(), 1);
        // /Rotate 90 turns the 612x792 page clockwise, so what ran along the top of the page
        // now runs down its right side.
        let (l, bottom, r, top) = unrotated_hits[0].rects[0];
        let expected = [bottom, 612.0 - r, top, 612.0 - l];
        let (l, bottom, r, top) = rotated_hits[0].rects[0];
        for (got, want) in [l, bottom, r, top].into_iter().zip(expected) {
            assert!((got - want).abs() < 0.3, "{got} vs {want}");
        }
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn outline_reports_titles_pages_and_nesting() {
        let handle = engine();
        let file = write_fixture(&outline_pdf());
        let (_doc, info) = handle.open(file.path().to_owned()).expect("should open");

        assert_eq!(info.outline.len(), 2, "two top-level chapters");

        let chapter1 = &info.outline[0];
        assert_eq!(chapter1.title, "Chapter 1");
        assert_eq!(chapter1.page_index, Some(0));
        assert_eq!(chapter1.children.len(), 1);
        assert_eq!(chapter1.children[0].title, "Section 1.1");
        assert_eq!(chapter1.children[0].page_index, Some(1));
        assert!(chapter1.children[0].children.is_empty());

        let chapter2 = &info.outline[1];
        assert_eq!(chapter2.title, "Chapter 2");
        // Reached via a /GoTo action rather than a direct /Dest, same as a real reader resolves.
        assert_eq!(chapter2.page_index, Some(2));
        assert!(chapter2.children.is_empty());
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_rendered_page_reports_its_internal_links_once_each() {
        let annot = |rect: &str, rest: &str| {
            format!("<< /Type /Annot /Subtype /Link /Rect [{rect}] {rest} >>")
        };
        let first = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] /Annots [\
             << /Type /Annot /Subtype /Text /Rect [0 0 5 5] >> {} {} {} {}] >>",
            annot("10 200 60 220", "/Dest [4 0 R /Fit]"),
            annot("10 100 60 120", "/A << /S /GoTo /D [4 0 R /Fit] >>"),
            annot("10 50 60 70", "/A << /S /URI /URI (https://example.com) >>"),
            annot(
                "10 20 60 40",
                "/A << /S /GoToR /F (other.pdf) /D [0 /Fit] >>"
            ),
        );
        let second = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] >>".to_string();
        let handle = engine();
        let file = write_fixture(&build_pdf(&[first, second]));
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");

        let rendered = handle
            .request_render(doc, 0, 100, None, 0, Arc::new(AtomicBool::new(false)))
            .recv()
            .expect("engine should reply")
            .expect("should render");

        let link = |bottom, top| PageLink {
            rect: (10.0, bottom, 60.0, top),
            page_index: 1,
        };
        assert_eq!(rendered.links, vec![link(200.0, 220.0), link(100.0, 120.0)]);
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_cyclic_bookmark_graph_does_not_hang_or_overflow() {
        let handle = engine();
        let file = write_fixture(&cyclic_outline_pdf());
        // If build_outline's cycle guard didn't cover the whole walk (just one level's
        // siblings), this would recurse forever and the test would hang rather than fail.
        let (_doc, info) = handle.open(file.path().to_owned()).expect("should open");
        assert_eq!(info.outline.len(), 1);
        assert_eq!(info.outline[0].title, "Chapter A");
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_document_with_no_bookmarks_reports_an_empty_outline() {
        let handle = engine();
        let file = write_fixture(&minimal_pdf(2));
        let (_doc, info) = handle.open(file.path().to_owned()).expect("should open");
        assert!(info.outline.is_empty());
    }

    #[test]
    fn search_on_an_unknown_document_sends_done_immediately() {
        let Some(handle) = try_engine() else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = handle.request_search(999, "anything".to_string(), cancel); // never opened
        let update = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("should reply");
        assert!(matches!(update, SearchUpdate::Done));
    }
}
