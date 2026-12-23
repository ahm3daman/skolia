//! The annotation model: turning what the reader selected or typed into what the engine writes
//! into the PDF. No Pdfium here (ADR-0004); PDFium draws the appearance of highlights and
//! comments (ADR-0005), this crate that of text boxes (ADR-0006), underlines and strike-outs
//! (ADR-0007) and pen strokes (ADR-0009).

use engine::{Highlight, Markup, Note, Rect};

mod ink;
mod text_box;

pub use ink::{ink_stroke, Point};
pub use text_box::{box_width, text_box};

/// The side of a sticky comment's icon, in points.
pub const NOTE_SIZE: f32 = 20.0;

/// The faint tint of words that carry a comment: enough to find them, too little to hide any.
pub const COMMENT_TINT: [u8; 3] = [224, 214, 252];

/// A box of `size` points with its top left at `at`, moved as little as keeps it on a page of
/// `page` points. All as displayed, from the page's bottom-left.
pub fn placed(at: (f32, f32), size: (f32, f32), page: (f32, f32)) -> Rect {
    let left = at.0.min(page.0 - size.0).max(0.0);
    let top = at.1.max(size.1).min(page.1);
    (left, top - size.1, left + size.0, top)
}

/// A sticky comment saying `text`, its icon's top left at `at`.
pub fn note(page_index: u32, at: (f32, f32), page: (f32, f32), text: &str) -> Note {
    Note {
        page_index,
        rect: placed(at, (NOTE_SIZE, NOTE_SIZE), page),
        text: text.to_owned(),
    }
}

/// A highlight over `lines`, rects `(left, bottom, right, top)` on the page as displayed, or
/// `None` if there are none.
pub fn highlight(
    page_index: u32,
    lines: &[(f32, f32, f32, f32)],
    color: [u8; 3],
) -> Option<Highlight> {
    // QuadPoints go top left, top right, bottom left, bottom right (ISO 32000-1 table 179).
    let quads: Vec<_> = lines
        .iter()
        .map(|&(left, bottom, right, top)| {
            [(left, top), (right, top), (left, bottom), (right, bottom)]
        })
        .collect();
    (!quads.is_empty()).then_some(Highlight {
        page_index,
        style: Markup::Highlight,
        quads,
        color,
        note: String::new(),
        appearance: String::new(),
    })
}

/// The width of an underline or strike-out, in points.
const LINE_WIDTH: f32 = 1.0;

/// A line under `lines`, given as to [`highlight`].
pub fn underline(
    page_index: u32,
    lines: &[(f32, f32, f32, f32)],
    color: [u8; 3],
) -> Option<Highlight> {
    // Half the width up, so that the box around the lines does not clip it.
    ruled(page_index, lines, color, Markup::Underline, |bottom, _| {
        bottom + LINE_WIDTH / 2.0
    })
}

/// A line through `lines`, given as to [`highlight`].
pub fn strike_out(
    page_index: u32,
    lines: &[(f32, f32, f32, f32)],
    color: [u8; 3],
) -> Option<Highlight> {
    ruled(
        page_index,
        lines,
        color,
        Markup::StrikeOut,
        |bottom, top| (bottom + top) / 2.0,
    )
}

/// A mark that draws one level line across each of `lines`, at the height `at` gives for its
/// bottom and top. Drawn here because Pdfium's own goes by the page's content, not by how the
/// page is turned (ADR-0007).
fn ruled(
    page_index: u32,
    lines: &[(f32, f32, f32, f32)],
    [r, g, b]: [u8; 3],
    style: Markup,
    at: impl Fn(f32, f32) -> f32,
) -> Option<Highlight> {
    let run = highlight(page_index, lines, [r, g, b])?;
    // The drawing is made from the bottom left of the box around the lines.
    let left = lines.iter().map(|l| l.0).reduce(f32::min)?;
    let low = lines.iter().map(|l| l.1).reduce(f32::min)?;
    let part = |v: u8| f32::from(v) / 255.0;
    let mut appearance = format!(
        "{:.3} {:.3} {:.3} RG {LINE_WIDTH} w\n",
        part(r),
        part(g),
        part(b)
    );
    for &(from, bottom, to, top) in lines {
        let y = at(bottom, top) - low;
        let (from, to) = (from - left, to - left);
        appearance.push_str(&format!("{from:.2} {y:.2} m {to:.2} {y:.2} l S\n"));
    }
    Some(Highlight {
        style,
        appearance,
        ..run
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_becomes_a_quad_in_the_order_readers_expect() {
        let lines = [(1.0, 2.0, 3.0, 4.0), (5.0, 6.0, 7.0, 8.0)];
        let made = highlight(2, &lines, [9, 9, 9]).expect("there are lines");
        assert_eq!(made.page_index, 2);
        assert_eq!(
            made.quads[0],
            [(1.0, 4.0), (3.0, 4.0), (1.0, 2.0), (3.0, 2.0)]
        );
        assert_eq!(made.quads.len(), 2);
        assert_eq!(highlight(0, &[], [0, 0, 0]), None);
    }

    #[test]
    fn underlines_and_strike_outs_draw_a_line_for_each_line() {
        let lines = [(10.0, 30.0, 50.0, 40.0), (20.0, 10.0, 60.0, 20.0)];
        let under = underline(0, &lines, [255, 0, 0]).expect("there are lines");
        assert_eq!(under.style, Markup::Underline);
        assert_eq!(
            under.appearance,
            "1.000 0.000 0.000 RG 1 w\n0.00 20.50 m 40.00 20.50 l S\n10.00 0.50 m 50.00 0.50 l S\n"
        );
        let through = strike_out(0, &lines[..1], [0, 0, 0]).expect("a line");
        assert_eq!(through.style, Markup::StrikeOut);
        assert!(through.appearance.ends_with("0.00 5.00 m 40.00 5.00 l S\n"));
        assert_eq!(underline(0, &[], [0, 0, 0]), None);
    }

    #[test]
    fn a_box_is_kept_on_its_page() {
        let page = (100.0, 200.0);
        let at = |x, y| placed((x, y), (20.0, 20.0), page);
        assert_eq!(at(10.0, 150.0), (10.0, 130.0, 30.0, 150.0));
        assert_eq!(at(95.0, 5.0), (80.0, 0.0, 100.0, 20.0));
        assert_eq!(at(-5.0, 250.0), (0.0, 180.0, 20.0, 200.0));
    }
}
