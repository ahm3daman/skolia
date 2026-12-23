//! The notebook in a window of its own, for a second monitor (ADR-0015). Pen, mouse and keys
//! reach each window apart from the other, so what `app.rs` does with them is done here again.

use eframe::egui::{self, Context, ViewportBuilder, ViewportClass, ViewportCommand, ViewportId};
use ink::NOTEBOOK;
use keymap::ActionId;

use super::{brush_panel, dock::keep_focus, notebook, overlays::show_save_error};
use crate::app::State;

/// Whether the notebook is in its own window just now.
pub(super) fn shows(state: &State) -> bool {
    let open = state.opened.as_ref().is_some_and(|o| o.doc.is_ok());
    open && state.notes.open && state.notes.handwritten && state.notes.windowed
}

/// Whether a release, or its absence, in one window says anything about a stroke on `page`: a
/// window knows only its own pointer.
pub fn ends_here(page: u32, windowed: bool, in_notebook_window: bool) -> bool {
    (windowed && page >= NOTEBOOK) == in_notebook_window
}

/// Ends a stroke that this window's pointer has let go of.
pub fn release(ctx: &Context, state: &mut State, in_notebook_window: bool) {
    if ctx.input(|i| i.pointer.primary_down() && i.focused) {
        return;
    }
    let live = state.ink.live.as_ref().map(|live| live.page);
    let windowed = shows(state);
    if live.is_some_and(|page| ends_here(page, windowed, in_notebook_window)) {
        state.ink.finish();
    }
}

/// Call once a frame, after the main window's panes.
pub fn show(ctx: &Context, state: &mut State) {
    if !shows(state) {
        return;
    }
    let builder = ViewportBuilder::default()
        .with_title(format!("Skolia {}", ActionId::NotebookPane.label()))
        .with_inner_size([620.0, 800.0]);
    let id = ViewportId::from_hash_of("notebook");
    // shortcut: eframe's `raw_input_hook` is the main window's alone, so a touchpad scrolls
    // here with egui's easing (`touchpad.rs`); rewrite this window's events if that is felt.
    ctx.show_viewport_immediate(id, builder, |ctx, class| {
        // With no windows to be had, as in tests, it floats inside this one, which has read the
        // pointer already.
        if class == ViewportClass::Embedded {
            let title = ActionId::NotebookPane.label();
            egui::Window::new(title)
                .default_size([420.0, 500.0])
                .show(ctx, |ui| notebook::pane(ui, state));
            return;
        }
        keep_focus(ctx);
        let typing = ctx.wants_keyboard_input();
        let menu_open = ctx.is_context_menu_open();
        let ink = &mut state.ink;
        ink.pen.window = ctx.viewport_id();
        ctx.input(|i| ink.sense(&i.events, typing, i.time, menu_open));
        brush_panel::keys(ctx, state);
        state.brush_area = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            // The main window has them too, but may be on another screen or behind.
            show_save_error(ui, state);
            notebook::pane(ui, state);
        });
        if let Some(area) = state.brush_area {
            brush_panel::show(ctx, state, area);
        }
        release(ctx, state, true);
        // A link was followed: the page it leads to is in the other window.
        if state.notes.jump.is_some() {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            state.notes.windowed = false;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_window_ends_only_its_own_strokes() {
        // All in one window.
        assert!(ends_here(0, false, false) && ends_here(NOTEBOOK, false, false));
        // The notebook apart: the main window must leave its stroke alone.
        assert!(!ends_here(NOTEBOOK, true, false) && ends_here(NOTEBOOK, true, true));
        assert!(ends_here(0, true, false) && !ends_here(0, true, true));
    }
}
