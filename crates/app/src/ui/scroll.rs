//! Where to scroll within a [`Layout`]: keeping a point in place when the layout changes, and
//! bringing a place on a page into view.

use std::collections::HashMap;

use eframe::egui::Vec2;

use crate::history::Anchor;
use crate::search_state::SearchState;

use super::layout::{turn_rect, turned, Layout};

/// Room kept beside what a jump goes to.
const MARGIN: f32 = 8.0;
/// How far across and down the view a jump puts its place.
pub(super) const LANDS_AT: f32 = 0.3;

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
    let max_y = (layout.total_height - viewport.y).max(0.0);
    let target_y = (y - viewport.y * LANDS_AT).clamp(0.0, max_y);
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
        (left - viewport.x * LANDS_AT).max(whole).max(0.0)
    };
    Some(Vec2::new(target_x, target_y))
}

#[cfg(test)]
mod tests {
    use super::super::layout::compute_layout;
    use super::*;
    use crate::app::ZoomMode;

    fn sizes(n: usize, w: f32, h: f32) -> Vec<(f32, f32)> {
        vec![(w, h); n]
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
    fn a_restored_page_is_centred_when_a_turned_page_widens_the_content() {
        let pages = sizes(3, 200.0, 260.0);
        let turns = HashMap::from([(0, 1)]);
        let layout = compute_layout(ZoomMode::FitWidth, 400.0, 999.0, &pages, &turns);
        // Content is 520 wide; page 1 (400 wide) sits 60 in, exactly filling the view there.
        assert_eq!(centred_x(&layout, 1, 400.0), 60.0);
        assert_eq!(centred_x(&layout, 0, 400.0), 60.0);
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
