//! The rows above the pages: the zoom, page mode and tool buttons, and the find bar.

use eframe::egui::{self, Context, Key, Modifiers, Ui};
use engine::{DocHandle, MarkKind};

use crate::app::{State, ZoomMode};

use super::brush_panel;
use super::layout::{zoomed_in, zoomed_out};
use super::overlays::page_mode_action;

/// Paints the buttons and returns the zoom one of them asked for. `scale` is the one shown now.
pub(super) fn show(ui: &mut Ui, state: &mut State, scale: f32) -> Option<ZoomMode> {
    // Wrapped, so a narrow window keeps every button in reach.
    ui.horizontal_wrapped(|ui| {
        let mut requested = None;
        if ui.button(keymap::ActionId::FitWidth.label()).clicked() {
            requested = Some(ZoomMode::FitWidth);
        }
        if ui.button(keymap::ActionId::FitPage.label()).clicked() {
            requested = Some(ZoomMode::FitPage);
        }
        if ui.button(keymap::ActionId::ZoomOut.label()).clicked() {
            requested = Some(zoomed_out(scale));
        }
        if ui.button(keymap::ActionId::ZoomIn.label()).clicked() {
            requested = Some(zoomed_in(scale));
        }
        ui.label(format!("{:.0}%", scale * 100.0));
        egui::ComboBox::from_id_salt("page_mode")
            .selected_text(page_mode_action(state.page_mode).label())
            .show_ui(ui, |ui| {
                for mode in theme::PageMode::ALL {
                    let label = page_mode_action(mode).label();
                    ui.selectable_value(&mut state.page_mode, mode, label);
                }
            });
        ui.separator();
        // Pressed, the next click or drag on a page makes one. Comments are made on text.
        for (tool, action) in [
            (MarkKind::TextBox, keymap::ActionId::AddTextBox),
            (MarkKind::Highlight, keymap::ActionId::AddAreaHighlight),
        ] {
            let armed = state.tool == Some(tool);
            if ui.selectable_label(armed, action.label()).clicked() {
                brush_panel::hold(state, None);
                state.tool = (!armed).then_some(tool);
            }
        }
        // Picks up the brush last held; its card chooses another.
        let held = state.ink.held;
        let pen = ui.selectable_label(held.is_some(), keymap::ActionId::BrushPen.label());
        if pen.clicked() {
            brush_panel::hold(state, held.is_none().then_some(state.ink.last));
        }
        ui.separator();
        let open = state.notes.open;
        if ui
            .selectable_label(open, keymap::ActionId::SideNotes.label())
            .clicked()
        {
            state.commit_note();
            state.notes.open = !open;
        }
        requested
    })
    .inner
}

/// Takes the find keys, and paints the find bar while it is open.
pub(super) fn find(ui: &mut Ui, ctx: &Context, state: &mut State, doc: DocHandle) {
    let (find_next, find_prev) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::F3),
            i.consume_key(Modifiers::SHIFT, Key::F3),
        )
    });
    if find_next {
        state.search.go_next();
    }
    if find_prev {
        state.search.go_previous();
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F)) {
        state.search.open = true;
        state.search.request_focus = true;
    }
    if state.search.open && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        state.search.close();
    }
    if !state.search.open {
        return;
    }

    ui.horizontal(|ui| {
        ui.label(keymap::ActionId::Find.label());
        let response = ui.text_edit_singleline(&mut state.search.query);
        if state.search.request_focus {
            response.request_focus();
            state.search.request_focus = false;
        }
        if response.changed() {
            let query = state.search.query.clone();
            state.search.start_search(&state.engine, doc, query);
        }
        let submitted = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));

        let status = if state.search.query.is_empty() {
            String::new()
        } else if state.search.is_searching() && state.search.hits.is_empty() {
            "Searching…".to_string()
        } else if state.search.hits.is_empty() {
            "No results".to_string()
        } else {
            format!(
                "{}/{}",
                state.search.current.map(|c| c + 1).unwrap_or(0),
                state.search.hits.len()
            )
        };
        ui.label(status);

        if ui.button(keymap::ActionId::FindPrevious.label()).clicked() {
            state.search.go_previous();
        }
        if ui.button(keymap::ActionId::FindNext.label()).clicked() || submitted {
            state.search.go_next();
        }
        if ui.button(keymap::ActionId::FindClose.label()).clicked() {
            state.search.close();
        }
    });
}
