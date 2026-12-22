//! Adding and removing highlights: from what was pointed at to a save request, and what follows
//! the reply.

use std::sync::atomic::Ordering;

use engine::{Change, DocHandle, Highlight, Mark};

use crate::app::State;
use crate::library::{Highlighting, Written};
use crate::selection::{self, Selection};

/// Asks for `selection` to be highlighted in the palette's `slot` (from 0) and saved. The pages
/// of the selection must all be in `state.text`.
pub fn start(state: &mut State, doc: DocHandle, selection: Selection, slot: usize) {
    let Some(color) = state.palette.get(slot).map(|entry| entry.rgb) else {
        return;
    };
    // A held key repeats, and a second colour on top is one more to remove.
    if state.saving == Some(selection) {
        return;
    }
    let highlights: Vec<Highlight> = (selection.start().0..=selection.end().0)
        .filter_map(|page| {
            let chars = state.text.get(&page)?;
            let selected = &chars[selection.range_on(page, chars.len())];
            annot::highlight(page, &selection::line_rects(selected), color)
        })
        .collect();
    if highlights.is_empty() {
        return;
    }
    if send(state, doc, Change::Add(highlights), Some(selection)) {
        state.saving = Some(selection);
    }
}

/// Asks for one of the shown document's highlights to be taken out of its file.
pub fn remove(state: &mut State, page_index: u32, mark: Mark) {
    // One at a time: a removal moves the places of the highlights after it.
    let Some(doc) = shown_doc(state).filter(|_| !state.removing) else {
        return;
    };
    let change = Change::Remove { page_index, mark };
    state.removing = send(state, doc, change, None);
}

fn shown_doc(state: &State) -> Option<DocHandle> {
    let contents = state.opened.as_ref()?.doc.as_ref().ok()?;
    Some(contents.0)
}

/// Hands `change` to the worker; false, with the reason shown, if the file cannot be identified.
fn send(state: &mut State, doc: DocHandle, change: Change, selection: Option<Selection>) -> bool {
    let (Some(key), Some(opened)) = (&state.doc_key, &state.opened) else {
        state.save_error = Some("Not saved: the file could not be read.".into());
        return false;
    };
    state.library.highlight(Highlighting {
        doc,
        path: opened.path.clone(),
        key: key.clone(),
        change,
        selection,
    });
    true
}

/// A save has finished: what it wrote, or why it wrote nothing. `selection` is the one that was
/// being highlighted, or `None` after a removal.
pub fn finished(
    state: &mut State,
    doc: DocHandle,
    selection: Option<Selection>,
    pages: &[u32],
    written: Result<Written, String>,
) {
    match selection {
        Some(_) if state.saving == selection => state.saving = None,
        Some(_) => {}
        None => state.removing = false,
    }
    let shown = shown_doc(state) == Some(doc);
    let written = match written {
        Ok(written) => written,
        // Said even if another file is on screen by now. The selection stays, to try again.
        Err(e) => {
            state.save_error = Some(e);
            return;
        }
    };
    // A retry that worked takes the old message down.
    if shown || written.reopen.is_some() {
        state.save_error = written.reopen;
    }
    if !shown {
        return;
    }
    if let Some(key) = written.key {
        state.doc_key = Some(key);
    }
    if selection.is_some() && state.selection == selection {
        state.selection = None;
    }
    // Renders already under way show the old file.
    for renders in [&mut state.pending, &mut state.thumb_pending] {
        renders.retain(|tile, pending| {
            let old = pages.contains(&tile.0);
            if old {
                pending.cancel.store(true, Ordering::Relaxed);
            }
            !old
        });
    }
    for &page in pages {
        state.cache.mark_stale(page);
        // Out of date until the new render lists them again.
        state.marks.remove(&page);
    }
    // Nor may a menu opened meanwhile act on a place from before.
    if matches!(&state.menu_mark, Some((page, _)) if pages.contains(page)) {
        state.menu_mark = None;
    }
}
