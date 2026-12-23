//! One page of a view: its picture, and everything on it that is drawn or responds.

use std::sync::mpsc::TryRecvError;

use eframe::egui::{self, Context, Ui};

use crate::app::State;

use super::layout::{screen_rect, PageGeom};
use super::overlays::{draw_search_highlights, handle_links, page_menu};
use super::{area, ink, note_boxes, select};

/// Paints a page; returns where its selected lines and its waiting area highlight are.
pub(super) fn show(
    ui: &mut Ui,
    ctx: &Context,
    state: &mut State,
    doc: engine::DocHandle,
    page: u32,
    render_width: u32,
    geom: PageGeom,
) -> (Vec<egui::Rect>, Option<egui::Rect>) {
    let rect = geom.rect;
    let key = state.tile_key(page, render_width);

    if let Some(pending) = state.view.pending.get(&key) {
        match pending.rx.try_recv() {
            Ok(Ok(rendered)) => {
                state.take_render(ctx, key, rendered);
                state.view.pending.remove(&key);
            }
            Ok(Err(_)) => {
                state.view.failed.insert(key);
                state.view.pending.remove(&key);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                // The engine thread is gone; stop waiting on this tile.
                state.view.failed.insert(key);
                state.view.pending.remove(&key);
            }
        }
    }

    let fresh = state.cache.is_fresh(key);
    if !fresh && !state.view.failed.contains(&key) && !state.view.pending.contains_key(&key) {
        let pending = state.request_tile(doc, key, state.doc.ink.unsaved.names.clone());
        state.view.pending.insert(key, pending);
    }

    if let Some(image) = state.page_image(key) {
        ui.add(image.fit_to_exact_size(rect.size()));
    } else if state.view.failed.contains(&key) {
        ui.centered_and_justified(|ui| ui.label("Could not render this page."));
    } else {
        ui.centered_and_justified(|ui| ui.spinner());
    }

    // Before the links, so they stay on top.
    let sense = egui::Sense::click_and_drag();
    let background = ui.interact(rect, ui.id().with(("page", page)), sense);
    // While the pointer draws, there is no menu, link or box to catch it. A pen counts from when
    // it comes near, as egui decides what a press lands on from the frame before.
    let drawing = state.ink.takes_pointer();
    if !drawing {
        page_menu(&background, state, page, &geom);
    }
    ink::on_page(ui, state, page, &geom, &background);
    draw_search_highlights(ui, &state.view.search, page, &geom);
    if let Some(words) = state.doc.notes.outlined(page, state.panel.open) {
        let [r, g, b] = theme::NOTE_MARK;
        let around = screen_rect(&geom, words).expand(3.0);
        let line = (2.0, egui::Color32::from_rgb(r, g, b));
        ui.painter().rect_stroke(around, 3.0, line);
    }
    note_boxes::on_comments(ui, state, page, &geom);
    handle_links(ui, state, page, &geom);
    if !drawing {
        note_boxes::on_page(ui, state, page, &geom);
    }
    note_boxes::place(ui, state, page, &geom, &background);
    // After the links, so the + handle stays on top of them.
    let lines = select::on_page(ui, state, page, &geom, &background);
    (lines, area::on_page(ui, state, page, &geom))
}
