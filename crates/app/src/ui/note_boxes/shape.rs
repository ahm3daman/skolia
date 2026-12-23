//! A text box's rectangle: where a drag takes it, where its corners are, and how it is outlined.

use eframe::egui::{self, CursorIcon, Pos2, Ui, Vec2};
use engine::Rect;

/// How near a corner takes hold of it, and how big its square is drawn, in logical pixels.
pub(super) const GRIP: f32 = 6.0;
/// Points: the height of a box of one line, so pulling one flat changes nothing.
const LEAST_HEIGHT: f32 = 17.4;

/// `rect` carried as far as the pointer has gone from `from` to `to`, kept on the page.
pub(super) fn moved(rect: Rect, from: (f32, f32), to: (f32, f32), page: (f32, f32)) -> Rect {
    let top_left = (rect.0 + to.0 - from.0, rect.3 + to.1 - from.1);
    annot::placed(top_left, (rect.2 - rect.0, rect.3 - rect.1), page)
}

/// The box `rect` with the corner on its `left` or right, `top` or bottom sides pulled `by`
/// points. The opposite corner stays put.
pub(super) fn resized(
    rect: Rect,
    (left, top): (bool, bool),
    by: (f32, f32),
    page: (f32, f32),
) -> Rect {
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
pub(super) fn spanned(a: (f32, f32), b: (f32, f32)) -> Rect {
    (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))
}

/// The corner of `shown` that `pos` takes hold of. The middle half is left for moving, however
/// small the box.
pub(super) fn corner_at(shown: egui::Rect, pos: Pos2) -> Option<Pos2> {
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
pub(super) fn resize_cursor(shown: egui::Rect, corner: Pos2) -> CursorIcon {
    let out = corner - shown.center();
    if out.x * out.y > 0.0 {
        CursorIcon::ResizeNwSe
    } else {
        CursorIcon::ResizeNeSw
    }
}

/// A box's outline, with a square at each corner if it can be resized.
pub(super) fn outline(ui: &Ui, shown: egui::Rect, sizable: bool) {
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
pub(in crate::ui) fn preview(ui: &Ui, shown: egui::Rect) {
    let look = ui.visuals().selection;
    let fill = look.bg_fill.gamma_multiply(0.3);
    ui.painter()
        .rect(shown, 0.0, fill, (1.0, look.stroke.color));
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
