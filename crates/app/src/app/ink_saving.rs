//! Passing the ink on: each change to the database at once, and the PDF after a pause.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::Context;

use super::State;
use crate::{annotations, searchable};

impl State {
    /// Reads which pointer is in use in the window `ctx` is painting, before anything there that
    /// takes the pen.
    pub fn sense_pen(&mut self, ctx: &Context, typing: bool) {
        let menu_open = ctx.is_context_menu_open();
        let (ink, sheet) = (&mut self.ink, &mut self.doc.ink);
        ink.pen.window = ctx.viewport_id();
        ctx.input(|i| ink.sense(sheet, &i.events, typing, i.time, menu_open));
    }

    /// Ends the stroke being drawn, if any, and keeps it. It is always on the side in use.
    pub fn finish_stroke(&mut self) {
        if !self.away {
            self.ink.finish(&mut self.doc.ink);
        }
    }

    /// Sends the database what happened to the ink this frame, and writes the PDF once the pen
    /// has rested.
    pub(super) fn keep_ink(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        self.send_ink_notes(now);
        let due = self.doc.ink.due_in(now);
        let Some(wait) = due.filter(|_| self.ink.resting()) else {
            return;
        };
        // Not under something that holds an annotation's place: taking ink out moves it.
        let held = annotations::busy(self) || self.doc.saving.is_some() || self.view.drag.is_some();
        if wait > 0.0 || held {
            ctx.request_repaint_after(Duration::from_secs_f64(wait.max(0.1)));
            return;
        }
        self.save_ink();
    }

    pub(super) fn send_ink_notes(&mut self, now: f64) {
        let notes = self.doc.ink.take_notes(now);
        if notes.is_empty() {
            return;
        }
        match self.doc.kept() {
            Some(doc) => self.library.note_ink(doc, notes),
            // Unidentified, it can be neither kept nor written, though it stays on screen.
            None => annotations::say(
                self,
                "Drawing not saved: the file could not be read.".into(),
            ),
        }
    }

    fn save_ink(&mut self) {
        let Some(doc) = self.doc.kept() else {
            return;
        };
        if let Some(batch) = self.doc.ink.take_batch() {
            annotations::save_ink(self, doc, batch);
        }
    }

    /// Writes all ink that waits, pause or not: the document is about to go.
    pub(super) fn flush_ink(&mut self) {
        self.finish_stroke();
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
        self.view.opening = true;
        self.view.rereading = false;
        self.view.open_at = None;
        // Read again, it is replaced in both views.
        let again = matches!(&self.doc.opened, Some(opened) if opened.path == path);
        if again {
            // Read to the end meanwhile, its words would be written behind the back of the new one.
            searchable::closing(self);
        }
        if let Some(other) = self.other.as_mut().filter(|o| again && o.doc.is_none()) {
            other.view.rereading |= !other.view.opening;
            other.view.opening = true;
        }
        self.library.open_in(path, self.view.id);
    }
}
