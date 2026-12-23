//! Changing a document's annotations: from what was selected, pointed at or typed to a save
//! request, and what follows the reply.

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use engine::{Change, DocHandle, Highlight, Mark, Rect};

use crate::app::{PendingRender, State};
use crate::cache::TileKey;
use crate::ink_state::Batch;
use crate::library::{Edit, Origin, Saving, Written};
use crate::searchable;
use crate::selection::{self, Selection};
use crate::ui::note_editor;

/// Asks for `selection` to be highlighted in the palette's `slot` (from 0) and saved. The pages
/// of the selection must all be in `state.doc.text`.
pub fn highlight(state: &mut State, doc: DocHandle, selection: Selection, slot: usize) {
    let Some(color) = state.palette.get(slot).map(|entry| entry.rgb) else {
        return;
    };
    // A held key repeats, and a second colour on top is one more to remove.
    if state.doc.saving == Some(selection) {
        return;
    }
    let highlights = over(state, selection, color);
    if highlights.is_empty() {
        return;
    }
    let edit = Edit::Ready(Change::Add(highlights));
    if send(state, doc, edit, Origin::Highlight(selection)) {
        state.doc.saving = Some(selection);
    }
}

/// Asks for the waiting area to be highlighted in the palette's `slot` (from 0) and saved.
pub fn area_highlight(state: &mut State, slot: usize) {
    let Some((page, rect)) = state.view.area else {
        return;
    };
    let Some(color) = state.palette.get(slot).map(|entry| entry.rgb) else {
        return;
    };
    // Words half typed come first, and this says so.
    if note_editor::hold(state) {
        return;
    }
    let Some(doc) = state.doc.handle().filter(|_| !busy(state)) else {
        return;
    };
    let Some(highlight) = annot::highlight(page, &[rect], color) else {
        return;
    };
    let edit = Edit::Ready(Change::Add(vec![highlight]));
    state.doc.changing = send(state, doc, edit, Origin::Area(page, rect));
}

/// One highlight in `color` for each page of `selection` whose text is in `state.doc.text`.
pub fn over(state: &State, selection: Selection, color: [u8; 3]) -> Vec<Highlight> {
    (selection.start().0..=selection.end().0)
        .filter_map(|page| {
            let chars = state.doc.text.get(&page)?;
            let selected = &chars[selection.range_on(page, chars.len())];
            annot::highlight(page, &selection::line_rects(selected), color)
        })
        .collect()
}

/// Asks for one of the shown document's annotations to be taken out of its file.
pub fn remove(state: &mut State, page_index: u32, mark: Mark) {
    change_page(state, Edit::Ready(Change::Remove { page_index, mark }));
}

/// Asks for a comment or text box to be put at `to`.
pub fn move_to(state: &mut State, page_index: u32, mark: Mark, to: Rect) {
    let change = Change::Move {
        page_index,
        mark,
        to,
    };
    change_page(state, Edit::Ready(change));
}

/// Whether an annotation must not be removed, moved or resized just now: one such change at a
/// time, as a removal moves the places of those after it, and none under an open editor.
pub fn busy(state: &State) -> bool {
    state.doc.changing || state.doc.editor.is_some()
}

/// Asks for one change to what is on a page, unless one is in hand.
pub fn change_page(state: &mut State, edit: Edit) {
    let Some(doc) = state.doc.handle().filter(|_| !busy(state)) else {
        return;
    };
    state.doc.changing = send(state, doc, edit, Origin::Page);
}

/// Adds `message` under whatever has not been dismissed yet, so nothing lost goes unsaid.
pub fn say(state: &mut State, message: String) {
    match &mut state.save_error {
        Some(said) if said.lines().any(|line| line == message) => {}
        Some(said) => {
            said.push('\n');
            said.push_str(&message);
        }
        None => state.save_error = Some(message),
    }
}

/// Takes `message` down again, leaving the rest.
pub fn unsay(state: &mut State, message: &str) {
    if let Some(said) = &state.save_error {
        let rest: Vec<&str> = said.lines().filter(|&line| line != message).collect();
        state.save_error = (!rest.is_empty()).then(|| rest.join("\n"));
    }
}

/// Asks for what the editor holds to be saved; false if it could not be asked for.
pub fn save_note(state: &mut State, edit: Edit) -> bool {
    state
        .doc
        .handle()
        .is_some_and(|doc| send(state, doc, edit, Origin::Editor))
}

/// Asks for a batch of pen strokes to be written.
pub fn save_ink(state: &mut State, doc: DocHandle, batch: Batch) {
    // Taking ink out moves the places of the annotations after it, like any other removal.
    let removing = !batch.remove.is_empty();
    if !send(state, doc, Edit::Ink(batch), Origin::Ink) {
        state.doc.ink.save_ended(false);
    } else if removing {
        state.doc.changing = true;
    }
}

/// Hands `edit` to the worker; false, with the reason shown, if the file cannot be identified.
pub fn send(state: &mut State, doc: DocHandle, edit: Edit, origin: Origin) -> bool {
    let (Some(_), Some(opened)) = (state.doc.kept(), &state.doc.opened) else {
        say(state, "Not saved: the file could not be read.".into());
        return false;
    };
    state.library.change(Saving {
        doc,
        path: opened.path.clone(),
        edit,
        origin,
    });
    true
}

/// A save of `doc` has finished: what it wrote, or why it wrote nothing.
pub fn finished(
    state: &mut State,
    doc: DocHandle,
    origin: Origin,
    pages: &[u32],
    written: Result<Written, String>,
) {
    if origin == Origin::Text {
        let error = written.as_ref().err().cloned();
        let row = |state: &mut State| searchable::written(state, error);
        if state.on_document(doc, row) && written.is_err() {
            return;
        }
    }
    // Said even if no side shows the file by now.
    match &written {
        Err(e) => say(state, e.clone()),
        // A save that worked takes no message down: an earlier one may have lost something else.
        Ok(written) => {
            if let Some(reopen) = &written.reopen {
                say(state, reopen.clone());
            }
        }
    }
    state.on_document(doc, |state| settle(state, doc, origin, pages, written.ok()));
}

/// Brings `doc`, which is in hand, and its views up to date with a save; `written` is `None` if
/// it failed.
fn settle(
    state: &mut State,
    doc: DocHandle,
    origin: Origin,
    pages: &[u32],
    written: Option<Written>,
) {
    match origin {
        Origin::Highlight(selection) if state.doc.saving == Some(selection) => {
            state.doc.saving = None
        }
        Origin::Page | Origin::Area(..) => state.doc.changing = false,
        _ => {}
    }
    // Ink only added leaves every annotation before it where it was, and so do words.
    let mut places_kept = origin == Origin::Text;
    if origin == Origin::Ink {
        places_kept = !state.doc.ink.save_ended(written.is_some());
        if !places_kept {
            state.doc.changing = false;
        }
    }
    let editor = state.doc.editor.as_mut();
    let Some(written) = written else {
        // The selection and the editor's text stay, to try again.
        if let Some(editor) = editor.filter(|_| origin == Origin::Editor) {
            editor.saving = false;
        }
        return;
    };
    if let Some(key) = written.key {
        state.doc.key = Some(key);
    }
    if origin == Origin::Editor {
        note_editor::close(state);
    }
    drop_old(&mut state.doc.thumb_pending, pages);
    let engine = state.engine.clone();
    for view in state.views() {
        match origin {
            Origin::Text => view.search.refresh(&engine, doc),
            Origin::Highlight(selection) if view.selection == Some(selection) => {
                view.selection = None
            }
            // Not one drawn since.
            Origin::Area(page, rect) if view.area == Some((page, rect)) => view.area = None,
            _ => {}
        }
        drop_old(&mut view.pending, pages);
        if let Some(card) = &mut view.link_card {
            card.forget_render(pages);
        }
        // Nor may a menu opened meanwhile act on a place from before.
        if matches!(&view.menu_mark, Some((page, _)) if pages.contains(page) && !places_kept) {
            view.menu_mark = None;
        }
    }
    for &page in pages {
        state.cache.mark_stale(doc, page);
        // Out of date until the new render lists them again.
        if !places_kept {
            state.doc.marks.remove(&page);
        }
        // A page out of view is read again when it is wanted, not taken for one without words.
        if origin == Origin::Text {
            state.doc.text.remove(&page);
            state.doc.lines.remove(&page);
        }
    }
}

/// Drops the renders of `pages` already under way, which show the old file.
fn drop_old(renders: &mut HashMap<TileKey, PendingRender>, pages: &[u32]) {
    renders.retain(|tile, pending| {
        let old = pages.contains(&tile.0);
        if old {
            pending.cancel.store(true, Ordering::Relaxed);
        }
        !old
    });
}
