//! Selecting a page's text with the pointer, and painting the selection and its + handle.

use eframe::egui::{self, PointerButton, Pos2, Ui, Vec2};

use crate::app::State;
use crate::selection::{self, Selection, TextPos};

use super::layout::{screen_rect, turn_rect, turned, PageGeom, PAGE_GAP};

const HANDLE_RADIUS: f32 = 8.0;

/// Handles the pointer on one visible page, then paints that page's part of the selection and
/// returns the screen rects of its lines.
pub(super) fn on_page(
    ui: &Ui,
    state: &mut State,
    page: u32,
    geom: &PageGeom,
    background: &egui::Response,
) -> Vec<egui::Rect> {
    let (down, pointer, press, shift) = ui.input(|i| {
        (
            i.pointer.primary_down(),
            i.pointer.latest_pos(),
            i.pointer.press_origin(),
            i.modifiers.shift,
        )
    });
    if !down {
        state.selecting = None;
    }

    if background.drag_started_by(PointerButton::Primary) {
        let at = press.and_then(|p| char_at(state, page, geom, p));
        state.selection = selection::pressed(state.selection, at, shift);
        state.selecting = at.map(|_| Vec2::ZERO);
    } else if background.double_clicked() && !shift {
        // egui counts a double click by time alone, so a quick Shift-click must not be one.
        let at = pointer.and_then(|p| char_at(state, page, geom, p));
        state.selection = at.map(|(page, index)| {
            let (first, last) = state
                .text
                .get(&page)
                .map_or((index, index), |chars| selection::word_at(chars, index));
            Selection {
                anchor: (page, first),
                head: (page, last),
            }
        });
    } else if background.clicked() {
        let at = pointer.and_then(|p| char_at(state, page, geom, p));
        // A plain click only clears.
        state.selection = selection::pressed(state.selection, at.filter(|_| shift), shift);
    }

    // A drag can run onto other pages, so whichever page is level with the pointer takes it.
    if let (Some(grab), Some(pointer), Some(current)) = (state.selecting, pointer, state.selection)
    {
        let point = pointer + grab;
        if (geom.rect.top() - PAGE_GAP..geom.rect.bottom()).contains(&point.y) {
            if let Some(at) = char_at(state, page, geom, point) {
                state.selection = Some(Selection {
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

fn char_at(state: &State, page: u32, geom: &PageGeom, pos: Pos2) -> Option<TextPos> {
    let (x, y) = page_point(geom, pos);
    selection::hit(state.text.get(&page)?, x, y).map(|index| (page, index))
}

/// The engine's page point under a screen position: the inverse of `screen_rect`.
fn page_point(geom: &PageGeom, pos: Pos2) -> (f32, f32) {
    let local = (pos - geom.rect.min) / geom.scale;
    let shown = turned(geom.size, geom.turns);
    let (x, y) = (local.x, shown.1 - local.y);
    let (x, y, ..) = turn_rect((x, y, x, y), shown, (4 - geom.turns % 4) % 4);
    (x, y)
}

fn paint(ui: &Ui, state: &mut State, page: u32, geom: &PageGeom, lines: &mut Vec<egui::Rect>) {
    let Some(current) = state.selection else {
        return;
    };
    let Some(chars) = state.text.get(&page) else {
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
    let handle = ui
        .interact(area, egui::Id::new("selection_handle"), egui::Sense::drag())
        .on_hover_cursor(egui::CursorIcon::Grab);
    if handle.drag_started_by(PointerButton::Primary) {
        state.selection = Some(Selection {
            anchor: current.start(),
            head: current.end(),
        });
        // The handle hangs off the text, so the end aims as far from the pointer as the last
        // character was when grabbed.
        let grabbed = ui.input(|i| i.pointer.press_origin()).unwrap_or(centre);
        state.selecting = Some(last.center() - grabbed);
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
}
