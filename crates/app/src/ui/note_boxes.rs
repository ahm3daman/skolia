//! The comments and text boxes of a page, under the pointer: hover words or a sticky note to read
//! its comment, click to edit, and for a text box hover to see its outline, drag to move it, drag a
//! corner to resize it, and drag across the page with the text box tool to draw a new one. The area
//! highlight tool draws its rectangle the same way.

mod shape;

use eframe::egui::{self, CursorIcon, PointerButton, Ui, Vec2};
use engine::{Mark, MarkKind};

use crate::annotations;
use crate::app::State;
use crate::library::Edit;

use super::layout::{screen_rect, PageGeom};
use super::note_editor::{on_words, open_existing, open_new};
use super::overlays::page_menu;
use super::select::{last_seen, page_point};

pub(super) use shape::preview;
use shape::{corner_at, moved, outline, resize_cursor, resized, spanned, GRIP};

/// A new box dragged out no wider and no taller than this, in logical pixels, was a click.
const CLICK: f32 = 8.0;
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
    let here = state.view.id;
    if let Some(editor) = state.doc.editor.as_mut().filter(|e| e.view == here) {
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
