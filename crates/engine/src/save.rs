//! Adding and removing highlights in a PDF: the only code that changes a user's file. The new
//! version is written beside it and renamed over it, so the file is always the old one or the new
//! one.

use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use pdfium_render::prelude::*;

use crate::{geometry, marks, DocHandle, EngineError, Mark};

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

/// What a save does to the file.
#[derive(Debug, Clone)]
pub enum Change {
    Add(Vec<Highlight>),
    /// Takes away one highlight, as it was listed with its rendered page.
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
            Change::Remove { page_index, .. } => BTreeSet::from([*page_index]),
        }
    }
}

const TEMP: &str = ".skolia.tmp";
const BACKUP: &str = ".skolia.bak";

/// Writes `change` into the file at `path`, then reloads it as `doc`. On failure the file is as
/// it was and `doc` stays usable, except for [`EngineError::SavedNotReopened`].
pub(crate) fn save<'a>(
    pdfium: &'a Pdfium,
    documents: &mut HashMap<DocHandle, PdfDocument<'a>>,
    doc: DocHandle,
    path: &Path,
    change: &Change,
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
    let written = write_copy(pdfium, &target, &temp, change)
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

/// Writes `from` with `change` made to `to`, flushed to disk and checked to open.
fn write_copy(pdfium: &Pdfium, from: &Path, to: &Path, change: &Change) -> Result<(), EngineError> {
    let document = pdfium.load_pdf_from_file(from, None).map_err(save_error)?;
    let pages = document.pages().len();
    for index in change.pages() {
        let mut page = document
            .pages()
            .get(index as PdfPageIndex)
            .map_err(save_error)?;
        // The page's own content must be left exactly as it is.
        page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
        match change {
            Change::Add(highlights) => {
                for highlight in highlights.iter().filter(|h| h.page_index == index) {
                    add(&mut page, highlight)?;
                }
                // Pdfium writes an annotation's appearance when its page is drawn (ADR-0005).
                page.render_with_config(&PdfRenderConfig::new().set_target_width(100))
                    .map_err(save_error)?;
            }
            Change::Remove { mark, .. } => remove(&mut page, mark)?,
        }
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

fn remove(page: &mut PdfPage, mark: &Mark) -> Result<(), EngineError> {
    let index = mark.index as usize;
    // Only what was pointed at: an old request must never take away something else.
    if marks::mark_at(page, index).as_ref() != Some(mark) {
        return Err(EngineError::Save(
            "that highlight is no longer there".into(),
        ));
    }
    let annotations = page.annotations_mut();
    let mut annotation = annotations.get(index).map_err(save_error)?;
    // A pop-up or a reply that points at the highlight keeps it in the saved file, so its note
    // is emptied first.
    // shortcut: a formatted copy of the note (`/RC`, as Acrobat writes) and replies stay.
    // pdfium-render can neither clear the one nor find the others; it takes our own FFI.
    if mark.noted {
        annotation.set_contents("").map_err(save_error)?;
    }
    annotations
        .delete_annotation(annotation)
        .map_err(save_error)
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

    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use super::{Change, Highlight};
    use crate::test_support::{build_pdf, build_pdf_with, engine, write_fixture};
    use crate::{DocHandle, EngineHandle, Mark};

    fn marks(handle: &EngineHandle, doc: DocHandle) -> Vec<Mark> {
        handle
            .request_render(doc, 0, 100, None, 0, Arc::new(AtomicBool::new(false)))
            .recv()
            .expect("engine should reply")
            .expect("should render")
            .marks
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_highlight_from_another_reader_is_listed_with_its_note_and_removed_alone() {
        // As another program might write it: no appearance, a note with its pop-up, another
        // annotation first, and after them highlights that are hidden or locked.
        let quads = "/Rect [20 100 120 112] /QuadPoints [20 112 120 112 20 100 120 100]";
        let page = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] /Annots [\
            << /Type /Annot /Subtype /Square /Rect [10 10 40 40] >> 4 0 R 5 0 R 6 0 R 7 0 R] >>";
        let highlight =
            |extra: &str| format!("<< /Type /Annot /Subtype /Highlight {quads} {extra} >>");
        let file = write_fixture(&build_pdf_with(
            &[page.to_string()],
            &[
                highlight("/Contents (SECRETNOTE) /Popup 5 0 R"),
                "<< /Type /Annot /Subtype /Popup /Rect [130 90 190 130] /Parent 4 0 R >>".into(),
                highlight("/F 2"),
                highlight("/F 128"),
            ],
        ));
        let handle = engine();
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");

        let mark = Mark {
            index: 1,
            rects: vec![(20.0, 100.0, 120.0, 112.0)],
            noted: true,
        };
        assert_eq!(marks(&handle, doc), vec![mark.clone()]);

        let change = Change::Remove {
            page_index: 0,
            mark,
        };
        handle
            .save(doc, file.path().to_owned(), change)
            .expect("should remove it");
        assert_eq!(marks(&handle, doc), Vec::new());
        let saved =
            String::from_utf8_lossy(&std::fs::read(file.path()).expect("read")).into_owned();
        assert!(saved.contains("/Square"), "the other annotation stays");
        assert!(!saved.contains("SECRETNOTE"), "the note's text is gone");
        // The backup, which the next open removes.
        handle.open(file.path().to_owned()).expect("should reopen");
    }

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
