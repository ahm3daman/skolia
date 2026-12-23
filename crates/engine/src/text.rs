//! A page's characters and where each one is displayed, for selecting and copying text.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use pdfium_render::prelude::*;

use crate::{geometry, order, DocHandle, TextChar};

/// Whether the page has a single letter of text, seen or unseen.
pub(crate) fn has_text(page: &PdfPage) -> Result<bool, PdfiumError> {
    // Not `all()`, which leaves out what lies beyond the page's size measured from 0, 0.
    let text = page.text()?;
    let blank = |code| char::from_u32(code).is_some_and(|c| c.is_whitespace() || c.is_control());
    let found = text.chars().iter().any(|c| !blank(c.unicode_value()));
    Ok(found)
}

/// Every character of the page in reading order (which a selection's indices refer to).
pub(crate) fn page_chars(page: &PdfPage) -> Vec<TextChar> {
    let Ok(text) = page.text() else {
        return Vec::new();
    };
    let chars = text.chars();
    let mut units = chars.iter().peekable();
    let mut out = Vec::new();
    while let Some(c) = units.next() {
        let mut code = c.unicode_value();
        // Pdfium reports a character beyond U+FFFF (math italics) as its two UTF-16 halves.
        if (0xD800..0xDC00).contains(&code) {
            let low = units
                .peek()
                .map(|next| next.unicode_value())
                .filter(|low| (0xDC00..0xE000).contains(low));
            if let Some(low) = low {
                code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                units.next();
            }
        }
        let c_box = c
            .loose_bounds()
            .ok()
            .and_then(|bounds| geometry::shown_rect(page, bounds))
            .filter(|&(left, bottom, right, top)| right > left && top > bottom);
        let ch = char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER);
        // The baseline's direction: a synthetic italic only leans the letters and stays level.
        let level = c.get_rotation_counter_clockwise_radians().abs() < 0.1;
        out.push((TextChar { ch, rect: c_box }, level));
    }
    // A turned page shows its text on its side, where lines cannot be told apart this way.
    if matches!(page.rotation(), Ok(PdfPageRenderRotation::None)) {
        order::reading_order(out)
    } else {
        out.into_iter().map(|(c, _)| c).collect()
    }
}

/// The characters of each of `pages`, empty for one that cannot be read. Stops early once
/// `cancel` is set.
///
/// shortcut: holds the engine thread until done, like search; read a page per request if
/// copying a very long selection visibly delays rendering.
pub(crate) fn read_pages(
    documents: &HashMap<DocHandle, PdfDocument>,
    doc: DocHandle,
    pages: &[u32],
    cancel: &AtomicBool,
) -> Vec<(u32, Vec<TextChar>)> {
    let document = documents.get(&doc);
    pages
        .iter()
        .take_while(|_| !cancel.load(Ordering::Relaxed))
        .map(|&index| {
            let page = document.and_then(|d| d.pages().get(index as PdfPageIndex).ok());
            (index, page.map_or_else(Vec::new, |page| page_chars(&page)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use std::time::Instant;

    use crate::test_support::{content_pdf, engine, text_pdf, text_pdf_rotated, write_fixture};
    use crate::TextChar;

    fn chars_of(pdf: &[u8]) -> Vec<TextChar> {
        let handle = engine();
        let file = write_fixture(pdf);
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");
        handle
            .request_render(doc, 0, 100, None, 0, Arc::new(AtomicBool::new(false)))
            .recv()
            .expect("engine should reply")
            .expect("should render")
            .chars
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn characters_come_in_order_with_boxes_along_the_baseline() {
        let chars = chars_of(&text_pdf());
        assert_eq!(
            chars.iter().map(|c| c.ch).collect::<String>(),
            "hello world"
        );
        let rects: Vec<_> = chars.iter().filter_map(|c| c.rect).collect();
        assert_eq!(rects.len(), 11, "the typed space has a box too");
        for pair in rects.windows(2) {
            assert!(pair[1].0 > pair[0].0, "boxes run left to right");
        }
        for (_, bottom, _, top) in rects {
            assert!(bottom < 700.0 && top > 700.0, "{bottom}..{top}");
        }
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn boxes_on_a_rotated_page_are_where_the_text_is_displayed() {
        let flat = chars_of(&text_pdf_rotated(0));
        let turned = chars_of(&text_pdf_rotated(90));
        let (l, bottom, r, top) = flat[0].rect.expect("h has a box");
        let want = [bottom, 612.0 - r, top, 612.0 - l];
        let (l, bottom, r, top) = turned[0].rect.expect("h has a box");
        for (got, want) in [l, bottom, r, top].into_iter().zip(want) {
            assert!((got - want).abs() < 0.3, "{got} vs {want}");
        }
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_character_beyond_the_basic_plane_comes_as_one() {
        // Code 0x41 maps to U+1D434, mathematical italic A.
        let cmap = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap \
            1 begincodespacerange <00> <FF> endcodespacerange \
            2 beginbfchar <41> <D835DC34> <62> <0062> endbfchar \
            endcmap CMapName currentdict /CMap defineresource pop end end";
        let pdf = content_pdf("BT /F1 24 Tf 72 700 Td (AbA) Tj ET", 0);
        let object = format!(
            "9 0 obj\n<< /Length {} >>\nstream\n{cmap}\nendstream\nendobj\nxref",
            cmap.len()
        );
        // The offsets no longer match the xref table; Pdfium rebuilds it.
        let pdf = String::from_utf8_lossy(&pdf)
            .replace(
                "/BaseFont /Helvetica >>",
                "/BaseFont /Helvetica /ToUnicode 9 0 R >>",
            )
            .replacen("xref", &object, 1);
        let chars = chars_of(pdf.as_bytes());
        let text: String = chars.iter().map(|c| c.ch).collect();
        assert_eq!(text, "\u{1D434}b\u{1D434}");
        assert!(chars.iter().all(|c| c.rect.is_some()), "can be selected");
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn text_of_pages_is_read_without_rendering_them() {
        let handle = engine();
        let file = write_fixture(&text_pdf());
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");
        let read = |cancel: bool| {
            handle
                .request_text(doc, vec![0, 7], Arc::new(AtomicBool::new(cancel)))
                .recv()
                .expect("engine should reply")
        };
        let pages = read(false);
        let text: String = pages[0].1.iter().map(|c| c.ch).collect();
        assert_eq!((pages[0].0, text.as_str()), (0, "hello world"));
        assert_eq!(pages[1], (7, Vec::new()), "no such page");
        assert!(read(true).is_empty());
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_formula_stored_after_the_text_is_read_where_it_is_shown() {
        // As Chrome prints it: the words first, with a gap, and the formula after them all, in
        // a synthetic italic (leaning letters on a level baseline).
        let pdf = content_pdf(
            "BT /F1 12 Tf 72 700 Td (so ) Tj 78 0 Td (holds) Tj ET \
             BT /F1 12 Tf 72 680 Td (The end.) Tj ET \
             BT /F1 12 Tf 1 0 0.25 1 88 700 Tm (Q = 0 and) Tj ET",
            0,
        );
        let text: String = chars_of(&pdf).iter().map(|c| c.ch).collect();
        assert_eq!(text, "so Q = 0 and holds\nThe end.");
    }

    #[test]
    #[ignore = "timing; run with --release --nocapture"]
    fn times_reading_a_dense_page() {
        let lines: String = (0..60)
            .map(|i| {
                format!(
                    "BT /F1 10 Tf 40 {} Td ({}) Tj ET\n",
                    760 - i * 12,
                    "a".repeat(100)
                )
            })
            .collect();
        let pdf = content_pdf(&lines, 0);
        let start = Instant::now();
        let chars = chars_of(&pdf);
        println!("open, render, {} chars: {:?}", chars.len(), start.elapsed());
        assert!(chars.len() >= 6000);
    }
}
