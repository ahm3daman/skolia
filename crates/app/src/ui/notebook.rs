//! The handwriting notebook in the notes panel: pages one under another, printed with the chosen
//! paper and written on like the document's own.

use ::ink::NOTEBOOK;
use eframe::egui::{self, pos2, Color32, Rect, Sense, Stroke, Ui};
use keymap::ActionId;
use notes::Paper;

use super::ink;
use super::layout::{PageGeom, PAGE_GAP};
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
    last.map_or(1, |last| last.saturating_add(2)).min(MAX_PAGES)
}

pub(super) fn show(ui: &mut Ui, state: &mut State) {
    state.notes.notebook_pages = state.notes.notebook_pages.max(page_count(state));
    ui.horizontal(|ui| {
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
    egui::ScrollArea::vertical()
        .id_salt(doc.map(|(handle, ..)| *handle))
        .auto_shrink(false)
        .show(ui, |ui| {
            let scale = ui.available_width().max(1.0) / PAGE.0;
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
                ink::on_page(ui, state, page, &geom, &background);
            }
        });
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
