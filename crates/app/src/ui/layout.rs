//! Page positions and sizes for one scale, and the geometry (turning, zoom-step math) the viewer
//! pane lays pages out with. Scrolling within a layout is in [`super::scroll`].

use std::collections::HashMap;

use eframe::egui;

use crate::app::{ZoomMode, ZOOM_MAX, ZOOM_MIN, ZOOM_STEP};

pub(super) const PAGE_GAP: f32 = 8.0;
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

impl Layout {
    /// Where `page`, of `size` before its `turns`, lies in the scrolled content.
    pub(super) fn geom(&self, page: usize, size: (f32, f32), turns: u8) -> PageGeom {
        let corner = egui::pos2(self.x_offsets[page], self.offsets_y[page]);
        let shown = egui::vec2(self.widths[page], self.heights[page]);
        PageGeom {
            rect: egui::Rect::from_min_size(corner, shown),
            size,
            turns,
            scale: self.scale,
        }
    }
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

pub(super) fn bucketed_render_width(width_px: f32, pixels_per_point: f32) -> u32 {
    let device_px = width_px * pixels_per_point;
    let bucket = (WIDTH_BUCKET * pixels_per_point).max(1.0);
    (((device_px / bucket).ceil() * bucket).max(1.0) as u32).min(MAX_RENDER_WIDTH_PX)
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
    fn render_width_is_capped_for_very_high_zoom() {
        assert!(bucketed_render_width(100_000.0, 2.0) <= MAX_RENDER_WIDTH_PX);
    }
}
