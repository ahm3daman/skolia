//! Writing a change into a PDF: the only code that changes a user's file. The new version is
//! written beside it and renamed over it, so the file is always the old one or the new one.

use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use pdfium_render::prelude::*;

use crate::annots::{self, save_error};
use crate::{ffi, text_layer, Change, DocHandle, EngineError};

const TEMP: &str = ".skolia.tmp";
const BACKUP: &str = ".skolia.bak";

/// Called with the new version of a file, written and checked, just before it replaces the old.
pub type BeforeReplace = Box<dyn FnOnce(&Path) + Send>;

/// Writes `change` into the file at `path`, then reloads it as `doc`. On failure the file is as
/// it was and `doc` stays usable, except for [`EngineError::SavedNotReopened`]. `between` is
/// called again and again during a long one, with the documents as they were before it.
pub(crate) fn save<'a>(
    pdfium: &'a Pdfium,
    documents: &mut HashMap<DocHandle, PdfDocument<'a>>,
    doc: DocHandle,
    path: &Path,
    change: &Change,
    before_replace: BeforeReplace,
    mut between: impl FnMut(&HashMap<DocHandle, PdfDocument<'a>>),
) -> Result<(), EngineError> {
    if !documents.contains_key(&doc) {
        return Err(EngineError::UnknownDocument);
    }
    // A link to the file must stay a link: replace what it points at.
    let target = fs::canonicalize(path).map_err(save_error)?;
    let was = fs::metadata(&target).map_err(save_error)?;
    if was.permissions().readonly() {
        return Err(EngineError::Save("the file is read-only".into()));
    }
    // The words of a whole book take seconds to write, in which it may be cancelled or another
    // program may save the file.
    let still_wanted = || {
        if matches!(change, Change::AddText(layer) if layer.progress.cancelled()) {
            return Err(EngineError::Cancelled);
        }
        let now = fs::metadata(&target).map_err(save_error)?;
        if (now.len(), now.modified().ok()) != (was.len(), was.modified().ok()) {
            let why = "another program changed the file meanwhile; open it again";
            return Err(EngineError::Save(why.into()));
        }
        Ok(())
    };
    let temp = beside(&target, TEMP);
    let written = write_copy(pdfium, &target, &temp, change, || between(documents))
        .and_then(|()| still_wanted())
        .and_then(|()| back_up(&target).map_err(save_error))
        .and_then(|()| still_wanted());
    if let Err(e) = written {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }

    before_replace(&temp);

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
fn write_copy(
    pdfium: &Pdfium,
    from: &Path,
    to: &Path,
    change: &Change,
    between: impl FnMut(),
) -> Result<(), EngineError> {
    let mut document = pdfium.load_pdf_from_file(from, None).map_err(save_error)?;
    let pages = document.pages().len();
    let mut unfinished = Vec::new();
    let annotated = match change {
        Change::AddText(layer) => {
            text_layer::add(&mut document, layer, between)?;
            BTreeSet::new()
        }
        _ => change.pages(),
    };
    for index in annotated {
        // Ink can be of a page a shorter version brought along no longer has. It stays in the
        // database, and must not stop the other pages' ink from being written.
        if matches!(change, Change::Ink { .. }) && i64::from(index) >= i64::from(pages) {
            continue;
        }
        let mut page = document
            .pages()
            .get(index as PdfPageIndex)
            .map_err(save_error)?;
        // The page's own content must be left exactly as it is.
        page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
        unfinished.extend(annots::apply(&mut page, index, change)?);
    }

    // Through memory: Pdfium does not report a failed write of its last block.
    let mut bytes = document.save_to_bytes().map_err(save_error)?;
    if !unfinished.is_empty() {
        bytes = ffi::finish(pdfium, &bytes, &unfinished)?;
    }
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

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    use crate::test_support::{build_pdf, build_pdf_with, engine, write_fixture};
    use crate::{Change, DocHandle, EngineHandle, Highlight, Mark, MarkKind, Markup, TextBox};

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
            kind: MarkKind::Highlight,
            rects: vec![(20.0, 100.0, 120.0, 112.0)],
            text: "SECRETNOTE".into(),
            ours: false,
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
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn another_readers_comment_is_edited_and_its_text_box_only_moved() {
        let page = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] \
                    /Annots [4 0 R 5 0 R 6 0 R] >>";
        let file = write_fixture(&build_pdf_with(
            &[page.to_string()],
            &[
                // No appearance and not 20 pt square: drawing the page resizes such a note.
                "<< /Type /Annot /Subtype /Text /Rect [20 200 60 240] /T (Someone) \
                 /Contents (old\\rwords) /Popup 5 0 R >>"
                    .into(),
                "<< /Type /Annot /Subtype /Popup /Rect [130 90 190 130] /Parent 4 0 R >>".into(),
                "<< /Type /Annot /Subtype /FreeText /Rect [20 100 120 130] \
                 /DA (/Helv 9 Tf 0 g) /Contents (theirs) >>"
                    .into(),
            ],
        ));
        let handle = engine();
        let (doc, _info) = handle.open(file.path().to_owned()).expect("should open");
        let save = |change| handle.save(doc, file.path().to_owned(), change);

        let listed = marks(&handle, doc);
        let (comment, theirs) = (listed[0].clone(), listed[1].clone());
        assert_eq!(comment.text, "old\nwords");
        assert_eq!((comment.kind, comment.ours), (MarkKind::Comment, false));
        assert_eq!((theirs.kind, theirs.ours), (MarkKind::TextBox, false));

        save(Change::EditNote {
            page_index: 0,
            mark: comment,
            text: "new words".into(),
        })
        .expect("should edit");
        let redrawn = Change::EditTextBox {
            mark: theirs.clone(),
            new: TextBox {
                page_index: 0,
                rect: theirs.rects[0],
                text: "mine".into(),
                appearance: String::new(),
            },
        };
        assert!(save(redrawn).is_err(), "their lettering is left alone");
        save(Change::Move {
            page_index: 0,
            mark: theirs,
            to: (60.0, 40.0, 160.0, 70.0),
        })
        .expect("should move");

        let after = marks(&handle, doc);
        assert_eq!(after[0].text, "new words");
        assert_eq!(after[1].rects, vec![(60.0, 40.0, 160.0, 70.0)]);
        assert_eq!(after[1].text, "theirs");
        let saved =
            String::from_utf8_lossy(&std::fs::read(file.path()).expect("read")).into_owned();
        for kept in ["/T(Someone)", "/Popup", "/Helv 9 Tf"] {
            assert!(saved.contains(kept), "missing {kept}");
        }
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
            style: Markup::Highlight,
            quads: vec![[(10.0, 30.0), (90.0, 30.0), (10.0, 20.0), (90.0, 20.0)]],
            color: [255, 224, 120],
            note: String::new(),
            appearance: String::new(),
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
