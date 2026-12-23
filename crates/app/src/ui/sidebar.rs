//! Left pane: the bookmarks tree and a strip of page thumbnails. Both just set
//! `state.view.jump_to_page`; the viewer pane (which owns scrolling) does the actual jump.

use std::sync::mpsc::TryRecvError;

use eframe::egui::{self, Context, Ui};
use engine::OutlineNode;

use crate::app::State;
use crate::ui::layout::turned;

const THUMB_GAP: f32 = 8.0;
/// Thumbnails are rendered in steps of this many pixels, so that dragging the panel's edge does
/// not render them anew at every width, and no wider than the most: they are a preview.
const RENDER_STEP: f32 = 100.0;
const RENDER_MOST: f32 = 600.0;

/// How wide, in pixels, to render a thumbnail shown `width` points wide.
fn render_width(width: f32, pixels_per_point: f32) -> u32 {
    let steps = (width * pixels_per_point / RENDER_STEP).ceil();
    (steps * RENDER_STEP).clamp(RENDER_STEP, RENDER_MOST) as u32
}

pub fn show(ui: &mut Ui, ctx: &Context, state: &mut State) {
    let Some((doc, page_sizes, outline)) = state.doc.contents().cloned() else {
        return;
    };
    if page_sizes.is_empty() {
        return;
    }

    ui.heading("Outline");
    if outline.is_empty() {
        ui.label("No bookmarks.");
    } else {
        egui::ScrollArea::vertical()
            .id_salt("outline")
            .max_height(ui.available_height() * 0.4)
            .show(ui, |ui| {
                let active_id = active_outline_id(&outline, state.view.current_page);
                let mut counter = 0usize;
                for node in &outline {
                    show_outline_node(
                        ui,
                        node,
                        &mut counter,
                        active_id,
                        &mut state.view.jump_to_page,
                    );
                }
            });
    }

    ui.separator();
    ui.heading("Pages");
    let mut moved = None;
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("thumbnails")
        .auto_shrink(false)
        .show_viewport(ui, |ui, viewport_rect| {
            // As wide as the panel, so they grow and shrink with it.
            let width = ui.available_width().max(1.0);
            let render = render_width(width, ctx.pixels_per_point());
            let heights: Vec<f32> = page_sizes
                .iter()
                .zip(0u32..)
                .map(|(&size, page)| {
                    let (w, h) = turned(size, state.turns(page));
                    width * h / w.max(1.0)
                })
                .collect();
            let mut offsets = Vec::with_capacity(heights.len());
            let mut y = 0.0;
            for h in &heights {
                offsets.push(y);
                y += h + THUMB_GAP;
            }
            let total_height = y;
            // A new width moves every thumbnail: stay at the same place among the pages.
            let id = ui.id().with("thumb_place");
            let before: Option<(f32, usize, f32)> = ui.data(|d| d.get_temp(id));
            let top = match before {
                Some((old, page, part)) if old != width => {
                    let top = offset_of(&offsets, &heights, page, part);
                    moved = Some(top);
                    top
                }
                _ => viewport_rect.min.y,
            };
            let (page, part) = place_of(&offsets, &heights, top);
            ui.data_mut(|d| d.insert_temp(id, (width, page, part)));
            ui.set_width(width);
            ui.set_height(total_height);
            let origin = ui.max_rect().min;

            let screen_height = viewport_rect.height().max(1.0);
            let lo = viewport_rect.min.y;
            let hi = viewport_rect.max.y + screen_height;
            let first = offsets.partition_point(|&o| o < lo).saturating_sub(1);
            let last = offsets.partition_point(|&o| o < hi).min(heights.len());

            for page in first..last {
                let rect = egui::Rect::from_min_size(
                    origin + egui::vec2(0.0, offsets[page]),
                    egui::vec2(width, heights[page]),
                );
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                    show_thumbnail(ui, ctx, state, doc, page as u32, render, rect);
                });
            }

            // A render nobody will poll (scrolled away, or the other page mode) is cancelled,
            // or it would keep the UI repainting for good.
            let wanted: Vec<_> = (first..last)
                .map(|page| state.tile_key(page as u32, render))
                .collect();
            state.doc.thumb_pending.retain(|key, pending| {
                let keep = wanted.contains(key);
                if !keep {
                    pending
                        .cancel
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                }
                keep
            });
        });
    if let Some(top) = moved {
        scroll.state.offset.y = top;
        scroll.state.store(ctx, scroll.id);
        ctx.request_repaint();
    }

    if !state.doc.thumb_pending.is_empty() {
        ctx.request_repaint();
    }
}

/// The thumbnail at `y` in the strip, and how far down it (and the gap after it) `y` is.
fn place_of(offsets: &[f32], heights: &[f32], y: f32) -> (usize, f32) {
    let page = offsets.partition_point(|&o| o <= y).saturating_sub(1);
    match (offsets.get(page), heights.get(page)) {
        (Some(o), Some(h)) => (page, (y - o) / (h + THUMB_GAP)),
        _ => (0, 0.0),
    }
}

/// Where in the strip that place is.
fn offset_of(offsets: &[f32], heights: &[f32], page: usize, part: f32) -> f32 {
    match (offsets.get(page), heights.get(page)) {
        (Some(o), Some(h)) => o + part * (h + THUMB_GAP),
        _ => 0.0,
    }
}

/// The pre-order position (a stable id across frames, since the outline tree doesn't change
/// once a document is open) of the outline node that best matches `current_page`: the last one,
/// in document order, whose own page is at or before it.
fn active_outline_id(nodes: &[OutlineNode], current_page: u32) -> Option<usize> {
    let mut counter = 0usize;
    let mut best: Option<(usize, u32)> = None;
    fn walk(
        nodes: &[OutlineNode],
        current_page: u32,
        counter: &mut usize,
        best: &mut Option<(usize, u32)>,
    ) {
        for node in nodes {
            let id = *counter;
            *counter += 1;
            if let Some(page) = node.page_index {
                if page <= current_page && best.is_none_or(|(_, best_page)| page >= best_page) {
                    *best = Some((id, page));
                }
            }
            walk(&node.children, current_page, counter, best);
        }
    }
    walk(nodes, current_page, &mut counter, &mut best);
    best.map(|(id, _)| id)
}

fn show_outline_node(
    ui: &mut Ui,
    node: &OutlineNode,
    counter: &mut usize,
    active_id: Option<usize>,
    jump_to_page: &mut Option<u32>,
) {
    let id = *counter;
    *counter += 1;
    let is_active = Some(id) == active_id;

    let title = if is_active {
        egui::RichText::new(&node.title).strong()
    } else {
        egui::RichText::new(&node.title)
    };

    if node.children.is_empty() {
        if ui.selectable_label(is_active, title).clicked() {
            if let Some(page) = node.page_index {
                *jump_to_page = Some(page);
            }
        }
        return;
    }

    let header = egui::CollapsingHeader::new(title)
        .id_salt(id)
        .default_open(false)
        .show(ui, |ui| {
            for child in &node.children {
                show_outline_node(ui, child, counter, active_id, jump_to_page);
            }
        });
    if header.header_response.clicked() {
        if let Some(page) = node.page_index {
            *jump_to_page = Some(page);
        }
    }
}

fn show_thumbnail(
    ui: &mut Ui,
    ctx: &Context,
    state: &mut State,
    doc: engine::DocHandle,
    page: u32,
    render: u32,
    rect: egui::Rect,
) {
    let key = state.tile_key(page, render);

    if let Some(pending) = state.doc.thumb_pending.get(&key) {
        match pending.rx.try_recv() {
            Ok(Ok(rendered)) => {
                state.take_render(ctx, key, rendered);
                state.doc.thumb_pending.remove(&key);
            }
            Ok(Err(_)) => {
                state.doc.thumb_failed.insert(key);
                state.doc.thumb_pending.remove(&key);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                state.doc.thumb_failed.insert(key);
                state.doc.thumb_pending.remove(&key);
            }
        }
    }

    let response = ui.interact(rect, ui.id().with(("thumb", page)), egui::Sense::click());
    if response.clicked() {
        state.view.jump_to_page = Some(page);
    }

    let fresh = state.cache.is_fresh(key);
    if !fresh
        && !state.doc.thumb_failed.contains(&key)
        && !state.doc.thumb_pending.contains_key(&key)
    {
        let pending = state.request_tile(doc, key, state.doc.ink.unsaved.names.clone());
        state.doc.thumb_pending.insert(key, pending);
    }

    if let Some(image) = state.page_image(key) {
        ui.put(rect, image.fit_to_exact_size(rect.size()));
    } else if state.doc.thumb_failed.contains(&key) {
        ui.put(rect, egui::Label::new("…"));
    } else {
        ui.put(rect, egui::Spinner::new());
    }

    if page == state.view.current_page {
        ui.painter()
            .rect_stroke(rect, 2.0, (2.0, egui::Color32::from_rgb(0, 120, 215)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_among_the_thumbnails_holds_when_they_change_size() {
        let (page, part) = place_of(&[0.0, 108.0, 216.0], &[100.0; 3], 162.0);
        assert_eq!((page, part), (1, 0.5));
        assert_eq!(
            offset_of(&[0.0, 208.0, 416.0], &[200.0; 3], page, part),
            312.0
        );
        assert_eq!(place_of(&[], &[], 50.0), (0, 0.0));
    }

    #[test]
    fn thumbnails_are_rendered_in_steps_and_never_huge() {
        assert_eq!(render_width(150.0, 1.0), 200);
        assert_eq!(render_width(200.0, 1.0), 200);
        assert_eq!(render_width(201.0, 1.25), 300);
        assert_eq!(render_width(0.0, 1.0), 100);
        assert_eq!(render_width(900.0, 2.0), 600);
    }
}
