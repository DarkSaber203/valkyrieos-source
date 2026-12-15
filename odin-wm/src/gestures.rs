//! Touchpad gestures. Three or four fingers swiped across the touchpad: left or right goes to
//! the next or previous workspace, up opens the overview.
//!
//! The swipe acts as soon as it has gone far enough, once per gesture, so it feels immediate;
//! the rest of the same swipe does nothing.

/// How far the fingers must travel, in libinput's units (about a centimetre or two).
const FAR_ENOUGH: f64 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swipe {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Default)]
pub struct Tracker {
    /// How many fingers are down; 0 when no swipe is going on.
    fingers: u32,
    dx: f64,
    dy: f64,
    done: bool,
}

impl Tracker {
    pub fn begin(&mut self, fingers: u32) {
        *self = Tracker { fingers, ..Tracker::default() };
    }

    /// Whether this is a swipe Odin uses itself. With fewer fingers the program under the pointer
    /// may want it.
    pub fn is_ours(&self) -> bool {
        self.fingers >= 3
    }

    /// More movement. Returns the swipe the first time it has gone far enough.
    pub fn update(&mut self, dx: f64, dy: f64) -> Option<Swipe> {
        if !self.is_ours() || self.done {
            return None;
        }
        self.dx += dx;
        self.dy += dy;
        if self.dx.abs().max(self.dy.abs()) < FAR_ENOUGH {
            return None;
        }
        self.done = true;
        Some(if self.dx.abs() >= self.dy.abs() {
            if self.dx < 0.0 { Swipe::Left } else { Swipe::Right }
        } else if self.dy < 0.0 {
            Swipe::Up
        } else {
            Swipe::Down
        })
    }

    pub fn end(&mut self) {
        *self = Tracker::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swipe(fingers: u32, steps: &[(f64, f64)]) -> Vec<Swipe> {
        let mut tracker = Tracker::default();
        tracker.begin(fingers);
        steps.iter().filter_map(|(dx, dy)| tracker.update(*dx, *dy)).collect()
    }

    #[test]
    fn a_long_swipe_acts_once() {
        assert_eq!(swipe(3, &[(-20.0, 1.0), (-25.0, 0.0), (-30.0, 2.0), (-40.0, 0.0)]), [Swipe::Left]);
        assert_eq!(swipe(3, &[(70.0, 0.0), (70.0, 0.0)]), [Swipe::Right]);
        assert_eq!(swipe(4, &[(0.0, -35.0), (0.0, -35.0)]), [Swipe::Up]);
        assert_eq!(swipe(3, &[(0.0, 80.0)]), [Swipe::Down]);
    }

    #[test]
    fn a_short_swipe_does_nothing() {
        assert!(swipe(3, &[(-10.0, 0.0), (-10.0, 0.0), (-10.0, 0.0)]).is_empty());
    }

    #[test]
    fn the_longer_direction_wins() {
        assert_eq!(swipe(3, &[(30.0, -50.0), (10.0, -20.0)]), [Swipe::Up]);
        // Back and forth does not add up to a swipe.
        assert!(swipe(3, &[(40.0, 0.0), (-40.0, 0.0), (40.0, 0.0), (-40.0, 0.0)]).is_empty());
    }

    #[test]
    fn two_fingers_are_left_to_programs() {
        assert!(swipe(2, &[(200.0, 0.0)]).is_empty());
        assert!(swipe(1, &[(200.0, 0.0)]).is_empty());
    }

    #[test]
    fn each_gesture_starts_afresh() {
        let mut tracker = Tracker::default();
        tracker.begin(3);
        assert_eq!(tracker.update(100.0, 0.0), Some(Swipe::Right));
        assert_eq!(tracker.update(100.0, 0.0), None);
        tracker.end();
        tracker.begin(3);
        assert_eq!(tracker.update(-100.0, 0.0), Some(Swipe::Left));
    }
}
