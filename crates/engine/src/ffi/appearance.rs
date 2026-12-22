//! What `pdfium-render` cannot set on an annotation: an appearance stream of our own (ADR-0006,
//! ADR-0007), a text box's `/DA`, an ink annotation's strokes (ADR-0003) and a line width. It
//! takes a second pass over the saved bytes, which opens them again to reach the annotations.

use std::os::raw::{c_int, c_ulong, c_void};

use pdfium_render::prelude::*;

use crate::annots::Unfinished;
use crate::EngineError;

/// How another editor should draw the text if it draws it again. Required for a free text
/// annotation.
const DEFAULT_APPEARANCE: &str = "/Helv 12 Tf 0 g";
/// `FPDF_ANNOT_APPEARANCEMODE_NORMAL`.
const NORMAL: c_int = 0;
/// `FPDF_ANNOT`: draw the page's annotations too.
const WITH_ANNOTATIONS: c_int = 0x01;

/// What is left to do to one annotation.
pub(crate) enum Finish {
    /// A text box's drawing, in the page's content space.
    Lettering(String),
    /// An underline's or strike-out's drawing, in the page's content space.
    Lines(String),
    /// A line width and, for ink, its strokes in the page's content space. Pdfium then draws the
    /// appearance.
    Pen {
        width: f32,
        strokes: Vec<Vec<(f32, f32)>>,
    },
}

/// Where `FPDF_SaveAsCopy` writes to.
#[repr(C)]
struct Sink {
    /// First, so that Pdfium's pointer to it is a pointer to the whole.
    base: FPDF_FILEWRITE,
    bytes: Vec<u8>,
}

unsafe extern "C" fn write_block(
    this: *mut FPDF_FILEWRITE,
    data: *const c_void,
    size: c_ulong,
) -> c_int {
    if size > 0 {
        // SAFETY: `this` is the pointer to a whole `Sink` given to `FPDF_SaveAsCopy` below, and
        // Pdfium passes `size` readable bytes at `data`.
        unsafe {
            let sink = &mut *this.cast::<Sink>();
            let block = std::slice::from_raw_parts(data.cast::<u8>(), size as usize);
            sink.bytes.extend_from_slice(block);
        }
    }
    1
}

/// Does what is left to one annotation of the open `document`.
///
/// # Safety
/// `document` must be a live document of `pdfium`, used on this thread only.
unsafe fn finish_one(
    bindings: &dyn PdfiumLibraryBindings,
    document: FPDF_DOCUMENT,
    one: &Unfinished,
) -> bool {
    let set_stream = |annot, stream: &str| {
        let stream: Vec<u16> = stream.encode_utf16().chain([0]).collect();
        // SAFETY: `annot` is the live handle below, and `stream` is NUL-terminated and outlives
        // the call that reads it.
        unsafe {
            bindings.is_true(bindings.FPDFAnnot_SetAP(
                annot,
                NORMAL,
                stream.as_ptr() as FPDF_WIDESTRING,
            ))
        }
    };
    // SAFETY: `document` is live (see above); each handle is checked for null before use and
    // closed here. The points passed in outlive the calls that read them.
    unsafe {
        let page = bindings.FPDF_LoadPage(document, one.page_index as c_int);
        if page.is_null() {
            return false;
        }
        let mut done = false;
        let annot = bindings.FPDFPage_GetAnnot(page, one.annot_index as c_int);
        if !annot.is_null() {
            done = match &one.finish {
                Finish::Lettering(stream) => {
                    set_stream(annot, stream)
                        && bindings.is_true(bindings.FPDFAnnot_SetStringValue_str(
                            annot,
                            "DA",
                            DEFAULT_APPEARANCE,
                        ))
                }
                Finish::Lines(stream) => set_stream(annot, stream),
                Finish::Pen { width, strokes } => {
                    bindings.is_true(bindings.FPDFAnnot_SetBorder(annot, 0.0, 0.0, *width))
                        && strokes.iter().all(|stroke| {
                            let points: Vec<FS_POINTF> =
                                stroke.iter().map(|&(x, y)| FS_POINTF { x, y }).collect();
                            bindings.FPDFAnnot_AddInkStroke(
                                annot,
                                points.as_ptr(),
                                points.len() as _,
                            ) >= 0
                        })
                }
            };
            bindings.FPDFPage_CloseAnnot(annot);
        }
        if done && matches!(one.finish, Finish::Pen { .. }) {
            // Pdfium writes the appearance when the page is drawn, at any size (ADR-0007).
            let bitmap = bindings.FPDFBitmap_Create(8, 8, 0);
            done = !bitmap.is_null();
            if done {
                bindings.FPDF_RenderPageBitmap(bitmap, page, 0, 0, 8, 8, 0, WITH_ANNOTATIONS);
                bindings.FPDFBitmap_Destroy(bitmap);
            }
        }
        bindings.FPDF_ClosePage(page);
        done
    }
}

/// The PDF `pdf` with what is left done to its annotations.
pub(crate) fn finish(
    pdfium: &Pdfium,
    pdf: &[u8],
    unfinished: &[Unfinished],
) -> Result<Vec<u8>, EngineError> {
    let bindings = pdfium.bindings();
    let failed = || EngineError::Save("could not draw the annotation".into());
    // SAFETY: the document is checked for null before use, stays on this thread, and is closed
    // here, before `pdf` (which it reads from) can go away. `sink` outlives the save that writes
    // into it.
    unsafe {
        let document = bindings.FPDF_LoadMemDocument64(pdf, None);
        if document.is_null() {
            return Err(failed());
        }
        let mut sink = Sink {
            base: FPDF_FILEWRITE {
                version: 1,
                WriteBlock: Some(write_block),
            },
            bytes: Vec::new(),
        };
        let written = unfinished
            .iter()
            .all(|one| finish_one(bindings, document, one))
            && bindings.is_true(bindings.FPDF_SaveAsCopy(
                document,
                (&raw mut sink).cast::<FPDF_FILEWRITE>(),
                0,
            ));
        bindings.FPDF_CloseDocument(document);
        written.then_some(sink.bytes).ok_or_else(failed)
    }
}
