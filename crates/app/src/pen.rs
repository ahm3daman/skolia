//! Which pointer is in use, the pen or the mouse, and whether the pen's button is held to erase.

use eframe::egui::{Event, Key, Pos2, TouchPhase, ViewportId};

/// The key a pen button is set to send, in the tablet's software; held, it erases. The keymap's
/// `PenErase` shows it.
// A key and not the right button, which could not be told from the mouse's.
const ERASE_KEY: Key = Key::X;
/// Seconds past which the last position is no longer where the pointer is coming from. A pen
/// reports all the while it is in range, and says nothing as it leaves it.
const RECENT: f64 = 0.2;

#[derive(Default)]
pub struct Pen {
    /// The pen was the last pointer used, so pages take it for ink, not for text, links or menus.
    pub near: bool,
    /// The pen's button is held.
    pub erasing: bool,
    /// The pointer's path this frame while erasing, in window points.
    pub swept: Vec<(Pos2, Pos2)>,
    /// The tip is on the tablet.
    touching: bool,
    /// The window whose events are being read; each counts its points from its own corner.
    pub window: ViewportId,
    /// Where the pointer last was, when, and in which window.
    at: Option<(Pos2, f64, ViewportId)>,
}

impl Pen {
    /// Reads the events of the frame at `now`, before any page is laid out; `typing` if a text
    /// field has the keys. Returns whether the button went down.
    // shortcut: every touch is taken for the pen, so on a touchscreen a finger draws too. Tell
    // them apart by Windows' pointer type when a touchscreen is to be supported.
    pub fn sense(&mut self, events: &[Event], typing: bool, now: f64) -> bool {
        self.swept.clear();
        // egui sends the pen as a mouse too, in the same frame.
        let touched = events.iter().any(|e| matches!(e, Event::Touch { .. }));
        let mut went_down = false;
        for event in events {
            match *event {
                Event::Touch { phase, .. } => {
                    self.near = true;
                    match phase {
                        TouchPhase::Start => self.touching = true,
                        TouchPhase::End | TouchPhase::Cancel => self.touching = false,
                        // Hovering moves too.
                        TouchPhase::Move => {}
                    }
                }
                Event::PointerMoved(pos) => {
                    self.near &= touched || self.touching;
                    if self.erasing {
                        self.swept.push((self.recent(now).unwrap_or(pos), pos));
                    }
                    self.at = Some((pos, now, self.window));
                }
                Event::PointerButton { .. } => self.near &= touched || self.touching,
                Event::PointerGone => self.at = None,
                Event::Key {
                    key: ERASE_KEY,
                    pressed: true,
                    ..
                } if !typing && !self.erasing => {
                    self.erasing = true;
                    went_down = true;
                    // A button pressed without moving takes what is under the pen.
                    self.swept.extend(self.recent(now).map(|at| (at, at)));
                }
                Event::Key {
                    key: ERASE_KEY,
                    pressed: false,
                    ..
                } => self.erasing = false,
                // The release may never arrive.
                Event::WindowFocused(false) => {
                    self.erasing = false;
                    self.touching = false;
                }
                _ => {}
            }
        }
        went_down
    }

    fn recent(&self, now: f64) -> Option<Pos2> {
        let here = |&(_, then, window): &_| now - then < RECENT && window == self.window;
        self.at.filter(here).map(|(pos, _, _)| pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, Modifiers, PointerButton, TouchDeviceId, TouchId};

    fn touch(phase: TouchPhase) -> Event {
        Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(1),
            phase,
            pos: pos2(0.0, 0.0),
            force: None,
        }
    }

    fn moved(x: f32) -> Event {
        Event::PointerMoved(pos2(x, 0.0))
    }

    fn key(pressed: bool) -> Event {
        Event::Key {
            key: ERASE_KEY,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn click() -> Event {
        Event::PointerButton {
            pos: pos2(0.0, 0.0),
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn the_last_pointer_used_is_the_one_in_charge() {
        let mut pen = Pen::default();
        pen.sense(&[touch(TouchPhase::Move), moved(1.0)], false, 0.0);
        assert!(pen.near, "hovering");
        pen.sense(&[], false, 0.0);
        assert!(pen.near);
        pen.sense(&[moved(2.0)], false, 0.0);
        assert!(!pen.near, "the mouse moved");
        pen.sense(&[touch(TouchPhase::Start), moved(3.0), click()], false, 0.0);
        pen.sense(&[moved(4.0)], false, 0.0);
        assert!(pen.near, "a stray mouse move under a touching pen");
        pen.sense(&[touch(TouchPhase::End)], false, 0.0);
        pen.sense(&[click()], false, 0.0);
        assert!(!pen.near);
    }

    #[test]
    fn the_button_sweeps_only_while_held() {
        let mut pen = Pen::default();
        pen.sense(&[moved(1.0)], false, 0.0);
        assert!(pen.swept.is_empty());
        assert!(pen.sense(&[key(true), moved(5.0)], false, 0.0));
        let at = |x| pos2(x, 0.0);
        assert_eq!(pen.swept, [(at(1.0), at(1.0)), (at(1.0), at(5.0))]);
        // Held over frames, and nothing new without movement.
        assert!(!pen.sense(&[], false, 0.1));
        assert!(pen.erasing && pen.swept.is_empty());
        pen.sense(&[moved(7.0), key(false), moved(9.0)], false, 0.1);
        assert!(!pen.erasing);
        assert_eq!(pen.swept, [(at(5.0), at(7.0))]);
        // Lifted and put down elsewhere, no line is swept between.
        pen.sense(&[key(true), Event::PointerGone, moved(90.0)], false, 0.1);
        assert_eq!(pen.swept.last(), Some(&(at(90.0), at(90.0))));
    }

    #[test]
    fn a_pen_back_in_range_elsewhere_sweeps_no_line_to_where_it_was() {
        let at = |x| pos2(x, 0.0);
        let mut pen = Pen::default();
        pen.sense(&[moved(1.0), key(true)], false, 0.0);
        // Out of range and back, which nothing reports.
        pen.sense(&[moved(90.0)], false, 1.0);
        assert_eq!(pen.swept, [(at(90.0), at(90.0))]);
        // Nor does a button pressed then take what was under the pen long ago.
        pen.sense(&[key(false)], false, 1.0);
        assert!(pen.sense(&[key(true)], false, 2.0));
        assert!(pen.swept.is_empty());
    }

    #[test]
    fn the_button_takes_nothing_at_another_windows_place() {
        let mut pen = Pen {
            window: ViewportId::from_hash_of("notebook"),
            ..Pen::default()
        };
        pen.sense(&[moved(1.0)], false, 0.0);
        pen.window = ViewportId::ROOT;
        assert!(pen.sense(&[key(true)], false, 0.0));
        assert!(pen.swept.is_empty());
    }

    #[test]
    fn the_button_is_let_go_when_the_window_loses_the_keys_and_typing_never_takes_it() {
        let mut pen = Pen::default();
        pen.sense(&[key(true)], true, 0.0);
        assert!(!pen.erasing);
        pen.sense(&[key(true)], false, 0.0);
        pen.sense(&[Event::WindowFocused(false)], false, 0.0);
        assert!(!pen.erasing);
    }
}
