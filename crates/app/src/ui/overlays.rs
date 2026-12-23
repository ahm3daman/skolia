//! Drawing on top of a rendered page: search-hit highlights, the links layer, the page's
//! right-click menu, and the floating "back to page" button.

use eframe::egui::{self, Context, Pos2, Ui};
use engine::{Mark, MarkKind};
use theme::PageMode;

use crate::annotations;
use crate::app::State;
use crate::search_state::SearchState;
use crate::web_search::Site;

use super::layout::{screen_rect, Layout, PageGeom};
use super::link_card::LinkHover;
use super::note_editor;
use super::scroll::{anchor_at, anchored_offset};
use super::select::selection_under;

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

/// A row saying why a change was not saved, until dismissed.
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

/// The topmost annotation drawn under `pos`.
fn mark_under<'a>(marks: &'a [Mark], geom: &PageGeom, pos: Pos2) -> Option<&'a Mark> {
    marks.iter().rev().find(|mark| {
        mark.rects
            .iter()
            .any(|&rect| screen_rect(geom, rect).contains(pos))
    })
}

/// The right-click menu of a page: looking up the selection or editing or removing the annotation
/// that was clicked, and rotating. Returns where it is on screen while open.
pub(super) fn page_menu(
    response: &egui::Response,
    state: &mut State,
    page: u32,
    geom: &PageGeom,
) -> Option<egui::Rect> {
    if response.secondary_clicked() {
        let at = response.interact_pointer_pos();
        state.view.menu_mark = at.and_then(|pos| {
            let mark = mark_under(state.doc.marks.get(&page)?, geom, pos)?;
            Some((page, mark.clone()))
        });
        state.view.menu_selection = at.and_then(|pos| selection_under(state, page, geom, pos));
    }
    // Taken from inside: egui only returns the menu on the frame it closes.
    let mut shown = None;
    response.context_menu(|ui| {
        if let Some(selection) = state.view.menu_selection {
            for site in Site::ALL {
                if ui.button(site.action().label()).clicked() {
                    state.view.web_request = Some((selection, site));
                    ui.close_menu();
                    ui.ctx().request_repaint();
                }
            }
            ui.separator();
        }
        let here = state.view.menu_mark.as_ref().filter(|(p, _)| *p == page);
        if let Some((_, mark)) = here {
            let action = match mark.kind {
                MarkKind::Comment => keymap::ActionId::RemoveComment,
                MarkKind::TextBox => keymap::ActionId::RemoveTextBox,
                MarkKind::Highlight if mark.text.is_empty() => keymap::ActionId::RemoveHighlight,
                MarkKind::Highlight => keymap::ActionId::RemoveHighlightAndNote,
            };
            let edit = match mark.kind {
                MarkKind::Highlight if mark.text.is_empty() => keymap::ActionId::Comment,
                _ => keymap::ActionId::EditNote,
            };
            if ui.button(edit.label()).clicked() {
                if let Some((page, mark)) = state.view.menu_mark.take() {
                    let at = ui.min_rect().min;
                    note_editor::open_existing(state, page, geom.size, mark, at);
                }
                ui.close_menu();
                ui.ctx().request_repaint();
            }
            let button = egui::Button::new(action.label());
            if ui.add_enabled(!annotations::busy(state), button).clicked() {
                if let Some((page, mark)) = state.view.menu_mark.take() {
                    annotations::remove(state, page, mark);
                }
                ui.close_menu();
                ui.ctx().request_repaint();
            }
            ui.separator();
        }
        for (action, quarter_turns) in [
            (keymap::ActionId::RotateRight, 1),
            (keymap::ActionId::RotateLeft, 3),
        ] {
            if ui.button(action.label()).clicked() {
                state.view.rotate_request = Some((page, quarter_turns));
                ui.close_menu();
                ui.ctx().request_repaint();
            }
        }
        shown = Some(ui.min_rect().expand2(ui.spacing().menu_margin.sum() / 2.0));
    });
    shown
}

/// Makes the page's links clickable, and notes the one whose target is to be shown.
pub(super) fn handle_links(ui: &Ui, state: &mut State, page: u32, geom: &PageGeom) {
    // Shift-click extends the selection, even onto a link, and an armed tool places onto one.
    if ui.input(|i| i.modifiers.shift) || state.tool.is_some() || state.ink.takes_pointer() {
        return;
    }
    // Cloned so the menu can change `state`; a page has few links.
    let Some(links) = state.doc.links.get(&page).cloned() else {
        return;
    };
    for (i, link) in links.iter().enumerate() {
        let id = ui.id().with(("link", page, i));
        let at = screen_rect(geom, link.rect);
        let response = ui
            .interact(at, id, egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let menu = page_menu(&response, state, page, geom);
        // An open menu's link keeps the card while the pointer is elsewhere.
        let taken = state.view.link_hover.as_ref().is_some_and(|h| h.menu_open);
        if menu.is_some() || (response.hovered() && !taken) {
            state.view.link_hover = Some(LinkHover {
                page,
                link: link.clone(),
                keep_clear: menu.map_or(at, |menu| at.union(menu)),
                menu_open: menu.is_some(),
            });
        }
        if response.clicked() {
            state.view.jump_to_page = Some(link.page_index);
            state.view.jump_place = link.place;
            state.view.jump_from_link = true;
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
    let Some(page) = state.view.back_to else {
        return;
    };
    let clicked = egui::Area::new(egui::Id::new(("back_to_page", state.view.id)))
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
        let here = anchor_at(layout, state.view.scroll_offset);
        if let Some(to) = state.view.history.back(here) {
            state.view.scroll_to = Some(anchored_offset(layout, to, egui::Vec2::ZERO, area.size()));
        }
        state.view.back_to = None;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_finds_the_highlight_drawn_on_top() {
        let geom = PageGeom {
            rect: egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 520.0)),
            size: (200.0, 260.0),
            turns: 0,
            scale: 2.0,
        };
        let mark = |index, left, right| Mark {
            index,
            kind: MarkKind::Highlight,
            rects: vec![(left, 200.0, right, 210.0)],
            text: String::new(),
            ours: true,
        };
        let marks = [mark(0, 10.0, 60.0), mark(1, 40.0, 90.0)];
        let under = |x: f32| {
            // Page points (x, 205) on screen: twice the size, measured from the top.
            mark_under(&marks, &geom, Pos2::new(x * 2.0, 110.0)).map(|mark| mark.index)
        };
        assert_eq!(under(20.0), Some(0));
        assert_eq!(under(50.0), Some(1));
        assert_eq!(under(150.0), None);
    }
}
