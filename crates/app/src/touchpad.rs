//! Makes a precision touchpad scroll follow the fingers.
//!
//! Windows reports it as wheel movement in fractions of a notch, which egui eases in over about
//! 0.1 s as it would a mouse wheel. egui applies small point movements at once, so fractional
//! wheel events are re-expressed as those. The fraction is the only clue to the device, so a
//! touchpad packet of exactly one notch is still eased, and a high-resolution mouse wheel is not.

use eframe::egui::{Event, MouseWheelUnit};

/// Under the 8 points below which egui applies a movement without easing.
const STEP_POINTS: f32 = 7.0;

/// Rewrites touchpad wheel events in place; whole notches (a mouse wheel) are left to be eased.
pub fn apply_directly(events: &mut Vec<Event>, points_per_line: f32) {
    let mut out = Vec::with_capacity(events.len());
    for event in events.drain(..) {
        match event {
            Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta,
                modifiers,
            } if delta.x.fract() != 0.0 || delta.y.fract() != 0.0 => {
                let points = delta * points_per_line;
                let parts = (points.length() / STEP_POINTS).ceil().max(1.0);
                let step = Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: points / parts,
                    modifiers,
                };
                out.extend(std::iter::repeat_n(step, parts as usize));
            }
            other => out.push(other),
        }
    }
    *events = out;
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{vec2, Modifiers, Vec2};

    fn wheel(unit: MouseWheelUnit, delta: Vec2) -> Event {
        Event::MouseWheel {
            unit,
            delta,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn a_touchpad_movement_becomes_small_point_steps_of_the_same_total() {
        let mut events = vec![wheel(MouseWheelUnit::Line, vec2(0.0, -0.625))];
        apply_directly(&mut events, 40.0);
        let mut total = Vec2::ZERO;
        for event in &events {
            let Event::MouseWheel { unit, delta, .. } = event else {
                panic!("not a wheel event");
            };
            assert_eq!(*unit, MouseWheelUnit::Point);
            assert!(delta.length() < 8.0);
            total += *delta;
        }
        assert!((total - vec2(0.0, -25.0)).length() < 1e-3);
    }

    #[test]
    fn a_mouse_wheel_notch_is_left_alone() {
        let notch = wheel(MouseWheelUnit::Line, vec2(0.0, 1.0));
        let mut events = vec![notch.clone()];
        apply_directly(&mut events, 40.0);
        assert_eq!(events, [notch]);
    }
}
