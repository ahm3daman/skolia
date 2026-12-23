//! Ink: one annotation a stroke, under the stroke's name, so that it can be taken out again and
//! left out of a page that the app draws it on itself.

use std::collections::HashSet;

use pdfium_render::prelude::*;

use super::{place, save_error, span, Unfinished, CREATOR};
use crate::ffi::Finish;
use crate::EngineError;

/// One piece of a stroke's outline. All turn anticlockwise and are filled as one shape.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Polygon(Vec<(f32, f32)>),
    Circle { center: (f32, f32), radius: f32 },
}

/// One pen stroke to write, its drawing already worked out (ADR-0009). Placed on the page as
/// displayed, in points from its bottom-left.
#[derive(Debug, Clone, PartialEq)]
pub struct InkStroke {
    /// The annotation's name (`/NM`).
    pub id: String,
    pub page_index: u32,
    pub color: [u8; 3],
    pub opacity: f32,
    /// Blended so that what is under it stays dark, as a marker is.
    pub multiply: bool,
    /// The line's widest, in points, for a reader that draws it again.
    pub width: f32,
    /// The centre line, for such a reader and other editors (`/InkList`).
    pub line: Vec<(f32, f32)>,
    pub outline: Vec<Piece>,
}

/// Our ink annotations on `page` that are named in `ids`, by place, last first.
fn named(page: &PdfPage, ids: &HashSet<&str>) -> Vec<usize> {
    (0..page.annotations().len())
        .rev()
        .filter(|&index| {
            page.annotations().get(index).is_ok_and(|a| {
                matches!(a, PdfPageAnnotation::Ink(_))
                    && a.name().is_some_and(|name| ids.contains(name.as_str()))
                    && a.creator().as_deref() == Some(CREATOR)
            })
        })
        .collect()
}

/// Hides, or shows again, our strokes named in `ids`. Only in memory: never saved.
pub(crate) fn set_hidden(page: &PdfPage, ids: &HashSet<String>, hidden: bool) {
    if ids.is_empty() {
        return;
    }
    let ids = ids.iter().map(String::as_str).collect();
    for index in named(page, &ids) {
        // One that cannot be hidden is drawn twice, which is no harm.
        if let Ok(mut annotation) = page.annotations().get(index) {
            let _ = annotation.set_is_hidden(hidden);
        }
    }
}

/// Takes `remove` off `page` and puts `add` on it. A stroke already there under a name to be
/// added is replaced, so that a save made twice (as after a crash) adds nothing twice.
pub(super) fn apply<'a>(
    page: &mut PdfPage<'a>,
    page_index: u32,
    add: &[InkStroke],
    remove: &[(u32, String)],
) -> Result<Vec<Unfinished>, EngineError> {
    let add = || add.iter().filter(|s| s.page_index == page_index);
    let removed = remove.iter().filter(|(page, _)| *page == page_index);
    let gone: HashSet<&str> = removed
        .map(|(_, id)| id.as_str())
        .chain(add().map(|s| s.id.as_str()))
        .collect();
    for index in named(page, &gone) {
        // Through `annotations_mut`, which gives one that does not borrow the page.
        let annotation = page.annotations_mut().get(index).map_err(save_error)?;
        page.annotations_mut()
            .delete_annotation(annotation)
            .map_err(save_error)?;
    }

    let size = (page.width().value, page.height().value);
    let (_, matrix) = place(page, (0.0, 0.0, size.0, size.1))?;
    add().map(|stroke| create(page, stroke, matrix)).collect()
}

/// `stroke` moved from the page as displayed into its content space.
fn placed(stroke: &InkStroke, [a, b, c, d, e, f]: [f32; 6]) -> InkStroke {
    let at = |&(x, y): &(f32, f32)| (a * x + c * y + e, b * x + d * y + f);
    InkStroke {
        line: stroke.line.iter().map(at).collect(),
        outline: stroke
            .outline
            .iter()
            .map(|piece| match piece {
                Piece::Polygon(points) => Piece::Polygon(points.iter().map(at).collect()),
                // A page turns by quarter turns only, which leaves a circle a circle.
                Piece::Circle { center, radius } => Piece::Circle {
                    center: at(center),
                    radius: *radius,
                },
            })
            .collect(),
        ..stroke.clone()
    }
}

fn create(
    page: &mut PdfPage,
    stroke: &InkStroke,
    matrix: [f32; 6],
) -> Result<Unfinished, EngineError> {
    let stroke = placed(stroke, matrix);
    let corners = stroke.outline.iter().flat_map(|piece| match piece {
        Piece::Polygon(points) => points.clone(),
        Piece::Circle { center, radius } => vec![
            (center.0 - radius, center.1 - radius),
            (center.0 + radius, center.1 + radius),
        ],
    });
    let (low, high) =
        span(corners).ok_or_else(|| EngineError::Save("there is nothing to draw".into()))?;
    let [r, g, b] = stroke.color;
    let alpha = (stroke.opacity * 255.0).round() as u8;
    let mut annotation = page
        .annotations_mut()
        .create_ink_annotation()
        .map_err(save_error)?;
    annotation
        .set_stroke_color(PdfColor::new(r, g, b, alpha))
        .map_err(save_error)?;
    annotation
        .set_bounds(PdfRect::new_from_values(low.1, low.0, high.1, high.0))
        .map_err(save_error)?;
    annotation.set_creator(CREATOR).map_err(save_error)?;
    annotation.set_is_printed(true).map_err(save_error)?;
    Ok(Unfinished {
        page_index: stroke.page_index,
        annot_index: page.annotations().len() - 1,
        finish: Finish::Ink(Box::new(stroke)),
    })
}
