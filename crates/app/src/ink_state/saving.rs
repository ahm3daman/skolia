//! What of the ink is still to be kept in the database and written into the PDF (ADR-0010).

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use ink::{Stroke, NOTEBOOK};
use notes::{Status, StoredStroke};

use super::{Drawn, Sheet};

/// Seconds without a change to the ink before the PDF is written.
pub const PAUSE: f64 = 2.0;

/// Something that happened to the ink, for the database.
#[derive(Debug, Clone, PartialEq)]
pub enum Note {
    Drew {
        page: u32,
        id: String,
        stroke: Stroke,
    },
    Erased {
        id: String,
        /// The PDF has the stroke or may be getting it.
        in_file: bool,
    },
}

/// One save's worth of ink.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Batch {
    /// Strokes to put in the file, as `(page, name, stroke)`.
    pub add: Vec<(u32, String, Stroke)>,
    /// Strokes to take out of it, as `(page, name)`.
    pub remove: Vec<(u32, String)>,
}

impl Batch {
    /// The pages it alters, in order.
    pub fn pages(&self) -> Vec<u32> {
        let added = self.add.iter().map(|(page, ..)| *page);
        let removed = self.remove.iter().map(|(page, _)| *page);
        let mut pages: Vec<u32> = added.chain(removed).collect();
        pages.sort_unstable();
        pages.dedup();
        pages
    }
}

/// The ink's state as regards the database and the file.
#[derive(Default)]
pub struct Unsaved {
    /// Not yet passed to the database.
    pub notes: Vec<Note>,
    /// Erased strokes the file may still hold, as `(page, name)`.
    pub gone: Vec<(u32, String)>,
    /// The name of every stroke of this document: what a page render is to leave out, as the app
    /// draws them itself.
    pub names: Arc<HashSet<String>>,
    /// The saves under way, oldest first; closing or opening can start one during another.
    batches: VecDeque<Batch>,
    /// When the ink last changed; `None` once nothing waits, or after a save that failed.
    changed: Option<f64>,
    /// Ink was loaded that the file does not have yet.
    loaded: bool,
}

impl Sheet {
    /// Takes up a document's ink as the database kept it.
    // shortcut: smooths and triangulates every stroke at once, on the UI thread; do it a page at
    // a time if a heavily written book opens slowly.
    pub fn load(&mut self, strokes: Vec<StoredStroke>) {
        let names = Arc::make_mut(&mut self.unsaved.names);
        for kept in strokes {
            if kept.page < NOTEBOOK {
                names.insert(kept.id.clone());
                self.unsaved.loaded |= kept.status != Status::Saved;
            }
            if kept.status == Status::Erased {
                self.unsaved.gone.push((kept.page, kept.id));
                continue;
            }
            let mut drawn = Drawn::new(kept.id, kept.status == Status::Saved, kept.stroke);
            drawn.kept = true;
            self.pages.entry(kept.page).or_default().push(drawn);
        }
    }

    /// What the database is to hear of, at `now`.
    pub fn take_notes(&mut self, now: f64) -> Vec<Note> {
        let unsaved = &mut self.unsaved;
        if !unsaved.notes.is_empty() || std::mem::take(&mut unsaved.loaded) {
            unsaved.changed = Some(now);
        }
        std::mem::take(&mut unsaved.notes)
    }

    fn waiting(&self) -> bool {
        let mut drawn = self.pages.iter().filter(|(&page, _)| page < NOTEBOOK);
        !self.unsaved.gone.is_empty() || drawn.any(|(_, s)| s.iter().any(|d| !d.in_file))
    }

    /// Whether the file has all of it and no save is under way.
    #[cfg(test)]
    pub fn settled(&self) -> bool {
        self.unsaved.batches.is_empty() && !self.waiting()
    }

    /// Seconds from `now` until the file should be written; `None` if nothing is due.
    pub fn due_in(&self, now: f64) -> Option<f64> {
        let changed = self.unsaved.changed?;
        let idle = self.unsaved.batches.is_empty();
        (idle && self.waiting()).then(|| (changed + PAUSE - now).max(0.0))
    }

    /// What the file does not have yet, which counts as being saved from now on.
    pub fn take_batch(&mut self) -> Option<Batch> {
        if !self.waiting() {
            return None;
        }
        let mut batch = Batch {
            remove: std::mem::take(&mut self.unsaved.gone),
            ..Batch::default()
        };
        let in_pdf = self.pages.iter_mut().filter(|(&page, _)| page < NOTEBOOK);
        for (&page, strokes) in in_pdf {
            for drawn in strokes.iter_mut().filter(|d| !d.in_file) {
                drawn.in_file = true;
                let stroke = drawn.stroke.clone();
                batch.add.push((page, drawn.id.clone(), stroke));
            }
        }
        self.unsaved.changed = None;
        self.unsaved.batches.push_back(batch.clone());
        Some(batch)
    }

    /// The oldest save has ended, well or not; returns whether it was to take anything out of the file,
    /// which moves the places of the annotations after it. What failed waits for the next change.
    pub fn save_ended(&mut self, written: bool) -> bool {
        let Some(batch) = self.unsaved.batches.pop_front() else {
            return false;
        };
        let removing = !batch.remove.is_empty();
        if !written {
            let failed: HashSet<&str> = batch.add.iter().map(|(_, id, _)| id.as_str()).collect();
            let strokes = self.pages.values_mut().flatten();
            for drawn in strokes.filter(|d| failed.contains(d.id.as_str())) {
                drawn.in_file = false;
            }
            self.unsaved.gone.extend(batch.remove);
        }
        removing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ink::{Brush, Kind, Sample};

    fn kept(id: &str, status: Status) -> StoredStroke {
        let sample = Sample {
            x: 1.0,
            y: 1.0,
            pressure: 0.5,
            time: 0.0,
        };
        StoredStroke {
            id: id.into(),
            page: 2,
            stroke: Stroke {
                brush: Brush::new(Kind::Pen, [0; 3]),
                samples: vec![sample],
            },
            status,
        }
    }

    fn names(batch: &Batch) -> (Vec<&str>, Vec<&str>) {
        let added = batch.add.iter().map(|(_, id, _)| id.as_str()).collect();
        let removed = batch.remove.iter().map(|(_, id)| id.as_str()).collect();
        (added, removed)
    }

    #[test]
    fn what_was_kept_but_not_written_is_due_after_a_pause() {
        let mut ink = Sheet::default();
        ink.load(vec![
            kept("saved", Status::Saved),
            kept("new", Status::New),
            kept("erased", Status::Erased),
        ]);
        assert_eq!(ink.pages[&2].len(), 2);
        assert_eq!(ink.unsaved.names.len(), 3, "the erased one is not rendered");
        assert_eq!(ink.due_in(10.0), None, "not yet heard of");
        assert!(ink.take_notes(10.0).is_empty());
        assert_eq!(ink.due_in(10.5), Some(PAUSE - 0.5));
        assert_eq!(ink.due_in(20.0), Some(0.0));

        let batch = ink.take_batch().expect("something to save");
        assert_eq!(names(&batch), (vec!["new"], vec!["erased"]));
        assert_eq!(batch.pages(), [2]);
        assert_eq!(ink.due_in(20.0), None);
        assert!(ink.save_ended(true));
        assert_eq!(ink.take_batch(), None);
    }

    /// Rubs out everything on page 2.
    fn rub_out(ink: &mut Sheet) {
        ink.erase(2, (0.0, 1.0), (2.0, 1.0), 5.0);
    }

    #[test]
    fn a_kept_stroke_is_taken_out_of_the_file_even_if_it_was_not_recorded_there() {
        // As after a crash between the save and the record of it.
        let mut ink = Sheet::default();
        ink.load(vec![kept("maybe", Status::New)]);
        rub_out(&mut ink);

        let batch = ink.take_batch().expect("to take out");
        assert_eq!(names(&batch), (vec![], vec!["maybe"]));
        let erased = Note::Erased {
            id: "maybe".into(),
            in_file: true,
        };
        assert_eq!(ink.take_notes(0.0), [erased]);
    }

    #[test]
    fn a_stroke_erased_while_it_is_being_saved_is_taken_out_next() {
        for written in [true, false] {
            let mut ink = Sheet::default();
            ink.load(vec![kept("mine", Status::New)]);
            ink.take_batch();
            rub_out(&mut ink);
            ink.save_ended(written);
            let batch = ink.take_batch().expect("to take out");
            assert_eq!(names(&batch), (vec![], vec!["mine"]), "{written}");
        }
    }

    #[test]
    fn a_second_save_does_not_take_the_first_ones_reply() {
        let mut ink = Sheet::default();
        ink.load(vec![kept("first", Status::New)]);
        ink.take_batch();
        ink.load(vec![kept("second", Status::New)]);
        ink.take_batch();
        // The replies come in the order asked.
        ink.save_ended(false);
        ink.save_ended(true);
        let batch = ink.take_batch().expect("the one that failed");
        assert_eq!(names(&batch), (vec!["first"], vec![]));
    }

    #[test]
    fn notebook_strokes_never_go_to_the_file() {
        let mut ink = Sheet::default();
        let mut old = kept("old", Status::New);
        old.page = NOTEBOOK;
        ink.load(vec![old]);
        assert!(ink.take_notes(0.0).is_empty());
        assert_eq!(ink.due_in(100.0), None);
        assert_eq!(ink.take_batch(), None);
        assert!(ink.unsaved.names.is_empty());

        // Rubbed out, it is forgotten, not remembered for taking out of the file.
        ink.erase(NOTEBOOK, (0.0, 1.0), (2.0, 1.0), 5.0);
        let erased = Note::Erased {
            id: "old".into(),
            in_file: false,
        };
        assert_eq!(ink.take_notes(0.0), [erased]);
        assert_eq!(ink.take_batch(), None);
    }

    #[test]
    fn a_failed_save_waits_for_the_next_change_and_then_takes_it_all() {
        let mut ink = Sheet::default();
        ink.load(vec![kept("new", Status::New), kept("old", Status::Erased)]);
        ink.take_notes(0.0);
        ink.take_batch();
        ink.save_ended(false);
        assert_eq!(ink.due_in(100.0), None, "no retrying in a loop");
        let batch = ink.take_batch().expect("still waiting");
        assert_eq!(names(&batch), (vec!["new"], vec!["old"]));
    }
}
