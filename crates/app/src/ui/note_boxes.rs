//! The comments and text boxes a page has, under the pointer: hover to read one or to see a box's
//! outline, click to edit, drag to move, drag a box's corner to set its width.

use eframe::egui::{self, CursorIcon, PointerButton, Pos2, Ui, Vec2};
use engine::{Mark, MarkKind, Rect};

use crate::annotations;
use crate::app::State;
use crate::library::Edit;

use super::layout::{screen_rect, PageGeom};
use super::note_editor::open_existing;
use super::overlays::page_menu;
use super::select::page_point;

/// How near a corner takes hold of it, and how big its square is drawn, in logical pixels.
const GRIP: f32 = 6.0;

/// A comment or text box being dragged.
pub struct Drag {
    page: u32,
    mark: Mark,
    hold: Hold,
}

/// What of it is held.
#[derive(Clone, Copy)]
enum Hold {
    /// All of it, taken at this page point.
    Body((f32, f32)),
    /// A corner, on the left or the right of the box as the page has it, taken at this `x`.
    Side {
        left: bool,
        from_x: f32,
        cursor: CursorIcon,
    },
}

/// `rect` carried as far as the pointer has gone from `from` to `to`, kept on the page.
fn moved(rect: Rect, from: (f32, f32), to: (f32, f32), page: (f32, f32)) -> Rect {
    let top_left = (rect.0 + to.0 - from.0, rect.3 + to.1 - from.1);
    annot::placed(top_left, (rect.2 - rect.0, rect.3 - rect.1), page)
}

/// The left edge and width of the box `rect` with its `left`-hand or right-hand side pulled `by`
/// points rightwards. The other side stays put.
fn resized(rect: Rect, left: bool, by: f32, page_width: f32) -> (f32, f32) {
    let has = rect.2 - rect.0;
    let (wanted, room) = if left {
        (has - by, rect.2)
    } else {
        (has + by, page_width - rect.0)
    };
    let width = annot::box_width(wanted.min(room), page_width);
    (if left { rect.2 - width } else { rect.0 }, width)
}

/// The corner of `shown` that `pos` takes hold of. The middle half is left for moving, however
/// small the box.
fn corner_at(shown: egui::Rect, pos: Pos2) -> Option<Pos2> {
    if shown.shrink2(shown.size() / 4.0).contains(pos) {
        return None;
    }
    let near = |c: &Pos2| (pos.x - c.x).abs() <= GRIP && (pos.y - c.y).abs() <= GRIP;
    corners(shown).into_iter().find(near)
}

fn corners(rect: egui::Rect) -> [Pos2; 4] {
    [
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
    ]
}

/// The cursor that points along the diagonal through `corner`.
fn resize_cursor(shown: egui::Rect, corner: Pos2) -> CursorIcon {
    let out = corner - shown.center();
    if out.x * out.y > 0.0 {
        CursorIcon::ResizeNwSe
    } else {
        CursorIcon::ResizeNeSw
    }
}

/// A box's outline, with a square at each corner if its width can be set.
fn outline(ui: &Ui, shown: egui::Rect, sizable: bool) {
    let color = ui.visuals().selection.stroke.color;
    ui.painter().rect_stroke(shown, 0.0, (1.0, color));
    if sizable {
        for corner in corners(shown) {
            let square = egui::Rect::from_center_size(corner, Vec2::splat(GRIP));
            ui.painter().rect_filled(square, 0.0, color);
        }
    }
}

/// Makes the page's comments and text boxes respond.
pub(super) fn on_page(ui: &Ui, state: &mut State, page: u32, geom: &PageGeom) {
    let Some(marks) = state.marks.get(&page) else {
        return;
    };
    // Cloned so the menu can change `state`; a page has few of these.
    let notes: Vec<Mark> = marks
        .iter()
        .filter(|mark| mark.kind != MarkKind::Highlight)
        .cloned()
        .collect();
    for mark in notes {
        let Some(&rect) = mark.rects.first() else {
            continue;
        };
        let shown = screen_rect(geom, rect);
        let text_box = mark.kind == MarkKind::TextBox;
        // Only Skolia's own can be lettered again in another width.
        let sizable = text_box && mark.ours && !annotations::busy(state);
        let (press, pointer) = ui.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos()));
        // Outside the box only a corner's square is its own, and only while the pointer is on
        // it: the text around it stays selectable.
        let grip = press
            .or(pointer)
            .filter(|_| sizable)
            .and_then(|pos| corner_at(shown, pos));
        let reach = grip.map_or(shown, |corner| {
            shown.union(egui::Rect::from_center_size(
                corner,
                Vec2::splat(2.0 * GRIP),
            ))
        });
        let id = ui.id().with(("note", page, mark.index));
        let mut response = ui.interact(reach, id, egui::Sense::click_and_drag());
        let corner = response
            .hover_pos()
            .filter(|_| sizable)
            .and_then(|pos| corner_at(shown, pos));
        response = response.on_hover_cursor(match corner {
            Some(corner) => resize_cursor(shown, corner),
            None => CursorIcon::PointingHand,
        });
        let quiet = state.drag.is_none() && state.editor.is_none();
        if mark.kind == MarkKind::Comment && !mark.text.is_empty() && quiet {
            response = response.on_hover_text(&mark.text);
        }
        page_menu(&response, state, page, geom);

        if response.clicked() {
            if let Some(screen) = response.interact_pointer_pos() {
                open_existing(state, page, geom.size, mark.clone(), screen);
            }
        }
        if response.drag_started_by(PointerButton::Primary) && !annotations::busy(state) {
            state.drag = press.map(|press| {
                let from = page_point(geom, press);
                let hold = match corner_at(shown, press).filter(|_| sizable) {
                    Some(corner) => Hold::Side {
                        left: from.0 < (rect.0 + rect.2) / 2.0,
                        from_x: from.0,
                        cursor: resize_cursor(shown, corner),
                    },
                    None => Hold::Body(from),
                };
                Drag {
                    page,
                    mark: mark.clone(),
                    hold,
                }
            });
        }
        let held = state.drag.as_ref();
        let Some(drag) = held.filter(|d| d.page == page && d.mark == mark) else {
            if text_box && state.drag.is_none() && response.hovered() {
                outline(ui, shown, sizable);
            }
            continue;
        };
        let Some(pointer) = pointer else { continue };
        let pointer = page_point(geom, pointer);
        let dropped = response.drag_stopped();
        match drag.hold {
            Hold::Body(from) => {
                let to = moved(rect, from, pointer, geom.size);
                if !dropped {
                    outline(ui, screen_rect(geom, to), false);
                } else if (to.0 - rect.0).abs() + (to.1 - rect.1).abs() > 1.0 {
                    // A shaky click is not a move.
                    annotations::move_to(state, page, mark, to);
                }
            }
            Hold::Side {
                left,
                from_x,
                cursor,
            } => {
                let by = pointer.0 - from_x;
                let (x, width) = resized(rect, left, by, geom.size.0);
                if !dropped {
                    ui.ctx().set_cursor_icon(cursor);
                    let to = screen_rect(geom, (x, rect.1, x + width, rect.3));
                    outline(ui, to, true);
                } else if by.abs() > 1.0 && (width - (rect.2 - rect.0)).abs() > 1.0 {
                    // Both: a drag straight down must not widen a box narrower than the minimum.
                    let edit = Edit::Letter {
                        page_index: page,
                        at: (x, rect.3),
                        page_size: geom.size,
                        text: mark.text.clone(),
                        width: Some(width),
                        replacing: Some(mark),
                    };
                    annotations::change_page(state, edit);
                }
            }
        }
        if dropped {
            state.drag = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    #[test]
    fn a_dragged_box_keeps_its_size_and_stays_on_the_page() {
        let rect = (10.0, 20.0, 30.0, 40.0);
        let page = (200.0, 260.0);
        assert_eq!(
            moved(rect, (15.0, 25.0), (25.0, 55.0), page),
            (20.0, 50.0, 40.0, 70.0)
        );
        assert_eq!(
            moved(rect, (15.0, 25.0), (999.0, -999.0), page),
            (180.0, 0.0, 200.0, 20.0)
        );
    }

    #[test]
    fn a_pulled_side_sets_the_width_and_the_other_side_stays() {
        let rect = (50.0, 20.0, 150.0, 40.0);
        assert_eq!(resized(rect, false, -30.0, 200.0), (50.0, 70.0));
        assert_eq!(resized(rect, true, 40.0, 200.0), (90.0, 60.0));
        // As far as the page goes, and no narrower than a box can be.
        assert_eq!(resized(rect, false, 999.0, 200.0), (50.0, 150.0));
        assert_eq!(resized(rect, true, -999.0, 200.0), (0.0, 150.0));
        let narrowest = annot::box_width(0.0, 200.0);
        assert_eq!(resized(rect, false, -999.0, 200.0), (50.0, narrowest));
        assert_eq!(
            resized(rect, true, 999.0, 200.0),
            (150.0 - narrowest, narrowest)
        );
    }

    #[test]
    fn corners_resize_and_the_middle_moves_however_small_the_box() {
        let shown = egui::Rect::from_min_size(pos2(100.0, 100.0), vec2(80.0, 20.0));
        for corner in corners(shown) {
            assert_eq!(corner_at(shown, corner + vec2(3.0, -3.0)), Some(corner));
        }
        assert_eq!(corner_at(shown, shown.center()), None);
        assert_eq!(corner_at(shown, pos2(140.0, 100.0)), None);
        let tiny = egui::Rect::from_min_size(pos2(100.0, 100.0), vec2(8.0, 8.0));
        assert_eq!(corner_at(tiny, tiny.center()), None);
        assert_eq!(
            resize_cursor(shown, shown.left_top()),
            CursorIcon::ResizeNwSe
        );
        assert_eq!(
            resize_cursor(shown, shown.right_top()),
            CursorIcon::ResizeNeSw
        );
    }
}
