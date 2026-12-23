//! Pictures of boxes on the document's pages, in the notebook: sent or dragged in, moved,
//! removed, and clicked to go back to where they are from.

use ::ink::NOTEBOOK;
use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Id, Pos2, Rect, Sense, Ui, Vec2};
use engine::DocHandle;
use keymap::ActionId;

use super::layout::{turn_rect, turned, PageGeom};
use super::note_boxes::preview;
use super::notebook::PAGE;
use crate::app::State;
use crate::clips::{below, fitted, Clip};
use crate::library::Cut;

/// What a drag over the notebook carries.
pub(super) enum Dragged {
    /// A box on a document page, in the engine's page points.
    Area {
        doc: Option<DocHandle>,
        page: u32,
        rect: (f32, f32, f32, f32),
    },
    /// A picture already there, and how far from its corner it is held, in notebook points.
    Picture { id: String, grab: Vec2 },
}

/// Puts a picture of `rect` on document page `page` into the notebook, centred at `to` (a
/// notebook page and a point on it) or, with none, under what is there.
pub(super) fn send(
    state: &mut State,
    page: u32,
    rect: (f32, f32, f32, f32),
    to: Option<(u32, Pos2)>,
) {
    if state.view.opening {
        return;
    }
    let Some((doc, sizes, _)) = state.doc.contents() else {
        return;
    };
    let (Some(&size), doc) = (sizes.get(page as usize), *doc) else {
        return;
    };
    if state.doc.kept().is_none() {
        crate::annotations::say(
            state,
            "Picture not kept: the file could not be read.".into(),
        );
        return;
    }
    let turns = state.turns(page);
    let shown = turn_rect(rect, size, turns);
    let size_there = fitted((shown.2 - shown.0, shown.3 - shown.1), PAGE);
    let (on, at) = match to {
        Some((on, middle)) => (on, held(middle - Vec2::from(size_there) / 2.0, size_there)),
        None => below(used(state), size_there, PAGE),
    };
    state.library.cut(Cut {
        doc,
        page_size: turned(size, turns),
        shown,
        turns,
        clip: Clip {
            id: ::ink::new_id(),
            page: on,
            at,
            size: size_there,
            source_page: page,
            source: rect,
            png: Vec::new(),
        },
    });
    state.view.area = None;
    state.commit_note();
    state.panel.open = true;
    state.panel.handwritten = true;
}

/// A corner kept where the whole of a picture `size` in size is on its page.
fn held(corner: Pos2, size: (f32, f32)) -> (f32, f32) {
    (
        corner.x.clamp(0.0, (PAGE.0 - size.0).max(0.0)),
        corner.y.clamp(0.0, (PAGE.1 - size.1).max(0.0)),
    )
}

/// The lowest point of each thing on the notebook's pages, as `(page, y from the top)`.
fn used(state: &State) -> impl Iterator<Item = (u32, f32)> + '_ {
    let strokes = state
        .doc
        .ink
        .pages
        .iter()
        .filter(|(&page, _)| page >= NOTEBOOK);
    let ink = strokes.flat_map(|(&page, drawn)| {
        // Ink's points count up from the page's foot.
        let samples = drawn.iter().flat_map(|d| d.stroke.samples.iter());
        samples.map(move |s| (page - NOTEBOOK, PAGE.1 - s.y))
    });
    let pictures = state.doc.notes.pictures.iter();
    ink.chain(pictures.map(|p| (p.clip.page, p.clip.at.1 + p.clip.size.1)))
}

/// Where a picture is shown on a notebook page.
fn place(clip: &Clip, geom: &PageGeom) -> Rect {
    let corner = geom.rect.min + vec2(clip.at.0, clip.at.1) * geom.scale;
    Rect::from_min_size(corner, vec2(clip.size.0, clip.size.1) * geom.scale)
}

/// Paints the pictures of notebook page `number`, under its ink.
pub(super) fn paint(ui: &Ui, state: &mut State, number: u32, geom: &PageGeom) {
    let mode = state.page_mode;
    let levels = mode.inverted_levels();
    let painter = ui.painter().with_clip_rect(geom.rect);
    let here = state.doc.notes.pictures.iter_mut();
    for picture in here.filter(|p| p.clip.page == number) {
        let dark = levels.is_some();
        if picture.texture.as_ref().is_none_or(|(was, _)| *was != dark) {
            let mut image = picture.image.clone();
            if let Some(levels) = levels {
                for pixel in &mut image.pixels {
                    let [r, g, b] = theme::inverted([pixel.r(), pixel.g(), pixel.b()], levels);
                    *pixel = Color32::from_rgb(r, g, b);
                }
            }
            let name = format!("clip {}", picture.clip.id);
            let texture = ui.ctx().load_texture(name, image, Default::default());
            picture.texture = Some((dark, texture));
        }
        if let Some((_, texture)) = &picture.texture {
            let [r, g, b] = if dark { [255; 3] } else { mode.tint() };
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let at = place(&picture.clip, geom);
            painter.image(texture.id(), at, uv, Color32::from_rgb(r, g, b));
        }
    }
}

/// The pictures' own pointer work and whatever is dropped on the page. Call after its ink, so
/// these are on top.
pub(super) fn interact(
    ui: &mut Ui,
    state: &mut State,
    number: u32,
    geom: &PageGeom,
    background: &egui::Response,
) {
    let pointer = ui.input(|i| i.pointer.latest_pos());
    let at_page = |at: Pos2| ((at - geom.rect.min) / geom.scale).to_pos2();
    let mut removed = None;
    let mut jump = None;
    let clips = state.doc.notes.pictures.iter().map(|p| &p.clip);
    for clip in clips.filter(|c| c.page == number) {
        let at = place(clip, geom);
        // While a brush is held or the pen is near, the pointer writes over pictures.
        if !state.ink.takes_pointer() {
            let id = Id::new(("picture", &clip.id));
            let body = ui.interact(at, id, Sense::click_and_drag());
            if let Some(from) = body.interact_pointer_pos().filter(|_| body.drag_started()) {
                body.dnd_set_drag_payload(Dragged::Picture {
                    id: clip.id.clone(),
                    grab: (from - at.min) / geom.scale,
                });
            }
            if body.hovered() || body.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
                let line = ui.visuals().selection.stroke;
                ui.painter().rect_stroke(at, 2.0, line);
            }
            body.context_menu(|ui| {
                if ui.button(ActionId::RemovePicture.label()).clicked() {
                    removed = Some(clip.id.clone());
                    ui.close_menu();
                }
            });
        }
        let badge = format!("p. {} \u{2197}", clip.source_page + 1);
        // Painted and sensed only: `ui.put` would move where the next page is laid out.
        let corner = Rect::from_min_size(at.right_top() - vec2(46.0, 0.0), vec2(46.0, 16.0));
        let look = if state.ink.takes_pointer() {
            ui.visuals().widgets.noninteractive
        } else {
            let id = Id::new(("source", &clip.id));
            let link = ui.interact(corner, id, Sense::click());
            let link = link.on_hover_text(ActionId::GoToSource.label());
            if link.clicked() {
                jump = Some((clip.source_page, Some(clip.source)));
            }
            *ui.style().interact(&link)
        };
        let font = egui::TextStyle::Small.resolve(ui.style());
        let painter = ui.painter();
        painter.rect_filled(corner, look.rounding, look.weak_bg_fill);
        let middle = egui::Align2::CENTER_CENTER;
        painter.text(corner.center(), middle, badge, font, look.text_color());
    }
    if let Some(jump) = jump {
        state.view.jump_to_note = Some(jump);
        ui.ctx().request_repaint();
    }
    if let Some(id) = removed {
        state.doc.notes.pictures.retain(|p| p.clip.id != id);
        if let Some(doc) = state.doc.kept() {
            state.library.delete_clip(doc, id);
        }
    }

    // Where the thing carried would land.
    let carried = egui::DragAndDrop::payload::<Dragged>(ui.ctx());
    if let (Some(_), Some(at)) = (&carried, pointer.filter(|&p| background.rect.contains(p))) {
        if ui.clip_rect().contains(at) {
            preview(ui, Rect::from_center_size(at, vec2(24.0, 24.0)));
        }
    }
    let Some(dropped) = background.dnd_release_payload::<Dragged>() else {
        return;
    };
    let Some(at) = pointer else {
        return;
    };
    match &*dropped {
        // F6 during the drag may have put another document's notebook under it.
        &Dragged::Area { doc, page, rect } if doc == state.doc.handle() => {
            send(state, page, rect, Some((number, at_page(at))));
        }
        Dragged::Area { .. } => {}
        Dragged::Picture { id, grab } => {
            let mut pictures = state.doc.notes.pictures.iter_mut();
            let Some(picture) = pictures.find(|p| p.clip.id == *id) else {
                return;
            };
            picture.clip.page = number;
            picture.clip.at = held(at_page(at) - *grab, picture.clip.size);
            let at = picture.clip.at;
            if let Some(doc) = state.doc.kept() {
                state.library.move_clip(doc, id.clone(), number, at);
            }
        }
    }
}
