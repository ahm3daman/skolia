//! What the database holds, through copies of a file and changes by other programs.

use std::path::Path;

use notes::Store;

use super::saved_ink::{annotations, copy, draw, on_screen, until_written};
use super::*;

/// Draws on a copy, then puts the copy as it was before back in its place: another edition,
/// with none of the ink.
fn replaced_without_the_ink() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let (dir, path, db) = copy();
    let mut bytes = std::fs::read(&path).expect("read");
    let mut window = open_at(&path, Some(db.clone()));
    draw(&mut window, 200.0);
    until_written(&mut window);
    drop(window);
    bytes.extend(b"\n% another edition\n");
    std::fs::write(&path, bytes).expect("write");
    (dir, path, db)
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn ink_brought_to_a_version_without_it_is_written_into_it() {
    let (_dir, path, db) = replaced_without_the_ink();
    assert_eq!(annotations(&path), 0);
    let mut window = open_at(&path, Some(db));
    window.press("Bring them");
    window.until("the answer", |s| {
        s.doc.bring.is_none() && !s.view.opening && rendered(s)
    });
    until_written(&mut window);
    assert_eq!((on_screen(&window), annotations(&path)), (1, 1));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn ink_from_a_page_the_new_version_lacks_does_not_stop_saving() {
    let (dir, plain, db) = copy();
    let path = dir.path().join("equations.pdf");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    std::fs::copy(corpus.join("equations.pdf"), &path).expect("copy");
    let mut window = open_at(&path, Some(db.clone()));
    window.app.state.view.jump_to_page = Some(1);
    window.until("the second page", |s| {
        s.view.current_page == 1 && s.doc.text.contains_key(&1)
    });
    window.rest();
    draw(&mut window, 300.0);
    until_written(&mut window);
    drop(window);
    // A shorter version, of one page, takes its place.
    std::fs::copy(&plain, &path).expect("copy");

    let mut window = open_at(&path, Some(db));
    window.press("Bring them");
    window.until("the answer", |s| {
        s.doc.bring.is_none() && !s.view.opening && rendered(s)
    });
    // The brought stroke has no page here, but its save still rewrites the file: draw during it.
    window.until("that save to start", |s| s.doc.ink.due_in(0.0).is_none());
    draw(&mut window, 300.0);
    until_written(&mut window);
    if annotations(&path) == 0 {
        // That was the brought stroke's save; the drawn one is in the next.
        until_written(&mut window);
    }
    assert_eq!(annotations(&path), 1);
    assert_eq!(window.app.state.save_error, None);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn bringing_waits_for_words_being_typed() {
    let (_dir, path, db) = replaced_without_the_ink();
    let mut window = open_at(&path, Some(db));
    // Room for the text box beside the question.
    window.size = vec2(1600.0, 900.0);
    window.rest();
    window.app.state.tool = Some(MarkKind::TextBox);
    window.click(pos2(1150.0, 650.0));
    window.type_text("not saved yet");
    window.press("Bring them");
    window.rest();
    assert!(
        window.app.state.doc.editor.is_some(),
        "the words are still there"
    );
    assert!(window.app.state.doc.bring.is_some(), "and still asked");
    assert!(window.app.state.save_error.is_some(), "and it says why");
}

fn strokes(db: &Path, path: &Path) -> usize {
    let key = notes::doc_key(path).expect("key");
    let store = Store::open(db).expect("database");
    store.strokes(&key).expect("strokes").len()
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn drawing_in_one_of_two_identical_files_leaves_the_other_its_own_ink() {
    let (dir, path, db) = copy();
    let mut window = open_at(&path, Some(db.clone()));
    draw(&mut window, 200.0);
    until_written(&mut window);
    drop(window);
    let other = dir.path().join("other.pdf");
    std::fs::copy(&path, &other).expect("copy");
    drop(open_at(&other, Some(db.clone())));

    let mut window = open_at(&path, Some(db.clone()));
    draw(&mut window, 400.0);
    until_written(&mut window);
    drop(window);

    assert_eq!((strokes(&db, &path), strokes(&db, &other)), (2, 1));
    let window = open_at(&other, Some(db.clone()));
    assert_eq!(on_screen(&window), 1, "still editable");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_file_changed_by_another_program_is_asked_about_once() {
    for (button, brought) in [("Bring them", 1), ("Leave them", 0)] {
        let (_dir, path, db) = copy();
        let mut window = open_at(&path, Some(db.clone()));
        draw(&mut window, 200.0);
        until_written(&mut window);
        drop(window);
        // As another program's save: still the same PDF, but not the same bytes.
        let mut bytes = std::fs::read(&path).expect("read");
        bytes.extend(b"\n% saved elsewhere\n");
        std::fs::write(&path, bytes).expect("write");

        let mut window = open_at(&path, Some(db.clone()));
        assert!(window.app.state.doc.bring.is_some());
        assert_eq!(on_screen(&window), 0);
        window.press(button);
        window.until("the answer", |s| {
            s.doc.bring.is_none() && !s.view.opening && rendered(s)
        });
        assert_eq!(on_screen(&window), brought);
        drop(window);

        let window = open_at(&path, Some(db.clone()));
        assert!(window.app.state.doc.bring.is_none(), "not asked again");
        assert_eq!(on_screen(&window), brought);
        assert_eq!(strokes(&db, &path), brought);
    }
}
