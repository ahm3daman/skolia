//! The open document: what belongs to the file whichever view shows it, replacing it, taking the
//! library's replies and remembering where the reader is.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use engine::{DocHandle, EngineError, Mark, OutlineNode, PageLink, TextChar};
use notes::{PlaceMark, Position};

use super::{PendingRender, State, View, ZoomMode};
use crate::annotations;
use crate::cache::TileKey;
use crate::ink_state::Sheet;
use crate::library::{Opened, Reply};
use crate::notes_state::{NoteChange, NotesState};
use crate::searchable::Searchable;
use crate::selection::Selection;
use crate::ui::note_editor::{self, Editor};
use crate::ui::ruler::Lines;

/// A successfully opened document: its handle, each page's size in PDF points, and its
/// bookmark tree (empty if it has none).
pub type DocContents = (DocHandle, Vec<(f32, f32)>, Vec<OutlineNode>);

pub struct OpenedFile {
    pub path: PathBuf,
    pub doc: Result<DocContents, EngineError>,
}

/// A file and all that is kept or being changed about it.
#[derive(Default)]
pub struct Document {
    /// `None` until a file has been opened.
    pub opened: Option<OpenedFile>,
    /// The file's identity in the database.
    pub key: Option<String>,
    /// The file's old identity, while the reader is asked whether to bring its notes.
    pub bring: Option<String>,
    /// Each rendered page's links, kept after its texture is evicted.
    pub links: HashMap<u32, Vec<PageLink>>,
    /// Each rendered page's characters, kept like `links`.
    // shortcut: never evicted and re-read with every render (about 24 bytes a character); move
    // to a request of its own if a long book makes that noticeable.
    pub text: HashMap<u32, Vec<TextChar>>,
    /// The lines of the pages the reading ruler has been on, until their text is read again.
    pub lines: HashMap<u32, Lines>,
    /// Each rendered page's highlights, comments and text boxes, kept like `links`.
    pub marks: HashMap<u32, Vec<Mark>>,
    /// The turned pages, in quarter turns clockwise.
    pub rotations: HashMap<u32, u8>,
    /// The sidebar's own in-flight thumbnail renders and failures, kept separate from the
    /// view's: the viewer prunes those down to only its own currently-visible pages every
    /// frame, which would otherwise cancel a thumbnail the moment it was requested.
    pub thumb_pending: HashMap<TileKey, PendingRender>,
    pub thumb_failed: HashSet<TileKey>,
    /// The selection of a highlight being written.
    pub saving: Option<Selection>,
    /// Whether a change to what is on a page, or an area highlight, is being written.
    pub changing: bool,
    /// The open comment or text box editor.
    pub editor: Option<Editor>,
    /// The ink drawn on it and in its notebook.
    pub ink: Sheet,
    pub notes: NotesState,
    /// The places the reader has given a letter.
    pub place_marks: Vec<PlaceMark>,
    /// Its scanned pages being given their text, or how that went.
    pub searchable: Option<Searchable>,
    /// The position last sent to be saved.
    saved: Option<Position>,
}

impl Document {
    /// Its handle, if it could be opened.
    pub fn handle(&self) -> Option<DocHandle> {
        self.contents().map(|(handle, ..)| *handle)
    }

    /// Its handle, if the library can keep things for it: the file could be opened and identified.
    pub fn kept(&self) -> Option<DocHandle> {
        self.handle().filter(|_| self.key.is_some())
    }

    pub fn contents(&self) -> Option<&DocContents> {
        self.opened.as_ref()?.doc.as_ref().ok()
    }

    /// Drops the thumbnail renders still under way.
    pub fn cancel_thumbnails(&mut self) {
        for (_, pending) in self.thumb_pending.drain() {
            pending.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn new(opened: Opened) -> Self {
        let mut ink = Sheet::default();
        ink.load(opened.ink);
        Self {
            // Nothing is asked about a file that cannot be shown.
            bring: opened.changed_from.filter(|_| opened.doc.is_ok()),
            opened: Some(OpenedFile {
                path: opened.path,
                doc: opened.doc,
            }),
            key: opened.key,
            rotations: opened.rotations.into_iter().collect(),
            ink,
            notes: NotesState {
                list: opened.notes,
                paper: opened.paper,
                filter: opened.filter,
                pictures: opened.pictures,
                ..NotesState::default()
            },
            place_marks: opened.marks,
            ..Self::default()
        }
    }
}

/// Closes the second handle to a file that is open already.
fn close_again(state: &State, opened: &Opened) {
    if let Ok((doc, ..)) = &opened.doc {
        state.library.close(*doc);
    }
}

/// Makes `view` ready for its document read again, at the same place.
fn start_over(view: &mut View) {
    let mut fresh = view.at_same_place();
    fresh.id = view.id;
    // It may have picked another file itself, which is still to come.
    fresh.opening = view.opening && !view.rereading;
    fresh.open_at = view.open_at.take();
    *view = fresh;
}

impl State {
    /// Shows an opened file in the view that asked for it, whichever is in use by now.
    pub(super) fn show_opened(&mut self, opened: Opened) {
        let asked = opened.view.unwrap_or(self.view.id);
        let there = self.other.as_ref().is_some_and(|o| o.view.id == asked);
        let current = self.doc.handle();
        // Its view may be closed by now, and the other one wait for the same file read again.
        let waits = self.view.opening && current.is_some_and(|doc| opened.twins.contains(&doc));
        if self.view.id == asked || (!there && waits) {
            self.show_document(opened);
        } else if there {
            self.with_other(|state| state.show_document(opened));
        } else if let Ok((doc, ..)) = opened.doc {
            self.library.close(doc);
        }
    }

    /// Puts `opened` in place of the document in hand, dropping everything that belonged to the
    /// old one. A file is never open twice: if the other side has it already, both show that.
    fn show_document(&mut self, opened: Opened) {
        crate::ui::selection_bar::drop_pending(self);
        // The rest of the pointer's work is the other side's.
        if !self.away {
            self.tool = None;
            self.ink.live = None;
            self.place_keys = Default::default();
        }
        // `save_error` stays: a save that failed must be seen, whatever is opened next.

        // Kept while a file picked earlier is still coming in.
        let asked = self
            .view
            .open_at
            .take_if(|(path, _)| *path == opened.path)
            .map(|(_, page)| page);
        let left = opened.position.map_or(0, |p| p.page);
        let mut view = View::new();
        view.id = self.view.id;
        view.open_at = self.view.open_at.take();
        view.zoom = opened
            .position
            .map_or(ZoomMode::FitWidth, |p| ZoomMode::from_stored(p.zoom));
        view.restore_page = Some(asked.unwrap_or(left));
        self.view = view;

        let shared = self.shared();
        let is_twin = |doc: Option<DocHandle>| {
            opened.doc.is_ok() && doc.is_some_and(|doc| opened.twins.contains(&doc))
        };
        let current = self.doc.handle();
        let beside = self.other.as_ref().and_then(|other| other.doc.as_ref());
        if is_twin(beside.and_then(Document::handle)) {
            self.close_document();
            if let Some(doc) = self.other.as_mut().and_then(|other| other.doc.take()) {
                self.doc = doc;
            }
            // Another program has written it since: both show it as it is now, unless that would
            // lose words being typed, which `hold` then says.
            let changed = opened.key.is_some() && opened.key != self.doc.key;
            if !changed || note_editor::hold(self) {
                close_again(self, &opened);
                return;
            }
            // Kept for the question whether to bring it along.
            self.send_ink_notes(0.0);
            self.with_other(crate::ui::selection_bar::drop_pending);
            if let Some(other) = &mut self.other {
                start_over(&mut other.view);
            }
            self.close_document();
            self.doc = Document::new(opened);
            return;
        }
        if shared && is_twin(current) {
            // Read again for both views, if neither has been drawn on since it was asked for.
            let other = self.other.as_mut().filter(|other| other.view.opening);
            let Some(other) = other else {
                close_again(self, &opened);
                return;
            };
            start_over(&mut other.view);
            self.close_document();
        } else if shared {
            // The old one stays with the other view.
            let its_own = |e: &Editor| e.view == self.view.id;
            if self.doc.editor.as_ref().is_some_and(its_own) {
                note_editor::close(self);
            }
            let old = std::mem::take(&mut self.doc);
            if let Some(other) = &mut self.other {
                // The file read again for both did not open; one it picked itself is still to come.
                other.view.opening &= !std::mem::take(&mut other.view.rereading);
                other.doc = Some(old);
            }
        } else {
            self.close_document();
        }
        self.doc = Document::new(opened);
    }

    /// Takes every reply the library has ready.
    pub(super) fn poll_library(&mut self) {
        while let Some(reply) = self.library.poll() {
            match reply {
                Reply::Opened(opened) => self.show_opened(*opened),
                Reply::Recent(files) => {
                    if let Some(palette) = &mut self.quick_open {
                        palette.files = Some(files);
                    }
                }
                Reply::Listing(listing) => {
                    if let Some(view) = &mut self.library_view {
                        view.listing = Some(listing);
                    }
                }
                Reply::Palette(colors) => {
                    if !colors.is_empty() {
                        self.palette = colors;
                    }
                }
                Reply::Saved {
                    doc,
                    origin,
                    pages,
                    written,
                } => annotations::finished(self, doc, origin, &pages, written),
                Reply::NoteFailed(why) => annotations::say(self, why),
                Reply::Clipped { doc, picture } => match picture {
                    // Kept for its document even if another is on screen by now.
                    Ok(picture) => {
                        self.on_document(doc, |state| state.doc.notes.pictures.push(*picture));
                    }
                    Err(why) => annotations::say(self, why),
                },
            }
        }
    }

    /// Writes a change to the side notes or the marks.
    pub fn write_note(&mut self, change: Option<NoteChange>) {
        let Some(change) = change else {
            return;
        };
        match self.doc.kept() {
            Some(doc) => self.library.side_note(doc, change),
            None => {
                let what = change.name();
                annotations::say(
                    self,
                    format!("{what} not saved: the file could not be read."),
                );
            }
        }
    }

    /// Saves the side note being typed: the document or the panel is about to go.
    pub fn commit_note(&mut self) {
        let change = self.doc.notes.commit();
        self.write_note(change);
    }

    /// Sends the current page and zoom to be saved, if either has changed.
    pub(super) fn save_position(&mut self) {
        let (Some(doc), Some(opened)) = (self.doc.kept(), &self.doc.opened) else {
            return;
        };
        // Until the viewer has applied the restored page, `current_page` is not yet real.
        if self.view.restore_page.is_some() {
            return;
        }
        let position = Position {
            page: self.view.current_page,
            zoom: self.view.zoom.to_stored(),
        };
        if self.doc.saved != Some(position) {
            self.library.save(doc, opened.path.clone(), position);
            self.doc.saved = Some(position);
        }
    }
}
