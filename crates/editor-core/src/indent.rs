//! How a document is indented, and the edits that change the indentation.
//!
//! The indentation of a document is two numbers: how many columns one step
//! takes, and whether the step is written with spaces or with a tab. Both
//! can be said by the person (a setting) and both can be read from the text
//! itself (a file that is indented with tabs says so).
//!
//! The edits here are the ones the Tab key and the Shift+Tab key make:
//!
//! - **Tab with nothing selected** puts one step of the indentation at the
//!   caret.
//! - **Tab with lines selected** adds one step to the indentation of every
//!   line the selection touches.
//! - **Shift+Tab** takes one step away from every line the selection
//!   touches, and a line that has no indentation left keeps what it has.
//!
//! Every one of these is one step of the undo history: the whole change goes
//! back with one Ctrl+Z.

use mobius_text::{ApplyError, Buffer, TextOffset};

use crate::Editor;

/// How a document is indented.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Indent {
    /// How many columns one step of the indentation takes.
    pub tab_size: usize,
    /// Whether the indentation is written with spaces.
    ///
    /// A file that is indented with tabs is not indented with spaces, and
    /// writing spaces into it would make the file look different to every
    /// tool that reads it.
    pub insert_spaces: bool,
}

impl Default for Indent {
    fn default() -> Self {
        Indent {
            tab_size: 4,
            insert_spaces: true,
        }
    }
}

impl Indent {
    /// The text of one step of the indentation.
    pub fn unit(&self) -> String {
        if self.insert_spaces {
            " ".repeat(self.tab_size.max(1))
        } else {
            "\t".to_owned()
        }
    }
}

/// The indentation the text itself says.
///
/// The text is read, not asked for. A file that is indented with tabs says so
/// with the tabs at the start of its lines, and a file that is indented with
/// spaces says how many spaces there are.
///
/// The step is the first of four, two and eight that the smallest
/// indentation of the file is a multiple of: a file whose lines are indented
/// by two spaces is indented by two, and a file whose lines are indented by
/// eight spaces is indented by four, because four is the step that the file
/// was written with most often.
pub fn detect(buffer: &Buffer) -> Indent {
    let mut tabs = false;
    let mut smallest: Option<usize> = None;
    for line in 0..buffer.line_count().min(1000) {
        let text = buffer.line_text(line);
        let trimmed = text.trim_start_matches(&[' ', '\t'][..]);
        if trimmed.is_empty() {
            // A line of nothing but whitespace says nothing about the step.
            continue;
        }
        let width = text.len() - trimmed.len();
        if width == 0 {
            // A line that starts with its text says nothing about the step.
            continue;
        }
        if text[..width].contains('\t') {
            tabs = true;
            continue;
        }
        smallest = Some(smallest.map_or(width, |current: usize| current.min(width)));
    }
    if tabs {
        return Indent {
            tab_size: 4,
            insert_spaces: false,
        };
    }
    let Some(width) = smallest else {
        return Indent::default();
    };
    let tab_size = [4usize, 2, 8]
        .into_iter()
        .find(|size| width % size == 0)
        .unwrap_or(4);
    Indent {
        tab_size,
        insert_spaces: true,
    }
}

impl Editor {
    /// The lines the selections touch.
    ///
    /// The lines are the ones the selection reaches into: a selection that
    /// ends at the first column of a line has not reached that line, so the
    /// line above it is the last one of the selection.
    pub fn lines_of_the_selections(&self) -> Vec<usize> {
        let mut lines: Vec<usize> = Vec::new();
        for selection in &self.selections {
            let range = selection.range(&self.buffer);
            let first = self.buffer.line_of_offset(range.start.0);
            let mut last = self.buffer.line_of_offset(range.end.0);
            if range.end.0 > range.start.0 && self.buffer.line_range(last).start == range.end {
                last = last.saturating_sub(1);
            }
            for line in first..=last {
                if !lines.contains(&line) {
                    lines.push(line);
                }
            }
        }
        lines.sort_unstable();
        lines
    }

    /// Puts one step of the indentation at every caret.
    ///
    /// This is what the Tab key does when nothing is selected.
    pub fn insert_indent(&mut self, indent: &Indent) -> Result<(), ApplyError> {
        let unit = indent.unit();
        self.insert(&unit)
    }

    /// Adds one step of the indentation to every line the selections touch.
    ///
    /// This is what the Tab key does when lines are selected.
    pub fn indent_lines(&mut self, indent: &Indent) -> Result<(), ApplyError> {
        let unit = indent.unit();
        let mut edits = Vec::new();
        for line in self.lines_of_the_selections() {
            let start = self.buffer.line_range(line).start;
            edits.push((start..start, unit.clone()));
        }
        self.replace_edits(edits)
    }

    /// Takes one step of the indentation away from every line the selections
    /// touch.
    ///
    /// This is what the Shift+Tab key does. A line that has less indentation
    /// than one step keeps what it has: taking away more than there is would
    /// take the text of the line away with it.
    pub fn outdent_lines(&mut self, indent: &Indent) -> Result<(), ApplyError> {
        let mut edits = Vec::new();
        for line in self.lines_of_the_selections() {
            let range = self.buffer.line_range(line);
            let text = self.buffer.slice(range.clone());
            let taken = how_much_can_be_taken_away(&text, indent);
            if taken == 0 {
                continue;
            }
            edits.push((
                range.start..TextOffset(range.start.0 + taken),
                String::new(),
            ));
        }
        self.replace_edits(edits)
    }

    /// Takes the spaces at the end of every line away.
    ///
    /// Only the spaces and the tabs at the end of a line are taken away. The
    /// line break itself stays: a file that ends its lines with CRLF keeps
    /// ending them with CRLF, and the editor does not change the shape of a
    /// file behind the back of the person who is working on it.
    ///
    /// The change is one step of the undo history.
    pub fn trim_trailing_whitespace(&mut self) -> Result<(), ApplyError> {
        let mut edits = Vec::new();
        for line in 0..self.buffer.line_count() {
            let range = self.buffer.line_range(line);
            let text = self.buffer.slice(range.clone());
            let trimmed = text.trim_end_matches([' ', '\t']);
            if trimmed.len() == text.len() {
                continue;
            }
            edits.push((
                TextOffset(range.start.0 + trimmed.len())..range.end,
                String::new(),
            ));
        }
        self.replace_edits(edits)
    }

    /// Takes the empty lines at the end of the file away.
    ///
    /// This is what `files.trimFinalNewlines` does: a file that ends with
    /// three empty lines ends with its last line and nothing after it. The
    /// line break of the last line goes too — the ending is put back on by
    /// [`Editor::insert_final_newline`] when the person asked for one, so
    /// that the two settings can be used one at a time.
    ///
    /// A text that is all line breaks becomes empty: there is no line left to
    /// keep.
    ///
    /// The change is one step of the undo history.
    pub fn trim_final_newlines(&mut self) -> Result<(), ApplyError> {
        let length = self.buffer.len();
        let text = self.buffer.slice(TextOffset(0)..length);
        let kept = text.trim_end_matches(['\n', '\r']).len();
        if kept == length.0 {
            return Ok(());
        }
        self.replace_edits(vec![(TextOffset(kept)..length, String::new())])
    }

    /// Puts one line break at the end of the file when it does not have one.
    ///
    /// This is what `files.insertFinalNewline` does. An empty file stays
    /// empty: there is no last line to end.
    ///
    /// The change is one step of the undo history.
    pub fn insert_final_newline(&mut self) -> Result<(), ApplyError> {
        let length = self.buffer.len();
        if length.0 == 0 {
            return Ok(());
        }
        let text = self.buffer.slice(TextOffset(0)..length);
        if text.ends_with('\n') {
            return Ok(());
        }
        self.replace_edits(vec![(length..length, "\n".to_owned())])
    }
}

/// How many bytes of the indentation of a line can be taken away.
///
/// A tab is one step, whatever the tab size says: it is one character in
/// the file, and taking half of it is not a thing that can be done.
fn how_much_can_be_taken_away(text: &str, indent: &Indent) -> usize {
    let trimmed = text.trim_start_matches(&[' ', '\t'][..]);
    let width = text.len() - trimmed.len();
    if width == 0 {
        return 0;
    }
    if text.starts_with('\t') {
        return 1;
    }
    width.min(indent.tab_size.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Editor;
    use mobius_text::TextOffset;

    #[test]
    fn a_file_of_tabs_says_that_it_is_indented_with_tabs() {
        let buffer = Buffer::new("fn main() {\n\tlet x = 1;\n}\n");
        let indent = detect(&buffer);
        assert!(!indent.insert_spaces);
    }

    #[test]
    fn a_file_of_spaces_says_how_many_there_are() {
        let buffer = Buffer::new("fn main() {\n  let x = 1;\n}\n");
        let indent = detect(&buffer);
        assert!(indent.insert_spaces);
        assert_eq!(indent.tab_size, 2);
    }

    #[test]
    fn a_file_with_four_spaces_is_indented_by_four() {
        let buffer = Buffer::new("fn main() {\n    let x = 1;\n}\n");
        assert_eq!(detect(&buffer).tab_size, 4);
    }

    #[test]
    fn a_file_without_indentation_keeps_the_default() {
        let buffer = Buffer::new("fn main() {}\n");
        assert_eq!(detect(&buffer), Indent::default());
    }

    #[test]
    fn the_tab_key_puts_one_step_at_the_caret() {
        let mut editor = Editor::new("one");
        editor
            .insert_indent(&Indent::default())
            .expect("the indent goes in");
        assert_eq!(editor.text(), "    one");
    }

    #[test]
    fn the_tab_key_indents_every_line_of_the_selection() {
        let mut editor = Editor::new("one\ntwo\nthree\n");
        editor.select_range(TextOffset(0), TextOffset(7));
        editor
            .indent_lines(&Indent::default())
            .expect("the lines are indented");
        assert_eq!(editor.text(), "    one\n    two\nthree\n");
    }

    #[test]
    fn the_shift_tab_key_takes_one_step_away() {
        let mut editor = Editor::new("    one\n    two\n");
        editor.select_range(TextOffset(0), TextOffset(11));
        editor
            .outdent_lines(&Indent::default())
            .expect("the lines are outdented");
        assert_eq!(editor.text(), "one\ntwo\n");
    }

    #[test]
    fn a_line_with_less_indentation_than_one_step_keeps_what_it_has() {
        let mut editor = Editor::new("  one\n");
        editor.select_range(TextOffset(0), TextOffset(5));
        editor
            .outdent_lines(&Indent::default())
            .expect("the line is outdented");
        assert_eq!(editor.text(), "one\n");
    }

    #[test]
    fn a_tab_is_one_step_whatever_the_tab_size_says() {
        let mut editor = Editor::new("\tone\n");
        editor.select_range(TextOffset(0), TextOffset(4));
        editor
            .outdent_lines(&Indent {
                tab_size: 4,
                insert_spaces: false,
            })
            .expect("the line is outdented");
        assert_eq!(editor.text(), "one\n");
    }

    #[test]
    fn the_indentation_is_one_step_of_the_undo_history() {
        let mut editor = Editor::new("one\n");
        editor.select_range(TextOffset(0), TextOffset(3));
        editor
            .indent_lines(&Indent::default())
            .expect("the lines are indented");
        editor.undo().expect("the undo goes through");
        assert_eq!(editor.text(), "one\n");
    }

    #[test]
    fn the_final_line_breaks_are_taken_away() {
        let mut editor = Editor::new("one\n\n\n");
        editor.trim_final_newlines().expect("the end is trimmed");
        assert_eq!(editor.text(), "one");
    }

    #[test]
    fn a_file_with_one_line_break_keeps_nothing_after_the_line() {
        let mut editor = Editor::new("one\n");
        editor.trim_final_newlines().expect("the end is trimmed");
        assert_eq!(editor.text(), "one");

        // A text that is only line breaks has no line left to keep.
        let mut blank = Editor::new("\n\n");
        blank.trim_final_newlines().expect("the end is trimmed");
        assert_eq!(blank.text(), "");
    }

    #[test]
    fn the_final_line_break_is_put_back() {
        let mut editor = Editor::new("one");
        editor.insert_final_newline().expect("the break goes in");
        assert_eq!(editor.text(), "one\n");
    }

    #[test]
    fn a_file_that_already_ends_with_a_line_break_is_not_given_another() {
        let mut editor = Editor::new("one\n\n");
        editor.insert_final_newline().expect("nothing to do");
        assert_eq!(editor.text(), "one\n\n");
    }

    #[test]
    fn an_empty_file_gets_no_line_break() {
        let mut editor = Editor::new("");
        editor.insert_final_newline().expect("nothing to do");
        assert_eq!(editor.text(), "");
    }

    #[test]
    fn the_end_of_the_file_is_one_step_of_the_undo_history() {
        let mut editor = Editor::new("one\n\n\n");
        editor.trim_final_newlines().expect("the end is trimmed");
        editor.undo().expect("the undo goes through");
        assert_eq!(editor.text(), "one\n\n\n");
    }
}
