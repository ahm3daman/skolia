//! A brush held in the whole window: it draws, and nothing else takes the pointer.

use eframe::egui::{TouchDeviceId, TouchId, TouchPhase};
use ink::Kind;

use super::*;

fn held(window: &Driven) -> Option<Kind> {
    window.app.state.ink.held
}

/// The kind of each stroke on the first page.
fn strokes(window: &Driven) -> Vec<Kind> {
    let drawn = window.app.state.ink.pages.get(&0).into_iter().flatten();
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

#[test]
#[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
fn a_held_brush_draws_over_text_and_selects_nothing() {
    let (_dir, path, mut window) = open("plain.pdf");
    let original = std::fs::read(&path).expect("read");

    // A line of the page that a drag selects words on.
    let (from, to) = (0..40)
        .map(|row| 80.0 + 8.0 * row as f32)
        .map(|y| (pos2(250.0, y), pos2(650.0, y)))
        .find(|&(from, to)| {
            window.drag(from, to);
            window.rest();
            window.app.state.selection.is_some()
        })
        .expect("a line of text");

    // Taking the pen drops the selection, and the same drag now only draws.
    window.key(Key::P, Modifiers::NONE);
    assert_eq!(held(&window), Some(Kind::Pen));
    assert_eq!(window.app.state.selection, None);
    window.drag(from, to);
    window.rest();
    assert_eq!(window.app.state.selection, None);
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
    let samples = &window.app.state.ink.pages[&0][1].stroke.samples;
    assert_eq!((samples[0].pressure, samples[1].pressure), (0.2, 0.8));

    // The eraser swept down through both takes both.
    window.key(Key::E, Modifiers::NONE);
    let middle = from.lerp(to, 0.25);
    // Not from above the first line, where the toolbar is.
    window.drag(middle - vec2(0.0, 20.0), middle + below * 2.0);
    window.rest();
    assert_eq!(strokes(&window), []);

    // Esc puts the brush down, and the pointer selects again. No file was written.
    window.key(Key::Escape, Modifiers::NONE);
    assert_eq!(held(&window), None);
    window.drag(from, to);
    window.rest();
    assert!(window.app.state.selection.is_some());
    // Right of the words, clear of the selection's bar.
    window.secondary_click(pos2(700.0, 500.0));
    assert!(window.find("Rotate page right").is_some());
    assert_eq!(std::fs::read(&path).expect("read"), original);

    // Another file takes the ink with it: page 1 of one book must not show another's.
    window.key(Key::Escape, Modifiers::NONE);
    window.key(Key::P, Modifiers::NONE);
    window.drag(from, to);
    window.rest();
    assert_eq!(strokes(&window), [Kind::Pen]);
    let other = path.with_file_name("other.pdf");
    std::fs::copy(&path, &other).expect("copy");
    window.app.state.library.open(other.clone());
    window.until("the other file", |s| {
        s.opened.as_ref().is_some_and(|o| o.path == other)
    });
    assert!(window.app.state.ink.pages.is_empty());
}

impl Driven {
    fn secondary_click(&mut self, at: Pos2) {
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
