//! The highlight annotations a page already has: listed to be pointed at, and to be removed.

use pdfium_render::prelude::*;

use crate::geometry;

/// One highlight annotation in a page.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// Its place among the page's annotations, good until the file is written again.
    pub index: u32,
    /// The boxes it covers, placed like [`SearchHit::rects`](crate::SearchHit::rects).
    pub rects: Vec<(f32, f32, f32, f32)>,
    /// Whether it carries a written note.
    pub noted: bool,
}

/// The page's highlights, in the order they are drawn.
pub(crate) fn page_marks(page: &PdfPage) -> Vec<Mark> {
    (0..page.annotations().len())
        .filter_map(|index| mark_at(page, index))
        .collect()
}

/// The annotation at `index`, if it is a highlight.
pub(crate) fn mark_at(page: &PdfPage, index: usize) -> Option<Mark> {
    let annotation = page.annotations().get(index).ok()?;
    if !matches!(annotation, PdfPageAnnotation::Highlight(_)) {
        return None;
    }
    // Not one that cannot be seen, nor one its file says is not to be deleted.
    if annotation.is_hidden()
        || annotation.is_printable_but_not_viewable()
        || annotation.is_locked()
    {
        return None;
    }
    let quads = annotation.attachment_points();
    let mut rects: Vec<_> = (0..quads.len())
        .filter_map(|i| geometry::shown_rect(page, quads.get(i).ok()?.to_rect()))
        .collect();
    // A highlight should have quads; one without still has its own box.
    if rects.is_empty() {
        let bounds = annotation.bounds().ok();
        rects.extend(bounds.and_then(|b| geometry::shown_rect(page, b)));
    }
    Some(Mark {
        index: index as u32,
        rects,
        noted: annotation.contents().is_some_and(|text| !text.is_empty()),
    })
}
