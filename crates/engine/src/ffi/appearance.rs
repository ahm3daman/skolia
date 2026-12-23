//! What `pdfium-render` cannot set on an annotation: an appearance stream of our own (ADR-0006,
//! ADR-0007), a text box's `/DA`, an ink annotation's strokes and drawing (ADR-0009) and a line
//! width. It takes a second pass over the saved bytes, which opens them again to reach the
//! annotations.

use std::os::raw::{c_int, c_ulong, c_void};

use pdfium_render::prelude::*;

use super::ink;
use crate::annots::{InkStroke, Unfinished};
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
    /// A square's line width. Pdfium then draws the appearance.
    Border(f32),
    /// An ink annotation's name, strokes and drawing, in the page's content space.
    Ink(Box<InkStroke>),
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

/// Does what is left to one annotation of the open `page`.
///
/// # Safety
/// `page` must be a live page of `bindings`' library, used on this thread only.
unsafe fn finish_one(
    bindings: &dyn PdfiumLibraryBindings,
    page: FPDF_PAGE,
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
    // SAFETY: `page` is live (see above); each handle is checked for null before use and closed
    // here.
    unsafe {
        let annot = bindings.FPDFPage_GetAnnot(page, one.annot_index as c_int);
        if annot.is_null() {
            return false;
        }
        let mut done = match &one.finish {
            Finish::Lettering(stream) => {
                set_stream(annot, stream)
                    && bindings.is_true(bindings.FPDFAnnot_SetStringValue_str(
                        annot,
                        "DA",
                        DEFAULT_APPEARANCE,
                    ))
            }
            Finish::Lines(stream) => set_stream(annot, stream),
            Finish::Border(width) => {
                bindings.is_true(bindings.FPDFAnnot_SetBorder(annot, 0.0, 0.0, *width))
            }
            Finish::Ink(stroke) => ink::draw(bindings, annot, stroke),
        };
        bindings.FPDFPage_CloseAnnot(annot);
        if done && matches!(one.finish, Finish::Border(_)) {
            // Pdfium writes the appearance when the page is drawn, at any size (ADR-0007).
            let bitmap = bindings.FPDFBitmap_Create(8, 8, 0);
            done = !bitmap.is_null();
            if done {
                bindings.FPDF_RenderPageBitmap(bitmap, page, 0, 0, 8, 8, 0, WITH_ANNOTATIONS);
                bindings.FPDFBitmap_Destroy(bitmap);
            }
        }
        done
    }
}

/// Does what is left to `unfinished`, loading each page once for all its annotations in a row.
///
/// # Safety
/// `document` must be a live document of `bindings`' library, used on this thread only.
unsafe fn finish_all(
    bindings: &dyn PdfiumLibraryBindings,
    document: FPDF_DOCUMENT,
    unfinished: &[Unfinished],
) -> bool {
    unfinished
        .chunk_by(|a, b| a.page_index == b.page_index)
        .all(|same| {
            // SAFETY: `document` is live (see above); the page is checked for null and closed
            // here.
            unsafe {
                let page = bindings.FPDF_LoadPage(document, same[0].page_index as c_int);
                if page.is_null() {
                    return false;
                }
                let done = same.iter().all(|one| finish_one(bindings, page, one));
                bindings.FPDF_ClosePage(page);
                done
            }
        })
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
        let written = finish_all(bindings, document, unfinished)
            && bindings.is_true(bindings.FPDF_SaveAsCopy(
                document,
                (&raw mut sink).cast::<FPDF_FILEWRITE>(),
                0,
            ));
        bindings.FPDF_CloseDocument(document);
        written.then_some(sink.bytes).ok_or_else(failed)
    }
}
