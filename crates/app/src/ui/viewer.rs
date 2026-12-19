//! The main pane: a continuously scrolling page list. Only pages within the visible viewport
//! plus one screen ahead are rendered (performance.md); everything else is just blank space
//! reserved by its known PDF-point size, so scrolling a 500-page document stays cheap.

use std::sync::atomic::AtomicBool;
use std::sync::mpsc::TryRecvError;
use std::sync::Arc;

use eframe::egui::{self, Context, Ui};

use crate::app::{PendingRender, State};
use crate::cache::TileKey;

const PAGE_GAP: f32 = 8.0;
/// Render-width tiles are cached at, rounded to this many logical points, so a sub-pixel
/// resize doesn't spuriously invalidate (and re-render) every visible tile.
const WIDTH_BUCKET: f32 = 20.0;

/// Paints the viewer pane for the current state.
pub fn show(ui: &mut Ui, ctx: &Context, state: &mut State) {
    let Some(opened) = &state.opened else {
        ui.heading("Skolia");
        ui.label("No file open. Run with a PDF path, e.g. `app.exe file.pdf`.");
        return;
    };

    let (doc, page_sizes) = match &opened.doc {
        Ok((doc, sizes)) => (*doc, sizes.clone()),
        Err(e) => {
            ui.heading("Skolia");
            ui.label(format!("Could not open {}: {e}", opened.path.display()));
            return;
        }
    };

    if page_sizes.is_empty() {
        ui.label("Document has no pages.");
        return;
    }

    let logical_width = ui.available_width().max(1.0);
    // Round up to a bucket so near-identical widths (resize jitter) share one cache key,
    // then render at device pixels so the result is sharp on a HiDPI display.
    let bucketed_width = (logical_width / WIDTH_BUCKET).ceil() * WIDTH_BUCKET;
    let render_width = (bucketed_width * ctx.pixels_per_point()).round().max(1.0) as u32;

    let heights: Vec<f32> = page_sizes
        .iter()
        .map(|(w, h)| logical_width * (h / w.max(1.0)))
        .collect();

    let mut offsets = Vec::with_capacity(heights.len());
    let mut y = 0.0;
    for h in &heights {
        offsets.push(y);
        y += h + PAGE_GAP;
    }
    let total_height = y;

    egui::ScrollArea::vertical().show_viewport(ui, |ui, viewport| {
        ui.set_width(logical_width);
        ui.set_height(total_height);

        let screen_height = viewport.height().max(1.0);
        let lo = viewport.min.y;
        let hi = viewport.max.y + screen_height; // one screen ahead, per performance.md

        let first = offsets.partition_point(|&o| o < lo).saturating_sub(1);
        let last = offsets.partition_point(|&o| o < hi).min(heights.len());

        for page in first..last {
            let rect = egui::Rect::from_min_size(
                egui::pos2(0.0, offsets[page]),
                egui::vec2(logical_width, heights[page]),
            );
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                show_page(ui, ctx, state, doc, page as u32, render_width, rect);
            });
        }

        state.cancel_outside(first as u32..last as u32, render_width);
    });

    if !state.pending.is_empty() {
        ctx.request_repaint();
    }
}

fn show_page(
    ui: &mut Ui,
    ctx: &Context,
    state: &mut State,
    doc: engine::DocHandle,
    page: u32,
    render_width: u32,
    rect: egui::Rect,
) {
    let key: TileKey = (page, render_width);

    if let Some(pending) = state.pending.get(&key) {
        match pending.rx.try_recv() {
            Ok(Ok(rendered)) => {
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [rendered.width as usize, rendered.height as usize],
                    &rendered.rgba,
                );
                state.cache.insert(ctx, key, image);
                state.pending.remove(&key);
            }
            Ok(Err(_)) => {
                state.failed.insert(key);
                state.pending.remove(&key);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                // The engine thread is gone; stop waiting on this tile.
                state.failed.insert(key);
                state.pending.remove(&key);
            }
        }
    }

    if let Some(texture) = state.cache.get(key) {
        ui.add(egui::Image::new(texture).fit_to_exact_size(rect.size()));
        return;
    }

    if state.failed.contains(&key) {
        ui.centered_and_justified(|ui| ui.label("Could not render this page."));
        return;
    }

    ui.centered_and_justified(|ui| ui.spinner());

    if !state.pending.contains_key(&key) {
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = state
            .engine
            .request_render(doc, page, render_width, cancel.clone());
        state.pending.insert(key, PendingRender { rx, cancel });
    }
}
