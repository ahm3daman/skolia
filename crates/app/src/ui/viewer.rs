//! The main pane. Phase 1 scope: report what was opened; page rendering arrives in F1.2.

use eframe::egui::Ui;

use crate::app::State;

/// Paints the viewer pane for the current state.
pub fn show(ui: &mut Ui, state: &State) {
    ui.heading("Skolia");

    match &state.opened {
        Some((path, Ok(info))) => {
            ui.label(format!("{} — {} page(s)", path.display(), info.page_count));
        }
        Some((path, Err(e))) => {
            ui.label(format!("Could not open {}: {e}", path.display()));
        }
        None => {
            ui.label("No file open. Run with a PDF path, e.g. `app.exe file.pdf`.");
        }
    }
}
