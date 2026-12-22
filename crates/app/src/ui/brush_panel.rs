//! The brush card floating at the right of the pages while a brush is held, and the brush keys.

use eframe::egui::{self, Align2, Color32, Context, Key, Modifiers, Rect, Ui, Vec2};
use ink::Kind;
use keymap::ActionId;

use crate::app::State;

/// Wide enough for the four brushes on one row.
const WIDTH: f32 = 212.0;

fn action(kind: Kind) -> ActionId {
    match kind {
        Kind::Pen => ActionId::BrushPen,
        Kind::Pencil => ActionId::BrushPencil,
        Kind::Marker => ActionId::BrushMarker,
        Kind::Eraser => ActionId::BrushEraser,
    }
}

/// Takes up `kind` or puts the brush down, dropping whatever else the pointer was about to do.
pub(super) fn hold(state: &mut State, kind: Option<Kind>) {
    state.ink.hold(kind);
    if kind.is_some() {
        state.tool = None;
        state.area = None;
        state.drag = None;
        state.selection = None;
        state.selecting = None;
    }
}

/// Takes the brush keys, unless something is being typed. A key again puts its brush down.
pub(super) fn keys(ctx: &Context, state: &mut State) {
    if ctx.wants_keyboard_input() {
        return;
    }
    // Shift first: an unshifted key also matches with Shift held.
    let pressed = [
        (Modifiers::SHIFT, Key::P, Kind::Pencil),
        (Modifiers::NONE, Key::P, Kind::Pen),
        (Modifiers::NONE, Key::M, Kind::Marker),
        (Modifiers::NONE, Key::E, Kind::Eraser),
    ]
    .into_iter()
    .find(|&(modifiers, key, _)| ctx.input_mut(|i| i.consume_key(modifiers, key)));
    if let Some((.., kind)) = pressed {
        hold(state, Some(kind).filter(|&k| state.ink.held != Some(k)));
    }
}

/// Paints the card at the top right of the page view `area`.
pub(super) fn show(ctx: &Context, state: &mut State, area: Rect) {
    let Some(kind) = state.ink.held else {
        return;
    };
    egui::Area::new(egui::Id::new("brush_panel"))
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(area.right_top() + egui::vec2(-16.0, 8.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.horizontal_wrapped(|ui| {
                    for other in Kind::ALL {
                        let action = action(other);
                        let button = ui
                            .selectable_label(other == kind, action.label())
                            .on_hover_text(action.default_shortcut());
                        if button.clicked() {
                            hold(state, Some(other));
                        }
                    }
                });
                settings(ui, state, kind);
                if kind == Kind::Eraser {
                    let key = ActionId::PenErase.default_shortcut();
                    ui.weak(format!(
                        "A pen button set to {key} erases while held, with any brush."
                    ));
                }
                ui.weak(NOT_SAVED);
            });
        });
}

// F3.3 saves it; until then this must be plain to see.
const NOT_SAVED: &str = "Ink is not saved yet.";

/// The same warning for ink drawn with the pen while no card shows, at the foot of `area`. It
/// takes no input, so the pen draws through it.
pub(super) fn unsaved(ctx: &Context, state: &State, area: Rect) {
    if state.ink.held.is_some() || state.ink.pages.values().all(Vec::is_empty) {
        return;
    }
    egui::Area::new(egui::Id::new("unsaved_ink"))
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(area.right_bottom() + egui::vec2(-16.0, -8.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| ui.weak(NOT_SAVED));
        });
}

/// The held brush's colour, size, opacity and pressure curve.
fn settings(ui: &mut Ui, state: &mut State, kind: Kind) {
    let brush = state.ink.brush_mut(kind);
    if kind != Kind::Eraser {
        let colors = if kind == Kind::Marker {
            &theme::MARKERS
        } else {
            &theme::INK
        };
        ui.horizontal(|ui| {
            for &rgb in colors {
                let [r, g, b] = rgb;
                let mut swatch = egui::Button::new("")
                    .fill(Color32::from_rgb(r, g, b))
                    .min_size(Vec2::splat(18.0));
                if brush.color == rgb {
                    let ring = ui.visuals().strong_text_color();
                    swatch = swatch.stroke(egui::Stroke::new(2.0_f32, ring));
                }
                if ui.add(swatch).clicked() {
                    brush.color = rgb;
                }
            }
            ui.color_edit_button_srgb(&mut brush.color);
        });
    }
    let sizes = match kind {
        Kind::Pen => 0.5..=8.0,
        Kind::Pencil => 0.5..=6.0,
        Kind::Marker => 4.0..=30.0,
        Kind::Eraser => 2.0..=40.0,
    };
    let size = egui::Slider::new(&mut brush.width, sizes).fixed_decimals(1);
    ui.add(size.text("size"));
    if kind != Kind::Eraser {
        let opacity = egui::Slider::new(&mut brush.opacity, 0.1..=1.0).fixed_decimals(2);
        ui.add(opacity.text("opacity"));
    }
    if kind.follows_pressure() {
        let curve = egui::Slider::new(&mut brush.curve, 0.3..=3.0)
            .logarithmic(true)
            .text("firmness");
        ui.add(curve)
            .on_hover_text("How hard to press for a thick line");
    }
}
