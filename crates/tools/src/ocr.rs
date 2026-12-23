//! Reading the pages of a document that have no text (F5.6, ADR-0017). Writing the words into the
//! file is a save like any other, and not done here.

use std::path::Path;
use std::sync::atomic::Ordering;

use engine::{DocHandle, EngineError, EngineHandle, PageWords, Progress, Scan};
use thiserror::Error;

mod page;
mod tesseract;
mod windows_ocr;

/// Why a document could not be read.
#[derive(Debug, Error)]
pub enum OcrError {
    #[error("cancelled")]
    Cancelled,
    /// Neither program can be used, and what to do about it.
    #[error("{0}")]
    Unavailable(String),
    #[error("page {page}: {why}")]
    Page { page: u32, why: String },
}

/// One word and its box in the picture, in pixels: left, top, right, bottom.
#[derive(Debug, Clone, PartialEq)]
struct ReadWord {
    text: String,
    rect: [f32; 4],
}

/// What a program read in one picture.
#[derive(Debug, Default, PartialEq)]
struct Reading {
    /// How far the lines lean clockwise, in degrees. The boxes are those of the picture turned
    /// back by as much about its middle.
    lean: f32,
    lines: Vec<Vec<ReadWord>>,
}

/// A program that reads pictures of English text.
trait Reader {
    /// The longest side of a picture it takes, in pixels.
    fn largest_side(&self) -> u32;
    /// May give up, with an error, once `progress` is cancelled.
    fn read(&self, picture: &Scan, progress: &Progress) -> Result<Reading, String>;
}

/// What was read in a document.
#[derive(Debug, Default)]
pub struct Found {
    /// The pages words were found on.
    pub pages: Vec<PageWords>,
    /// How many pages had text already.
    pub had_text: u32,
    /// How many pages have no text and showed no words either.
    pub empty: u32,
}

/// Windows' own OCR, or where it cannot read English, Tesseract from `tesseract`, its folder.
fn reader(tesseract: &Path) -> Result<Box<dyn Reader>, OcrError> {
    match windows_ocr::WindowsOcr::new() {
        Ok(reader) => Ok(Box::new(reader)),
        Err(why) => match tesseract::Tesseract::new(tesseract) {
            Ok(reader) => Ok(Box::new(reader)),
            Err(also) => Err(OcrError::Unavailable(format!(
                "Windows cannot read English text here ({why}), and neither can Tesseract \
                 ({also}). Add English under Windows Settings, Time & language, Language."
            ))),
        },
    }
}

/// Reads every page of `doc` that has no text, counting the pages in `progress`. Blocks for
/// seconds or minutes, so call it from a worker. `tesseract` is the folder of the program used
/// where Windows has no OCR.
pub fn read_document(
    engine: &EngineHandle,
    doc: DocHandle,
    page_count: u32,
    tesseract: &Path,
    progress: &Progress,
) -> Result<Found, OcrError> {
    read_with(&*reader(tesseract)?, engine, doc, page_count, progress)
}

fn read_with(
    reader: &dyn Reader,
    engine: &EngineHandle,
    doc: DocHandle,
    page_count: u32,
    progress: &Progress,
) -> Result<Found, OcrError> {
    let mut found = Found::default();
    for page_index in 0..page_count {
        if progress.cancelled() {
            return Err(OcrError::Cancelled);
        }
        let failed = |why| OcrError::Page {
            page: page_index + 1,
            why,
        };
        let scan = engine
            .scan(doc, page_index, reader.largest_side())
            .map_err(|e: EngineError| failed(e.to_string()))?;
        match scan {
            None => found.had_text += 1,
            Some(scan) => {
                let words = page::read(reader, scan, progress).map_err(|why| {
                    if progress.cancelled() {
                        OcrError::Cancelled
                    } else {
                        failed(why)
                    }
                })?;
                if words.is_empty() {
                    found.empty += 1;
                } else {
                    found.pages.push(PageWords { page_index, words });
                }
            }
        }
        progress.done.fetch_add(1, Ordering::Relaxed);
    }
    // One set during the last page's other turns may have left it half read.
    if progress.cancelled() {
        return Err(OcrError::Cancelled);
    }
    Ok(found)
}

#[cfg(test)]
mod tests;
