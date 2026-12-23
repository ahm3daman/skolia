//! Lettered marks: `M` and a letter keeps the place on screen, `'` and the letter goes back to it.

use eframe::egui::{self, Align2, Context, Event, Key};
use keymap::ActionId;
use notes::PlaceMark;

use super::layout::compute_layout;
use super::scroll::{anchor_at, LANDS_AT};
use super::select::page_point;
use crate::app::State;
use crate::notes_state::NoteChange;

/// How long a message stays, in seconds.
const SAID_FOR: f64 = 2.5;

/// What a letter is awaited for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Wanted {
    Set,
    Jump,
}

impl Wanted {
    fn action(self) -> ActionId {
        match self {
            Wanted::Set => ActionId::SetMark,
            Wanted::Jump => ActionId::GoToMark,
        }
    }
}

/// Where the keys for marks stand, and what was last said of them.
#[derive(Default)]
pub struct PlaceKeys {
    keys: Keys,
    /// The last message, and when it goes.
    said: Option<(String, f64)>,
}

impl PlaceKeys {
    /// Shows `text` for a moment at the bottom of the window, from the next frame.
    pub fn say(&mut self, ctx: &Context, text: String) {
        self.said = Some((text, ctx.input(|i| i.time) + SAID_FOR));
        ctx.request_repaint();
    }
}

#[derive(Default)]
struct Keys {
    awaiting: Option<Wanted>,
    /// The last key taken, whose repeats while it is held down are taken too.
    taken: Option<Key>,
}

impl Keys {
    /// Removes what is meant for marks from `events`, and returns the letters chosen.
    fn take(&mut self, events: &mut Vec<Event>, may_start: bool) -> Vec<(Wanted, char)> {
        if !may_start {
            self.awaiting = None;
        }
        let mut chosen = Vec::new();
        events.retain(|event| match *event {
            Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } => {
                if !repeat {
                    // Pressed anew: from here its repeats are someone else's.
                    self.taken = None;
                } else if self.taken == Some(key) {
                    return false;
                }
                let wanted = self.awaiting.take();
                let ruler = matches!(key, Key::F7 | Key::ArrowDown | Key::ArrowUp);
                // Another shortcut, which goes on to do its own work.
                if modifiers.ctrl || modifiers.alt || modifiers.command || ruler {
                    return true;
                }
                match wanted {
                    Some(wanted) => chosen.extend(letter(key).map(|letter| (wanted, letter))),
                    None if !may_start || repeat => return true,
                    None => {
                        self.awaiting = match key {
                            Key::M if !modifiers.shift => Some(Wanted::Set),
                            // On some keyboards it takes Shift.
                            Key::Quote => Some(Wanted::Jump),
                            _ => return true,
                        }
                    }
                }
                self.taken = Some(key);
                false
            }
            // The reader has turned to something else.
            Event::PointerButton { pressed: true, .. }
            | Event::WindowFocused(false)
            | Event::Copy
            | Event::Cut
            | Event::Paste(_) => {
                self.awaiting = None;
                true
            }
            _ => true,
        });
        chosen
    }
}

/// The capital a letter key stands for, with Shift or without.
fn letter(key: Key) -> Option<char> {
    let mut name = key.name().chars();
    let first = name.next().filter(char::is_ascii_uppercase)?;
    name.next().is_none().then_some(first)
}

/// Takes the keys for marks, unless something is being typed, and shows what is awaited or was
/// done. Call before anything else that takes keys.
pub fn show(ctx: &Context, state: &mut State) {
    let open = state.doc.handle().is_some();
    let may_start = open && state.library_view.is_none() && !ctx.wants_keyboard_input();
    let now = ctx.input(|i| i.time);
    let chosen = ctx.input_mut(|i| state.place_keys.keys.take(&mut i.events, may_start));
    for (wanted, letter) in chosen {
        let said = match wanted {
            Wanted::Set => set(state, letter),
            Wanted::Jump => jump(state, letter),
        };
        state.place_keys.said = said.map(|said| (said, now + SAID_FOR));
    }

    let marks = &mut state.place_keys;
    marks.said.take_if(|(_, until)| *until <= now);
    let text = match (marks.keys.awaiting, &marks.said) {
        (Some(wanted), _) => format!("{}: press a letter", wanted.action().label()),
        (None, Some((said, until))) => {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - now));
            said.clone()
        }
        (None, None) => return,
    };
    egui::Area::new(egui::Id::new("place_marks"))
        .anchor(Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.add(egui::Label::new(text).extend());
            });
        });
}

/// Gives the place on screen `letter`, and says so.
fn set(state: &mut State, letter: char) -> Option<String> {
    let (page, at) = here(state)?;
    let mark = PlaceMark { letter, page, at };
    let list = &mut state.doc.place_marks;
    list.retain(|m| m.letter != letter);
    list.push(mark);
    state.write_note(Some(NoteChange::Mark(mark)));
    Some(format!("Mark {letter} set on page {}", page + 1))
}

/// Goes to the place of `letter`, or says why not.
fn jump(state: &mut State, letter: char) -> Option<String> {
    let mark = state.doc.place_marks.iter().find(|m| m.letter == letter);
    let Some(mark) = mark else {
        return Some(format!("Mark {letter} is not set"));
    };
    let pages = state.doc.contents()?.1.len();
    // Brought along to a shorter version of the file.
    if mark.page as usize >= pages {
        return Some(format!("Mark {letter} is past the last page"));
    }
    state.view.jump_to_page = Some(mark.page);
    state.view.jump_place = Some(mark.at);
    None
}

/// The place in view that a jump back to would leave the view as it is now.
fn here(state: &State) -> Option<(u32, (f32, f32))> {
    let (_, sizes, _) = state.doc.contents()?;
    let view = &state.view;
    // None until the document has been on screen; it never is if it has no pages.
    let port = view.last_viewport?;
    let layout = compute_layout(view.zoom, port.x, port.y, sizes, &state.doc.rotations);
    let at = view.scroll_offset + egui::vec2(port.x, view.height) * LANDS_AT;
    let page = anchor_at(&layout, at).page;
    let geom = layout.geom(page, sizes[page], state.turns(page as u32));
    let at = page_point(&geom, geom.rect.clamp(at.to_pos2()));
    Some((page as u32, at))
}

#[cfg(test)]
mod tests {
    use eframe::egui::Modifiers;

    use super::*;

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn plain(key: Key) -> Event {
        press(key, Modifiers::NONE)
    }

    fn held(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers: Modifiers::NONE,
        }
    }

    /// What was chosen, and what is left for others, of events that all came in one frame.
    fn take(events: &[Event]) -> (Vec<(Wanted, char)>, Vec<Event>) {
        let mut events = events.to_vec();
        let chosen = Keys::default().take(&mut events, true);
        (chosen, events)
    }

    #[test]
    fn a_letter_after_either_key_is_taken_with_shift_or_without() {
        let shifted = press(Key::P, Modifiers::SHIFT);
        let (chosen, left) = take(&[
            plain(Key::M),
            plain(Key::E),
            plain(Key::Quote),
            shifted,
            plain(Key::M),
            plain(Key::M),
        ]);
        let wanted = [(Wanted::Set, 'E'), (Wanted::Jump, 'P'), (Wanted::Set, 'M')];
        assert_eq!(chosen, wanted);
        assert_eq!(left, []);
    }

    #[test]
    fn any_other_key_gives_up_and_only_a_combination_goes_on() {
        for key in [Key::Escape, Key::Num1, Key::Quote, Key::F3] {
            let after = plain(Key::P);
            let (chosen, left) = take(&[plain(Key::M), plain(key), after.clone()]);
            assert_eq!((chosen, left), (vec![], vec![after]), "{key:?}");
        }
        let find = press(Key::F, Modifiers::CTRL);
        let (chosen, left) = take(&[plain(Key::M), find.clone(), plain(Key::A)]);
        assert_eq!((chosen, left), (vec![], vec![find, plain(Key::A)]));
        // As do the ruler's keys.
        for key in [Key::F7, Key::ArrowDown, Key::ArrowUp] {
            let (chosen, left) = take(&[plain(Key::M), plain(key), plain(Key::A)]);
            assert_eq!((chosen, left), (vec![], vec![plain(key), plain(Key::A)]));
        }
        // The marker brush's.
        let marker = press(Key::M, Modifiers::SHIFT);
        let (chosen, left) = take(std::slice::from_ref(&marker));
        assert_eq!((chosen, left), (vec![], vec![marker]));
    }

    #[test]
    fn a_key_held_down_counts_once() {
        let (chosen, left) = take(&[
            plain(Key::M),
            held(Key::M),
            plain(Key::E),
            held(Key::E),
            held(Key::E),
        ]);
        assert_eq!((chosen, left), (vec![(Wanted::Set, 'E')], vec![]));

        // One that gave up a mark repeats as ever the next time it is held.
        let mut keys = Keys::default();
        keys.take(&mut vec![plain(Key::M), plain(Key::Backspace)], true);
        let mut later = vec![plain(Key::Backspace), held(Key::Backspace)];
        let all = later.clone();
        keys.take(&mut later, false);
        assert_eq!(later, all);
    }

    #[test]
    fn typing_or_leaving_gives_up_and_what_is_typed_is_left_alone() {
        let mut keys = Keys::default();
        keys.take(&mut vec![plain(Key::M)], true);
        let mut typed = vec![plain(Key::A), plain(Key::M), plain(Key::B)];
        let all = typed.clone();
        assert_eq!(keys.take(&mut typed, false), []);
        assert_eq!(typed, all);

        let (chosen, left) = take(&[plain(Key::M), Event::WindowFocused(false), plain(Key::A)]);
        assert_eq!((chosen, left.len()), (vec![], 2));
    }
}
