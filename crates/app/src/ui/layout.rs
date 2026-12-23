//! Page positions and sizes for one scale, and the geometry (turning, anchoring, zoom-step
//! math) the viewer pane lays pages out and scrolls with.

use std::collections::HashMap;

use eframe::egui::{self, Vec2};

use crate::app::{ZoomMode, ZOOM_MAX, ZOOM_MIN, ZOOM_STEP};
use crate::history::Anchor;
use crate::search_state::SearchState;

pub(super) const PAGE_GAP: f32 = 8.0;
/// Room kept beside what a jump goes to.
const MARGIN: f32 = 8.0;
/// Render-width tiles are cached at, rounded to this many logical points, so a sub-pixel
/// resize doesn't spuriously invalidate (and re-render) every visible tile.
pub(super) const WIDTH_BUCKET: f32 = 20.0;
/// A render request is never asked for more than this many device pixels wide: well under
/// wgpu's typical 8192 max texture dimension, with headroom for a tall or HiDPI page.
pub(super) const MAX_RENDER_WIDTH_PX: u32 = 4096;
/// 1 PDF point is 1/72"; a logical pixel is 1/96" (egui's own convention), so "actual size" is
/// this many logical pixels per point, not a 1:1 ratio.
pub(super) const ACTUAL_SIZE_SCALE: f32 = 96.0 / 72.0;

pub(super) fn zoomed_by(old_scale: f32, factor: f32) -> ZoomMode {
    ZoomMode::Custom((old_scale * factor).clamp(ZOOM_MIN, ZOOM_MAX))
}

pub(super) fn zoomed_in(old_scale: f32) -> ZoomMode {
    zoomed_by(old_scale, ZOOM_STEP)
}

pub(super) fn zoomed_out(old_scale: f32) -> ZoomMode {
    zoomed_by(old_scale, ZOOM_STEP.recip())
}

/// Page positions and sizes (in logical pixels) for one scale.
pub(super) struct Layout {
    pub(super) scale: f32,
    pub(super) widths: Vec<f32>,
    pub(super) heights: Vec<f32>,
    /// Each page's top, and its left edge (pages narrower than `content_width` are centered).
    pub(super) offsets_y: Vec<f32>,
    pub(super) x_offsets: Vec<f32>,
    pub(super) content_width: f32,
    pub(super) total_height: f32,
}

/// A page's on-screen rect and the facts needed to place a PDF-point coordinate within it.
pub(super) struct PageGeom {
    pub(super) rect: egui::Rect,
    /// The page's size in points before the reader's rotation.
    pub(super) size: (f32, f32),
    pub(super) turns: u8,
    pub(super) scale: f32,
}

/// A page's size once turned by the reader.
pub fn turned((w, h): (f32, f32), quarter_turns: u8) -> (f32, f32) {
    if quarter_turns % 2 == 1 {
        (h, w)
    } else {
        (w, h)
    }
}

/// Where a `(left, bottom, right, top)` rect on a page of size `(w, h)` lands, in the same
/// bottom-left terms, once the page is turned clockwise.
pub(super) fn turn_rect(
    (left, bottom, right, top): (f32, f32, f32, f32),
    (w, h): (f32, f32),
    quarter_turns: u8,
) -> (f32, f32, f32, f32) {
    match quarter_turns % 4 {
        1 => (bottom, w - right, top, w - left),
        2 => (w - right, h - top, w - left, h - bottom),
        3 => (h - top, left, h - bottom, right),
        _ => (left, bottom, right, top),
    }
}

/// Where a `(left, bottom, right, top)` rect in the engine's page points lands on screen.
pub(super) fn screen_rect(geom: &PageGeom, rect: (f32, f32, f32, f32)) -> egui::Rect {
    let (left, bottom, right, top) = turn_rect(rect, geom.size, geom.turns);
    let height_pts = turned(geom.size, geom.turns).1;
    egui::Rect::from_two_pos(
        geom.rect.min + egui::vec2(left, height_pts - top) * geom.scale,
        geom.rect.min + egui::vec2(right, height_pts - bottom) * geom.scale,
    )
}

pub(super) fn compute_layout(
    zoom: ZoomMode,
    viewport_w: f32,
    viewport_h: f32,
    page_sizes: &[(f32, f32)],
    rotations: &HashMap<u32, u8>,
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

    // The scale above comes from the unturned first page, so turning a page never resizes the
    // others.
    let (widths, heights): (Vec<f32>, Vec<f32>) = page_sizes
        .iter()
        .zip(0u32..)
        .map(|(&size, page)| {
            let (w, h) = turned(size, rotations.get(&page).copied().unwrap_or(0));
            (w * scale, h * scale)
        })
        .unzip();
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
pub(super) fn anchor_at(layout: &Layout, content: Vec2) -> Anchor {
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
pub(super) fn anchored_offset(
    layout: &Layout,
    anchor: Anchor,
    cursor_rel: Vec2,
    viewport: Vec2,
) -> Vec2 {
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

/// Where a resized `view` scrolls to: the same point at the top. It must stop where the content
/// does, as the scroll area only clamps after it has painted a frame.
pub(super) fn resized_offset(layout: &Layout, here: Anchor, view: Vec2) -> Vec2 {
    anchored_offset(layout, here, Vec2::ZERO, view)
}

/// The horizontal offset that centres `page`, or zero if the content is no wider than that.
pub(super) fn centred_x(layout: &Layout, page: usize, viewport_w: f32) -> f32 {
    (layout.x_offsets[page] + (layout.widths[page] - viewport_w) / 2.0).max(0.0)
}

pub(super) fn bucketed_render_width(width_px: f32, pixels_per_point: f32) -> u32 {
    let device_px = width_px * pixels_per_point;
    let bucket = (WIDTH_BUCKET * pixels_per_point).max(1.0);
    (((device_px / bucket).ceil() * bucket).max(1.0) as u32).min(MAX_RENDER_WIDTH_PX)
}

/// The scroll offset that brings the current search hit into view, roughly a third of the way
/// down the viewport, or `None` if there's no current hit (or it names a page this layout
/// doesn't have).
pub(super) fn jump_to_hit_offset(
    layout: &Layout,
    search: &SearchState,
    page_sizes: &[(f32, f32)],
    rotations: &HashMap<u32, u8>,
    current_offset: Vec2,
    viewport: Vec2,
) -> Option<Vec2> {
    let hit = search.hits.get(search.current?)?;
    jump_to_rect_offset(
        layout,
        hit.page_index,
        *hit.rects.first()?,
        page_sizes,
        rotations,
        current_offset,
        viewport,
    )
}

/// The scroll offset that brings `rect` on a page into view, likewise.
///
/// Sideways it moves only if some of `rect` is out of view.
pub(super) fn jump_to_rect_offset(
    layout: &Layout,
    page_index: u32,
    rect: (f32, f32, f32, f32),
    page_sizes: &[(f32, f32)],
    rotations: &HashMap<u32, u8>,
    current_offset: Vec2,
    viewport: Vec2,
) -> Option<Vec2> {
    let page = page_index as usize;
    let size = *page_sizes.get(page)?;
    let turns = rotations.get(&page_index).copied().unwrap_or(0);
    let (left_pt, _, right_pt, top_pt) = turn_rect(rect, size, turns);
    let page_h = turned(size, turns).1;
    let y = layout.offsets_y.get(page)? + (page_h - top_pt).max(0.0) * layout.scale;
    let target_y = (y - viewport.y * 0.3).clamp(0.0, (layout.total_height - viewport.y).max(0.0));
    // Only move sideways if the hit would be out of view (a turned page can be wider).
    let left = layout.x_offsets[page] + left_pt * layout.scale;
    let right = layout.x_offsets[page] + right_pt * layout.scale;
    let visible = current_offset.x..=current_offset.x + viewport.x;
    let target_x = if visible.contains(&left) && visible.contains(&right) {
        current_offset.x
    } else {
        // Further along if its end would be cut off, but never past its start. The margin
        // keeps an outline round it in view.
        let whole = (right + MARGIN - viewport.x).min(left - MARGIN);
        (left - viewport.x * 0.3).max(whole).max(0.0)
    };
    Some(Vec2::new(target_x, target_y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sizes(n: usize, w: f32, h: f32) -> Vec<(f32, f32)> {
        vec![(w, h); n]
    }

    #[test]
    fn fit_width_scales_the_reference_page_to_the_viewport_width() {
        let layout = compute_layout(
            ZoomMode::FitWidth,
            400.0,
            1000.0,
            &sizes(3, 200.0, 260.0),
            &HashMap::new(),
        );
        assert_eq!(layout.scale, 2.0);
        assert_eq!(layout.widths[0], 400.0);
        assert_eq!(layout.heights[0], 520.0);
    }

    #[test]
    fn fit_page_scales_by_the_smaller_of_width_and_height_ratio() {
        // Viewport is short and wide relative to the page, so height is the binding constraint.
        let layout = compute_layout(
            ZoomMode::FitPage,
            1000.0,
            260.0,
            &sizes(1, 200.0, 260.0),
            &HashMap::new(),
        );
        assert_eq!(layout.scale, 1.0);
    }

    #[test]
    fn custom_zoom_uses_the_scale_directly() {
        let layout = compute_layout(
            ZoomMode::Custom(0.5),
            999.0,
            999.0,
            &sizes(1, 200.0, 260.0),
            &HashMap::new(),
        );
        assert_eq!(layout.scale, 0.5);
        assert_eq!(layout.widths[0], 100.0);
    }

    #[test]
    fn zoomed_in_page_grows_the_content_width_past_the_viewport() {
        // One page, wider than the viewport once zoomed in: the scroll area must be able to
        // reach the far edge (the F1.3 review's blocker: no horizontal scroll meant it couldn't).
        let layout = compute_layout(
            ZoomMode::Custom(3.0),
            400.0,
            999.0,
            &sizes(1, 200.0, 260.0),
            &HashMap::new(),
        );
        assert_eq!(layout.content_width, 600.0);
        assert_eq!(layout.x_offsets[0], 0.0);
    }

    #[test]
    fn anchor_round_trips_through_a_zoom_change() {
        // Page 1 (index 1) starts at y = 268 (260 + 8 gap) at scale 1.0; a point a third of the
        // way down it, and a quarter of the way across it, is content (50, 268 + 0.333*260).
        let before = compute_layout(
            ZoomMode::Custom(1.0),
            999.0,
            999.0,
            &sizes(3, 200.0, 260.0),
            &HashMap::new(),
        );
        let content = Vec2::new(
            before.x_offsets[1] + before.widths[1] / 4.0,
            before.offsets_y[1] + before.heights[1] / 3.0,
        );
        let anchor = anchor_at(&before, content);
        assert_eq!(anchor.page, 1);
        assert!((anchor.frac_x - 0.25).abs() < 1e-5);
        assert!((anchor.frac_y - 1.0 / 3.0).abs() < 1e-5);

        // At double the zoom, the same anchor must land on the same fraction of the same page.
        let after = compute_layout(
            ZoomMode::Custom(2.0),
            999.0,
            999.0,
            &sizes(3, 200.0, 260.0),
            &HashMap::new(),
        );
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
        let before = compute_layout(
            ZoomMode::Custom(1.0),
            300.0,
            300.0,
            &sizes(1, 200.0, 260.0),
            &HashMap::new(),
        );
        let viewport = Vec2::new(300.0, 300.0);
        let cursor_rel = viewport / 2.0; // (150, 150)
        let anchor = anchor_at(&before, cursor_rel); // no prior scroll, so content == cursor_rel

        let after = compute_layout(
            ZoomMode::Custom(2.0),
            300.0,
            300.0,
            &sizes(1, 200.0, 260.0),
            &HashMap::new(),
        );
        let offset = anchored_offset(&after, anchor, cursor_rel, viewport);

        let anchor_content_after = Vec2::new(
            after.x_offsets[anchor.page] + anchor.frac_x * after.widths[anchor.page],
            after.offsets_y[anchor.page] + anchor.frac_y * after.heights[anchor.page],
        );
        // The point that was under the cursor must still be at cursor_rel once scrolled to `offset`.
        assert!(((anchor_content_after - offset) - cursor_rel).length() < 1e-3);
    }

    #[test]
    fn resizing_never_scrolls_past_what_there_is_to_show() {
        let layout = compute_layout(
            ZoomMode::Custom(1.0),
            500.0,
            300.0,
            &sizes(3, 200.0, 260.0),
            &HashMap::new(),
        );
        let view = Vec2::new(500.0, 300.0);
        // Scrolled down into the second page, and not sideways: there is nowhere to go.
        let here = anchor_at(&layout, Vec2::new(0.0, 300.0));
        let offset = resized_offset(&layout, here, view);
        assert_eq!(offset.x, 0.0);
        assert!((offset.y - 300.0).abs() < 1e-3);
        // A point too near the end to be at the top: stop with the end at the bottom.
        let end = anchor_at(&layout, Vec2::new(0.0, layout.total_height - 100.0));
        let offset = resized_offset(&layout, end, view);
        assert_eq!(offset.y, layout.total_height - view.y);
    }

    #[test]
    fn a_rect_turns_with_its_page() {
        // Near the top-left of a 200x300 page.
        let rect = (10.0, 270.0, 50.0, 290.0);
        let size = (200.0, 300.0);
        assert_eq!(turn_rect(rect, size, 1), (270.0, 150.0, 290.0, 190.0));
        assert_eq!(turn_rect(rect, size, 2), (150.0, 10.0, 190.0, 30.0));
        assert_eq!(turn_rect(rect, size, 3), (10.0, 10.0, 30.0, 50.0));
    }

    #[test]
    fn turning_one_page_leaves_the_others_as_they_were() {
        let pages = sizes(3, 200.0, 260.0);
        let turns = HashMap::from([(0, 1)]);
        let layout = compute_layout(ZoomMode::FitWidth, 400.0, 999.0, &pages, &turns);
        assert_eq!((layout.widths[0], layout.heights[0]), (520.0, 400.0));
        assert_eq!((layout.widths[1], layout.heights[1]), (400.0, 520.0));
    }

    #[test]
    fn a_restored_page_is_centred_when_a_turned_page_widens_the_content() {
        let pages = sizes(3, 200.0, 260.0);
        let turns = HashMap::from([(0, 1)]);
        let layout = compute_layout(ZoomMode::FitWidth, 400.0, 999.0, &pages, &turns);
        // Content is 520 wide; page 1 (400 wide) sits 60 in, exactly filling the view there.
        assert_eq!(centred_x(&layout, 1, 400.0), 60.0);
        assert_eq!(centred_x(&layout, 0, 400.0), 60.0);
    }

    #[test]
    fn render_width_is_capped_for_very_high_zoom() {
        assert!(bucketed_render_width(100_000.0, 2.0) <= MAX_RENDER_WIDTH_PX);
    }

    #[test]
    fn jump_to_hit_offset_scrolls_down_to_the_current_hits_page() {
        let page_sizes = sizes(3, 200.0, 260.0);
        let layout = compute_layout(
            ZoomMode::Custom(1.0),
            300.0,
            300.0,
            &page_sizes,
            &HashMap::new(),
        );
        let mut search = SearchState::new();
        search.hits.push(engine::SearchHit {
            page_index: 1,
            rects: vec![(10.0, 200.0, 50.0, 230.0)], // (left, bottom, right, top)
        });
        search.current = Some(0);

        let offset = jump_to_hit_offset(
            &layout,
            &search,
            &page_sizes,
            &HashMap::new(),
            Vec2::ZERO,
            Vec2::new(300.0, 300.0),
        )
        .expect("a current hit should produce an offset");

        // Page 1 starts at content-y 268 (page 0's 260 + the 8pt gap); the hit's top is 30pts
        // below the page's own top (260 - 230), landing at content-y 298. The target keeps the
        // hit a third of the way down the 300pt-tall viewport, i.e. 90pts from the top.
        assert!((offset.y - (298.0 - 90.0)).abs() < 1e-3);
    }

    #[test]
    fn jump_to_hit_offset_is_none_without_a_current_hit() {
        let page_sizes = sizes(1, 200.0, 260.0);
        let layout = compute_layout(
            ZoomMode::Custom(1.0),
            300.0,
            300.0,
            &page_sizes,
            &HashMap::new(),
        );
        let search = SearchState::new();
        assert!(jump_to_hit_offset(
            &layout,
            &search,
            &page_sizes,
            &HashMap::new(),
            Vec2::ZERO,
            Vec2::new(300.0, 300.0)
        )
        .is_none());
    }
}
