//! Turning page coordinates and bitmaps into what is actually displayed.

use pdfium_render::prelude::*;

/// Where a rect in the page's content space lands on the page as displayed: points from the
/// bottom-left of the visible box, after the page's own `/Rotate` and `/CropBox`, as
/// `(left, bottom, right, top)`.
pub(crate) fn shown_rect(page: &PdfPage, rect: PdfRect) -> Option<(f32, f32, f32, f32)> {
    let a = shown_point(page, rect.left(), rect.bottom())?;
    let b = shown_point(page, rect.right(), rect.top())?;
    Some((a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)))
}

fn shown_point(page: &PdfPage, x: PdfPoints, y: PdfPoints) -> Option<(f32, f32)> {
    let (x, y) = page.points_to_pixels(x, y, &fine_grid(page)).ok()?;
    let height = page.height().value;
    Some((x as f32 / PER_POINT, height - y as f32 / PER_POINT))
}

/// How a page's content space lies on the page as displayed. Kept for every page of an open
/// document, as finding it means loading the page, too slow for each link of an index.
pub(crate) struct Frame {
    size: (f32, f32),
    /// Where content point (0, 0) is displayed.
    origin: (f32, f32),
    /// Which way content x and y run as displayed.
    along_x: (f32, f32),
    along_y: (f32, f32),
}

impl Frame {
    pub(crate) fn of(page: &PdfPage) -> Option<Self> {
        const FAR: f32 = 100.0;
        let at = |x, y| shown_point(page, PdfPoints::new(x), PdfPoints::new(y));
        let origin = at(0.0, 0.0)?;
        // Pages turn by whole quarters, so each step is -1, 0 or 1.
        let step = |to: (f32, f32)| {
            let along = |to: f32, from: f32| ((to - from) / FAR).round();
            (along(to.0, origin.0), along(to.1, origin.1))
        };
        Some(Self {
            size: (page.width().value, page.height().value),
            origin,
            along_x: step(at(FAR, 0.0)?),
            along_y: step(at(0.0, FAR)?),
        })
    }

    /// Where a content point is displayed, kept on the page; with no `x`, at the start of the
    /// lines.
    pub(crate) fn shown(&self, x: Option<f32>, y: f32) -> Option<(f32, f32)> {
        const BEFORE_ANY_PAGE: f32 = -100_000.0;
        let x = x.unwrap_or(BEFORE_ANY_PAGE);
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let across = self.origin.0 + x * self.along_x.0 + y * self.along_y.0;
        let up = self.origin.1 + x * self.along_x.1 + y * self.along_y.1;
        Some((
            across.max(0.0).min(self.size.0),
            up.max(0.0).min(self.size.1),
        ))
    }
}

/// The reverse of [`shown_rect`], for one displayed point: where it is in the page's content
/// space.
pub(crate) fn page_point(page: &PdfPage, (x, y): (f32, f32)) -> Option<(f32, f32)> {
    let down = page.height().value - y;
    let (x, y) = page
        .pixels_to_points(
            (x * PER_POINT).round() as i32,
            (down * PER_POINT).round() as i32,
            &fine_grid(page),
        )
        .ok()?;
    Some((x.value, y.value))
}

/// Pdfium maps to whole device pixels, so map onto a finer grid than one per point.
const PER_POINT: f32 = 8.0;

fn fine_grid(page: &PdfPage) -> PdfRenderConfig {
    PdfRenderConfig::new().set_target_size(
        (page.width().value * PER_POINT).round() as i32,
        (page.height().value * PER_POINT).round() as i32,
    )
}

/// Turns a tightly packed bitmap of `N` bytes a pixel clockwise by `quarter_turns`, returning its
/// new width and pixels.
pub(crate) fn turn<const N: usize>(
    pixels: Vec<u8>,
    width: usize,
    quarter_turns: u8,
) -> (usize, Vec<u8>) {
    let turns = quarter_turns % 4;
    if turns == 0 || width == 0 {
        return (width, pixels);
    }
    let height = pixels.len() / N / width;
    let new_width = if turns == 2 { width } else { height };
    let mut out = vec![0; pixels.len()];
    for (i, pixel) in pixels.as_chunks::<N>().0.iter().enumerate() {
        let (x, y) = (i % width, i / width);
        let (new_x, new_y) = match turns {
            1 => (height - 1 - y, x),
            2 => (width - 1 - x, height - 1 - y),
            _ => (y, width - 1 - x),
        };
        let at = (new_y * new_width + new_x) * N;
        out[at..at + N].copy_from_slice(pixel);
    }
    (new_width, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_follows_a_turned_page_and_stays_on_it() {
        // A 160x200 crop at (20, 30), turned clockwise: 200x160 as displayed.
        let frame = Frame {
            size: (200.0, 160.0),
            origin: (-30.0, 180.0),
            along_x: (0.0, -1.0),
            along_y: (1.0, 0.0),
        };
        assert_eq!(frame.shown(Some(30.0), 220.0), Some((190.0, 150.0)));
        // Only a height: the lines start at the top edge.
        assert_eq!(frame.shown(None, 220.0), Some((190.0, 160.0)));
        assert_eq!(frame.shown(Some(900.0), 900.0), Some((200.0, 0.0)));
        assert_eq!(frame.shown(Some(f32::NAN), 220.0), None);
    }

    #[test]
    fn a_bitmap_turns_clockwise() {
        // 3x2: a b c / d e f, one grey level per pixel.
        let pixels: Vec<u8> = (1..=6).flat_map(|v| [v; 4]).collect();
        let grid = |turns| {
            let (width, out) = turn::<4>(pixels.clone(), 3, turns);
            (width, out.iter().step_by(4).copied().collect::<Vec<_>>())
        };
        assert_eq!(grid(1), (2, vec![4, 1, 5, 2, 6, 3]));
        assert_eq!(grid(2), (3, vec![6, 5, 4, 3, 2, 1]));
        assert_eq!(grid(3), (2, vec![3, 6, 2, 5, 1, 4]));
        assert_eq!(grid(4), (3, vec![1, 2, 3, 4, 5, 6]));
    }
}
