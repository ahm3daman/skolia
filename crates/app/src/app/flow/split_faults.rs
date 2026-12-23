//! What the phase 5 review found wrong with a split window.

use super::saved_ink::{copy, on_screen, until_written};
use super::split::two_files;
use super::*;

/// One file on the left and another on the right, which is in use.
fn pair() -> (tempfile::TempDir, PathBuf, Driven) {
    let (dir, left, db) = copy();
    let right = dir.path().join("two_column.pdf");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    std::fs::copy(corpus.join("two_column.pdf"), &right).expect("copy");
    let window = two_files(&left, &right, &db);
    (dir, left, window)
}

/// Changes the file as another program's save would: still the same PDF, but not the same bytes.
fn change_elsewhere(path: &std::path::Path) {
    let mut bytes = std::fs::read(path).expect("read");
    bytes.extend(b"\n% saved elsewhere\n");
    std::fs::write(path, bytes).expect("write");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn turning_to_the_other_side_takes_the_keyboard_out_of_the_find_box() {
    let (_dir, _, mut window) = pair();
    window.key(Key::F, Modifiers::CTRL);
    window.rest();
    window.type_text("the");
    window.f6();
    window.rest();
    window.type_text("lost");
    window.rest();
    let other = &window.app.state.other.as_ref().expect("split").view;
    assert_eq!(other.search.query, "the");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_side_whose_file_does_not_open_keeps_the_toolbar() {
    let (dir, _, mut window) = pair();
    let bad = dir.path().join("bad.pdf");
    std::fs::write(&bad, "not a pdf").expect("write");
    window.app.state.open_file(bad);
    window.until("the failure", |s| !s.view.opening);
    // Nothing on it may need a document.
    for button in ["Notes", "Make searchable", "Fit width", "Text box", "Pen"] {
        window.press(button);
    }
    window.press("Library");
    assert!(window.app.state.library_view.take().is_some());
    window.press("Split view");
    assert!(window.app.state.other.is_none(), "the split can be ended");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_file_changed_elsewhere_and_picked_on_the_other_side_is_shown_as_it_is_now() {
    let (_dir, left, mut window) = pair();
    window.f6();
    let from = window.sides().0.center_top() + vec2(0.0, 200.0);
    window.pen_stroke(from, from + vec2(120.0, 20.0));
    until_written(&mut window);
    window.f6();
    change_elsewhere(&left);

    window.app.state.open_file(left.clone());
    window.until("one file", |s| s.shared() && !s.view.opening && rendered(s));
    assert!(window.app.state.doc.bring.is_some(), "asked about its ink");
    window.press("Bring them");
    window.until("the answer", |s| {
        s.doc.bring.is_none() && !s.view.opening && rendered(s)
    });
    assert_eq!(on_screen(&window), 1);
    assert!(window.app.state.shared());

    // It can be written, which the old copy could not.
    window.app.state.view.area = Some((0, (100.0, 100.0, 200.0, 200.0)));
    window.rest();
    window.key(Key::Num1, Modifiers::NONE);
    window.until("the highlight", |s| {
        let marks = s.doc.marks.get(&0).into_iter().flatten();
        s.save_error.is_some() || marks.into_iter().any(|m| m.kind == MarkKind::Highlight)
    });
    assert_eq!(window.app.state.save_error, None);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn words_being_typed_in_a_file_changed_elsewhere_are_not_dropped() {
    let (_dir, left, mut window) = pair();
    window.f6();
    window.app.state.tool = Some(MarkKind::TextBox);
    let spot = window.sides().0.center();
    window.click(spot);
    window.type_text("half typed");
    window.rest();
    let was = window.app.state.doc.handle();
    window.f6();
    change_elsewhere(&left);

    window.app.state.open_file(left);
    window.until("one file", |s| s.shared() && !s.view.opening);
    let state = &window.app.state;
    assert_eq!(state.doc.handle(), was);
    assert!(state.doc.editor.is_some() && state.save_error.is_some());
}
