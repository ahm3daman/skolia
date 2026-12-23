//! The main pane: a continuously scrolling page list. Only pages within the visible viewport
//! plus one screen ahead are rendered (performance.md); everything else is just blank space
//! reserved by its known PDF-point size, so scrolling a 500-page document stays cheap.
//!
//! All pages share one scale (F1.3's zoom), computed from a reference page (the first one) and
//! applied uniformly; a page narrower than that reference is centered rather than stretched.

use std::collections::HashSet;
use std::sync::mpsc::TryRecvError;

use eframe::egui::{self, Context, Key, Modifiers, Ui, Vec2};

use crate::app::{State, ZoomMode};

use super::layout::bucketed_render_width;
use super::layout::{
    anchor_at, anchored_offset, centred_x, compute_layout, jump_to_hit_offset, jump_to_rect_offset,
    resized_offset, screen_rect, zoomed_by, zoomed_in, zoomed_out, PageGeom, ACTUAL_SIZE_SCALE,
};
use super::overlays::{
    draw_search_highlights, handle_links, page_menu, show_back_button, show_save_error,
};
use super::{area, brush_panel, ink, note_boxes, select, selection_bar, toolbar};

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
    let old_layout = compute_layout(
        state.zoom,
        old_viewport.x,
        old_viewport.y,
        &page_sizes,
        &state.rotations,
    );
    let resized = old_viewport != viewport;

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

    let (typing, menu_open) = (ctx.wants_keyboard_input(), ctx.is_context_menu_open());
    ctx.input(|i| state.ink.sense(&i.events, typing, i.time, menu_open));
    brush_panel::keys(ctx, state);
    new_zoom = toolbar::show(ui, state, old_layout.scale).or(new_zoom);
    toolbar::find(ui, ctx, state, doc);
    show_save_error(ui, state);

    // Measured here, below the toolbar and find bar, where the page list really starts.
    let pages_rect = ui.available_rect_before_wrap();
    let pointer = ctx
        .input(|i| i.pointer.hover_pos())
        .filter(|p| pages_rect.contains(*p));
    let cursor_rel = pointer.map_or(pages_rect.size() / 2.0, |p| p - pages_rect.min);
    let anchor = anchor_at(&old_layout, state.scroll_offset + cursor_rel);
    // A touchpad pinch, or Ctrl with the scroll wheel.
    let pinch = ctx.input(|i| i.zoom_delta());
    if pointer.is_some() && pinch != 1.0 {
        new_zoom = Some(zoomed_by(old_layout.scale, pinch));
    }

    let rotated = state.apply_rotation();
    let layout = if new_zoom.is_some() || resized || rotated {
        state.zoom = new_zoom.unwrap_or(state.zoom);
        compute_layout(
            state.zoom,
            viewport_w,
            viewport_h,
            &page_sizes,
            &state.rotations,
        )
    } else {
        old_layout
    };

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
    if state.search.jump_to_hit {
        state.search.jump_to_hit = false;
        jump = jump_to_hit_offset(
            &layout,
            &state.search,
            &page_sizes,
            &state.rotations,
            state.scroll_offset,
            Vec2::new(viewport_w, state.view_height),
        );
        from_search = jump.is_some();
    }

    // A click on a side note: to its words, or to the top of its page.
    if let Some((page, rect)) = state.notes.jump.take() {
        let to = match rect {
            Some(rect) => jump_to_rect_offset(
                &layout,
                page,
                rect,
                &page_sizes,
                &state.rotations,
                state.scroll_offset,
                Vec2::new(viewport_w, state.view_height),
            ),
            None => layout.offsets_y.get(page as usize).map(|&top| {
                // Clamped as the scroll area will, so a second click records nothing.
                let max_y = (layout.total_height - state.view_height).max(0.0);
                Vec2::new(state.scroll_offset.x, top.min(max_y))
            }),
        };
        jump = to.or(jump);
        from_search &= to.is_none();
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
        let page = (page as usize).min(last);
        forced_offset = Some(Vec2::new(
            centred_x(&layout, page, viewport_w),
            layout.offsets_y[page],
        ));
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
    // Asked for last frame (Back, a drag scrolling on); a zoom or jump made now outranks it.
    forced_offset = forced_offset.or(state.scroll_to.take());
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
                size: page_sizes[page],
                turns: state.turns(page as u32),
                scale: layout.scale,
            };
            let area = egui::UiBuilder::new().max_rect(rect);
            let shown = ui.allocate_new_ui(area, |ui| {
                show_page(ui, ctx, state, doc, page as u32, render_width, geom)
            });
            let (lines, area) = shown.inner;
            selected_lines.extend(lines);
            area_shown = area_shown.or(area);
        }
    });

    state.scroll_offset = output.state.offset;
    state.view_height = output.inner_rect.height();
    show_back_button(ctx, state, &layout, output.inner_rect);
    let content = Vec2::new(layout.content_width, layout.total_height);
    select::follow_drag(ctx, state, output.inner_rect, content);
    selection_bar::show(ui, state, doc, &selected_lines, output.inner_rect);
    area::show(ui, state, area_shown, output.inner_rect);
    brush_panel::show(ctx, state, output.inner_rect);
    // A drag let go of where its page no longer is, or in another window: nothing moves.
    if !ctx.input(|i| i.pointer.primary_down() && i.focused) {
        state.drag = None;
        // Likewise a stroke, which is kept as far as it got.
        state.ink.finish();
    }
    state.retain_tiles(|key| visible_keys.contains(&key));

    if !state.pending.is_empty() || state.search.is_searching() {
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
    geom: PageGeom,
) -> (Vec<egui::Rect>, Option<egui::Rect>) {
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
                state.marks.insert(page, rendered.marks);
                state.text.insert(page, rendered.chars);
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

    let fresh = state.cache.is_fresh(key);
    if !fresh && !state.failed.contains(&key) && !state.pending.contains_key(&key) {
        let pending = state.request_tile(doc, key, state.ink.unsaved.names.clone());
        state.pending.insert(key, pending);
    }

    if let Some(image) = state.page_image(key) {
        ui.add(image.fit_to_exact_size(rect.size()));
    } else if state.failed.contains(&key) {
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
    draw_search_highlights(ui, &state.search, page, &geom);
    if let Some(words) = state.notes.outlined(page) {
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
