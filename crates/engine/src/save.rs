//! Writing highlights into a PDF: the only code that changes a user's file. The new version is
//! written beside it and renamed over it, so the file is always the old one or the new one.

use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use pdfium_render::prelude::*;

use crate::{geometry, DocHandle, EngineError};

/// The corners of one highlighted run, as displayed (points from the page's bottom-left): top
/// left, top right, bottom left, bottom right.
pub type Quad = [(f32, f32); 4];

/// One highlight annotation to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Highlight {
    pub page_index: u32,
    pub quads: Vec<Quad>,
    pub color: [u8; 3],
}

const TEMP: &str = ".skolia.tmp";
const BACKUP: &str = ".skolia.bak";

/// Writes `highlights` into the file at `path`, then reloads it as `doc`. On failure the file is
/// as it was and `doc` stays usable, except for [`EngineError::SavedNotReopened`].
pub(crate) fn save_highlights<'a>(
    pdfium: &'a Pdfium,
    documents: &mut HashMap<DocHandle, PdfDocument<'a>>,
    doc: DocHandle,
    path: &Path,
    highlights: &[Highlight],
) -> Result<(), EngineError> {
    if !documents.contains_key(&doc) {
        return Err(EngineError::UnknownDocument);
    }
    // A link to the file must stay a link: replace what it points at.
    let target = fs::canonicalize(path).map_err(save_error)?;
    let permissions = fs::metadata(&target).map_err(save_error)?.permissions();
    if permissions.readonly() {
        return Err(EngineError::Save("the file is read-only".into()));
    }
    let temp = beside(&target, TEMP);
    let written = write_copy(pdfium, &target, &temp, highlights)
        .and_then(|()| back_up(&target).map_err(save_error));
    if let Err(e) = written {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }

    // Windows will not replace a file Pdfium still has open.
    documents.remove(&doc);
    let renamed = fs::rename(&temp, &target).map_err(save_error);
    if renamed.is_err() {
        let _ = fs::remove_file(&temp);
    }
    let reloaded = pdfium
        .load_pdf_from_file(&target, None)
        .map(|document| {
            documents.insert(doc, document);
        })
        .map_err(|e| EngineError::SavedNotReopened(e.to_string()));
    // In this order: if the rename failed, nothing was saved whatever the reload says.
    renamed.and(reloaded)
}

/// Removes the backup of an earlier save, once the file has opened successfully again.
pub(crate) fn discard_backup(path: &Path) {
    if let Ok(target) = fs::canonicalize(path) {
        let _ = fs::remove_file(beside(&target, BACKUP));
    }
}

fn save_error(e: impl std::fmt::Display) -> EngineError {
    EngineError::Save(e.to_string())
}

/// `file` with `suffix` added to its whole name.
fn beside(file: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(file);
    name.push(suffix);
    PathBuf::from(name)
}

/// Keeps the file as it was before the first save since it was opened.
fn back_up(file: &Path) -> io::Result<()> {
    let backup = beside(file, BACKUP);
    if backup.exists() {
        return Ok(());
    }
    // Copied under another name first, so a half-written backup is never taken for a whole one.
    let part = beside(&backup, TEMP);
    let copied = fs::copy(file, &part)
        .and_then(|_| OpenOptions::new().write(true).open(&part)?.sync_all())
        .and_then(|()| fs::rename(&part, &backup));
    if copied.is_err() {
        let _ = fs::remove_file(&part);
    }
    copied
}

/// Writes `from` plus `highlights` to `to`, flushed to disk and checked to open.
fn write_copy(
    pdfium: &Pdfium,
    from: &Path,
    to: &Path,
    highlights: &[Highlight],
) -> Result<(), EngineError> {
    let document = pdfium.load_pdf_from_file(from, None).map_err(save_error)?;
    let pages = document.pages().len();
    let touched: BTreeSet<u32> = highlights.iter().map(|h| h.page_index).collect();
    for index in touched {
        let mut page = document
            .pages()
            .get(index as PdfPageIndex)
            .map_err(save_error)?;
        // The page's own content must be left exactly as it is.
        page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
        for highlight in highlights.iter().filter(|h| h.page_index == index) {
            add(&mut page, highlight)?;
        }
        // Pdfium writes an annotation's appearance when its page is drawn (ADR-0005).
        page.render_with_config(&PdfRenderConfig::new().set_target_width(100))
            .map_err(save_error)?;
    }

    // Through memory: Pdfium does not report a failed write of its last block.
    let bytes = document.save_to_bytes().map_err(save_error)?;
    let mut file = File::create(to).map_err(save_error)?;
    file.write_all(&bytes).map_err(save_error)?;
    file.sync_all().map_err(save_error)?;
    drop(file);

    let reopened = pdfium.load_pdf_from_file(to, None).map_err(save_error)?;
    if reopened.pages().len() != pages {
        return Err(EngineError::Save("the written file lost pages".into()));
    }
    Ok(())
}

fn add(page: &mut PdfPage, highlight: &Highlight) -> Result<(), EngineError> {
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
    // Not the Windows user name: it would travel with the file.
    annotation.set_creator("Skolia").map_err(save_error)?;
    annotation.set_is_printed(true).map_err(save_error)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::Highlight;
    use crate::test_support::{build_pdf, engine, write_fixture};

    #[test]
    #[ignore = "timing; run with --release --nocapture"]
    fn times_a_save_in_a_long_large_document() {
        // 500 pages, about 50 MB: each carries 100 kB that the save has to write out again.
        let page = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] /Padding ({}) >>",
            "x".repeat(100_000)
        );
        let file = write_fixture(&build_pdf(&vec![page; 500]));
        let handle = engine();
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");
        let highlight = Highlight {
            page_index: 250,
            quads: vec![[(10.0, 30.0), (90.0, 30.0), (10.0, 20.0), (90.0, 20.0)]],
            color: [255, 224, 120],
        };
        let start = Instant::now();
        handle
            .save_highlights(doc, file.path().to_owned(), vec![highlight])
            .expect("should save");
        println!("saved a highlight in {:?}", start.elapsed());
        // The backup, which the next open removes.
        handle.open(file.path().to_owned()).expect("should reopen");
    }
}
