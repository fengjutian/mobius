//! The box that asks for a line of the file that is open.
//!
//! It is what the `:` in the box of the quick open asks for: the person
//! writes the number of a line, the lines that match the number are listed,
//! and the caret goes to the one that is picked. VS Code does the same, and
//! the list is what makes it worth doing: the person sees the line before
//! the caret goes there.
//!
//! The text of the lines is given by the editor: the box knows nothing about
//! the file, only about the numbers.

use codeweaver_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
use codeweaver_ui::TextMeasurer;
use winit::keyboard::{Key, NamedKey};

use crate::rename::RenameBox;
use crate::theme::Palette;

/// The height of one line of the list.
const ROW_HEIGHT: f32 = 24.0;
/// How many lines are shown at once.
const VISIBLE: usize = 10;

/// What the box wants the editor to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Nothing.
    None,
    /// The box is closed.
    Close,
    /// The caret goes to that line, and to that column of it when one is
    /// named.
    GoTo { line: u32, column: Option<u32> },
}

/// The box that asks for a line of the file that is open.
pub struct GotoLine {
    input: RenameBox,
    /// The text of every line of the file, the first line first.
    lines: Vec<String>,
    /// The lines that are shown, as places in `lines`.
    shown: Vec<usize>,
    selected: usize,
}

impl GotoLine {
    /// A box for a file that has these lines.
    pub fn new(lines: Vec<String>) -> Self {
        let mut box_ = Self {
            input: RenameBox::message("跳到行"),
            lines,
            shown: Vec::new(),
            selected: 0,
        };
        box_.filter();
        box_
    }

    /// The text that is written in the box.
    pub fn input(&self) -> &RenameBox {
        &self.input
    }

    /// The lines that are shown: the number of the line and its text.
    pub fn rows(&self) -> Vec<(usize, &str)> {
        self.shown
            .iter()
            .filter_map(|index| {
                let text = self.lines.get(*index)?;
                Some((index + 1, text.as_str()))
            })
            .collect()
    }

    /// How many lines are shown.
    pub fn len(&self) -> usize {
        self.shown.len()
    }

    /// Whether there is no line to go to.
    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    /// Which of the lines is picked.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Puts the text in the box and keeps the lines that match it.
    pub fn set_the_text(&mut self, text: &str) {
        self.input.set_text(text);
        self.filter();
    }

    /// The place the caret goes to, as it is written in the box.
    ///
    /// The text is a line number, and a column after a colon: `12` is the
    /// twelfth line, `12:5` is the fifth column of it. A number that is not a
    /// number asks for nothing.
    pub fn the_place(&self) -> Option<(u32, Option<u32>)> {
        let text = self.input.text().trim();
        let (line, column) = match text.split_once(':') {
            Some((line, column)) => (line, Some(column)),
            None => (text, ""),
        };
        let line = line.trim().parse::<u32>().ok()?;
        if line == 0 {
            return None;
        }
        let column = column
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|column| *column > 0);
        Some((line, column))
    }

    /// The place at that place in the list.
    ///
    /// A line that is picked in the list is the line the caret goes to: the
    /// column is not named there, and the caret goes to the start of the line.
    pub fn the_place_at(&self, row: usize) -> Option<(u32, Option<u32>)> {
        let index = self.shown.get(row)?;
        Some(((*index + 1) as u32, None))
    }

    /// Picks the line after this one.
    pub fn select_next(&mut self) {
        if self.shown.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.shown.len();
    }

    /// Picks the line before this one.
    pub fn select_previous(&mut self) {
        if self.shown.is_empty() {
            return;
        }
        self.selected = if self.selected == 0 {
            self.shown.len() - 1
        } else {
            self.selected - 1
        };
    }

    /// Keeps the lines whose number holds what is written.
    ///
    /// Only the number is looked at: the person writes the number of a line,
    /// not a piece of its text. A number that is not a number asks for
    /// nothing, and the list is empty.
    fn filter(&mut self) {
        let text = self.input.text().trim();
        let number = text.split(':').next().unwrap_or("").trim();
        if number.is_empty() || !number.chars().all(|letter| letter.is_ascii_digit()) {
            self.shown.clear();
            self.selected = 0;
            return;
        }
        self.shown = (0..self.lines.len())
            .filter(|index| (index + 1).to_string().starts_with(number))
            .collect();
        self.selected = 0;
    }
}

/// Draws the lines of the list.
///
/// The rows stand under the box: the quick open draws them when the box asks
/// for a line, and the list starts under the text that is written in.
pub fn draw_rows(
    scene: &mut FrameScene,
    viewport: Rect,
    panel: Rect,
    first_y: f32,
    rows: &[(usize, &str)],
    selected: usize,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    for (index, (number, text)) in rows.iter().take(VISIBLE).enumerate() {
        let y = first_y + index as f32 * ROW_HEIGHT;
        if index == selected {
            scene.push_overlay_quad(
                Rect::new(panel.origin.x + 1.0, y, panel.size.width - 2.0, ROW_HEIGHT),
                theme.window.quick_input_list_focus_background,
                viewport,
            );
        }
        // The number of the line stands in front of it: the person looks for
        // a number, not for a line of text.
        let number_text = number.to_string();
        let number_width = measurer.measure(&number_text, 13.0).width;
        scene.push_overlay_text(
            number_text,
            Rect::new(panel.origin.x + 12.0, y + 2.0, number_width + 4.0, 20.0),
            TextStyle {
                clip: panel,
                color: theme.window.description_foreground,
                font_size: 13.0,
                line_height: 19.0,
                family: TextFamily::SansSerif,
            },
        );
        scene.push_overlay_text(
            (*text).to_owned(),
            Rect::new(
                panel.origin.x + 16.0 + number_width,
                y + 2.0,
                (panel.size.width - number_width - 28.0).max(1.0),
                20.0,
            ),
            TextStyle {
                clip: panel,
                color: theme.window.quick_input_foreground,
                font_size: 13.0,
                line_height: 19.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}

/// The place of the row under that point, as a place in the whole list.
///
/// The rows stand next to each other, so the edge between two of them
/// belongs to **one** of them: the one below.
pub fn row_at(panel: Rect, first_y: f32, rows: usize, point: Point) -> Option<usize> {
    let y = point.y - first_y;
    if y < 0.0 {
        return None;
    }
    let row = (y / ROW_HEIGHT) as usize;
    (row < rows).then_some(row)
}

/// The text that is written in the box, and the number that is asked for.
#[cfg(test)]
mod tests {
    use super::*;

    fn lines() -> Vec<String> {
        (1..=120)
            .map(|number| format!("the line {number}"))
            .collect()
    }

    #[test]
    fn the_lines_that_match_the_number_are_listed() {
        let mut box_ = GotoLine::new(lines());

        box_.set_the_text("12");

        let rows = box_.rows();
        assert_eq!(rows.len(), 1, "only the twelfth line matches");
        assert_eq!(rows[0].0, 12);
        assert_eq!(rows[0].1, "the line 12");
    }

    #[test]
    fn a_number_that_is_a_prefix_of_many_lines_lists_them_all() {
        let mut box_ = GotoLine::new(lines());

        box_.set_the_text("1");

        let rows = box_.rows();
        assert_eq!(rows.len(), 11, "the first line and the ten that follow it");
        assert_eq!(rows[0].0, 1);
        assert_eq!(rows[10].0, 11);
    }

    #[test]
    fn the_place_of_the_caret_is_the_line_and_the_column_that_are_written() {
        let mut box_ = GotoLine::new(lines());

        box_.set_the_text("12");
        assert_eq!(box_.the_place(), Some((12, None)));

        box_.set_the_text("12:5");
        assert_eq!(box_.the_place(), Some((12, Some(5))));

        box_.set_the_text("nowhere");
        assert_eq!(box_.the_place(), None, "a number that is not a number asks for nothing");
    }

    #[test]
    fn nothing_is_listed_when_no_number_is_written() {
        let mut box_ = GotoLine::new(lines());

        assert!(box_.is_empty(), "there is nothing to go to yet");

        box_.set_the_text("3");
        assert!(!box_.is_empty(), "the lines that match are listed");
    }
}
