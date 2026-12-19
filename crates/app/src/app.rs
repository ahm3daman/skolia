//! App state and the eframe::App impl. Holds state; panes in `ui/` read it and paint.

use std::path::PathBuf;

use engine::{DocInfo, EngineError};

/// The file opened at startup, and whether it opened successfully.
pub struct State {
    pub opened: Option<(PathBuf, Result<DocInfo, EngineError>)>,
}

pub struct SkoliaApp {
    state: State,
}

impl SkoliaApp {
    pub fn new(opened: Option<(PathBuf, Result<DocInfo, EngineError>)>) -> Self {
        Self {
            state: State { opened },
        }
    }
}

impl eframe::App for SkoliaApp {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        eframe::egui::CentralPanel::default().show(ctx, |ui| {
            crate::ui::viewer::show(ui, &self.state);
        });
    }
}
