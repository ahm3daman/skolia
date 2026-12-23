//! Ctrl+L: the library window. Every file opened before, narrowed by folder, tag or a search
//! of titles, file names and side notes; the selected one can be filed and tagged.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Context, Key, Modifiers, TextWrapMode, Ui};
use keymap::ActionId;
use notes::{Entry, Listing, Query};

use super::quick_open::file_name;
use super::{note_editor, selection_bar};
use crate::app::State;

const MAX_HITS: usize = 3;

/// The open window.
#[derive(Default)]
pub struct LibraryView {
    query: Query,
    /// `None` until the library worker first answers.
    pub listing: Option<Listing>,
    selected: Option<PathBuf>,
    /// What is typed for the selected file.
    folder: String,
    tags: String,
    /// The search field is to be focused.
    focus: bool,
}

/// What a click in the window asks for.
enum Asked {
    Open(PathBuf, Option<u32>),
    Forget(PathBuf),
}

/// Opens the window, or closes it if it is open.
pub fn toggle(state: &mut State) {
    state.library_view = match state.library_view {
        Some(_) => None,
        None => {
            state.quick_open = None;
            state.library.request_listing(Query::default());
            Some(LibraryView {
                focus: true,
                ..Default::default()
            })
        }
    };
}

/// Handles Ctrl+L and paints the window when it is open. Call before the other panes so its
/// Esc wins.
pub fn show(ctx: &Context, state: &mut State) {
    if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::L)) {
        toggle(state);
    }
    let Some(view) = &mut state.library_view else {
        return;
    };
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        state.library_view = None;
        return;
    }

    let screen = ctx.screen_rect().size();
    let size = egui::vec2(
        (screen.x - 60.0).clamp(300.0, 720.0),
        (screen.y - 100.0).clamp(200.0, 520.0),
    );
    let mut open = true;
    let mut asked = None;
    let mut ask_again = false;
    let mut label = None;
    egui::Window::new(ActionId::Library.label())
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_height(size.y);
            let search = ui.add(
                egui::TextEdit::singleline(&mut view.query.text)
                    .hint_text(ActionId::LibrarySearch.label())
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut view.focus) {
                search.request_focus();
            }
            ask_again |= search.changed();
            let Some(listing) = &view.listing else {
                ui.label("Loading…");
                return;
            };
            ui.separator();
            let height = ui.available_height();
            ui.horizontal_top(|ui| {
                ui.allocate_ui(egui::vec2(150.0, height), |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(150.0);
                        egui::ScrollArea::vertical()
                            .id_salt("library_labels")
                            .show(ui, |ui| ask_again |= labels(ui, listing, &mut view.query));
                    });
                });
                ui.separator();
                ui.vertical(|ui| {
                    let chosen = view.selected.as_ref();
                    let chosen = listing.entries.iter().find(|e| Some(&e.path) == chosen);
                    // The list takes what the selected file's fields leave.
                    let fields = if chosen.is_some() { 90.0 } else { 0.0 };
                    let mut select = None;
                    egui::ScrollArea::vertical()
                        .id_salt("library_entries")
                        .max_height(ui.available_height() - fields)
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            if listing.entries.is_empty() {
                                ui.label("Nothing here. Files appear once you have opened them.");
                            }
                            for entry in &listing.entries {
                                let marked = view.selected.as_ref() == Some(&entry.path);
                                row(ui, entry, marked, &mut select, &mut asked);
                            }
                        });
                    if let Some(entry) = chosen {
                        ui.separator();
                        let typed = (&mut view.folder, &mut view.tags);
                        let changed = details(ui, entry, typed, &mut asked, &mut ask_again);
                        if changed {
                            label =
                                Some((entry.path.clone(), view.folder.clone(), view.tags.clone()));
                        }
                    }
                    if let Some(entry) = select {
                        view.selected = Some(entry.0);
                        view.folder = entry.1;
                        view.tags = entry.2;
                    }
                });
            });
        });

    if let Some((path, folder, tags)) = label {
        state.library.label(path, folder, tags);
    }
    match asked {
        Some(Asked::Open(path, page)) => open_file(state, path, page),
        Some(Asked::Forget(path)) => {
            state.library.forget(path);
            view.selected = None;
            ask_again = true;
        }
        None => {}
    }
    if !open {
        state.library_view = None;
    } else if let Some(view) = state.library_view.as_ref().filter(|_| ask_again) {
        state.library.request_listing(view.query.clone());
    }
}

/// The folders and tags; true if one was picked.
fn labels(ui: &mut Ui, listing: &Listing, query: &mut Query) -> bool {
    let mut picked = false;
    let all = query.folder.is_none() && query.tag.is_none();
    if ui
        .selectable_label(all, ActionId::LibraryAll.label())
        .clicked()
    {
        (query.folder, query.tag) = (None, None);
        picked = true;
    }
    for (heading, names, chosen) in [
        ("Folders", &listing.folders, &mut query.folder),
        ("Tags", &listing.tags, &mut query.tag),
    ] {
        if names.is_empty() {
            continue;
        }
        ui.add_space(6.0);
        ui.weak(heading);
        for name in names {
            let on = chosen.as_ref() == Some(name);
            let button = egui::SelectableLabel::new(on, name.as_str());
            if ui.add(button).clicked() {
                *chosen = (!on).then(|| name.clone());
                picked = true;
            }
        }
    }
    picked
}

/// What a file is called in the list.
fn title(entry: &Entry) -> String {
    if entry.title.is_empty() {
        file_name(&entry.path)
    } else {
        entry.title.clone()
    }
}

type Selected = Option<(PathBuf, String, String)>;

fn row(ui: &mut Ui, entry: &Entry, marked: bool, select: &mut Selected, asked: &mut Option<Asked>) {
    let row = ui
        .add(egui::SelectableLabel::new(marked, title(entry)))
        .on_hover_text(entry.path.to_string_lossy());
    if row.clicked() {
        *select = Some((entry.path.clone(), entry.folder.clone(), entry.tags.clone()));
    }
    if row.double_clicked() && !entry.missing {
        *asked = Some(Asked::Open(entry.path.clone(), None));
    }
    let mut about = file_name(&entry.path);
    for part in [&entry.folder, &entry.tags] {
        if !part.is_empty() {
            about = format!("{about}  ·  {part}");
        }
    }
    ui.horizontal(|ui| {
        if entry.missing {
            ui.colored_label(ui.visuals().warn_fg_color, "missing");
        }
        ui.add(egui::Label::new(egui::RichText::new(about).weak()).truncate());
    });
    for hit in entry.hits.iter().take(MAX_HITS) {
        let text = format!("p. {}  {}", hit.page + 1, hit.snippet);
        let button = egui::Button::new(text)
            .frame(false)
            .wrap_mode(TextWrapMode::Truncate);
        if ui.add_enabled(!entry.missing, button).clicked() {
            *asked = Some(Asked::Open(entry.path.clone(), Some(hit.page)));
        }
    }
    if entry.hits.len() > MAX_HITS {
        ui.weak(format!("and {} more notes", entry.hits.len() - MAX_HITS));
    }
    ui.add_space(4.0);
}

/// The selected file's folder, tags and buttons; true if the folder or tags were typed in.
fn details(
    ui: &mut Ui,
    entry: &Entry,
    (folder, tags): (&mut String, &mut String),
    asked: &mut Option<Asked>,
    ask_again: &mut bool,
) -> bool {
    let mut changed = false;
    for (action, text) in [
        (ActionId::LibraryFolder, folder),
        (ActionId::LibraryTags, tags),
    ] {
        let field = egui::TextEdit::singleline(text)
            // Per file, so that the cursor and undo of one are not another's.
            .id_salt((action.label(), &entry.path))
            .hint_text(action.label())
            .desired_width(f32::INFINITY);
        let field = ui.add(field);
        // Kept as typed, so that nothing is lost by closing; listed again once done.
        changed |= field.changed();
        *ask_again |= field.lost_focus();
    }
    ui.horizontal(|ui| {
        let open = egui::Button::new(ActionId::LibraryOpen.label());
        if ui.add_enabled(!entry.missing, open).clicked() {
            *asked = Some(Asked::Open(entry.path.clone(), None));
        }
        if entry.missing && ui.button(ActionId::LibraryRemove.label()).clicked() {
            *asked = Some(Asked::Forget(entry.path.clone()));
        }
    });
    changed
}

/// Shows the file, at `page` if given, and closes the window.
fn open_file(state: &mut State, path: PathBuf, page: Option<u32>) {
    if is_shown(state, &path) {
        state.view.jump_to_page = page.or(state.view.jump_to_page);
    } else {
        // Opening another file would drop what is typed in the editor.
        if note_editor::hold(state) {
            return;
        }
        // Stop a running search, or the new document queues behind it.
        state.view.search.close();
        selection_bar::drop_pending(state);
        state.open_file(path.clone());
        // After `open_file`, which drops any page asked for before.
        state.view.open_at = page.map(|page| (path, page));
        note_editor::close(state);
    }
    state.library_view = None;
}

fn is_shown(state: &State, path: &Path) -> bool {
    let opened = state.doc.opened.as_ref().filter(|o| o.doc.is_ok());
    // Windows paths ignore case, and a file named on the command line may be spelled otherwise.
    let spelled = |p: &Path| p.to_string_lossy().to_lowercase();
    opened.is_some_and(|o| spelled(&o.path) == spelled(path))
}
