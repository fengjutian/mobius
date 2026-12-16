//! The edits that work on whole lines.
//!
//! Moving a line, copying a line, joining lines, sorting them and deleting
//! them are all one change of the text: the lines that are touched become
//! another text, and the whole thing is one step of the undo history.
//!
//! The lines that are touched are the lines the selections reach into. A
//! selection that ends at the first column of a line has not reached that
//! line, so the line above it is the last one of the selection.

use mobius_text::{ApplyError, Buffer, TextOffset};

use crate::Editor;

impl Editor {
    /// Moves the lines the selections touch one line up.
    ///
    /// The lines that are already at the top of the document do not move:
    /// there is no line above them to swap with.
    pub fn move_lines_up(&mut self) -> Result<(), ApplyError> {
        self.move_the_lines(-1)
    }

    /// Moves the lines the selections touch one line down.
    pub fn move_lines_down(&mut self) -> Result<(), ApplyError> {
        self.move_the_lines(1)
    }

    /// Moves the lines the selections touch one line up or down.
    ///
    /// The lines are moved as blocks: the block of lines that are touched
    /// and the line next to it change places. Every line keeps the line
    /// break that ends it, so the text after the block does not move.
    fn move_the_lines(&mut self, direction: isize) -> Result<(), ApplyError> {
        let lines = self.lines_of_the_selections();
        let Some(&first) = lines.first() else {
            return Ok(());
        };
        let last = *lines.last().expect("there is a first line");
        let count = self.buffer.line_count();
        let (region_first, region_last) = if direction < 0 {
            if first == 0 {
                return Ok(());
            }
            (first - 1, last)
        } else {
            if last + 1 >= count {
                return Ok(());
            }
            (first, last + 1)
        };
        let chunks = self.line_chunks(region_first, region_last);
        let block = if direction < 0 {
            // The block of the lines that are touched, then the line above.
            let mut text = String::new();
            for chunk in &chunks[1..] {
                text.push_str(chunk);
            }
            text.push_str(&chunks[0]);
            text
        } else {
            // The line below, then the block of the lines that are touched.
            let mut text = String::new();
            text.push_str(&chunks[chunks.len() - 1]);
            for chunk in &chunks[..chunks.len() - 1] {
                text.push_str(chunk);
            }
            text
        };
        // The caret keeps its column and follows its line.
        let carets = self.carets_with_their_columns();
        let start = self.buffer.line_range(region_first).start;
        let end = self.end_of_the_region(region_last);
        self.replace_edits(vec![(start..end, block)])?;
        let moved: Vec<TextOffset> = carets
            .into_iter()
            .map(|(line, column)| {
                let line = if direction < 0 {
                    line.saturating_sub(1)
                } else {
                    line + 1
                };
                let range = self.buffer.line_range(line);
                TextOffset((range.start.0 + column).min(range.end.0))
            })
            .collect();
        self.put_the_carets(&moved);
        Ok(())
    }

    /// Copies the lines the selections touch one line down.
    ///
    /// The copy goes below the lines themselves: the text of the document
    /// grows by the lines that were copied.
    pub fn copy_lines_down(&mut self) -> Result<(), ApplyError> {
        self.copy_the_lines(1)
    }

    /// Copies the lines the selections touch one line up.
    pub fn copy_lines_up(&mut self) -> Result<(), ApplyError> {
        self.copy_the_lines(-1)
    }

    /// Copies the lines the selections touch one line up or down.
    fn copy_the_lines(&mut self, direction: isize) -> Result<(), ApplyError> {
        let lines = self.lines_of_the_selections();
        let Some(&first) = lines.first() else {
            return Ok(());
        };
        let last = *lines.last().expect("there is a first line");
        let count = self.buffer.line_count();
        let mut block = String::new();
        for line in first..=last {
            block.push_str(&self.buffer.line_text(line));
            block.push('\n');
        }
        let at = if direction < 0 {
            if first == 0 {
                return Ok(());
            }
            self.buffer.line_range(first).start
        } else if last + 1 < count {
            self.buffer.line_range(last + 1).start
        } else {
            // The copy goes after the last line of the document, and the
            // document may end without a line break.
            self.buffer.len()
        };
        let mut addition = String::new();
        if direction > 0 && at.0 > 0 && !self.buffer.slice(TextOffset(at.0 - 1)..at).ends_with('\n')
        {
            addition.push('\n');
        }
        addition.push_str(&block);
        self.replace_edits(vec![(at..at, addition)])
    }

    /// Joins the lines the selections touch into one line.
    ///
    /// The lines are joined with a space, and the whitespace at the start and
    /// the end of every line is taken away: the result is one line of text,
    /// not one line with spaces in it.
    pub fn join_lines(&mut self) -> Result<(), ApplyError> {
        let lines = self.lines_of_the_selections();
        if lines.len() < 2 {
            return Ok(());
        }
        let first = lines[0];
        let last = *lines.last().expect("there is a first line");
        let text: Vec<String> = (first..=last)
            .map(|line| self.buffer.line_text(line))
            .collect();
        let mut joined = text[0].trim_end().to_owned();
        for line in &text[1..] {
            joined.push(' ');
            joined.push_str(line.trim());
        }
        let start = self.buffer.line_range(first).start;
        let end = self.buffer.line_range(last).end;
        self.replace_edits(vec![(start..end, joined)])
    }

    /// Sorts the lines the selections touch.
    ///
    /// The lines are sorted by the text they hold, with the whitespace at
    /// their ends taken away: the order of the code is the order of the code,
    /// not the order of the spaces around it.
    pub fn sort_lines(&mut self) -> Result<(), ApplyError> {
        let lines = self.lines_of_the_selections();
        if lines.len() < 2 {
            return Ok(());
        }
        let first = lines[0];
        let last = *lines.last().expect("there is a first line");
        let mut text: Vec<String> = (first..=last)
            .map(|line| self.buffer.line_text(line))
            .collect();
        text.sort_by(|left, right| {
            let left_key = left.trim().to_lowercase();
            let right_key = right.trim().to_lowercase();
            left_key.cmp(&right_key).then_with(|| left.cmp(right))
        });
        let start = self.buffer.line_range(first).start;
        let end = self.buffer.line_range(last).end;
        self.replace_edits(vec![(start..end, text.join("\n"))])
    }

    /// Deletes the lines the selections touch.
    ///
    /// The line breaks that belonged to the lines go with them: the text
    /// that is left is the text of the lines that were not deleted.
    pub fn delete_lines(&mut self) -> Result<(), ApplyError> {
        let lines = self.lines_of_the_selections();
        let Some(&first) = lines.first() else {
            return Ok(());
        };
        let last = *lines.last().expect("there is a first line");
        let start = self.buffer.line_range(first).start;
        let end = if last + 1 < self.buffer.line_count() {
            self.buffer.line_range(last + 1).start
        } else {
            self.buffer.len()
        };
        self.replace_edits(vec![(start..end, String::new())])
    }

    /// The text of the lines, each with the line break that ends it.
    ///
    /// The last line of the document may have no line break: a document that
    /// ends without one is a document that ends where it ends.
    fn line_chunks(&self, first: usize, last: usize) -> Vec<String> {
        (first..=last)
            .map(|line| {
                let range = self.buffer.line_range(line);
                let mut chunk = self.buffer.slice(range.clone());
                let next = if line + 1 < self.buffer.line_count() {
                    self.buffer.line_range(line + 1).start
                } else {
                    self.buffer.len()
                };
                if next.0 > range.end.0 {
                    chunk.push_str(&self.buffer.slice(range.end..next));
                }
                chunk
            })
            .collect()
    }

    /// Where the region of the lines ends.
    ///
    /// The region ends at the end of the last line of the document, or at
    /// the start of the line after it.
    fn end_of_the_region(&self, last: usize) -> TextOffset {
        if last + 1 < self.buffer.line_count() {
            self.buffer.line_range(last + 1).start
        } else {
            self.buffer.len()
        }
    }

    /// The carets of the document, with the line and the column of each.
    fn carets_with_their_columns(&self) -> Vec<(usize, usize)> {
        self.selections
            .iter()
            .map(|selection| {
                let head = selection.head(&self.buffer);
                let line = self.buffer.line_of_offset(head.0);
                let column = head.0 - self.buffer.line_range(line).start.0;
                (line, column)
            })
            .collect()
    }
}

/// Whether the text of a buffer ends with a line break.
#[allow(dead_code)]
fn ends_with_a_break(buffer: &Buffer) -> bool {
    let len = buffer.len().0;
    len > 0
        && buffer
            .slice(TextOffset(len - 1)..TextOffset(len))
            .ends_with('\n')
}

#[cfg(test)]
mod tests {
    use crate::Editor;
    use mobius_text::TextOffset;

    fn editor_with(text: &str) -> Editor {
        Editor::new(text)
    }

    #[test]
    fn a_line_can_be_moved_up() {
        let mut editor = editor_with("one\ntwo\nthree\n");
        editor.select_range(TextOffset(4), TextOffset(4));
        editor.move_lines_up().expect("the line moves");
        assert_eq!(editor.text(), "two\none\nthree\n");
    }

    #[test]
    fn a_line_can_be_moved_down() {
        let mut editor = editor_with("one\ntwo\nthree\n");
        editor.select_range(TextOffset(0), TextOffset(0));
        editor.move_lines_down().expect("the line moves");
        assert_eq!(editor.text(), "two\none\nthree\n");
    }

    #[test]
    fn the_first_line_has_no_line_above_it() {
        let mut editor = editor_with("one\ntwo\n");
        editor.select_range(TextOffset(0), TextOffset(0));
        editor.move_lines_up().expect("the line stays");
        assert_eq!(editor.text(), "one\ntwo\n");
    }

    #[test]
    fn the_last_line_has_no_line_below_it() {
        let mut editor = editor_with("one\ntwo");
        editor.select_range(TextOffset(4), TextOffset(4));
        editor.move_lines_down().expect("the line stays");
        assert_eq!(editor.text(), "one\ntwo");
    }

    #[test]
    fn a_moved_line_keeps_the_line_break_that_ends_the_document() {
        let mut editor = editor_with("one\ntwo\n");
        editor.select_range(TextOffset(4), TextOffset(4));
        editor.move_lines_up().expect("the line moves");
        assert_eq!(editor.text(), "two\none\n");
    }

    #[test]
    fn the_caret_follows_its_line_when_the_line_moves() {
        let mut editor = editor_with("one\ntwo\n");
        editor.select_range(TextOffset(5), TextOffset(5));
        editor.move_lines_up().expect("the line moves");
        assert_eq!(editor.text(), "two\none\n");
        assert_eq!(editor.caret(), TextOffset(1));
    }

    #[test]
    fn a_line_can_be_copied_down() {
        let mut editor = editor_with("one\ntwo\n");
        editor.select_range(TextOffset(0), TextOffset(0));
        editor.copy_lines_down().expect("the line is copied");
        assert_eq!(editor.text(), "one\none\ntwo\n");
    }

    #[test]
    fn the_copy_of_the_last_line_starts_on_a_line_of_its_own() {
        let mut editor = editor_with("one\ntwo");
        editor.select_range(TextOffset(4), TextOffset(4));
        editor.copy_lines_down().expect("the line is copied");
        assert_eq!(editor.text(), "one\ntwo\ntwo\n");
    }

    #[test]
    fn lines_can_be_joined() {
        let mut editor = editor_with("one\ntwo\nthree\n");
        editor.select_range(TextOffset(0), TextOffset(12));
        editor.join_lines().expect("the lines are joined");
        assert_eq!(editor.text(), "one two three\n");
    }

    #[test]
    fn lines_can_be_sorted() {
        let mut editor = editor_with("pear\napple\norange\n");
        editor.select_range(TextOffset(0), TextOffset(16));
        editor.sort_lines().expect("the lines are sorted");
        assert_eq!(editor.text(), "apple\norange\npear\n");
    }

    #[test]
    fn lines_can_be_deleted() {
        let mut editor = editor_with("one\ntwo\nthree\n");
        editor.select_range(TextOffset(4), TextOffset(4));
        editor.delete_lines().expect("the line is deleted");
        assert_eq!(editor.text(), "one\nthree\n");
    }

    #[test]
    fn the_move_is_one_step_of_the_undo_history() {
        let mut editor = editor_with("one\ntwo\n");
        editor.select_range(TextOffset(0), TextOffset(0));
        editor.move_lines_down().expect("the line moves");
        editor.undo().expect("the undo goes through");
        assert_eq!(editor.text(), "one\ntwo\n");
    }
}
