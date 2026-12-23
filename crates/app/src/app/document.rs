//! The open document's life: replacing it, taking the library's replies and remembering where
//! the reader is.

use notes::Position;

use super::{OpenedFile, State, ZoomMode};
use crate::annotations;
use crate::cache::TileCache;
use crate::history::History;
use crate::library::{Opened, Reply};
use crate::notes_state::NoteChange;
use crate::search_state::SearchState;
use crate::ui::place_marks::PlaceMarks;

impl State {
    /// Replaces the document on screen, dropping everything that belonged to the old one.
    fn show_document(&mut self, opened: Opened) {
        // One typed between two quick picks, while `doc_key` is still its document's.
        self.commit_note();
        if let Some(Ok((old, ..))) = self.opened.as_ref().map(|o| &o.doc) {
            self.engine.close(*old);
        }
        self.retain_tiles(|_| false);
        for (_, pending) in self.thumb_pending.drain() {
            pending
                .cancel
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.thumb_failed.clear();
        self.cache = TileCache::new(crate::cache::DEFAULT_CAP_BYTES);
        self.search.close();
        self.search = SearchState::new();
        self.history = History::default();
        self.links.clear();
        self.marks.clear();
        self.menu_mark = None;
        self.menu_selection = None;
        self.changing = false;
        self.tool = None;
        self.ink.clear();
        self.ink.load(opened.ink);
        self.notes.load(opened.notes, opened.paper, opened.filter);
        self.notes.pictures = opened.pictures;
        self.place_marks = PlaceMarks::new(opened.marks);
        self.area = None;
        crate::ui::note_editor::close(self);
        self.drag = None;
        self.opening = false;
        self.text.clear();
        self.selection = None;
        self.selecting = None;
        // `save_error` stays: a save that failed must be seen, whatever is opened next.
        crate::ui::selection_bar::drop_pending(self);
        self.saving = None;
        self.back_to = None;
        self.jump_to_page = None;
        self.jump_from_link = false;
        self.jump_place = None;
        self.link_card = None;
        self.scroll_to = None;
        self.scroll_offset = eframe::egui::Vec2::ZERO;
        self.view_height = 0.0;
        self.last_viewport = None;
        self.current_page = 0;
        self.zoom = opened
            .position
            .map_or(ZoomMode::FitWidth, |p| ZoomMode::from_stored(p.zoom));
        // Kept while a file picked earlier is still coming in.
        let asked = self.open_at.take_if(|(path, _)| *path == opened.path);
        let left = opened.position.map_or(0, |p| p.page);
        self.restore_page = Some(asked.map_or(left, |(_, page)| page));
        self.saved = None;
        self.rotations = opened.rotations.into_iter().collect();
        self.rotate_request = None;
        self.doc_key = opened.key;
        self.bring = opened.changed_from;
        self.opened = Some(OpenedFile {
            path: opened.path,
            doc: opened.doc,
        });
    }

    /// Takes every reply the library has ready.
    pub(super) fn poll_library(&mut self) {
        while let Some(reply) = self.library.poll() {
            match reply {
                Reply::Opened(opened) => self.show_document(*opened),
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
                        let shown = self.opened.as_ref().and_then(|o| o.doc.as_ref().ok());
                        if shown.is_some_and(|(handle, ..)| *handle == doc) {
                            self.notes.pictures.push(*picture);
                        }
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
        match self.doc_key.clone() {
            Some(key) => self.library.side_note(key, change),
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
        let change = self.notes.commit();
        self.write_note(change);
    }

    /// Sends the current page and zoom to be saved, if either has changed.
    pub(super) fn save_position(&mut self) {
        let (Some(key), Some(opened)) = (&self.doc_key, &self.opened) else {
            return;
        };
        // Until the viewer has applied the restored page, `current_page` is not yet real.
        if opened.doc.is_err() || self.restore_page.is_some() {
            return;
        }
        let position = Position {
            page: self.current_page,
            zoom: self.zoom.to_stored(),
        };
        if self.saved != Some(position) {
            self.saved = Some(position);
            self.library
                .save(key.clone(), opened.path.clone(), position);
        }
    }
}
