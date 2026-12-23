//! Words an OCR program read, written into their pages so that they can be selected and found but
//! not seen (ADR-0017).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use pdfium_render::prelude::*;

use crate::annots::{place, save_error};
use crate::{render, text, EngineError};

/// The only place that names the font. An empty font that holds every letter is still the owner's
/// to decide (ADR-0017); with it, `holds` goes too.
const FONT: PdfFontBuiltin = PdfFontBuiltin::Helvetica;

/// What stands for a letter the font does not hold.
const LOST: char = '?';

/// Whether `letter` can be written into a page, and is not to be lost.
pub fn holds(letter: char) -> bool {
    matches!(letter, ' '..='~' | '\u{A1}'..='\u{FF}') && letter != '\u{AD}'
        // The rest of the Windows Latin alphabet, which the font is written in.
        || "€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ".contains(letter)
}

/// How far a long piece of work has come, and whether it is to stop.
#[derive(Debug, Default)]
pub struct Progress {
    pub done: AtomicU32,
    pub cancel: AtomicBool,
}

impl Progress {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// One word and where it is printed, in points from the bottom-left of the page as displayed.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    /// Ends in a space if another word follows on its line: readers otherwise guess one from the
    /// gap, and often miss it.
    pub text: String,
    /// The bottom corners of its box, where it starts and where it ends.
    pub start: (f32, f32),
    pub end: (f32, f32),
    /// The top corner above `start`.
    pub top: (f32, f32),
}

/// The words of one page, in reading order.
#[derive(Debug, Clone, PartialEq)]
pub struct PageWords {
    pub page_index: u32,
    pub words: Vec<Word>,
}

/// Words to write into pages that have no text.
#[derive(Debug, Clone)]
pub struct TextLayer {
    pub pages: Vec<PageWords>,
    /// Counts the pages written; a cancelled one leaves the file as it was.
    pub progress: Arc<Progress>,
}

/// Writes `layer` into `document`, calling `between` after each page.
pub(crate) fn add(
    document: &mut PdfDocument,
    layer: &TextLayer,
    mut between: impl FnMut(),
) -> Result<(), EngineError> {
    let font = document.fonts_mut().new_built_in(FONT);
    for PageWords { page_index, words } in &layer.pages {
        if layer.progress.cancelled() {
            return Err(EngineError::Cancelled);
        }
        let mut page = document
            .pages()
            .get(*page_index as PdfPageIndex)
            .map_err(save_error)?;
        page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
        // Asked again here, so that no page can ever get its words twice.
        if !text::has_text(&page).map_err(save_error)? {
            add_words(document, &mut page, font, words)?;
        }
        layer.progress.done.fetch_add(1, Ordering::Relaxed);
        between();
    }
    Ok(())
}

fn add_words<'a>(
    document: &PdfDocument<'a>,
    page: &mut PdfPage<'a>,
    font: PdfFontToken,
    words: &[Word],
) -> Result<(), EngineError> {
    let (width, height) = render::effective_size(page);
    let (_, to_page) = place(page, (0.0, 0.0, width, height))?;
    let mut written = false;
    for word in words {
        let letters = word.text.chars();
        let letters: String = letters.map(|c| if holds(c) { c } else { LOST }).collect();
        if letters.trim().is_empty() {
            continue;
        }
        let mut object = PdfPageTextObject::new(document, letters, font, PdfPoints::new(1.0))
            .map_err(save_error)?;
        let natural = object.bounds().map_err(save_error)?;
        let face = object.font();
        let one = PdfPoints::new(1.0);
        let natural = Natural {
            left: natural.left().value,
            right: natural.right().value,
            bottom: face.descent(one).map_err(save_error)?.value,
            top: face.ascent(one).map_err(save_error)?.value,
        };
        drop(face);
        let Some([a, b, c, d, e, f]) = fit(&natural, word).map(|m| then(m, to_page)) else {
            continue;
        };
        object
            .set_render_mode(PdfPageTextRenderMode::Invisible)
            .map_err(save_error)?;
        object.transform(a, b, c, d, e, f).map_err(save_error)?;
        page.objects_mut()
            .add_text_object(object)
            .map_err(save_error)?;
        written = true;
    }
    if written {
        page.regenerate_content().map_err(save_error)?;
    }
    Ok(())
}

/// The box of a word at size 1: as wide as it comes, and as high as the font.
struct Natural {
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
}

/// The matrix that lays `natural` over the word's box; `None` if either has no size.
fn fit(natural: &Natural, word: &Word) -> Option<[f32; 6]> {
    let (wide, high) = (natural.right - natural.left, natural.top - natural.bottom);
    let (x, y) = word.start;
    let along = ((word.end.0 - x) / wide, (word.end.1 - y) / wide);
    let up = ((word.top.0 - x) / high, (word.top.1 - y) / high);
    let matrix = [
        along.0,
        along.1,
        up.0,
        up.1,
        x - along.0 * natural.left - up.0 * natural.bottom,
        y - along.1 * natural.left - up.1 * natural.bottom,
    ];
    let flat = (along.0 * up.1 - along.1 * up.0).abs() < 1e-6;
    (matrix.iter().all(|v| v.is_finite()) && !flat).then_some(matrix)
}

/// `first`, then `second`.
fn then([a, b, c, d, e, f]: [f32; 6], second: [f32; 6]) -> [f32; 6] {
    let [p, q, r, s, t, u] = second;
    [
        a * p + b * r,
        a * q + b * s,
        c * p + d * r,
        c * q + d * s,
        e * p + f * r + t,
        e * q + f * s + u,
    ]
}

#[cfg(test)]
mod tests;
