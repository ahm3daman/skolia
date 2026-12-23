//! A split window: two places in one PDF, or two PDFs, each with its own position; which side is
//! in use, and closing one.

use super::place_marks::book;
use super::saved_ink::{annotations, copy, draw, on_screen};
use super::*;

/// The window wide enough for two views, showing the file at `path` in both.
pub(super) fn split(path: &std::path::Path, db: &std::path::Path) -> Driven {
    let mut window = open_at(path, Some(db.to_owned()));
    window.size = vec2(1400.0, 700.0);
    window.rest();
    window.key(Key::Backslash, Modifiers::CTRL);
    window.rest();
    assert!(window.app.state.shared());
    window
}

/// The window with one file on the left and another on the right, which is in use.
pub(super) fn two_files(
    left: &std::path::Path,
    right: &std::path::Path,
    db: &std::path::Path,
) -> Driven {
    let mut window = split(left, db);
    window.app.state.open_file(right.to_owned());
    window.until("the second file", |s| !s.view.opening && rendered(s));
    window.rest();
    assert!(window.app.state.two_documents());
    window
}

impl Driven {
    /// Where the view in use is, and the other one.
    pub(super) fn sides(&self) -> (egui::Rect, egui::Rect) {
        let state = &self.app.state;
        let other = state.other.as_ref().expect("a split window");
        let shown = |view: &View| view.shown.expect("on screen");
        (shown(&state.view), shown(&other.view))
    }

    pub(super) fn f6(&mut self) {
        self.key(Key::F6, Modifiers::NONE);
    }

    /// The page and scroll of the view in use, and of the other one.
    fn places(&self) -> [(u32, f32); 2] {
        let state = &self.app.state;
        let other = state.other.as_ref().expect("a split window");
        [&state.view, &other.view].map(|v| (v.current_page, v.scroll_offset.y))
    }

    fn name(&self) -> String {
        let opened = self.app.state.doc.opened.as_ref().expect("a file");
        let name = opened.path.file_name().expect("a name");
        name.to_string_lossy().into_owned()
    }

    /// Goes to the top of `page` in the view in use.
    fn go(&mut self, page: u32) {
        self.app.state.view.jump_to_page = Some(page);
        self.rest();
        assert_eq!(self.app.state.view.current_page, page);
    }
}

/// Where the outline of the view in use is painted.
fn outlined(window: &Driven) -> Vec<egui::Rect> {
    let color = window.ctx.style().visuals.selection.stroke.color;
    let shapes = window.painted.iter();
    let outlines = shapes.filter_map(|c| match &c.shape {
        Shape::Rect(r) if r.stroke.color == color && r.stroke.width == 2.0 => Some(r.rect),
        _ => None,
    });
    outlines.collect()
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn two_places_in_one_file_each_keep_their_own_and_the_last_used_is_kept() {
    let (_dir, path, db) = book();
    let mut window = open_at(&path, Some(db.clone()));
    window.size = vec2(1400.0, 700.0);
    window.rest();
    window.go(1);
    window.key(Key::Backslash, Modifiers::CTRL);
    window.rest();
    let [new, old] = window.places();
    assert_eq!((new.0, old.0), (1, 1), "both start at the same place");
    let (right, left) = window.sides();
    assert!(left.right() <= right.left(), "{left:?} {right:?}");
    assert!((left.width() - right.width()).abs() < 20.0);

    // The new view is in use: jumps, zoom and turned pages act on it.
    window.go(3);
    let [_, stayed] = window.places();
    assert_eq!(stayed, old);
    window.key(Key::Equals, Modifiers::CTRL);
    window.rest();
    let state = &window.app.state;
    let other = &state.other.as_ref().expect("split").view;
    assert!(matches!(state.view.zoom, ZoomMode::Custom(_)));
    assert_eq!(other.zoom, ZoomMode::FitWidth);

    // A page turned in one is turned in the other, which stays where it was.
    window.app.state.view.rotate_request = Some((0, 1));
    window.rest();
    let [_, stayed] = window.places();
    assert_eq!(stayed.0, 1);

    // A press on the other side makes that one the side in use; scrolling over it does not.
    let at = left.center();
    window.frame(vec![Event::PointerMoved(at)]);
    let [before, _] = window.places();
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -60.0),
        modifiers: Modifiers::NONE,
    };
    window.frame(vec![wheel]);
    window.rest();
    assert_eq!(window.places()[0], before, "still the right one");
    assert!(window.places()[1].1 > stayed.1, "the left one scrolled");
    window.click(at);
    assert_eq!(window.sides().0, left);
    assert_eq!(outlined(&window), [left.shrink(1.0)], "and it is marked");

    // The place of the view used last is the file's.
    window.go(2);
    window.f6();
    window.go(4);
    window.f6();
    window.rest();
    drop(window);
    let window = open_at(&path, Some(db));
    assert_eq!(window.app.state.view.current_page, 2);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn two_files_each_keep_their_own_place_and_keys_follow_the_side_in_use() {
    let (dir, left, db) = book();
    let right = dir.path().join("two_column.pdf");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    std::fs::copy(corpus.join("two_column.pdf"), &right).expect("copy");
    let mut window = two_files(&left, &right, &db);
    assert_eq!(window.name(), "two_column.pdf");

    window.f6();
    assert_eq!(window.name(), "links.pdf");
    window.go(3);
    window.f6();
    window.key(Key::Num0, Modifiers::CTRL);
    window.rest();

    // Search opens in the side in use only.
    window.key(Key::F, Modifiers::CTRL);
    window.rest();
    let other = &window.app.state.other.as_ref().expect("split").view;
    assert!(window.app.state.view.search.open && !other.search.open);
    window.key(Key::Escape, Modifiers::NONE);

    // An awaited letter marks the side in use.
    window.f6();
    window.tap(Key::M);
    window.tap(Key::A);
    window.rest();
    let state = &window.app.state;
    let other = state.other.as_ref().and_then(|o| o.doc.as_ref());
    assert_eq!(state.doc.place_marks.len(), 1);
    assert!(other.expect("another file").place_marks.is_empty());
    drop(window);

    let place = |path: &std::path::Path| {
        let key = notes::doc_key(path).expect("key");
        let store = notes::Store::open(&db).expect("database");
        let position = store.position(&key).expect("position").expect("kept");
        (position.page, position.zoom)
    };
    assert_eq!(place(&left), (3, ZoomMode::FitWidth.to_stored()));
    let actual_size = ZoomMode::Custom(96.0 / 72.0);
    assert_eq!(place(&right).1, actual_size.to_stored());
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn closing_a_side_keeps_the_other_and_loses_nothing() {
    let (dir, left, db) = copy();
    let right = dir.path().join("other.pdf");
    std::fs::copy(&left, &right).expect("copy");
    let mut window = two_files(&left, &right, &db);

    // Words being typed hold it, and stay.
    let spot = window.sides().0.right_center() - vec2(60.0, 0.0);
    window.app.state.tool = Some(MarkKind::TextBox);
    window.click(spot);
    window.type_text("half typed");
    window.f6();
    window.key(Key::Backslash, Modifiers::CTRL);
    window.rest();
    assert!(window.app.state.two_documents(), "held");
    assert!(window.app.state.save_error.take().is_some(), "and says why");
    window.f6();
    window.rest();
    assert!(window.app.state.doc.editor.is_some());
    window.key(Key::Escape, Modifiers::NONE);
    window.rest();
    assert!(window.app.state.doc.editor.is_none());

    // Ink not yet written goes into the file it was drawn on.
    let area = window.sides().0;
    let from = area.center_top() + vec2(0.0, 200.0);
    window.pen_stroke(from, from + vec2(120.0, 20.0));
    assert_eq!(on_screen(&window), 1);
    window.f6();
    window.key(Key::Backslash, Modifiers::CTRL);
    window.rest();
    assert!(window.app.state.other.is_none());
    assert_eq!(window.name(), "plain.pdf");
    assert_eq!(on_screen(&window), 0);
    assert_eq!(window.app.panes.main_surface().num_tabs(), 1);
    draw(&mut window, 200.0);
    draw(&mut window, 400.0);
    eframe::App::on_exit(&mut window.app);
    drop(window);
    assert_eq!((annotations(&left), annotations(&right)), (2, 1));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_file_picked_after_turning_to_the_other_side_does_not_drop_words_typed_there() {
    let (dir, left, db) = copy();
    let right = dir.path().join("other.pdf");
    std::fs::copy(&left, &right).expect("copy");
    let mut window = two_files(&left, &right, &db);
    let spot = window.sides().0.right_center() - vec2(60.0, 0.0);
    window.app.state.tool = Some(MarkKind::TextBox);
    window.click(spot);
    window.type_text("half typed");
    window.f6();
    window.rest();
    // The palette opens for the left side, and the right comes into use under it.
    window.key(Key::P, Modifiers::CTRL);
    window.until("the files", |s| {
        s.quick_open.as_ref().is_some_and(|q| q.files.is_some())
    });
    window.f6();
    window.key(Key::Enter, Modifiers::NONE);
    window.rest();
    let state = &window.app.state;
    assert!(state.quick_open.is_none() && !state.view.opening);
    assert!(state.doc.editor.is_some(), "the words are still there");
    assert!(state.save_error.is_some(), "and it says why");
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_side_waits_for_its_own_file_while_the_others_comes_in() {
    let (dir, path, db) = copy();
    let [first, second] = ["first.pdf", "second.pdf"].map(|name| {
        let to = dir.path().join(name);
        std::fs::copy(&path, &to).expect("copy");
        to
    });
    let mut window = split(&path, &db);
    // Another file, then the same one read again.
    for picked in [&first, &path] {
        // Both picked before either is in; the replies are then taken one at a time.
        let state = &mut window.app.state;
        state.open_file(picked.clone());
        state.use_other();
        state.open_file(second.clone());
        state.use_other();
        for _ in 0..1000 {
            match state.library.poll() {
                Some(crate::library::Reply::Opened(opened)) => {
                    state.show_opened(*opened);
                    break;
                }
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        let other = &state.other.as_ref().expect("split").view;
        assert!(!state.view.opening, "{picked:?} is in");
        assert!(other.opening, "after {picked:?}, still waiting");
        window.until("the second file", |s| {
            s.other.as_ref().is_some_and(|other| !other.view.opening)
        });
        assert!(window.app.state.two_documents());

        // Both on one file again.
        window.app.state.open_file(path.clone());
        window.f6();
        window.app.state.open_file(path.clone());
        window.until("one file", |s| s.shared() && !s.view.opening);
        window.rest();
    }
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn closing_the_side_in_use_or_one_view_of_a_file_leaves_the_other() {
    let (_dir, path, db) = book();
    let mut window = split(&path, &db);
    window.go(3);
    let (right, left) = window.sides();
    let from = right.center();
    window.pen_stroke(from, from + vec2(100.0, 20.0));
    // Its tab's cross, as `on_close` asks.
    let id = window.app.state.view.id;
    window.app.state.side_ask = Some(SideAsk::Close(id));
    window.rest();
    let state = &window.app.state;
    assert!(state.other.is_none() && state.view.id != id);
    assert_eq!(state.view.current_page, 0);
    let shown = state.view.shown.expect("on screen");
    assert!(shown.width() > left.width() * 1.8, "it has all the room");
    // The document is the same one, with the stroke still waiting to be written.
    let strokes: usize = state.doc.ink.pages.values().map(Vec::len).sum();
    assert_eq!(strokes, 1);
    eframe::App::on_exit(&mut window.app);
    drop(window);
    assert_eq!(annotations(&path), 1);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_file_is_never_open_twice() {
    let (dir, left, db) = copy();
    let right = dir.path().join("other.pdf");
    std::fs::copy(&left, &right).expect("copy");
    let mut window = two_files(&left, &right, &db);
    window.f6();
    let area = window.sides().0;
    let from = area.center_top() + vec2(0.0, 200.0);
    window.pen_stroke(from, from + vec2(120.0, 20.0));

    // The left file picked on the right: both show it, unsaved ink and all.
    window.f6();
    window.app.state.open_file(left.clone());
    window.until("one file", |s| !s.view.opening && s.shared());
    assert_eq!(
        (window.name().as_str(), on_screen(&window)),
        ("plain.pdf", 1)
    );
    window.until("the ink to be saved", |s| s.doc.ink.settled());
    window.until("the page again", rendered);

    // Picked again, it is read again for both, and is still one document.
    let was = window.app.state.doc.handle();
    window.app.state.open_file(left.clone());
    window.until("it read again", |s| s.doc.handle() != was && rendered(s));
    assert!(window.app.state.shared() && !window.app.state.view.opening);
    let other = &window.app.state.other.as_ref().expect("split").view;
    assert!(!other.opening);
    assert_eq!(on_screen(&window), 1);

    // The file of a side closed meanwhile does not come up in the one left.
    window.app.state.open_file(right.clone());
    let id = window.app.state.view.id;
    window.app.state.side_ask = Some(SideAsk::Close(id));
    for _ in 0..40 {
        window.frame(Vec::new());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(window.name(), "plain.pdf");
    assert!(window.app.state.other.is_none());
    drop(window);
    assert_eq!((annotations(&left), annotations(&right)), (1, 0));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_button_the_tabs_and_the_notebook_work_with_two_views() {
    let (_dir, path, db) = copy();
    let mut window = open_at(&path, Some(db.clone()));
    window.size = vec2(1400.0, 700.0);
    window.press("Split view");
    window.rest();
    let first = window.sides().0;
    // One toolbar for both.
    let bars = window.painted.iter();
    let bars = bars.filter(|c| painted_at(&c.shape, "Fit width").is_some());
    assert_eq!(bars.count(), 1);

    // A click on the other view's tab.
    let mut tabs = Vec::new();
    for c in &window.painted {
        tabs.extend(painted_at(&c.shape, "plain.pdf"));
    }
    let left = tabs.iter().find(|tab| tab.left() < first.left());
    window.click(left.expect("its tab").center());
    assert!(window.sides().0.left() < first.left());

    window.press("Notes");
    window.press("Handwritten");
    window.rest();
    assert_eq!(window.app.panes.main_surface().num_tabs(), 3);
    window.press("As tab");
    window.rest();
    assert!(window.find("Ruled").is_some());
    // The view under the notebook is still the one in use, not the one that shows.
    let used = window.app.state.view.id;
    assert!(window.app.state.view.shown.is_none());
    window.key(Key::Tab, Modifiers::CTRL);
    window.rest();
    assert_eq!(window.app.state.view.id, used);
    assert!(window.find("Ruled").is_none());
    window.press("Split view");
    window.rest();
    assert!(window.app.state.other.is_none());
    assert_eq!(window.app.panes.main_surface().num_tabs(), 2);
}
