//! Writing in the notebook: pen and mouse, back after reopening, and never in the PDF.

use ink::{Stroke, NOTEBOOK};
use notes::Paper;

use super::saved_ink::{copy, until_written};
use super::*;

/// The middle of the notebook's first page, once it shows.
fn paper(window: &Driven) -> Pos2 {
    let [r, g, b] = theme::NOTEBOOK_PAPER;
    let color = egui::Color32::from_rgb(r, g, b);
    let mut shapes = window.painted.iter();
    let at = shapes.find_map(|c| filled_at(&c.shape, color));
    at.expect("a notebook page")
}

fn strokes(window: &Driven, page: u32) -> Vec<Stroke> {
    let drawn = window
        .app
        .state
        .doc
        .ink
        .pages
        .get(&page)
        .into_iter()
        .flatten();
    drawn.map(|d| d.stroke.clone()).collect()
}

/// The window with the notebook open beside the document.
fn open_notebook(path: &std::path::Path, db: &std::path::Path) -> Driven {
    let mut window = open_at(path, Some(db.to_owned()));
    window.size = vec2(1200.0, 700.0);
    window.press("Notes");
    window.press("Handwritten");
    window.rest();
    window
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn handwriting_comes_back_with_every_sample_and_never_reaches_the_pdf() {
    let (_dir, path, db) = copy();
    let original = std::fs::read(&path).expect("read");
    let mut window = open_notebook(&path, &db);
    window.press("Grid");

    // The pen writes with no brush held, the mouse with one.
    window.rest();
    let middle = paper(&window);
    window.pen_stroke(middle - vec2(100.0, 40.0), middle + vec2(80.0, -20.0));
    window.key(Key::M, Modifiers::SHIFT);
    window.drag(middle - vec2(100.0, -40.0), middle + vec2(80.0, 40.0));
    window.rest();
    let written = strokes(&window, NOTEBOOK);
    assert_eq!(written.len(), 2);
    assert!(written.iter().all(|s| s.samples.len() > 1));
    assert_eq!(strokes(&window, 0), [], "nothing on the document");
    // Long past the pause after which page ink is saved into the file.
    for _ in 0..80 {
        window.frame(Vec::new());
    }
    window.app.state.flush_ink();
    drop(window);
    assert_eq!(std::fs::read(&path).expect("read"), original);

    let mut window = open_notebook(&path, &db);
    assert_eq!(strokes(&window, NOTEBOOK), written);
    assert_eq!(window.app.state.doc.notes.paper, Paper::Grid);

    // Ink on the page is saved into the file, and the notebook goes with the new file.
    window.key(Key::P, Modifiers::NONE);
    window.rest();
    let page = pos2(300.0, 300.0);
    window.drag(page, page + vec2(100.0, 20.0));
    until_written(&mut window);
    drop(window);
    let mut window = open_notebook(&path, &db);
    assert_eq!(strokes(&window, NOTEBOOK), written);
    assert_eq!(strokes(&window, 0).len(), 1);

    // The eraser takes a notebook stroke for good.
    window.key(Key::E, Modifiers::NONE);
    window.rest();
    let middle = paper(&window);
    let pages = window.app.state.doc.notes.notebook_pages;
    assert_eq!(pages, 2, "a clean one after the written one");
    window.drag(middle - vec2(0.0, 80.0), middle + vec2(0.0, 80.0));
    window.rest();
    assert_eq!(strokes(&window, NOTEBOOK), []);
    assert_eq!(
        window.app.state.doc.notes.notebook_pages, pages,
        "none goes while it is open"
    );
    drop(window);
    let window = open_notebook(&path, &db);
    assert_eq!(strokes(&window, NOTEBOOK), []);
    assert_eq!(window.app.state.save_error, None);
}
