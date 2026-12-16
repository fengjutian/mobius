//! Turning the comments of a language on and off.
//!
//! A language says how a comment is written: `//` for a line of Rust, `#`
//! for a line of Python, `/* */` for a block. The editor does not know that
//! by itself — the language configuration says it — so the tokens are given
//! to the editor when the command runs.
//!
//! Toggling a comment is one change of the text: the lines that are touched
//! become other lines, and the whole thing is one step of the undo history.

use mobius_text::{ApplyError, TextOffset};

use crate::Editor;

impl Editor {
    /// Adds the comment to every line the selections touch, or takes it away.
    ///
    /// The comment goes after the indentation of the line, the way it is
    /// written in the file: `    // the line`.
    ///
    /// When every line of the selection already has the comment, the comment
    /// is taken away instead of being added a second time.
    pub fn toggle_line_comment(&mut self, token: &str) -> Result<(), ApplyError> {
        if token.is_empty() {
            return Ok(());
        }
        let lines = self.lines_of_the_selections();
        if lines.is_empty() {
            return Ok(());
        }
        let all_commented = lines
            .iter()
            .all(|line| self.line_is_commented(*line, token));
        let mut edits = Vec::new();
        for line in lines {
            let range = self.buffer.line_range(line);
            let text = self.buffer.slice(range.clone());
            if all_commented {
                let Some((from, to)) = where_the_comment_is(&text, token) else {
                    continue;
                };
                edits.push((
                    TextOffset(range.start.0 + from)..TextOffset(range.start.0 + to),
                    String::new(),
                ));
            } else {
                let indentation = text.len() - text.trim_start_matches(&[' ', '\t'][..]).len();
                let at = TextOffset(range.start.0 + indentation);
                let mut addition = String::from(token);
                // The comment and the text it comments are two things: there
                // is a space between them.
                let rest = &text[indentation..];
                if !rest.starts_with(' ') && !rest.is_empty() {
                    addition.push(' ');
                }
                edits.push((at..at, addition));
            }
        }
        self.replace_edits(edits)
    }

    /// Wraps the selection in a block comment, or takes it out.
    ///
    /// The text that is already wrapped in the comment is unwrapped: the
    /// comment is taken away and the text it held stays.
    pub fn toggle_block_comment(&mut self, start: &str, end: &str) -> Result<(), ApplyError> {
        if start.is_empty() || end.is_empty() {
            return Ok(());
        }
        let mut edits = Vec::new();
        for range in self.selection_ranges() {
            let text = self.buffer.slice(range.clone());
            let unwrapped = text
                .strip_prefix(start)
                .and_then(|rest| rest.strip_suffix(end));
            match unwrapped {
                Some(inner) => edits.push((range, inner.to_owned())),
                None => edits.push((range, format!("{start}{text}{end}"))),
            }
        }
        self.replace_edits(edits)
    }

    /// Whether the line already has the comment at the start of its text.
    fn line_is_commented(&self, line: usize, token: &str) -> bool {
        let range = self.buffer.line_range(line);
        let text = self.buffer.slice(range);
        where_the_comment_is(&text, token).is_some()
    }
}

/// Where the comment of a line is, if the line has one.
///
/// The comment is the token right after the indentation of the line. The
/// space that follows it belongs to the comment as well: taking the comment
/// away takes the space with it, so that the line is the line it was before
/// the comment was put in.
fn where_the_comment_is(text: &str, token: &str) -> Option<(usize, usize)> {
    let indentation = text.len() - text.trim_start_matches(&[' ', '\t'][..]).len();
    let rest = &text[indentation..];
    if !rest.starts_with(token) {
        return None;
    }
    let mut end = indentation + token.len();
    if rest[token.len()..].starts_with(' ') {
        end += 1;
    }
    Some((indentation, end))
}

#[cfg(test)]
mod tests {
    use crate::Editor;
    use mobius_text::TextOffset;

    #[test]
    fn a_line_gets_the_comment_of_its_language() {
        let mut editor = Editor::new("let x = 1;\n");
        editor.select_range(TextOffset(0), TextOffset(10));
        editor
            .toggle_line_comment("//")
            .expect("the comment goes in");
        assert_eq!(editor.text(), "// let x = 1;\n");
    }

    #[test]
    fn the_comment_goes_after_the_indentation() {
        let mut editor = Editor::new("    let x = 1;\n");
        editor.select_range(TextOffset(0), TextOffset(14));
        editor
            .toggle_line_comment("//")
            .expect("the comment goes in");
        assert_eq!(editor.text(), "    // let x = 1;\n");
    }

    #[test]
    fn the_comment_is_taken_away_again() {
        let mut editor = Editor::new("// let x = 1;\n");
        editor.select_range(TextOffset(0), TextOffset(11));
        editor
            .toggle_line_comment("//")
            .expect("the comment goes away");
        assert_eq!(editor.text(), "let x = 1;\n");
    }

    #[test]
    fn a_line_that_has_no_comment_gets_one_when_the_others_have_it() {
        // The comment is put in when not every line has it: the lines of the
        // selection are one thing, and half of them commented is not a thing
        // anybody wants to keep.
        let mut editor = Editor::new("// let x = 1;\nlet y = 2;\n");
        editor.select_range(TextOffset(0), TextOffset(21));
        editor
            .toggle_line_comment("//")
            .expect("the comments go in");
        assert_eq!(editor.text(), "// // let x = 1;\n// let y = 2;\n");
    }

    #[test]
    fn every_line_of_the_selection_gets_the_comment() {
        let mut editor = Editor::new("one\ntwo\n");
        editor.select_range(TextOffset(0), TextOffset(7));
        editor.toggle_line_comment("#").expect("the comments go in");
        assert_eq!(editor.text(), "# one\n# two\n");
    }

    #[test]
    fn a_block_comment_wraps_the_selection() {
        let mut editor = Editor::new("one\ntwo\n");
        editor.select_range(TextOffset(0), TextOffset(7));
        editor
            .toggle_block_comment("/*", "*/")
            .expect("the comment goes in");
        assert_eq!(editor.text(), "/*one\ntwo*/\n");
    }

    #[test]
    fn a_block_comment_is_taken_away_again() {
        let mut editor = Editor::new("/*one\ntwo*/\n");
        editor.select_range(TextOffset(0), TextOffset(11));
        editor
            .toggle_block_comment("/*", "*/")
            .expect("the comment goes away");
        assert_eq!(editor.text(), "one\ntwo\n");
    }

    #[test]
    fn the_comment_is_one_step_of_the_undo_history() {
        let mut editor = Editor::new("let x = 1;\n");
        editor.select_range(TextOffset(0), TextOffset(10));
        editor
            .toggle_line_comment("//")
            .expect("the comment goes in");
        editor.undo().expect("the undo goes through");
        assert_eq!(editor.text(), "let x = 1;\n");
    }
}
