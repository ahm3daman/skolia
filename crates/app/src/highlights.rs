//! Highlighting the selection: from characters to a save request, and what follows the reply.

use std::sync::atomic::Ordering;

use engine::{DocHandle, Highlight};

use crate::app::State;
use crate::library::{Highlighting, Written};
use crate::selection::{self, Selection};

/// Asks for `selection` to be highlighted in the palette's `slot` (from 0) and saved. The pages
/// of the selection must all be in `state.text`.
pub fn start(state: &mut State, doc: DocHandle, selection: Selection, slot: usize) {
    let Some(color) = state.palette.get(slot).map(|entry| entry.rgb) else {
        return;
    };
    // A held key repeats, and a second colour on top could not be removed yet.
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
    let (Some(key), Some(opened)) = (&state.doc_key, &state.opened) else {
        state.save_error = Some("Highlight not saved: the file could not be read.".into());
        return;
    };
    state.saving = Some(selection);
    state.library.highlight(Highlighting {
        doc,
        path: opened.path.clone(),
        key: key.clone(),
        highlights,
        selection,
    });
}

/// A save has finished: what it wrote, or why it wrote nothing.
pub fn finished(
    state: &mut State,
    doc: DocHandle,
    selection: Selection,
    pages: &[u32],
    written: Result<Written, String>,
) {
    state.saving = None;
    let shown = state
        .opened
        .as_ref()
        .and_then(|opened| opened.doc.as_ref().ok())
        .is_some_and(|contents| contents.0 == doc);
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
    if state.selection == Some(selection) {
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
    }
}
