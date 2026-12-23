//! Squares, and what they share with the text marks.

use pdfium_render::prelude::*;

use super::{place, save_error, Unfinished, CREATOR};
use crate::ffi::Finish;
use crate::{EngineError, Rect};

/// One rectangle outline to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Square {
    pub page_index: u32,
    pub rect: Rect,
    pub color: [u8; 3],
    /// The line's width, in points.
    pub width: f32,
}

pub(super) fn add_square(page: &mut PdfPage, square: &Square) -> Result<Unfinished, EngineError> {
    let (bounds, _) = place(page, square.rect)?;
    dress(
        &mut page
            .annotations_mut()
            .create_square_annotation()
            .map_err(save_error)?,
        bounds,
        square.color,
    )?;
    Ok(Unfinished {
        page_index: square.page_index,
        annot_index: page.annotations().len() - 1,
        finish: Finish::Border(square.width),
    })
}

/// Gives a new text mark or square its colour, box and the usual entries.
pub(super) fn dress(
    annotation: &mut impl PdfPageAnnotationCommon,
    bounds: PdfRect,
    [r, g, b]: [u8; 3],
) -> Result<(), EngineError> {
    // Before anything draws the page: the colour is fixed once there is an appearance.
    annotation
        .set_stroke_color(PdfColor::new(r, g, b, 255))
        .map_err(save_error)?;
    annotation.set_bounds(bounds).map_err(save_error)?;
    annotation.set_creator(CREATOR).map_err(save_error)?;
    annotation.set_is_printed(true).map_err(save_error)
}

/// The lowest and highest corner of `points`, if there are any.
pub(super) fn span(points: impl Iterator<Item = (f32, f32)>) -> Option<((f32, f32), (f32, f32))> {
    points.map(|p| (p, p)).reduce(|(low, high), (p, _)| {
        (
            (low.0.min(p.0), low.1.min(p.1)),
            (high.0.max(p.0), high.1.max(p.1)),
        )
    })
}
