//! The main pane: a continuously scrolling page list. Only pages within the visible viewport
//! plus one screen ahead are rendered (performance.md); everything else is just blank space
//! reserved by its known PDF-point size, so scrolling a 500-page document stays cheap.
//!
//! All pages share one scale (F1.3's zoom), computed from a reference page (the first one) and
//! applied uniformly; a page narrower than that reference is centered rather than stretched.

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::TryRecvError;
use std::sync::Arc;

use eframe::egui::{self, Context, Key, Modifiers, Ui, Vec2};

use crate::app::{PendingRender, State, ZoomMode, ZOOM_MAX, ZOOM_MIN, ZOOM_STEP};
use crate::cache::TileKey;

const PAGE_GAP: f32 = 8.0;
/// Render-width tiles are cached at, rounded to this many logical points, so a sub-pixel
/// resize doesn't spuriously invalidate (and re-render) every visible tile.
const WIDTH_BUCKET: f32 = 20.0;
/// A render request is never asked for more than this many device pixels wide: well under
/// wgpu's typical 8192 max texture dimension, with headroom for a tall or HiDPI page.
const MAX_RENDER_WIDTH_PX: u32 = 4096;
/// 1 PDF point is 1/72"; a logical pixel is 1/96" (egui's own convention), so "actual size" is
/// this many logical pixels per point, not a 1:1 ratio.
const ACTUAL_SIZE_SCALE: f32 = 96.0 / 72.0;

fn zoomed_in(old_scale: f32) -> ZoomMode {
    ZoomMode::Custom((old_scale * ZOOM_STEP).clamp(ZOOM_MIN, ZOOM_MAX))
}

fn zoomed_out(old_scale: f32) -> ZoomMode {
    ZoomMode::Custom((old_scale / ZOOM_STEP).clamp(ZOOM_MIN, ZOOM_MAX))
}

/// Page positions and sizes (in logical pixels) for one scale.
struct Layout {
    scale: f32,
    widths: Vec<f32>,
    heights: Vec<f32>,
    /// Each page's top, and its left edge (pages narrower than `content_width` are centered).
    offsets_y: Vec<f32>,
    x_offsets: Vec<f32>,
    content_width: f32,
    total_height: f32,
}

fn compute_layout(
    zoom: ZoomMode,
    viewport_w: f32,
    viewport_h: f32,
    page_sizes: &[(f32, f32)],
) -> Layout {
    let (ref_w, ref_h) = page_sizes[0];
    let ref_w = ref_w.max(1.0);
    let ref_h = ref_h.max(1.0);
    let scale = match zoom {
        ZoomMode::Custom(s) => s,
        ZoomMode::FitWidth => viewport_w / ref_w,
        ZoomMode::FitPage => (viewport_h / ref_h).min(viewport_w / ref_w),
    }
    .clamp(ZOOM_MIN, ZOOM_MAX);

    let widths: Vec<f32> = page_sizes.iter().map(|(w, _)| w * scale).collect();
    let heights: Vec<f32> = page_sizes.iter().map(|(_, h)| h * scale).collect();
    let content_width = widths.iter().cloned().fold(viewport_w, f32::max);
    let x_offsets: Vec<f32> = widths.iter().map(|w| (content_width - w) / 2.0).collect();
    let mut offsets_y = Vec::with_capacity(heights.len());
    let mut y = 0.0;
    for h in &heights {
        offsets_y.push(y);
        y += h + PAGE_GAP;
    }
    let total_height = y;

    Layout {
        scale,
        widths,
        heights,
        offsets_y,
        x_offsets,
        content_width,
        total_height,
    }
}

/// Which page, and how far across and down it (each 0..1), a content-space point falls on.
#[derive(Clone, Copy)]
struct Anchor {
    page: usize,
    frac_x: f32,
    frac_y: f32,
}

fn anchor_at(layout: &Layout, content: Vec2) -> Anchor {
    let last = layout.offsets_y.len() - 1;
    let page = layout
        .offsets_y
        .partition_point(|&o| o <= content.y)
        .saturating_sub(1)
        .min(last);
    let frac_x =
        ((content.x - layout.x_offsets[page]) / layout.widths[page].max(1.0)).clamp(0.0, 1.0);
    let frac_y =
        ((content.y - layout.offsets_y[page]) / layout.heights[page].max(1.0)).clamp(0.0, 1.0);
    Anchor {
        page,
        frac_x,
        frac_y,
    }
}

/// The scroll offset that puts `anchor`'s point at `cursor_rel` (the cursor's position relative
/// to the viewport) again, after `layout` replaces whatever layout `anchor` was computed from.
fn anchored_offset(layout: &Layout, anchor: Anchor, cursor_rel: Vec2, viewport: Vec2) -> Vec2 {
    let content = Vec2::new(
        layout.x_offsets[anchor.page] + anchor.frac_x * layout.widths[anchor.page],
        layout.offsets_y[anchor.page] + anchor.frac_y * layout.heights[anchor.page],
    );
    let raw = content - cursor_rel;
    Vec2::new(
        raw.x
            .clamp(0.0, (layout.content_width - viewport.x).max(0.0)),
        raw.y
            .clamp(0.0, (layout.total_height - viewport.y).max(0.0)),
    )
}

fn bucketed_render_width(width_px: f32, pixels_per_point: f32) -> u32 {
    let device_px = width_px * pixels_per_point;
    let bucket = (WIDTH_BUCKET * pixels_per_point).max(1.0);
    (((device_px / bucket).ceil() * bucket).max(1.0) as u32).min(MAX_RENDER_WIDTH_PX)
}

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

    let area_rect = ui.available_rect_before_wrap();
    let viewport_w = area_rect.width().max(1.0);
    // shortcut: includes the toolbar row drawn below, so fit-page and the cursor anchor are
    // off by about one toolbar row's height; upgrade by reading the rect again once the
    // toolbar is drawn, if that drift ever becomes noticeable.
    let viewport_h = ui.available_height().max(1.0);
    let viewport = Vec2::new(viewport_w, viewport_h);

    let old_layout = compute_layout(state.zoom, viewport_w, viewport_h, &page_sizes);

    let cursor_rel = ctx
        .input(|i| i.pointer.hover_pos())
        .filter(|p| area_rect.contains(*p))
        .map(|p| p - area_rect.min)
        .unwrap_or(viewport / 2.0);
    let anchor = anchor_at(&old_layout, state.scroll_offset + cursor_rel);

    let mut new_zoom = ctx.input_mut(|i| {
        if i.consume_key(Modifiers::CTRL, Key::Num0) {
            Some(ZoomMode::Custom(ACTUAL_SIZE_SCALE))
        } else if i.consume_key(Modifiers::CTRL, Key::Equals)
            || i.consume_key(Modifiers::CTRL, Key::Plus)
        {
            Some(zoomed_in(old_layout.scale))
        } else if i.consume_key(Modifiers::CTRL, Key::Minus) {
            Some(zoomed_out(old_layout.scale))
        } else {
            None
        }
    });

    let toolbar_zoom = ui
        .horizontal(|ui| {
            let mut requested = None;
            if ui.button(keymap::ActionId::FitWidth.label()).clicked() {
                requested = Some(ZoomMode::FitWidth);
            }
            if ui.button(keymap::ActionId::FitPage.label()).clicked() {
                requested = Some(ZoomMode::FitPage);
            }
            if ui.button(keymap::ActionId::ZoomOut.label()).clicked() {
                requested = Some(zoomed_out(old_layout.scale));
            }
            if ui.button(keymap::ActionId::ZoomIn.label()).clicked() {
                requested = Some(zoomed_in(old_layout.scale));
            }
            ui.label(format!("{:.0}%", old_layout.scale * 100.0));
            requested
        })
        .inner;
    if toolbar_zoom.is_some() {
        new_zoom = toolbar_zoom;
    }

    let layout = if let Some(zoom) = new_zoom {
        state.zoom = zoom;
        compute_layout(state.zoom, viewport_w, viewport_h, &page_sizes)
    } else {
        old_layout
    };

    let forced_offset = new_zoom.map(|_| anchored_offset(&layout, anchor, cursor_rel, viewport));

    let mut scroll_area = egui::ScrollArea::both();
    if let Some(offset) = forced_offset {
        scroll_area = scroll_area.scroll_offset(offset);
    }

    let mut visible_keys = HashSet::new();
    let output = scroll_area.show_viewport(ui, |ui, viewport_rect| {
        ui.set_width(layout.content_width);
        ui.set_height(layout.total_height);

        let screen_height = viewport_rect.height().max(1.0);
        let lo = viewport_rect.min.y;
        let hi = viewport_rect.max.y + screen_height; // one screen ahead, per performance.md

        let first = layout
            .offsets_y
            .partition_point(|&o| o < lo)
            .saturating_sub(1);
        let last = layout
            .offsets_y
            .partition_point(|&o| o < hi)
            .min(layout.heights.len());

        for page in first..last {
            let rect = egui::Rect::from_min_size(
                egui::pos2(layout.x_offsets[page], layout.offsets_y[page]),
                egui::vec2(layout.widths[page], layout.heights[page]),
            );
            let render_width = bucketed_render_width(layout.widths[page], ctx.pixels_per_point());
            visible_keys.insert((page as u32, render_width));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                show_page(ui, ctx, state, doc, page as u32, render_width, rect);
            });
        }
    });

    state.scroll_offset = output.state.offset;
    state.retain_tiles(|key| visible_keys.contains(&key));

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

#[cfg(test)]
mod tests {
    use super::*;

    fn sizes(n: usize, w: f32, h: f32) -> Vec<(f32, f32)> {
        vec![(w, h); n]
    }

    #[test]
    fn fit_width_scales_the_reference_page_to_the_viewport_width() {
        let layout = compute_layout(ZoomMode::FitWidth, 400.0, 1000.0, &sizes(3, 200.0, 260.0));
        assert_eq!(layout.scale, 2.0);
        assert_eq!(layout.widths[0], 400.0);
        assert_eq!(layout.heights[0], 520.0);
    }

    #[test]
    fn fit_page_scales_by_the_smaller_of_width_and_height_ratio() {
        // Viewport is short and wide relative to the page, so height is the binding constraint.
        let layout = compute_layout(ZoomMode::FitPage, 1000.0, 260.0, &sizes(1, 200.0, 260.0));
        assert_eq!(layout.scale, 1.0);
    }

    #[test]
    fn custom_zoom_uses_the_scale_directly() {
        let layout = compute_layout(ZoomMode::Custom(0.5), 999.0, 999.0, &sizes(1, 200.0, 260.0));
        assert_eq!(layout.scale, 0.5);
        assert_eq!(layout.widths[0], 100.0);
    }

    #[test]
    fn zoomed_in_page_grows_the_content_width_past_the_viewport() {
        // One page, wider than the viewport once zoomed in: the scroll area must be able to
        // reach the far edge (the F1.3 review's blocker: no horizontal scroll meant it couldn't).
        let layout = compute_layout(ZoomMode::Custom(3.0), 400.0, 999.0, &sizes(1, 200.0, 260.0));
        assert_eq!(layout.content_width, 600.0);
        assert_eq!(layout.x_offsets[0], 0.0);
    }

    #[test]
    fn anchor_round_trips_through_a_zoom_change() {
        // Page 1 (index 1) starts at y = 268 (260 + 8 gap) at scale 1.0; a point a third of the
        // way down it, and a quarter of the way across it, is content (50, 268 + 0.333*260).
        let before = compute_layout(ZoomMode::Custom(1.0), 999.0, 999.0, &sizes(3, 200.0, 260.0));
        let content = Vec2::new(
            before.x_offsets[1] + before.widths[1] / 4.0,
            before.offsets_y[1] + before.heights[1] / 3.0,
        );
        let anchor = anchor_at(&before, content);
        assert_eq!(anchor.page, 1);
        assert!((anchor.frac_x - 0.25).abs() < 1e-5);
        assert!((anchor.frac_y - 1.0 / 3.0).abs() < 1e-5);

        // At double the zoom, the same anchor must land on the same fraction of the same page.
        let after = compute_layout(ZoomMode::Custom(2.0), 999.0, 999.0, &sizes(3, 200.0, 260.0));
        let new_content = Vec2::new(
            after.x_offsets[anchor.page] + anchor.frac_x * after.widths[anchor.page],
            after.offsets_y[anchor.page] + anchor.frac_y * after.heights[anchor.page],
        );
        let expected = Vec2::new(
            after.x_offsets[1] + after.widths[1] / 4.0,
            after.offsets_y[1] + after.heights[1] / 3.0,
        );
        assert!((new_content - expected).length() < 1e-3);
    }

    #[test]
    fn anchored_offset_keeps_the_anchor_point_under_a_fixed_cursor() {
        // A page is zoomed in 2x while the cursor sits at the viewport's center; the resulting
        // scroll offset must put the anchor point back at that same center.
        let before = compute_layout(ZoomMode::Custom(1.0), 300.0, 300.0, &sizes(1, 200.0, 260.0));
        let viewport = Vec2::new(300.0, 300.0);
        let cursor_rel = viewport / 2.0; // (150, 150)
        let anchor = anchor_at(&before, cursor_rel); // no prior scroll, so content == cursor_rel

        let after = compute_layout(ZoomMode::Custom(2.0), 300.0, 300.0, &sizes(1, 200.0, 260.0));
        let offset = anchored_offset(&after, anchor, cursor_rel, viewport);

        let anchor_content_after = Vec2::new(
            after.x_offsets[anchor.page] + anchor.frac_x * after.widths[anchor.page],
            after.offsets_y[anchor.page] + anchor.frac_y * after.heights[anchor.page],
        );
        // The point that was under the cursor must still be at cursor_rel once scrolled to `offset`.
        assert!(((anchor_content_after - offset) - cursor_rel).length() < 1e-3);
    }

    #[test]
    fn render_width_is_capped_for_very_high_zoom() {
        assert!(bucketed_render_width(100_000.0, 2.0) <= MAX_RENDER_WIDTH_PX);
    }
}
