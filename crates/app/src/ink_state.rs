//! The brush in hand, the ink drawn on each page, and how pen and mouse events become strokes.
//! Kept in memory only until F3.3 saves it.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use eframe::egui::{Event, PointerButton, Pos2, TouchId, TouchPhase};
use eframe::wgpu;
use ink::{Brush, Kind, Node, Sample, Stroke};

/// What a mouse, which has no pressure, draws with.
const MOUSE_PRESSURE: f32 = 0.5;

/// A stroke's triangles, and the GPU's copy of them once painted.
pub struct Mesh {
    pub corners: Vec<[f32; 2]>,
    pub buffer: OnceLock<wgpu::Buffer>,
}

impl Mesh {
    pub fn of(line: &[Node]) -> Arc<Self> {
        Arc::new(Self {
            corners: ink::triangles(line),
            buffer: OnceLock::new(),
        })
    }
}

/// A finished stroke, with what was worked out from it.
pub struct Drawn {
    pub stroke: Stroke,
    pub line: Vec<Node>,
    pub mesh: Arc<Mesh>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hand {
    /// The one touch that is the pen; another, as a palm on a touchscreen, is left out.
    Pen(TouchId),
    Mouse,
}

/// The stroke still being drawn.
pub struct Live {
    pub page: u32,
    pub stroke: Stroke,
    hand: Hand,
}

pub struct InkState {
    /// The brush in hand; `None` leaves the pointer to select text.
    pub held: Option<Kind>,
    /// Each kind's own colour, size and so on, in `Kind::ALL`'s order.
    brushes: [Brush; 4],
    /// The kind the toolbar's button picks up: the last one held.
    pub last: Kind,
    pub pages: HashMap<u32, Vec<Drawn>>,
    pub live: Option<Live>,
}

impl InkState {
    pub fn new() -> Self {
        Self {
            held: None,
            brushes: Kind::ALL.map(|kind| {
                let color = match kind {
                    Kind::Pencil => theme::GRAPHITE,
                    Kind::Marker => theme::MARKERS[0],
                    Kind::Pen | Kind::Eraser => theme::INK[0],
                };
                Brush::new(kind, color)
            }),
            last: Kind::Pen,
            pages: HashMap::new(),
            live: None,
        }
    }

    pub fn brush(&self, kind: Kind) -> Brush {
        self.brushes[kind as usize]
    }

    pub fn brush_mut(&mut self, kind: Kind) -> &mut Brush {
        &mut self.brushes[kind as usize]
    }

    /// Takes up `kind`, or puts the brush down.
    pub fn hold(&mut self, kind: Option<Kind>) {
        self.finish();
        self.held = kind;
        self.last = kind.unwrap_or(self.last);
    }

    /// Forgets the ink, for another document; the brushes stay as set.
    pub fn clear(&mut self) {
        self.live = None;
        self.pages.clear();
    }

    /// Takes a live eraser over to `page`, where the pointer now is. A stroke stays on its page.
    pub fn erase_on(&mut self, page: u32) {
        let eraser = self.live.as_mut();
        if let Some(live) = eraser.filter(|live| live.stroke.brush.kind == Kind::Eraser) {
            if live.page != page {
                live.page = page;
                // The last position was in the other page's points.
                live.stroke.samples.clear();
            }
        }
    }

    /// Takes this frame's pen and mouse events for `page`, `to_page` giving a position in page
    /// points. A stroke starts only if `may_start`, that is, the press is on this page.
    // shortcut: every sample of a frame gets the frame's `time`, as egui gives none per event;
    // F3.3 should read the pen's own clock if it needs one.
    pub fn feed(
        &mut self,
        page: u32,
        events: &[Event],
        may_start: bool,
        time: f64,
        to_page: impl Fn(Pos2) -> (f32, f32),
    ) {
        for event in events {
            let Some(held) = self.held else {
                return;
            };
            let free = may_start && self.live.is_none();
            let drawing = self.live.as_ref().filter(|live| live.page == page);
            let hand = drawing.map(|live| live.hand);
            let pressed = drawing.and_then(|live| live.stroke.samples.last());
            let pressed = pressed.map_or(0.0, |sample| sample.pressure);
            let start = |hand| Live {
                page,
                stroke: Stroke {
                    brush: self.brush(held),
                    samples: Vec::new(),
                },
                hand,
            };
            match *event {
                // A pen comes as a touch, with pressure; egui also sends it as the mouse, which
                // is ignored below because the pen's stroke is already under way.
                Event::Touch {
                    id,
                    phase,
                    pos,
                    force,
                    ..
                } => match phase {
                    TouchPhase::Start if free => {
                        self.live = Some(start(Hand::Pen(id)));
                        self.add(to_page(pos), force.unwrap_or(0.0), time);
                    }
                    TouchPhase::Move if hand == Some(Hand::Pen(id)) => {
                        self.add(to_page(pos), force.unwrap_or(pressed), time);
                    }
                    TouchPhase::End | TouchPhase::Cancel if hand == Some(Hand::Pen(id)) => {
                        self.add(to_page(pos), pressed, time);
                        self.finish();
                    }
                    _ => {}
                },
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    ..
                } if free => {
                    self.live = Some(start(Hand::Mouse));
                    self.add(to_page(pos), MOUSE_PRESSURE, time);
                }
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                } if hand == Some(Hand::Mouse) => {
                    self.add(to_page(pos), MOUSE_PRESSURE, time);
                    self.finish();
                }
                Event::PointerMoved(pos) if hand == Some(Hand::Mouse) => {
                    self.add(to_page(pos), MOUSE_PRESSURE, time);
                }
                _ => {}
            }
        }
    }

    /// Adds a sample to the live stroke; an eraser takes what it passed over.
    fn add(&mut self, (x, y): (f32, f32), pressure: f32, time: f64) {
        let Some(live) = &mut self.live else {
            return;
        };
        let before = live.stroke.samples.last().map_or((x, y), |s| (s.x, s.y));
        live.stroke.samples.push(Sample {
            x,
            y,
            pressure,
            time,
        });
        let brush = live.stroke.brush;
        if brush.kind == Kind::Eraser {
            if let Some(strokes) = self.pages.get_mut(&live.page) {
                strokes.retain(|d| !ink::touches(&d.line, before, (x, y), brush.width / 2.0));
            }
        }
    }

    /// Ends the stroke being drawn, if any, and keeps it.
    pub fn finish(&mut self) {
        let Some(Live { page, stroke, .. }) = self.live.take() else {
            return;
        };
        if stroke.brush.kind == Kind::Eraser {
            return;
        }
        let line = ink::centerline(&stroke.brush, &stroke.samples);
        let mesh = Mesh::of(&line);
        self.pages
            .entry(page)
            .or_default()
            .push(Drawn { stroke, line, mesh });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, Modifiers, TouchDeviceId, TouchId};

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

    fn holding(kind: Kind) -> InkState {
        let mut ink = InkState::new();
        ink.hold(Some(kind));
        ink
    }

    fn feed(ink: &mut InkState, may_start: bool, events: &[Event]) {
        ink.feed(0, events, may_start, 1.0, |p| (p.x, p.y));
    }

    /// Each sample's x and pressure, of each finished stroke on the first page.
    fn drawn(ink: &InkState) -> Vec<Vec<(f32, f32)>> {
        let strokes = ink.pages.get(&0).into_iter().flatten();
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
        assert!(ink.live.is_none() && ink.pages.is_empty());

        ink.hold(None);
        feed(&mut ink, true, &[button(1.0, true), button(1.0, false)]);
        assert!(ink.pages.is_empty(), "no brush, no ink");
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
            ink.feed(page, &tap, true, 0.0, |p| (p.x, p.y));
        }
        // A pen's stroke stays where it began.
        feed(&mut ink, true, &[button(50.0, true)]);
        ink.erase_on(1);
        assert_eq!(ink.live.as_ref().map(|live| live.page), Some(0));
        feed(&mut ink, false, &[button(50.0, false)]);

        ink.hold(Some(Kind::Eraser));
        feed(&mut ink, true, &[button(30.0, true)]);
        ink.erase_on(1);
        ink.feed(1, &[moved(10.0)], false, 0.0, |p| (p.x, p.y));
        assert!(ink.pages[&1].is_empty());
        assert_eq!(ink.pages[&0].len(), 2, "nothing swept on the page left");
    }

    #[test]
    fn putting_the_brush_down_keeps_what_was_being_drawn() {
        let mut ink = holding(Kind::Marker);
        feed(&mut ink, true, &[button(1.0, true), moved(9.0)]);
        ink.hold(None);
        assert_eq!(drawn(&ink).len(), 1);
        assert_eq!(ink.last, Kind::Marker);
        ink.clear();
        assert!(ink.pages.is_empty());
    }
}
