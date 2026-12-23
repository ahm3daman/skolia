//! Ink through to the database and the PDF: at once, after a pause, on the way out, after a crash.

use std::path::Path;

use notes::{Status, Store};

use super::*;

/// A copy of the plain corpus file and the place for a database beside it.
pub(super) fn copy() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let (path, db) = (dir.path().join("plain.pdf"), dir.path().join("test.db"));
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/plain.pdf");
    std::fs::copy(corpus, &path).expect("copy");
    (dir, path, db)
}

/// Each stroke the database has for the file as it is now.
fn kept(db: &Path, path: &Path) -> Vec<Status> {
    let key = notes::doc_key(path).expect("key");
    let strokes = Store::open(db).expect("database").strokes(&key);
    strokes
        .expect("strokes")
        .into_iter()
        .map(|s| s.status)
        .collect()
}

pub(super) fn annotations(path: &Path) -> usize {
    let bytes = std::fs::read(path).expect("read");
    String::from_utf8_lossy(&bytes)
        .matches("/Subtype/Ink")
        .count()
}

pub(super) fn draw(window: &mut Driven, from_top: f32) {
    let from = pos2(300.0, from_top);
    window.pen_stroke(from, from + vec2(200.0, 20.0));
}

/// Draws nothing until the file on screen has been written again.
#[track_caller]
pub(super) fn until_written(window: &mut Driven) {
    let was = window.app.state.doc.key.clone();
    window.until("the ink to be saved", |s| s.doc.key != was && rendered(s));
}

pub(super) fn on_screen(window: &Driven) -> usize {
    window.app.state.doc.ink.pages.get(&0).map_or(0, Vec::len)
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn ink_is_kept_at_once_written_after_a_pause_and_can_be_erased_next_time() {
    let (_dir, path, db) = copy();
    let original = std::fs::read(&path).expect("read");
    let mut window = open_at(&path, Some(db.clone()));
    draw(&mut window, 200.0);
    draw(&mut window, 400.0);
    // Still resting: the database has them, the file does not.
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(kept(&db, &path), [Status::New, Status::New]);
    assert_eq!(std::fs::read(&path).expect("read"), original);

    until_written(&mut window);
    assert_eq!(annotations(&path), 2);
    // Under the key the file has now.
    assert_eq!(kept(&db, &path), [Status::Saved, Status::Saved]);
    assert_eq!(on_screen(&window), 2);
    drop(window);

    let mut window = open_at(&path, Some(db.clone()));
    assert_eq!(on_screen(&window), 2, "still editable");
    // The eraser swept through the first of them.
    window.key(Key::E, Modifiers::NONE);
    window.drag(pos2(400.0, 190.0), pos2(400.0, 240.0));
    assert_eq!(on_screen(&window), 1);
    until_written(&mut window);
    assert_eq!(annotations(&path), 1);
    assert_eq!(kept(&db, &path), [Status::Saved]);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn ink_drawn_just_before_a_crash_is_back_and_then_written() {
    let (_dir, path, db) = copy();
    let original = std::fs::read(&path).expect("read");
    let mut window = open_at(&path, Some(db.clone()));
    draw(&mut window, 200.0);
    // Gone without being closed. The worker still ends what it was asked, the database's copy.
    drop(window);
    assert_eq!(std::fs::read(&path).expect("read"), original);

    let mut window = open_at(&path, Some(db.clone()));
    assert_eq!(on_screen(&window), 1);
    until_written(&mut window);
    assert_eq!(annotations(&path), 1);
    assert_eq!(kept(&db, &path), [Status::Saved]);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn closing_or_opening_another_file_writes_the_ink_without_waiting() {
    let (dir, path, db) = copy();
    let other = dir.path().join("other.pdf");
    std::fs::copy(&path, &other).expect("copy");

    let mut window = open_at(&path, Some(db.clone()));
    draw(&mut window, 200.0);
    window.app.state.open_file(other.clone());
    window.until("the other file", |s| {
        s.doc.opened.as_ref().is_some_and(|o| o.path == other) && rendered(s)
    });
    assert_eq!(annotations(&path), 1);
    assert_eq!(kept(&db, &path), [Status::Saved]);
    assert_eq!(on_screen(&window), 0);

    draw(&mut window, 200.0);
    eframe::App::on_exit(&mut window.app);
    drop(window);
    assert_eq!(annotations(&other), 1);
    assert_eq!(kept(&db, &other), [Status::Saved]);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn ink_that_cannot_be_written_stays_and_is_said_once() {
    let (_dir, path, db) = copy();
    let mut window = open_at(&path, Some(db.clone()));
    let mut permissions = std::fs::metadata(&path).expect("metadata").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&path, permissions.clone()).expect("permissions");

    draw(&mut window, 200.0);
    window.until("the refusal", |s| s.save_error.is_some());
    let said = window.app.state.save_error.clone().expect("said");
    assert!(said.contains("Drawing not saved in plain.pdf"), "{said}");
    // It does not try again by itself.
    window.app.state.save_error = None;
    for _ in 0..100 {
        window.frame(Vec::new());
    }
    std::thread::sleep(Duration::from_millis(200));
    window.rest();
    assert_eq!(window.app.state.save_error, None);
    assert_eq!(on_screen(&window), 1);
    assert_eq!(kept(&db, &path), [Status::New]);

    // The next stroke takes both with it.
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(&path, permissions).expect("permissions");
    draw(&mut window, 400.0);
    until_written(&mut window);
    assert_eq!(annotations(&path), 2);
    assert_eq!(kept(&db, &path), [Status::Saved, Status::Saved]);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn no_ink_is_taken_or_rubbed_off_while_another_file_is_on_its_way() {
    let (dir, path, db) = copy();
    let other = dir.path().join("other.pdf");
    std::fs::copy(&path, &other).expect("copy");
    let mut window = open_at(&path, Some(db.clone()));
    draw(&mut window, 200.0);
    window.app.state.open_file(other.clone());
    assert!(window.app.state.view.opening);
    window.until("the other file", |s| !s.view.opening && rendered(s));

    draw(&mut window, 200.0);
    // As between picking a file and seeing it.
    window.app.state.view.opening = true;
    draw(&mut window, 400.0);
    assert_eq!(on_screen(&window), 1);
    window.key(Key::E, Modifiers::NONE);
    window.drag(pos2(400.0, 190.0), pos2(400.0, 240.0));
    assert_eq!(on_screen(&window), 1);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn ink_on_a_file_that_could_not_be_identified_is_said_to_be_unsaved() {
    let (_dir, path, db) = copy();
    let mut window = open_at(&path, Some(db));
    window.app.state.doc.key = None;
    draw(&mut window, 200.0);
    let said = window.app.state.save_error.clone().expect("said");
    assert!(said.contains("Drawing not saved"), "{said}");
}
