//! The bar floating over a selection, and the actions that need the selected text.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

use eframe::egui::{self, Context, Id, Key, Modifiers, Pos2, Rect, Sense, Ui, UiBuilder, Vec2};
use engine::{DocHandle, PagesText};
use keymap::ActionId;
use notes::PaletteColor;

use crate::annotations;
use crate::app::State;
use crate::equation;
use crate::selection::{self, Selection};
use crate::web_search::Site;

use super::{note_editor, notes_panel, palette};

const NUMBER_KEYS: [Key; 9] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
];

const GAP_ABOVE: f32 = 6.0;
/// Larger, to clear the + handle that hangs below the last line.
const GAP_BELOW: f32 = 18.0;
/// Points of page read round the letters of a selected equation.
const EQUATION_ROOM: f32 = 4.0;

/// What the selected text is wanted for.
#[derive(Debug, Clone, Copy)]
pub enum TextUse {
    Copy,
    Search,
    /// Look it up on this website, in the system browser.
    Web(Site),
    /// Highlight in this palette colour, counted from 0.
    Highlight(usize),
    /// A comment on its words.
    Comment,
    /// A side note about them.
    Note,
    /// Read what is printed there as an equation.
    Latex,
}

/// Selected text still waiting for pages that were never rendered.
pub struct PendingText {
    rx: Receiver<PagesText>,
    cancel: Arc<AtomicBool>,
    selection: Selection,
    wanted: TextUse,
}

impl Drop for PendingText {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Handles Ctrl+C, finishes a waiting action, and draws the bar by the selected `lines` (screen
/// rects, in reading order) that show in `area`.
pub(super) fn show(ui: &mut Ui, state: &mut State, doc: DocHandle, lines: &[Rect], area: Rect) {
    let ctx = &ui.ctx().clone();
    poll(ctx, state, doc);
    if let Some((selection, site)) = state.view.web_request.take() {
        start(ctx, state, doc, selection, TextUse::Web(site));
    }

    let Some(current) = state.view.selection else {
        return;
    };
    // Hidden behind the palette or on the side not in use, and a focused text field copies its
    // own text.
    if state.quick_open.is_some() || state.library_view.is_some() || state.away {
        return;
    }
    if std::mem::take(&mut state.equations.asked) {
        start(ctx, state, doc, current, TextUse::Latex);
    }
    if !ctx.wants_keyboard_input() {
        if ctx.input(|i| i.events.contains(&egui::Event::Copy)) {
            start(ctx, state, doc, current, TextUse::Copy);
        }
        if let Some(slot) = number_key(ctx) {
            start(ctx, state, doc, current, TextUse::Highlight(slot));
        }
    }

    // Not while the selection is still being dragged.
    if state.view.selecting.is_some() {
        return;
    }
    let mut visible = lines.iter().filter(|line| area.intersects(**line));
    let Some(&first) = visible.next() else {
        return;
    };
    let last = visible.next_back().copied().unwrap_or(first);

    let place = |size| position(first, last, size, area);
    let colors = &mut state.palette;
    let id = Id::new("selection_bar");
    let (wanted, changed) = float(ui, id, area.width(), place, |ui| buttons(ui, colors));
    if changed {
        state.library.save_palette(state.palette.clone());
    }
    if let Some(wanted) = wanted {
        start(ctx, state, doc, current, wanted);
    }
}

/// The palette slot, from 0, of a number key pressed this frame.
pub(super) fn number_key(ctx: &Context) -> Option<usize> {
    ctx.input_mut(|i| {
        NUMBER_KEYS
            .iter()
            .position(|&key| i.consume_key(Modifiers::NONE, key))
    })
}

/// Draws a row of `contents` in a popup frame, in `ui`'s own layer: a layer of its own would
/// swallow the wheel whenever the page scrolled it under the pointer. Wider than `widest`, the row
/// goes on in the next. `place` turns the popup's size into its top-left corner.
pub(super) fn float<R>(
    ui: &mut Ui,
    id: Id,
    widest: f32,
    place: impl FnOnce(Vec2) -> Pos2,
    contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    // Last frame's size; the first frame only measures, unseen.
    let measured: Option<Vec2> = ui.data(|d| d.get_temp(id));
    let size = measured.unwrap_or(Vec2::ZERO);
    let at = place(size);
    // Keeps a click between the buttons from reaching the page underneath.
    ui.interact(Rect::from_min_size(at, size), id, Sense::click_and_drag());
    let room = Vec2::new(widest, ui.ctx().screen_rect().height());
    let room = Rect::from_min_size(at, room);
    let mut builder = UiBuilder::new().max_rect(room);
    if measured.is_none() {
        builder = builder.invisible();
        ui.ctx().request_repaint();
    }
    let mut child = ui.new_child(builder);
    let shown = egui::Frame::popup(child.style())
        .show(&mut child, |ui| ui.horizontal_wrapped(contents).inner);
    ui.data_mut(|d| d.insert_temp(id, shown.response.rect.size()));
    shown.inner
}

/// The bar's buttons. Also says whether the palette was edited.
fn buttons(ui: &mut Ui, colors: &mut Vec<PaletteColor>) -> (Option<TextUse>, bool) {
    let swatches = palette::swatches(ui, colors);
    let mut wanted = swatches.used.map(TextUse::Highlight);
    if ui.button(ActionId::Comment.label()).clicked() {
        wanted = Some(TextUse::Comment);
    }
    if ui.button(ActionId::AddSideNote.label()).clicked() {
        wanted = Some(TextUse::Note);
    }
    let copy = ui
        .button(ActionId::Copy.label())
        .on_hover_text(ActionId::Copy.default_shortcut());
    if copy.clicked() {
        wanted = Some(TextUse::Copy);
    }
    let latex = ui
        .button(ActionId::EquationToLatex.label())
        .on_hover_text(ActionId::EquationToLatex.default_shortcut());
    if latex.clicked() {
        wanted = Some(TextUse::Latex);
    }
    if ui.button(ActionId::SearchSelection.label()).clicked() {
        wanted = Some(TextUse::Search);
    }
    (wanted, swatches.changed)
}

/// Where the bar's top-left goes: centred above the `first` line, else below the `last`, else
/// (a selection filling the view) at the top, and inside `area` in every case.
pub(super) fn position(first: Rect, last: Rect, size: Vec2, area: Rect) -> Pos2 {
    let above = first.top() - GAP_ABOVE - size.y;
    let below = last.bottom() + GAP_BELOW;
    let (centre, top) = if above >= area.top() {
        (first.center().x, above)
    } else if below + size.y <= area.bottom() {
        (last.center().x, below)
    } else {
        (first.center().x, area.top())
    };
    Pos2::new(
        (centre - size.x / 2.0)
            .min(area.right() - size.x)
            .max(area.left()),
        top.min(area.bottom() - size.y).max(area.top()),
    )
}

/// Gives up on whatever is waiting for page text, before the view goes or shows another file.
pub(crate) fn drop_pending(state: &mut State) {
    let dropped = state.view.pending_text.take();
    if matches!(dropped.map(|p| p.wanted), Some(TextUse::Highlight(_))) {
        annotations::say(
            state,
            "Highlight not saved: its page was put away before the text was read.".into(),
        );
    }
}

/// Does `wanted` with the selected text, first asking the engine for any page not read yet.
fn start(ctx: &Context, state: &mut State, doc: DocHandle, selection: Selection, wanted: TextUse) {
    let highlight = matches!(wanted, TextUse::Highlight(_));
    if matches!(wanted, TextUse::Highlight(slot) if slot >= state.palette.len()) {
        return;
    }
    // A waiting highlight is a change to the file: only another highlight replaces it.
    let waiting = state.view.pending_text.as_ref().map(|p| p.wanted);
    if matches!(waiting, Some(TextUse::Highlight(_))) && !highlight {
        return;
    }
    // Otherwise a newer request replaces one still waiting.
    state.view.pending_text = None;
    if matches!(wanted, TextUse::Search) {
        // A search is replacing this one: stop it holding up the engine, and let the next jump
        // go into the history.
        state.view.search.close();
    }
    let missing = selection::missing_pages(selection, &state.doc.text);
    if missing.is_empty() {
        finish(ctx, state, doc, selection, wanted);
        return;
    }
    let cancel = Arc::new(AtomicBool::new(false));
    state.view.pending_text = Some(PendingText {
        rx: state.engine.request_text(doc, missing, cancel.clone()),
        cancel,
        selection,
        wanted,
    });
    ctx.request_repaint();
}

fn poll(ctx: &Context, state: &mut State, doc: DocHandle) {
    let Some(pending) = &state.view.pending_text else {
        return;
    };
    match pending.rx.try_recv() {
        Ok(pages) => {
            let (selection, wanted) = (pending.selection, pending.wanted);
            state.view.pending_text = None;
            for (page, chars) in pages {
                state.doc.text.entry(page).or_insert(chars);
            }
            finish(ctx, state, doc, selection, wanted);
        }
        Err(TryRecvError::Empty) => ctx.request_repaint(),
        Err(TryRecvError::Disconnected) => state.view.pending_text = None,
    }
}

fn finish(ctx: &Context, state: &mut State, doc: DocHandle, selection: Selection, wanted: TextUse) {
    let text = selection::selected_text(selection, &state.doc.text);
    match wanted {
        TextUse::Copy if !text.is_empty() => ctx.copy_text(text),
        TextUse::Copy => {}
        TextUse::Search => {
            let query = selection::search_query(&text);
            state.view.search.open = true;
            state.view.search.query = query.clone();
            state.view.search.start_search(&state.engine, doc, query);
            // The find bar is drawn above the pages, so it shows from the next frame.
            ctx.request_repaint();
        }
        TextUse::Web(site) => match site.url(&text) {
            // egui hands it to the default browser; the app itself stays off the network.
            Some(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            None => state.place_keys.say(ctx, "No words to search for".into()),
        },
        TextUse::Highlight(slot) => annotations::highlight(state, doc, selection, slot),
        TextUse::Comment => note_editor::comment_on(ctx, state, selection),
        TextUse::Latex => {
            let (page, rect) = first_page_box(state, selection);
            let Some(rect) = rect else {
                return;
            };
            if selection.end().0 != page {
                let said = "Only the part on the first page is read as an equation";
                state.place_keys.say(ctx, said.into());
            }
            // The bars and roots drawn round the letters are not text, and stick out.
            let room = EQUATION_ROOM;
            let (left, bottom, right, top) = rect;
            let rect = (left - room, bottom - room, right + room, top + room);
            state.view.selection = None;
            equation::start(ctx, state, page, rect);
        }
        TextUse::Note => {
            let (page, rect) = first_page_box(state, selection);
            notes_panel::start(state, page, rect, selection::search_query(&text));
            // Or the number keys would still highlight it while the note is typed.
            state.view.selection = None;
            ctx.request_repaint();
        }
    }
}

/// The page a selection begins on, and the box round its lines there.
fn first_page_box(state: &State, selection: Selection) -> (u32, Option<engine::Rect>) {
    let page = selection.start().0;
    let rect = state.doc.text.get(&page).and_then(|chars| {
        let selected = &chars[selection.range_on(page, chars.len())];
        selection::line_rects(selected)
            .into_iter()
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
    });
    (page, rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, bottom))
    }

    #[test]
    fn the_bar_sits_above_the_selection_or_below_and_stays_in_view() {
        let area = rect(100.0, 50.0, 900.0, 650.0);
        let size = Vec2::new(200.0, 30.0);
        let at = |first, last| position(first, last, size, area);

        let line = rect(400.0, 300.0, 500.0, 312.0);
        assert_eq!(at(line, line), Pos2::new(350.0, 264.0));
        // No room above the first line: below the last.
        let top = rect(400.0, 60.0, 500.0, 72.0);
        let below = rect(200.0, 80.0, 300.0, 92.0);
        assert_eq!(at(top, below), Pos2::new(150.0, 110.0));
        // Pushed in from the sides.
        let left = rect(100.0, 300.0, 120.0, 312.0);
        assert_eq!(at(left, left).x, 100.0);
        let right = rect(880.0, 300.0, 900.0, 312.0);
        assert_eq!(at(right, right).x, 700.0);
        // A selection filling the view: at the top, off the + handle at its end.
        let end = rect(400.0, 630.0, 500.0, 642.0);
        assert_eq!(at(top, end).y, 50.0);
        // An area narrower than the bar must not panic.
        let narrow = rect(0.0, 0.0, 50.0, 10.0);
        assert_eq!(position(line, line, size, narrow), narrow.min);
    }

    #[test]
    fn the_wheel_scrolls_the_page_under_the_bar() {
        let ctx = Context::default();
        let mut offset = 0.0;
        for frame in 0..5 {
            let mut input = egui::RawInput {
                screen_rect: Some(rect(0.0, 0.0, 400.0, 400.0)),
                ..Default::default()
            };
            // The pointer rests on the bar, then the wheel turns.
            let pointer = Pos2::new(40.0, 50.0);
            input.events.push(egui::Event::PointerMoved(pointer));
            if frame == 2 {
                input.events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -30.0),
                    modifiers: Default::default(),
                });
            }
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let page = |ui: &mut Ui| ui.allocate_space(Vec2::new(100.0, 2000.0));
                    offset = egui::ScrollArea::vertical().show(ui, page).state.offset.y;
                    let place = |_| Pos2::new(20.0, 40.0);
                    float(ui, Id::new("bar"), 400.0, place, |ui| ui.button("Copy"));
                });
            });
        }
        assert!(offset > 0.0);
    }

    #[test]
    fn in_a_narrow_side_the_bar_takes_more_rows() {
        let ctx = Context::default();
        let id = Id::new("bar");
        let size = |widest: f32| {
            for _ in 0..3 {
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let mut colors = palette::default_palette();
                        float(
                            ui,
                            id,
                            widest,
                            |_| Pos2::ZERO,
                            |ui| buttons(ui, &mut colors),
                        );
                    });
                });
            }
            ctx.data(|d| d.get_temp::<Vec2>(id)).expect("measured")
        };
        let (wide, narrow) = (size(1000.0), size(150.0));
        assert!((200.0..1000.0).contains(&wide.x), "{wide:?}");
        assert!(narrow.x <= 150.0 && narrow.y > wide.y * 2.0, "{narrow:?}");
    }
}
