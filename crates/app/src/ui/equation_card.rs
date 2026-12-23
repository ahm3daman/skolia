//! The card of an equation being read: what was in the box and, under it, what was read there
//! typeset, so that the two can be compared before the LaTeX is trusted.

use std::sync::atomic::Ordering;
use std::time::Duration;

use eframe::egui::{self, vec2, Align2, Context, TextureHandle, Ui, Vec2};
use keymap::ActionId;

use crate::app::State;
use crate::equation::{self, Outcome};
use crate::maths::Formula;

const WIDTH: f32 = 420.0;
/// The tallest either picture is shown.
const TALLEST: f32 = 180.0;
/// Room kept to the window's edges.
const MARGIN: f32 = 16.0;
/// The em of the typeset equation, in points.
const EM: f32 = 18.0;

/// Takes the key for reading an equation, before the library takes it for its own, which has the
/// same letter without Shift.
pub fn take_key(ctx: &Context, state: &mut State) {
    let keys = egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
    state.equations.asked = ctx.input_mut(|i| i.consume_key(keys, egui::Key::L));
}

/// Shows how far the equation asked for has come. Call after the pages.
pub fn show(ctx: &Context, state: &mut State) {
    state.equations.dismissed = None;
    equation::poll(ctx, state);
    let equations = &mut state.equations;
    let Some(shown) = &mut equations.shown else {
        return;
    };
    let mut close = false;
    let width = WIDTH.min(ctx.screen_rect().width() - 4.0 * MARGIN).max(1.0);
    let window = egui::Window::new("Equation")
        .anchor(Align2::RIGHT_BOTTOM, vec2(-MARGIN, -MARGIN))
        .collapsible(false)
        .resizable(false);
    window.show(ctx, |ui| {
        ui.set_width(width);
        if let Some((texture, size)) = &shown.picture {
            // A little larger than on the page, if there is room.
            picture(ui, texture, *size * 1.5);
        }
        match &mut shown.outcome {
            Outcome::Reading => {
                let done = shown.progress.done.load(Ordering::Relaxed);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(match done {
                        0 => "Reading…".to_owned(),
                        n => format!("Reading… {n} pieces so far"),
                    });
                    close = ui.button(ActionId::CancelEquation.label()).clicked();
                });
                // Nothing else wakes the window for the count.
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Outcome::Failed(why) => {
                ui.label(format!("Not read: {why}."));
                close = ui.button(ActionId::DismissMessage.label()).clicked();
            }
            Outcome::Read { latex, copied } => {
                ui.separator();
                let ppp = ctx.pixels_per_point();
                let color = ui.visuals().text_color();
                match equations.maths.get(ctx, latex, EM * ppp, color) {
                    Formula::Waiting => {
                        ui.spinner();
                    }
                    Formula::Ready { texture, size, .. } => picture(ui, texture, *size / ppp),
                    Formula::Bad(why) => {
                        let warn = ui.visuals().warn_fg_color;
                        ui.colored_label(warn, "This LaTeX could not be typeset: check it.");
                        ui.weak(why.as_str());
                    }
                }
                ui.separator();
                let area = egui::ScrollArea::vertical().max_height(80.0);
                area.show(ui, |ui| ui.monospace(latex.as_str()));
                ui.horizontal(|ui| {
                    ui.label(if *copied {
                        "Copied. Compare the two before you use it."
                    } else {
                        "Not copied, as you copied something else meanwhile."
                    });
                    if ui.button(ActionId::Copy.label()).clicked() {
                        ctx.copy_text(latex.clone());
                        *copied = true;
                    }
                    close = ui.button(ActionId::DismissMessage.label()).clicked();
                });
            }
        }
    });
    if close {
        equations.dismissed = equations.shown.take();
        ctx.request_repaint();
    }
}

/// Paints `texture` at `size`, or smaller if it does not fit.
fn picture(ui: &mut Ui, texture: &TextureHandle, size: Vec2) {
    let fit = (ui.available_width() / size.x.max(1.0)).min(TALLEST / size.y.max(1.0));
    ui.add(egui::Image::new((texture.id(), size * fit.min(1.0))));
}
