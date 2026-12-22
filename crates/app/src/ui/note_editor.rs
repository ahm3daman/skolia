//! Sticky comments and text boxes on screen: the editor popup, and pointing at, reading and
//! dragging the ones a page has.

use std::sync::atomic::{AtomicU64, Ordering};

use eframe::egui::{self, Context, Id, Key, Modifiers, PointerButton, Pos2, Ui};
use engine::{Change, Mark, MarkKind, Rect};
use keymap::ActionId;

use crate::annotations;
use crate::app::State;
use crate::library::Edit;
use crate::selection::Selection;

use super::layout::{screen_rect, PageGeom};
use super::overlays::page_menu;
use super::select::page_point;

/// Where the editor's text is to go.
enum Target {
    /// A new one, its top left here.
    New((f32, f32)),
    Existing(Mark),
}

/// The open comment or text box editor.
pub struct Editor {
    page: u32,
    /// `Comment` or `TextBox`.
    kind: MarkKind,
    page_size: (f32, f32),
    target: Target,
    text: String,
    /// Where on screen its window first shows.
    at: Pos2,
    /// Set until the text field has been given the keyboard.
    focus: bool,
    /// Whether the text field had the keyboard last frame.
    typing: bool,
    /// Tells this editor's window and undo history from every other's.
    serial: u64,
    /// Set while its text is being written into the file.
    pub saving: bool,
}

impl Editor {
    fn new(page: u32, kind: MarkKind, page_size: (f32, f32), target: Target, at: Pos2) -> Self {
        let text = match &target {
            Target::New(_) => String::new(),
            Target::Existing(mark) => mark.text.clone(),
        };
        static OPENED: AtomicU64 = AtomicU64::new(0);
        Self {
            page,
            kind,
            page_size,
            target,
            text,
            at,
            focus: true,
            typing: false,
            serial: OPENED.fetch_add(1, Ordering::Relaxed),
            saving: false,
        }
    }

    fn noun(&self) -> &'static str {
        match self.kind {
            MarkKind::TextBox => "text box",
            _ => "comment",
        }
    }

    /// Whether the text differs from what the file holds.
    fn changed(&self) -> bool {
        let before = match &self.target {
            Target::New(_) => "",
            Target::Existing(mark) => &mark.text,
        };
        self.text.trim_end() != before.trim_end()
    }

    /// Whether closing it now would lose something typed.
    fn unsaved(&self) -> bool {
        self.saving || self.changed()
    }

    /// Another reader's text box: lettering it again would change its font and colour.
    fn read_only(&self) -> bool {
        matches!(&self.target, Target::Existing(mark) if self.kind == MarkKind::TextBox && !mark.ours)
    }

    /// What saving it asks for; `None` when there is nothing to write.
    fn edit(&self) -> Option<Edit> {
        if !self.changed() || self.text.trim().is_empty() || self.read_only() {
            return None;
        }
        let (page_index, page_size) = (self.page, self.page_size);
        let text = self.text.trim_end();
        let letter = |at, replacing| Edit::Letter {
            page_index,
            at,
            page_size,
            text: text.to_owned(),
            replacing,
        };
        Some(match (&self.target, self.kind) {
            (Target::New(at), MarkKind::TextBox) => letter(*at, None),
            (Target::New(at), _) => Edit::Ready(Change::AddNote(annot::note(
                page_index, *at, page_size, text,
            ))),
            (Target::Existing(mark), MarkKind::TextBox) => {
                let &(left, _, _, top) = mark.rects.first()?;
                letter((left, top), Some(mark.clone()))
            }
            (Target::Existing(mark), _) => Edit::Ready(Change::EditNote {
                page_index,
                mark: mark.clone(),
                text: text.to_owned(),
            }),
        })
    }
}

/// A comment or text box being dragged.
pub struct Drag {
    page: u32,
    mark: Mark,
    /// The page point it was taken hold of at.
    from: (f32, f32),
}

/// Whether something typed would be lost by going elsewhere; says so if it would.
pub fn hold(state: &mut State) -> bool {
    let Some(editor) = state.editor.as_ref().filter(|editor| editor.unsaved()) else {
        return false;
    };
    state.save_error = Some(held(editor));
    true
}

/// What `hold` says, so that cancelling can take it back.
fn held(editor: &Editor) -> String {
    format!("Save or cancel the {} first.", editor.noun())
}

/// Opens the editor, unless one is open with something typed in it, or another document is on
/// its way and would take the editor with it.
fn open(state: &mut State, editor: Editor) {
    if !state.opening && !hold(state) {
        state.editor = Some(editor);
    }
}

/// An editor for a new comment or text box with its top left at page point `at`.
pub(super) fn open_new(
    state: &mut State,
    kind: MarkKind,
    page: u32,
    page_size: (f32, f32),
    at: (f32, f32),
    screen: Pos2,
) {
    open(
        state,
        Editor::new(page, kind, page_size, Target::New(at), screen),
    );
}

/// An editor for a comment or text box the page has.
pub(super) fn open_existing(
    state: &mut State,
    page: u32,
    page_size: (f32, f32),
    mark: Mark,
    screen: Pos2,
) {
    // Until the change in hand is written, `mark` may be where it was, not where it is.
    if state.changing {
        return;
    }
    let kind = mark.kind;
    let editor = Editor::new(page, kind, page_size, Target::Existing(mark), screen);
    open(state, editor);
}

/// A new sticky comment at the end of `selection`.
pub(super) fn comment_on(ctx: &Context, state: &mut State, selection: Selection) {
    let page = selection.end().0;
    let Some(chars) = state.text.get(&page) else {
        return;
    };
    let selected = &chars[selection.range_on(page, chars.len())];
    let Some(last) = selected.iter().rev().find_map(|c| c.rect) else {
        return;
    };
    let contents = state.opened.as_ref().and_then(|o| o.doc.as_ref().ok());
    let Some(&size) = contents.and_then(|(_, sizes, _)| sizes.get(page as usize)) else {
        return;
    };
    let screen = ctx.input(|i| i.pointer.latest_pos());
    let screen = screen.unwrap_or_else(|| ctx.screen_rect().center());
    open_new(
        state,
        MarkKind::Comment,
        page,
        size,
        (last.2, last.3),
        screen,
    );
}

/// Paints the editor and handles its keys. Call before the panes so those keys win.
pub fn show(ctx: &Context, state: &mut State) {
    if ctx.input(|i| i.viewport().close_requested()) && hold(state) {
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
    }
    let changing = state.changing;
    let Some(editor) = &mut state.editor else {
        let escape = |i: &mut egui::InputState| i.consume_key(Modifiers::NONE, Key::Escape);
        if state.tool.is_some() && ctx.input_mut(escape) {
            state.tool = None;
        }
        return;
    };

    // Taken before the text field sees them. Escape pressed elsewhere (the find bar, a menu)
    // must not throw typed words away.
    let escape = editor.typing || !editor.unsaved();
    let (mut save, mut cancel) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::CTRL, Key::Enter),
            escape && i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    let mut delete = false;
    let title = match editor.kind {
        MarkKind::TextBox => ActionId::AddTextBox.label(),
        _ => ActionId::Comment.label(),
    };
    let id = Id::new(("note_editor", editor.serial));
    let read_only = editor.read_only();
    let can_save = !editor.saving && !changing && !editor.text.trim().is_empty();
    egui::Window::new(title)
        .id(id)
        .default_pos(editor.at + egui::vec2(8.0, 8.0))
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            if read_only {
                ui.label("Made in another program: it can be moved or removed.");
            }
            // A `&str` can be read and copied from, not typed into.
            let response = if read_only || editor.saving {
                field(ui, id, &mut editor.text.as_str())
            } else {
                field(ui, id, &mut editor.text)
            };
            if std::mem::take(&mut editor.focus) {
                response.request_focus();
            }
            editor.typing = response.has_focus();
            ui.horizontal(|ui| {
                let button = |ui: &mut Ui, enabled, action: ActionId| {
                    let button = egui::Button::new(action.label());
                    let response = ui.add_enabled(enabled, button);
                    match action.default_shortcut() {
                        "" => response.clicked(),
                        keys => response.on_hover_text(keys).clicked(),
                    }
                };
                if !read_only {
                    save |= button(ui, can_save, ActionId::SaveNote);
                }
                cancel |= button(ui, !editor.saving, ActionId::CancelNote);
                if matches!(editor.target, Target::Existing(_)) {
                    delete = button(ui, !editor.saving && !changing, ActionId::DeleteNote);
                }
                if editor.saving {
                    ui.spinner();
                }
            });
        });

    if editor.saving {
        return;
    }
    if delete {
        let (page, editor) = (editor.page, state.editor.take());
        if let Some(Target::Existing(mark)) = editor.map(|e| e.target) {
            annotations::remove(state, page, mark);
        }
    } else if cancel || (save && !editor.changed()) {
        if state.save_error == Some(held(editor)) {
            state.save_error = None;
        }
        state.editor = None;
    } else if save && !changing {
        if let Some(edit) = editor.edit() {
            let sent = annotations::save_note(state, edit);
            if let Some(editor) = &mut state.editor {
                editor.saving = sent;
            }
        }
    }
}

fn field(ui: &mut Ui, window: Id, text: &mut dyn egui::TextBuffer) -> egui::Response {
    let field = egui::TextEdit::multiline(text)
        .id(window.with("text"))
        .desired_rows(4)
        .desired_width(260.0);
    ui.add(field)
}

/// `rect` carried as far as the pointer has gone from `from` to `to`, kept on the page.
fn moved(rect: Rect, from: (f32, f32), to: (f32, f32), page: (f32, f32)) -> Rect {
    let top_left = (rect.0 + to.0 - from.0, rect.3 + to.1 - from.1);
    annot::placed(top_left, (rect.2 - rect.0, rect.3 - rect.1), page)
}

/// Makes the page's comments and text boxes respond: hover to read, click to edit, drag to move.
pub(super) fn on_page(ui: &Ui, state: &mut State, page: u32, geom: &PageGeom) {
    let Some(marks) = state.marks.get(&page) else {
        return;
    };
    // Cloned so the menu can change `state`; a page has few of these.
    let notes: Vec<Mark> = marks
        .iter()
        .filter(|mark| mark.kind != MarkKind::Highlight)
        .cloned()
        .collect();
    for mark in notes {
        let Some(&rect) = mark.rects.first() else {
            continue;
        };
        let id = ui.id().with(("note", page, mark.index));
        let mut response = ui
            .interact(screen_rect(geom, rect), id, egui::Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let quiet = state.drag.is_none() && state.editor.is_none();
        if mark.kind == MarkKind::Comment && !mark.text.is_empty() && quiet {
            response = response.on_hover_text(&mark.text);
        }
        page_menu(&response, state, page, geom);

        let (press, pointer) = ui.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos()));
        if response.clicked() {
            if let Some(screen) = response.interact_pointer_pos() {
                open_existing(state, page, geom.size, mark.clone(), screen);
            }
        }
        if response.drag_started_by(PointerButton::Primary) && !annotations::busy(state) {
            state.drag = press.map(|press| Drag {
                page,
                mark: mark.clone(),
                from: page_point(geom, press),
            });
        }
        let held = state.drag.as_ref();
        let Some(drag) = held.filter(|d| d.page == page && d.mark == mark) else {
            continue;
        };
        let Some(pointer) = pointer else { continue };
        let to = moved(rect, drag.from, page_point(geom, pointer), geom.size);
        if response.drag_stopped() {
            state.drag = None;
            // A shaky click is not a move.
            if (to.0 - rect.0).abs() + (to.1 - rect.1).abs() > 1.0 {
                annotations::move_to(state, page, mark, to);
            }
        } else {
            let outline = ui.visuals().selection.stroke.color;
            ui.painter()
                .rect_stroke(screen_rect(geom, to), 0.0, (1.0, outline));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(kind: MarkKind, ours: bool) -> Mark {
        Mark {
            index: 0,
            kind,
            rects: vec![(10.0, 20.0, 30.0, 40.0)],
            text: "said".into(),
            ours,
        }
    }

    fn editor(kind: MarkKind, target: Target) -> Editor {
        Editor::new(0, kind, (200.0, 260.0), target, Pos2::ZERO)
    }

    #[test]
    fn only_typed_text_is_unsaved() {
        let mut new = editor(MarkKind::Comment, Target::New((1.0, 2.0)));
        assert!(!new.unsaved() && new.edit().is_none());
        new.text = " \n".into();
        assert!(!new.unsaved() && new.edit().is_none());
        new.text = "typed".into();
        assert!(new.unsaved());
        assert!(matches!(
            new.edit(),
            Some(Edit::Ready(Change::AddNote(note))) if note.text == "typed"
        ));

        let mut old = editor(
            MarkKind::Comment,
            Target::Existing(mark(MarkKind::Comment, false)),
        );
        assert!(!old.unsaved() && old.edit().is_none());
        old.text.push_str(" more");
        assert!(matches!(
            old.edit(),
            Some(Edit::Ready(Change::EditNote { .. }))
        ));
    }

    #[test]
    fn a_text_box_is_lettered_again_where_it_is_unless_another_reader_made_it() {
        let target = |ours| Target::Existing(mark(MarkKind::TextBox, ours));
        let mut ours = editor(MarkKind::TextBox, target(true));
        ours.text = "new".into();
        assert!(matches!(
            ours.edit(),
            Some(Edit::Letter { at, replacing: Some(_), .. }) if at == (10.0, 40.0)
        ));
        let mut theirs = editor(MarkKind::TextBox, target(false));
        theirs.text = "new".into();
        assert!(theirs.read_only() && theirs.edit().is_none());
    }

    #[test]
    fn a_dragged_box_keeps_its_size_and_stays_on_the_page() {
        let rect = (10.0, 20.0, 30.0, 40.0);
        let page = (200.0, 260.0);
        assert_eq!(
            moved(rect, (15.0, 25.0), (25.0, 55.0), page),
            (20.0, 50.0, 40.0, 70.0)
        );
        assert_eq!(
            moved(rect, (15.0, 25.0), (999.0, -999.0), page),
            (180.0, 0.0, 200.0, 20.0)
        );
    }
}
