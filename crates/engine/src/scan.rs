//! Pages without text, drawn for an OCR program to read.

use std::collections::HashMap;

use pdfium_render::prelude::*;

use crate::{render, text, DocHandle, EngineError};

/// Enough for small print; more only takes longer (`docs/spikes/s6-ocr.md`).
const DOTS_PER_POINT: f32 = 200.0 / 72.0;

/// A page as displayed, in grey, one byte a pixel, from the top left and row by row.
#[derive(Debug, Clone, PartialEq)]
pub struct Scan {
    pub width: usize,
    pub height: usize,
    pub grey: Vec<u8>,
    /// The page's width and height in points.
    pub size: (f32, f32),
}

/// Draws a page without its annotations, no side longer than `largest_side` pixels; `None` if it
/// has text already.
pub(crate) fn scan_page(
    documents: &HashMap<DocHandle, PdfDocument>,
    doc: DocHandle,
    page_index: u32,
    largest_side: u32,
) -> Result<Option<Scan>, EngineError> {
    let failed = |e: PdfiumError| EngineError::Render(e.to_string());
    let document = documents.get(&doc).ok_or(EngineError::UnknownDocument)?;
    let page = document
        .pages()
        .get(page_index as PdfPageIndex)
        .map_err(failed)?;
    if text::has_text(&page).map_err(failed)? {
        return Ok(None);
    }
    let size = render::effective_size(&page);
    let scale = DOTS_PER_POINT.min(largest_side as f32 / size.0.max(size.1).max(1.0));
    let pixels = |points: f32| ((points * scale).round() as i32).max(1);
    // Handwriting and comments are not the page's words.
    let config = PdfRenderConfig::new()
        .set_target_size(pixels(size.0), pixels(size.1))
        .set_format(PdfBitmapFormat::Gray)
        // On by default, and with it Pdfium leaves a grey bitmap blank.
        .set_reverse_byte_order(false)
        .render_annotations(false)
        .render_form_data(false);
    let bitmap = page.render_with_config(&config).map_err(failed)?;
    let (width, height) = (bitmap.width() as usize, bitmap.height() as usize);
    let raw = bitmap.as_raw_bytes();
    // Pdfium pads its rows.
    let stride = raw.len() / height.max(1);
    let rows = raw.chunks_exact(stride.max(1));
    let grey = rows.flat_map(|row| &row[..width.min(row.len())]).copied();
    Ok(Some(Scan {
        width,
        height,
        grey: grey.collect(),
        size,
    }))
}
