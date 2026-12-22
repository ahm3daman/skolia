//! The annotations of a page that Skolia works on: highlights, sticky comments and text boxes,
//! listed to be pointed at, edited, moved and removed.

use pdfium_render::prelude::*;

use crate::{annots, geometry};

/// Which sort of annotation a [`Mark`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    Highlight,
    /// A sticky comment (`Text`).
    Comment,
    /// A text box (`FreeText`).
    TextBox,
}

/// One annotation in a page.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// Its place among the page's annotations, good until the file is written again.
    pub index: u32,
    pub kind: MarkKind,
    /// The boxes it covers, placed like [`SearchHit::rects`](crate::SearchHit::rects).
    pub rects: Vec<(f32, f32, f32, f32)>,
    /// What it says (for a highlight, the note on it), lines parted by `\n`.
    pub text: String,
    /// Whether Skolia made it.
    pub ours: bool,
}

/// The page's marks, in the order they are drawn.
pub(crate) fn page_marks(page: &PdfPage) -> Vec<Mark> {
    (0..page.annotations().len())
        .filter_map(|index| mark_at(page, index))
        .collect()
}

/// The annotation at `index`, if it is one Skolia works on.
pub(crate) fn mark_at(page: &PdfPage, index: usize) -> Option<Mark> {
    let annotation = page.annotations().get(index).ok()?;
    let kind = match annotation {
        PdfPageAnnotation::Highlight(_) => MarkKind::Highlight,
        PdfPageAnnotation::Text(_) => MarkKind::Comment,
        PdfPageAnnotation::FreeText(_) => MarkKind::TextBox,
        _ => return None,
    };
    // Not one that cannot be seen, nor one its file says is not to be deleted.
    if annotation.is_hidden()
        || annotation.is_printable_but_not_viewable()
        || annotation.is_locked()
    {
        return None;
    }
    let mut rects = Vec::new();
    if kind == MarkKind::Highlight {
        let quads = annotation.attachment_points();
        rects.extend(
            (0..quads.len())
                .filter_map(|i| geometry::shown_rect(page, quads.get(i).ok()?.to_rect())),
        );
    }
    // A highlight should have quads; one without still has its own box, as the others do.
    if rects.is_empty() {
        let bounds = annotation.bounds().ok();
        rects.extend(bounds.and_then(|b| geometry::shown_rect(page, b)));
    }
    let text = annotation.contents().unwrap_or_default();
    Some(Mark {
        index: index as u32,
        kind,
        rects,
        text: text.replace("\r\n", "\n").replace('\r', "\n"),
        ours: annotation.creator().as_deref() == Some(annots::CREATOR),
    })
}
