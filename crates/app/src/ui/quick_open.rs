//! Ctrl+P: fuzzy-find a file opened before and open it.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Context, Key, Modifiers};

use super::{note_editor, selection_bar};
use crate::app::State;

const MAX_SHOWN: usize = 10;

/// The open palette.
#[derive(Default)]
pub struct QuickOpen {
    query: String,
    /// Most recent first; `None` until the library worker answers.
    pub files: Option<Vec<PathBuf>>,
    selected: usize,
}

/// Where in `text` the last of `query`'s characters is reached, matching them in order and
/// ignoring case (lower is better); `None` if they don't all appear.
fn score(query: &str, text: &str) -> Option<usize> {
    let mut wanted = query.chars().flat_map(char::to_lowercase).peekable();
    let mut end = 0;
    for (i, c) in text.chars().flat_map(char::to_lowercase).enumerate() {
        if wanted.next_if_eq(&c).is_some() {
            end = i;
        }
    }
    if wanted.peek().is_some() {
        return None;
    }
    Some(end)
}

pub fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// The files matching `query`: name matches before folder matches, recency breaking ties.
fn matches<'a>(query: &str, files: &'a [PathBuf]) -> Vec<&'a PathBuf> {
    let mut found: Vec<_> = files
        .iter()
        .filter_map(|path| {
            let rank = match score(query, &file_name(path)) {
                Some(score) => (0, score),
                None => (1, score(query, &path.to_string_lossy())?),
            };
            Some((rank, path))
        })
        .collect();
    found.sort_by_key(|&(rank, _)| rank);
    found.into_iter().map(|(_, path)| path).collect()
}

/// Handles Ctrl+P and paints the palette when it is open. Call before the other panes so its
/// keys win.
pub fn show(ctx: &Context, state: &mut State) {
    // Opening another file would drop what is typed in the editor.
    if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::P)) && !note_editor::hold(state) {
        state.quick_open = match state.quick_open {
            Some(_) => None,
            None => {
                state.library_view = None;
                state.library.request_recent();
                Some(QuickOpen::default())
            }
        };
    }
    let Some(palette) = &mut state.quick_open else {
        return;
    };
    let (up, down, enter, escape) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });

    let mut chosen = None;
    egui::Window::new(keymap::ActionId::QuickOpen.label())
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 60.0])
        .default_width(420.0)
        .show(ctx, |ui| {
            let input =
                ui.add(egui::TextEdit::singleline(&mut palette.query).desired_width(f32::INFINITY));
            input.request_focus();
            if input.changed() {
                palette.selected = 0;
            }

            let Some(files) = &palette.files else {
                ui.label("Loading…");
                return;
            };
            let found = matches(&palette.query, files);
            let shown = found.len().min(MAX_SHOWN);
            if down {
                palette.selected += 1;
            }
            if up {
                palette.selected = palette.selected.saturating_sub(1);
            }
            palette.selected = palette.selected.min(shown.saturating_sub(1));

            if shown == 0 {
                ui.label("No matching file opened before.");
            }
            for (i, path) in found.iter().take(MAX_SHOWN).enumerate() {
                let row = ui
                    .selectable_label(i == palette.selected, file_name(path))
                    .on_hover_text(path.to_string_lossy());
                if row.clicked() || (enter && i == palette.selected) {
                    chosen = Some((*path).clone());
                }
            }
        });

    if let Some(path) = chosen {
        // The other side may have come into use since Ctrl+P, with something typed there.
        if note_editor::hold(state) {
            state.quick_open = None;
            return;
        }
        // Stop a running search, or the new document queues behind it.
        state.view.search.close();
        selection_bar::drop_pending(state);
        state.open_file(path);
        // Unchanged, or it would have been held; nothing typed into it now would survive.
        note_editor::close(state);
        state.quick_open = None;
    } else if escape {
        state.quick_open = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn letters_match_in_order_ignoring_case() {
        let files = files(&["Attention Is All You Need.pdf", "linear algebra.pdf"]);
        assert_eq!(matches("aiayn", &files), [&files[0]]);
        assert!(matches("zzz", &files).is_empty());
    }

    #[test]
    fn an_empty_query_keeps_recency_order() {
        let files = files(&["b.pdf", "a.pdf"]);
        assert_eq!(matches("", &files), [&files[0], &files[1]]);
    }

    #[test]
    fn tighter_name_matches_come_first_and_folder_matches_last() {
        let files = files(&["graph/notes.pdf", "g-r-a-p-h.pdf", "graph theory.pdf"]);
        assert_eq!(matches("graph", &files), [&files[2], &files[1], &files[0]]);
    }
}
