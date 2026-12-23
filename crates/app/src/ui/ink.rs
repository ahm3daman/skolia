//! Drawing on a page: takes the pen, and the mouse while a brush is held, and paints the ink.

use eframe::egui::{self, CursorIcon, Ui, Vec2};
use ink::{Brush, Kind, NOTEBOOK};
use theme::PageMode;

use super::ink_gpu::{self, Blend, Draw};
use super::layout::{screen_rect, PageGeom};
use super::select::page_point;
use crate::app::State;
use crate::ink_state::Mesh;

/// Call for each page shown, before anything that is painted over the ink.
pub(super) fn on_page(
    ui: &Ui,
    state: &mut State,
    page: u32,
    geom: &PageGeom,
    background: &egui::Response,
) {
    // Another file is about to take this one's place: ink drawn or rubbed off now would be lost.
    // Nor is the pen on the side not in use: it is taken there first, before any page is painted.
    if state.view.opening || state.away {
        paint(ui, state, page, geom);
        return;
    }
    // An armed tool takes the pen too, on the document's pages, which are where it works.
    let may_start = (state.tool.is_none() || page >= NOTEBOOK)
        && (background.is_pointer_button_down_on() || background.clicked());
    let (events, time, pointer) = ui.input(|i| (i.events.clone(), i.time, i.pointer.latest_pos()));
    // Not where the page is scrolled or zoomed out of sight, under the notebook.
    if pointer.is_some_and(|at| geom.rect.contains(at) && ui.clip_rect().contains(at)) {
        state.ink.erase_on(page);
    }
    let kind = state.ink.held.unwrap_or(state.ink.last);
    let sheet = &mut state.doc.ink;
    state
        .ink
        .feed(sheet, page, &events, may_start, time, |pos| {
            // A stroke is held to its page. An eraser is not: held to the edge, it would rub
            // out ink the pointer never touched.
            let pos = match kind {
                Kind::Eraser => pos,
                _ => geom.rect.clamp(pos),
            };
            page_point(geom, pos)
        });
    // Not from under the toolbar, a card or a window over the pages.
    let over = |at| ui.clip_rect().contains(at) && ui.ctx().layer_id_at(at) == Some(ui.layer_id());
    state
        .ink
        .rub(sheet, page, over, |pos| page_point(geom, pos));
    paint(ui, state, page, geom);
    let erasing = state.ink.pen.erasing.then_some(Kind::Eraser);
    let Some(kind) = erasing.or(state.ink.held) else {
        return;
    };
    if !(background.hovered() || background.dragged()) {
        return;
    }
    let pointer = ui.input(|i| i.pointer.latest_pos());
    match pointer.filter(|_| kind == Kind::Eraser) {
        Some(at) => {
            let radius = state.ink.brush(kind).width / 2.0 * geom.scale;
            let outline = egui::Stroke::new(1.0_f32, ui.visuals().strong_text_color());
            // Above the pages, or the next one would cover what overlaps it.
            let above = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("eraser"));
            let painter = ui.ctx().layer_painter(above);
            painter
                .with_clip_rect(ui.clip_rect())
                .circle_stroke(at, radius, outline);
            ui.ctx().set_cursor_icon(CursorIcon::None);
        }
        None => ui.ctx().set_cursor_icon(CursorIcon::Crosshair),
    }
}

fn paint(ui: &Ui, state: &State, page: u32, geom: &PageGeom) {
    let mode = state.page_mode;
    let draw = |brush: &Brush, mesh| {
        let (blend, color) = paint_of(brush, mode);
        Draw { mesh, color, blend }
    };
    let drawn = state.doc.ink.pages.get(&page).into_iter().flatten();
    let mut draws: Vec<Draw> = drawn
        .map(|d| draw(&d.stroke.brush, d.mesh.clone()))
        .collect();
    // The stroke being drawn is on the side in use, and shows on the other only if both show the
    // same document.
    let here = !state.away || state.shared();
    let live = state.ink.live.as_ref();
    let live = live.filter(|live| here && live.page == page);
    if let Some(stroke) = live.map(|live| &live.stroke) {
        if stroke.brush.kind != Kind::Eraser {
            let line = ink::centerline(&stroke.brush, &stroke.samples);
            draws.push(draw(&stroke.brush, Mesh::of(&line)));
        }
    }
    let screen = ui.ctx().screen_rect();
    let painter = ui.painter().with_clip_rect(geom.rect);
    ink_gpu::paint(&painter, screen, transform(geom, screen.size()), draws);
}

/// How a stroke of `brush` is blended on a page in `mode`, and its premultiplied colour.
fn paint_of(brush: &Brush, mode: PageMode) -> (Blend, [f32; 4]) {
    let opacity = brush.opacity;
    let premultiplied = |rgb: [f32; 3]| {
        let [r, g, b] = rgb.map(|c| c * opacity);
        [r, g, b, opacity]
    };
    let shade = |rgb: [u8; 3]| rgb.map(|c| f32::from(c) / 255.0);
    let color = shade(brush.color);
    match (brush.kind, mode.inverted_levels()) {
        (Kind::Marker, None) => (Blend::Multiply, premultiplied(color)),
        // Inverting `page * marker` gives a blend towards the text's grey by this much.
        (Kind::Marker, Some((_, text))) => {
            let [r, g, b] = color;
            let spread = r.max(g).max(b) + r.min(g).min(b);
            let toward = color.map(|c| (1.0 + c - spread).clamp(0.0, 1.0));
            (Blend::Dark(f32::from(text) / 255.0), premultiplied(toward))
        }
        (_, Some(levels)) => {
            let color = shade(theme::inverted(brush.color, levels));
            (Blend::Normal, premultiplied(color))
        }
        (_, None) => {
            let [r, g, b] = color;
            let [tr, tg, tb] = shade(mode.tint());
            (Blend::Normal, premultiplied([r * tr, g * tg, b * tb]))
        }
    }
}

/// The rows taking a page point to the clip space of a window `screen` in size.
fn transform(geom: &PageGeom, screen: Vec2) -> [[f32; 3]; 2] {
    // Measured over a long step, as the difference of two far-off positions is coarse.
    const STEP: f32 = 1024.0;
    let at = |x: f32, y: f32| screen_rect(geom, (x, y, x, y)).min;
    let origin = at(0.0, 0.0);
    let right = (at(STEP, 0.0) - origin) / STEP;
    let up = (at(0.0, STEP) - origin) / STEP;
    let (w, h) = (screen.x / 2.0, screen.y / 2.0);
    [
        [right.x / w, up.x / w, origin.x / w - 1.0],
        [-right.y / h, -up.y / h, 1.0 - origin.y / h],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2, Rect};

    #[test]
    fn a_page_point_lands_in_the_window_where_the_page_shows_it() {
        let screen = vec2(800.0, 600.0);
        for turns in 0..4 {
            let geom = PageGeom {
                rect: Rect::from_min_size(pos2(100.0, -900.0), vec2(600.0, 600.0)),
                size: (300.0, 300.0),
                turns,
                scale: 2.0,
            };
            let [x, y] = transform(&geom, screen);
            let point = (40.0, 70.0);
            let want = screen_rect(&geom, (point.0, point.1, point.0, point.1)).min;
            let apply = |row: [f32; 3]| row[0] * point.0 + row[1] * point.1 + row[2];
            let got = pos2(
                (apply(x) + 1.0) / 2.0 * screen.x,
                (1.0 - apply(y)) / 2.0 * screen.y,
            );
            assert!(got.distance(want) < 0.01, "{turns}: {got:?} {want:?}");
            // And the pen's own position comes back to the same point.
            let back = page_point(&geom, want);
            assert!((back.0 - point.0).abs() < 0.01 && (back.1 - point.1).abs() < 0.01);
        }
    }

    #[test]
    fn a_marker_multiplies_and_on_a_dark_page_stays_visible() {
        let marker = Brush::new(Kind::Marker, [255, 214, 10]);
        let (blend, color) = paint_of(&marker, PageMode::Paper);
        assert_eq!(blend, Blend::Multiply);
        assert!((color[0] - 0.6).abs() < 1e-6 && color[3] == 0.6);

        let (blend, color) = paint_of(&marker, PageMode::Dark);
        let Blend::Dark(text) = blend else {
            panic!("{blend:?}");
        };
        // White paper shows as grey 32; the marker tints it, and light text stays light.
        let over = |page: f32, c: usize| color[c] * text + page * (1.0 - color[c]);
        let paper = [0, 1, 2].map(|c| over(32.0 / 255.0, c));
        assert!(paper[0] > paper[2] + 0.2, "a yellow tint: {paper:?}");
        assert!((over(text, 2) - text).abs() < 1e-6);
    }

    #[test]
    fn pen_ink_follows_the_page_mode() {
        let pen = Brush::new(Kind::Pen, [0, 0, 0]);
        assert_eq!(paint_of(&pen, PageMode::Paper).1, [0.0, 0.0, 0.0, 1.0]);
        assert!(paint_of(&pen, PageMode::Dark).1[0] > 0.8, "light on dark");
    }
}
