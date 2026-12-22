//! An area highlight: a rectangle on a page, with or without text under it.

use super::*;

/// Highlights the middle of a page, checks what a fresh open shows there, and removes it.
#[track_caller]
fn highlight_area(name: &str, page: u32) {
    let copy = copy_of(name);
    let size = copy.sizes[page as usize];
    let before = render(&copy, page);
    let rect = (size.0 * 0.1, size.1 * 0.3, size.0 * 0.9, size.1 * 0.9);

    save(
        &copy,
        vec![annot::highlight(page, &[rect], YELLOW).expect("a rectangle")],
    );

    let text = saved_text(&copy);
    for entry in ["/Subtype/Highlight", "/QuadPoints[", "/AP<<", "/Multiply"] {
        assert!(text.contains(entry), "missing {entry}");
    }
    let (doc, _info) = engine().open(copy.path.clone()).expect("should reopen");
    let shown = render_of(doc, page);
    engine().close(doc);

    // Multiplied: the paper takes the colour and whatever is dark stays dark.
    let under = pixels(&before, size, rect);
    let inside = pixels(&shown, size, rect);
    let wrong = under.iter().zip(&inside).find(|(under, over)| {
        (0..3).any(|c| {
            let product = u16::from(under[c]) * u16::from(YELLOW[c]) / 255;
            product.abs_diff(u16::from(over[c])) > 2
        })
    });
    assert_eq!(wrong, None, "{name} page {page}: (under, over)");
    let below = (0.0, 0.0, size.0, size.1 * 0.25);
    assert_eq!(
        pixels(&shown, size, below),
        pixels(&before, size, below),
        "nothing outside changes"
    );
    let [mark] = &shown.marks[..] else {
        panic!("one mark: {:?}", shown.marks);
    };
    let got = mark.rects[0];
    for (a, b) in [
        (got.0, rect.0),
        (got.1, rect.1),
        (got.2, rect.2),
        (got.3, rect.3),
    ] {
        assert!((a - b).abs() < 0.5, "{name} page {page}: {got:?} {rect:?}");
    }

    remove(&copy, page, mark.clone()).expect("should remove");
    assert_eq!(render(&copy, page).marks, Vec::new());
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn an_area_of_a_scan_is_highlighted_reopened_and_removed() {
    assert!(render(&copy_of("scan_no_text.pdf"), 0).chars.is_empty());
    highlight_area("scan_no_text.pdf", 0);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn an_area_over_text_and_on_turned_pages_is_highlighted() {
    highlight_area("plain.pdf", 0);
    highlight_area("cropbox.pdf", 0);
    for page in 0..4 {
        highlight_area("rotated.pdf", page);
    }
}
