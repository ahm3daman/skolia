//! One change to a document's annotations: what was asked for, and writing it into the file.

use std::path::{Path, PathBuf};

use engine::{Change, DocHandle, EngineError, EngineHandle, Mark, MarkKind, Rect};

use super::ink;
use crate::ink_state::Batch;
use crate::selection::Selection;
use crate::ui::quick_open::file_name;

/// A change to a document's annotations.
pub enum Edit {
    Ready(Change),
    /// A text box still to be lettered, its top left at `at`: a new one, or with `replacing` one
    /// of Skolia's drawn again.
    Letter {
        page_index: u32,
        at: (f32, f32),
        page_size: (f32, f32),
        text: String,
        /// The width and least height it was drawn or dragged to; `None` leaves them as they
        /// were, or to the text.
        size: Option<(f32, f32)>,
        /// The top was the side pulled: height the words need beyond `size` goes upward.
        keep_bottom: bool,
        replacing: Option<Mark>,
    },
    /// Pen strokes to be drawn for the file, and others to be taken out of it.
    Ink(Batch),
}

impl Edit {
    pub(super) fn pages(&self) -> Vec<u32> {
        match self {
            Edit::Ready(change) => change.pages().into_iter().collect(),
            Edit::Letter { page_index, .. } => vec![*page_index],
            Edit::Ink(batch) => batch.pages(),
        }
    }
}

/// Who asked for a change, to be told how it went.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Origin {
    /// Highlighting this selection.
    Highlight(Selection),
    /// Removing or moving what is on the page.
    Page,
    /// Highlighting this rectangle of this page.
    Area(u32, Rect),
    /// The comment and text box editor.
    Editor,
    /// Pen strokes, saved of their own accord.
    Ink,
    /// The words read on scanned pages.
    Text,
}

/// A change to be written into a document's file.
pub struct Saving {
    pub doc: DocHandle,
    pub path: PathBuf,
    pub edit: Edit,
    /// Handed back with the reply.
    pub origin: Origin,
}

/// What a save that reached the file left behind.
pub struct Written {
    /// The file's new identity, if it could be read.
    pub key: Option<String>,
    /// What to tell the reader if the document has to be opened again.
    pub reopen: Option<String>,
}

/// What to call the thing changed, then how to say it was done and was not.
fn wording(edit: &Edit) -> (&'static str, &'static str, &'static str) {
    const SAVED: (&str, &str) = ("saved in", "not saved in");
    const CHANGED: (&str, &str) = ("changed in", "not changed in");
    let noun = |kind| match kind {
        MarkKind::Highlight => "Highlight",
        MarkKind::Comment => "Comment",
        MarkKind::TextBox => "Text box",
    };
    let (kind, (done, not_done)) = match edit {
        // Nothing in the app draws squares yet.
        Edit::Ready(Change::AddSquare(_) | Change::Ink { .. }) | Edit::Ink(_) => {
            return ("Drawing", SAVED.0, SAVED.1)
        }
        Edit::Ready(Change::AddText(_)) => return ("Searchable text", "added to", "not added to"),
        Edit::Ready(Change::Add(new)) if new.iter().any(|h| !h.note.is_empty()) => {
            (MarkKind::Comment, SAVED)
        }
        Edit::Ready(Change::Add(_)) => (MarkKind::Highlight, SAVED),
        Edit::Ready(Change::AddNote(_)) => (MarkKind::Comment, SAVED),
        Edit::Ready(Change::AddTextBox(_))
        | Edit::Letter {
            replacing: None, ..
        } => (MarkKind::TextBox, SAVED),
        Edit::Ready(Change::EditNote { .. }) => (MarkKind::Comment, CHANGED),
        Edit::Ready(Change::EditTextBox { .. })
        | Edit::Letter {
            replacing: Some(_), ..
        } => (MarkKind::TextBox, CHANGED),
        Edit::Ready(Change::Move { mark, .. }) => (mark.kind, ("moved in", "not moved in")),
        Edit::Ready(Change::Remove { mark, .. }) => {
            (mark.kind, ("removed from", "not removed from"))
        }
    };
    (noun(kind), done, not_done)
}

/// The font text boxes are lettered in, read from Windows once.
fn lettering_font(font: &mut Option<Vec<u8>>) -> Result<&[u8], String> {
    if let Some(bytes) = font {
        return Ok(bytes);
    }
    let windows = std::env::var_os("WINDIR").ok_or("the Windows folder was not found")?;
    let path = PathBuf::from(windows).join("Fonts").join("arial.ttf");
    let bytes =
        std::fs::read(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
    Ok(font.insert(bytes))
}

/// The change the engine is to make, lettering a text box first.
fn ready(edit: Edit, font: &mut Option<Vec<u8>>) -> Result<Change, String> {
    match edit {
        Edit::Ready(change) => Ok(change),
        Edit::Ink(batch) => Ok(ink::drawn(batch)),
        Edit::Letter {
            page_index,
            at,
            page_size,
            text,
            size,
            keep_bottom,
            replacing,
        } => {
            let font = lettering_font(font)?;
            let letter = |text: &str, at, width, min_height| {
                annot::text_box(font, page_index, at, page_size, text, width, min_height)
                    .ok_or("the Arial font could not be used")
            };
            let old = replacing
                .as_ref()
                .and_then(|m| m.rects.first().map(|r| (m, r)));
            // New words keep a size that was dragged out: one the old words would not have got
            // by themselves, so nothing about it has to be stored.
            let (width, min_height) = match (size, old) {
                (Some((width, height)), _) => (Some(width), height),
                (None, Some((mark, rect))) => {
                    let (has_width, has_height) = (rect.2 - rect.0, rect.3 - rect.1);
                    let auto = letter(&mark.text, at, None, 0.0)?.rect;
                    let width = Some(has_width).filter(|w| (w - (auto.2 - auto.0)).abs() > 0.5);
                    let fit = letter(&mark.text, at, width, 0.0)?.rect;
                    let taller = has_height > fit.3 - fit.1 + 0.5;
                    (width, if taller { has_height } else { 0.0 })
                }
                (None, None) => (None, 0.0),
            };
            let mut new = letter(&text, at, width, min_height)?;
            let height = new.rect.3 - new.rect.1;
            if keep_bottom && height > min_height {
                new = letter(&text, (at.0, at.1 - min_height + height), width, min_height)?;
            }
            // A box taller than the page would hang off it, its last lines shown nowhere.
            if new.rect.1 < 0.0 {
                return Err("the text is too long for one box on this page".into());
            }
            Ok(match replacing {
                Some(mark) => Change::EditTextBox { mark, new },
                None => Change::AddTextBox(new),
            })
        }
    }
}

/// Makes the change if the file is still the one opened, whose key is `key`. Once it is written,
/// nothing that follows may call it unsaved. `meanwhile` is called while the engine writes.
pub(super) fn write_change(
    engine: &EngineHandle,
    key: &str,
    job: Saving,
    font: &mut Option<Vec<u8>>,
    db: Option<&Path>,
    meanwhile: impl FnMut(),
) -> Result<Written, String> {
    // Named, because another file may be on screen by the time this is read.
    let name = file_name(&job.path);
    let (noun, saved, not_saved) = wording(&job.edit);
    let not_saved = |e: String| format!("{noun} {not_saved} {name}: {e}");
    let key_of_file = || notes::doc_key(&job.path).map_err(|e| e.to_string());
    if key_of_file().map_err(not_saved)? != key {
        return Err(not_saved(
            "the file has changed on disk; open it again".into(),
        ));
    }
    let change = ready(job.edit, font).map_err(not_saved)?;
    let noted = ink::noting(db, key);
    let reload = match engine.save_then(job.doc, job.path.clone(), change, noted, meanwhile) {
        Ok(()) => None,
        Err(e @ EngineError::SavedNotReopened(_)) => Some(e.to_string()),
        Err(e) => return Err(not_saved(e.to_string())),
    };
    let new = key_of_file();
    let reopen = reload
        .or_else(|| new.as_ref().err().cloned())
        .map(|e| format!("{noun} {saved} {name}, but open it again: {e}"));
    Ok(Written {
        key: new.ok(),
        reopen,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::tests::engine;

    #[test]
    fn a_text_box_taller_than_its_page_is_refused() {
        let letter = |text: String| Edit::Letter {
            page_index: 0,
            at: (10.0, 300.0),
            page_size: (300.0, 400.0),
            text,
            size: None,
            keep_bottom: false,
            replacing: None,
        };
        let mut font = None;
        assert!(ready(letter("short".into()), &mut font).is_ok());
        let refused = ready(letter("line\n".repeat(60)), &mut font).err();
        assert!(refused.is_some_and(|e| e.contains("too long")));
    }

    #[test]
    fn a_top_pulled_below_the_words_leaves_the_bottom_where_it_was() {
        // Pulled by the top to 20 tall, on a bottom at 280.
        let rect = |keep_bottom| {
            let edit = Edit::Letter {
                page_index: 0,
                at: (10.0, 300.0),
                page_size: (300.0, 400.0),
                text: "one\ntwo\nthree".into(),
                size: Some((100.0, 20.0)),
                keep_bottom,
                replacing: None,
            };
            let Ok(Change::AddTextBox(new)) = ready(edit, &mut None) else {
                panic!("no box");
            };
            new.rect
        };
        assert!((rect(true).1 - 280.0).abs() < 0.01, "{:?}", rect(true));
        assert!(rect(true).3 > 320.0);
        assert_eq!(rect(false).3, 300.0);
    }

    #[test]
    fn new_words_keep_a_drawn_size_and_an_automatic_one_follows_them() {
        let mut font = None;
        // The size of a box lettered with `old`, drawn to `drawn`, once its words are `new`.
        let mut size = |old: &str, drawn: Option<(f32, f32)>, new: &str| {
            let letter = |text: &str, size, replacing| Edit::Letter {
                page_index: 0,
                at: (10.0, 300.0),
                page_size: (300.0, 400.0),
                text: text.to_owned(),
                size,
                keep_bottom: false,
                replacing,
            };
            let Ok(Change::AddTextBox(before)) = ready(letter(old, drawn, None), &mut font) else {
                panic!("no box");
            };
            let mark = Mark {
                index: 0,
                kind: MarkKind::TextBox,
                rects: vec![before.rect],
                text: old.to_owned(),
                ours: true,
            };
            let Ok(Change::EditTextBox { new, .. }) =
                ready(letter(new, None, Some(mark)), &mut font)
            else {
                panic!("no box");
            };
            (new.rect.2 - new.rect.0, new.rect.3 - new.rect.1)
        };
        let drawn = size("some words", Some((120.0, 90.0)), "more words than before");
        assert_eq!(drawn, (120.0, 90.0));
        let (width, height) = size("Hi", None, "a good deal longer than that");
        assert!(width > 100.0 && height < 25.0);
        // A height nobody chose does not outlast the words that needed it.
        let (width, height) = size("one\ntwo\nthree", None, "one");
        assert!(width < 40.0 && height < 25.0, "{width} {height}");
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_file_that_changed_on_disk_is_not_written() {
        let dir = std::env::temp_dir().join(format!("skolia-changed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("paper.pdf");
        let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/plain.pdf");
        std::fs::copy(corpus, &path).unwrap();
        let original = std::fs::read(&path).unwrap();
        let engine = engine();
        let (doc, _info) = engine.open(path.clone()).unwrap();
        let job = Saving {
            doc,
            path: path.clone(),
            edit: Edit::Ready(Change::Add(Vec::new())),
            origin: Origin::Page,
        };

        let refused = write_change(&engine, "the key it had", job, &mut None, None, || {}).err();

        assert!(refused.is_some_and(|e| e.contains("paper.pdf") && e.contains("changed on disk")));
        assert_eq!(std::fs::read(&path).unwrap(), original);
        engine.close(doc);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "needs vendor/pdfium/bin/pdfium.dll; run `scripts/get-pdfium.ps1` first"]
    fn a_text_box_is_lettered_and_written_into_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("paper.pdf");
        let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/plain.pdf");
        std::fs::copy(corpus, &path).unwrap();
        let engine = engine();
        let (doc, info) = engine.open(path.clone()).unwrap();
        let key = notes::doc_key(&path).unwrap();
        let job = Saving {
            doc,
            path: path.clone(),
            edit: Edit::Letter {
                page_index: 0,
                at: (300.0, 200.0),
                page_size: info.page_sizes[0],
                text: "in the margin".into(),
                size: None,
                keep_bottom: false,
                replacing: None,
            },
            origin: Origin::Editor,
        };

        let written = write_change(&engine, &key, job, &mut None, None, || {}).unwrap();

        assert!(written.reopen.is_none());
        assert_ne!(written.key, Some(key), "the file is a new one");
        let saved = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        assert!(saved.contains("/Subtype/FreeText"));
        engine.close(doc);
    }
}
