//! The document and the handwriting notebook as docked panes (ADR-0015): side by side with a
//! divider to drag, or two tabs of one. With the notebook closed there is no dock at all.

use eframe::egui::{self, Context, Id, Key, Modifiers, Ui, WidgetText};
use egui_dock::{AllowedSplits, DockArea, DockState, NodeIndex, Style, TabViewer};
use keymap::ActionId;

use super::{notebook, overlays::show_save_error, viewer};
use crate::app::State;

/// How wide the notebook opens, in points.
const OPENS_AT: f32 = 440.0;
/// The narrowest either pane can be dragged to.
const SLIM: f32 = 120.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Document,
    Notebook,
}

/// How the notebook's buttons ask to be laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrange {
    /// Half each.
    SideBySide,
    Tabs,
}

pub fn closed() -> DockState<Pane> {
    DockState::new(vec![Pane::Document])
}

/// The notebook at the right, the document keeping `left` of the width.
fn split(left: f32) -> DockState<Pane> {
    let mut dock = closed();
    dock.main_surface_mut()
        .split_right(NodeIndex::root(), left, vec![Pane::Notebook]);
    dock
}

fn arranged(how: Arrange) -> DockState<Pane> {
    match how {
        Arrange::SideBySide => split(0.5),
        Arrange::Tabs => {
            let mut dock = DockState::new(vec![Pane::Document, Pane::Notebook]);
            show_tab(&mut dock, Pane::Notebook);
            dock
        }
    }
}

fn show_tab(dock: &mut DockState<Pane>, pane: Pane) {
    if let Some(at) = dock.find_tab(&pane) {
        dock.set_active_tab(at);
    }
}

/// Puts the notebook in or takes it out, to match whether it is `wanted` in this window of
/// `width` points.
fn sync(dock: &mut DockState<Pane>, wanted: bool, width: f32) {
    let has = dock.find_tab(&Pane::Notebook).is_some();
    if wanted && !has {
        // Never more than half of a small window.
        *dock = split((1.0 - OPENS_AT / width.max(1.0)).clamp(0.5, 0.8));
    } else if !wanted && has {
        *dock = closed();
    }
}

/// Whether the two panes are tabs of one.
fn tabbed(dock: &DockState<Pane>) -> bool {
    match (
        dock.find_tab(&Pane::Document),
        dock.find_tab(&Pane::Notebook),
    ) {
        (Some((_, a, _)), Some((_, b, _))) => a == b,
        _ => false,
    }
}

/// Ctrl+Tab: the other tab of the two.
fn flip(dock: &mut DockState<Pane>) {
    if !tabbed(dock) {
        return;
    }
    let shown = dock.main_surface().root_node().and_then(|node| match node {
        egui_dock::Node::Leaf { tabs, active, .. } => tabs.get(active.0).copied(),
        _ => None,
    });
    let next = match shown {
        Some(Pane::Notebook) => Pane::Document,
        _ => Pane::Notebook,
    };
    show_tab(dock, next);
}

/// Stops egui also moving the keyboard focus on Ctrl+Tab, which would leave the brush keys dead.
/// Call before anything that can take focus.
pub fn keep_focus(ctx: &Context) {
    if !ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::Tab)) {
        return;
    }
    let nothing = Id::new("ctrl_tab");
    ctx.memory_mut(|memory| {
        let was = memory.focused();
        if let Some(id) = was {
            memory.surrender_focus(id);
        }
        // The first widget to ask takes the Tab, so ask with one that is not there. With Shift,
        // egui hands the focus to the last widget that asked before, so drop whichever has it.
        memory.interested_in_focus(nothing);
        if let Some(id) = memory.focused() {
            memory.surrender_focus(id);
        }
        if let Some(id) = was {
            memory.request_focus(id);
        }
    });
}

/// Paints the panes in what the side panels have left of the window.
pub fn show(ctx: &Context, dock: &mut DockState<Pane>, state: &mut State) {
    let open = state.doc.handle().is_some();
    // Asked from the notebook's own window, these bring it back.
    let panel = &mut state.panel;
    let arrange = panel.arrange.take();
    panel.windowed &= arrange.is_none();
    let wanted = open && panel.open && panel.handwritten && !panel.windowed;
    sync(dock, wanted, ctx.available_rect().width());
    if let Some(how) = arrange.filter(|_| wanted) {
        *dock = arranged(how);
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Tab)) {
        flip(dock);
    }
    // A jump to a place in the document brings it to the front.
    let view = &state.view;
    let asked = view.jump_to_page.is_some() || view.restore_page.is_some();
    if view.jump_to_note.is_some() || asked {
        show_tab(dock, Pane::Document);
    }
    egui::CentralPanel::default().show(ctx, |ui| {
        if dock.find_tab(&Pane::Notebook).is_none() {
            viewer::show(ui, ctx, state);
            return;
        }
        // As tabs, the notebook in front hides the document and the errors it would show.
        let hides_document = tabbed(dock);
        let mut style = Style::from_egui(ui.style());
        style.separator.extra = SLIM;
        style.separator.width = 4.0;
        DockArea::new(dock)
            .id(Id::new("panes"))
            .style(style)
            .show_add_buttons(false)
            .show_window_close_buttons(false)
            .tab_context_menus(false)
            .allowed_splits(AllowedSplits::LeftRightOnly)
            .show_inside(
                ui,
                &mut Panes {
                    state,
                    hides_document,
                },
            );
    });
}

struct Panes<'a> {
    state: &'a mut State,
    hides_document: bool,
}

impl TabViewer for Panes<'_> {
    type Tab = Pane;

    fn title(&mut self, pane: &mut Pane) -> WidgetText {
        match pane {
            Pane::Document => {
                let opened = self.state.doc.opened.as_ref();
                let name = opened.and_then(|o| o.path.file_name());
                name.map_or_else(String::new, |n| n.to_string_lossy().into_owned())
                    .into()
            }
            Pane::Notebook => ActionId::NotebookPane.label().into(),
        }
    }

    fn ui(&mut self, ui: &mut Ui, pane: &mut Pane) {
        match pane {
            Pane::Document => {
                let ctx = ui.ctx().clone();
                viewer::show(ui, &ctx, self.state);
            }
            Pane::Notebook => {
                if self.hides_document {
                    show_save_error(ui, self.state);
                }
                notebook::pane(ui, self.state);
            }
        }
    }

    fn closeable(&mut self, pane: &mut Pane) -> bool {
        *pane == Pane::Notebook
    }

    fn on_close(&mut self, _pane: &mut Pane) -> bool {
        self.state.panel.open = false;
        true
    }

    // Its windows would stay inside this one; a second monitor needs a real window.
    fn allowed_in_windows(&self, _pane: &mut Pane) -> bool {
        false
    }

    // Each pane scrolls itself.
    fn scroll_bars(&self, _pane: &Pane) -> [bool; 2] {
        [false, false]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notebook_comes_and_goes_and_flips_only_as_a_tab() {
        let mut dock = closed();
        sync(&mut dock, true, 1000.0);
        assert!(dock.find_tab(&Pane::Notebook).is_some() && !tabbed(&dock));
        flip(&mut dock);
        assert!(!tabbed(&dock));
        sync(&mut dock, false, 1000.0);
        assert!(dock.find_tab(&Pane::Notebook).is_none());

        let mut dock = arranged(Arrange::Tabs);
        assert!(tabbed(&dock));
        // Still there, so left as it is.
        sync(&mut dock, true, 1000.0);
        assert!(tabbed(&dock));
        let active = |dock: &DockState<Pane>| match dock.main_surface().root_node() {
            Some(egui_dock::Node::Leaf { active, .. }) => active.0,
            _ => panic!("not one leaf"),
        };
        assert_eq!(active(&dock), 1);
        flip(&mut dock);
        assert_eq!(active(&dock), 0);
        flip(&mut dock);
        assert_eq!(active(&dock), 1);
    }
}
