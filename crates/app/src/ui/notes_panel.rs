//! The notes panel on the right: the open document's typed side notes and the one being typed.
//! Its handwriting notebook is a pane of its own (`dock.rs`).

use eframe::egui::{self, Context, Key, Modifiers, Ui};
use keymap::ActionId;
use notes::{NoteFilter, PaletteColor, SideNote};

use super::{note_body, note_filters};
use crate::app::State;
use crate::maths::Maths;
use crate::notes_state::NoteChange;

const WIDTH: f32 = 260.0;

pub(super) const NO_DATABASE: &str = "Notes are off: the database could not be read.";

/// What a click in the panel asked for.
enum Asked {
    Close,
    Add,
    Go(String),
    Edit(String),
    Save,
    Cancel,
    Delete,
    Filter(NoteFilter),
    /// The handwriting notebook, in place of this panel.
    Notebook,
}

/// Opens the panel with a new note on `page`, about the words in `rect` if given. Nothing is
/// started while another file is on its way.
pub(super) fn start(
    state: &mut State,
    page: u32,
    rect: Option<(f32, f32, f32, f32)>,
    quote: String,
) {
    if state.view.opening {
        return;
    }
    state.panel.open = true;
    state.panel.handwritten = false;
    let note = SideNote {
        id: ink::new_id(),
        page,
        rect,
        quote,
        body: String::new(),
        color: None,
        tags: String::new(),
    };
    let change = state.doc.notes.start(note);
    state.write_note(change);
}

/// Paints the panel while it is open. Call before the pages, so its keys win.
pub fn show(ctx: &Context, state: &mut State) {
    if !state.panel.open || state.panel.handwritten || state.doc.handle().is_none() {
        return;
    }

    // Taken before the text field sees them, and only from it: Esc elsewhere keeps the words.
    let typing = state.doc.notes.draft.as_ref().is_some_and(|d| d.typing);
    let (save_key, cancel_key) = ctx.input_mut(|i| {
        (
            typing && i.consume_key(Modifiers::CTRL, Key::Enter),
            typing && i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    let mut asked = None;
    egui::SidePanel::right("side_notes")
        .default_width(WIDTH)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(ActionId::SideNotes.label());
                if ui.small_button("×").clicked() {
                    asked = Some(Asked::Close);
                }
            });
            ui.horizontal(|ui| {
                // Already showing; the other opens the notebook's pane.
                let _ = ui.selectable_label(true, ActionId::TypedNotes.label());
                let pen = ui.selectable_label(false, ActionId::Notebook.label());
                if pen.clicked() {
                    asked = Some(Asked::Notebook);
                }
            });
            asked = contents(ui, state).or(asked.take());
        });
    if save_key {
        asked = Some(Asked::Save);
    }
    if cancel_key {
        asked = Some(Asked::Cancel);
    }
    let Some(asked) = asked else {
        return;
    };
    match asked {
        Asked::Close => {
            state.commit_note();
            state.panel.open = false;
        }
        Asked::Notebook => {
            state.commit_note();
            state.panel.handwritten = true;
        }
        Asked::Add => start(state, state.view.current_page, None, String::new()),
        Asked::Go(id) => {
            let mut list = state.doc.notes.list.iter().flatten();
            if let Some(note) = list.find(|n| n.id == id) {
                state.view.jump_to_note = Some((note.page, note.rect));
                state.doc.notes.shown = Some(id);
                ctx.request_repaint();
            }
        }
        // What is typed now would go when the other file arrives.
        Asked::Edit(_) if state.view.opening => {}
        Asked::Edit(id) => {
            let change = state.doc.notes.edit(&id);
            state.write_note(change);
        }
        Asked::Save => state.commit_note(),
        Asked::Cancel => state.doc.notes.discard(),
        Asked::Delete => {
            let change = state.doc.notes.delete();
            state.write_note(change);
        }
        Asked::Filter(filter) => {
            state.doc.notes.filter.clone_from(&filter);
            state.write_note(Some(NoteChange::Filter(filter)));
            ctx.request_repaint();
        }
    }
}

fn contents(ui: &mut Ui, state: &mut State) -> Option<Asked> {
    let page = state.view.current_page;
    let notes = &mut state.doc.notes;
    let Some(list) = &notes.list else {
        ui.label(NO_DATABASE);
        return None;
    };
    let mut asked = None;
    let add = format!("Add note on page {}", page + 1);
    if ui.button(add).clicked() {
        asked = Some(Asked::Add);
    }
    ui.separator();
    let filter = &notes.filter;
    if !list.is_empty() || *filter != NoteFilter::default() {
        if let Some(next) = note_filters::bar(ui, list, filter, &state.palette) {
            asked = Some(Asked::Filter(next));
        }
    }
    let palette = &state.palette;

    let draft = &mut notes.draft;
    let editing = draft.as_ref().map(|d| d.note.id.clone());
    let new = editing
        .as_ref()
        .is_some_and(|id| list.iter().all(|n| n.id != *id));
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            if let Some(draft) = draft.as_mut().filter(|_| new) {
                asked = editor(ui, draft, palette, false).or(asked.take());
            }
            let mut listed = 0;
            for note in list {
                match draft.as_mut().filter(|d| d.note.id == note.id) {
                    // Shown while typed, whatever the filter says.
                    Some(draft) => asked = editor(ui, draft, palette, true).or(asked.take()),
                    None if !notes.filter.matches(note) => continue,
                    None => {
                        let shown = notes.shown.as_ref() == Some(&note.id);
                        asked = card(ui, note, shown, &mut notes.maths).or(asked.take());
                    }
                }
                listed += 1;
            }
            if list.is_empty() && !new {
                ui.weak("Nothing yet. Select words and press Note, or add one on the page.");
            } else if listed == 0 && !new {
                ui.weak("No note matches the filter.");
            }
        });
    asked
}

fn heading(ui: &mut Ui, note: &SideNote) {
    ui.weak(format!("p. {}", note.page + 1));
    if !note.quote.is_empty() {
        ui.label(egui::RichText::new(&note.quote).italics().weak());
    }
}

/// A note; a click anywhere but Edit goes to its place.
fn card(ui: &mut Ui, note: &SideNote, shown: bool, maths: &mut Maths) -> Option<Asked> {
    let mut edit = false;
    let mut frame = egui::Frame::group(ui.style());
    if shown {
        frame = frame.stroke(ui.visuals().selection.stroke);
    }
    let card = ui.scope_builder(
        egui::UiBuilder::new()
            .id_salt(&note.id)
            .sense(egui::Sense::click()),
        |ui| {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                // Not selectable, so that a click on the words reaches the card.
                ui.style_mut().interaction.selectable_labels = false;
                heading(ui, note);
                note_filters::marks(ui, note);
                note_body::show(ui, &note.body, maths);
                edit = ui.small_button(ActionId::EditNote.label()).clicked();
            });
        },
    );
    if edit {
        return Some(Asked::Edit(note.id.clone()));
    }
    card.response.clicked().then(|| Asked::Go(note.id.clone()))
}

fn editor(
    ui: &mut Ui,
    draft: &mut crate::notes_state::Draft,
    palette: &[PaletteColor],
    deletable: bool,
) -> Option<Asked> {
    let mut asked = None;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        heading(ui, &draft.note);
        let field = egui::TextEdit::multiline(&mut draft.note.body)
            .id_salt(&draft.note.id)
            .desired_rows(4)
            .desired_width(f32::INFINITY);
        let response = ui.add(field);
        if std::mem::take(&mut draft.focus) {
            response.request_focus();
            response.scroll_to_me(None);
        }
        let tags = note_filters::fields(ui, &mut draft.note, palette);
        draft.typing = response.has_focus() || tags.has_focus();
        ui.horizontal(|ui| {
            let blank = draft.note.body.trim().is_empty();
            let save = egui::Button::new(ActionId::SaveNote.label());
            let save = ui
                .add_enabled(!blank, save)
                .on_hover_text(ActionId::SaveNote.default_shortcut());
            if save.clicked() {
                asked = Some(Asked::Save);
            }
            if ui.button(ActionId::CancelNote.label()).clicked() {
                asked = Some(Asked::Cancel);
            }
            if deletable && ui.button(ActionId::DeleteNote.label()).clicked() {
                asked = Some(Asked::Delete);
            }
        });
    });
    asked
}
