//! Pages drawn for a program to read, without their annotations: whole ones that have no text for
//! OCR, and a box on any page for the equation reader.

use std::collections::HashMap;

use pdfium_render::prelude::*;

use crate::{geometry, render, text, DocHandle, EngineError, Rect};

/// Enough for small print; more only takes longer (`docs/spikes/s6-ocr.md`).
const DOTS_PER_POINT: f32 = 200.0 / 72.0;
/// For a box: more reads no better (`docs/spikes/s7-equations.md`).
const BOX_DOTS_PER_POINT: f32 = 3.0;
/// The longest side the whole page of a box is drawn at, in pixels; only a poster reaches it.
const LARGEST_SIDE: u32 = 8192;

/// A page or part of one as displayed, in grey, one byte a pixel, from the top left and row by
/// row.
#[derive(Debug, Clone, PartialEq)]
pub struct Scan {
    pub width: usize,
    pub height: usize,
    pub grey: Vec<u8>,
    /// Its width and height in points.
    pub size: (f32, f32),
}

/// Draws a page, no side longer than `largest_side` pixels; `None` if it has text already.
pub(crate) fn scan_page(
    documents: &HashMap<DocHandle, PdfDocument>,
    doc: DocHandle,
    page_index: u32,
    largest_side: u32,
) -> Result<Option<Scan>, EngineError> {
    let page = page(documents, doc, page_index)?;
    if text::has_text(&page).map_err(failed)? {
        return Ok(None);
    }
    draw(&page, DOTS_PER_POINT, largest_side).map(Some)
}

/// Draws what is in `rect` on a page, given in points as the page is displayed, turned clockwise
/// by `quarter_turns`.
pub(crate) fn scan_box(
    documents: &HashMap<DocHandle, PdfDocument>,
    doc: DocHandle,
    page_index: u32,
    rect: Rect,
    quarter_turns: u8,
) -> Result<Scan, EngineError> {
    let page = page(documents, doc, page_index)?;
    let whole = draw(&page, BOX_DOTS_PER_POINT, LARGEST_SIDE)?;
    let cut = cut(&whole, rect)
        .ok_or_else(|| EngineError::Render("nothing of the page is inside the box".into()))?;
    let (width, grey) = geometry::turn::<1>(cut.grey, cut.width, quarter_turns);
    let on_its_side = quarter_turns % 2 == 1;
    Ok(Scan {
        width,
        height: if on_its_side { cut.width } else { cut.height },
        grey,
        size: if on_its_side {
            (cut.size.1, cut.size.0)
        } else {
            cut.size
        },
    })
}

fn failed(e: PdfiumError) -> EngineError {
    EngineError::Render(e.to_string())
}

fn page<'a>(
    documents: &'a HashMap<DocHandle, PdfDocument>,
    doc: DocHandle,
    page_index: u32,
) -> Result<PdfPage<'a>, EngineError> {
    let document = documents.get(&doc).ok_or(EngineError::UnknownDocument)?;
    let page = document.pages().get(page_index as PdfPageIndex);
    page.map_err(failed)
}

fn draw(page: &PdfPage, dots_per_point: f32, largest_side: u32) -> Result<Scan, EngineError> {
    let size = render::effective_size(page);
    let scale = dots_per_point.min(largest_side as f32 / size.0.max(size.1).max(1.0));
    let pixels = |points: f32| ((points * scale).round() as i32).max(1);
    // Handwriting, highlights and comments are not the page's words.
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
    Ok(Scan {
        width,
        height,
        grey: grey.collect(),
        size,
    })
}

/// The part of `page` in a rect in points; `None` if that is nothing.
fn cut(page: &Scan, (left, bottom, right, top): Rect) -> Option<Scan> {
    let across = |x: f32| ((x / page.size.0 * page.width as f32).round() as usize).min(page.width);
    let down = |y: f32| {
        ((1.0 - y / page.size.1) * page.height as f32)
            .round()
            .max(0.0) as usize
    };
    let (x0, x1) = (across(left), across(right));
    let (y0, y1) = (down(top), down(bottom).min(page.height));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let rows = page.grey.chunks_exact(page.width);
    let kept = rows.skip(y0).take(y1 - y0).flat_map(|row| &row[x0..x1]);
    let grey: Vec<u8> = kept.copied().collect();
    let (width, height) = (x1 - x0, y1 - y0);
    (grey.len() == width * height).then_some(Scan {
        width,
        height,
        grey,
        size: (
            width as f32 / page.width as f32 * page.size.0,
            height as f32 / page.height as f32 * page.size.1,
        ),
    })
}

#[cfg(test)]
mod tests {
    use crate::test_support::{engine, picture_pdf, write_fixture};
    use crate::Rect;

    /// How dark the middle of a box on the page is, and the picture's width and height.
    fn seen(extra: &str, rect: Rect, turns: u8) -> (u8, usize, usize) {
        let handle = engine();
        let file = write_fixture(&picture_pdf("30 0 0 30 60 10", extra));
        let (doc, _) = handle.open(file.path().to_owned()).expect("should open");
        let scan = handle.scan_box(doc, 0, rect, turns).expect("should draw");
        assert_eq!(scan.grey.len(), scan.width * scan.height);
        assert_eq!(scan.size.0.round() as usize * 3, scan.width);
        let middle = scan.height / 2 * scan.width + scan.width / 2;
        (scan.grey[middle], scan.width, scan.height)
    }

    /// The page is 100 points a side, with a black square at x 10..30, y 70..90.
    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_box_shows_what_is_displayed_there_on_turned_and_cropped_pages_too() {
        assert_eq!(seen("", (10.0, 70.0, 30.0, 90.0), 0), (0, 60, 60));
        assert_eq!(seen("", (40.0, 40.0, 60.0, 50.0), 0), (255, 60, 30));
        // Turned clockwise by the file, the square is at the top right.
        let turned = "/Rotate 90";
        assert_eq!(seen(turned, (70.0, 70.0, 90.0, 90.0), 0), (0, 60, 60));
        // Cropped, everything is 10 points further left.
        let cropped = "/CropBox [10 0 100 90]";
        assert_eq!(seen(cropped, (0.0, 70.0, 20.0, 90.0), 0), (0, 60, 60));
        // Past the edge of the page, only what is on it.
        assert_eq!(seen("", (-20.0, 90.0, 40.0, 130.0), 0), (255, 120, 30));
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_box_turned_by_the_reader_comes_out_as_they_see_it() {
        let handle = engine();
        let file = write_fixture(&picture_pdf("30 0 0 30 60 10", ""));
        let (doc, _) = handle.open(file.path().to_owned()).expect("should open");
        // The square fills the left half; a quarter turn clockwise puts it on top.
        let scan = handle.scan_box(doc, 0, (10.0, 70.0, 50.0, 90.0), 1);
        let scan = scan.expect("should draw");
        assert_eq!((scan.width, scan.height), (60, 120));
        let at = |y: usize| scan.grey[y * scan.width + 30];
        assert_eq!((at(20), at(100)), (0, 255));
        assert!((scan.size.0 - 20.0).abs() < 0.1 && (scan.size.1 - 40.0).abs() < 0.1);
        // A box with nothing in it, or a document no longer open, is an error.
        assert!(handle
            .scan_box(doc, 0, (10.0, 70.0, 10.0, 90.0), 0)
            .is_err());
        assert!(handle
            .scan_box(doc, 9, (10.0, 70.0, 50.0, 90.0), 0)
            .is_err());
        handle.close(doc);
        // While another test's long save runs, a scan is answered before the close; an open waits
        // its turn behind it.
        handle.open(file.path().to_owned()).expect("should open");
        assert!(handle
            .scan_box(doc, 0, (10.0, 70.0, 50.0, 90.0), 0)
            .is_err());
    }
}
