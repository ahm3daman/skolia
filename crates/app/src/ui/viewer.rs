//! The main pane: a continuously scrolling page list. Only pages within the visible viewport
//! plus one screen ahead are rendered (performance.md); everything else is just blank space
//! reserved by its known PDF-point size, so scrolling a 500-page document stays cheap.
//!
//! All pages share one scale (F1.3's zoom), computed from a reference page (the first one) and
//! applied uniformly; a page narrower than that reference is centered rather than stretched.

use std::collections::HashSet;
use std::sync::mpsc::TryRecvError;

use eframe::egui::{self, Context, Key, Modifiers, Ui, Vec2};
use theme::PageMode;

use crate::app::{SearchState, State, ZoomMode, ZOOM_MAX, ZOOM_MIN, ZOOM_STEP};
use crate::history::Anchor;

/// Highlight fill for a search hit that isn't the current one.
fn hit_fill() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(255, 210, 0, 90)
}

/// Highlight fill for the current search hit.
fn current_hit_fill() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(255, 140, 0, 150)
}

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

/// Which page, and how far across and down it, a content-space point falls on.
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

/// The scroll offset that brings the current search hit into view, roughly a third of the way
/// down the viewport, or `None` if there's no current hit (or it names a page this layout
/// doesn't have).
fn jump_to_hit_offset(
    layout: &Layout,
    search: &SearchState,
    page_sizes: &[(f32, f32)],
    current_offset: Vec2,
    viewport_h: f32,
) -> Option<Vec2> {
    let hit = search.hits.get(search.current?)?;
    let page = hit.page_index as usize;
    let top_pt = hit.rects.first()?.3;
    let (_, page_h) = *page_sizes.get(page)?;
    let y = layout.offsets_y.get(page)? + (page_h - top_pt).max(0.0) * layout.scale;
    let target_y = (y - viewport_h * 0.3).clamp(0.0, (layout.total_height - viewport_h).max(0.0));
    Some(Vec2::new(current_offset.x, target_y))
}

fn page_mode_action(mode: PageMode) -> keymap::ActionId {
    match mode {
        PageMode::Paper => keymap::ActionId::PagePaper,
        PageMode::Sepia => keymap::ActionId::PageSepia,
        PageMode::Dim => keymap::ActionId::PageDim,
        PageMode::Dark => keymap::ActionId::PageDark,
    }
}

/// Paints the viewer pane for the current state.
pub fn show(ui: &mut Ui, ctx: &Context, state: &mut State) {
    let Some(opened) = &state.opened else {
        ui.heading("Skolia");
        ui.label(format!(
            "No file open. {} finds files opened before, or run `app.exe file.pdf`.",
            keymap::ActionId::QuickOpen.default_shortcut()
        ));
        return;
    };

    let (doc, page_sizes) = match &opened.doc {
        Ok((doc, sizes, _outline)) => (*doc, sizes.clone()),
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

    state.search.poll();

    let area_rect = ui.available_rect_before_wrap();
    let viewport_w = area_rect.width().max(1.0);
    // shortcut: includes the toolbar row (and the find bar, when open) drawn below, so fit-page
    // and the cursor anchor are off by about that much height; upgrade by reading the rect again
    // once those rows are drawn, if that drift ever becomes noticeable.
    let viewport_h = ui.available_height().max(1.0);
    let viewport = Vec2::new(viewport_w, viewport_h);

    // What is on screen was laid out for last frame's viewport, which differs after a resize.
    let old_viewport = state.last_viewport.replace(viewport).unwrap_or(viewport);
    let old_layout = compute_layout(state.zoom, old_viewport.x, old_viewport.y, &page_sizes);
    let resized = old_viewport != viewport;

    let cursor_rel = ctx
        .input(|i| i.pointer.hover_pos())
        .filter(|p| area_rect.contains(*p))
        .map(|p| p - area_rect.min)
        .unwrap_or(viewport / 2.0);
    let anchor = anchor_at(&old_layout, state.scroll_offset + cursor_rel);
    let here = anchor_at(&old_layout, state.scroll_offset);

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
            egui::ComboBox::from_id_salt("page_mode")
                .selected_text(page_mode_action(state.page_mode).label())
                .show_ui(ui, |ui| {
                    for mode in PageMode::ALL {
                        let label = page_mode_action(mode).label();
                        ui.selectable_value(&mut state.page_mode, mode, label);
                    }
                });
            requested
        })
        .inner;
    if toolbar_zoom.is_some() {
        new_zoom = toolbar_zoom;
    }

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

    if state.search.open {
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

    let layout = if new_zoom.is_some() || resized {
        state.zoom = new_zoom.unwrap_or(state.zoom);
        compute_layout(state.zoom, viewport_w, viewport_h, &page_sizes)
    } else {
        old_layout
    };

    // A zoom keeps the point under the cursor still; a resize keeps the top of the view, so
    // Fit width and Fit page don't slide to another page. The scroll area does the clamping.
    let mut forced_offset = if new_zoom.is_some() {
        Some(anchored_offset(&layout, anchor, cursor_rel, viewport))
    } else {
        resized.then(|| anchored_offset(&layout, here, Vec2::ZERO, Vec2::ZERO))
    };

    let mut jump = None;
    let mut from_search = false;
    if state.search.jump_to_hit {
        state.search.jump_to_hit = false;
        jump = jump_to_hit_offset(
            &layout,
            &state.search,
            &page_sizes,
            state.scroll_offset,
            state.view_height,
        );
        from_search = jump.is_some();
    }

    let from_link = std::mem::take(&mut state.jump_from_link);
    if let Some(page) = state.jump_to_page.take() {
        if let Some(&top) = layout.offsets_y.get(page as usize) {
            // Clamped as the scroll area will, so re-jumping to where we are records nothing.
            let max_y = (layout.total_height - state.view_height).max(0.0);
            jump = Some(Vec2::new(state.scroll_offset.x, top.min(max_y)));
            from_search = false;
        }
    }

    if let Some(target) = jump {
        let distance = (target - state.scroll_offset).length();
        if !(from_search && state.search.jump_recorded) && state.history.record(here, distance) {
            state.back_to = from_link.then_some(here.page as u32);
            state.search.jump_recorded |= from_search;
        }
        forced_offset = Some(target);
    }

    if let Some(page) = state.restore_page.take() {
        let last = layout.offsets_y.len() - 1;
        forced_offset = Some(Vec2::new(0.0, layout.offsets_y[(page as usize).min(last)]));
    }

    let (back_key, forward_key) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::ALT, Key::ArrowLeft),
            i.consume_key(Modifiers::ALT, Key::ArrowRight),
        )
    });
    let to = if back_key {
        state.history.back(here)
    } else if forward_key {
        state.history.forward(here)
    } else {
        None
    };
    if let Some(offset) = state.scroll_to.take() {
        forced_offset = Some(offset);
    }
    if let Some(to) = to {
        state.back_to = None;
        let visible = Vec2::new(viewport_w, state.view_height);
        forced_offset = Some(anchored_offset(&layout, to, Vec2::ZERO, visible));
    }

    let mut scroll_area = egui::ScrollArea::both();
    if let Some(offset) = forced_offset {
        scroll_area = scroll_area.scroll_offset(offset);
    }

    let mut visible_keys = HashSet::new();
    let output = scroll_area.show_viewport(ui, |ui, viewport_rect| {
        ui.set_width(layout.content_width);
        ui.set_height(layout.total_height);
        // Page rects are in content space (origin at the document's top-left); this ui's own
        // origin already accounts for the current scroll, so every page rect is built from it.
        let origin = ui.max_rect().min;

        let screen_height = viewport_rect.height().max(1.0);
        let lo = viewport_rect.min.y;
        let hi = viewport_rect.max.y + screen_height; // one screen ahead, per performance.md

        // `<=`, not `<`: a page whose top sits exactly at `lo` (as a forced jump-to-page
        // offset always does) has started, not ended, so it counts as the first visible page
        // rather than the one before it.
        let first = layout
            .offsets_y
            .partition_point(|&o| o <= lo)
            .saturating_sub(1);
        let last = layout
            .offsets_y
            .partition_point(|&o| o < hi)
            .min(layout.heights.len());

        state.current_page = first as u32;

        for page in first..last {
            let rect = egui::Rect::from_min_size(
                origin + egui::vec2(layout.x_offsets[page], layout.offsets_y[page]),
                egui::vec2(layout.widths[page], layout.heights[page]),
            );
            let render_width = bucketed_render_width(layout.widths[page], ctx.pixels_per_point());
            visible_keys.insert(state.tile_key(page as u32, render_width));
            let geom = PageGeom {
                rect,
                height_pts: page_sizes[page].1,
                scale: layout.scale,
            };
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                show_page(ui, ctx, state, doc, page as u32, render_width, geom);
            });
        }
    });

    state.scroll_offset = output.state.offset;
    state.view_height = output.inner_rect.height();
    show_back_button(ctx, state, &layout, output.inner_rect);
    state.retain_tiles(|key| visible_keys.contains(&key));

    if !state.pending.is_empty() || state.search.is_searching() {
        ctx.request_repaint();
    }
}

/// A page's on-screen rect and the facts needed to place a PDF-point coordinate within it.
struct PageGeom {
    rect: egui::Rect,
    height_pts: f32,
    scale: f32,
}

fn show_page(
    ui: &mut Ui,
    ctx: &Context,
    state: &mut State,
    doc: engine::DocHandle,
    page: u32,
    render_width: u32,
    geom: PageGeom,
) {
    let rect = geom.rect;
    let key = state.tile_key(page, render_width);

    if let Some(pending) = state.pending.get(&key) {
        match pending.rx.try_recv() {
            Ok(Ok(rendered)) => {
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [rendered.width as usize, rendered.height as usize],
                    &rendered.rgba,
                );
                state.cache.insert(ctx, key, image);
                state.links.insert(page, rendered.links);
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

    let cached = state.cache.get(key).is_some();
    if !cached && !state.failed.contains(&key) && !state.pending.contains_key(&key) {
        let pending = state.request_tile(doc, key);
        state.pending.insert(key, pending);
    }

    if let Some(image) = state.page_image(key) {
        ui.add(image.fit_to_exact_size(rect.size()));
    } else if state.failed.contains(&key) {
        ui.centered_and_justified(|ui| ui.label("Could not render this page."));
    } else {
        ui.centered_and_justified(|ui| ui.spinner());
    }

    draw_search_highlights(ui, &state.search, page, &geom);
    handle_links(ui, state, page, &geom);
}

/// Where a `(left, bottom, right, top)` rect in PDF points lands on screen.
/// shortcut: assumes the page box starts at (0, 0); handle CropBox offsets with F1.9.
fn screen_rect(geom: &PageGeom, (left, bottom, right, top): (f32, f32, f32, f32)) -> egui::Rect {
    egui::Rect::from_two_pos(
        geom.rect.min + egui::vec2(left, geom.height_pts - top) * geom.scale,
        geom.rect.min + egui::vec2(right, geom.height_pts - bottom) * geom.scale,
    )
}

/// Makes the page's links clickable.
fn handle_links(ui: &Ui, state: &mut State, page: u32, geom: &PageGeom) {
    let Some(links) = state.links.get(&page) else {
        return;
    };
    for (i, link) in links.iter().enumerate() {
        let id = ui.id().with(("link", page, i));
        let response = ui
            .interact(screen_rect(geom, link.rect), id, egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            state.jump_to_page = Some(link.page_index);
            state.jump_from_link = true;
            // The jump is applied next frame.
            ui.ctx().request_repaint();
        }
    }
}

/// After a link jump, a button floating over the page list that returns to where it was.
fn show_back_button(ctx: &Context, state: &mut State, layout: &Layout, area: egui::Rect) {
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
            state.scroll_to = Some(anchored_offset(layout, to, Vec2::ZERO, area.size()));
        }
        state.back_to = None;
        ctx.request_repaint();
    }
}

/// Paints a translucent box over each search hit on `page`, brighter for the current one.
fn draw_search_highlights(ui: &Ui, search: &SearchState, page: u32, geom: &PageGeom) {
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

    #[test]
    fn jump_to_hit_offset_scrolls_down_to_the_current_hits_page() {
        let page_sizes = sizes(3, 200.0, 260.0);
        let layout = compute_layout(ZoomMode::Custom(1.0), 300.0, 300.0, &page_sizes);
        let mut search = SearchState::new();
        search.hits.push(engine::SearchHit {
            page_index: 1,
            rects: vec![(10.0, 200.0, 50.0, 230.0)], // (left, bottom, right, top)
        });
        search.current = Some(0);

        let offset = jump_to_hit_offset(&layout, &search, &page_sizes, Vec2::ZERO, 300.0)
            .expect("a current hit should produce an offset");

        // Page 1 starts at content-y 268 (page 0's 260 + the 8pt gap); the hit's top is 30pts
        // below the page's own top (260 - 230), landing at content-y 298. The target keeps the
        // hit a third of the way down the 300pt-tall viewport, i.e. 90pts from the top.
        assert!((offset.y - (298.0 - 90.0)).abs() < 1e-3);
    }

    #[test]
    fn jump_to_hit_offset_is_none_without_a_current_hit() {
        let page_sizes = sizes(1, 200.0, 260.0);
        let layout = compute_layout(ZoomMode::Custom(1.0), 300.0, 300.0, &page_sizes);
        let search = SearchState::new();
        assert!(jump_to_hit_offset(&layout, &search, &page_sizes, Vec2::ZERO, 300.0).is_none());
    }
}
