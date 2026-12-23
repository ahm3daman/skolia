//! Left pane: the bookmarks tree and a strip of page thumbnails. Both just set
//! `state.jump_to_page`; the viewer pane (which owns scrolling) does the actual jump.

use std::sync::mpsc::TryRecvError;

use eframe::egui::{self, Context, Ui};
use engine::OutlineNode;

use crate::app::State;
use crate::ui::layout::turned;

const THUMB_WIDTH: f32 = 150.0;
const THUMB_GAP: f32 = 8.0;
/// Thumbnails are a fixed, small render size regardless of zoom or display DPI — they're a
/// preview, not meant to be read at full resolution.
const THUMB_RENDER_WIDTH: u32 = 150;

pub fn show(ui: &mut Ui, ctx: &Context, state: &mut State) {
    let Some(opened) = &state.opened else { return };
    let (doc, page_sizes, outline) = match &opened.doc {
        Ok((doc, sizes, outline)) => (*doc, sizes.clone(), outline.clone()),
        Err(_) => return,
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
                let active_id = active_outline_id(&outline, state.current_page);
                let mut counter = 0usize;
                for node in &outline {
                    show_outline_node(ui, node, &mut counter, active_id, &mut state.jump_to_page);
                }
            });
    }

    ui.separator();
    ui.heading("Pages");
    egui::ScrollArea::vertical()
        .id_salt("thumbnails")
        .show_viewport(ui, |ui, viewport_rect| {
            let heights: Vec<f32> = page_sizes
                .iter()
                .zip(0u32..)
                .map(|(&size, page)| {
                    let (w, h) = turned(size, state.turns(page));
                    THUMB_WIDTH * h / w.max(1.0)
                })
                .collect();
            let mut offsets = Vec::with_capacity(heights.len());
            let mut y = 0.0;
            for h in &heights {
                offsets.push(y);
                y += h + THUMB_GAP;
            }
            let total_height = y;
            ui.set_width(THUMB_WIDTH);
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
                    egui::vec2(THUMB_WIDTH, heights[page]),
                );
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                    show_thumbnail(ui, ctx, state, doc, page as u32, rect);
                });
            }

            // A render nobody will poll (scrolled away, or the other page mode) is cancelled,
            // or it would keep the UI repainting for good.
            let wanted: Vec<_> = (first..last)
                .map(|page| state.tile_key(page as u32, THUMB_RENDER_WIDTH))
                .collect();
            state.thumb_pending.retain(|key, pending| {
                let keep = wanted.contains(key);
                if !keep {
                    pending
                        .cancel
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                }
                keep
            });
        });

    if !state.thumb_pending.is_empty() {
        ctx.request_repaint();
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
    rect: egui::Rect,
) {
    let key = state.tile_key(page, THUMB_RENDER_WIDTH);

    if let Some(pending) = state.thumb_pending.get(&key) {
        match pending.rx.try_recv() {
            Ok(Ok(rendered)) => {
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [rendered.width as usize, rendered.height as usize],
                    &rendered.rgba,
                );
                state.cache.insert(ctx, key, image);
                state.links.insert(page, rendered.links);
                state.text.insert(page, rendered.chars);
                state.thumb_pending.remove(&key);
            }
            Ok(Err(_)) => {
                state.thumb_failed.insert(key);
                state.thumb_pending.remove(&key);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                state.thumb_failed.insert(key);
                state.thumb_pending.remove(&key);
            }
        }
    }

    let response = ui.interact(rect, ui.id().with(("thumb", page)), egui::Sense::click());
    if response.clicked() {
        state.jump_to_page = Some(page);
    }

    let fresh = state.cache.is_fresh(key);
    if !fresh && !state.thumb_failed.contains(&key) && !state.thumb_pending.contains_key(&key) {
        let pending = state.request_tile(doc, key, Default::default());
        state.thumb_pending.insert(key, pending);
    }

    if let Some(image) = state.page_image(key) {
        ui.put(rect, image.fit_to_exact_size(rect.size()));
    } else if state.thumb_failed.contains(&key) {
        ui.put(rect, egui::Label::new("…"));
    } else {
        ui.put(rect, egui::Spinner::new());
    }

    if page == state.current_page {
        ui.painter()
            .rect_stroke(rect, 2.0, (2.0, egui::Color32::from_rgb(0, 120, 215)));
    }
}
