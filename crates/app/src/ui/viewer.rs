//! The main pane: a continuously scrolling page list. Only pages within the visible viewport
//! plus one screen ahead are rendered (performance.md); everything else is just blank space
//! reserved by its known PDF-point size, so scrolling a 500-page document stays cheap.
//!
//! All pages share one scale (F1.3's zoom), computed from a reference page (the first one) and
//! applied uniformly; a page narrower than that reference is centered rather than stretched.

use std::collections::HashSet;

use eframe::egui::{self, Context, Key, Modifiers, Ui, Vec2};

use crate::app::{State, ZoomMode};

use super::layout::{
    bucketed_render_width, compute_layout, zoomed_by, zoomed_in, zoomed_out, PageGeom,
    ACTUAL_SIZE_SCALE,
};
use super::overlays::{show_back_button, show_save_error};
use super::scroll::{
    anchor_at, anchored_offset, centred_x, jump_to_hit_offset, jump_to_rect_offset, resized_offset,
};
use super::{area, link_card, page, ruler, searchable, select, selection_bar, toolbar};

/// Paints the view in hand; of the two of a split window, the one in use has an outline.
pub fn show(ui: &mut Ui, ctx: &Context, state: &mut State) {
    let pane = ui.available_rect_before_wrap();
    state.view.shown = Some(pane);
    // Two views can be tabs of one place, and each keeps its own scroll.
    ui.push_id(state.view.id, |ui| contents(ui, ctx, state));
    if state.other.is_some() && !state.away {
        let line = egui::Stroke::new(2.0_f32, ui.visuals().selection.stroke.color);
        ui.painter().rect_stroke(pane.shrink(1.0), 0.0, line);
    }
}

fn contents(ui: &mut Ui, ctx: &Context, state: &mut State) {
    let Some(opened) = &state.doc.opened else {
        ui.heading("Skolia");
        ui.label(format!(
            "No file open. {} finds files opened before, or run `app.exe file.pdf`.",
            keymap::ActionId::QuickOpen.default_shortcut()
        ));
        if ui.button(keymap::ActionId::Library.label()).clicked() {
            super::library::toggle(state);
        }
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

    state.view.search.poll();

    let area_rect = ui.available_rect_before_wrap();
    let viewport_w = area_rect.width().max(1.0);
    // shortcut: includes the toolbar row (and the find bar, when open) drawn below, so fit-page
    // and the cursor anchor are off by about that much height; upgrade by reading the rect again
    // once those rows are drawn, if that drift ever becomes noticeable.
    let viewport_h = ui.available_height().max(1.0);
    let viewport = Vec2::new(viewport_w, viewport_h);

    // What is on screen was laid out for last frame's viewport, which differs after a resize.
    let old_viewport = state
        .view
        .last_viewport
        .replace(viewport)
        .unwrap_or(viewport);
    let turned = state.view.turned.as_ref();
    let old_layout = compute_layout(
        state.view.zoom,
        old_viewport.x,
        old_viewport.y,
        &page_sizes,
        turned.unwrap_or(&state.doc.rotations),
    );
    // In another pane the scroll area starts from its top.
    let resized = old_viewport != viewport || state.view.pane.replace(ui.id()) != Some(ui.id());

    let here = anchor_at(&old_layout, state.view.scroll_offset);

    let mut new_zoom = ctx.input_mut(|i| {
        if state.away {
            None
        } else if i.consume_key(Modifiers::CTRL, Key::Num0) {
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

    let asked = if state.other.is_some() {
        // Both sides share the one above them.
        state.view.zoom_request.take()
    } else {
        toolbar::show(ui, state, old_layout.scale)
    };
    new_zoom = asked.or(new_zoom);
    toolbar::find(ui, ctx, state, doc);
    if state.other.is_none() {
        show_save_error(ui, state);
        searchable::show(ui, state);
    }

    // Measured here, below the toolbar and find bar, where the page list really starts.
    let pages_rect = ui.available_rect_before_wrap();
    let pointer = ctx
        .input(|i| i.pointer.hover_pos())
        .filter(|p| pages_rect.contains(*p));
    let cursor_rel = pointer.map_or(pages_rect.size() / 2.0, |p| p - pages_rect.min);
    let anchor = anchor_at(&old_layout, state.view.scroll_offset + cursor_rel);
    // A touchpad pinch, or Ctrl with the scroll wheel.
    let pinch = ctx.input(|i| i.zoom_delta());
    if pointer.is_some() && pinch != 1.0 {
        new_zoom = Some(zoomed_by(old_layout.scale, pinch));
    }

    state.apply_rotation();
    // By this view, or by the other one of the same document.
    let turned = state.view.turned.as_ref();
    let rotated = turned.is_some_and(|turned| *turned != state.doc.rotations);
    if rotated || state.view.turned.is_none() {
        state.view.turned = Some(state.doc.rotations.clone());
    }
    let layout = if new_zoom.is_some() || resized || rotated {
        state.view.zoom = new_zoom.unwrap_or(state.view.zoom);
        compute_layout(
            state.view.zoom,
            viewport_w,
            viewport_h,
            &page_sizes,
            &state.doc.rotations,
        )
    } else {
        old_layout
    };
    state.view.scale = layout.scale;

    // A zoom keeps the point under the cursor still; a resize keeps the top of the view, so
    // Fit width and Fit page don't slide to another page.
    let mut forced_offset = if new_zoom.is_some() {
        Some(anchored_offset(&layout, anchor, cursor_rel, viewport))
    } else {
        (resized || rotated).then(|| resized_offset(&layout, here, pages_rect.size()))
    };
    // A turned page can widen the content; stay centred so the other pages don't shift.
    if let Some(offset) = forced_offset.as_mut().filter(|_| rotated) {
        offset.x = centred_x(&layout, here.page, viewport_w);
    }

    let mut jump = None;
    let mut from_search = false;
    if state.view.search.jump_to_hit {
        state.view.search.jump_to_hit = false;
        jump = jump_to_hit_offset(
            &layout,
            &state.view.search,
            &page_sizes,
            &state.doc.rotations,
            state.view.scroll_offset,
            Vec2::new(viewport_w, state.view.height),
        );
        from_search = jump.is_some();
        let search = &state.view.search;
        let hit = search.current.and_then(|i| search.hits.get(i));
        if let Some((page, words)) = hit.and_then(|h| Some((h.page_index, *h.rects.first()?))) {
            let middle = (words.0, (words.1 + words.3) / 2.0);
            state.view.ruler.start_on(page, middle);
        }
    }

    // A click on a side note: to its words, or to the top of its page.
    if let Some((page, rect)) = state.view.jump_to_note.take() {
        let to = match rect {
            Some(rect) => jump_to_rect_offset(
                &layout,
                page,
                rect,
                &page_sizes,
                &state.doc.rotations,
                state.view.scroll_offset,
                Vec2::new(viewport_w, state.view.height),
            ),
            None => layout.offsets_y.get(page as usize).map(|&top| {
                // Clamped as the scroll area will, so a second click records nothing.
                let max_y = (layout.total_height - state.view.height).max(0.0);
                Vec2::new(state.view.scroll_offset.x, top.min(max_y))
            }),
        };
        jump = to.or(jump);
        from_search &= to.is_none();
        let words = rect.map(|(left, _, _, top)| (left, top));
        state.view.ruler.start(page, words);
    }

    let from_link = std::mem::take(&mut state.view.jump_from_link);
    let place = state.view.jump_place.take();
    if let Some(page) = state.view.jump_to_page.take() {
        // To the point a link names, or to the top of the page.
        let to = place.and_then(|(x, y)| {
            jump_to_rect_offset(
                &layout,
                page,
                (x, y, x, y),
                &page_sizes,
                &state.doc.rotations,
                state.view.scroll_offset,
                Vec2::new(viewport_w, state.view.height),
            )
        });
        let to = to.or_else(|| {
            let &top = layout.offsets_y.get(page as usize)?;
            // Clamped as the scroll area will, so re-jumping to where we are records nothing.
            let max_y = (layout.total_height - state.view.height).max(0.0);
            Some(Vec2::new(state.view.scroll_offset.x, top.min(max_y)))
        });
        from_search &= to.is_none();
        jump = to.or(jump);
        state.view.ruler.start(page, place);
    }

    if let Some(target) = jump {
        let distance = (target - state.view.scroll_offset).length();
        if !(from_search && state.view.search.jump_recorded)
            && state.view.history.record(here, distance)
        {
            state.view.back_to = from_link.then_some(here.page as u32);
            state.view.search.jump_recorded |= from_search;
        }
        forced_offset = Some(target);
    }

    if let Some(page) = state.view.restore_page.take() {
        let last = layout.offsets_y.len() - 1;
        let page = (page as usize).min(last);
        forced_offset = Some(Vec2::new(
            centred_x(&layout, page, viewport_w),
            layout.offsets_y[page],
        ));
    }

    let in_use = !state.away;
    let (back_key, forward_key) = ctx.input_mut(|i| {
        (
            in_use && i.consume_key(Modifiers::ALT, Key::ArrowLeft),
            in_use && i.consume_key(Modifiers::ALT, Key::ArrowRight),
        )
    });
    let to = if back_key {
        state.view.history.back(here)
    } else if forward_key {
        state.view.history.forward(here)
    } else {
        None
    };
    // Asked for last frame (Back, a drag scrolling on); a zoom or jump made now outranks it.
    forced_offset = forced_offset.or(state.view.scroll_to.take());
    if let Some(to) = to {
        state.view.back_to = None;
        let visible = Vec2::new(viewport_w, state.view.height);
        forced_offset = Some(anchored_offset(&layout, to, Vec2::ZERO, visible));
    }
    let visible = Vec2::new(viewport_w, state.view.height);
    forced_offset = forced_offset.or(ruler::steer(ctx, state, &layout, visible));
    let was = state.view.scroll_offset;

    let mut scroll_area = egui::ScrollArea::both();
    if let Some(offset) = forced_offset {
        scroll_area = scroll_area.scroll_offset(offset);
    }

    let mut visible_keys = HashSet::new();
    let mut selected_lines = Vec::new();
    let mut area_shown = None;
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

        state.view.current_page = first as u32;

        for page in first..last {
            let rect = egui::Rect::from_min_size(
                origin + egui::vec2(layout.x_offsets[page], layout.offsets_y[page]),
                egui::vec2(layout.widths[page], layout.heights[page]),
            );
            let render_width = bucketed_render_width(layout.widths[page], ctx.pixels_per_point());
            visible_keys.insert(state.tile_key(page as u32, render_width));
            let geom = PageGeom {
                rect,
                size: page_sizes[page],
                turns: state.turns(page as u32),
                scale: layout.scale,
            };
            let area = egui::UiBuilder::new().max_rect(rect);
            let shown = ui.allocate_new_ui(area, |ui| {
                page::show(ui, ctx, state, doc, page as u32, render_width, geom)
            });
            let (lines, area) = shown.inner;
            selected_lines.extend(lines);
            area_shown = area_shown.or(area);
        }
    });

    state.view.scroll_offset = output.state.offset;
    state.view.height = output.inner_rect.height();
    let scrolled = forced_offset.is_none() && output.state.offset != was;
    // Over the pages and all that is on them, and under what floats over them.
    ruler::show(ui, state, &layout, output.inner_rect, scrolled);
    show_back_button(ctx, state, &layout, output.inner_rect);
    let content = Vec2::new(layout.content_width, layout.total_height);
    select::follow_drag(ctx, state, output.inner_rect, content);
    selection_bar::show(ui, state, doc, &selected_lines, output.inner_rect);
    area::show(ui, state, area_shown, output.inner_rect);
    link_card::show(ctx, state, doc, &page_sizes);
    if in_use {
        state.brush_area = Some(output.inner_rect);
    }
    state.view.retain_tiles(|key| visible_keys.contains(&key));

    if !state.view.pending.is_empty() || state.view.search.is_searching() {
        ctx.request_repaint();
    }
}
