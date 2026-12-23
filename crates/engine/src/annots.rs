//! The changes a save can make to a page's annotations: highlights, underlines, strike-outs,
//! sticky comments, text boxes, squares and ink. `save` writes the result to disk.

use std::collections::BTreeSet;

use chrono::Utc;
use pdfium_render::prelude::*;

use crate::ffi::Finish;
use crate::{geometry, marks, EngineError, Mark, MarkKind, TextLayer};

mod ink;
mod shapes;

pub(crate) use ink::set_hidden;
pub use ink::{InkStroke, Piece};
pub use shapes::Square;
use shapes::{add_square, dress, span};

/// The corners of one highlighted run, as displayed (points from the page's bottom-left): top
/// left, top right, bottom left, bottom right.
pub type Quad = [(f32, f32); 4];

/// `(left, bottom, right, top)` on the page as displayed, in points from its bottom-left.
pub type Rect = (f32, f32, f32, f32);

/// How a run of text is marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Markup {
    Highlight,
    Underline,
    StrikeOut,
}

/// One highlight, underline or strike-out annotation to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Highlight {
    pub page_index: u32,
    pub style: Markup,
    pub quads: Vec<Quad>,
    pub color: [u8; 3],
    /// The comment on the highlighted words; empty for none.
    pub note: String,
    /// Content-stream operators that draw an underline or strike-out (ADR-0007), in the space of
    /// the box around its quads: points from its bottom-left, upright as displayed. Empty for a
    /// highlight, which Pdfium draws (ADR-0005).
    pub appearance: String,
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
    AddSquare(Square),
    /// Pen strokes put on their pages, and others taken off them by name.
    Ink {
        add: Vec<InkStroke>,
        remove: Vec<(u32, String)>,
    },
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
    /// Invisible words for pages that have none: the one change to a page's own content.
    AddText(TextLayer),
}

impl Change {
    /// The pages it alters.
    pub fn pages(&self) -> BTreeSet<u32> {
        match self {
            Change::Add(highlights) => highlights.iter().map(|h| h.page_index).collect(),
            Change::AddNote(Note { page_index, .. })
            | Change::AddTextBox(TextBox { page_index, .. })
            | Change::AddSquare(Square { page_index, .. })
            | Change::EditNote { page_index, .. }
            | Change::EditTextBox {
                new: TextBox { page_index, .. },
                ..
            }
            | Change::Move { page_index, .. }
            | Change::Remove { page_index, .. } => BTreeSet::from([*page_index]),
            Change::Ink { add, remove } => {
                let added = add.iter().map(|stroke| stroke.page_index);
                added.chain(remove.iter().map(|(page, _)| *page)).collect()
            }
            Change::AddText(layer) => layer.pages.iter().map(|p| p.page_index).collect(),
        }
    }
}

/// What is left to do to an annotation, which takes a second pass over the saved bytes (see
/// [`crate::ffi`]).
pub(crate) struct Unfinished {
    pub page_index: u32,
    pub annot_index: usize,
    pub finish: Finish,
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
) -> Result<Vec<Unfinished>, EngineError> {
    match change {
        Change::Add(highlights) => {
            let mut unfinished = Vec::new();
            for highlight in highlights.iter().filter(|h| h.page_index == page_index) {
                unfinished.extend(add_markup(page, highlight)?);
            }
            draw(page)?;
            return Ok(unfinished);
        }
        // Not drawn yet: the line width comes first.
        Change::AddSquare(square) => return Ok(vec![add_square(page, square)?]),
        Change::Ink { add, remove } => return ink::apply(page, page_index, add, remove),
        Change::AddNote(note) => {
            add_note(page, note)?;
            draw(page)?;
        }
        Change::AddTextBox(new) => return Ok(vec![add_text_box(page, new)?]),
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
        Change::EditTextBox { mark, new } => return Ok(vec![edit_text_box(page, mark, new)?]),
        Change::Move { mark, to, .. } => {
            let (bounds, _) = place(page, *to)?;
            let mut annotation = listed(page, mark, mark.kind)?;
            annotation.set_bounds(bounds).map_err(save_error)?;
            annotation
                .set_modification_date(Utc::now())
                .map_err(save_error)?;
        }
        Change::Remove { mark, .. } => remove(page, mark)?,
        // No annotation: `text_layer` writes it.
        Change::AddText(_) => {}
    }
    Ok(Vec::new())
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
pub(crate) fn place(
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

fn add_text_box(page: &mut PdfPage, new: &TextBox) -> Result<Unfinished, EngineError> {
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

fn edit_text_box(
    page: &mut PdfPage,
    mark: &Mark,
    new: &TextBox,
) -> Result<Unfinished, EngineError> {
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

fn lettering(new: &TextBox, annot_index: usize, matrix: [f32; 6]) -> Unfinished {
    Unfinished {
        page_index: new.page_index,
        annot_index,
        finish: Finish::Lettering(upright(&new.appearance, matrix)),
    }
}

/// `drawing`, made for a box as displayed, as a stream in the page's content space.
fn upright(drawing: &str, [a, b, c, d, e, f]: [f32; 6]) -> String {
    format!("q {a} {b} {c} {d} {e} {f} cm\n{drawing}Q\n")
}

/// The annotation `mark` points at, if it is still there as listed and is a `kind`.
fn listed<'a>(
    page: &mut PdfPage<'a>,
    mark: &Mark,
    kind: MarkKind,
) -> Result<PdfPageAnnotation<'a>, EngineError> {
    let index = mark.index as usize;
    // A sticky note with no appearance was listed as drawing its page left it, 20 pt square, so
    // the page is drawn before the two are compared.
    if mark.kind == MarkKind::Comment {
        draw(page)?;
    }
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

fn add_markup(
    page: &mut PdfPage,
    highlight: &Highlight,
) -> Result<Option<Unfinished>, EngineError> {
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
    let Some((low, high)) = span(quads.iter().flatten().copied()) else {
        return Ok(None);
    };
    let bounds = PdfRect::new_from_values(low.1, low.0, high.1, high.0);

    // The three differ only in their type, and `pdfium-render` has no trait for their quads.
    macro_rules! create {
        ($kind:ident) => {{
            let mut annotation = page.annotations_mut().$kind().map_err(save_error)?;
            dress(&mut annotation, bounds, highlight.color)?;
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
        }};
    }
    match highlight.style {
        Markup::Highlight => create!(create_highlight_annotation),
        Markup::Underline => create!(create_underline_annotation),
        Markup::StrikeOut => create!(create_strikeout_annotation),
    }
    if highlight.appearance.is_empty() {
        return Ok(None);
    }
    let shown = span(highlight.quads.iter().flatten().copied());
    let Some(((left, bottom), (right, top))) = shown else {
        return Ok(None);
    };
    let (_, matrix) = place(page, (left, bottom, right, top))?;
    Ok(Some(Unfinished {
        page_index: highlight.page_index,
        annot_index: page.annotations().len() - 1,
        finish: Finish::Lines(upright(&highlight.appearance, matrix)),
    }))
}
