//! The only crate that touches Pdfium. One owner thread; all access goes over a channel.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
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
    #[error("engine thread is gone")]
    Disconnected,
}

/// Basic facts about an opened document.
#[derive(Debug, Clone, Copy)]
pub struct DocInfo {
    pub page_count: u32,
}

enum Request {
    Open {
        path: PathBuf,
        reply: Sender<Result<DocInfo, EngineError>>,
    },
}

/// Handle to the Pdfium owner thread. Cheap to clone; every call blocks on a reply.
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

                for request in rx {
                    match request {
                        Request::Open { path, reply } => {
                            let result = pdfium
                                .load_pdf_from_file(&path, None)
                                .map(|doc| DocInfo {
                                    page_count: doc.pages().len() as u32,
                                })
                                .map_err(|e| EngineError::Open(e.to_string()));
                            let _ = reply.send(result);
                        }
                    }
                }
            })
            .map_err(|e| EngineError::LoadLibrary(e.to_string()))?;

        ready_rx.recv().map_err(|_| EngineError::Disconnected)??;

        Ok(Self { tx })
    }

    /// Opens `path` and returns its page count. Blocks until the engine thread replies.
    pub fn open(&self, path: PathBuf) -> Result<DocInfo, EngineError> {
        let (reply, result_rx) = mpsc::channel();
        self.tx
            .send(Request::Open { path, reply })
            .map_err(|_| EngineError::Disconnected)?;
        result_rx.recv().map_err(|_| EngineError::Disconnected)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A hand-built single-page PDF, with correct xref offsets computed at runtime
    /// so the fixture can't drift out of sync with itself.
    fn minimal_one_page_pdf() -> Vec<u8> {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>",
        ];

        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0usize]; // object 0 is the free-list head

        for (i, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{}\nendobj\n", i + 1, body).into_bytes());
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

    fn pdfium_dll_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/pdfium.dll")
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn opens_a_minimal_pdf_and_reports_its_page_count() {
        let handle = EngineHandle::spawn(&pdfium_dll_path()).expect("engine thread should start");

        let mut file = tempfile::NamedTempFile::new().expect("temp file");
        file.write_all(&minimal_one_page_pdf())
            .expect("write fixture");

        let info = handle
            .open(file.path().to_owned())
            .expect("minimal PDF should open");
        assert_eq!(info.page_count, 1);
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
}
