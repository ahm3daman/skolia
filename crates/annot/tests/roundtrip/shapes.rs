//! Underlines, strike-outs, squares and ink: written, saved, reopened and compared.

use engine::{Change, Ink, Rect, Square};

use super::*;

const RED: [u8; 3] = [220, 40, 40];

/// Entries every annotation Skolia writes must carry.
const USUAL: [&str; 6] = [
    "/C[",
    "/F 4",
    "/M(D:",
    "/CreationDate(D:",
    "/T(Skolia)",
    "/AP<<",
];

fn change(copy: &Copy, change: Change) {
    engine()
        .save(copy.doc, copy.path.clone(), change)
        .expect("should save");
}

/// The page as a second open of the saved file shows it.
fn shown(copy: &Copy, page: u32) -> RenderedPage {
    let (doc, _info) = engine().open(copy.path.clone()).expect("should reopen");
    let shown = render_of(doc, page);
    engine().close(doc);
    shown
}

fn red(page: &RenderedPage, size: (f32, f32), rect: Rect) -> bool {
    pixels(page, size, rect)
        .iter()
        .any(|p| p[0] > 150 && p[1] < 150 && p[2] < 150)
}

fn assert_saved(copy: &Copy, entries: &[&str]) {
    let text = saved_text(copy);
    for entry in USUAL.iter().chain(entries) {
        assert!(text.contains(entry), "missing {entry}");
    }
}

/// Marks the first words of a page and checks that the line lies across `at` of the run's height
/// (0 is its bottom as displayed), and not across its top.
#[track_caller]
fn line_on_words(name: &str, page: u32, strike: bool) {
    line_across(&copy_of(name), name, page, strike);
}

#[track_caller]
fn line_across(copy: &Copy, name: &str, page: u32, strike: bool) {
    let size = copy.sizes[page as usize];
    let before = render(copy, page);
    let words = first_run(&before.chars, 4);
    let (left, bottom, right, top) = words;
    let band = |from: f32, to: f32| {
        let height = top - bottom;
        (left, bottom + height * from, right, bottom + height * to)
    };
    let (line, subtype) = if strike {
        (band(0.35, 0.65), "/Subtype/StrikeOut")
    } else {
        (band(-0.1, 0.15), "/Subtype/Underline")
    };
    let make = if strike {
        annot::strike_out
    } else {
        annot::underline
    };
    assert!(!red(&before, size, words), "{name} {page}: already red");

    change(
        copy,
        Change::Add(vec![make(page, &[words], RED).expect("a line")]),
    );

    let after = shown(copy, page);
    assert!(red(&after, size, line), "{name} {page} {subtype}: no line");
    assert!(
        !red(&after, size, band(0.8, 1.0)),
        "{name} {page} {subtype}: red above the words"
    );
    assert_eq!(after.chars, before.chars, "the page's text is untouched");
    assert_saved(copy, &[subtype, "/QuadPoints["]);
}

/// A landscape page as LaTeX writes one: the text is turned in the page, and `/Rotate` turns it
/// upright again.
fn landscape() -> Copy {
    let content = "BT /F1 18 Tf 0 1 -1 0 100 60 Tm (Upright words here) Tj ET";
    let pdf = format!(
        "%PDF-1.7\n\
         1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
         2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n\
         3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Rotate 90 \
         /Contents 4 0 R /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 \
         /BaseFont /Helvetica >> >> >> >> endobj\n\
         4 0 obj << /Length {} >> stream\n{content}\nendstream endobj\n\
         trailer << /Root 1 0 R >>\n%%EOF",
        content.len()
    );
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("landscape.pdf");
    std::fs::write(&path, pdf).expect("write the page");
    let (doc, info) = engine().open(path.clone()).expect("should open");
    Copy {
        dir,
        path,
        doc,
        sizes: info.page_sizes,
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn an_underline_is_saved_under_its_words() {
    line_on_words("plain.pdf", 0, false);
    line_on_words("cropbox.pdf", 0, false);
    line_across(&landscape(), "landscape", 0, false);
    for page in 0..4 {
        line_on_words("rotated.pdf", page, false);
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_strike_out_is_saved_through_its_words() {
    line_on_words("plain.pdf", 0, true);
    line_on_words("cropbox.pdf", 0, true);
    line_across(&landscape(), "landscape", 0, true);
    for page in 0..4 {
        line_on_words("rotated.pdf", page, true);
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_square_is_saved_as_an_outline() {
    for (name, page) in [("plain.pdf", 0), ("rotated.pdf", 1), ("cropbox.pdf", 0)] {
        let copy = copy_of(name);
        let size = copy.sizes[page as usize];
        let (left, bottom) = (size.0 * 0.3, size.1 * 0.2);
        let rect = (left, bottom, left + 90.0, bottom + 50.0);
        let inside = (left + 10.0, bottom + 10.0, left + 80.0, bottom + 40.0);
        let edges = [
            (left, bottom, left + 3.0, bottom + 50.0),
            (left + 87.0, bottom, left + 90.0, bottom + 50.0),
            (left, bottom, left + 90.0, bottom + 3.0),
            (left, bottom + 47.0, left + 90.0, bottom + 50.0),
        ];
        let before = render(&copy, page);
        assert!(!red(&before, size, rect), "{name}: not empty");

        let square = Square {
            page_index: page,
            rect,
            color: RED,
            width: 2.0,
        };
        change(&copy, Change::AddSquare(square));

        let after = shown(&copy, page);
        for edge in edges {
            assert!(
                red(&after, size, edge),
                "{name} {page}: no edge at {edge:?}"
            );
        }
        assert!(!red(&after, size, inside), "{name} {page}: filled");
        assert_eq!(after.chars, before.chars, "the page's text is untouched");
        assert_saved(&copy, &["/Subtype/Square", "/Rect[", "/Border[ 0 0 2]"]);
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn ink_is_saved_as_strokes() {
    for (name, page) in [("plain.pdf", 0), ("rotated.pdf", 3), ("cropbox.pdf", 0)] {
        let copy = copy_of(name);
        let size = copy.sizes[page as usize];
        let (left, bottom) = (size.0 * 0.3, size.1 * 0.2);
        // A diagonal, and a level line above it.
        let strokes = vec![
            vec![
                (left, bottom),
                (left + 30.0, bottom + 30.0),
                (left + 60.0, bottom + 40.0),
            ],
            vec![(left, bottom + 60.0), (left + 60.0, bottom + 60.0)],
        ];
        let near = |x: f32, y: f32| (x - 3.0, y - 3.0, x + 3.0, y + 3.0);
        let before = render(&copy, page);
        let area = (left - 3.0, bottom - 3.0, left + 63.0, bottom + 63.0);
        assert!(!red(&before, size, area), "{name}: not empty");

        let ink = Ink {
            page_index: page,
            strokes,
            color: RED,
            width: 3.0,
        };
        change(&copy, Change::AddInk(ink));

        let after = shown(&copy, page);
        for (x, y) in [
            (left, bottom),
            (left + 30.0, bottom + 30.0),
            (left + 60.0, bottom + 40.0),
            (left + 30.0, bottom + 60.0),
        ] {
            assert!(
                red(&after, size, near(x, y)),
                "{name} {page}: no ink at {x} {y}"
            );
        }
        assert!(
            !red(&after, size, near(left + 50.0, bottom + 10.0)),
            "{name} {page}: ink where none was drawn"
        );
        assert_eq!(after.chars, before.chars, "the page's text is untouched");
        assert_saved(&copy, &["/Subtype/Ink", "/InkList[[", "/Border[ 0 0 3]"]);
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_tap_of_ink_shows_as_a_dot() {
    let copy = copy_of("plain.pdf");
    let size = copy.sizes[0];
    let spot = (300.0, 150.0);
    let dot = Ink {
        page_index: 0,
        strokes: vec![vec![spot, spot]],
        color: RED,
        width: 6.0,
    };
    change(&copy, Change::AddInk(dot));

    // Most of a square as wide as the line, not a sliver.
    let around = (spot.0 - 2.5, spot.1 - 2.5, spot.0 + 2.5, spot.1 + 2.5);
    let shown = pixels(&shown(&copy, 0), size, around);
    let inked = shown.iter().filter(|p| p[0] > 150 && p[1] < 150).count();
    assert!(inked * 4 > shown.len() * 3, "{inked} of {}", shown.len());
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn ink_with_no_points_is_refused() {
    let copy = copy_of("plain.pdf");
    let original = std::fs::read(&copy.path).expect("read");
    let empty = Ink {
        page_index: 0,
        strokes: vec![Vec::new()],
        color: RED,
        width: 3.0,
    };
    let saved = engine().save(copy.doc, copy.path.clone(), Change::AddInk(empty));
    assert!(saved.is_err());
    assert_eq!(std::fs::read(&copy.path).expect("read"), original);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn another_programs_ink_is_left_as_it_was() {
    let copy = copy_of("foreign_ink.pdf");
    let size = copy.sizes[0];
    let theirs = (70.0, 610.0, 330.0, 670.0);
    let before = pixels(&render(&copy, 0), size, theirs);
    assert!(before.iter().any(|p| p[0] < 100 && p[2] > 150), "no ink");

    // Both kinds of save that draw the page: a highlight, and ink of our own.
    let words = first_run(&render(&copy, 0).chars, 4);
    let highlight = annot::highlight(0, &[words], YELLOW).expect("one line");
    change(&copy, Change::Add(vec![highlight]));
    let ink = Ink {
        page_index: 0,
        strokes: vec![vec![(100.0, 300.0), (200.0, 320.0)]],
        color: RED,
        width: 3.0,
    };
    change(&copy, Change::AddInk(ink));

    // Drawn again it would have one width, not its own widening one.
    assert!(pixels(&shown(&copy, 0), size, theirs) == before);
    let text = saved_text(&copy);
    // The start of their `/InkList`, their name for it, and whose it is.
    for entry in [
        "80 660 92 660 104 620",
        "(other-ink-1)",
        "(Another program)",
    ] {
        assert!(text.contains(entry), "missing {entry}");
    }
}

/// Every type on every page. To check them in other readers, set `SKOLIA_SAMPLES` to a folder in
/// the temp dir and the files are kept there.
#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn every_type_goes_on_every_page() {
    let folder = std::env::var_os("SKOLIA_SAMPLES").map(PathBuf::from);
    if let Some(folder) = &folder {
        std::fs::create_dir_all(folder).expect("make the folder");
    }
    let copies = [
        ("plain.pdf", copy_of("plain.pdf")),
        ("rotated.pdf", copy_of("rotated.pdf")),
        ("cropbox.pdf", copy_of("cropbox.pdf")),
        ("landscape.pdf", landscape()),
    ];
    for (name, copy) in copies {
        for (page, &size) in copy.sizes.iter().enumerate() {
            add_every_type(&copy, page as u32, size);
        }
        if let Some(folder) = &folder {
            std::fs::copy(&copy.path, folder.join(name)).expect("keep the sample");
            println!("{}", folder.join(name).display());
        }
    }
}

/// Highlight, underline, strike-out and comment on words from the top of the page down, then a
/// sticky note, a text box, a square and ink below the middle.
fn add_every_type(copy: &Copy, page: u32, size: (f32, f32)) {
    let chars = render(copy, page).chars;
    let boxes: Vec<Rect> = chars.iter().filter_map(|c| c.rect).collect();
    let quarter = (boxes.len() / 4).max(1);
    // Five characters on one line: a run that wraps would be marked between the two lines.
    let run = |i: usize| {
        (i * quarter..boxes.len())
            .find_map(|at| {
                let (l, b, r, t) = boxes[at..(at + 5).min(boxes.len())]
                    .iter()
                    .copied()
                    .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
                let first = boxes[at];
                let size = (first.2 - first.0).max(first.3 - first.1);
                ((r - l).min(t - b) <= 1.5 * size).then_some((l, b, r, t))
            })
            .expect("the page has a line of text")
    };
    let mut commented = annot::highlight(page, &[run(3)], annot::COMMENT_TINT).expect("a line");
    commented.note = format!(
        "comment on page {}: \u{3b1}\u{3b2} \u{2211}\nline two",
        page + 1
    );
    let markup = vec![
        annot::highlight(page, &[run(0)], YELLOW).expect("a line"),
        annot::underline(page, &[run(1)], RED).expect("a line"),
        annot::strike_out(page, &[run(2)], RED).expect("a line"),
        commented,
    ];
    change(copy, Change::Add(markup));

    let at = |x: f32, y: f32| (size.0 * x, size.1 * y);
    let note = annot::note(page, at(0.1, 0.4), size, "a sticky note");
    change(copy, Change::AddNote(note));
    let arial = std::fs::read(r"C:\Windows\Fonts\arial.ttf").expect("Windows has Arial");
    let text = format!("a text box on page {}", page + 1);
    let boxed =
        annot::text_box(&arial, page, at(0.3, 0.4), size, &text, None, 0.0).expect("Arial reads");
    change(copy, Change::AddTextBox(boxed));
    let (left, bottom) = at(0.1, 0.15);
    let square = Square {
        page_index: page,
        rect: (left, bottom, left + 90.0, bottom + 50.0),
        color: RED,
        width: 2.0,
    };
    change(copy, Change::AddSquare(square));
    let (left, bottom) = at(0.5, 0.15);
    let ink = Ink {
        page_index: page,
        strokes: vec![(0..=40)
            .map(|i| {
                let x = i as f32 * 3.0;
                (left + x, bottom + 25.0 + 20.0 * (x / 12.0).sin())
            })
            .collect()],
        color: [30, 90, 200],
        width: 3.0,
    };
    change(copy, Change::AddInk(ink));
}
