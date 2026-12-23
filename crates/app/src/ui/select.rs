//! Selecting a page's text with the pointer, and painting the selection and its + handle.

use eframe::egui::{self, Context, PointerButton, Pos2, Rect, Ui, Vec2};

use crate::app::State;
use crate::selection::{self, Selection, TextPos};

use super::layout::{screen_rect, turn_rect, turned, PageGeom, PAGE_GAP};

const HANDLE_RADIUS: f32 = 8.0;
/// A drag this close to an edge of the view, or past it, scrolls.
const SCROLL_EDGE: f32 = 16.0;
/// Points past which being further out scrolls no faster.
const SCROLL_REACH: f32 = 150.0;
/// Points scrolled a second for each point past the edge.
const SCROLL_RATE: f32 = 10.0;

/// Handles the pointer on one visible page, then paints that page's part of the selection and
/// returns the screen rects of its lines.
pub(super) fn on_page(
    ui: &Ui,
    state: &mut State,
    page: u32,
    geom: &PageGeom,
    background: &egui::Response,
) -> Vec<egui::Rect> {
    let (held, pointer, press, shift) = ui.input(|i| {
        (
            // Once another window has the keyboard, the button's release may never arrive.
            i.pointer.primary_down() && i.focused,
            i.pointer.latest_pos(),
            i.pointer.press_origin(),
            i.modifiers.shift,
        )
    });
    if !held {
        state.view.selecting = None;
    }
    let dragged_to = last_seen(ui.ctx());

    if state.tool.is_some() || state.ink.takes_pointer() {
        // The click places a comment or text box, or draws, instead.
    } else if background.drag_started_by(PointerButton::Primary) {
        let at = press.and_then(|p| char_at(state, page, geom, p));
        state.view.selection = selection::pressed(state.view.selection, at, shift);
        state.view.selecting = at.map(|_| Vec2::ZERO);
    } else if background.double_clicked() && !shift {
        // egui counts a double click by time alone, so a quick Shift-click must not be one.
        state.view.selection = pointer.and_then(|p| word_under(state, page, geom, p));
    } else if background.clicked() {
        let at = pointer.and_then(|p| char_at(state, page, geom, p));
        // A plain click only clears.
        state.view.selection =
            selection::pressed(state.view.selection, at.filter(|_| shift), shift);
    }

    // A drag can run onto other pages, so whichever page is level with the pointer takes it.
    if let (Some(grab), Some(pointer), Some(current)) =
        (state.view.selecting, dragged_to, state.view.selection)
    {
        // Past the view's edge the selection stops at what shows, and `follow_drag` scrolls on.
        let point = held_in(ui.clip_rect(), pointer + grab);
        if (geom.rect.top() - PAGE_GAP..geom.rect.bottom()).contains(&point.y) {
            if let Some(at) = char_at(state, page, geom, point) {
                state.view.selection = Some(Selection {
                    head: at,
                    ..current
                });
            }
        }
    }

    let mut lines = Vec::new();
    paint(ui, state, page, geom, &mut lines);
    lines
}

/// Scrolls on while a selection is dragged at or past an edge of `view`, over `content` points.
pub(super) fn follow_drag(ctx: &Context, state: &mut State, view: Rect, content: Vec2) {
    let dt = ctx.input(|i| i.stable_dt);
    let (Some(_), Some(pointer)) = (state.view.selecting, last_seen(ctx)) else {
        return;
    };
    let max = (content - view.size()).max(Vec2::ZERO);
    let to = (state.view.scroll_offset + edge_step(pointer, view, dt)).clamp(Vec2::ZERO, max);
    if to != state.view.scroll_offset {
        state.view.scroll_to = Some(to);
        ctx.request_repaint();
    }
}

/// Where the pointer is, or was last: Windows may report the mouse as gone once it is outside
/// the window, even with a button still held.
pub(super) fn last_seen(ctx: &Context) -> Option<Pos2> {
    let id = egui::Id::new("last_pointer");
    match ctx.input(|i| i.pointer.latest_pos()) {
        Some(pos) => {
            ctx.data_mut(|d| d.insert_temp(id, pos));
            Some(pos)
        }
        None => ctx.data(|d| d.get_temp(id)),
    }
}

/// `pos` brought within `area`. Unlike `Rect::clamp`, never panics on an area turned inside out,
/// as a tiny window leaves one.
fn held_in(area: Rect, pos: Pos2) -> Pos2 {
    pos.max(area.min).min(area.max)
}

/// How far a drag at `pointer` scrolls in `dt` seconds: not at all well inside `view`, and faster
/// the further past an edge it is.
fn edge_step(pointer: Pos2, view: Rect, dt: f32) -> Vec2 {
    let past = pointer - held_in(view.shrink(SCROLL_EDGE), pointer);
    // A long frame must not throw the view.
    past.clamp(Vec2::splat(-SCROLL_REACH), Vec2::splat(SCROLL_REACH)) * SCROLL_RATE * dt.min(0.05)
}

fn char_at(state: &State, page: u32, geom: &PageGeom, pos: Pos2) -> Option<TextPos> {
    let (x, y) = page_point(geom, pos);
    selection::hit(state.doc.text.get(&page)?, x, y).map(|index| (page, index))
}

/// The selection, if `pos` is on its part of `page`.
pub(super) fn selection_under(
    state: &State,
    page: u32,
    geom: &PageGeom,
    pos: Pos2,
) -> Option<Selection> {
    let current = state.view.selection?;
    let chars = state.doc.text.get(&page)?;
    let selected = &chars[current.range_on(page, chars.len())];
    let (x, y) = page_point(geom, pos);
    selection::line_rects(selected)
        .into_iter()
        .any(|(left, bottom, right, top)| {
            // Padded to close the gap between lines.
            let pad = (top - bottom) * 0.25;
            (left..=right).contains(&x) && (bottom - pad..=top + pad).contains(&y)
        })
        .then_some(current)
}

/// The word under `pos`, as a selection.
pub(super) fn word_under(
    state: &State,
    page: u32,
    geom: &PageGeom,
    pos: Pos2,
) -> Option<Selection> {
    let (page, index) = char_at(state, page, geom, pos)?;
    let (first, last) = state
        .doc
        .text
        .get(&page)
        .map_or((index, index), |chars| selection::word_at(chars, index));
    Some(Selection {
        anchor: (page, first),
        head: (page, last),
    })
}

/// The engine's page point under a screen position: the inverse of `screen_rect`.
pub(super) fn page_point(geom: &PageGeom, pos: Pos2) -> (f32, f32) {
    let local = (pos - geom.rect.min) / geom.scale;
    let shown = turned(geom.size, geom.turns);
    let (x, y) = (local.x, shown.1 - local.y);
    let (x, y, ..) = turn_rect((x, y, x, y), shown, (4 - geom.turns % 4) % 4);
    (x, y)
}

fn paint(ui: &Ui, state: &mut State, page: u32, geom: &PageGeom, lines: &mut Vec<egui::Rect>) {
    let Some(current) = state.view.selection else {
        return;
    };
    let Some(chars) = state.doc.text.get(&page) else {
        return;
    };
    let selected = &chars[current.range_on(page, chars.len())];
    let style = ui.visuals().selection;
    for rect in selection::line_rects(selected) {
        let rect = screen_rect(geom, rect);
        ui.painter()
            .rect_filled(rect, 0.0, style.bg_fill.gamma_multiply(0.4));
        lines.push(rect);
    }

    if current.end().0 != page {
        return;
    }
    let Some(last) = selected.iter().rev().find_map(|c| c.rect) else {
        return;
    };
    let last = screen_rect(geom, last);
    // Just off the corner, to hide as little of the text after the selection as it can.
    let centre = last.right_bottom() + Vec2::splat(HANDLE_RADIUS * 0.6);
    let area = egui::Rect::from_center_size(centre, Vec2::splat(HANDLE_RADIUS * 2.0));
    // A pen draws over it.
    let sense = if state.ink.takes_pointer() {
        egui::Sense::hover()
    } else {
        egui::Sense::drag()
    };
    let id = egui::Id::new(("selection_handle", state.view.id));
    let handle = ui
        .interact(area, id, sense)
        .on_hover_cursor(egui::CursorIcon::Grab);
    if handle.drag_started_by(PointerButton::Primary) {
        state.view.selection = Some(Selection {
            anchor: current.start(),
            head: current.end(),
        });
        // The handle hangs off the text, so the end aims as far from the pointer as the last
        // character was when grabbed.
        let grabbed = ui.input(|i| i.pointer.press_origin()).unwrap_or(centre);
        state.view.selecting = Some(last.center() - grabbed);
    }
    let arm = HANDLE_RADIUS * 0.6;
    let painter = ui.painter();
    painter.circle(
        centre,
        HANDLE_RADIUS,
        style.bg_fill,
        (1.0, style.stroke.color),
    );
    for half in [Vec2::new(arm, 0.0), Vec2::new(0.0, arm)] {
        painter.line_segment([centre - half, centre + half], (2.0, style.stroke.color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_position_maps_back_to_its_page_point_however_the_page_is_turned() {
        for turns in 0..4 {
            let geom = PageGeom {
                rect: egui::Rect::from_min_size(egui::pos2(30.0, 40.0), egui::vec2(1.0, 1.0)),
                size: (200.0, 260.0),
                turns,
                scale: 2.0,
            };
            let corner = screen_rect(&geom, (50.0, 70.0, 50.0, 70.0)).min;
            assert_eq!(page_point(&geom, corner), (50.0, 70.0), "{turns} turns");
        }
    }

    #[test]
    fn a_pointer_that_leaves_is_remembered_where_it_was() {
        let ctx = Context::default();
        let at = Pos2::new(30.0, 900.0);
        for event in [egui::Event::PointerMoved(at), egui::Event::PointerGone] {
            let input = egui::RawInput {
                events: vec![event],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| assert_eq!(last_seen(ctx), Some(at)));
        }
    }

    #[test]
    fn a_drag_scrolls_only_at_the_edges_and_faster_further_out() {
        let view = Rect::from_min_max(Pos2::new(0.0, 100.0), Pos2::new(800.0, 700.0));
        let step = |x, y| edge_step(Pos2::new(x, y), view, 0.01);
        assert_eq!(step(400.0, 400.0), Vec2::ZERO);
        // Just inside the bottom edge, then beyond it, then far beyond: no faster.
        assert!((step(400.0, 690.0) - Vec2::new(0.0, 0.6)).length() < 1e-4);
        assert!(step(400.0, 750.0).y > step(400.0, 700.0).y);
        assert_eq!(step(400.0, 2000.0), step(400.0, 3000.0));
        // Above the view, over the toolbar, goes back up; sideways works the same.
        assert!(step(400.0, 60.0).y < 0.0);
        assert!(step(820.0, 400.0).x > 0.0);
    }

    #[test]
    fn a_view_smaller_than_its_scroll_edges_does_not_panic() {
        let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(20.0, 10.0));
        assert!(edge_step(Pos2::new(50.0, 50.0), view, 0.01).y > 0.0);
    }
}
