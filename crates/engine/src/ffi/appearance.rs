//! An annotation's appearance stream and `/DA`, which `pdfium-render` cannot set (ADR-0006).

use std::os::raw::{c_int, c_ulong, c_void};

use pdfium_render::prelude::*;

use crate::EngineError;

/// How another editor should draw the text if it draws it again. Required for a free text
/// annotation.
const DEFAULT_APPEARANCE: &str = "/Helv 12 Tf 0 g";
/// `FPDF_ANNOT_APPEARANCEMODE_NORMAL`.
const NORMAL: c_int = 0;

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

/// The PDF `pdf` with `stream` as the appearance of one annotation.
pub(crate) fn set_appearance(
    pdfium: &Pdfium,
    pdf: &[u8],
    page_index: u32,
    annot_index: usize,
    stream: &str,
) -> Result<Vec<u8>, EngineError> {
    let bindings = pdfium.bindings();
    let failed = || EngineError::Save("could not draw the text box".into());
    let stream: Vec<u16> = stream.encode_utf16().chain([0]).collect();
    // SAFETY: each handle is checked for null before use, stays on this thread, and is closed
    // here, the document before `pdf` (which it reads from) can go away. `stream` is
    // NUL-terminated and outlives the call that reads it.
    unsafe {
        let document = bindings.FPDF_LoadMemDocument64(pdf, None);
        if document.is_null() {
            return Err(failed());
        }
        let page = bindings.FPDF_LoadPage(document, page_index as c_int);
        let mut attached = false;
        if !page.is_null() {
            let annot = bindings.FPDFPage_GetAnnot(page, annot_index as c_int);
            if !annot.is_null() {
                attached = bindings.is_true(bindings.FPDFAnnot_SetAP(
                    annot,
                    NORMAL,
                    stream.as_ptr() as FPDF_WIDESTRING,
                )) && bindings.is_true(bindings.FPDFAnnot_SetStringValue_str(
                    annot,
                    "DA",
                    DEFAULT_APPEARANCE,
                ));
                bindings.FPDFPage_CloseAnnot(annot);
            }
            bindings.FPDF_ClosePage(page);
        }
        let mut sink = Sink {
            base: FPDF_FILEWRITE {
                version: 1,
                WriteBlock: Some(write_block),
            },
            bytes: Vec::new(),
        };
        let written = attached
            && bindings.is_true(bindings.FPDF_SaveAsCopy(
                document,
                (&raw mut sink).cast::<FPDF_FILEWRITE>(),
                0,
            ));
        bindings.FPDF_CloseDocument(document);
        written.then_some(sink.bytes).ok_or_else(failed)
    }
}
