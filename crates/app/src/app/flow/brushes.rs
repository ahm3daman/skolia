//! Drawing in the whole window: with a brush held, with the pen, and with the pen's button.

use eframe::egui::{TouchDeviceId, TouchId, TouchPhase};
use ink::Kind;

use super::*;

fn held(window: &Driven) -> Option<Kind> {
    window.app.state.ink.held
}

/// The kind of each stroke on the first page.
fn strokes(window: &Driven) -> Vec<Kind> {
    let drawn = window.app.state.doc.ink.pages.get(&0).into_iter().flatten();
    drawn.map(|d| d.stroke.brush.kind).collect()
}

/// A pen at `at`, as egui-winit reports it: the touch, then the mouse it stands in for.
fn pen(at: Pos2, phase: TouchPhase, force: f32) -> Vec<Event> {
    let touch = Event::Touch {
        device_id: TouchDeviceId(1),
        id: TouchId(1),
        phase,
        pos: at,
        force: Some(force),
    };
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    match phase {
        TouchPhase::Start => vec![touch, Event::PointerMoved(at), button(true)],
        TouchPhase::Move => vec![touch, Event::PointerMoved(at)],
        _ => vec![touch, button(false), Event::PointerGone],
    }
}

/// The pen held over the tablet without touching it, which carries no pressure.
pub(super) fn hover(at: Pos2) -> Vec<Event> {
    let mut events = pen(at, TouchPhase::Move, 0.0);
    if let Some(Event::Touch { force, .. }) = events.first_mut() {
        *force = None;
    }
    events
}

/// The two ends of a line of the page that a mouse drag selects words on.
pub(super) fn a_line_of_text(window: &mut Driven) -> (Pos2, Pos2) {
    (0..40)
        .map(|row| 80.0 + 8.0 * row as f32)
        .map(|y| (pos2(250.0, y), pos2(650.0, y)))
        .find(|&(from, to)| {
            window.drag(from, to);
            window.rest();
            window.app.state.view.selection.is_some()
        })
        .expect("a line of text")
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_pen_draws_without_a_brush_and_never_selects() {
    let (_dir, _path, mut window) = open("plain.pdf");
    let (from, to) = a_line_of_text(&mut window);
    // Right of the words, clear of the selection's bar.
    window.click(pos2(700.0, 500.0));
    assert_eq!(window.app.state.view.selection, None);

    // Hovering draws nothing.
    window.frame(hover(from));
    window.frame(hover(to));
    window.rest();
    assert_eq!(strokes(&window), []);

    window.pen_stroke(from, to);
    assert_eq!(strokes(&window), [Kind::Pen]);
    assert_eq!(held(&window), None);
    assert_eq!(window.app.state.view.selection, None);

    // Two taps, which from a mouse would select a word.
    for _ in 0..2 {
        window.frame(hover(from));
        window.frame(pen(from, TouchPhase::Start, 0.3));
        window.frame(pen(from, TouchPhase::End, 0.3));
    }
    window.rest();
    assert_eq!(window.app.state.view.selection, None);
    assert_eq!(strokes(&window).len(), 3);

    // The mouse selects as ever and draws nothing, and the pen leaves the selection be.
    window.drag(from, to);
    window.rest();
    let selected = window.app.state.view.selection;
    assert!(selected.is_some());
    assert_eq!(strokes(&window).len(), 3);
    window.pen_stroke(from + vec2(0.0, 80.0), to + vec2(0.0, 80.0));
    assert_eq!(window.app.state.view.selection, selected);
    assert_eq!(strokes(&window).len(), 4);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_pens_button_erases_until_it_is_let_go() {
    let (_dir, _path, mut window) = open("plain.pdf");
    let (first, second) = (pos2(300.0, 200.0), pos2(300.0, 400.0));
    let along = vec2(200.0, 0.0);
    window.pen_stroke(first, first + along);
    window.pen_stroke(second, second + along);
    assert_eq!(strokes(&window).len(), 2);

    // Held, the pen erases what it moves over, touching or not.
    window.frame(hover(first - vec2(0.0, 20.0)));
    window.key(Key::X, Modifiers::NONE);
    assert_eq!(strokes(&window).len(), 2);
    window.frame(hover(first + along / 2.0));
    window.frame(hover(first + vec2(0.0, 20.0)));
    assert_eq!(strokes(&window).len(), 1);
    // Touching the tablet while it is held draws nothing.
    let blank = pos2(300.0, 300.0);
    window.pen_stroke(blank, blank + along);
    assert_eq!(strokes(&window).len(), 1);

    // Let go, nothing more goes, and the pen draws again.
    window.frame(vec![Event::Key {
        key: Key::X,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    window.frame(hover(second - vec2(0.0, 20.0)));
    window.frame(hover(second + vec2(0.0, 20.0)));
    assert_eq!(strokes(&window).len(), 1);
    window.pen_stroke(blank, blank + along);
    assert_eq!(strokes(&window).len(), 2);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn the_pen_draws_over_a_text_box_and_does_not_open_it() {
    let (_dir, _path, mut window) = open("plain.pdf");
    window.app.state.tool = Some(MarkKind::TextBox);
    window.click(pos2(600.0, 420.0));
    window.type_text("a box");
    window.key(Key::Enter, Modifiers::CTRL);
    window.until("the save", |s| {
        s.doc.editor.is_none() && s.doc.saving.is_none() && s.doc.marks.contains_key(&0)
    });
    window.rest();

    let inside = pos2(610.0, 425.0);
    window.pen_stroke(inside, inside + vec2(40.0, 30.0));
    assert!(window.app.state.doc.editor.is_none());
    assert_eq!(strokes(&window), [Kind::Pen]);
    // The mouse opens it as before.
    window.click(inside);
    assert!(window.app.state.doc.editor.is_some());
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_pen_tap_on_a_link_draws_and_does_not_follow_it() {
    let (_dir, _path, mut window) = open("plain.pdf");
    let everywhere = engine::PageLink {
        rect: (0.0, 0.0, 10_000.0, 10_000.0),
        page_index: 0,
        place: None,
    };
    // Or a render still on its way would put the page's own links back over the made-up one.
    let started = std::time::Instant::now();
    window.rest();
    while !window.app.state.view.pending.is_empty()
        || !window.app.state.doc.thumb_pending.is_empty()
    {
        assert!(
            started.elapsed().as_secs() < 10,
            "the renders never arrived"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
        window.rest();
    }
    window.app.state.doc.links.insert(0, vec![everywhere]);
    let at = pos2(400.0, 300.0);

    window.rest();
    window.frame(hover(at));
    window.frame(pen(at, TouchPhase::Start, 0.4));
    window.frame(pen(at, TouchPhase::End, 0.4));
    assert_eq!(window.app.state.view.jump_to_page, None);
    assert_eq!(strokes(&window), [Kind::Pen]);

    // The mouse follows it.
    window.rest();
    window.frame(vec![Event::PointerMoved(at + vec2(20.0, 0.0))]);
    window.button(at, true);
    window.button(at, false);
    assert_eq!(window.app.state.view.jump_to_page, Some(0));
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_menu_stays_open_under_the_pen() {
    let (_dir, _path, mut window) = open("plain.pdf");
    let blank = pos2(250.0, 450.0);
    window.secondary_click(pos2(600.0, 250.0));
    window.frame(hover(blank));
    window.rest();
    assert!(window.find("Rotate page right").is_some());

    // A tap outside closes it and leaves no dot.
    window.pen_stroke(blank, blank);
    assert_eq!(window.find("Rotate page right"), None);
    assert_eq!(strokes(&window), []);

    // A tap on one of its rows takes it.
    window.secondary_click(pos2(600.0, 250.0));
    let row = window.find("Rotate page right").expect("the menu");
    window.pen_stroke(row, row);
    assert_eq!(window.app.state.turns(0), 1);
}

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_held_brush_draws_over_text_and_selects_nothing() {
    let (_dir, path, mut window) = open("plain.pdf");
    let (from, to) = a_line_of_text(&mut window);

    // Taking the pen drops the selection, and the same drag now only draws.
    window.key(Key::P, Modifiers::NONE);
    assert_eq!(held(&window), Some(Kind::Pen));
    assert_eq!(window.app.state.view.selection, None);
    window.drag(from, to);
    window.rest();
    assert_eq!(window.app.state.view.selection, None);
    assert_eq!(strokes(&window), [Kind::Pen]);

    // No page menu under a brush.
    window.secondary_click(from);
    assert_eq!(window.find("Rotate page right"), None);

    // The card chooses another brush, and a click on the card draws nothing.
    window.press("Marker");
    assert_eq!(held(&window), Some(Kind::Marker));
    assert_eq!(strokes(&window), [Kind::Pen]);

    // A pen draws one stroke, with the pressure it sends.
    let below = vec2(0.0, 60.0);
    window.rest();
    window.frame(pen(from + below, TouchPhase::Start, 0.2));
    window.frame(pen(from.lerp(to, 0.5) + below, TouchPhase::Move, 0.8));
    window.frame(pen(to + below, TouchPhase::End, 0.8));
    window.rest();
    assert_eq!(strokes(&window), [Kind::Pen, Kind::Marker]);
    let samples = &window.app.state.doc.ink.pages[&0][1].stroke.samples;
    assert_eq!((samples[0].pressure, samples[1].pressure), (0.2, 0.8));

    // The eraser swept down through both takes both.
    window.key(Key::E, Modifiers::NONE);
    let middle = from.lerp(to, 0.25);
    // Not from above the first line, where the toolbar is.
    window.drag(middle - vec2(0.0, 20.0), middle + below * 2.0);
    window.rest();
    assert_eq!(strokes(&window), []);

    // Esc puts the brush down, and the pointer selects again.
    window.key(Key::Escape, Modifiers::NONE);
    assert_eq!(held(&window), None);
    window.drag(from, to);
    window.rest();
    assert!(window.app.state.view.selection.is_some());
    // Right of the words, clear of the selection's bar.
    window.secondary_click(pos2(700.0, 500.0));
    assert!(window.find("Rotate page right").is_some());

    // Another file takes the ink with it: page 1 of one book must not show another's.
    window.key(Key::Escape, Modifiers::NONE);
    window.key(Key::P, Modifiers::NONE);
    window.drag(from, to);
    window.rest();
    assert_eq!(strokes(&window), [Kind::Pen]);
    let other = path.with_file_name("other.pdf");
    std::fs::copy(&path, &other).expect("copy");
    window.app.state.open_file(other.clone());
    window.until("the other file", |s| {
        s.doc.opened.as_ref().is_some_and(|o| o.path == other)
    });
    assert!(window.app.state.doc.ink.pages.is_empty());
}

impl Driven {
    /// The pen brought near, put down at `from`, and lifted at `to`.
    pub(super) fn pen_stroke(&mut self, from: Pos2, to: Pos2) {
        self.rest();
        self.frame(hover(from));
        self.frame(pen(from, TouchPhase::Start, 0.4));
        self.frame(pen(from.lerp(to, 0.5), TouchPhase::Move, 0.5));
        self.frame(pen(to, TouchPhase::End, 0.5));
        self.rest();
    }

    pub(super) fn secondary_click(&mut self, at: Pos2) {
        self.rest();
        self.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.rest();
    }
}
