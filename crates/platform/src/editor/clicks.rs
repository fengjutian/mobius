//! The clicks that were made in a row.
//!
//! A click that comes right after the one before it, in the same place, is a
//! double click — and a third one in a row is a triple click. The double
//! click picks the word under the pointer, the triple click picks the line.
//!
//! The rule is the one VS Code uses: the clicks have to come within half a
//! second of each other, and they have to be in the same place.

use std::time::{Duration, Instant};

use mobius_render::Point;

/// How long the clicks may be apart from each other.
const THE_CLICKS_MAY_BE_APART_BY: Duration = Duration::from_millis(500);

/// How far apart the clicks may be and still be in the same place.
const THE_CLICKS_MAY_BE_APART_BY_THIS_MUCH: f32 = 4.0;

/// The clicks that were made in a row.
#[derive(Clone, Debug, Default)]
pub struct Clicks {
    /// Where the last click was.
    at: Option<Point>,
    /// When the last click was.
    when: Option<Instant>,
    /// How many clicks there were in a row.
    count: u32,
}

impl Clicks {
    /// Notes a click and says how many clicks there are in a row now.
    ///
    /// A click that is too late, or too far away, starts the row over.
    pub fn note(&mut self, at: Point, now: Instant) -> u32 {
        let in_the_same_place = self.at.is_some_and(|last| {
            (last.x - at.x).abs() <= THE_CLICKS_MAY_BE_APART_BY_THIS_MUCH
                && (last.y - at.y).abs() <= THE_CLICKS_MAY_BE_APART_BY_THIS_MUCH
        });
        let soon_enough = self
            .when
            .is_some_and(|last| now.duration_since(last) <= THE_CLICKS_MAY_BE_APART_BY);
        if in_the_same_place && soon_enough {
            self.count += 1;
        } else {
            self.count = 1;
        }
        self.at = Some(at);
        self.when = Some(now);
        self.count
    }

    /// Forgets the clicks, so that the next one starts the row over.
    pub fn forget(&mut self) {
        self.at = None;
        self.when = None;
        self.count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    #[test]
    fn one_click_is_one_click() {
        let mut clicks = Clicks::default();
        let now = Instant::now();
        assert_eq!(clicks.note(point(10.0, 10.0), now), 1);
    }

    #[test]
    fn a_click_right_after_the_one_before_it_is_a_double_click() {
        let mut clicks = Clicks::default();
        let now = Instant::now();
        clicks.note(point(10.0, 10.0), now);
        assert_eq!(
            clicks.note(point(10.0, 10.0), now + Duration::from_millis(100)),
            2
        );
        assert_eq!(
            clicks.note(point(10.0, 10.0), now + Duration::from_millis(200)),
            3
        );
    }

    #[test]
    fn a_click_that_is_too_late_starts_the_row_over() {
        let mut clicks = Clicks::default();
        let now = Instant::now();
        clicks.note(point(10.0, 10.0), now);
        assert_eq!(
            clicks.note(point(10.0, 10.0), now + Duration::from_millis(900)),
            1
        );
    }

    #[test]
    fn a_click_that_is_too_far_away_starts_the_row_over() {
        let mut clicks = Clicks::default();
        let now = Instant::now();
        clicks.note(point(10.0, 10.0), now);
        assert_eq!(clicks.note(point(100.0, 10.0), now), 1);
    }
}
