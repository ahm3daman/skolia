//! Brushes, the pressure curve and the stroke model. A stroke keeps the samples the pen sent;
//! what is drawn is worked out from them, so it can be drawn again differently.

mod geometry;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub use geometry::{centerline, touches, triangles, Node};

/// Notebook page `n` is kept as page `NOTEBOOK + n`, above any page a PDF has (ADR-0013). Ink on
/// these is never written into the file.
pub const NOTEBOOK: u32 = 1 << 31;

/// A name for a new stroke that no other stroke has, in this file or any: the time and a count.
pub fn new_id() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let nanos = now.map_or(0, |d| d.as_nanos());
    format!(
        "skolia-{nanos:x}-{:x}",
        COUNT.fetch_add(1, Ordering::Relaxed)
    )
}

/// What a brush does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pen,
    Pencil,
    Marker,
    /// Removes whole strokes it touches.
    Eraser,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Pen, Kind::Pencil, Kind::Marker, Kind::Eraser];

    /// The thinnest a stroke gets, as a share of the brush's width; 1 ignores pressure.
    fn floor(self) -> f32 {
        match self {
            Kind::Pen => 0.25,
            Kind::Pencil => 0.6,
            Kind::Marker | Kind::Eraser => 1.0,
        }
    }

    pub fn follows_pressure(self) -> bool {
        self.floor() < 1.0
    }
}

/// How a stroke looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Brush {
    pub kind: Kind,
    pub color: [u8; 3],
    /// The width at full pressure, in PDF points.
    pub width: f32,
    pub opacity: f32,
    /// The pressure curve's exponent: below 1 a light touch already draws thick, above 1 it takes
    /// a firm hand.
    pub curve: f32,
}

impl Brush {
    /// The brush of `kind` as it starts out, in `color`.
    pub fn new(kind: Kind, color: [u8; 3]) -> Self {
        let (width, opacity) = match kind {
            Kind::Pen => (2.0, 1.0),
            Kind::Pencil => (1.2, 0.75),
            Kind::Marker => (12.0, 0.6),
            Kind::Eraser => (10.0, 1.0),
        };
        Self {
            kind,
            color,
            width,
            opacity,
            curve: 1.0,
        }
    }

    /// The stroke's width where the pen pressed this hard (0 to 1).
    pub fn width_at(&self, pressure: f32) -> f32 {
        let floor = self.kind.floor();
        let pressed = pressure.clamp(0.0, 1.0).powf(self.curve);
        self.width * (floor + (1.0 - floor) * pressed)
    }
}

/// One reading of the pen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// Page points, origin bottom-left.
    pub x: f32,
    pub y: f32,
    /// 0 to 1.
    pub pressure: f32,
    /// Seconds on the app's clock.
    pub time: f64,
}

/// One stroke as drawn: the brush it was made with and every sample.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub brush: Brush,
    pub samples: Vec<Sample>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pen_widens_with_pressure_and_never_vanishes() {
        let pen = Brush::new(Kind::Pen, [0; 3]);
        assert_eq!(pen.width_at(0.0), 0.5);
        assert_eq!(pen.width_at(1.0), 2.0);
        assert!(pen.width_at(0.3) < pen.width_at(0.6));
        assert_eq!(pen.width_at(7.0), 2.0, "out of range is held");
    }

    #[test]
    fn the_curve_bends_the_response_and_keeps_its_ends() {
        let mut firm = Brush::new(Kind::Pen, [0; 3]);
        firm.curve = 2.0;
        let soft = Brush { curve: 0.5, ..firm };
        assert!(firm.width_at(0.5) < soft.width_at(0.5));
        assert_eq!(firm.width_at(0.0), soft.width_at(0.0));
        assert_eq!(firm.width_at(1.0), soft.width_at(1.0));
    }

    #[test]
    fn a_marker_ignores_pressure() {
        let marker = Brush::new(Kind::Marker, [0; 3]);
        assert_eq!(marker.width_at(0.1), marker.width_at(0.9));
        assert!(!marker.kind.follows_pressure());
    }
}
