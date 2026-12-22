//! Turning page coordinates and bitmaps into what is actually displayed.

use pdfium_render::prelude::*;

/// Where a rect in the page's content space lands on the page as displayed: points from the
/// bottom-left of the visible box, after the page's own `/Rotate` and `/CropBox`, as
/// `(left, bottom, right, top)`.
pub(crate) fn shown_rect(page: &PdfPage, rect: PdfRect) -> Option<(f32, f32, f32, f32)> {
    let height = page.height().value;
    let config = fine_grid(page);
    let corner = |x, y| {
        let (x, y) = page.points_to_pixels(x, y, &config).ok()?;
        Some((x as f32 / PER_POINT, height - y as f32 / PER_POINT))
    };
    let a = corner(rect.left(), rect.bottom())?;
    let b = corner(rect.right(), rect.top())?;
    Some((a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)))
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

/// Turns a tightly packed RGBA bitmap clockwise by `quarter_turns`, returning its new width
/// and pixels.
pub(crate) fn turn(rgba: Vec<u8>, width: usize, quarter_turns: u8) -> (usize, Vec<u8>) {
    let turns = quarter_turns % 4;
    if turns == 0 || width == 0 {
        return (width, rgba);
    }
    let height = rgba.len() / 4 / width;
    let new_width = if turns == 2 { width } else { height };
    let mut out = vec![0; rgba.len()];
    for (i, pixel) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (i % width, i / width);
        let (new_x, new_y) = match turns {
            1 => (height - 1 - y, x),
            2 => (width - 1 - x, height - 1 - y),
            _ => (y, width - 1 - x),
        };
        let at = (new_y * new_width + new_x) * 4;
        out[at..at + 4].copy_from_slice(pixel);
    }
    (new_width, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bitmap_turns_clockwise() {
        // 3x2: a b c / d e f, one grey level per pixel.
        let pixels: Vec<u8> = (1..=6).flat_map(|v| [v; 4]).collect();
        let grid = |turns| {
            let (width, out) = turn(pixels.clone(), 3, turns);
            (width, out.iter().step_by(4).copied().collect::<Vec<_>>())
        };
        assert_eq!(grid(1), (2, vec![4, 1, 5, 2, 6, 3]));
        assert_eq!(grid(2), (3, vec![6, 5, 4, 3, 2, 1]));
        assert_eq!(grid(3), (2, vec![3, 6, 2, 5, 1, 4]));
        assert_eq!(grid(4), (3, vec![1, 2, 3, 4, 5, 6]));
    }
}
