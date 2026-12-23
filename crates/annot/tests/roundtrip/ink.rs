//! Pen strokes: written, saved, reopened, taken out again.

use std::collections::HashSet;

use engine::{Change, InkStroke};

use super::shapes::{assert_saved, change, red, shown, RED};
use super::*;

/// A red pen stroke named `id` through `line`, as `(x, y, half width)`.
fn pen(id: &str, page: u32, line: &[(f32, f32, f32)]) -> InkStroke {
    annot::ink_stroke(id, page, line, RED, 1.0, false).expect("a line")
}

fn add(copy: &Copy, strokes: Vec<InkStroke>) {
    let remove = Vec::new();
    change(
        copy,
        Change::Ink {
            add: strokes,
            remove,
        },
    );
}

fn take_out(copy: &Copy, page: u32, id: &str) {
    let remove = vec![(page, id.to_owned())];
    change(
        copy,
        Change::Ink {
            add: Vec::new(),
            remove,
        },
    );
}

/// The page as the saved file renders without the strokes named `ids`.
fn without(copy: &Copy, page: u32, ids: &[&str]) -> RenderedPage {
    let hide: HashSet<String> = ids.iter().map(|&id| id.to_owned()).collect();
    let cancel = Arc::new(AtomicBool::new(false));
    engine()
        .request_render_without(copy.doc, page, WIDTH, None, 0, Arc::new(hide), cancel)
        .recv()
        .expect("engine should reply")
        .expect("should render")
}

fn annotations(copy: &Copy) -> usize {
    saved_text(copy).matches("/Subtype/Ink").count()
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn ink_lands_where_it_was_drawn_on_turned_cropped_and_scanned_pages() {
    let pages = [
        ("plain.pdf", 0),
        ("rotated.pdf", 0),
        ("rotated.pdf", 1),
        ("rotated.pdf", 2),
        ("rotated.pdf", 3),
        ("cropbox.pdf", 0),
        ("scan_no_text.pdf", 0),
    ];
    for (name, page) in pages {
        let copy = copy_of(name);
        let size = copy.sizes[page as usize];
        let (left, bottom) = (size.0 * 0.3, size.1 * 0.2);
        // A diagonal, and a level line above it.
        let corners = [(0.0, 0.0), (30.0, 30.0), (60.0, 40.0)];
        let slope = corners.map(|(x, y)| (left + x, bottom + y, 1.5));
        let level = [
            (left, bottom + 60.0, 1.5),
            (left + 60.0, bottom + 60.0, 1.5),
        ];
        let near = |x: f32, y: f32| (x - 3.0, y - 3.0, x + 3.0, y + 3.0);
        let before = render(&copy, page);
        let area = (left - 3.0, bottom - 3.0, left + 63.0, bottom + 63.0);
        assert!(!red(&before, size, area), "{name} {page}: not empty");

        add(&copy, vec![pen("a", page, &slope), pen("b", page, &level)]);

        let after = shown(&copy, page);
        for &(x, y, _) in slope.iter().chain(&level) {
            assert!(
                red(&after, size, near(x, y)),
                "{name} {page}: none at {x} {y}"
            );
        }
        let empty = near(left + 50.0, bottom + 10.0);
        assert!(!red(&after, size, empty), "{name} {page}: ink astray");
        assert_eq!(after.chars, before.chars, "the page's text is untouched");
        assert_saved(
            &copy,
            &[
                "/Subtype/Ink",
                "/InkList[[",
                "/NM(a)",
                "/NM(b)",
                "/Border[ 0 0 3]",
            ],
        );
        // Left out for whoever draws them itself, and only there.
        assert!(!red(&without(&copy, page, &["a", "b"]), size, area));
        let one = without(&copy, page, &["a"]);
        assert!(red(&one, size, near(left, bottom + 60.0)));
        assert!(!red(&one, size, near(left, bottom)));
        assert!(
            red(&render(&copy, page), size, near(left, bottom)),
            "hidden for good"
        );
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_line_is_as_wide_as_the_pen_made_it() {
    let copy = copy_of("plain.pdf");
    let size = copy.sizes[0];
    let line = [(100.0, 150.0, 0.5), (300.0, 150.0, 6.0)];
    add(&copy, vec![pen("a", 0, &line)]);

    // How much of a column across the line is inked, 12 pt each side of it.
    let height = |x: f32| {
        let column = pixels(&shown(&copy, 0), size, (x, 138.0, x + 1.0, 162.0));
        let inked = column.iter().filter(|p| p[0] > 150 && p[1] < 150).count();
        24.0 * inked as f32 / column.len() as f32
    };
    let (thin, thick) = (height(110.0), height(290.0));
    assert!(thin < 3.0 && thick > 9.0, "{thin} {thick}");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_marker_tints_the_paper_and_keeps_the_text_black() {
    let copy = copy_of("plain.pdf");
    let size = copy.sizes[0];
    let words = first_run(&render(&copy, 0).chars, 8);
    let middle = (words.1 + words.3) / 2.0;
    let level = [(words.0, middle, 8.0), (words.2, middle, 8.0)];
    let marker = annot::ink_stroke("m", 0, &level, [255, 214, 10], 0.6, true).expect("a line");
    add(&copy, vec![marker]);

    let inside = pixels(&shown(&copy, 0), size, words);
    assert!(
        inside.iter().any(|p| p.iter().all(|&v| v < 60)),
        "text greyed"
    );
    // 60 % of the yellow over white, once: blue is 0.4 * 255 + 0.6 * 10.
    let paper = inside.iter().max_by_key(|p| p[0]).expect("pixels");
    assert!((100..=116).contains(&paper[2]), "{paper:?}");
    assert!(saved_text(&copy).contains("/BM/Multiply"));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_stroke_is_taken_out_alone_and_saved_twice_is_there_once() {
    let copy = copy_of("plain.pdf");
    let size = copy.sizes[0];
    let first = [(100.0, 150.0, 2.0), (200.0, 150.0, 2.0)];
    let second = [(100.0, 100.0, 2.0), (200.0, 100.0, 2.0)];
    let near = |y: f32| (140.0, y - 3.0, 160.0, y + 3.0);
    add(&copy, vec![pen("a", 0, &first), pen("b", 0, &second)]);
    let both = std::fs::metadata(&copy.path).expect("metadata").len();

    // As after a crash between the save and the database hearing of it.
    add(&copy, vec![pen("a", 0, &first)]);
    assert_eq!(annotations(&copy), 2);

    take_out(&copy, 0, "a");
    let after = shown(&copy, 0);
    assert!(!red(&after, size, near(150.0)), "still there");
    assert!(red(&after, size, near(100.0)), "the other went");
    assert_eq!(annotations(&copy), 1);
    let saved = saved_text(&copy);
    assert!(
        !saved.contains("/NM(a)"),
        "what was erased is still in the file"
    );
    let one = std::fs::metadata(&copy.path).expect("metadata").len();
    assert!(one < both, "{one} {both}");

    // A name that is not there is no trouble, nor is one of another program's.
    take_out(&copy, 0, "never");
    assert_eq!(annotations(&copy), 1);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn another_programs_ink_is_left_as_it_was() {
    let copy = copy_of("foreign_ink.pdf");
    let size = copy.sizes[0];
    let theirs = (70.0, 610.0, 330.0, 670.0);
    let before = pixels(&render(&copy, 0), size, theirs);
    assert!(before.iter().any(|p| p[0] < 100 && p[2] > 150), "no ink");

    // A save that draws the page (a highlight), ink of our own, and a removal by their name.
    let words = first_run(&render(&copy, 0).chars, 4);
    let highlight = annot::highlight(0, &[words], YELLOW).expect("one line");
    change(&copy, Change::Add(vec![highlight]));
    let line = [(100.0, 300.0, 1.5), (200.0, 320.0, 1.5)];
    add(&copy, vec![pen("a", 0, &line)]);
    take_out(&copy, 0, "other-ink-1");

    // Drawn again it would have one width, not its own widening one.
    assert!(pixels(&shown(&copy, 0), size, theirs) == before);
    // Nor is it left out for having a name asked for.
    assert!(pixels(&without(&copy, 0, &["other-ink-1"]), size, theirs) == before);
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

/// About two pages of handwriting on one: 600 strokes of 60 points.
#[test]
#[ignore = "timing; run with --release --nocapture"]
fn times_a_page_full_of_handwriting() {
    let copy = copy_of("plain.pdf");
    let strokes: Vec<InkStroke> = (0..600)
        .map(|n| {
            let (x, y) = (40.0 + (n % 25) as f32 * 20.0, 80.0 + (n / 25) as f32 * 24.0);
            let line: Vec<_> = (0..60)
                .map(|i| {
                    let t = i as f32 / 60.0 * std::f32::consts::TAU;
                    (x + 8.0 * t.sin() + i as f32 * 0.1, y + 7.0 * t.cos(), 0.8)
                })
                .collect();
            pen(&format!("s{n}"), 0, &line)
        })
        .collect();
    let last = strokes.last().cloned().expect("strokes");
    let before = std::fs::metadata(&copy.path).expect("metadata").len();

    let start = Instant::now();
    add(&copy, strokes);
    println!("saved 600 strokes in {:?}", start.elapsed());
    let after = std::fs::metadata(&copy.path).expect("metadata").len();
    println!("{} kB added", (after - before) / 1024);

    let start = Instant::now();
    add(
        &copy,
        vec![InkStroke {
            id: "one".into(),
            ..last
        }],
    );
    println!("saved one more in {:?}", start.elapsed());

    let names: Vec<String> = (0..600).map(|n| format!("s{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let start = Instant::now();
    render(&copy, 0);
    println!("rendered with them in {:?}", start.elapsed());
    let start = Instant::now();
    without(&copy, 0, &names);
    println!("rendered leaving them out in {:?}", start.elapsed());
}
