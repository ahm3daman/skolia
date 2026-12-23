//! The whole window driven by pointer and key events, with no screen: what a comment or text box
//! needs from the widgets, from the first click to the saved file.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{self, pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2, Shape};
use engine::MarkKind;

use super::*;
use crate::library::tests::engine;
use crate::selection::Selection;

mod brushes;
/// What has gone wrong before, and must not again.
mod faults;
/// Ink through to the database and the PDF.
mod saved_ink;

struct Driven {
    ctx: egui::Context,
    app: SkoliaApp,
    frames: u32,
    /// The window's size in points.
    size: egui::Vec2,
    /// What the last frame painted.
    painted: Vec<egui::epaint::ClippedShape>,
}

/// Where `text` is painted in `shape`.
fn painted_at(shape: &Shape, text: &str) -> Option<egui::Rect> {
    match shape {
        Shape::Text(t) if t.galley.job.text == text => {
            Some(t.galley.rect.translate(t.pos.to_vec2()))
        }
        Shape::Vec(shapes) => shapes.iter().find_map(|s| painted_at(s, text)),
        _ => None,
    }
}

impl Driven {
    fn frame(&mut self, events: Vec<Event>) {
        self.frames += 1;
        let screen = egui::Rect::from_min_size(Pos2::ZERO, self.size);
        let modifiers = events.iter().find_map(|e| match e {
            Event::Key { modifiers, .. } => Some(*modifiers),
            _ => None,
        });
        let input = egui::RawInput {
            screen_rect: Some(screen),
            time: Some(f64::from(self.frames) * 0.05),
            modifiers: modifiers.unwrap_or_default(),
            events,
            ..Default::default()
        };
        self.painted = self.ctx.run(input, |ctx| self.app.frame(ctx)).shapes;
    }

    /// Long enough for the next click not to count as a double click.
    fn rest(&mut self) {
        for _ in 0..10 {
            self.frame(Vec::new());
        }
    }

    #[track_caller]
    fn until(&mut self, what: &str, done: impl Fn(&State) -> bool) {
        for _ in 0..1000 {
            self.frame(Vec::new());
            if done(&self.app.state) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let error = &self.app.state.save_error;
        panic!("gave up waiting for {what}; save error: {error:?}");
    }

    fn button(&mut self, at: Pos2, pressed: bool) {
        self.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }

    /// The middle of a label or button reading `text`.
    fn find(&self, text: &str) -> Option<Pos2> {
        let mut shapes = self.painted.iter();
        shapes.find_map(|c| painted_at(&c.shape, text).map(|r| r.center()))
    }

    #[track_caller]
    fn press(&mut self, text: &str) {
        self.rest();
        let at = self
            .find(text)
            .unwrap_or_else(|| panic!("no {text} button"));
        self.click(at);
    }

    fn click(&mut self, at: Pos2) {
        self.rest();
        self.frame(vec![Event::PointerMoved(at)]);
        self.button(at, true);
        self.button(at, false);
        self.rest();
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.rest();
        self.frame(vec![Event::PointerMoved(from)]);
        self.button(from, true);
        self.frame(vec![Event::PointerMoved(from.lerp(to, 0.5))]);
        self.frame(vec![Event::PointerMoved(to)]);
        self.button(to, false);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
    }

    fn type_text(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.into())]);
    }

    /// The first page's comments or text boxes, once it has been rendered again.
    fn marks(&self, kind: MarkKind) -> Vec<engine::Mark> {
        let marks = self.app.state.marks.get(&0).into_iter().flatten();
        marks.filter(|m| m.kind == kind).cloned().collect()
    }
}

/// The middle of a rectangle filled with `color` in `shape`.
fn filled_at(shape: &Shape, color: egui::Color32) -> Option<Pos2> {
    match shape {
        Shape::Rect(r) if r.fill == color => Some(r.rect.center()),
        Shape::Vec(shapes) => shapes.iter().find_map(|s| filled_at(s, color)),
        _ => None,
    }
}

/// The window showing a copy of the corpus file `name`, once its first page is in; the temp dir
/// holds the copy.
fn open(name: &str) -> (tempfile::TempDir, PathBuf, Driven) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join(name);
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus");
    std::fs::copy(corpus.join(name), &path).expect("copy");
    let window = open_at(&path, None);
    (dir, path, window)
}

/// The window showing the file at `path`, with the database at `db` if any.
fn open_at(path: &std::path::Path, db: Option<PathBuf>) -> Driven {
    let ctx = egui::Context::default();
    let library = Library::spawn(engine(), db, ctx.clone()).expect("worker");
    library.open(path.to_owned());
    let app = SkoliaApp::new(engine(), library);
    let mut window = Driven {
        ctx,
        app,
        frames: 0,
        size: vec2(800.0, 640.0),
        painted: Vec::new(),
    };
    window.until("the page", rendered);
    window
}

fn rendered(s: &State) -> bool {
    s.text.contains_key(&0) && s.marks.contains_key(&0)
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn an_area_of_a_scan_is_dragged_out_and_coloured() {
    let (_dir, path, mut window) = open("scan_no_text.pdf");
    let original = std::fs::read(&path).expect("read");
    let (from, to) = (pos2(350.0, 150.0), pos2(550.0, 250.0));

    // A click draws nothing and leaves the tool armed.
    window.press("Area highlight");
    window.click(from);
    assert_eq!(window.app.state.tool, Some(MarkKind::Highlight));
    assert_eq!(window.app.state.area, None);

    // Drawn, then given up with Esc: nothing is written.
    window.drag(from, to);
    window.rest();
    assert_eq!(window.app.state.tool, None, "one rectangle a press");
    assert!(window.app.state.area.is_some(), "it waits for a colour");
    window.key(Key::Escape, Modifiers::NONE);
    assert_eq!(window.app.state.area, None);

    // A click elsewhere on the page drops it too.
    window.press("Area highlight");
    window.drag(from, to);
    window.rest();
    window.click(pos2(700.0, 500.0));
    assert_eq!(window.app.state.area, None);
    assert_eq!(std::fs::read(&path).expect("read"), original);

    // A number key colours it and writes it.
    window.press("Area highlight");
    window.drag(to, from);
    window.rest();
    let (_, drawn) = window.app.state.area.expect("drawn either way round");
    window.key(Key::Num2, Modifiers::NONE);
    window.until("the save", |s| {
        s.area.is_none() && !s.changing && rendered(s)
    });
    let marks = window.marks(MarkKind::Highlight);
    assert_eq!(marks.len(), 1);
    let got = marks[0].rects[0];
    assert!(
        (got.0 - drawn.0).abs() < 0.5 && (got.3 - drawn.3).abs() < 0.5,
        "{drawn:?} {got:?}"
    );
    assert!(
        drawn.2 - drawn.0 > 50.0 && drawn.3 - drawn.1 > 25.0,
        "{drawn:?}"
    );
    assert_ne!(std::fs::read(&path).expect("read"), original);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn an_area_and_a_selection_never_wait_together() {
    let (_dir, path, mut window) = open("plain.pdf");
    let (from, to) = (pos2(350.0, 150.0), pos2(550.0, 250.0));
    let word = Selection {
        anchor: (0, 0),
        head: (0, 3),
    };

    window.app.state.selection = Some(word);
    window.press("Area highlight");
    window.drag(from, to);
    window.rest();
    assert!(window.app.state.area.is_some());
    assert_eq!(window.app.state.selection, None, "the drag drops it");

    // Words picked while it waits, as by a double click on commented ones.
    window.app.state.selection = Some(word);
    window.rest();
    assert_eq!(window.app.state.area, None);
    window.app.state.selection = None;

    // A save that fails keeps the rectangle, to try again by its swatch.
    window.press("Area highlight");
    window.drag(from, to);
    window.rest();
    let mut permissions = std::fs::metadata(&path).expect("metadata").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&path, permissions.clone()).expect("lock");
    window.key(Key::Num1, Modifiers::NONE);
    window.until("the refusal", |s| s.save_error.is_some() && !s.changing);
    assert!(window.app.state.area.is_some());
    #[allow(clippy::permissions_set_readonly_false)] // Windows only; this undoes the lock.
    permissions.set_readonly(false);
    std::fs::set_permissions(&path, permissions).expect("unlock");

    window.rest();
    let [r, g, b] = window.app.state.palette[2].rgb;
    let color = egui::Color32::from_rgb(r, g, b);
    let mut painted = window.painted.iter();
    let swatch = painted.find_map(|c| filled_at(&c.shape, color));
    window.click(swatch.expect("the third swatch"));
    window.until("the save", |s| {
        s.area.is_none() && !s.changing && rendered(s)
    });
    assert_eq!(window.marks(MarkKind::Highlight).len(), 1);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn text_boxes_are_drawn_and_dragged_and_comments_stay_on_their_words() {
    let (_dir, path, mut window) = open("plain.pdf");

    // A text box: arm the tool, click the margin, type, Ctrl+Enter.
    let spot = pos2(650.0, 420.0);
    window.app.state.tool = Some(MarkKind::TextBox);
    window.click(spot);
    assert!(window.app.state.editor.is_some(), "the click opens it");
    assert_eq!(window.app.state.tool, None, "one placement a press");
    window.type_text("in the margin");
    // Ctrl+P must not throw the words away.
    window.key(Key::P, Modifiers::CTRL);
    assert!(window.app.state.quick_open.is_none() && window.app.state.editor.is_some());
    assert!(window.app.state.save_error.take().is_some(), "and says why");
    window.key(Key::Enter, Modifiers::CTRL);
    window.until("the save", |s| s.editor.is_none() && rendered(s));
    let boxes = window.marks(MarkKind::TextBox);
    assert_eq!(boxes.len(), 1);
    assert_eq!(boxes[0].text, "in the margin");
    let placed = boxes[0].rects[0];

    // Drag it left and down.
    window.drag(spot + vec2(10.0, 8.0), spot + vec2(-90.0, 68.0));
    window.until("the move", |s| !s.changing && rendered(s));
    let moved = window.marks(MarkKind::TextBox)[0].rects[0];
    assert!(moved.0 < placed.0 - 50.0, "{placed:?} {moved:?}");
    assert!(moved.3 < placed.3 - 30.0, "{placed:?} {moved:?}");

    // Click it and add to it.
    window.click(spot + vec2(-90.0, 68.0));
    assert!(window.app.state.editor.is_some(), "a click edits it");
    window.type_text(" and more");
    window.key(Key::Enter, Modifiers::CTRL);
    window.until("the edit", |s| s.editor.is_none() && rendered(s));
    let boxes = window.marks(MarkKind::TextBox);
    assert_eq!(boxes.len(), 1);
    assert!(boxes[0].text.contains(" and more"), "{}", boxes[0].text);

    // Pull its bottom right corner: narrower and taller, both as far as the pointer went.
    let width = |r: (f32, f32, f32, f32)| r.2 - r.0;
    let height = |r: (f32, f32, f32, f32)| r.3 - r.1;
    let wide = boxes[0].rects[0];
    let top_left = spot + vec2(-100.0, 60.0);
    let scale = -100.0 / (moved.0 - placed.0);
    let corner = top_left + vec2(width(wide), height(wide)) * scale;
    // Taken a little outside the corner, as a hand does.
    let grab = corner + vec2(4.0, 4.0);
    window.drag(grab, grab + vec2(-width(wide) * scale / 2.0, 80.0));
    window.until("the new size", |s| !s.changing && rendered(s));
    let shaped = window.marks(MarkKind::TextBox)[0].rects[0];
    assert!(
        (width(shaped) - width(wide) / 2.0).abs() < 1.5,
        "{wide:?} {shaped:?}"
    );
    assert!(
        (height(shaped) - height(wide) - 80.0 / scale).abs() < 1.5,
        "{wide:?} {shaped:?}"
    );
    assert!((shaped.0 - wide.0).abs() < 0.5 && (shaped.3 - wide.3).abs() < 0.5);

    // New words keep that size.
    window.click(top_left + vec2(10.0, 8.0));
    window.type_text(" still");
    window.key(Key::Enter, Modifiers::CTRL);
    window.until("the second edit", |s| s.editor.is_none() && rendered(s));
    let kept = window.marks(MarkKind::TextBox)[0].rects[0];
    assert!(
        (width(kept) - width(shaped)).abs() < 0.5 && (height(kept) - height(shaped)).abs() < 0.5,
        "{shaped:?} {kept:?}"
    );

    // A second box, dragged out from its bottom right to its top left.
    window.app.state.tool = Some(MarkKind::TextBox);
    window.drag(pos2(740.0, 210.0), pos2(640.0, 150.0));
    window.rest();
    assert!(window.app.state.editor.is_some(), "the drag opens it");
    assert_eq!(window.app.state.tool, None);
    window.type_text("drawn");
    window.key(Key::Enter, Modifiers::CTRL);
    window.until("the drawn box", |s| s.editor.is_none() && rendered(s));
    let boxes = window.marks(MarkKind::TextBox);
    assert_eq!(boxes.len(), 2);
    let drawn = boxes[1].rects[0];
    assert!(
        (width(drawn) - 100.0 / scale).abs() < 1.5 && (height(drawn) - 60.0 / scale).abs() < 1.5,
        "{drawn:?} {scale}"
    );

    // A comment on the first line of text: select it and press the bar's button.
    let on_screen = |x: f32, y: f32| top_left + vec2(x - kept.0, kept.3 - y) * scale;
    let line = crate::selection::line_rects(&window.app.state.text[&0])[0];
    let middle = (line.1 + line.3) / 2.0;
    let (start, end) = (
        on_screen(line.0 + 1.0, middle),
        on_screen(line.2 - 1.0, middle),
    );
    window.drag(start, end);
    window.rest();
    window.press("Comment");
    assert!(window.app.state.editor.is_some(), "the button opens it");
    assert_eq!(window.app.state.selection, None);
    window.type_text("why?");
    window.key(Key::Enter, Modifiers::NONE);
    window.type_text("see page 2");
    window.key(Key::Enter, Modifiers::CTRL);
    window.until("the comment", |s| s.editor.is_none() && rendered(s));
    let commented = window.marks(MarkKind::Highlight);
    assert_eq!(commented.len(), 1);
    assert_eq!(commented[0].text, "why?\nsee page 2");
    assert!(window.marks(MarkKind::Comment).is_empty(), "no sticky note");

    // Hovering the words reads it.
    window.frame(vec![Event::PointerMoved(start.lerp(end, 0.5))]);
    window.rest();
    window.rest();
    assert!(window.find("why?\nsee page 2").is_some(), "the tooltip");

    // A drag across them still selects, and opens nothing.
    window.drag(start, end);
    window.rest();
    assert!(window.app.state.selection.is_some() && window.app.state.editor.is_none());

    // A double click selects a word there, as anywhere else.
    window.rest();
    let at = start.lerp(end, 0.5);
    window.frame(vec![Event::PointerMoved(at)]);
    for pressed in [true, false, true, false] {
        window.button(at, pressed);
    }
    window.rest();
    assert!(window.app.state.selection.is_some(), "a word");
    assert!(window.app.state.editor.is_none(), "and no box");

    // A click reads and edits; a click elsewhere puts it away, if nothing was typed.
    window.click(start.lerp(end, 0.5));
    assert!(window.app.state.editor.is_some(), "a click opens it");
    window.click(pos2(780.0, 600.0));
    assert!(window.app.state.editor.is_none(), "a click elsewhere");
    window.click(start.lerp(end, 0.5));
    window.type_text(" again");
    window.click(pos2(780.0, 600.0));
    assert!(window.app.state.editor.is_some(), "typed words stay");
    window.press("Save");
    window.until("the new words", |s| s.editor.is_none() && rendered(s));
    assert!(window.marks(MarkKind::Highlight)[0]
        .text
        .ends_with(" again"));

    // Its icon, just off the first word, opens it too.
    window.click(on_screen(line.0, line.3) - vec2(3.0, 3.0));
    assert!(window.app.state.editor.is_some(), "a click on the icon");
    window.click(pos2(780.0, 600.0));

    window.click(start.lerp(end, 0.5));
    window.press("Delete");
    window.until("the removal", |s| !s.changing && rendered(s));
    assert!(window.marks(MarkKind::Highlight).is_empty());

    // One given up with Esc writes nothing.
    let saved = std::fs::read(&path).expect("read");
    window.drag(start, end);
    window.rest();
    window.press("Comment");
    window.type_text("never mind");
    window.key(Key::Escape, Modifiers::NONE);
    assert!(window.app.state.editor.is_none());
    window.rest();
    assert_eq!(std::fs::read(&path).expect("read"), saved);
    assert_eq!(window.app.state.save_error, None);

    // Esc for the find bar is not Esc for the words half typed behind it.
    window.drag(start, end);
    window.rest();
    window.press("Comment");
    window.type_text("half typed");
    window.key(Key::F, Modifiers::CTRL);
    window.rest();
    window.key(Key::Escape, Modifiers::NONE);
    window.rest();
    assert!(
        window.app.state.editor.is_some(),
        "the words are still there"
    );
}
