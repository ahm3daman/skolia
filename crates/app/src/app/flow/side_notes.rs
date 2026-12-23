//! Side notes: from words selected, to a note, and back to the words.

use std::path::Path;

use notes::{SideNote, Store};

use super::brushes::a_line_of_text;
use super::saved_ink::copy;
use super::*;

/// The box outlined in `shape`, if it is the note's.
fn outline(shape: &Shape) -> Option<egui::Rect> {
    let [r, g, b] = theme::NOTE_MARK;
    match shape {
        Shape::Rect(s) if s.stroke.color == egui::Color32::from_rgb(r, g, b) => Some(s.rect),
        Shape::Vec(shapes) => shapes.iter().find_map(outline),
        _ => None,
    }
}

fn kept(db: &Path, path: &Path) -> Vec<SideNote> {
    let key = notes::doc_key(path).expect("key");
    Store::open(db)
        .expect("database")
        .notes(&key)
        .expect("notes")
}

fn on_page(s: &State, page: u32) -> bool {
    s.view.current_page == page && s.doc.text.contains_key(&page)
}

impl Driven {
    /// Scrolls to the second page, then clicks the note reading `body`, and checks that its
    /// words are outlined where they can be seen.
    #[track_caller]
    fn leave_and_come_back(&mut self, body: &str) {
        self.app.state.doc.notes.shown = None;
        self.app.state.view.jump_to_page = Some(1);
        self.until("the second page", |s| on_page(s, 1));
        self.rest();
        self.press(body);
        self.until("the note's page", |s| on_page(s, 0));
        self.rest();
        let found = self.painted.iter().find_map(|c| {
            let seen = outline(&c.shape)?;
            Some((seen, c.clip_rect))
        });
        let (words, view) = found.expect("the words are outlined");
        assert!(view.contains_rect(words), "{words:?} is outside {view:?}");
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_note_on_selected_words_jumps_back_to_them_also_turned_and_reopened() {
    let (dir, _plain, db) = copy();
    let path = dir.path().join("equations.pdf");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    std::fs::copy(corpus.join("equations.pdf"), &path).expect("copy");
    let original = std::fs::read(&path).expect("read");
    let mut window = open_at(&path, Some(db.clone()));
    window.app.state.view.zoom = ZoomMode::Custom(2.0);
    window.rest();

    let (from, to) = a_line_of_text(&mut window);
    window.drag(from, to);
    window.rest();
    assert!(
        window.app.state.view.selection.is_some(),
        "words to tie it to"
    );
    window.press("Note");
    assert!(window.app.state.panel.open && window.app.state.doc.notes.draft.is_some());

    // The keys that highlight, draw and erase are only letters here.
    for key in [Key::Num1, Key::P, Key::E, Key::X, Key::M] {
        window.key(key, Modifiers::NONE);
    }
    window.type_text("why 1 p e x m");
    assert_eq!(window.app.state.ink.held, None);
    assert_eq!(window.app.state.doc.saving, None);
    window.key(Key::Enter, Modifiers::CTRL);
    window.rest();
    assert!(
        window.app.state.doc.notes.draft.is_none(),
        "Ctrl+Enter saves"
    );
    window.leave_and_come_back("why 1 p e x m");

    window.app.state.view.rotate_request = Some((0, 1));
    window.rest();
    window.leave_and_come_back("why 1 p e x m");
    drop(window);

    let notes = kept(&db, &path);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].page, 0);
    assert!(notes[0].rect.is_some() && !notes[0].quote.is_empty());
    assert_eq!(
        std::fs::read(&path).expect("read"),
        original,
        "not in the PDF"
    );

    let mut window = open_at(&path, Some(db));
    window.press("Notes");
    window.app.state.view.zoom = ZoomMode::Custom(2.0);
    window.rest();
    window.leave_and_come_back("why 1 p e x m");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_page_note_is_edited_deleted_and_never_dropped_unasked() {
    let (dir, path, db) = copy();
    let other = dir.path().join("other.pdf");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    std::fs::copy(corpus.join("two_column.pdf"), &other).expect("copy");
    let mut window = open_at(&path, Some(db.clone()));
    window.press("Notes");

    // Esc gives it up.
    window.press("Add note on page 1");
    window.type_text("never mind");
    window.key(Key::Escape, Modifiers::NONE);
    window.rest();
    assert!(window.app.state.doc.notes.draft.is_none());

    // Ctrl+P and another file: what was typed is saved on the way.
    window.press("Add note on page 1");
    window.type_text("half typed");
    window.app.state.open_file(other.clone());
    window.until("the other file", |s| !s.view.opening && rendered(s));
    assert_eq!(window.app.state.doc.notes.list, Some(Vec::new()));
    window.app.state.open_file(path.clone());
    window.until("the first file", |s| !s.view.opening && rendered(s));
    assert_eq!(kept(&db, &path)[0].body, "half typed");

    window.press("Edit");
    window.type_text(" and more");
    window.press("Save");
    drop(window);
    assert_eq!(kept(&db, &path)[0].body, "half typed and more");

    let mut window = open_at(&path, Some(db.clone()));
    window.press("Notes");
    window.press("Edit");
    window.press("Delete");
    drop(window);
    assert_eq!(kept(&db, &path), []);
}

/// The colour dot in `shape` filled with `rgb`; the first is the filter's, above the cards.
fn dot(shape: &Shape, [r, g, b]: [u8; 3]) -> Option<Pos2> {
    match shape {
        Shape::Circle(c) if c.fill == egui::Color32::from_rgb(r, g, b) => Some(c.center),
        Shape::Vec(shapes) => shapes.iter().find_map(|s| dot(s, [r, g, b])),
        _ => None,
    }
}

impl Driven {
    /// Clicks the topmost dot of this colour in the notes panel, or with `last` the lowest.
    #[track_caller]
    fn press_dot(&mut self, rgb: [u8; 3], last: bool) {
        self.rest();
        // The toolbar and the pages are left of the panel.
        let edge = self.find("Add note on page 1").expect("the panel").x - 130.0;
        let mut dots: Vec<Pos2> = self
            .painted
            .iter()
            .filter_map(|c| dot(&c.shape, rgb))
            .filter(|at| at.x > edge)
            .collect();
        dots.sort_by(|a, b| a.y.total_cmp(&b.y));
        let at = if last { dots.last() } else { dots.first() };
        self.click(*at.expect("a dot of that colour"));
    }

    /// Clicks into the text field showing `hint` and types.
    #[track_caller]
    fn fill(&mut self, hint: &str, text: &str) {
        self.press(hint);
        for c in text.chars() {
            self.type_text(&c.to_string());
        }
        self.rest();
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn colour_tag_and_page_filter_the_notes_and_each_file_keeps_its_filter() {
    let (dir, path, db) = copy();
    let other = dir.path().join("other.pdf");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    std::fs::copy(corpus.join("two_column.pdf"), &other).expect("copy");
    let mut window = open_at(&path, Some(db.clone()));
    let color = window.app.state.palette[1].rgb;
    window.press("Notes");

    // One note with a colour and a tag, one with neither.
    window.press("Add note on page 1");
    window.type_text("marked");
    window.press_dot(color, true);
    // Keys that draw and erase are only letters in the tag field.
    window.fill("Tags, comma separated", "p e 1 x m");
    assert_eq!(window.app.state.ink.held, None);
    assert_eq!(window.app.state.doc.saving, None);
    window.press("Save");
    window.press("Add note on page 1");
    window.type_text("bare");
    window.press("Save");
    assert!(window.find("marked").is_some() && window.find("bare").is_some());

    window.press_dot(color, false);
    assert!(window.find("marked").is_some() && window.find("bare").is_none());
    assert!(window.find("Showing 1 of 2").is_some());

    window.press("Any tag");
    // The card reads the same; the list that dropped down is painted over it.
    window.rest();
    let mut shapes = window.painted.iter().rev();
    let at = shapes.find_map(|c| painted_at(&c.shape, "#p e 1 x m"));
    window.click(at.expect("the tag").center());
    assert_eq!(window.app.state.doc.notes.filter.tag, "p e 1 x m");

    // A page with no notes, then the one that has them.
    window.fill("Page", "2");
    assert_eq!(window.app.state.doc.notes.filter.page, Some(1));
    assert!(window.find("No note matches the filter.").is_some());
    assert_eq!(window.app.state.ink.held, None);
    window.press("Clear filters");
    assert!(window.find("bare").is_some());
    window.press_dot(color, false);
    window.fill("Page", "1");
    let filter = window.app.state.doc.notes.filter.clone();
    assert_eq!((filter.color, filter.page), (Some(color), Some(0)));

    // Another file has its own, and this one's is there again afterwards.
    window.app.state.open_file(other.clone());
    window.until("the other file", |s| !s.view.opening && rendered(s));
    assert_eq!(window.app.state.doc.notes.filter, Default::default());
    drop(window);

    let mut window = open_at(&path, Some(db));
    window.press("Notes");
    assert_eq!(window.app.state.doc.notes.filter, filter);
    assert!(window.find("marked").is_some() && window.find("bare").is_none());
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn closing_the_panel_or_the_program_saves_what_is_typed() {
    let (_dir, path, db) = copy();
    let mut window = open_at(&path, Some(db.clone()));
    let bodies = |window: &Driven| {
        let list = window.app.state.doc.notes.list.iter().flatten();
        list.map(|n| n.body.clone()).collect::<Vec<_>>()
    };
    for (close, typed) in [("×", "by the cross"), ("Notes", "by the button")] {
        window.press("Notes");
        window.press("Add note on page 1");
        window.type_text(typed);
        // The panel's heading also reads "Notes"; the toolbar's button is painted after it.
        if close == "Notes" {
            window.rest();
            let mut shapes = window.painted.iter().rev();
            let at = shapes.find_map(|c| painted_at(&c.shape, close));
            window.click(at.expect("the button").center());
        } else {
            window.press(close);
        }
        assert!(!window.app.state.panel.open, "{close}");
        assert_eq!(bodies(&window).last().map(String::as_str), Some(typed));
    }

    window.press("Notes");
    window.press("Add note on page 1");
    window.type_text("on the way out");
    // An edit is not started under a file on its way.
    window.app.state.view.opening = true;
    window.press("Edit");
    let draft = window
        .app
        .state
        .doc
        .notes
        .draft
        .as_ref()
        .expect("still typed");
    assert_eq!(draft.note.body, "on the way out");
    eframe::App::on_exit(&mut window.app);
    drop(window);
    let bodies: Vec<_> = kept(&db, &path).into_iter().map(|n| n.body).collect();
    assert_eq!(bodies, ["by the cross", "by the button", "on the way out"]);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn without_a_database_the_panel_says_notes_are_off() {
    let (_dir, _path, mut window) = open("plain.pdf");
    window.press("Notes");
    assert!(window
        .find("Notes are off: the database could not be read.")
        .is_some());
}
