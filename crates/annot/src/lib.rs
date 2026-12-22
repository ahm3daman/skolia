//! The annotation model: turning what the reader selected into what the engine writes into the
//! PDF. No Pdfium here (ADR-0004); PDFium draws the appearance (ADR-0005).

use engine::Highlight;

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
        quads,
        color,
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
}
