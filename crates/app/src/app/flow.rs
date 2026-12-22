//! The whole window driven by pointer and key events, with no screen: what a comment or text box
//! needs from the widgets, from the first click to the saved file.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{self, pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2};
use engine::MarkKind;

use super::*;
use crate::library::tests::engine;

struct Driven {
    ctx: egui::Context,
    app: SkoliaApp,
    frames: u32,
}

impl Driven {
    fn frame(&mut self, events: Vec<Event>) {
        self.frames += 1;
        let screen = egui::Rect::from_min_size(Pos2::ZERO, vec2(800.0, 640.0));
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
        let _ = self.ctx.run(input, |ctx| self.app.frame(ctx));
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

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn comments_and_text_boxes_are_placed_typed_edited_and_dragged() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("paper.pdf");
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/plain.pdf");
    std::fs::copy(corpus, &path).expect("copy");

    let ctx = egui::Context::default();
    let library = Library::spawn(engine(), None, ctx.clone()).expect("worker");
    library.open(path.clone());
    let app = SkoliaApp::new(engine(), library);
    let mut window = Driven {
        ctx,
        app,
        frames: 0,
    };
    let rendered = |s: &State| s.text.contains_key(&0) && s.marks.contains_key(&0);
    window.until("the page", rendered);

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

    // A comment, on two lines; then one given up with Esc.
    let other = pos2(650.0, 250.0);
    window.app.state.tool = Some(MarkKind::Comment);
    window.click(other);
    window.type_text("why?");
    window.key(Key::Enter, Modifiers::NONE);
    window.type_text("see page 2");
    window.key(Key::Enter, Modifiers::CTRL);
    window.until("the comment", |s| s.editor.is_none() && rendered(s));
    let comments = window.marks(MarkKind::Comment);
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].text, "why?\nsee page 2");

    let saved = std::fs::read(&path).expect("read");
    window.app.state.tool = Some(MarkKind::Comment);
    window.click(pos2(650.0, 520.0));
    window.type_text("never mind");
    window.key(Key::Escape, Modifiers::NONE);
    assert!(window.app.state.editor.is_none());
    window.rest();
    assert_eq!(std::fs::read(&path).expect("read"), saved);
    assert_eq!(window.app.state.save_error, None);

    // Esc for the find bar is not Esc for the words half typed behind it.
    window.app.state.tool = Some(MarkKind::Comment);
    window.click(pos2(650.0, 520.0));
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
