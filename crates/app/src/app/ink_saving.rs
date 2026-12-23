//! Passing the ink on: each change to the database at once, and the PDF after a pause.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::Context;

use super::State;
use crate::annotations;

impl State {
    /// Sends the database what happened to the ink this frame, and writes the PDF once the pen
    /// has rested.
    pub(super) fn keep_ink(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        self.send_ink_notes(now);
        let Some(wait) = self.ink.due_in(now) else {
            return;
        };
        // Not under something that holds an annotation's place: taking ink out moves it.
        let held = annotations::busy(self) || self.saving.is_some() || self.drag.is_some();
        if wait > 0.0 || held {
            ctx.request_repaint_after(Duration::from_secs_f64(wait.max(0.1)));
            return;
        }
        self.save_ink();
    }

    fn send_ink_notes(&mut self, now: f64) {
        let notes = self.ink.take_notes(now);
        if let Some(key) = self.doc_key.clone().filter(|_| !notes.is_empty()) {
            self.library.note_ink(key, notes);
        }
    }

    fn save_ink(&mut self) {
        let shown = self.opened.as_ref().and_then(|o| o.doc.as_ref().ok());
        let Some(&(doc, ..)) = shown.filter(|_| self.doc_key.is_some()) else {
            return;
        };
        if let Some(batch) = self.ink.take_batch() {
            annotations::save_ink(self, doc, batch);
        }
    }

    /// Writes all ink that waits, pause or not: the document is about to go.
    pub(super) fn flush_ink(&mut self) {
        self.ink.finish();
        self.send_ink_notes(0.0);
        self.save_ink();
    }

    /// Opens another file, after writing this one's ink.
    pub fn open_file(&mut self, path: PathBuf) {
        self.flush_ink();
        self.library.open(path);
    }
}
