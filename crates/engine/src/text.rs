//! A page's characters and where each one is displayed, for selecting text.

use pdfium_render::prelude::*;

use crate::{geometry, TextChar};

/// Every character of the page, in Pdfium's order (which a selection's indices refer to).
pub(crate) fn page_chars(page: &PdfPage) -> Vec<TextChar> {
    let Ok(text) = page.text() else {
        return Vec::new();
    };
    text.chars()
        .iter()
        .map(|c| TextChar {
            ch: c.unicode_char().unwrap_or(char::REPLACEMENT_CHARACTER),
            rect: c
                .loose_bounds()
                .ok()
                .and_then(|bounds| geometry::shown_rect(page, bounds))
                .filter(|&(left, bottom, right, top)| right > left && top > bottom),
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
