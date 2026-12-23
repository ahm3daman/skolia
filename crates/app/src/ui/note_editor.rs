//! The editor popup of a comment or text box; `note_boxes` has what happens on the page.

mod comment;

use std::sync::atomic::{AtomicU64, Ordering};

use eframe::egui::{self, Context, Id, Key, Modifiers, Pos2, Ui};
use engine::{Change, Highlight, Mark, MarkKind, Rect};
use keymap::ActionId;

use crate::annotations;
use crate::app::State;
use crate::library::Edit;

pub(super) use comment::{comment_on, on_words};

/// Where the editor's text is to go.
enum Target {
    /// A new text box, its top left here; one dragged out also has a width and height.
    New((f32, f32), Option<(f32, f32)>),
    /// A new comment, on these words.
    Selection(Vec<Highlight>),
    Existing(Mark),
}

/// The open comment or text box editor.
pub struct Editor {
    page: u32,
    /// `TextBox`, or for a comment `Highlight` (on words) or `Comment` (a sticky note).
    kind: MarkKind,
    page_size: (f32, f32),
    target: Target,
    text: String,
    /// Where on screen its window first shows.
    at: Pos2,
    /// A comment's place beside what it is about, and where the line joining them starts.
    beside: Option<(Pos2, Pos2)>,
    /// Where its window was last painted.
    shown: Option<egui::Rect>,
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
            Target::Existing(mark) => mark.text.clone(),
            _ => String::new(),
        };
        static OPENED: AtomicU64 = AtomicU64::new(0);
        Self {
            page,
            kind,
            page_size,
            target,
            text,
            at,
            beside: None,
            shown: None,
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

    /// The rectangle dragged out on `page` for the text box being typed, to keep on screen.
    pub(super) fn drawn(&self, page: u32) -> Option<Rect> {
        match self.target {
            Target::New((left, top), Some((width, height))) if self.page == page => {
                Some((left, top - height, left + width, top))
            }
            _ => None,
        }
    }

    /// Whether the text differs from what the file holds.
    fn changed(&self) -> bool {
        let before = match &self.target {
            Target::Existing(mark) => &mark.text,
            _ => "",
        };
        self.text.trim_end() != before.trim_end()
    }

    /// Whether there is something to write: words, or a highlight's comment being emptied.
    fn writable(&self) -> bool {
        !self.text.trim().is_empty() || self.commented()
    }

    /// Whether it is on a highlight that has a comment in the file.
    fn commented(&self) -> bool {
        matches!(&self.target, Target::Existing(mark) if mark.kind == MarkKind::Highlight && !mark.text.is_empty())
    }

    /// Whether this is a comment being read, to be put away by a click elsewhere.
    pub(super) fn idle_comment(&self) -> bool {
        self.kind != MarkKind::TextBox && !self.unsaved()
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
        if !self.changed() || !self.writable() || self.read_only() {
            return None;
        }
        let (page_index, page_size) = (self.page, self.page_size);
        let text = self.text.trim_end();
        let letter = |at, size, replacing| Edit::Letter {
            page_index,
            at,
            page_size,
            text: text.to_owned(),
            size,
            keep_bottom: false,
            replacing,
        };
        Some(match (&self.target, self.kind) {
            (Target::New(at, size), _) => letter(*at, *size, None),
            (Target::Selection(highlights), _) => {
                let note = |h: &Highlight| Highlight {
                    note: text.to_owned(),
                    ..h.clone()
                };
                Edit::Ready(Change::Add(highlights.iter().map(note).collect()))
            }
            (Target::Existing(mark), MarkKind::TextBox) => {
                let &(left, _, _, top) = mark.rects.first()?;
                letter((left, top), None, Some(mark.clone()))
            }
            (Target::Existing(mark), _) => Edit::Ready(Change::EditNote {
                page_index,
                mark: mark.clone(),
                text: text.to_owned(),
            }),
        })
    }
}

/// Whether something typed would be lost by going elsewhere; says so if it would.
pub fn hold(state: &mut State) -> bool {
    let Some(editor) = state.doc.editor.as_ref().filter(|editor| editor.unsaved()) else {
        return false;
    };
    let held = held(editor);
    annotations::say(state, held);
    true
}

/// Closes the editor and takes down what `hold` said about it.
pub fn close(state: &mut State) -> Option<Editor> {
    let editor = state.doc.editor.take()?;
    annotations::unsay(state, &held(&editor));
    Some(editor)
}

/// What `hold` says, so that cancelling can take it back.
fn held(editor: &Editor) -> String {
    format!("Save or cancel the {} first.", editor.noun())
}

/// Opens the editor, unless one is open with something typed in it, or another document is on
/// its way and would take the editor with it. Says whether it did.
fn open(state: &mut State, editor: Editor) -> bool {
    let free = !state.view.opening && !hold(state);
    if free {
        // Opening it was a click elsewhere, for a rectangle waiting for its colour.
        state.view.area = None;
        close(state);
        state.doc.editor = Some(editor);
    }
    free
}

/// An editor for a new text box with its top left at page point `at`, of `size` if one was
/// dragged out.
pub(super) fn open_new(
    state: &mut State,
    page: u32,
    page_size: (f32, f32),
    at: (f32, f32),
    size: Option<(f32, f32)>,
    screen: Pos2,
) {
    let target = Target::New(at, size);
    let editor = Editor::new(page, MarkKind::TextBox, page_size, target, screen);
    open(state, editor);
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
    if state.doc.changing {
        return;
    }
    let kind = mark.kind;
    let editor = Editor::new(page, kind, page_size, Target::Existing(mark), screen);
    open(state, editor);
}

/// Paints the editor and handles its keys. Call before the panes so those keys win.
pub fn show(ctx: &Context, state: &mut State) {
    if ctx.input(|i| i.viewport().close_requested()) && hold(state) {
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
    }
    let changing = state.doc.changing;
    let Some(editor) = &mut state.doc.editor else {
        let escape = |i: &mut egui::InputState| i.consume_key(Modifiers::NONE, Key::Escape);
        let armed = state.tool.is_some()
            || state.ink.held.is_some()
            || state.view.drag.is_some()
            || state.view.area.is_some();
        if armed && ctx.input_mut(escape) {
            state.ink.hold(&mut state.doc.ink, None);
            state.tool = None;
            state.view.drag = None;
            state.view.area = None;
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
    // A comment's box has no title and stays beside its words.
    let comment = editor.kind != MarkKind::TextBox;
    let id = Id::new(("note_editor", editor.serial));
    let read_only = editor.read_only();
    let can_save = !editor.saving && !changing && editor.writable();
    let deletable = matches!(editor.target, Target::Existing(_))
        && (editor.kind != MarkKind::Highlight || editor.commented());
    let window = egui::Window::new(ActionId::AddTextBox.label())
        .id(id)
        .title_bar(!comment)
        .movable(!comment)
        .collapsible(false)
        .resizable(false);
    let window = match editor.beside {
        Some((at, _)) => window.fixed_pos(at),
        None => window.default_pos(editor.at + egui::vec2(8.0, 8.0)),
    };
    let shown = window.show(ctx, |ui| {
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
            if deletable {
                delete = button(ui, !editor.saving && !changing, ActionId::DeleteNote);
            }
            if editor.saving {
                ui.spinner();
            }
        });
    });
    if let Some(shown) = shown {
        editor.shown = Some(shown.response.rect);
        // A comment only being read is put away by a click anywhere else.
        cancel |= editor.idle_comment() && shown.response.clicked_elsewhere();
    }

    if editor.saving {
        return;
    }
    if delete {
        let (page, editor) = (editor.page, close(state));
        if let Some(Target::Existing(mark)) = editor.map(|e| e.target) {
            annotations::remove(state, page, mark);
        }
    } else if cancel || (save && !editor.changed()) {
        close(state);
    } else if save && !changing {
        if let Some(edit) = editor.edit() {
            let sent = annotations::save_note(state, edit);
            if let Some(editor) = &mut state.doc.editor {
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
    // A long one scrolls, so the buttons stay on screen.
    let scrolled = egui::ScrollArea::vertical().max_height(160.0);
    scrolled.show(ui, |ui| ui.add(field)).inner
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
        let words = annot::highlight(0, &[(10.0, 20.0, 30.0, 30.0)], annot::COMMENT_TINT);
        let target = Target::Selection(words.into_iter().collect());
        let mut new = editor(MarkKind::Highlight, target);
        assert!(!new.unsaved() && new.edit().is_none());
        new.text = " \n".into();
        assert!(!new.unsaved() && new.edit().is_none());
        new.text = "typed".into();
        assert!(new.unsaved());
        assert!(matches!(
            new.edit(),
            Some(Edit::Ready(Change::Add(on))) if on[0].note == "typed"
        ));

        // Emptying a highlight's comment takes it off; an emptied sticky note is not written.
        for (kind, written) in [(MarkKind::Highlight, true), (MarkKind::Comment, false)] {
            let mut old = editor(kind, Target::Existing(mark(kind, true)));
            old.text.clear();
            assert_eq!(old.edit().is_some(), written, "{kind:?}");
        }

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
}
