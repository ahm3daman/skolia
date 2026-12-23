//! Making a scanned document searchable (F5.6): its pages are read on a thread of their own, and
//! what was read is then saved into the file like any other change.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

use engine::{Change, PageWords, Progress, TextLayer};
use tools::ocr::{self, Found};

use crate::annotations;
use crate::app::State;
use crate::library::{Edit, Origin};
use crate::ui::quick_open::file_name;

/// How far a document is on its way.
pub enum Searchable {
    Reading {
        rx: Receiver<Result<Found, String>>,
        progress: Arc<Progress>,
        pages: usize,
    },
    Writing {
        progress: Arc<Progress>,
        pages: usize,
        /// What to say once it is written.
        summary: String,
    },
    /// How it ended, until dismissed.
    Ended(String),
}

impl Searchable {
    /// The work under way, and what it is called.
    pub fn work(&self) -> Option<(&'static str, &Progress, usize)> {
        match self {
            Self::Reading {
                progress, pages, ..
            } => Some(("Reading", progress, *pages)),
            Self::Writing {
                progress, pages, ..
            } => Some(("Writing", progress, *pages)),
            Self::Ended(_) => None,
        }
    }
}

/// Where Tesseract is, if it is anywhere: next to the program, or in `vendor` for `cargo run`.
fn tesseract() -> PathBuf {
    let exe = std::env::current_exe().ok();
    let beside = exe.and_then(|exe| Some(exe.parent()?.join("tesseract")));
    beside
        .filter(|folder| folder.exists())
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/tesseract"))
}

/// The name of the file in hand.
fn name(state: &State) -> String {
    let opened = state.doc.opened.as_ref();
    opened.map_or_else(String::new, |opened| file_name(&opened.path))
}

/// Starts reading the document in hand, unless that is under way already.
pub fn start(state: &mut State) {
    let under_way = state.doc.searchable.as_ref().and_then(Searchable::work);
    let Some((doc, sizes, _)) = state.doc.contents().filter(|_| under_way.is_none()) else {
        return;
    };
    let (doc, pages) = (*doc, sizes.len());
    let engine = state.engine.clone();
    let progress = Arc::new(Progress::default());
    let (tx, rx) = mpsc::channel();
    let shared = progress.clone();
    let thread = std::thread::Builder::new().name("ocr".into());
    let path = state.doc.opened.as_ref().map(|opened| opened.path.clone());
    let started = thread.spawn(move || {
        // Said now, not after minutes of reading; the save looks again.
        let file = path.and_then(|path| std::fs::metadata(path).ok());
        let found = if file.is_none_or(|file| file.permissions().readonly()) {
            Err("the file cannot be written".into())
        } else {
            let read = ocr::read_document(&engine, doc, pages as u32, &tesseract(), &shared);
            read.map_err(|e| e.to_string())
        };
        let _ = tx.send(found);
    });
    state.doc.searchable = Some(match started {
        Ok(_) => Searchable::Reading {
            rx,
            progress,
            pages,
        },
        Err(e) => Searchable::Ended(format!("{} was not read: {e}", name(state))),
    });
}

/// Takes what has been read in the document in hand, if that is done, and has it saved.
pub fn poll(state: &mut State) {
    let Some(Searchable::Reading { rx, progress, .. }) = &state.doc.searchable else {
        return;
    };
    let cancelled = progress.cancelled();
    let read = match rx.try_recv() {
        Ok(read) => read,
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => Err("the reading stopped unexpectedly".into()),
    };
    let name = name(state);
    state.doc.searchable = Some(match read {
        _ if cancelled => Searchable::Ended(format!("Cancelled: {name} is as it was.")),
        Err(e) => Searchable::Ended(format!("{name} was not made searchable: {e}")),
        Ok(found) if found.pages.is_empty() => Searchable::Ended(summary(&name, &found)),
        Ok(found) => {
            let progress = Arc::new(Progress::default());
            let writing = Searchable::Writing {
                progress: progress.clone(),
                pages: found.pages.len(),
                summary: summary(&name, &found),
            };
            let layer = TextLayer {
                pages: found.pages,
                progress,
            };
            let edit = Edit::Ready(Change::AddText(layer));
            let sent = state
                .doc
                .handle()
                .is_some_and(|doc| annotations::send(state, doc, edit, Origin::Text));
            if sent {
                writing
            } else {
                Searchable::Ended(format!("{name} was not made searchable."))
            }
        }
    });
}

/// The words read have been written into the document in hand, or why not.
pub fn written(state: &mut State, error: Option<String>) {
    if let Some(Searchable::Writing { summary, .. }) = &mut state.doc.searchable {
        let said = error.unwrap_or_else(|| std::mem::take(summary));
        state.doc.searchable = Some(Searchable::Ended(said));
    }
}

/// Stops the work on the document in hand; the file stays as it was.
pub fn cancel(state: &State) {
    if let Some((_, progress, _)) = state.doc.searchable.as_ref().and_then(Searchable::work) {
        progress.cancel.store(true, Ordering::Relaxed);
    }
}

/// The document in hand is about to close. What has been read is written all the same; reading on
/// would be for nothing.
pub fn closing(state: &mut State) {
    if matches!(state.doc.searchable, Some(Searchable::Reading { .. })) {
        cancel(state);
        let said = format!("{} was closed before it was made searchable.", name(state));
        annotations::say(state, said);
    }
}

/// What came of reading the file `name`.
fn summary(name: &str, found: &Found) -> String {
    let pages = |n: usize| match n {
        1 => "1 page".to_owned(),
        n => format!("{n} pages"),
    };
    let mut said = match found.pages.len() {
        0 => format!("Nothing was added to {name}."),
        n => format!("Made {} of {name} searchable.", pages(n)),
    };
    if found.had_text > 0 {
        said += &format!(" {} had text already.", pages(found.had_text as usize));
    }
    if found.empty > 0 {
        said += &format!(" No words were found on {}.", pages(found.empty as usize));
    }
    match lost(&found.pages) {
        0 => {}
        1 => said += " 1 letter could not be written and stands as \"?\".",
        n => said += &format!(" {n} letters could not be written and stand as \"?\"."),
    }
    said
}

/// How many letters the text layer cannot hold.
fn lost(pages: &[PageWords]) -> usize {
    let words = pages.iter().flat_map(|page| &page.words);
    let letters = words.flat_map(|word| word.text.chars());
    letters.filter(|&letter| !engine::holds(letter)).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_not_done_is_said() {
        let word = |text: &str| engine::Word {
            text: text.into(),
            start: (0.0, 0.0),
            end: (1.0, 0.0),
            top: (0.0, 1.0),
        };
        let page = PageWords {
            page_index: 0,
            words: vec![word("Erdős"), word("naïve")],
        };
        let mut found = Found {
            pages: vec![page],
            had_text: 3,
            empty: 1,
        };
        assert_eq!(
            summary("a.pdf", &found),
            "Made 1 page of a.pdf searchable. 3 pages had text already. No words were found on \
             1 page. 1 letter could not be written and stands as \"?\"."
        );
        found.pages.clear();
        found.empty = 0;
        assert_eq!(
            summary("a.pdf", &found),
            "Nothing was added to a.pdf. 3 pages had text already."
        );
    }
}
