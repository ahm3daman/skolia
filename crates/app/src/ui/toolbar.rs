//! The rows above the pages: the zoom, page mode and tool buttons, and the find bar.

use eframe::egui::{self, Context, Key, Modifiers, Ui};
use engine::{DocHandle, MarkKind};

use crate::app::{SideAsk, State, ZoomMode};

use super::brush_panel;
use super::layout::{zoomed_in, zoomed_out};
use super::overlays::page_mode_action;

/// Paints the buttons and returns the zoom one of them asked for. `scale` is the one shown now.
pub(super) fn show(ui: &mut Ui, state: &mut State, scale: f32) -> Option<ZoomMode> {
    // Wrapped, so a narrow window keeps every button in reach.
    ui.horizontal_wrapped(|ui| {
        let mut requested = None;
        // First, so it sits beside the pane it works.
        side_panel_button(ui, &mut state.sidebar_open);
        if !state.sidebar_open {
            state.doc.cancel_thumbnails();
        }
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
        let open = state.panel.open;
        if ui
            .selectable_label(open, keymap::ActionId::SideNotes.label())
            .clicked()
        {
            state.commit_note();
            state.panel.open = !open;
        }
        if ui.button(keymap::ActionId::Library.label()).clicked() {
            super::library::toggle(state);
        }
        let split = keymap::ActionId::SplitView;
        let button = ui.selectable_label(state.other.is_some(), split.label());
        if button.on_hover_text(split.default_shortcut()).clicked() {
            state.side_ask = Some(SideAsk::Split);
            ui.ctx().request_repaint();
        }
        super::ruler::button(ui, state);
        super::searchable::button(ui, state);
        requested
    })
    .inner
}

/// The id of the button that shows or hides the sidebar, which has no words to be found by.
pub const SIDE_PANEL_BUTTON: &str = "side_panel_button";

/// A window with a bar down its left side.
fn side_panel_button(ui: &mut Ui, open: &mut bool) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(22.0), egui::Sense::hover());
    let id = egui::Id::new(SIDE_PANEL_BUTTON);
    let button = ui.interact(rect, id, egui::Sense::click());
    let look = ui.style().interact(&button);
    if button.hovered() {
        ui.painter()
            .rect_filled(rect, look.rounding, look.weak_bg_fill);
    }
    let line = egui::Stroke::new(1.5_f32, look.fg_stroke.color);
    let window = egui::Rect::from_center_size(rect.center(), egui::vec2(16.0, 14.0));
    ui.painter().rect_stroke(window, 3.0, line);
    let bar = egui::Rect::from_min_size(window.min + egui::vec2(3.5, 3.0), egui::vec2(2.0, 8.0));
    ui.painter().rect_filled(bar, 1.0, line.color);
    let verb = if *open { "Hide" } else { "Show" };
    let tip = format!("{verb} {}", keymap::ActionId::Sidebar.label());
    button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip.as_str()));
    if button.on_hover_text(tip.as_str()).clicked() {
        *open = !*open;
    }
}

/// Takes the find keys, and paints the find bar while it is open.
pub(super) fn find(ui: &mut Ui, ctx: &Context, state: &mut State, doc: DocHandle) {
    // For the side in use only.
    let pressed = |modifiers, key| !state.away && ctx.input_mut(|i| i.consume_key(modifiers, key));
    if pressed(Modifiers::NONE, Key::F3) {
        state.view.search.go_next();
    }
    if pressed(Modifiers::SHIFT, Key::F3) {
        state.view.search.go_previous();
    }
    if pressed(Modifiers::CTRL, Key::F) {
        state.view.search.open = true;
        state.view.search.request_focus = true;
    }
    if state.view.search.open && pressed(Modifiers::NONE, Key::Escape) {
        state.view.search.close();
    }
    if !state.view.search.open {
        return;
    }

    ui.horizontal(|ui| {
        ui.label(keymap::ActionId::Find.label());
        let response = ui.text_edit_singleline(&mut state.view.search.query);
        if state.view.search.request_focus {
            response.request_focus();
            state.view.search.request_focus = false;
        }
        if response.changed() {
            let query = state.view.search.query.clone();
            state.view.search.start_search(&state.engine, doc, query);
        }
        let submitted = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));

        let status = if state.view.search.query.is_empty() {
            String::new()
        } else if state.view.search.is_searching() && state.view.search.hits.is_empty() {
            "Searching…".to_string()
        } else if state.view.search.hits.is_empty() {
            "No results".to_string()
        } else {
            format!(
                "{}/{}",
                state.view.search.current.map(|c| c + 1).unwrap_or(0),
                state.view.search.hits.len()
            )
        };
        ui.label(status);

        if ui.button(keymap::ActionId::FindPrevious.label()).clicked() {
            state.view.search.go_previous();
        }
        if ui.button(keymap::ActionId::FindNext.label()).clicked() || submitted {
            state.view.search.go_next();
        }
        if ui.button(keymap::ActionId::FindClose.label()).clicked() {
            state.view.search.close();
        }
    });
}
