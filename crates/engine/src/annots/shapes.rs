//! Squares and ink, and what they share with the text marks.

use pdfium_render::prelude::*;

use super::{place, save_error, Unfinished, CREATOR};
use crate::ffi::Finish;
use crate::{geometry, EngineError, Rect};

/// One rectangle outline to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Square {
    pub page_index: u32,
    pub rect: Rect,
    pub color: [u8; 3],
    /// The line's width, in points.
    pub width: f32,
}

/// One freehand drawing to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Ink {
    pub page_index: u32,
    /// The points of each stroke, on the page as displayed, in points from its bottom-left.
    pub strokes: Vec<Vec<(f32, f32)>>,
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
        finish: Finish::Pen {
            width: square.width,
            strokes: Vec::new(),
        },
    })
}

pub(super) fn add_ink(page: &mut PdfPage, ink: &Ink) -> Result<Unfinished, EngineError> {
    let strokes: Vec<Vec<(f32, f32)>> = ink
        .strokes
        .iter()
        .filter(|stroke| !stroke.is_empty())
        .map(|stroke| {
            dotted(stroke, ink.width)
                .into_iter()
                .map(|point| {
                    geometry::page_point(page, point)
                        .ok_or_else(|| EngineError::Save("could not place the drawing".into()))
                })
                .collect()
        })
        .collect::<Result<_, _>>()?;
    let (low, high) = span(strokes.iter().flatten().copied())
        .ok_or_else(|| EngineError::Save("there is nothing to draw".into()))?;
    // Room for half the line's width, or its edges are clipped.
    let edge = ink.width / 2.0;
    let bounds = PdfRect::new_from_values(low.1 - edge, low.0 - edge, high.1 + edge, high.0 + edge);
    dress(
        &mut page
            .annotations_mut()
            .create_ink_annotation()
            .map_err(save_error)?,
        bounds,
        ink.color,
    )?;
    Ok(Unfinished {
        page_index: ink.page_index,
        annot_index: page.annotations().len() - 1,
        finish: Finish::Pen {
            width: ink.width,
            strokes,
        },
    })
}

/// `stroke`, or for one that never leaves its spot (a tap) a mark as long as the line is wide: a
/// line with no length paints nothing.
fn dotted(stroke: &[(f32, f32)], width: f32) -> Vec<(f32, f32)> {
    match stroke {
        [first, rest @ ..] if rest.iter().all(|p| p == first) => {
            let (x, y) = *first;
            vec![(x - width / 2.0, y), (x + width / 2.0, y)]
        }
        _ => stroke.to_vec(),
    }
}

/// Gives a new text mark, square or ink annotation its colour, box and the usual entries.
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
