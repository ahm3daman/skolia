//! The handwriting notebook's pane: pages one under another, printed with the chosen paper and
//! written on like the document's own.

use ::ink::NOTEBOOK;
use eframe::egui::{self, pos2, Color32, Rect, Sense, Stroke, Ui};
use keymap::ActionId;
use notes::Paper;

use super::dock::Arrange;
use super::layout::{PageGeom, PAGE_GAP};
use super::notes_panel::NO_DATABASE;
use super::{brush_panel, ink, notebook_clips};
use crate::app::State;

/// A notebook page in its own points (A5), which its strokes are kept in.
pub const PAGE: (f32, f32) = (420.0, 595.0);
/// Between ruled lines, and between the lines or dots of the other papers.
const RULED_GAP: f32 = 24.0;
const GRID_GAP: f32 = 18.0;
/// shortcut: no more pages than this are shown, whatever the database says; raise it if a
/// notebook ever gets this long.
const MAX_PAGES: u32 = 500;

fn action(paper: Paper) -> ActionId {
    match paper {
        Paper::Ruled => ActionId::PaperRuled,
        Paper::Grid => ActionId::PaperGrid,
        Paper::Dotted => ActionId::PaperDotted,
        Paper::Blank => ActionId::PaperBlank,
    }
}

/// How many pages to show: up to the last ever written on, and a clean one after it.
fn page_count(state: &State) -> u32 {
    let written = state.ink.pages.iter();
    let last = written
        .filter(|(&page, strokes)| page >= NOTEBOOK && !strokes.is_empty())
        .map(|(&page, _)| page - NOTEBOOK)
        .max();
    let pictured = state.notes.pictures.iter().map(|p| p.clip.page).max();
    last.max(pictured)
        .map_or(1, |last| last.saturating_add(2))
        .min(MAX_PAGES)
}

/// The buttons over the pages: back to the typed notes, how the panes lie, the pen.
fn buttons(ui: &mut Ui, state: &mut State) {
    ui.horizontal_wrapped(|ui| {
        if ui.button(ActionId::TypedNotes.label()).clicked() {
            state.notes.handwritten = false;
        }
        if ui.button(ActionId::NotebookSide.label()).clicked() {
            state.notes.arrange = Some(Arrange::SideBySide);
        }
        let tab = ui.button(ActionId::NotebookTab.label());
        if tab
            .on_hover_text(ActionId::NotebookFlip.default_shortcut())
            .clicked()
        {
            state.notes.arrange = Some(Arrange::Tabs);
        }
        if !state.notes.windowed && ui.button(ActionId::NotebookWindow.label()).clicked() {
            state.notes.windowed = true;
        }
        // The document's toolbar, with its Pen button, is out of sight in a tab.
        let held = state.ink.held;
        let pen = ui.selectable_label(held.is_some(), ActionId::BrushPen.label());
        if pen.clicked() {
            brush_panel::hold(state, held.is_none().then_some(state.ink.last));
        }
    });
}

/// The offset showing the same place once a page's height goes from `old` to `new`.
fn rescaled(offset: f32, old: f32, new: f32) -> f32 {
    offset / (old + PAGE_GAP) * (new + PAGE_GAP)
}

pub(super) fn pane(ui: &mut Ui, state: &mut State) {
    buttons(ui, state);
    if state.notes.list.is_none() {
        ui.label(NO_DATABASE);
        return;
    }
    state.notes.notebook_pages = state.notes.notebook_pages.max(page_count(state));
    ui.horizontal_wrapped(|ui| {
        for paper in Paper::ALL {
            let chosen = state.notes.paper == paper;
            let button = ui.selectable_label(chosen, action(paper).label());
            if button.clicked() && !chosen && !state.opening {
                state.notes.paper = paper;
                if let Some(key) = state.doc_key.clone() {
                    state.library.set_paper(key, paper);
                }
            }
        }
    });
    ui.separator();
    // Each document keeps its own place. Its handle, as the key changes when it is saved.
    let doc = state.opened.as_ref().and_then(|o| o.doc.as_ref().ok());
    let mut area = egui::ScrollArea::vertical()
        .id_salt(doc.map(|(handle, ..)| *handle))
        .auto_shrink(false);
    // Pages are as wide as the pane, so a resize or a move would lose the place.
    let here = ui.id();
    // Room for the scroll bar is already off the width the pages get.
    let width = ui.available_width() - ui.spacing().scroll.allocated_width();
    let scale = width.max(1.0) / PAGE.0;
    let height = PAGE.1 * scale;
    if let Some((id, old, offset)) = state.notes.notebook_at {
        if id != here || old != height {
            area = area.vertical_scroll_offset(rescaled(offset, old, height));
        }
    }
    let output = area.show(ui, |ui| {
        ui.set_width(width);
        let size = egui::vec2(PAGE.0, PAGE.1) * scale;
        ui.spacing_mut().item_spacing.y = PAGE_GAP;
        for number in 0..state.notes.notebook_pages {
            let page = NOTEBOOK + number;
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            // One scrolled away is left alone, unless a stroke on it has yet to end.
            let live = state.ink.live.as_ref().is_some_and(|l| l.page == page);
            if !ui.is_rect_visible(rect) && !live {
                continue;
            }
            let id = ui.id().with(("notebook", number));
            let background = ui.interact(rect, id, Sense::click_and_drag());
            let geom = PageGeom {
                rect,
                size: PAGE,
                turns: 0,
                scale,
            };
            print(ui, state, rect, scale);
            notebook_clips::paint(ui, state, number, &geom);
            ink::on_page(ui, state, page, &geom, &background);
            notebook_clips::interact(ui, state, number, &geom, &background);
        }
    });
    state.notes.notebook_at = Some((here, height, output.state.offset.y));
    state.brush_area.get_or_insert(output.inner_rect);
}

/// The paper of one page, under its ink.
fn print(ui: &Ui, state: &State, rect: Rect, scale: f32) {
    let shown = |rgb| {
        let [r, g, b] = state.page_mode.shown(rgb);
        Color32::from_rgb(r, g, b)
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 0.0, shown(theme::NOTEBOOK_PAPER));
    let color = shown(theme::NOTEBOOK_RULE);
    let line = Stroke::new(1.0_f32, color);
    let gap = match state.notes.paper {
        Paper::Ruled => RULED_GAP,
        Paper::Grid | Paper::Dotted => GRID_GAP,
        Paper::Blank => return,
    };
    let steps = |length: f32| (1..(length / gap).ceil() as u32).map(move |i| i as f32 * gap);
    let across = |x: f32| rect.left() + x * scale;
    let down = |y: f32| rect.top() + y * scale;
    match state.notes.paper {
        // A first line's room is left clear at the top, as on a writing pad.
        Paper::Ruled => {
            for y in steps(PAGE.1).skip(1) {
                painter.hline(rect.x_range(), down(y), line);
            }
        }
        Paper::Grid => {
            for y in steps(PAGE.1) {
                painter.hline(rect.x_range(), down(y), line);
            }
            for x in steps(PAGE.0) {
                painter.vline(across(x), rect.y_range(), line);
            }
        }
        Paper::Dotted => {
            for y in steps(PAGE.1) {
                for x in steps(PAGE.0) {
                    let at = pos2(across(x), down(y));
                    painter.circle_filled(at, 1.2 * scale, color);
                }
            }
        }
        Paper::Blank => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrower_notebook_shows_the_same_place() {
        // Halfway down the third page, then pages half as tall.
        let old = 2.5 * (600.0 + PAGE_GAP);
        assert_eq!(rescaled(old, 600.0, 300.0), 2.5 * (300.0 + PAGE_GAP));
        assert_eq!(rescaled(0.0, 600.0, 300.0), 0.0);
    }
}
