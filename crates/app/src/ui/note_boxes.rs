//! The comments and text boxes of a page, under the pointer: hover words or a sticky note to read
//! its comment, click to edit, and for a text box hover to see its outline, drag to move it, drag a
//! corner to resize it, and drag across the page with the text box tool to draw a new one. The area
//! highlight tool draws its rectangle the same way.

use eframe::egui::{self, CursorIcon, PointerButton, Pos2, Ui, Vec2};
use engine::{Mark, MarkKind, Rect};

use crate::annotations;
use crate::app::State;
use crate::library::Edit;

use super::layout::{screen_rect, PageGeom};
use super::note_editor::{on_words, open_existing, open_new};
use super::overlays::page_menu;
use super::select::{last_seen, page_point};

/// How near a corner takes hold of it, and how big its square is drawn, in logical pixels.
const GRIP: f32 = 6.0;
/// A new box dragged out no wider and no taller than this, in logical pixels, was a click.
const CLICK: f32 = 8.0;
/// Points: the height of a box of one line, so pulling one flat changes nothing.
const LEAST_HEIGHT: f32 = 17.4;
/// An area highlight thinner than this either way, in logical pixels, was not meant.
const THINNEST: f32 = 4.0;
/// What the text box tool says on a page turned in the view.
const TURNED: &str = "Turn the page back to add a text box.";

/// A text box being dragged, or a new one being drawn.
pub struct Drag {
    page: u32,
    /// The one held; `None` for a new one.
    mark: Option<Mark>,
    hold: Hold,
}

/// What of it is held.
#[derive(Clone, Copy)]
enum Hold {
    /// All of it, or a new box's first corner: the page point it was taken at.
    Body((f32, f32)),
    /// A corner, named by the sides it joins as the page has them.
    Corner {
        left: bool,
        top: bool,
        from: (f32, f32),
        cursor: CursorIcon,
    },
}

/// `rect` carried as far as the pointer has gone from `from` to `to`, kept on the page.
fn moved(rect: Rect, from: (f32, f32), to: (f32, f32), page: (f32, f32)) -> Rect {
    let top_left = (rect.0 + to.0 - from.0, rect.3 + to.1 - from.1);
    annot::placed(top_left, (rect.2 - rect.0, rect.3 - rect.1), page)
}

/// The box `rect` with the corner on its `left` or right, `top` or bottom sides pulled `by`
/// points. The opposite corner stays put.
fn resized(rect: Rect, (left, top): (bool, bool), by: (f32, f32), page: (f32, f32)) -> Rect {
    // A side goes only as far as the page does.
    let (wider, room_x) = if left {
        (-by.0, rect.2)
    } else {
        (by.0, page.0 - rect.0)
    };
    let (taller, room_y) = if top {
        (by.1, page.1 - rect.1)
    } else {
        (-by.1, rect.3)
    };
    let width = annot::box_width((rect.2 - rect.0 + wider).min(room_x), page.0);
    let height = (rect.3 - rect.1 + taller).min(room_y).max(LEAST_HEIGHT);
    let x = if left { rect.2 - width } else { rect.0 };
    let y = if top { rect.1 } else { rect.3 - height };
    (x, y, x + width, y + height)
}

/// The rectangle between two page points, whichever way it was drawn.
fn spanned(a: (f32, f32), b: (f32, f32)) -> Rect {
    (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))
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

/// A box's outline, with a square at each corner if it can be resized.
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

/// The see-through rectangle of a box being drawn, moved or resized.
pub(super) fn preview(ui: &Ui, shown: egui::Rect) {
    let look = ui.visuals().selection;
    let fill = look.bg_fill.gamma_multiply(0.3);
    ui.painter()
        .rect(shown, 0.0, fill, (1.0, look.stroke.color));
}

/// What an armed tool does on a page: a drag draws the rectangle of a text box or an area
/// highlight, and a click places a text box.
pub(super) fn place(
    ui: &Ui,
    state: &mut State,
    page: u32,
    geom: &PageGeom,
    background: &egui::Response,
) {
    // The rectangle drawn stays while its words are typed, and so do the words of a comment.
    if let Some(editor) = &state.doc.editor {
        if let Some(rect) = editor.drawn(page) {
            preview(ui, screen_rect(geom, rect));
        }
        for rect in editor.tinted(page) {
            let fill = ui.visuals().selection.bg_fill.gamma_multiply(0.25);
            ui.painter().rect_filled(screen_rect(geom, rect), 0.0, fill);
        }
    }
    // A click or drag on a page drops a rectangle still waiting for its colour.
    if background.clicked() || background.drag_started_by(PointerButton::Primary) {
        state.view.area = None;
    }
    let Some(tool) = state.tool else {
        return;
    };
    let text_box = tool == MarkKind::TextBox;
    if background.hovered() || background.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    let clicked = background
        .interact_pointer_pos()
        .filter(|_| text_box && background.clicked());
    let started = clicked.is_some() || background.drag_started_by(PointerButton::Primary);
    // shortcut: a new box is lettered along the page, so none is made on a page turned in the
    // view; upright ones need the file to remember each box's direction.
    if text_box && !geom.turns.is_multiple_of(4) {
        if started {
            annotations::say(state, TURNED.into());
        }
        // Put down only once the press is over, or the rest of the drag would select text.
        if clicked.is_some() || background.drag_stopped_by(PointerButton::Primary) {
            state.tool = None;
        }
        return;
    }
    if text_box && started {
        annotations::unsay(state, TURNED);
    }
    if let Some(at) = clicked {
        state.tool = None;
        let point = page_point(geom, at);
        open_new(state, page, geom.size, point, None, at);
        return;
    }
    if background.drag_started_by(PointerButton::Primary) {
        // The number keys must not mean two things at once.
        if !text_box {
            state.view.selection = None;
        }
        let press = ui.input(|i| i.pointer.press_origin());
        state.view.drag = press.map(|press| Drag {
            page,
            mark: None,
            hold: Hold::Body(page_point(geom, press)),
        });
    }
    let from = match &state.view.drag {
        Some(Drag {
            page: on,
            mark: None,
            hold: Hold::Body(from),
        }) if *on == page => *from,
        _ => return,
    };
    let Some(pointer) = last_seen(ui.ctx()) else {
        return;
    };
    let pointer = geom.rect.clamp(pointer);
    let rect = spanned(from, page_point(geom, pointer));
    let shown = screen_rect(geom, rect);
    preview(ui, shown);
    if !background.drag_stopped() {
        return;
    }
    state.view.drag = None;
    if text_box {
        state.tool = None;
        let meant = shown.width() > CLICK || shown.height() > CLICK;
        let size = meant.then_some((rect.2 - rect.0, rect.3 - rect.1));
        open_new(state, page, geom.size, (rect.0, rect.3), size, pointer);
    } else if shown.width().min(shown.height()) > THINNEST {
        // Too small a rectangle leaves the tool armed, to draw again.
        state.tool = None;
        state.view.area = Some((page, rect));
    }
}

/// The page's marks that `wanted` picks, cloned so a menu can change `state`; a page has few of
/// those that respond, unlike plain highlights.
fn picked(state: &State, page: u32, wanted: impl Fn(&Mark) -> bool) -> Vec<Mark> {
    let marks = state.doc.marks.get(&page).into_iter().flatten();
    marks.filter(|mark| wanted(mark)).cloned().collect()
}

/// Makes commented words respond, and keeps an open comment beside its words. Call before the
/// links, so that a link among those words stays clickable.
pub(super) fn on_comments(ui: &Ui, state: &mut State, page: u32, geom: &PageGeom) {
    if let Some(editor) = &mut state.doc.editor {
        editor.follow(ui.ctx(), ui.clip_rect(), page, geom);
    }
    let commented = |m: &Mark| m.kind == MarkKind::Highlight && !m.text.is_empty();
    let marks = picked(state, page, commented);
    // An armed tool places onto whatever is there, a brush or pen draws over it, and a
    // Shift-click extends the selection.
    let free = state.tool.is_none() && !state.ink.takes_pointer();
    let live = free && !ui.input(|i| i.modifiers.shift);
    on_words(ui, state, page, geom, &marks, live);
}

/// Makes the page's sticky notes and text boxes respond.
pub(super) fn on_page(ui: &Ui, state: &mut State, page: u32, geom: &PageGeom) {
    for mark in picked(state, page, |m| m.kind != MarkKind::Highlight) {
        let Some(&rect) = mark.rects.first() else {
            continue;
        };
        let shown = screen_rect(geom, rect);
        let text_box = mark.kind == MarkKind::TextBox;
        // Only Skolia's own can be lettered again in another size.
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
        // A sticky note stays where its writer put it.
        let sense = if text_box {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::click()
        };
        let mut response = ui.interact(reach, id, sense);
        let corner = response
            .hover_pos()
            .filter(|_| sizable)
            .and_then(|pos| corner_at(shown, pos));
        response = response.on_hover_cursor(match corner {
            Some(corner) => resize_cursor(shown, corner),
            None => CursorIcon::PointingHand,
        });
        let quiet = state.view.drag.is_none() && state.doc.editor.is_none();
        if !text_box && !mark.text.is_empty() && quiet {
            response = response.on_hover_text(&mark.text);
        }
        page_menu(&response, state, page, geom);

        if response.clicked() {
            if let Some(screen) = response.interact_pointer_pos() {
                open_existing(state, page, geom.size, mark.clone(), screen);
            }
        }
        if response.drag_started_by(PointerButton::Primary) && !annotations::busy(state) {
            state.view.drag = press.map(|press| {
                let from = page_point(geom, press);
                let hold = match corner_at(shown, press).filter(|_| sizable) {
                    Some(corner) => Hold::Corner {
                        left: from.0 < (rect.0 + rect.2) / 2.0,
                        top: from.1 > (rect.1 + rect.3) / 2.0,
                        from,
                        cursor: resize_cursor(shown, corner),
                    },
                    None => Hold::Body(from),
                };
                Drag {
                    page,
                    mark: Some(mark.clone()),
                    hold,
                }
            });
        }
        let held = state.view.drag.as_ref();
        let Some(drag) = held.filter(|d| d.page == page && d.mark.as_ref() == Some(&mark)) else {
            if text_box && state.view.drag.is_none() && response.hovered() {
                outline(ui, shown, sizable);
            }
            continue;
        };
        let Some(pointer) = last_seen(ui.ctx()) else {
            continue;
        };
        let pointer = page_point(geom, pointer);
        let dropped = response.drag_stopped();
        match drag.hold {
            Hold::Body(from) => {
                let to = moved(rect, from, pointer, geom.size);
                if !dropped {
                    preview(ui, screen_rect(geom, to));
                } else if (to.0 - rect.0).abs() + (to.1 - rect.1).abs() > 1.0 {
                    // A shaky click is not a move.
                    annotations::move_to(state, page, mark, to);
                }
            }
            Hold::Corner {
                left,
                top,
                from,
                cursor,
            } => {
                let by = (pointer.0 - from.0, pointer.1 - from.1);
                let to = resized(rect, (left, top), by, geom.size);
                let (width, height) = (to.2 - to.0, to.3 - to.1);
                // A long press that goes nowhere is a drag to egui.
                let changed = (by.0.abs() > 1.0 || by.1.abs() > 1.0)
                    && ((width - (rect.2 - rect.0)).abs() > 1.0
                        || (height - (rect.3 - rect.1)).abs() > 1.0);
                if !dropped {
                    ui.ctx().set_cursor_icon(cursor);
                    preview(ui, screen_rect(geom, to));
                } else if changed {
                    let edit = Edit::Letter {
                        page_index: page,
                        at: (to.0, to.3),
                        page_size: geom.size,
                        text: mark.text.clone(),
                        size: Some((width, height)),
                        keep_bottom: top,
                        replacing: Some(mark),
                    };
                    annotations::change_page(state, edit);
                }
            }
        }
        if dropped {
            state.view.drag = None;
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
    fn a_pulled_corner_sets_both_sides_and_the_opposite_one_stays() {
        let rect = (50.0, 100.0, 150.0, 140.0);
        let page = (200.0, 260.0);
        let pulled = |sides, by| resized(rect, sides, by, page);
        // Left and right, top and bottom; page `y` goes up.
        assert_eq!(
            pulled((false, false), (-30.0, -20.0)),
            (50.0, 80.0, 120.0, 140.0)
        );
        assert_eq!(
            pulled((true, false), (40.0, 10.0)),
            (90.0, 110.0, 150.0, 140.0)
        );
        assert_eq!(
            pulled((false, true), (10.0, 30.0)),
            (50.0, 100.0, 160.0, 170.0)
        );
        assert_eq!(
            pulled((true, true), (-10.0, -5.0)),
            (40.0, 100.0, 150.0, 135.0)
        );
        // As far as the page goes, and no smaller than a box can be.
        assert_eq!(
            pulled((false, false), (999.0, -999.0)),
            (50.0, 0.0, 200.0, 140.0)
        );
        assert_eq!(
            pulled((true, true), (-999.0, 999.0)),
            (0.0, 100.0, 150.0, 260.0)
        );
        let least = annot::box_width(0.0, page.0);
        assert_eq!(
            pulled((false, false), (-999.0, 999.0)),
            (50.0, 140.0 - LEAST_HEIGHT, 50.0 + least, 140.0)
        );
    }

    #[test]
    fn a_box_can_be_drawn_in_any_direction() {
        let rect = (10.0, 20.0, 60.0, 90.0);
        assert_eq!(spanned((10.0, 90.0), (60.0, 20.0)), rect);
        assert_eq!(spanned((60.0, 20.0), (10.0, 90.0)), rect);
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
