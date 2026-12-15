//! How big the text of the document is.
//!
//! The size used to be a constant in the code. A constant is a size nobody can
//! change: the person who cannot read the text at 16 pixels has no way of
//! making it bigger. So the size is a **state** now, and it is remembered in a
//! file of its own, `settings.json`, in the folder of the user:
//!
//! ```json
//! { "editor.fontSize": 16 }
//! ```
//!
//! The number is a **pixel**, the way VS Code writes it: 16 pixels is the
//! usual size. The number the editor works with is a percentage of its own
//! usual size, and the change between the two is made here, in one place.

use std::path::PathBuf;

use crate::user_settings::{FILE_NAME, UserSettings};

/// The size the text is drawn at when nothing says otherwise.
pub const DEFAULT_FONT_SIZE: f32 = 14.0;
/// The height of one line when the text is drawn at its usual size.
pub const DEFAULT_LINE_HEIGHT: f32 = 20.0;
/// The smallest the text may be, in percent.
pub const MIN: f32 = 80.0;
/// The largest the text may be, in percent.
pub const MAX: f32 = 300.0;
/// How much one notch of the wheel changes the size, in percent.
pub const STEP: f32 = 10.0;

/// The sizes the setting of the panel offers, from the smallest to the largest.
pub const STEPS: [u32; 10] = [80, 90, 100, 110, 125, 150, 175, 200, 250, 300];

/// The size of the text of the document.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    /// How big the text is, in percent of the usual size.
    pub percent: f32,
}

impl Default for Zoom {
    fn default() -> Self {
        Zoom { percent: 100.0 }
    }
}

impl Zoom {
    /// A size that is given as a percentage.
    ///
    /// A size outside the range is brought into it: a file that says 4000 is
    /// not a size the editor can draw.
    pub fn of(percent: f32) -> Zoom {
        Zoom {
            percent: percent.clamp(MIN, MAX),
        }
    }

    /// The size of the text, in pixels.
    pub fn font_size(self) -> f32 {
        DEFAULT_FONT_SIZE * self.percent / 100.0
    }

    /// The height of one line of the text, in pixels.
    pub fn line_height(self) -> f32 {
        DEFAULT_LINE_HEIGHT * self.percent / 100.0
    }

    /// The size the line numbers are drawn at.
    ///
    /// They are smaller than the text of the document, so that the text stays
    /// the thing the eye goes to.
    pub fn gutter_font_size(self) -> f32 {
        self.font_size() * 12.0 / DEFAULT_FONT_SIZE
    }

    /// How big the text is, the way a person reads it.
    pub fn label(self) -> String {
        format!("{}%", self.percent.round() as i32)
    }

    /// The size one notch bigger.
    pub fn bigger(self) -> Zoom {
        Zoom::of(self.percent + STEP)
    }

    /// The size one notch smaller.
    pub fn smaller(self) -> Zoom {
        Zoom::of(self.percent - STEP)
    }

    /// The usual size.
    pub fn reset(self) -> Zoom {
        Zoom::default()
    }

    /// The step of the panel that is the nearest to this size.
    ///
    /// The panel offers steps, not every size there is: a setting whose value
    /// has to be typed cannot be changed without a keyboard layout.
    pub fn nearest_step(self) -> usize {
        let mut nearest = 0;
        let mut distance = f32::MAX;
        for (index, step) in STEPS.iter().enumerate() {
            let difference = (self.percent - *step as f32).abs();
            if difference < distance {
                distance = difference;
                nearest = index;
            }
        }
        nearest
    }

    /// The size in pixels, the way the file of the settings writes it.
    ///
    /// The size is a fraction of the usual size: `110%` of 14 pixels is 15.4
    /// pixels. The number is **rounded to two places**, so the file says
    /// `15.4` and not `15.399999618530273`: a file that nobody can read is a
    /// file that nobody edits.
    pub fn pixels(self) -> f64 {
        // The size is turned into a number that can be read **after** it is
        // widened: a `f32` cannot hold 15.4 exactly, and the file would say
        // `15.399999618530273`.
        let size = self.font_size() as f64;
        (size * 100.0).round() / 100.0
    }
}

/// The place the file of the user lives in.
///
/// Windows keeps the settings of a user under `%APPDATA%`; the other systems
/// under the folder of the user or the one the environment names. A machine
/// that says none of them has no file of the user, which is not an error.
pub fn user_path() -> Option<PathBuf> {
    if let Some(base) = std::env::var_os("APPDATA") {
        return Some(PathBuf::from(base).join("CodeWeaver").join(FILE_NAME));
    }
    if let Some(base) = std::env::var_os("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(base).join("CodeWeaver").join(FILE_NAME));
    }
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join(".config")
            .join("CodeWeaver")
            .join(FILE_NAME)
    })
}

/// The size the file of the user asks for.
///
/// The file says `editor.fontSize` in pixels, the way VS Code writes it. The
/// `fontSize` of an older version of the editor was a percentage, and it is
/// still read: a file written by an older version keeps working.
pub fn from_settings(settings: &UserSettings) -> Zoom {
    if let Some(pixels) = settings.number("editor.fontSize") {
        return Zoom::of(pixels as f32 / DEFAULT_FONT_SIZE * 100.0);
    }
    if let Some(percent) = settings.number("fontSize") {
        return Zoom::of(percent as f32);
    }
    Zoom::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_size_is_the_size_the_editor_has_always_had() {
        let zoom = Zoom::default();
        assert_eq!(zoom.font_size(), 14.0);
        assert_eq!(zoom.line_height(), 20.0);
        assert_eq!(zoom.label(), "100%");
    }

    #[test]
    fn a_bigger_size_makes_the_text_and_the_line_bigger() {
        let zoom = Zoom::of(120.0);
        assert_eq!(zoom.font_size(), 16.8);
        assert_eq!(zoom.line_height(), 24.0);
    }

    #[test]
    fn the_size_stays_inside_the_range() {
        assert_eq!(Zoom::of(10.0).percent, MIN);
        assert_eq!(Zoom::of(9000.0).percent, MAX);
    }

    #[test]
    fn one_notch_is_a_tenth_of_the_size() {
        let zoom = Zoom::default();
        assert_eq!(zoom.bigger().percent, 110.0);
        assert_eq!(zoom.smaller().percent, 90.0);
        assert_eq!(zoom.bigger().bigger().smaller().percent, 110.0);
    }

    #[test]
    fn the_size_cannot_be_taken_outside_the_range() {
        let mut zoom = Zoom::default();
        for _ in 0..40 {
            zoom = zoom.bigger();
        }
        assert_eq!(zoom.percent, MAX);
        for _ in 0..40 {
            zoom = zoom.smaller();
        }
        assert_eq!(zoom.percent, MIN);
    }

    #[test]
    fn the_size_can_be_made_the_usual_size_again() {
        assert_eq!(Zoom::of(200.0).reset().percent, 100.0);
    }

    #[test]
    fn the_line_numbers_are_smaller_than_the_text() {
        let zoom = Zoom::of(200.0);
        assert!(zoom.gutter_font_size() < zoom.font_size());
    }

    #[test]
    fn the_panel_offers_the_step_that_is_the_nearest_to_the_size() {
        assert_eq!(Zoom::default().nearest_step(), 2);
        // 125 is nearer to 120 than 110 is.
        assert_eq!(Zoom::of(120.0).nearest_step(), 4);
        assert_eq!(Zoom::of(260.0).nearest_step(), 8);
    }
}
