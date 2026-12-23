//! The views of documents and the handwriting notebook as docked panes (ADR-0015, ADR-0019): side
//! by side with a divider to drag, or tabs of one. With one view and the notebook closed there is
//! no dock at all.

mod focus;

use eframe::egui::{self, Context, Id, Key, Modifiers, Ui, WidgetText};
use egui_dock::{AllowedSplits, DockArea, DockState, Node, NodeIndex, Style, TabIndex, TabViewer};
use keymap::ActionId;

use super::{notebook, overlays::show_save_error, searchable, toolbar, viewer};
use crate::app::{SideAsk, State};

pub use focus::{choose_side, keep_focus};

/// How wide the notebook opens, in points.
const OPENS_AT: f32 = 440.0;
/// The narrowest either pane can be dragged to.
const SLIM: f32 = 120.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    /// The view with this id.
    View(u64),
    Notebook,
}

/// How the notebook's buttons ask to be laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrange {
    /// As much for each pane.
    SideBySide,
    /// The notebook a tab of the view in use.
    Tabs,
}

/// One view and nothing else.
pub fn only(view: u64) -> DockState<Pane> {
    DockState::new(vec![Pane::View(view)])
}

/// Every view and the notebook; `active` is the view in use.
fn arranged(how: Arrange, views: &[u64], active: u64) -> DockState<Pane> {
    let mut dock = only(views.first().copied().unwrap_or(active));
    let mut last = NodeIndex::root();
    let side_by_side = how == Arrange::SideBySide;
    let rest = views.iter().skip(1).map(|&view| Pane::View(view));
    let panes: Vec<Pane> = rest.chain(side_by_side.then_some(Pane::Notebook)).collect();
    for (i, &pane) in panes.iter().enumerate() {
        let share = 1.0 / (panes.len() - i + 1) as f32;
        let tree = dock.main_surface_mut();
        [_, last] = tree.split_right(last, share, vec![pane]);
    }
    if !side_by_side {
        if let Some((_, node, _)) = dock.find_tab(&Pane::View(active)) {
            dock.main_surface_mut()[node].append_tab(Pane::Notebook);
        }
        show_tab(&mut dock, Pane::Notebook);
    }
    dock
}

fn show_tab(dock: &mut DockState<Pane>, pane: Pane) {
    if let Some(at) = dock.find_tab(&pane) {
        dock.set_active_tab(at);
    }
}

/// Puts panes in or takes them out, to match the `views` there are, from the left, and whether
/// the `notebook` is wanted in this window of `width` points.
fn sync(dock: &mut DockState<Pane>, views: &[u64], notebook: bool, width: f32) {
    let wanted = |pane: &Pane| match pane {
        Pane::View(id) => views.contains(id),
        Pane::Notebook => notebook,
    };
    let panes: Vec<Pane> = dock.iter_all_tabs().map(|(_, pane)| *pane).collect();
    let mut kept = panes
        .iter()
        .filter(|pane| matches!(pane, Pane::View(id) if views.contains(id)));
    let Some(&beside) = kept.next() else {
        if let Some(&first) = views.first() {
            *dock = only(first);
            sync(dock, views, notebook, width);
        }
        return;
    };
    for pane in panes.iter().filter(|pane| !wanted(pane)) {
        if let Some(at) = dock.find_tab(pane) {
            dock.remove_tab(at);
        }
    }
    for &view in views {
        if dock.find_tab(&Pane::View(view)).is_none() {
            if let Some((_, node, _)) = dock.find_tab(&beside) {
                let tree = dock.main_surface_mut();
                tree.split_right(node, 0.5, vec![Pane::View(view)]);
            }
        }
    }
    if notebook && dock.find_tab(&Pane::Notebook).is_none() {
        // Never more than half of a small window.
        let left = (1.0 - OPENS_AT / width.max(1.0)).clamp(0.5, 0.8);
        let tree = dock.main_surface_mut();
        tree.split_right(NodeIndex::root(), left, vec![Pane::Notebook]);
    }
}

/// The tabs `pane` is one of, and which of them is in front.
fn leaf_of<'a>(dock: &'a DockState<Pane>, pane: &Pane) -> Option<(&'a [Pane], TabIndex)> {
    let (_, node, _) = dock.find_tab(pane)?;
    match &dock.main_surface()[node] {
        Node::Leaf { tabs, active, .. } => Some((tabs, *active)),
        _ => None,
    }
}

/// The pane seen where `pane` is: itself, or a tab in front of it.
fn in_front(dock: &DockState<Pane>, pane: &Pane) -> Option<Pane> {
    let (tabs, active) = leaf_of(dock, pane)?;
    tabs.get(active.0).copied()
}

/// Whether the notebook is a tab beside `view`.
fn tabbed(dock: &DockState<Pane>, view: u64) -> bool {
    leaf_of(dock, &Pane::View(view)).is_some_and(|(tabs, _)| tabs.contains(&Pane::Notebook))
}

/// Ctrl+Tab: the next tab where the view in use is or, if that is alone, where the notebook is.
fn flip(dock: &mut DockState<Pane>, active: u64) {
    let places = [Pane::View(active), Pane::Notebook];
    let next = places.iter().find_map(|pane| {
        let (tabs, front) = leaf_of(dock, pane).filter(|(tabs, _)| tabs.len() > 1)?;
        tabs.get((front.0 + 1) % tabs.len()).copied()
    });
    if let Some(next) = next {
        show_tab(dock, next);
    }
}

/// Paints the panes in what the side panels have left of the window.
pub fn show(ctx: &Context, dock: &mut DockState<Pane>, state: &mut State) {
    let open = state.doc.handle().is_some();
    let active = state.view.id;
    state.view.shown = None;
    // Later views have higher ids, and open at the right.
    let other = state.other.as_mut().map(|other| {
        other.view.shown = None;
        other.view.id
    });
    let mut views: Vec<u64> = other.into_iter().chain([active]).collect();
    views.sort_unstable();
    // Asked from the notebook's own window, these bring it back.
    let panel = &mut state.panel;
    let arrange = panel.arrange.take();
    panel.windowed &= arrange.is_none();
    let wanted = open && panel.open && panel.handwritten && !panel.windowed;
    sync(dock, &views, wanted, ctx.available_rect().width());
    if let Some(how) = arrange.filter(|_| wanted) {
        *dock = arranged(how, &views, active);
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Tab)) {
        flip(dock, active);
    }
    // A jump to a place in the document brings it to the front.
    let view = &state.view;
    let asked = view.jump_to_page.is_some() || view.restore_page.is_some();
    if view.jump_to_note.is_some() || asked {
        show_tab(dock, Pane::View(active));
    }
    let split = views.len() > 1;
    egui::CentralPanel::default().show(ctx, |ui| {
        if !split && !wanted {
            viewer::show(ui, ctx, state);
            return;
        }
        // One toolbar for both sides, over them.
        if split {
            // Also over a file that did not open: the split can only be ended with the mouse here.
            let zoom = toolbar::show(ui, state, state.view.scale);
            state.view.zoom_request = zoom.filter(|_| open);
            show_save_error(ui, state);
            searchable::show(ui, state);
        }
        // As tabs, the notebook in front hides the document and the errors it would show.
        let hides_document = !split && tabbed(dock, active);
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

impl Panes<'_> {
    /// Runs `f` with the view of this id in hand.
    fn with_view<T>(&mut self, id: u64, f: impl FnOnce(&mut State) -> T) -> Option<T> {
        if self.state.view.id == id {
            return Some(f(self.state));
        }
        self.state.with_other(f)
    }
}

impl TabViewer for Panes<'_> {
    type Tab = Pane;

    // Not the title, which two views of one file share and another file changes.
    fn id(&mut self, pane: &mut Pane) -> Id {
        match pane {
            Pane::View(id) => Id::new(("view", *id)),
            Pane::Notebook => Id::new("notebook"),
        }
    }

    fn title(&mut self, pane: &mut Pane) -> WidgetText {
        match pane {
            Pane::View(id) => {
                let name = self.with_view(*id, |state| {
                    let name = state.doc.opened.as_ref()?.path.file_name()?;
                    Some(name.to_string_lossy().into_owned())
                });
                name.flatten().unwrap_or_default().into()
            }
            Pane::Notebook => ActionId::NotebookPane.label().into(),
        }
    }

    fn ui(&mut self, ui: &mut Ui, pane: &mut Pane) {
        match pane {
            Pane::View(id) => {
                let ctx = ui.ctx().clone();
                self.with_view(*id, |state| viewer::show(ui, &ctx, state));
            }
            Pane::Notebook => {
                if self.hides_document {
                    show_save_error(ui, self.state);
                    searchable::show(ui, self.state);
                }
                notebook::pane(ui, self.state);
            }
        }
    }

    fn on_tab_button(&mut self, pane: &mut Pane, tab: &egui::Response) {
        let other = matches!(pane, Pane::View(id) if *id != self.state.view.id);
        // Closing it asks for something else.
        if tab.clicked() && other && self.state.side_ask.is_none() {
            self.state.side_ask = Some(SideAsk::Other);
            tab.ctx.request_repaint();
        }
    }

    fn closeable(&mut self, pane: &mut Pane) -> bool {
        *pane == Pane::Notebook || self.state.other.is_some()
    }

    fn on_close(&mut self, pane: &mut Pane) -> bool {
        match pane {
            Pane::View(id) => {
                // It stays if something typed in it would be lost.
                self.state.side_ask = Some(SideAsk::Close(*id));
                false
            }
            Pane::Notebook => {
                self.state.panel.open = false;
                true
            }
        }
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

    const NOTEBOOK: Pane = Pane::Notebook;

    /// The panes in each place, from the left.
    fn places(dock: &DockState<Pane>) -> Vec<Vec<Pane>> {
        fn walk(dock: &DockState<Pane>, at: NodeIndex, places: &mut Vec<Vec<Pane>>) {
            match &dock.main_surface()[at] {
                Node::Leaf { tabs, .. } => places.push(tabs.clone()),
                Node::Horizontal { .. } => {
                    walk(dock, at.left(), places);
                    walk(dock, at.right(), places);
                }
                _ => panic!("neither tabs nor side by side"),
            }
        }
        let mut found = Vec::new();
        walk(dock, NodeIndex::root(), &mut found);
        found
    }

    #[test]
    fn the_notebook_comes_and_goes_and_flips_only_as_a_tab() {
        let mut dock = only(5);
        let view = Pane::View(5);
        sync(&mut dock, &[5], true, 1000.0);
        assert_eq!(places(&dock), [[view], [NOTEBOOK]]);
        flip(&mut dock, 5);
        assert!(!tabbed(&dock, 5));
        sync(&mut dock, &[5], false, 1000.0);
        assert_eq!(places(&dock), [[view]]);

        let mut dock = arranged(Arrange::Tabs, &[5], 5);
        assert!(tabbed(&dock, 5));
        // Still there, so left as it is.
        sync(&mut dock, &[5], true, 1000.0);
        assert!(tabbed(&dock, 5));
        for front in [NOTEBOOK, view, NOTEBOOK] {
            assert_eq!(in_front(&dock, &view), Some(front));
            flip(&mut dock, 5);
        }
    }

    #[test]
    fn views_come_and_go_beside_each_other_and_the_notebook() {
        let (one, two) = (Pane::View(1), Pane::View(2));
        let mut dock = only(1);
        sync(&mut dock, &[1, 2], false, 1000.0);
        assert_eq!(places(&dock), [[one], [two]]);
        sync(&mut dock, &[1, 2], true, 1000.0);
        assert_eq!(places(&dock), [[one], [two], [NOTEBOOK]]);
        // The first is closed.
        sync(&mut dock, &[2], true, 1000.0);
        assert_eq!(places(&dock), [[two], [NOTEBOOK]]);
        sync(&mut dock, &[2, 3], true, 1000.0);
        assert_eq!(places(&dock), [[two], [Pane::View(3)], [NOTEBOOK]]);

        let dock = arranged(Arrange::SideBySide, &[1, 2], 1);
        assert_eq!(places(&dock), [[one], [two], [NOTEBOOK]]);
        let mut dock = arranged(Arrange::Tabs, &[1, 2], 1);
        assert_eq!(places(&dock), [vec![one, NOTEBOOK], vec![two]]);
        // With the notebook's tab in front, its view closed.
        sync(&mut dock, &[2], true, 1000.0);
        assert_eq!(places(&dock), [[NOTEBOOK], [two]]);
    }
}
