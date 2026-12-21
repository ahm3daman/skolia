//! Back/forward history of the places the view has jumped away from.

/// A place in the document that survives zoom changes: a page, and how far across and down it
/// (each 0..1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    pub page: usize,
    pub frac_x: f32,
    pub frac_y: f32,
}

/// The two stacks a browser would keep.
#[derive(Default)]
pub struct History {
    back: Vec<Anchor>,
    forward: Vec<Anchor>,
}

impl History {
    /// Remembers `from`, the place a jump of `distance` pixels is leaving, dropping anything
    /// "forward". Returns false, recording nothing, if the view does not actually move.
    pub fn record(&mut self, from: Anchor, distance: f32) -> bool {
        if distance <= 1.0 {
            return false;
        }
        self.back.push(from);
        self.forward.clear();
        true
    }

    /// Where to go back to from `here`, if anywhere.
    pub fn back(&mut self, here: Anchor) -> Option<Anchor> {
        let to = self.back.pop()?;
        self.forward.push(here);
        Some(to)
    }

    /// Where to go forward to from `here`, if anywhere.
    pub fn forward(&mut self, here: Anchor) -> Option<Anchor> {
        let to = self.forward.pop()?;
        self.back.push(here);
        Some(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(page: usize) -> Anchor {
        Anchor {
            page,
            frac_x: 0.0,
            frac_y: 0.0,
        }
    }

    #[test]
    fn back_then_forward_returns_to_where_it_was() {
        let mut history = History::default();
        assert!(history.record(at(0), 100.0));
        assert_eq!(history.back(at(5)), Some(at(0)));
        assert_eq!(history.forward(at(0)), Some(at(5)));
        assert_eq!(history.back(at(5)), Some(at(0)));
    }

    #[test]
    fn a_new_jump_drops_the_forward_stack() {
        let mut history = History::default();
        history.record(at(0), 100.0);
        history.back(at(5));
        history.record(at(0), 100.0);
        assert_eq!(history.forward(at(9)), None);
    }

    #[test]
    fn a_jump_that_does_not_move_is_not_recorded() {
        let mut history = History::default();
        assert!(!history.record(at(0), 0.0));
        assert_eq!(history.back(at(0)), None);
    }

    #[test]
    fn empty_history_goes_nowhere() {
        let mut history = History::default();
        assert_eq!(history.back(at(3)), None);
        assert_eq!(history.forward(at(3)), None);
    }
}
