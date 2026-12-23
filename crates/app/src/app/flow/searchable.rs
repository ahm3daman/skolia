//! A scanned book made searchable in the open window: its words can be used at once, nothing done
//! meanwhile is lost, and nothing is written that was not asked for.

use super::brushes::a_line_of_text;
use super::saved_ink::{annotations, draw, on_screen};
use super::split::two_files;
use super::*;
use crate::searchable::{self, Searchable};

const ASK: &str = "Make searchable";
const DONE: &str = "Made 4 pages of scan_book.pdf searchable. 1 page had text already.";

/// A copy of the scanned book and the place for a database beside it.
fn scan() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let (path, db) = (dir.path().join("scan_book.pdf"), dir.path().join("test.db"));
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/scan_book.pdf");
    std::fs::copy(corpus, &path).expect("copy");
    (dir, path, db)
}

fn ended(doc: &Document) -> Option<&str> {
    match &doc.searchable {
        Some(Searchable::Ended(said)) => Some(said),
        _ => None,
    }
}

impl Driven {
    #[track_caller]
    fn ends_with(&mut self, message: &str) {
        self.until("the reading to end", |s| ended(&s.doc).is_some());
        assert_eq!(ended(&self.app.state.doc), Some(message));
        self.rest();
    }

    fn text(&self, page: u32) -> String {
        let chars = self.app.state.doc.text.get(&page);
        chars.into_iter().flatten().map(|c| c.ch).collect()
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_scan_is_searched_selected_highlighted_and_ruled_without_reopening() {
    let (_dir, path, db) = scan();
    let mut window = open_at(&path, Some(db.clone()));
    assert_eq!(window.text(0), "");
    window.tap(Key::F7);
    window.key(Key::F, Modifiers::CTRL);
    window.rest();
    window.type_text("the");
    window.until("the search", |s| !s.view.search.is_searching());
    let before = window.app.state.view.search.hits.len();
    // Down on the skewed page, which the search must not leave.
    window.app.state.view.jump_to_page = Some(1);
    window.rest();
    let place = window.app.state.view.scroll_offset;

    window.press(ASK);
    window.ends_with(DONE);
    window.until("the page", |s| {
        s.doc.text.contains_key(&1) && !s.view.search.is_searching()
    });
    let hits = &window.app.state.view.search.hits;
    assert!(hits.len() > before + 20, "{before}, then {}", hits.len());
    let text = window.text(1);
    let first = "Chapter 2. What the Visitor Found\r\nThe error did not grow steadily.";
    assert!(text.starts_with(first), "{text:?}");
    let moved = window.app.state.view.scroll_offset - place;
    assert!(moved.length() < 1.0, "{moved:?}");
    window.key(Key::Escape, Modifiers::NONE);
    window.press("Dismiss");
    assert!(window.app.state.doc.searchable.is_none());

    // The ruler has real lines to stand on, also on this page, which leans.
    while !window.read().starts_with("The error did not grow") {
        window.down();
    }
    let line = window.read();
    assert!(line.ends_with("rose and fell with the moon,"), "{line:?}");
    window.tap(Key::F7);

    // Words are selected with the mouse, and highlighted.
    window.app.state.view.jump_to_page = Some(0);
    window.rest();
    a_line_of_text(&mut window);
    window.key(Key::Num1, Modifiers::NONE);
    window.until("the highlight", |s| {
        s.doc.saving.is_none() && s.doc.marks.get(&0).is_some_and(|marks| marks.len() == 1)
    });

    // Asked again, there is nothing to do, and the file is not written.
    let bytes = std::fs::read(&path).expect("read");
    window.press(ASK);
    window.ends_with("Nothing was added to scan_book.pdf. 5 pages had text already.");
    assert_eq!(std::fs::read(&path).expect("read"), bytes);
    assert_eq!(window.app.state.save_error, None);
    drop(window);

    let window = open_at(&path, Some(db));
    assert!(window.text(0).starts_with("Chapter 1. The Lighthouse"));
    assert_eq!(window.marks(MarkKind::Highlight).len(), 1);
    assert_eq!(window.app.state.doc.bring, None);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn what_is_done_while_a_scan_is_read_is_kept_with_the_new_file() {
    let (_dir, path, db) = scan();
    let mut window = open_at(&path, Some(db.clone()));
    window.rest();
    window.tap(Key::M);
    window.tap(Key::A);
    searchable::start(&mut window.app.state);
    draw(&mut window, 300.0);
    window.press("Notes");
    window.press("Add note on page 1");
    window.type_text("while it reads");
    window.key(Key::Enter, Modifiers::CTRL);
    window.ends_with(DONE);
    // One more, whose place in the file is found after the words were written.
    draw(&mut window, 400.0);
    window.until("the ink", |s| s.doc.ink.settled() && rendered(s));
    drop(window);

    assert_eq!(annotations(&path), 2);
    let window = open_at(&path, Some(db));
    let doc = &window.app.state.doc;
    assert!(window.text(0).starts_with("Chapter 1."));
    assert_eq!((on_screen(&window), &doc.bring), (2, &None));
    let notes: Vec<_> = doc.notes.list.iter().flatten().map(|n| &n.body).collect();
    assert_eq!(notes, ["while it reads"]);
    let letters: Vec<_> = doc.place_marks.iter().map(|m| m.letter).collect();
    assert_eq!(letters, ['A']);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_words_go_into_the_file_that_was_asked_for_whichever_side_is_in_use() {
    let (dir, left, db) = scan();
    let right = dir.path().join("other_scan.pdf");
    std::fs::copy(&left, &right).expect("copy");
    let untouched = std::fs::read(&right).expect("read");
    let mut window = two_files(&left, &right, &db);
    window.f6();
    window.press(ASK);
    window.f6();
    let other = |s: &State| {
        let doc = s.other.as_ref().and_then(|o| o.doc.as_ref());
        doc.and_then(ended).map(str::to_owned)
    };
    window.until("the left one", |s| other(s).is_some());
    assert_eq!(other(&window.app.state).as_deref(), Some(DONE));
    window.rest();
    assert!(window.find(DONE).is_some(), "said over both sides");
    assert!(window.app.state.doc.searchable.is_none());
    assert_eq!(std::fs::read(&right).expect("read"), untouched);
    assert_eq!(window.text(0), "");
    window.f6();
    window.until("its page", rendered);
    assert!(window.text(0).starts_with("Chapter 1."));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn cancelled_closed_or_changed_on_disk_the_file_stays_as_it_was() {
    let (_dir, path, db) = scan();
    let original = std::fs::read(&path).expect("read");
    let mut window = open_at(&path, Some(db));

    // While it is read.
    searchable::start(&mut window.app.state);
    window.frame(Vec::new());
    window.frame(Vec::new());
    assert!(window
        .find("Reading scan_book.pdf: page 1 of 5")
        .or(window.find("Reading scan_book.pdf: page 2 of 5"))
        .is_some());
    let cancel = window.find("Cancel").expect("a button");
    window.click(cancel);
    window.ends_with("Cancelled: scan_book.pdf is as it was.");

    // While it is written.
    searchable::start(&mut window.app.state);
    while !matches!(
        window.app.state.doc.searchable,
        Some(Searchable::Writing { .. })
    ) {
        searchable::poll(&mut window.app.state);
        assert_eq!(ended(&window.app.state.doc), None);
    }
    searchable::cancel(&window.app.state);
    window.ends_with("Searchable text not added to scan_book.pdf: cancelled");
    assert_eq!(std::fs::read(&path).expect("read"), original);
    assert_eq!(window.app.state.save_error, None, "said once is enough");

    // Another program wrote it meanwhile.
    let mut changed = original.clone();
    changed.extend(b"\n% changed\n");
    std::fs::write(&path, &changed).expect("write");
    window.press(ASK);
    window.ends_with(
        "Searchable text not added to scan_book.pdf: the file has changed on disk; open it again",
    );
    assert_eq!(std::fs::read(&path).expect("read"), changed);

    searchable::start(&mut window.app.state);
    window.app.state.close_document();
    let said = window.app.state.save_error.take();
    let closed = "scan_book.pdf was closed before it was made searchable.";
    assert_eq!(said.as_deref(), Some(closed));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn picked_again_while_it_is_read_the_file_is_not_written() {
    let (_dir, path, db) = scan();
    let original = std::fs::read(&path).expect("read");
    let mut window = open_at(&path, Some(db));
    searchable::start(&mut window.app.state);
    window.app.state.open_file(path.clone());
    let work = window.app.state.doc.searchable.as_ref();
    let (_, progress, _) = work.and_then(Searchable::work).expect("still ending");
    assert!(progress.cancelled());
    window.until("it read again", |s| !s.view.opening && rendered(s));
    let said = window.app.state.save_error.as_deref();
    let closed = "scan_book.pdf was closed before it was made searchable.";
    assert_eq!(said, Some(closed));
    assert_eq!(std::fs::read(&path).expect("read"), original);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_hit_in_hand_is_still_in_hand_once_there_are_more() {
    let (_dir, path, db) = scan();
    let mut window = open_at(&path, Some(db));
    window.key(Key::F, Modifiers::CTRL);
    window.rest();
    window.type_text("the");
    window.until("the search", |s| !s.view.search.is_searching());
    // Page 4 is the one with text.
    window.app.state.view.search.go_next();
    let in_hand = |window: &Driven| {
        let search = &window.app.state.view.search;
        let hit = &search.hits[search.current.expect("a hit in hand")];
        (hit.page_index, hit.rects.clone())
    };
    let before = in_hand(&window);
    assert_eq!(before.0, 3);
    window.press(ASK);
    window.ends_with(DONE);
    window.until("the search", |s| !s.view.search.is_searching());
    assert!(window.app.state.view.search.current > Some(1));
    assert_eq!(in_hand(&window), before);
}
