//! A rectangle dragged out for an area highlight, from its release until it has a colour.

use eframe::egui::{Context, CursorIcon, Id, Rect, Sense, Ui};
use engine::MarkKind;
use keymap::ActionId;

use crate::annotations;
use crate::app::State;
use crate::equation;

use super::brush_panel;
use super::layout::{screen_rect, PageGeom};
use super::note_boxes::preview;
use super::notebook_clips::{self, Dragged};
use super::palette;
use super::selection_bar::{float, number_key, position};

/// Paints the waiting rectangle if it is on `page`, and says where on screen that is.
pub(super) fn on_page(ui: &Ui, state: &State, page: u32, geom: &PageGeom) -> Option<Rect> {
    let (_, rect) = state.view.area.filter(|&(on, _)| on == page)?;
    let shown = screen_rect(geom, rect);
    preview(ui, shown);
    // The box can be carried into the notebook.
    let id = Id::new(("area_drag", state.view.id));
    let held = ui.interact(shown, id, Sense::drag());
    if held.drag_started() {
        let doc = state.doc.handle();
        held.dnd_set_drag_payload(Dragged::Area { doc, page, rect });
    }
    if held.hovered() || held.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }
    Some(shown)
}

/// Draws the swatches by the waiting rectangle, at `shown` on screen, and takes keys 1-9.
pub(super) fn show(ui: &mut Ui, state: &mut State, shown: Option<Rect>, view: Rect) {
    // A selection made meanwhile, as by a double click on commented words, takes its place.
    if state.view.selection.is_some() {
        state.view.area = None;
    }
    let covered = state.quick_open.is_some() || state.library_view.is_some();
    // Its keys and buttons are for the side in use.
    if covered || state.away {
        return;
    }
    let read = std::mem::take(&mut state.equations.asked);
    // Scrolled or jumped away from, the keys do nothing: nothing is written out of sight.
    let shown = shown.filter(|at| state.view.area.is_some() && view.intersects(*at));
    let Some(at) = shown else {
        if read {
            arm_for_equation(ui.ctx(), state);
        }
        return;
    };
    let keyed = if ui.ctx().wants_keyboard_input() {
        None
    } else {
        number_key(ui.ctx())
    };
    let place = |size| position(at, at, size, view);
    let colors = &mut state.palette;
    let (swatches, send, latex) = float(ui, Id::new("area_bar"), view.width(), place, |ui| {
        let swatches = palette::swatches(ui, colors);
        let send = ui.button(ActionId::SendToNotebook.label()).clicked();
        let latex = ActionId::EquationToLatex;
        let button = ui.button(latex.label());
        let latex = button.on_hover_text(latex.default_shortcut()).clicked();
        (swatches, send, latex)
    });
    if let Some((page, rect)) = state.view.area.filter(|_| read || latex) {
        equation::start(ui.ctx(), state, page, rect);
        return;
    }
    if let Some((page, rect)) = state.view.area.filter(|_| send) {
        notebook_clips::send(state, page, rect, None);
        return;
    }
    if swatches.changed {
        state.library.save_palette(state.palette.clone());
    }
    if let Some(slot) = swatches.used.or(keyed) {
        annotations::area_highlight(state, slot);
    }
}

/// The equation key with nothing boxed: takes up the tool to box one.
fn arm_for_equation(ctx: &Context, state: &mut State) {
    brush_panel::hold(state, None);
    state.tool = Some(MarkKind::Highlight);
    // Loading takes longer than drawing the box.
    state.equations.get_ready(ctx);
    let key = ActionId::EquationToLatex.default_shortcut();
    let said = format!("Drag a box round an equation, then press {key}");
    state.place_keys.say(ctx, said);
}
