//! The two sides of a split window (ADR-0019). `State::doc` and `State::view` are the side in
//! use, which keys, toolbar, sidebar and notebook act on; the other waits in `State::other`.
//! Work on the other one is done with it taken in hand, by the same code.

use engine::DocHandle;

use super::{Document, State, View};
use crate::searchable;
use crate::ui::{note_editor, selection_bar};

/// The side of a split window that is not in hand.
pub struct Other {
    pub view: View,
    /// `None` while both views show one document, which is then in hand whichever side is.
    pub doc: Option<Document>,
}

/// What a button or tab has asked of the sides, done at the start of the next frame: while one is
/// being painted it cannot change places.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SideAsk {
    /// Splits the window, or closes the side not in use.
    Split,
    /// Uses the other side.
    Other,
    /// Closes the view with this id.
    Close(u64),
}

impl State {
    fn swap(&mut self) {
        if let Some(other) = &mut self.other {
            std::mem::swap(&mut self.view, &mut other.view);
            if let Some(doc) = &mut other.doc {
                std::mem::swap(&mut self.doc, doc);
            }
        }
    }

    /// Runs `f` with the other side in hand; `None` if the window is not split.
    pub fn with_other<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> Option<T> {
        self.other.as_ref()?;
        self.swap();
        self.away = !self.away;
        let result = f(self);
        self.away = !self.away;
        self.swap();
        Some(result)
    }

    /// Whether the other side shows another document than the one in hand.
    pub fn two_documents(&self) -> bool {
        self.other.as_ref().is_some_and(|other| other.doc.is_some())
    }

    /// Whether the other side shows the document in hand.
    pub fn shared(&self) -> bool {
        self.other.as_ref().is_some_and(|other| other.doc.is_none())
    }

    /// Runs `f` with each open document in hand, the one in use first.
    pub fn each_document(&mut self, mut f: impl FnMut(&mut Self)) {
        f(self);
        if self.two_documents() {
            self.with_other(f);
        }
    }

    /// Runs `f` with `doc` in hand; false if no side shows it any more.
    pub fn on_document(&mut self, doc: DocHandle, f: impl FnOnce(&mut Self)) -> bool {
        if self.doc.handle() == Some(doc) {
            f(self);
            return true;
        }
        let other = self.other.as_ref().and_then(|other| other.doc.as_ref());
        other.is_some_and(|other| other.handle() == Some(doc)) && self.with_other(f).is_some()
    }

    /// Every view of the document in hand.
    pub fn views(&mut self) -> impl Iterator<Item = &mut View> {
        let other = self.other.as_mut().filter(|other| other.doc.is_none());
        std::iter::once(&mut self.view).chain(other.map(|other| &mut other.view))
    }

    /// Does what was asked of the sides.
    pub fn answer_side_ask(&mut self) {
        match self.side_ask.take() {
            Some(SideAsk::Split) if self.other.is_some() => {
                self.close_other();
            }
            Some(SideAsk::Split) => self.split(),
            Some(SideAsk::Other) => self.use_other(),
            Some(SideAsk::Close(id)) if id == self.view.id => {
                self.use_other();
                if !self.close_other() {
                    self.use_other();
                }
            }
            Some(SideAsk::Close(_)) => {
                self.close_other();
            }
            None => {}
        }
    }

    /// A second view of the document at the same place, which is then the one in use.
    fn split(&mut self) {
        // The file on its way would take the place of only one of them.
        if self.doc.handle().is_none() || self.view.opening {
            return;
        }
        let view = self.view.at_same_place();
        self.other = Some(Other { view, doc: None });
        self.use_other();
    }

    /// Makes the other side the one in use.
    pub fn use_other(&mut self) {
        if self.other.is_none() {
            return;
        }
        self.finish_stroke();
        self.view.drag = None;
        self.view.selecting = None;
        if self.two_documents() {
            // Its panels go with it.
            self.commit_note();
            self.doc.cancel_thumbnails();
        }
        self.swap();
    }

    /// Closes the side not in use, once all it had to save has been sent. False if it stays, for
    /// words typed in it that have not been saved; it says so.
    fn close_other(&mut self) -> bool {
        let shared = self.shared();
        let closed = self.with_other(|state| {
            let editor = state.doc.editor.as_ref();
            let its_own = editor.is_some_and(|e| !shared || e.view == state.view.id);
            if its_own && note_editor::hold(state) {
                return false;
            }
            selection_bar::drop_pending(state);
            if its_own {
                note_editor::close(state);
            }
            if !shared {
                state.flush_ink();
                state.save_position();
                state.close_document();
            }
            true
        });
        if closed == Some(true) {
            self.other = None;
        }
        closed == Some(true)
    }

    /// Lets the document in hand go, which no other side shows.
    pub(super) fn close_document(&mut self) {
        // One typed since another file was picked, while `doc` is still the one it is about.
        self.commit_note();
        note_editor::close(self);
        searchable::closing(self);
        self.doc.cancel_thumbnails();
        if let Some(doc) = self.doc.handle() {
            self.library.close(doc);
            self.cache.forget(doc);
        }
    }
}
