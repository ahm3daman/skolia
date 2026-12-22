//! The main pane: a continuously scrolling page list. Only pages within the visible viewport
//! plus one screen ahead are rendered (performance.md); everything else is just blank space
//! reserved by its known PDF-point size, so scrolling a 500-page document stays cheap.
//!
//! All pages share one scale (F1.3's zoom), computed from a reference page (the first one) and
//! applied uniformly; a page narrower than that reference is centered rather than stretched.

use std::collections::HashSet;
use std::sync::mpsc::TryRecvError;

use eframe::egui::{self, Context, Key, Modifiers, Ui, Vec2};
use engine::MarkKind;

use crate::app::{State, ZoomMode};

use super::layout::bucketed_render_width;
use super::layout::{
    anchor_at, anchored_offset, centred_x, compute_layout, jump_to_hit_offset, resized_offset,
    zoomed_by, zoomed_in, zoomed_out, PageGeom, ACTUAL_SIZE_SCALE,
};
use super::overlays::{
    draw_search_highlights, handle_links, page_menu, page_mode_action, show_back_button,
    show_save_error,
};
use super::{note_boxes, note_editor, select, selection_bar};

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

    // Wrapped, so a narrow window keeps every button in reach.
    let toolbar_zoom = ui
        .horizontal_wrapped(|ui| {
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
                    for mode in theme::PageMode::ALL {
                        let label = page_mode_action(mode).label();
                        ui.selectable_value(&mut state.page_mode, mode, label);
                    }
                });
            ui.separator();
            // Pressed, the next click on a page places one.
            for (kind, action) in [
                (MarkKind::Comment, keymap::ActionId::Comment),
                (MarkKind::TextBox, keymap::ActionId::AddTextBox),
            ] {
                let armed = state.tool == Some(kind);
                if ui.selectable_label(armed, action.label()).clicked() {
                    state.tool = (!armed).then_some(kind);
                }
            }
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
            selected_lines.extend(shown.inner);
        }
    });

    state.scroll_offset = output.state.offset;
    state.view_height = output.inner_rect.height();
    show_back_button(ctx, state, &layout, output.inner_rect);
    let content = Vec2::new(layout.content_width, layout.total_height);
    select::follow_drag(ctx, state, output.inner_rect, content);
    selection_bar::show(ui, state, doc, &selected_lines, output.inner_rect);
    // A drag let go of where its page no longer is: nothing moves.
    if !ctx.input(|i| i.pointer.primary_down()) {
        state.drag = None;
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
) -> Vec<egui::Rect> {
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

    // Before the links, so they stay on top.
    let sense = egui::Sense::click_and_drag();
    let background = ui.interact(rect, ui.id().with(("page", page)), sense);
    page_menu(&background, state, page, &geom);
    draw_search_highlights(ui, &state.search, page, &geom);
    handle_links(ui, state, page, &geom);
    note_boxes::on_page(ui, state, page, &geom);
    if let Some(kind) = state.tool {
        if background.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let clicked = background
            .interact_pointer_pos()
            .filter(|_| background.clicked());
        if let Some(at) = clicked {
            state.tool = None;
            let point = select::page_point(&geom, at);
            note_editor::open_new(state, kind, page, geom.size, point, at);
        }
    }
    // After the links, so the + handle stays on top of them.
    select::on_page(ui, state, page, &geom, &background)
}
