//! The brush in hand, the ink drawn on each page, and how pen and mouse events become strokes.
//! The pen draws whether or not a brush is held; the mouse only with one. What has to be saved of
//! it is in [`saving`].

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use eframe::egui::{Event, PointerButton, Pos2, TouchId, TouchPhase};
use eframe::wgpu;
use ink::{Brush, Kind, Node, Sample, Stroke, NOTEBOOK};

use crate::pen::Pen;

mod saving;

pub use saving::{Batch, Note, Unsaved};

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
    /// Its own name, which it also has in the database and the PDF.
    pub id: String,
    /// The PDF has it, or a save under way is putting it there.
    pub in_file: bool,
    /// It was taken from the database, so the PDF may have it whatever `in_file` says: a crash
    /// can come between a save and its record.
    pub kept: bool,
    pub stroke: Stroke,
    pub line: Vec<Node>,
    pub mesh: Arc<Mesh>,
}

impl Drawn {
    fn new(id: String, in_file: bool, stroke: Stroke) -> Self {
        let line = ink::centerline(&stroke.brush, &stroke.samples);
        let mesh = Mesh::of(&line);
        Self {
            id,
            in_file,
            kept: false,
            stroke,
            line,
            mesh,
        }
    }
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
    /// The brush in hand; `None` leaves the mouse to select text.
    pub held: Option<Kind>,
    /// Each kind's own colour, size and so on, in `Kind::ALL`'s order.
    brushes: [Brush; 4],
    /// The last drawing brush held: the pen's when none is, and the toolbar button picks it up.
    pub last: Kind,
    pub pen: Pen,
    /// A right-click menu was open as the frame began.
    menu_open: bool,
    pub live: Option<Live>,
}

/// The ink of one document and its notebook.
#[derive(Default)]
pub struct Sheet {
    pub pages: HashMap<u32, Vec<Drawn>>,
    pub unsaved: Unsaved,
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
            pen: Pen::default(),
            menu_open: false,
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
    pub fn hold(&mut self, sheet: &mut Sheet, kind: Option<Kind>) {
        self.finish(sheet);
        self.held = kind;
        let drawing = kind.filter(|&kind| kind != Kind::Eraser);
        self.last = drawing.unwrap_or(self.last);
    }

    /// Reads which pointer is in use, before the pages see the frame's events.
    pub fn sense(
        &mut self,
        sheet: &mut Sheet,
        events: &[Event],
        typing: bool,
        now: f64,
        menu_open: bool,
    ) {
        self.menu_open = menu_open;
        if self.pen.sense(events, typing, now) {
            // The button takes over from whatever was being drawn.
            self.finish(sheet);
        }
    }

    /// Whether nothing is being drawn or erased.
    pub fn resting(&self) -> bool {
        self.live.is_none() && !self.pen.erasing
    }

    /// Whether a page's words, links, notes and menu are to leave the pointer alone.
    pub fn takes_pointer(&self) -> bool {
        // An open menu is only drawn while what it hangs on still responds.
        let pen_near = self.pen.near && !self.menu_open;
        self.held.is_some() || self.pen.erasing || pen_near
    }

    /// Erases from `page` what the pen's button swept this frame, touching or not: the driver
    /// lifts the tip as the button is pressed. `over` says whether a window position shows the
    /// pages, and `to_page` gives it in page points.
    pub fn rub(
        &self,
        sheet: &mut Sheet,
        page: u32,
        over: impl Fn(Pos2) -> bool,
        to_page: impl Fn(Pos2) -> (f32, f32),
    ) {
        let radius = self.brush(Kind::Eraser).width / 2.0;
        let swept = self.pen.swept.iter();
        for &(from, to) in swept.filter(|&&(_, to)| over(to)) {
            sheet.erase(page, to_page(from), to_page(to), radius);
        }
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
    // it is kept but nothing reads it: take the pen's own clock if something does.
    pub fn feed(
        &mut self,
        sheet: &mut Sheet,
        page: u32,
        events: &[Event],
        may_start: bool,
        time: f64,
        to_page: impl Fn(Pos2) -> (f32, f32),
    ) {
        for event in events {
            let brush = self.brush(self.held.unwrap_or(self.last));
            let free = may_start && self.live.is_none() && !self.pen.erasing;
            let mouse_free = free && self.held.is_some();
            // With no brush held, a tap that closes a menu only closes it.
            let pen_free = free && (self.held.is_some() || !self.menu_open);
            let drawing = self.live.as_ref().filter(|live| live.page == page);
            let hand = drawing.map(|live| live.hand);
            let pressed = drawing.and_then(|live| live.stroke.samples.last());
            let pressed = pressed.map_or(0.0, |sample| sample.pressure);
            let start = |hand| Live {
                page,
                stroke: Stroke {
                    brush,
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
                    TouchPhase::Start if pen_free => {
                        self.live = Some(start(Hand::Pen(id)));
                        self.add(sheet, to_page(pos), force.unwrap_or(0.0), time);
                    }
                    TouchPhase::Move if hand == Some(Hand::Pen(id)) => {
                        self.add(sheet, to_page(pos), force.unwrap_or(pressed), time);
                    }
                    TouchPhase::End | TouchPhase::Cancel if hand == Some(Hand::Pen(id)) => {
                        self.add(sheet, to_page(pos), pressed, time);
                        self.finish(sheet);
                    }
                    _ => {}
                },
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    ..
                } if mouse_free => {
                    self.live = Some(start(Hand::Mouse));
                    self.add(sheet, to_page(pos), MOUSE_PRESSURE, time);
                }
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                } if hand == Some(Hand::Mouse) => {
                    self.add(sheet, to_page(pos), MOUSE_PRESSURE, time);
                    self.finish(sheet);
                }
                Event::PointerMoved(pos) if hand == Some(Hand::Mouse) => {
                    self.add(sheet, to_page(pos), MOUSE_PRESSURE, time);
                }
                _ => {}
            }
        }
    }

    /// Adds a sample to the live stroke; an eraser takes what it passed over.
    fn add(&mut self, sheet: &mut Sheet, (x, y): (f32, f32), pressure: f32, time: f64) {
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
        let (page, brush) = (live.page, live.stroke.brush);
        if brush.kind == Kind::Eraser {
            sheet.erase(page, before, (x, y), brush.width / 2.0);
        }
    }

    /// Ends the stroke being drawn, if any, and keeps it.
    pub fn finish(&mut self, sheet: &mut Sheet) {
        let Some(Live { page, stroke, .. }) = self.live.take() else {
            return;
        };
        if stroke.brush.kind != Kind::Eraser {
            sheet.draw(page, stroke);
        }
    }
}

impl Sheet {
    /// Removes each stroke on `page` that an eraser of `radius`, moved from `from` to `to`,
    /// passes over.
    fn erase(&mut self, page: u32, from: (f32, f32), to: (f32, f32), radius: f32) {
        let Some(strokes) = self.pages.get_mut(&page) else {
            return;
        };
        let unsaved = &mut self.unsaved;
        strokes.retain(|d| {
            let hit = ink::touches(&d.line, from, to, radius);
            if hit {
                // No file ever has the notebook's strokes.
                let in_file = page < NOTEBOOK && (d.in_file || d.kept);
                let id = d.id.clone();
                if in_file {
                    unsaved.gone.push((page, id.clone()));
                }
                unsaved.notes.push(Note::Erased { id, in_file });
            }
            !hit
        });
    }

    fn draw(&mut self, page: u32, stroke: Stroke) {
        let id = ink::new_id();
        if page < NOTEBOOK {
            Arc::make_mut(&mut self.unsaved.names).insert(id.clone());
        }
        self.unsaved.notes.push(Note::Drew {
            page,
            id: id.clone(),
            stroke: stroke.clone(),
        });
        let drawn = Drawn::new(id, false, stroke);
        self.pages.entry(page).or_default().push(drawn);
    }
}

#[cfg(test)]
mod tests;
