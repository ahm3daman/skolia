//! The question asked once when another program has changed a file that had notes (ADR-0012).

use eframe::egui::{self, Align2};

use super::note_editor;
use crate::app::State;

const BRING: &str = "Bring them";
const LEAVE: &str = "Leave them";

/// Shows the question while it is unanswered.
pub fn show(ctx: &egui::Context, state: &mut State) {
    // Answering while another file opens would bring this one back.
    if state.doc.bring.is_none() || state.view.opening {
        return;
    }
    let mut answer = None;
    egui::Window::new("This file was changed by another program")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(
                "Bring along the notes, drawings, marks, turned pages, folder and tags it had before?",
            );
            ui.horizontal(|ui| {
                if ui.button(BRING).clicked() {
                    answer = Some(true);
                }
                if ui.button(LEAVE).clicked() {
                    answer = Some(false);
                }
            });
        });
    let Some(bring) = answer else {
        return;
    };
    // Bringing reads the file again, which would close the editor over what is typed in it.
    if bring && note_editor::hold(state) {
        return;
    }
    let (Some(key), Some(opened)) = (state.doc.key.clone(), &state.doc.opened) else {
        return;
    };
    let path = opened.path.clone();
    let from = state.doc.bring.take().filter(|_| bring);
    state.library.bring(key, path.clone(), from);
    // Read again, now that the database has them under this file.
    if bring {
        state.open_file(path);
    }
}
