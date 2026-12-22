//! Drawing on top of a rendered page: search-hit highlights, the links layer, the page's
//! right-click rotate menu, and the floating "back to page" button.

use eframe::egui::{self, Context, Ui};
use theme::PageMode;

use crate::app::State;
use crate::search_state::SearchState;

use super::layout::{anchor_at, anchored_offset, screen_rect, Layout, PageGeom};

/// Highlight fill for a search hit that isn't the current one.
fn hit_fill() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(255, 210, 0, 90)
}

/// Highlight fill for the current search hit.
fn current_hit_fill() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(255, 140, 0, 150)
}

pub(super) fn page_mode_action(mode: PageMode) -> keymap::ActionId {
    match mode {
        PageMode::Paper => keymap::ActionId::PagePaper,
        PageMode::Sepia => keymap::ActionId::PageSepia,
        PageMode::Dim => keymap::ActionId::PageDim,
        PageMode::Dark => keymap::ActionId::PageDark,
    }
}

/// A row saying that a highlight was not saved, until dismissed.
pub(super) fn show_save_error(ui: &mut Ui, state: &mut State) {
    let Some(error) = &state.save_error else {
        return;
    };
    let dismissed = ui
        .horizontal(|ui| {
            ui.colored_label(ui.visuals().error_fg_color, error);
            ui.button(keymap::ActionId::DismissError.label()).clicked()
        })
        .inner;
    if dismissed {
        state.save_error = None;
    }
}

/// The right-click menu of a page.
pub(super) fn rotate_menu(response: &egui::Response, state: &mut State, page: u32) {
    response.context_menu(|ui| {
        for (action, quarter_turns) in [
            (keymap::ActionId::RotateRight, 1),
            (keymap::ActionId::RotateLeft, 3),
        ] {
            if ui.button(action.label()).clicked() {
                state.rotate_request = Some((page, quarter_turns));
                ui.close_menu();
                ui.ctx().request_repaint();
            }
        }
    });
}

/// Makes the page's links clickable.
pub(super) fn handle_links(ui: &Ui, state: &mut State, page: u32, geom: &PageGeom) {
    // Shift-click extends the selection, even onto a link.
    if ui.input(|i| i.modifiers.shift) {
        return;
    }
    // Cloned so the menu can change `state`; a page has few links.
    let Some(links) = state.links.get(&page).cloned() else {
        return;
    };
    for (i, link) in links.iter().enumerate() {
        let id = ui.id().with(("link", page, i));
        let response = ui
            .interact(screen_rect(geom, link.rect), id, egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        rotate_menu(&response, state, page);
        if response.clicked() {
            state.jump_to_page = Some(link.page_index);
            state.jump_from_link = true;
            // The jump is applied next frame.
            ui.ctx().request_repaint();
        }
    }
}

/// After a link jump, a button floating over the page list that returns to where it was.
pub(super) fn show_back_button(
    ctx: &Context,
    state: &mut State,
    layout: &Layout,
    area: egui::Rect,
) {
    let Some(page) = state.back_to else { return };
    let clicked = egui::Area::new(egui::Id::new("back_to_page"))
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(area.left_bottom() + egui::vec2(12.0, -12.0))
        .show(ctx, |ui| {
            ui.button(format!(
                "{} to page {}",
                keymap::ActionId::Back.label(),
                page + 1
            ))
            .clicked()
        })
        .inner;
    if clicked {
        let here = anchor_at(layout, state.scroll_offset);
        if let Some(to) = state.history.back(here) {
            state.scroll_to = Some(anchored_offset(layout, to, egui::Vec2::ZERO, area.size()));
        }
        state.back_to = None;
        ctx.request_repaint();
    }
}

/// Paints a translucent box over each search hit on `page`, brighter for the current one.
pub(super) fn draw_search_highlights(ui: &Ui, search: &SearchState, page: u32, geom: &PageGeom) {
    if !search.open || search.hits.is_empty() {
        return;
    }
    let painter = ui.painter();
    for (i, hit) in search.hits.iter().enumerate() {
        if hit.page_index != page {
            continue;
        }
        let color = if Some(i) == search.current {
            current_hit_fill()
        } else {
            hit_fill()
        };
        for &rect in &hit.rects {
            painter.rect_filled(screen_rect(geom, rect), 0.0, color);
        }
    }
}
