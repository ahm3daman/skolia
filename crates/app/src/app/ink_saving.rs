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
        if notes.is_empty() {
            return;
        }
        match self.doc_key.clone() {
            Some(key) => self.library.note_ink(key, notes),
            // With no key it can be neither kept nor written, though it stays on screen.
            None => annotations::say(
                self,
                "Drawing not saved: the file could not be read.".into(),
            ),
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
        // Now, so the worker writes it before it reads the notes of the next file.
        self.commit_note();
        // shortcut: a second pick before the first file is in clears this early; count them if
        // ink is ever lost that way.
        self.opening = true;
        self.open_at = None;
        self.library.open(path);
    }
}
