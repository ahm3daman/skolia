//! Which side of a split window is in use, and keeping the keyboard where it is on Ctrl+Tab.

use eframe::egui::{Context, Event, Id, Key, LayerId, Modifiers, Pos2, TouchPhase};
use egui_dock::DockState;

use super::{in_front, show_tab, Pane};
use crate::app::{SideAsk, State};
use crate::ui::note_editor;

/// Stops egui also moving the keyboard focus on Ctrl+Tab, which would leave the brush keys dead.
/// Call before anything that can take focus.
pub fn keep_focus(ctx: &Context) {
    if !ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::Tab)) {
        return;
    }
    let nothing = Id::new("ctrl_tab");
    ctx.memory_mut(|memory| {
        let was = memory.focused();
        if let Some(id) = was {
            memory.surrender_focus(id);
        }
        // The first widget to ask takes the Tab, so ask with one that is not there. With Shift,
        // egui hands the focus to the last widget that asked before, so drop whichever has it.
        memory.interested_in_focus(nothing);
        if let Some(id) = memory.focused() {
            memory.surrender_focus(id);
        }
        if let Some(id) = was {
            memory.request_focus(id);
        }
    });
}

/// Whether the pointer has gone down on the other side's pages this frame, or the pen's eraser
/// swept over them: that side is then the one in use.
fn turned_to_other(ctx: &Context, state: &State) -> bool {
    let other = state.other.as_ref().and_then(|other| other.view.shown);
    // A second touch while something is drawn, as the palm's, is not a turn to the other side.
    let Some(area) = other.filter(|_| state.ink.live.is_none()) else {
        return false;
    };
    let mut at: Vec<Pos2> = ctx.input(|i| {
        let pressed = i.events.iter().filter_map(|event| match event {
            Event::PointerButton {
                pos, pressed: true, ..
            } => Some(*pos),
            Event::Touch {
                phase: TouchPhase::Start,
                pos,
                ..
            } => Some(*pos),
            _ => None,
        });
        pressed.collect()
    });
    at.extend(state.ink.pen.swept.iter().map(|&(_, to)| to));
    // Not on a window or menu that floats over it.
    let pages = |at| {
        ctx.layer_id_at(at)
            .is_none_or(|l| l == LayerId::background())
    };
    at.into_iter().any(|at| area.contains(at) && pages(at))
}

/// Settles which side is in use, from its keys and from where the pointer went down. Call before
/// anything that takes keys or the pointer for a document.
pub fn choose_side(ctx: &Context, dock: &mut DockState<Pane>, state: &mut State) {
    let (split, other) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::CTRL, Key::Backslash),
            i.consume_key(Modifiers::NONE, Key::F6),
        )
    });
    if split {
        state.side_ask = Some(SideAsk::Split);
    } else if other {
        state.side_ask = Some(SideAsk::Other);
    }
    let was = state.view.id;
    state.answer_side_ask();
    if state.view.id != was {
        show_tab(dock, Pane::View(state.view.id));
        // Or what is typed next would still go into the find box of the side left.
        ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        note_editor::take_keyboard(state);
    }
    let front = in_front(dock, &Pane::View(state.view.id));
    let hidden = matches!(front, Some(Pane::View(id)) if id != state.view.id);
    if hidden || turned_to_other(ctx, state) {
        state.use_other();
    }
}
