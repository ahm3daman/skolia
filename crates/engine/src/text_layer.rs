//! Words an OCR program read, written into their pages so that they can be selected and found but
//! not seen (ADR-0017).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use pdfium_render::prelude::*;

use crate::annots::{place, save_error};
use crate::{render, text, EngineError};

/// Tesseract's `pdf.ttf`: one empty glyph, half as wide as it is high, standing on the baseline.
const FONT: &[u8] = include_bytes!("../assets/pdf.ttf");
/// The width of any letter in it at size 1, where it is 1 high.
const LETTER: f32 = 0.5;

/// Tells readers which letter each code is: the codes are UTF-16 as they are.
const TO_UNICODE: &str = "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\n\
endcodespacerange\n1 beginbfrange\n<0000> <FFFF> <0000>\nendbfrange\nendcmap\n\
CMapName currentdict /CMap defineresource pop\nend\nend\n";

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
    // Every code is drawn as glyph 1, the empty one.
    let glyphs = [0, 1].repeat(1 << 16);
    let fonts = document.fonts_mut();
    let font = fonts
        .load_cid_type2_from_bytes(FONT, TO_UNICODE, &glyphs)
        .map_err(save_error)?;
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
    for piece in words.iter().flat_map(pieces) {
        let Some([a, b, c, d, e, f]) =
            fit(LETTER * units(&piece.text), &piece).map(|m| then(m, to_page))
        else {
            continue;
        };
        let mut object =
            PdfPageTextObject::new(document, "", font, PdfPoints::new(1.0)).map_err(save_error)?;
        // Not `set_text`, which with this font loses every letter outside Latin-1.
        let codes: Vec<u32> = piece.text.encode_utf16().map(u32::from).collect();
        object.set_charcodes(&codes).map_err(save_error)?;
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

/// How many letters wide `text` is in the font, but for the space after it.
fn units(text: &str) -> f32 {
    text.trim_end().encode_utf16().count() as f32
}

/// `word` with the punctuation at either end apart, which is printed about half as wide as
/// letters are. In the font all are as wide, so in one piece the full stop would push the letters
/// before it to the left.
fn pieces(word: &Word) -> Vec<Word> {
    const NARROW: &[char] = &[
        '.', ',', ';', ':', '!', '\'', '"', '‘', '’', '“', '”', '(', ')', '[', ']', '-',
    ];
    let shown = word.text.trim_end();
    let before = shown.len() - shown.trim_start_matches(NARROW).len();
    let after = shown.trim_end_matches(NARROW).len();
    if before >= after {
        return vec![word.clone()];
    }
    // The space goes with whatever comes last.
    let after = if after == shown.len() {
        word.text.len()
    } else {
        after
    };
    let parts = [
        (&word.text[..before], 0.5),
        (&word.text[before..after], 1.0),
        (&word.text[after..], 0.5),
    ];
    let whole: f32 = parts.iter().map(|(text, wide)| units(text) * wide).sum();
    let along = (word.end.0 - word.start.0, word.end.1 - word.start.1);
    let mut done = 0.0;
    let mut out = Vec::new();
    for (text, wide) in parts.into_iter().filter(|(text, _)| !text.is_empty()) {
        let from = done / whole;
        done += units(text) * wide;
        let to = done / whole;
        let at = |(x, y): (f32, f32), share: f32| (x + along.0 * share, y + along.1 * share);
        out.push(Word {
            text: text.to_owned(),
            start: at(word.start, from),
            end: at(word.start, to),
            top: at(word.top, from),
        });
    }
    out
}

/// The matrix that lays a box `wide` and 1 high over the word's; `None` if either has no size.
fn fit(wide: f32, word: &Word) -> Option<[f32; 6]> {
    let (x, y) = word.start;
    let along = ((word.end.0 - x) / wide, (word.end.1 - y) / wide);
    let up = (word.top.0 - x, word.top.1 - y);
    let matrix = [along.0, along.1, up.0, up.1, x, y];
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
