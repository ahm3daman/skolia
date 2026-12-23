//! The button that makes a scan searchable, and the row that says how far that has come.

use std::sync::atomic::Ordering;
use std::time::Duration;

use eframe::egui::{self, Ui};
use keymap::ActionId;

use crate::app::State;
use crate::searchable::{self, Searchable};

pub(super) fn button(ui: &mut Ui, state: &mut State) {
    let under_way = state.doc.searchable.as_ref().and_then(Searchable::work);
    let button = egui::Button::new(ActionId::MakeSearchable.label());
    let button = ui.add_enabled(under_way.is_none(), button);
    let tip = "Reads the pages that have no text and saves their words, unseen, into the PDF";
    if button.on_hover_text(tip).clicked() {
        searchable::start(state);
    }
}

/// A row for each open document that is being made searchable, or was, until dismissed.
pub(super) fn show(ui: &mut Ui, state: &mut State) {
    state.each_document(|state| row(ui, state));
}

fn row(ui: &mut Ui, state: &mut State) {
    let Some(searchable) = &state.doc.searchable else {
        return;
    };
    let (mut cancelled, mut dismissed) = (false, false);
    ui.horizontal_wrapped(|ui| match searchable {
        Searchable::Ended(said) => {
            ui.label(said);
            dismissed = ui.button(ActionId::DismissMessage.label()).clicked();
        }
        work => {
            let Some((doing, progress, pages)) = work.work() else {
                return;
            };
            let done = progress.done.load(Ordering::Relaxed) as usize;
            let opened = state.doc.opened.as_ref();
            let name = opened.map(|o| super::quick_open::file_name(&o.path));
            let name = name.unwrap_or_default();
            ui.label(if progress.cancelled() {
                format!("Cancelling {name}…")
            } else {
                format!("{doing} {name}: page {} of {pages}", (done + 1).min(pages))
            });
            let button = egui::Button::new(ActionId::CancelSearchable.label());
            cancelled = ui.add_enabled(!progress.cancelled(), button).clicked();
            // Nothing else wakes the window while the pages are read.
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    });
    if cancelled {
        searchable::cancel(state);
    }
    if dismissed {
        state.doc.searchable = None;
    }
}
