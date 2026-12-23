//! Lettered marks in the whole window: set, jumped to, and still there after a save, a rename and
//! a reopening.

use eframe::egui::Vec2;
use ink::Kind;

use super::saved_ink::{draw, until_written};
use super::*;

const WAITING: &str = "Set mark: press a letter";

impl Driven {
    /// Presses `key` and lets it go, as a keyboard does.
    pub(super) fn tap(&mut self, key: Key) {
        self.key(key, Modifiers::NONE);
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
    }

    /// Scrolls down to `y`, and returns where the view stopped. Sideways it stays: the turned page
    /// is wider, so the others start some way in.
    fn scroll_down(&mut self, y: f32) -> Vec2 {
        let x = self.app.state.view.scroll_offset.x;
        self.scroll(vec2(x, y))
    }

    fn scroll(&mut self, offset: Vec2) -> Vec2 {
        self.app.state.view.scroll_to = Some(offset);
        self.rest();
        self.app.state.view.scroll_offset
    }
}

/// A copy of a file of five pages, the third turned, and the place for a database beside it.
pub(super) fn book() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let (path, db) = (dir.path().join("links.pdf"), dir.path().join("test.db"));
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/links.pdf");
    std::fs::copy(corpus, &path).expect("copy");
    (dir, path, db)
}

#[track_caller]
fn assert_near(window: &Driven, place: Vec2) {
    let at = window.app.state.view.scroll_offset;
    assert!((at - place).length() < 1.0, "{at:?} {place:?}");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_mark_returns_to_its_exact_place_and_back_undoes_it() {
    let (_dir, path, db) = book();
    let mut window = open_at(&path, Some(db));
    window.rest();
    let marked = window.scroll_down(1234.0);
    window.tap(Key::M);
    assert!(window.find(WAITING).is_some());
    window.tap(Key::A);
    assert_eq!(window.find(WAITING), None);
    assert!(window.find("Mark A set on page 2").is_some());

    let left = window.scroll_down(40.0);
    window.tap(Key::Quote);
    assert!(window.find("Go to mark: press a letter").is_some());
    window.tap(Key::A);
    window.rest();
    assert_near(&window, marked);
    window.key(Key::ArrowLeft, Modifiers::ALT);
    window.rest();
    assert_near(&window, left);
    window.key(Key::ArrowRight, Modifiers::ALT);
    window.rest();
    assert_near(&window, marked);

    // One never set says so, and nothing moves.
    window.tap(Key::Quote);
    window.tap(Key::B);
    window.rest();
    assert!(window.find("Mark B is not set").is_some());
    assert_near(&window, marked);
    // The message goes by itself.
    for _ in 0..6 {
        window.rest();
    }
    assert_eq!(window.find("Mark B is not set"), None);

    // Zoomed in, and then with the page turned: the place is kept across as well as down.
    window.app.state.view.zoom = ZoomMode::Custom(3.0);
    for turns in [0, 1] {
        window.app.state.view.rotate_request = Some((1, turns));
        window.rest();
        let marked = window.scroll(vec2(900.0, 3000.0));
        assert_eq!(window.app.state.view.current_page, 1);
        assert_eq!(window.app.state.turns(1), turns);
        assert!(marked.x > 800.0, "{marked:?}");
        window.tap(Key::M);
        window.tap(Key::A);
        window.scroll(Vec2::ZERO);
        window.tap(Key::Quote);
        window.tap(Key::A);
        window.rest();
        assert_near(&window, marked);
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn an_awaited_letter_is_no_shortcut_and_esc_only_gives_up() {
    let (_dir, path, db) = book();
    let mut window = open_at(&path, Some(db));
    window.rest();
    let held = |window: &Driven| window.app.state.ink.held;

    // E and P are brushes, and X erases.
    for key in [Key::E, Key::P, Key::X] {
        window.tap(Key::M);
        window.tap(key);
        assert_eq!(held(&window), None);
        assert!(!window.app.state.ink.pen.erasing);
        let said = format!("Mark {} set on page 1", key.name());
        assert!(window.find(&said).is_some(), "{said}");
    }

    // Esc puts a brush down, but not while it is the mark that is given up.
    window.tap(Key::P);
    assert_eq!(held(&window), Some(Kind::Pen));
    window.tap(Key::M);
    window.tap(Key::Escape);
    assert_eq!(window.find(WAITING), None);
    assert_eq!(held(&window), Some(Kind::Pen));
    window.tap(Key::E);
    assert_eq!(held(&window), Some(Kind::Eraser), "a brush key again");
    window.tap(Key::Escape);
    assert_eq!(held(&window), None);

    // A click gives up too, and the marker is on Shift+M.
    window.tap(Key::M);
    window.click(pos2(700.0, 500.0));
    assert_eq!(window.find(WAITING), None);
    window.key(Key::M, Modifiers::SHIFT);
    assert_eq!(held(&window), Some(Kind::Marker));
    assert_eq!(window.find(WAITING), None);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn typing_in_a_text_field_sets_no_mark() {
    let (_dir, path, db) = book();
    let mut window = open_at(&path, Some(db));
    window.rest();
    let type_ma = |window: &mut Driven| {
        for (key, text) in [(Key::M, "m"), (Key::A, "a")] {
            window.tap(key);
            window.type_text(text);
            assert_eq!(window.find(WAITING), None);
        }
    };
    // Awaited when the find bar opens, which ends it.
    window.tap(Key::M);
    window.key(Key::F, Modifiers::CTRL);
    window.rest();
    type_ma(&mut window);
    assert_eq!(window.app.state.view.search.query, "ma");
    window.key(Key::Escape, Modifiers::NONE);
    window.rest();

    window.app.state.tool = Some(MarkKind::TextBox);
    window.click(pos2(700.0, 420.0));
    assert!(window.app.state.doc.editor.is_some());
    type_ma(&mut window);
    window.key(Key::Escape, Modifiers::NONE);
    window.rest();

    window.tap(Key::Quote);
    window.tap(Key::A);
    assert!(window.find("Mark A is not set").is_some());
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn marks_survive_a_save_a_rename_and_reopening() {
    let (dir, path, db) = book();
    let mut window = open_at(&path, Some(db.clone()));
    window.rest();
    let first = window.scroll_down(1234.0);
    window.tap(Key::M);
    window.tap(Key::A);
    window.scroll_down(0.0);
    // Changes the file, and so its key.
    draw(&mut window, 200.0);
    until_written(&mut window);
    let second = window.scroll_down(2100.0);
    window.tap(Key::M);
    window.tap(Key::B);
    drop(window);

    let renamed = dir.path().join("renamed.pdf");
    std::fs::rename(&path, &renamed).expect("rename");
    let store = notes::Store::open(&db).expect("database");
    let key = notes::doc_key(&renamed).expect("key");
    assert_eq!(store.marks(&key).expect("marks").len(), 2);

    let library = Library::spawn(engine(), Some(db), egui::Context::default()).expect("worker");
    library.open(renamed);
    let mut window = Driven {
        ctx: egui::Context::default(),
        app: SkoliaApp::new(engine(), library),
        frames: 0,
        size: vec2(800.0, 640.0),
        painted: Vec::new(),
        opened_urls: Vec::new(),
        copied: Vec::new(),
    };
    window.until("the file", |s| s.doc.opened.is_some());
    window.rest();
    for (key, place) in [(Key::A, first), (Key::B, second)] {
        window.tap(Key::Quote);
        window.tap(key);
        window.rest();
        assert_near(&window, place);
    }
}
