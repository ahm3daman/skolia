//! The open document's side notes and the one being typed. Changes are returned for the caller to
//! send to the database; nothing here touches it.

use eframe::egui::Id;
use notes::{NoteFilter, Paper, PlaceMark, SideNote};

use crate::clips::Picture;
use crate::maths::Maths;
use crate::ui::dock::Arrange;

/// A change to write to the database.
#[derive(Debug, Clone, PartialEq)]
pub enum NoteChange {
    Keep(SideNote),
    Delete(String),
    Filter(NoteFilter),
    Mark(PlaceMark),
}

impl NoteChange {
    /// What to call it if it cannot be written.
    pub fn name(&self) -> &'static str {
        match self {
            NoteChange::Mark(_) => "Mark",
            _ => "Note",
        }
    }
}

/// The note being typed: new if `list` has none of its id.
pub struct Draft {
    pub note: SideNote,
    /// Set until the text field has been given the keyboard.
    pub focus: bool,
    /// Whether the text field had the keyboard last frame.
    pub typing: bool,
}

/// Where a note points: its page, and the box on it if it is about words.
pub type Place = (u32, Option<(f32, f32, f32, f32)>);

#[derive(Default)]
pub struct NotesState {
    /// Whether the panel shows.
    pub open: bool,
    /// The panel shows the handwriting notebook, not the typed notes.
    pub handwritten: bool,
    /// What the open document's notebook pages are printed with.
    pub paper: Paper,
    /// The most notebook pages shown for this document. Never fewer again while it is open: pages
    /// going from under a held eraser would put it on another.
    pub notebook_pages: u32,
    /// Which of the open document's notes are listed.
    pub filter: NoteFilter,
    /// By page; `None` if there is no database to keep notes in.
    pub list: Option<Vec<SideNote>>,
    pub draft: Option<Draft>,
    /// The note last clicked, whose words are outlined.
    pub shown: Option<String>,
    /// Set by a click on a note, for the viewer to scroll there on the next frame.
    pub jump: Option<Place>,
    /// The formulas in this document's notes.
    pub maths: Maths,
    /// The notebook is in a window of its own.
    pub windowed: bool,
    /// Set by a notebook button, for the panes to be laid out so.
    pub arrange: Option<Arrange>,
    /// The pictures on the open document's notebook pages.
    pub pictures: Vec<Picture>,
    /// Where the notebook was last scrolled: its ui, a page's height then, and the offset.
    pub notebook_at: Option<(Id, f32, f32)>,
}

impl NotesState {
    /// Takes a newly opened document's notes; the panel stays as it was.
    pub fn load(&mut self, list: Option<Vec<SideNote>>, paper: Paper, filter: NoteFilter) {
        *self = Self {
            open: self.open,
            handwritten: self.handwritten,
            windowed: self.windowed,
            paper,
            list,
            filter,
            ..Self::default()
        };
    }

    /// The box to outline on `page`.
    pub fn outlined(&self, page: u32) -> Option<(f32, f32, f32, f32)> {
        let id = self.shown.as_ref().filter(|_| self.open)?;
        let note = self.list.as_ref()?.iter().find(|n| n.id == *id)?;
        note.rect
            .filter(|_| note.page == page && self.filter.matches(note))
    }

    /// Starts typing `note`, saving whatever was being typed before.
    #[must_use]
    pub fn start(&mut self, note: SideNote) -> Option<NoteChange> {
        // No database, nothing to type into.
        self.list.as_ref()?;
        let change = self.commit();
        self.draft = Some(Draft {
            note,
            focus: true,
            typing: false,
        });
        change
    }

    /// Starts editing the note `id`, saving whatever was being typed before.
    #[must_use]
    pub fn edit(&mut self, id: &str) -> Option<NoteChange> {
        let change = self.commit();
        let note = self.list.as_ref()?.iter().find(|n| n.id == id)?.clone();
        // Nothing else is typed: `commit` has just taken it.
        let _ = self.start(note);
        change
    }

    /// Puts what is typed into the list and says what to write. A blank one writes nothing, and
    /// leaves a note that had words as it was.
    #[must_use]
    pub fn commit(&mut self) -> Option<NoteChange> {
        let mut note = self.draft.take()?.note;
        note.body.truncate(note.body.trim_end().len());
        if note.body.is_empty() {
            return None;
        }
        let list = self.list.as_mut()?;
        match list.iter_mut().find(|n| n.id == note.id) {
            Some(old) if *old == note => return None,
            Some(old) => old.clone_from(&note),
            None => {
                let at = list.partition_point(|n| n.page <= note.page);
                list.insert(at, note.clone());
            }
        }
        Some(NoteChange::Keep(note))
    }

    /// Gives up what is typed.
    pub fn discard(&mut self) {
        self.draft = None;
    }

    /// Takes the note being edited out.
    #[must_use]
    pub fn delete(&mut self) -> Option<NoteChange> {
        let id = self.draft.take()?.note.id;
        let list = self.list.as_mut()?;
        let at = list.iter().position(|n| n.id == id)?;
        list.remove(at);
        Some(NoteChange::Delete(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, page: u32, body: &str) -> SideNote {
        SideNote {
            id: id.into(),
            page,
            rect: Some((1.0, 2.0, 3.0, 4.0)),
            quote: String::new(),
            body: body.into(),
            color: None,
            tags: String::new(),
        }
    }

    fn typed(state: &mut NotesState, note: SideNote) -> Option<NoteChange> {
        assert_eq!(state.start(note), None);
        state.commit()
    }

    fn ids(state: &NotesState) -> Vec<&str> {
        let list = state.list.iter().flatten();
        list.map(|n| n.id.as_str()).collect()
    }

    #[test]
    fn notes_are_listed_by_page_edited_in_place_and_deleted() {
        let mut state = NotesState::default();
        state.load(Some(Vec::new()), Paper::default(), NoteFilter::default());
        for (id, page) in [("b", 2), ("a", 0), ("c", 2)] {
            let kept = note(id, page, "words  \n");
            let written = NoteChange::Keep(note(id, page, "words"));
            assert_eq!(typed(&mut state, kept), Some(written));
        }
        assert_eq!(ids(&state), ["a", "b", "c"]);

        // Opened and left alone, or emptied: nothing to write.
        assert_eq!(state.edit("b"), None);
        assert_eq!(state.commit(), None);
        assert_eq!(state.edit("b"), None);
        state.draft.as_mut().unwrap().note.body = " ".into();
        assert_eq!(state.commit(), None);
        assert_eq!(state.list.as_ref().unwrap()[1].body, "words");

        // Starting another saves the one being typed.
        assert_eq!(state.edit("b"), None);
        state.draft.as_mut().unwrap().note.body = "more".into();
        assert_eq!(
            state.edit("c"),
            Some(NoteChange::Keep(note("b", 2, "more")))
        );
        assert_eq!(state.delete(), Some(NoteChange::Delete("c".into())));
        assert_eq!(ids(&state), ["a", "b"]);
    }

    #[test]
    fn a_discarded_note_and_one_with_no_database_go_nowhere() {
        let mut state = NotesState::default();
        state.load(Some(Vec::new()), Paper::default(), NoteFilter::default());
        assert_eq!(state.start(note("a", 0, "typed")), None);
        state.discard();
        assert_eq!(state.commit(), None);

        state.load(None, Paper::default(), NoteFilter::default());
        assert_eq!(state.start(note("a", 0, "typed")), None);
        assert!(state.draft.is_none());
    }

    #[test]
    fn only_the_clicked_notes_page_is_outlined_and_only_while_the_panel_shows() {
        let mut state = NotesState::default();
        let list = Some(vec![note("a", 3, "words")]);
        state.load(list, Paper::default(), NoteFilter::default());
        state.shown = Some("a".into());
        assert_eq!(state.outlined(3), None);
        state.open = true;
        assert!(state.outlined(3).is_some());
        assert_eq!(state.outlined(2), None);
        state.load(None, Paper::default(), NoteFilter::default());
        assert!(state.open && state.shown.is_none());
    }
}
