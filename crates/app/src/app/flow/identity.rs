//! What the database holds, through copies of a file and changes by other programs.

use std::path::Path;

use notes::Store;

use super::saved_ink::{copy, draw, on_screen, until_written};
use super::*;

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
        assert!(window.app.state.bring.is_some());
        assert_eq!(on_screen(&window), 0);
        window.press(button);
        window.until("the answer", |s| {
            s.bring.is_none() && !s.opening && rendered(s)
        });
        assert_eq!(on_screen(&window), brought);
        drop(window);

        let window = open_at(&path, Some(db.clone()));
        assert!(window.app.state.bring.is_none(), "not asked again");
        assert_eq!(on_screen(&window), brought);
        assert_eq!(strokes(&db, &path), brought);
    }
}
