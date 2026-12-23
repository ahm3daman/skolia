use super::*;
use eframe::egui::{pos2, Key, Modifiers, TouchDeviceId, TouchId};

fn touch(phase: TouchPhase, x: f32, force: f32) -> Event {
    finger(1, phase, x, force)
}

fn finger(id: u64, phase: TouchPhase, x: f32, force: f32) -> Event {
    Event::Touch {
        device_id: TouchDeviceId(1),
        id: TouchId(id),
        phase,
        pos: pos2(x, 0.0),
        force: (force > 0.0).then_some(force),
    }
}

fn button(x: f32, pressed: bool) -> Event {
    Event::PointerButton {
        pos: pos2(x, 0.0),
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn moved(x: f32) -> Event {
    Event::PointerMoved(pos2(x, 0.0))
}

/// The brushes and the sheet they draw on.
struct Desk {
    ink: InkState,
    sheet: Sheet,
}

impl std::ops::Deref for Desk {
    type Target = InkState;

    fn deref(&self) -> &InkState {
        &self.ink
    }
}

impl Desk {
    fn new() -> Self {
        Self {
            ink: InkState::new(),
            sheet: Sheet::default(),
        }
    }

    fn hold(&mut self, kind: Option<Kind>) {
        self.ink.hold(&mut self.sheet, kind);
    }

    fn sense(&mut self, events: &[Event]) {
        self.ink.sense(&mut self.sheet, events, false, 0.0, false);
    }

    fn rub(&mut self, over: bool) {
        self.ink.rub(&mut self.sheet, 0, |_| over, |p| (p.x, p.y));
    }

    fn feed(&mut self, page: u32, events: &[Event], may_start: bool) {
        let at = |p: Pos2| (p.x, p.y);
        self.ink
            .feed(&mut self.sheet, page, events, may_start, 1.0, at);
    }
}

fn holding(kind: Kind) -> Desk {
    let mut ink = Desk::new();
    ink.hold(Some(kind));
    ink
}

fn feed(ink: &mut Desk, may_start: bool, events: &[Event]) {
    ink.feed(0, events, may_start);
}

/// Each sample's x and pressure, of each finished stroke on the first page.
fn drawn(ink: &Desk) -> Vec<Vec<(f32, f32)>> {
    let strokes = ink.sheet.pages.get(&0).into_iter().flatten();
    let points = |d: &Drawn| d.stroke.samples.iter().map(|s| (s.x, s.pressure)).collect();
    strokes.map(points).collect()
}

#[test]
fn a_pen_is_drawn_once_with_its_pressure() {
    let mut ink = holding(Kind::Pen);
    // As egui-winit sends it: the touch, then the same thing as a mouse.
    feed(
        &mut ink,
        true,
        &[
            touch(TouchPhase::Start, 1.0, 0.2),
            moved(1.0),
            button(1.0, true),
            touch(TouchPhase::Move, 2.0, 0.4),
            moved(2.0),
            // Some samples carry no pressure; they keep the last.
            touch(TouchPhase::Move, 3.0, 0.0),
        ],
    );
    assert!(ink.live.is_some());
    feed(
        &mut ink,
        false,
        &[
            touch(TouchPhase::End, 3.0, 0.0),
            button(3.0, false),
            Event::PointerGone,
        ],
    );
    assert!(ink.live.is_none());
    assert_eq!(
        drawn(&ink),
        [[(1.0, 0.2), (2.0, 0.4), (3.0, 0.4), (3.0, 0.4)]]
    );
}

#[test]
fn a_mouse_draws_at_a_middle_pressure() {
    let mut ink = holding(Kind::Pen);
    feed(&mut ink, true, &[button(1.0, true), moved(2.0)]);
    feed(&mut ink, false, &[moved(3.0), button(3.0, false)]);
    assert_eq!(
        drawn(&ink),
        [[(1.0, 0.5), (2.0, 0.5), (3.0, 0.5), (3.0, 0.5)]]
    );
}

#[test]
fn hovering_never_draws_and_a_press_elsewhere_starts_nothing() {
    let mut ink = holding(Kind::Pen);
    feed(
        &mut ink,
        true,
        &[touch(TouchPhase::Move, 1.0, 0.0), moved(2.0)],
    );
    feed(
        &mut ink,
        false,
        &[button(1.0, true), moved(5.0), button(5.0, false)],
    );
    feed(&mut ink, false, &[touch(TouchPhase::Start, 1.0, 0.5)]);
    assert!(ink.live.is_none() && ink.sheet.pages.is_empty());

    ink.hold(None);
    feed(&mut ink, true, &[button(1.0, true), button(1.0, false)]);
    assert!(ink.sheet.pages.is_empty(), "no brush, no mouse ink");
}

#[test]
fn strokes_as_fast_as_dotting_are_all_kept() {
    let mut ink = holding(Kind::Pen);
    // A whole tap in one frame, then a release and the next press in one frame.
    feed(&mut ink, true, &[button(1.0, true), button(1.0, false)]);
    feed(&mut ink, true, &[button(2.0, true)]);
    feed(&mut ink, true, &[button(2.0, false), button(4.0, true)]);
    feed(&mut ink, true, &[button(4.0, false)]);
    assert_eq!(drawn(&ink).len(), 3);
}

#[test]
fn the_eraser_takes_only_the_strokes_it_passes_over() {
    let mut ink = holding(Kind::Pen);
    for x in [10.0, 50.0, 90.0] {
        feed(&mut ink, true, &[button(x, true), button(x, false)]);
    }
    ink.hold(Some(Kind::Eraser));
    // A sweep from short of the second to past it, in one step.
    feed(
        &mut ink,
        true,
        &[button(30.0, true), moved(70.0), button(70.0, false)],
    );
    let left: Vec<f32> = drawn(&ink).iter().map(|s| s[0].0).collect();
    assert_eq!(left, [10.0, 90.0]);
    assert!(ink.live.is_none(), "the eraser leaves no stroke");
}

#[test]
fn a_second_touch_neither_bends_nor_ends_the_pens_stroke() {
    let mut ink = holding(Kind::Pen);
    feed(
        &mut ink,
        true,
        &[
            touch(TouchPhase::Start, 1.0, 0.5),
            finger(2, TouchPhase::Start, 80.0, 0.5),
            finger(2, TouchPhase::Move, 90.0, 0.5),
            finger(2, TouchPhase::End, 90.0, 0.5),
            touch(TouchPhase::End, 2.0, 0.0),
        ],
    );
    assert_eq!(drawn(&ink), [[(1.0, 0.5), (2.0, 0.5)]]);
}

#[test]
fn the_eraser_crosses_to_the_next_page_and_a_pen_does_not() {
    let mut ink = holding(Kind::Pen);
    for page in [0, 1] {
        let tap = [button(10.0, true), button(10.0, false)];
        ink.feed(page, &tap, true);
    }
    // A pen's stroke stays where it began.
    feed(&mut ink, true, &[button(50.0, true)]);
    ink.ink.erase_on(1);
    assert_eq!(ink.live.as_ref().map(|live| live.page), Some(0));
    feed(&mut ink, false, &[button(50.0, false)]);

    ink.hold(Some(Kind::Eraser));
    feed(&mut ink, true, &[button(30.0, true)]);
    ink.ink.erase_on(1);
    ink.feed(1, &[moved(10.0)], false);
    assert!(ink.sheet.pages[&1].is_empty());
    assert_eq!(
        ink.sheet.pages[&0].len(),
        2,
        "nothing swept on the page left"
    );
}

#[test]
fn a_pen_draws_without_a_brush_held_and_a_mouse_does_not() {
    let mut ink = holding(Kind::Marker);
    // The eraser is not what the pen is left with.
    ink.hold(Some(Kind::Eraser));
    ink.hold(None);
    feed(&mut ink, true, &[button(1.0, true), button(1.0, false)]);
    assert!(ink.sheet.pages.is_empty());
    feed(
        &mut ink,
        true,
        &[
            touch(TouchPhase::Start, 1.0, 0.5),
            button(1.0, true),
            touch(TouchPhase::End, 2.0, 0.0),
        ],
    );
    assert_eq!(ink.sheet.pages[&0][0].stroke.brush.kind, Kind::Marker);
}

#[test]
fn the_pens_button_ends_the_stroke_and_erases_until_let_go() {
    let key = |pressed| Event::Key {
        key: Key::X,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let mut ink = Desk::new();
    let frame = |ink: &mut Desk, events: &[Event]| {
        ink.sense(events);
        feed(ink, true, events);
        ink.rub(true);
    };
    frame(
        &mut ink,
        &[touch(TouchPhase::Start, 10.0, 0.5), moved(10.0)],
    );
    // Pressed mid-stroke: the stroke is kept, then taken by the button's own eraser.
    frame(&mut ink, &[key(true)]);
    assert!(ink.live.is_none() && ink.sheet.pages[&0].is_empty());
    // Touching again while it is held draws nothing.
    frame(
        &mut ink,
        &[touch(TouchPhase::Start, 50.0, 0.5), moved(50.0)],
    );
    assert!(ink.live.is_none());
    frame(&mut ink, &[key(false), touch(TouchPhase::End, 50.0, 0.0)]);
    frame(
        &mut ink,
        &[
            touch(TouchPhase::Start, 50.0, 0.5),
            moved(50.0),
            touch(TouchPhase::End, 50.0, 0.0),
        ],
    );
    // Let go, the pointer passes over ink and leaves it.
    frame(&mut ink, &[moved(10.0), moved(90.0)]);
    assert_eq!(ink.sheet.pages[&0].len(), 1);
    // Held, it takes it even hovering, but not from outside the pages.
    ink.sense(&[key(true), moved(50.0)]);
    ink.rub(false);
    assert_eq!(ink.sheet.pages[&0].len(), 1);
    ink.rub(true);
    assert!(ink.sheet.pages[&0].is_empty());
}

#[test]
fn putting_the_brush_down_keeps_what_was_being_drawn() {
    let mut ink = holding(Kind::Marker);
    feed(&mut ink, true, &[button(1.0, true), moved(9.0)]);
    ink.hold(None);
    assert_eq!(drawn(&ink).len(), 1);
    assert_eq!(ink.last, Kind::Marker);
}
