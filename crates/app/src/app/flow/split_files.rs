//! Two PDFs side by side: whatever is changed in one is written into that one, however soon the
//! other is turned to. A mistake here writes into the wrong file.

use std::path::Path;

use ink::NOTEBOOK;

use super::saved_ink::copy;
use super::split::two_files;
use super::*;

/// What a file has, read back in a window of its own.
#[derive(Debug, PartialEq)]
struct Contents {
    /// Those without a comment.
    highlights: usize,
    comments: Vec<String>,
    boxes: Vec<String>,
    /// The strokes on the page and in the notebook.
    ink: (usize, usize),
    notes: Vec<String>,
    letters: Vec<char>,
    turns: Option<u8>,
    pictures: usize,
}

fn contents(path: &Path, db: &Path) -> Contents {
    let window = open_at(path, Some(db.to_owned()));
    let doc = &window.app.state.doc;
    assert_eq!(
        doc.bring, None,
        "Skolia's own saves are not another program's"
    );
    let said = |kind| {
        let marks = window.marks(kind).into_iter().map(|m| m.text);
        marks.filter(|text| !text.is_empty()).collect::<Vec<_>>()
    };
    let strokes = |page| doc.ink.pages.get(&page).map_or(0, Vec::len);
    let plain = window.marks(MarkKind::Highlight);
    Contents {
        highlights: plain.iter().filter(|m| m.text.is_empty()).count(),
        comments: said(MarkKind::Highlight),
        boxes: said(MarkKind::TextBox),
        ink: (strokes(0), strokes(NOTEBOOK)),
        notes: doc
            .notes
            .list
            .iter()
            .flatten()
            .map(|n| n.body.clone())
            .collect(),
        letters: doc.place_marks.iter().map(|m| m.letter).collect(),
        turns: doc.rotations.get(&0).copied(),
        pictures: doc.notes.pictures.len(),
    }
}

fn is_quiet(doc: &Document) -> bool {
    let idle = doc.saving.is_none() && !doc.changing && doc.editor.is_none();
    idle && doc.ink.settled()
}

impl Driven {
    /// Waits until nothing is being written for either side, and both show their page as it is.
    #[track_caller]
    fn settle(&mut self) {
        self.until("both sides to be written", |s| {
            let other = s.other.as_ref().and_then(|o| o.doc.as_ref());
            let seen = |doc: &Document| doc.marks.contains_key(&0) && doc.text.contains_key(&0);
            let done = |doc: &Document| is_quiet(doc) && seen(doc);
            done(&s.doc) && other.is_none_or(done)
        });
        self.rest();
    }

    fn highlight(&mut self, from: usize) {
        let words = Selection {
            anchor: (0, from),
            head: (0, from + 3),
        };
        let doc = self.app.state.doc.handle().expect("a document");
        crate::annotations::highlight(&mut self.app.state, doc, words, 0);
    }

    /// Comments on the first words of the view in use.
    fn comment(&mut self, text: &str) {
        self.app.state.view.selection = Some(Selection {
            anchor: (0, 0),
            head: (0, 8),
        });
        self.rest();
        self.press("Comment");
        self.type_text(text);
        self.key(Key::Enter, Modifiers::CTRL);
    }

    fn text_box(&mut self, text: &str) {
        let at = self.sides().0.right_center() - vec2(80.0, 0.0);
        self.app.state.tool = Some(MarkKind::TextBox);
        self.click(at);
        self.type_text(text);
        self.key(Key::Enter, Modifiers::CTRL);
    }

    /// The pen on the page of one side, which need not be the one in use.
    fn write_on(&mut self, side: egui::Rect, from_top: f32) {
        let from = side.center_top() + vec2(-60.0, from_top);
        self.pen_stroke(from, from + vec2(120.0, 15.0));
    }
}

/// Every kind of change, made in turn on the left and the right without waiting for the first to
/// be written, more of each on the right.
fn change_both(window: &mut Driven) {
    // On the right first, which is in use.
    window.highlight(20);
    window.f6();
    window.highlight(40);
    window.f6();
    window.settle();
    window.highlight(60);
    window.settle();

    window.comment("right words");
    window.f6();
    window.comment("left words");
    window.f6();
    window.settle();

    window.text_box("right box");
    window.f6();
    window.text_box("left box");
    window.settle();

    // The left is in use; the pen goes straight to the right, and back.
    let (left, right) = window.sides();
    assert!(left.left() < right.left());
    window.write_on(right, 200.0);
    window.write_on(left, 230.0);
    window.write_on(right, 260.0);
    window.settle();

    // Marks, a turned page and a note, the last still being typed as the other side is used.
    window.click(left.center_bottom() - vec2(0.0, 40.0));
    window.tap(Key::M);
    window.tap(Key::L);
    window.f6();
    window.tap(Key::M);
    window.tap(Key::R);
    window.app.state.view.rotate_request = Some((0, 1));
    window.rest();
    window.press("Notes");
    window.press("Add note on page 1");
    window.type_text("right note");
    window.f6();
    window.press("Add note on page 1");
    window.type_text("left note");
    window.f6();
    window.rest();
}

fn changed(side: &str, letter: char) -> Contents {
    let right = side == "right";
    let more = usize::from(right);
    Contents {
        highlights: 1 + more,
        comments: vec![format!("{side} words")],
        boxes: vec![format!("{side} box")],
        ink: (1 + more, 0),
        notes: vec![format!("{side} note")],
        letters: vec![letter],
        turns: right.then_some(1),
        pictures: 0,
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn every_change_goes_into_the_file_it_was_made_in() {
    let (dir, left, db) = copy();
    let right = dir.path().join("two_column.pdf");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    std::fs::copy(corpus.join("two_column.pdf"), &right).expect("copy");
    let mut window = two_files(&left, &right, &db);
    change_both(&mut window);
    assert_eq!(window.app.state.save_error, None);
    eframe::App::on_exit(&mut window.app);
    drop(window);
    assert_eq!(contents(&left, &db), changed("left", 'L'));
    assert_eq!(contents(&right, &db), changed("right", 'R'));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn identical_copies_part_at_the_first_change_and_mix_nothing_written_after() {
    let (dir, left, db) = copy();
    let right = dir.path().join("other.pdf");
    std::fs::copy(&left, &right).expect("copy");
    let mut window = two_files(&left, &right, &db);
    // Unwritten on both at once, under the one identity they still share.
    let (used, other) = window.sides();
    window.write_on(used, 200.0);
    window.write_on(other, 230.0);
    window.write_on(used, 260.0);
    window.settle();
    window.key(Key::F6, Modifiers::NONE);
    window.rest();
    drop(window);
    let ink = |path| contents(path, &db).ink.0;
    assert_eq!((ink(&left), ink(&right)), (1, 2));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_notebook_and_its_pictures_are_those_of_the_side_in_use() {
    let (dir, left, db) = copy();
    let right = dir.path().join("two_column.pdf");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    std::fs::copy(corpus.join("two_column.pdf"), &right).expect("copy");
    let mut window = two_files(&left, &right, &db);
    window.press("Notes");
    window.press("Handwritten");
    window.rest();
    let paper = |window: &Driven| {
        let [r, g, b] = theme::NOTEBOOK_PAPER;
        let color = egui::Color32::from_rgb(r, g, b);
        let mut shapes = window.painted.iter();
        shapes.find_map(|c| filled_at(&c.shape, color))
    };
    let write = |window: &mut Driven| {
        let at = paper(window).expect("a notebook page");
        window.pen_stroke(at - vec2(60.0, 0.0), at + vec2(60.0, 10.0));
    };
    write(&mut window);
    window.f6();
    window.rest();
    write(&mut window);
    write(&mut window);
    window.f6();
    window.rest();

    // Sent from the right; the left is in use before the picture is there.
    let used = window.sides().0;
    window.app.state.tool = Some(MarkKind::Highlight);
    let from = used.center() - vec2(60.0, 40.0);
    window.drag(from, from + vec2(120.0, 60.0));
    window.press("Send to notebook");
    window.f6();
    window.until("the picture", |s| {
        let other = s.other.as_ref().and_then(|o| o.doc.as_ref());
        other.is_some_and(|doc| !doc.notes.pictures.is_empty())
    });
    assert!(window.app.state.doc.notes.pictures.is_empty());
    drop(window);
    let (left, right) = (contents(&left, &db), contents(&right, &db));
    assert_eq!((left.ink, left.pictures), ((0, 2), 0));
    assert_eq!((right.ink, right.pictures), ((0, 1), 1));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn two_views_of_one_file_show_the_same_changes_and_write_them_once() {
    let (_dir, path, db) = copy();
    let mut window = super::split::split(&path, &db);
    let (used, other) = window.sides();
    window.highlight(20);
    window.settle();
    window.write_on(used, 200.0);
    window.write_on(other, 230.0);
    window.settle();
    // A comment opened on one side is one editor, not two.
    window.comment("said once");
    window.settle();
    assert_eq!(window.app.state.save_error, None);
    drop(window);
    let found = contents(&path, &db);
    assert_eq!((found.highlights, found.ink), (1, (2, 0)));
    assert_eq!(found.comments, ["said once"]);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_save_that_fails_leaves_the_other_file_alone() {
    let (dir, left, db) = copy();
    let right = dir.path().join("two_column.pdf");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    std::fs::copy(corpus.join("two_column.pdf"), &right).expect("copy");
    let mut window = two_files(&left, &right, &db);
    let mut permissions = std::fs::metadata(&right).expect("metadata").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&right, permissions.clone()).expect("permissions");

    // Refused on the right while the left is in use, with a save of its own on the way.
    window.comment("cannot be kept");
    window.f6();
    window.highlight(40);
    window.until("the refusal", |s| s.save_error.is_some());
    window.until("the left save", |s| is_quiet(&s.doc) && rendered(s));
    assert_eq!(window.marks(MarkKind::Highlight).len(), 1);
    window.f6();
    let editor = window.app.state.doc.editor.as_ref();
    assert!(editor.is_some_and(|e| !e.saving), "to be tried again");

    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(&right, permissions).expect("permissions");
    window.key(Key::Enter, Modifiers::CTRL);
    window.until("the second try", |s| s.doc.editor.is_none());
    window.settle();
    drop(window);
    assert_eq!(contents(&left, &db).highlights, 1);
    assert_eq!(contents(&right, &db).comments, ["cannot be kept"]);
}
