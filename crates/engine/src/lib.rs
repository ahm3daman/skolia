//! The only crate that touches Pdfium. One owner thread; all access goes over a channel.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;

use pdfium_render::prelude::*;
use thiserror::Error;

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
}

/// One rendered page, as straight-alpha RGBA8 pixels.
pub struct RenderedPage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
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
        cancel: Arc<AtomicBool>,
        reply: Sender<Result<RenderedPage, EngineError>>,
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
                                    let info = DocInfo {
                                        page_count: doc.pages().len() as u32,
                                        page_sizes,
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
                            cancel,
                            reply,
                        } => {
                            if cancel.load(Ordering::Relaxed) {
                                continue; // no longer visible; don't spend time rendering it
                            }
                            let result = render_page(&documents, doc, page_index, target_width);
                            if !cancel.load(Ordering::Relaxed) {
                                let _ = reply.send(result);
                            }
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
    /// before (or, if already rendering, after) the work is done.
    pub fn request_render(
        &self,
        doc: DocHandle,
        page_index: u32,
        target_width: u32,
        cancel: Arc<AtomicBool>,
    ) -> Receiver<Result<RenderedPage, EngineError>> {
        let (reply, result_rx) = mpsc::channel();
        let _ = self.tx.send(Request::RenderPage {
            doc,
            page_index,
            target_width,
            cancel,
            reply,
        });
        result_rx
    }
}

fn render_page(
    documents: &HashMap<DocHandle, PdfDocument>,
    doc: DocHandle,
    page_index: u32,
    target_width: u32,
) -> Result<RenderedPage, EngineError> {
    let document = documents.get(&doc).ok_or(EngineError::UnknownDocument)?;
    let page = document
        .pages()
        .get(page_index as PdfPageIndex)
        .map_err(|e| EngineError::Render(e.to_string()))?;

    let (width_pts, height_pts) = effective_size(&page);
    let target_width = target_width.max(1) as i32;
    let aspect = height_pts / width_pts.max(1.0);
    let target_height = ((target_width as f32) * aspect).round().max(1.0) as i32;

    let bitmap = page
        .render(target_width, target_height, None)
        .map_err(|e| EngineError::Render(e.to_string()))?;

    Ok(RenderedPage {
        width: bitmap.width() as u32,
        height: bitmap.height() as u32,
        rgba: bitmap.as_rgba_bytes(),
    })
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

    /// A single page, `width` x `height` points, with its own `/Rotate` entry.
    fn rotated_page_pdf(width: u32, height: u32, rotate_degrees: u32) -> Vec<u8> {
        let dict = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Rotate {rotate_degrees} >>"
        );
        build_pdf(&[dict])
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
        let handle = EngineHandle::spawn(&pdfium_dll_path()).expect("engine thread should start");
        let file = write_fixture(&minimal_pdf(1));

        let (_doc, info) = handle
            .open(file.path().to_owned())
            .expect("minimal PDF should open");
        assert_eq!(info.page_count, 1);
        assert_eq!(info.page_sizes, vec![(200.0, 260.0)]);
    }

    #[test]
    fn reports_an_error_for_a_missing_file() {
        let handle = match EngineHandle::spawn(&pdfium_dll_path()) {
            Ok(h) => h,
            Err(_) => return, // pdfium.dll not present in this environment; see the ignored test above
        };
        let result = handle.open(PathBuf::from("does-not-exist.pdf"));
        assert!(result.is_err());
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn renders_a_page_to_the_requested_width() {
        let handle = EngineHandle::spawn(&pdfium_dll_path()).expect("engine thread should start");
        let file = write_fixture(&minimal_pdf(1));
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");

        let cancel = Arc::new(AtomicBool::new(false));
        let rx = handle.request_render(doc, 0, 400, cancel);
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
        let handle = EngineHandle::spawn(&pdfium_dll_path()).expect("engine thread should start");
        // A 200x260 portrait page rotated 90 degrees displays as 260x200 landscape.
        let file = write_fixture(&rotated_page_pdf(200, 260, 90));
        let (doc, info) = handle.open(file.path().to_owned()).expect("should open");
        assert_eq!(info.page_sizes, vec![(260.0, 200.0)]);

        let cancel = Arc::new(AtomicBool::new(false));
        let rx = handle.request_render(doc, 0, 520, cancel);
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
        let handle = EngineHandle::spawn(&pdfium_dll_path()).expect("engine thread should start");
        let file = write_fixture(&minimal_pdf(500));

        let start = Instant::now();
        let (doc, info) = handle
            .open(file.path().to_owned())
            .expect("500-page PDF should open");
        assert_eq!(info.page_count, 500);

        let cancel = Arc::new(AtomicBool::new(false));
        let rx = handle.request_render(doc, 0, 800, cancel);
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
}
