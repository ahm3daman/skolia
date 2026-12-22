//! The changes a save can make to a page's annotations: highlights, sticky comments and text
//! boxes. `save` writes the result to disk.

use std::collections::BTreeSet;

use chrono::Utc;
use pdfium_render::prelude::*;

use crate::{geometry, marks, EngineError, Mark, MarkKind};

/// The corners of one highlighted run, as displayed (points from the page's bottom-left): top
/// left, top right, bottom left, bottom right.
pub type Quad = [(f32, f32); 4];

/// `(left, bottom, right, top)` on the page as displayed, in points from its bottom-left.
pub type Rect = (f32, f32, f32, f32);

/// One highlight annotation to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Highlight {
    pub page_index: u32,
    pub quads: Vec<Quad>,
    pub color: [u8; 3],
    /// The comment on the highlighted words; empty for none.
    pub note: String,
}

/// One sticky comment to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub page_index: u32,
    /// Where its icon goes.
    pub rect: Rect,
    pub text: String,
}

/// One text box to write, with its lettering already drawn (ADR-0006).
#[derive(Debug, Clone, PartialEq)]
pub struct TextBox {
    pub page_index: u32,
    pub rect: Rect,
    pub text: String,
    /// Content-stream operators that draw the text, in the box's own space: points from its
    /// bottom-left, upright as displayed.
    pub appearance: String,
}

/// What a save does to the file. A [`Mark`] is an annotation as it was listed with its rendered
/// page; one that has changed since is left alone.
#[derive(Debug, Clone)]
pub enum Change {
    Add(Vec<Highlight>),
    AddNote(Note),
    AddTextBox(TextBox),
    /// New words for a comment, whether a sticky note's or a highlight's; empty takes a
    /// highlight's comment off it.
    EditNote {
        page_index: u32,
        mark: Mark,
        text: String,
    },
    /// One of Skolia's text boxes, drawn again with new words and perhaps in a new size.
    EditTextBox {
        mark: Mark,
        new: TextBox,
    },
    /// A comment or text box put elsewhere, the same size.
    Move {
        page_index: u32,
        mark: Mark,
        to: Rect,
    },
    Remove {
        page_index: u32,
        mark: Mark,
    },
}

impl Change {
    /// The pages it alters.
    pub fn pages(&self) -> BTreeSet<u32> {
        match self {
            Change::Add(highlights) => highlights.iter().map(|h| h.page_index).collect(),
            Change::AddNote(Note { page_index, .. })
            | Change::AddTextBox(TextBox { page_index, .. })
            | Change::EditNote { page_index, .. }
            | Change::EditTextBox {
                new: TextBox { page_index, .. },
                ..
            }
            | Change::Move { page_index, .. }
            | Change::Remove { page_index, .. } => BTreeSet::from([*page_index]),
        }
    }
}

/// An appearance still to be attached to an annotation, which takes a second pass over the saved
/// bytes (see [`crate::ffi`]).
pub(crate) struct Lettering {
    pub page_index: u32,
    pub annot_index: usize,
    pub stream: String,
}

/// The sticky comment's colour.
const NOTE_COLOR: PdfColor = PdfColor::new(255, 214, 10, 255);
/// Not the Windows user name: it would travel with the file.
pub(crate) const CREATOR: &str = "Skolia";

pub(crate) fn save_error(e: impl std::fmt::Display) -> EngineError {
    EngineError::Save(e.to_string())
}

/// Makes the part of `change` that concerns `page`.
pub(crate) fn apply(
    page: &mut PdfPage,
    page_index: u32,
    change: &Change,
) -> Result<Option<Lettering>, EngineError> {
    match change {
        Change::Add(highlights) => {
            for highlight in highlights.iter().filter(|h| h.page_index == page_index) {
                add_highlight(page, highlight)?;
            }
            draw(page)?;
        }
        Change::AddNote(note) => {
            add_note(page, note)?;
            draw(page)?;
        }
        Change::AddTextBox(new) => return add_text_box(page, new).map(Some),
        Change::EditNote { mark, text, .. } => {
            // shortcut: Acrobat's formatted copy (`/RC`) stays and may still show the old words;
            // clearing it needs our own FFI, when one is written for removal too.
            // Never a text box, whose words are also drawn.
            let kind = match mark.kind {
                MarkKind::Highlight => MarkKind::Highlight,
                _ => MarkKind::Comment,
            };
            let mut annotation = listed(page, mark, kind)?;
            annotation
                .set_contents(&line_breaks(text))
                .map_err(save_error)?;
            annotation
                .set_modification_date(Utc::now())
                .map_err(save_error)?;
        }
        Change::EditTextBox { mark, new } => return edit_text_box(page, mark, new).map(Some),
        Change::Move { mark, to, .. } => {
            let (bounds, _) = place(page, *to)?;
            let mut annotation = listed(page, mark, mark.kind)?;
            annotation.set_bounds(bounds).map_err(save_error)?;
            annotation
                .set_modification_date(Utc::now())
                .map_err(save_error)?;
        }
        Change::Remove { mark, .. } => remove(page, mark)?,
    }
    Ok(None)
}

/// Pdfium writes an annotation's appearance when its page is drawn (ADR-0005).
fn draw(page: &PdfPage) -> Result<(), EngineError> {
    page.render_with_config(&PdfRenderConfig::new().set_target_width(100))
        .map(drop)
        .map_err(save_error)
}

/// PDF readers expect a carriage return between the lines of an annotation's text.
fn line_breaks(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r")
}

/// `rect` in the page's content space, with the `cm` matrix that takes a drawing made for the
/// displayed box (origin at its bottom-left) there, however the page is turned or cropped.
fn place(
    page: &PdfPage,
    (left, bottom, right, top): Rect,
) -> Result<(PdfRect, [f32; 6]), EngineError> {
    let point = |x, y| {
        geometry::page_point(page, (x, y))
            .ok_or_else(|| EngineError::Save("could not place it on the page".into()))
    };
    let origin = point(left, bottom)?;
    let across = point(right, bottom)?;
    let up = point(left, top)?;
    let far = point(right, top)?;
    // A page turns by quarter turns only, so each step is -1, 0 or 1.
    let step = |to: f32, from: f32, length: f32| (to - from) / length.max(f32::EPSILON);
    let matrix = [
        step(across.0, origin.0, right - left).round(),
        step(across.1, origin.1, right - left).round(),
        step(up.0, origin.0, top - bottom).round(),
        step(up.1, origin.1, top - bottom).round(),
        origin.0,
        origin.1,
    ];
    let bounds = PdfRect::new_from_values(
        origin.1.min(far.1),
        origin.0.min(far.0),
        origin.1.max(far.1),
        origin.0.max(far.0),
    );
    Ok((bounds, matrix))
}

fn add_note(page: &mut PdfPage, note: &Note) -> Result<(), EngineError> {
    let (bounds, _) = place(page, note.rect)?;
    let mut annotation = page
        .annotations_mut()
        .create_text_annotation(&line_breaks(&note.text))
        .map_err(save_error)?;
    annotation.set_bounds(bounds).map_err(save_error)?;
    // Before anything draws the page: the colour is fixed once there is an appearance.
    annotation
        .set_stroke_color(NOTE_COLOR)
        .map_err(save_error)?;
    annotation.set_creator(CREATOR).map_err(save_error)?;
    annotation.set_is_printed(true).map_err(save_error)
}

fn add_text_box(page: &mut PdfPage, new: &TextBox) -> Result<Lettering, EngineError> {
    let (bounds, matrix) = place(page, new.rect)?;
    {
        let mut annotation = page
            .annotations_mut()
            .create_free_text_annotation(&line_breaks(&new.text))
            .map_err(save_error)?;
        annotation.set_bounds(bounds).map_err(save_error)?;
        annotation.set_creator(CREATOR).map_err(save_error)?;
        annotation.set_is_printed(true).map_err(save_error)?;
    }
    Ok(lettering(new, page.annotations().len() - 1, matrix))
}

fn edit_text_box(page: &mut PdfPage, mark: &Mark, new: &TextBox) -> Result<Lettering, EngineError> {
    // Only Skolia's own: drawing another reader's again would change its font and colour.
    if !mark.ours {
        return Err(EngineError::Save(
            "that text box was made in another program".into(),
        ));
    }
    let (bounds, matrix) = place(page, new.rect)?;
    let mut annotation = listed(page, mark, MarkKind::TextBox)?;
    annotation
        .set_contents(&line_breaks(&new.text))
        .map_err(save_error)?;
    annotation.set_bounds(bounds).map_err(save_error)?;
    annotation
        .set_modification_date(Utc::now())
        .map_err(save_error)?;
    Ok(lettering(new, mark.index as usize, matrix))
}

fn lettering(new: &TextBox, annot_index: usize, [a, b, c, d, e, f]: [f32; 6]) -> Lettering {
    Lettering {
        page_index: new.page_index,
        annot_index,
        stream: format!("q {a} {b} {c} {d} {e} {f} cm\n{}Q\n", new.appearance),
    }
}

/// The annotation `mark` points at, if it is still there as listed and is a `kind`.
fn listed<'a>(
    page: &mut PdfPage<'a>,
    mark: &Mark,
    kind: MarkKind,
) -> Result<PdfPageAnnotation<'a>, EngineError> {
    let index = mark.index as usize;
    // Only what was pointed at: an old request must never change something else.
    if mark.kind != kind || marks::mark_at(page, index).as_ref() != Some(mark) {
        return Err(EngineError::Save(
            "that annotation is no longer there".into(),
        ));
    }
    page.annotations_mut().get(index).map_err(save_error)
}

fn remove(page: &mut PdfPage, mark: &Mark) -> Result<(), EngineError> {
    let mut annotation = listed(page, mark, mark.kind)?;
    // A pop-up or a reply that points at the annotation keeps it in the saved file, so its text
    // is emptied first.
    // shortcut: a formatted copy of the text (`/RC`, as Acrobat writes) and replies stay.
    // pdfium-render can neither clear the one nor find the others; it takes our own FFI.
    if !mark.text.is_empty() {
        annotation.set_contents("").map_err(save_error)?;
    }
    page.annotations_mut()
        .delete_annotation(annotation)
        .map_err(save_error)
}

fn add_highlight(page: &mut PdfPage, highlight: &Highlight) -> Result<(), EngineError> {
    let quads: Vec<Quad> = highlight
        .quads
        .iter()
        .map(|quad| {
            let mut corners = *quad;
            for corner in &mut corners {
                *corner = geometry::page_point(page, *corner)
                    .ok_or_else(|| EngineError::Save("could not place the highlight".into()))?;
            }
            Ok(corners)
        })
        .collect::<Result<_, EngineError>>()?;
    let corners = || quads.iter().flatten().copied();
    let Some(first) = corners().next() else {
        return Ok(());
    };
    let (mut low, mut high) = (first, first);
    for (x, y) in corners() {
        low = (low.0.min(x), low.1.min(y));
        high = (high.0.max(x), high.1.max(y));
    }

    let [r, g, b] = highlight.color;
    let mut annotation = page
        .annotations_mut()
        .create_highlight_annotation()
        .map_err(save_error)?;
    // Before anything draws the page: the colour is fixed once there is an appearance.
    annotation
        .set_stroke_color(PdfColor::new(r, g, b, 255))
        .map_err(save_error)?;
    annotation
        .set_bounds(PdfRect::new_from_values(low.1, low.0, high.1, high.0))
        .map_err(save_error)?;
    for [a, b, c, d] in quads {
        annotation
            .attachment_points_mut()
            .create_attachment_point_at_end(PdfQuadPoints::new_from_values(
                a.0, a.1, b.0, b.1, c.0, c.1, d.0, d.1,
            ))
            .map_err(save_error)?;
    }
    if !highlight.note.is_empty() {
        annotation
            .set_contents(&line_breaks(&highlight.note))
            .map_err(save_error)?;
    }
    annotation.set_creator(CREATOR).map_err(save_error)?;
    annotation.set_is_printed(true).map_err(save_error)
}
