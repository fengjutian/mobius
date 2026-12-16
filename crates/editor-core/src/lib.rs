use std::ops::Range;

pub mod comment;
pub mod indent;
pub mod lines;
pub mod select;
pub mod snippet;

use mobius_text::{
    Anchor, ApplyError, Bias, Buffer, BufferChange, BufferSnapshot, TextEdit, TextOffset,
    Transaction,
};

/// The current selection, expressed as two anchors.
///
/// Anchors are re-resolved against the buffer after every edit, so the
/// selection keeps pointing at the same text instead of at a stale byte
/// offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    /// The fixed end of the selection.
    pub anchor: Anchor,
    /// The end that follows the caret.
    pub head: Anchor,
}

impl Selection {
    /// The selected range, in byte offsets.
    pub fn range(&self, buffer: &Buffer) -> Range<TextOffset> {
        let anchor = buffer.resolve_anchor(&self.anchor).unwrap_or_default();
        let head = buffer.resolve_anchor(&self.head).unwrap_or_default();
        anchor.min(head)..anchor.max(head)
    }

    /// The caret position, in bytes.
    pub fn head(&self, buffer: &Buffer) -> TextOffset {
        buffer.resolve_anchor(&self.head).unwrap_or_default()
    }

    pub fn is_empty(&self, buffer: &Buffer) -> bool {
        self.range(buffer).is_empty()
    }
}

/// One step of the undo or redo history.
///
/// Every entry describes a single step in one direction:
///
/// - `transaction` transforms the state before the step into the state after
///   it;
/// - `carets_from` are the carets of the state before the step;
/// - `carets_to` are the carets of the state after the step.
///
/// The undo stack therefore holds the inverse of every edit, and the redo
/// stack holds the edits themselves. Because the history is only ever walked
/// in strict LIFO order, the byte offsets recorded here always belong to the
/// coordinate space the step is applied in.
#[derive(Clone, Debug)]
struct HistoryEntry {
    transaction: Transaction,
    carets_from: Vec<TextOffset>,
    carets_to: Vec<TextOffset>,
}

/// The undo information of one edit.
///
/// The inverse transaction is what takes the document back to the state
/// before the edit, and the carets are the carets from before and after it.
/// Whoever hands this step to the workspace undo stack takes this entry.
#[derive(Clone, Debug)]
pub struct UndoEntry {
    /// The inverse transaction that takes the document back before the edit.
    pub inverse: Transaction,
    /// The carets before the edit.
    pub carets_from: Vec<TextOffset>,
    /// The carets after the edit.
    pub carets_to: Vec<TextOffset>,
}

/// The editing state of one document.
#[derive(Clone, Debug)]
pub struct Editor {
    buffer: Buffer,
    /// The selections, in the order of the text.
    ///
    /// There is always at least one. The first one is the primary selection;
    /// the others are the extra carets of a multi-cursor edit.
    selections: Vec<Selection>,
    /// The undo stack holds the inverse of every edit, and the redo
    /// stack holds the edits themselves. Because the history is only ever walked
    /// in strict LIFO order, the byte offsets recorded here always belong to the
    /// coordinate space the step is applied in.
    undo_stack: Vec<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    /// What the last change to the buffer was.
    ///
    /// The syntax highlighter needs to know how the text moved to follow the
    /// tree of the last parse, and the buffer only keeps the text that is
    /// there now.
    last_change: Option<BufferChange>,
    /// Where the caret has been, so that the cursor undo can go back to it.
    ///
    /// This is a stack of its own: the undo of the text is about what the
    /// text said, this one is about where the caret was. The stack is
    /// emptied when the text changes, because a place in the old text is no
    /// place in the new one.
    cursor_undo: Vec<Vec<(TextOffset, TextOffset)>>,
}

impl Default for Editor {
    fn default() -> Self {
        Editor::new("")
    }
}

impl Editor {
    pub fn new(text: impl Into<String>) -> Self {
        let mut editor = Editor {
            buffer: Buffer::new(text),
            selections: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_change: None,
            cursor_undo: Vec::new(),
        };
        editor.put_the_carets(&[TextOffset(0)]);
        editor
    }

    /// Replaces the buffer's contents with `text`.
    ///
    /// Loading a file starts a fresh editing session: the undo history is
    /// cleared, because undoing past the moment the file was opened would
    /// restore text that was never in the buffer, and the selection moves to
    /// the start of the document.
    pub fn load_text(&mut self, text: impl Into<String>) {
        self.buffer = Buffer::new(text);
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_change = None;
        self.forget_the_cursors();
        self.put_the_carets(&[TextOffset(0)]);
    }

    /// What the last change to the buffer was.
    ///
    /// The change holds the edits that were applied and the text that they
    /// replaced. A parser that keeps a tree of the text needs both to follow
    /// the text as it moves.
    pub fn last_change(&self) -> Option<&BufferChange> {
        self.last_change.as_ref()
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    pub fn buffer_mut(&mut self) -> &mut Buffer {
        &mut self.buffer
    }

    /// An immutable view of the buffer that shares its text instead of
    /// copying it.
    pub fn snapshot(&self) -> BufferSnapshot {
        self.buffer.snapshot()
    }

    pub fn text(&self) -> String {
        self.buffer.text()
    }

    /// The version of the buffer, without copying the text.
    ///
    /// Neither `version()` nor `snapshot()` copies the document: a snapshot
    /// shares the rope, so anything that only needs the version can read it
    /// here and anything that needs a stable view can take a snapshot.
    pub fn version(&self) -> mobius_text::BufferVersion {
        self.buffer.version()
    }

    /// The text before the caret.
    ///
    /// This copies the whole prefix, so it costs as much as the document is
    /// long. Anything that runs while typing should use
    /// [`Editor::line_prefix_at_caret`] or [`Editor::char_before_caret`].
    pub fn text_before_caret(&self) -> String {
        let caret = self.caret();
        self.buffer.slice(TextOffset(0)..caret)
    }

    /// The text after the caret.
    ///
    /// This copies the whole suffix, so it costs as much as the document is
    /// long. Anything that runs while typing should use
    /// [`Editor::char_after_caret`].
    pub fn text_after_caret(&self) -> String {
        let caret = self.caret();
        self.buffer.slice(caret..self.buffer.len())
    }

    /// The text of the caret's line, from the line start up to the caret.
    ///
    /// The cost is the length of the line, not the length of the document.
    pub fn line_prefix_at_caret(&self) -> String {
        self.buffer.line_prefix(self.caret())
    }

    /// The character that ends at or before the caret.
    pub fn char_before_caret(&self) -> Option<char> {
        self.buffer.char_before(self.caret())
    }

    /// The character that starts at or after the caret.
    pub fn char_after_caret(&self) -> Option<char> {
        self.buffer.char_after(self.caret())
    }

    /// Every selection, in the order of the text.
    pub fn selections(&self) -> &[Selection] {
        &self.selections
    }

    /// The primary selection: the topmost one.
    pub fn selection(&self) -> &Selection {
        &self.selections[0]
    }

    /// The caret position of the primary selection, in bytes.
    pub fn caret(&self) -> TextOffset {
        self.selection().head(&self.buffer)
    }

    /// The position of every caret, in bytes.
    pub fn carets(&self) -> Vec<TextOffset> {
        self.selections
            .iter()
            .map(|selection| selection.head(&self.buffer))
            .collect()
    }

    /// How many carets there are.
    pub fn cursor_count(&self) -> usize {
        self.selections.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Inserts `text` at every caret, replacing the selections when there are
    /// any.
    pub fn insert(&mut self, text: &str) -> Result<(), ApplyError> {
        let ranges = self
            .selections
            .iter()
            .map(|selection| selection.range(&self.buffer))
            .collect();
        self.replace_ranges(ranges, text)
    }

    /// The text that is selected.
    ///
    /// Nothing is selected: `None`. More than one selection: the texts are
    /// joined with a line break, the way the clipboard of a system wants it.
    pub fn selected_text(&self) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        for selection in &self.selections {
            let range = selection.range(&self.buffer);
            if range.is_empty() {
                continue;
            }
            parts.push(self.buffer.slice(range));
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("\n"))
        }
    }

    /// Takes the selected text out of the document.
    ///
    /// The text goes away in one step: one undo brings all of it back.
    pub fn delete_selections(&mut self) -> Result<(), ApplyError> {
        let ranges = self
            .selections
            .iter()
            .map(|selection| selection.range(&self.buffer))
            .collect();
        self.replace_ranges(ranges, "")
    }

    /// Puts `text` where the selections are.
    ///
    /// One selection: the whole text goes in there. More than one: the text
    /// is split into lines and the lines are given out one by one, the way
    /// the other editors do it. The lines that are left over go into the
    /// last selection, and a selection that has no line of its own keeps
    /// the text it had.
    ///
    /// The text goes in as one step: one undo takes it out again.
    pub fn paste_text(&mut self, text: &str) -> Result<(), ApplyError> {
        let ranges: Vec<Range<TextOffset>> = self
            .selections
            .iter()
            .map(|selection| selection.range(&self.buffer))
            .collect();
        if ranges.len() <= 1 {
            return self.replace_ranges(ranges, text);
        }
        let lines: Vec<&str> = text.split('\n').collect();
        let mut edits: Vec<(Range<TextOffset>, String)> = Vec::new();
        for (index, range) in ranges.iter().enumerate() {
            let Some(line) = lines.get(index).copied() else {
                // There is no line for this selection: it keeps what it has.
                continue;
            };
            edits.push((range.clone(), line.to_owned()));
        }
        // The lines that are left over go into the last selection.
        if lines.len() > ranges.len() {
            let rest = lines[ranges.len() - 1..].join("\n");
            if let Some(last) = edits.last_mut() {
                last.1 = rest;
            }
        }
        self.replace_edits(edits)
    }

    /// Deletes the selection, or the character before the caret, at every
    /// caret.
    pub fn backspace(&mut self) -> Result<(), ApplyError> {
        let ranges = self
            .selections
            .iter()
            .map(|selection| {
                let range = selection.range(&self.buffer);
                if !range.is_empty() {
                    return range;
                }
                let caret = selection.head(&self.buffer);
                if caret.0 == 0 {
                    return TextOffset(0)..TextOffset(0);
                }
                let previous = self.buffer.prev_char_boundary(caret);
                previous..caret
            })
            .collect();
        self.replace_ranges(ranges, "")
    }

    /// Deletes the character after every caret.
    pub fn delete_forward(&mut self) -> Result<(), ApplyError> {
        let ranges = self
            .selections
            .iter()
            .map(|selection| {
                let range = selection.range(&self.buffer);
                if !range.is_empty() {
                    return range;
                }
                let caret = selection.head(&self.buffer);
                if caret.0 >= self.buffer.len().0 {
                    return caret..caret;
                }
                let next = self.buffer.next_char_boundary(caret);
                caret..next
            })
            .collect();
        self.replace_ranges(ranges, "")
    }

    /// 删掉光标左边的那一个词。
    ///
    /// VS Code 的 Ctrl+Backspace 是这么做的：光标左边紧挨着的那一串空白先被
    /// 吃掉。一串空白有两个以上的时候，光标就站在空白里，删掉的是那串空白，
    /// 词留在原地；空白只有一个的时候，它不够吃，词跟它一起走。
    ///
    /// 空白不算词的一部分，所以词和光标之间的那点空白是跟着词一起走的；光标
    /// 站在词中间的时候，删掉的是词的前半截。
    ///
    /// 词是字母、数字和下划线连起来的东西；标点这些自己是一个词。这一行左
    /// 边没有词的时候，它接到上一行后面去，VS Code 也是这么做的。
    ///
    /// 每一个光标都删自己那一段，整件事是文本的一次变化：一次撤销就把它们
    /// 全拿回来。
    pub fn delete_word_left(&mut self) -> Result<(), ApplyError> {
        let ranges = self
            .selections
            .iter()
            .map(|selection| self.the_range_to_delete_on_the_left(selection))
            .collect();
        self.replace_ranges(ranges, "")
    }

    /// 删掉光标右边的那一个词。
    ///
    /// VS Code 的 Ctrl+Delete 是这么做的：光标右边紧挨着的那一串空白先被吃
    /// 掉，删到下一个词的开头；光标右边是词的时候，删掉的是那一个词。
    ///
    /// 空白不算词的一部分，所以光标站在词中间的时候，删掉的是词剩下的那一
    /// 半；光标站在词后面的时候，删掉的是空白，词还在。
    ///
    /// 这一行右边没有词的时候，下一行接上来，接到下一个词的开头；文件的最
    /// 后面没有东西可删。
    ///
    /// 每一个光标都删自己那一段，整件事是文本的一次变化：一次撤销就把它们
    /// 全拿回来。
    pub fn delete_word_right(&mut self) -> Result<(), ApplyError> {
        let ranges = self
            .selections
            .iter()
            .map(|selection| self.the_range_to_delete_on_the_right(selection))
            .collect();
        self.replace_ranges(ranges, "")
    }

    /// 光标左边的那一段是要删掉的哪儿。
    ///
    /// 选区不是空的时候删的是选区：词在选区里面的时候，先把选区拿掉。
    fn the_range_to_delete_on_the_left(&self, selection: &Selection) -> Range<TextOffset> {
        let range = selection.range(&self.buffer);
        if !range.is_empty() {
            return range;
        }
        let caret = selection.head(&self.buffer);
        let line = self.buffer.line_of_offset(caret.0);
        let line_range = self.buffer.line_range(line);
        let text = self.buffer.line_text(line);
        let column = caret.0 - line_range.start.0;

        // 光标左边紧挨着的那一串空白：有两个以上的时候先把空白吃掉，词留在
        // 原地。这是 VS Code 的空白启发式。
        let spaces = the_start_of_the_spaces_on_the_left(&text, column);
        if column - spaces >= 2 {
            return TextOffset(line_range.start.0 + spaces)..caret;
        }

        if let Some(start) = the_start_of_the_word_on_the_left(&text, column) {
            return TextOffset(line_range.start.0 + start)..caret;
        }

        // 这一行左边没有词：光标不在行首的时候，删掉的是这一行前面的空白；
        // 在行首的时候，这一行接到上一行后面去。
        if column > 0 {
            return line_range.start..caret;
        }
        if line == 0 {
            // 文件的开头，左边没有东西可以删。
            return caret..caret;
        }
        let previous = self.buffer.line_range(line - 1);
        previous.end..caret
    }

    /// 光标右边的那一段是要删掉的哪儿。
    fn the_range_to_delete_on_the_right(&self, selection: &Selection) -> Range<TextOffset> {
        let range = selection.range(&self.buffer);
        if !range.is_empty() {
            return range;
        }
        let caret = selection.head(&self.buffer);
        let line = self.buffer.line_of_offset(caret.0);
        let line_range = self.buffer.line_range(line);
        let text = self.buffer.line_text(line);
        let column = caret.0 - line_range.start.0;

        // 文件的最后面：右边没有东西了。
        if line + 1 == self.buffer.line_count() && column == text.len() {
            return caret..caret;
        }

        // 光标右边紧挨着的那一串空白先被吃掉，删到下一个词的开头。
        let spaces = the_end_of_the_spaces_on_the_right(&text, column);
        if spaces > column {
            return caret..TextOffset(line_range.start.0 + spaces);
        }

        if column < text.len() {
            // 右边有词：删掉它。光标站在词的中间的时候，删掉的是词剩下的那
            // 一半。
            let end = the_end_of_the_word_on_the_right(&text, column)
                .expect("there is a word on the right of the caret");
            return caret..TextOffset(line_range.start.0 + end);
        }

        // 行尾：下一行接上来，接到下一个词的开头。
        let next = self.buffer.line_range(line + 1);
        let next_text = self.buffer.line_text(line + 1);
        let spaces = the_end_of_the_spaces_on_the_right(&next_text, 0);
        caret..TextOffset(next.start.0 + spaces)
    }

    /// 在光标所在的那一行下面插一行。
    ///
    /// VS Code 的做法是：在那一行的末尾按一次回车。文字不被切开——光标前面的
    /// 东西留在原行，后面没有东西了——新行是空的，只有照抄过来的缩进。
    ///
    /// 每一个光标都要一行，整件事是文本的一次变化：一次撤销就把它们全拿回来。
    pub fn insert_line_below(&mut self) -> Result<(), ApplyError> {
        let (edits, carets) = self.the_lines_below_the_carets();
        if edits.is_empty() {
            return Ok(());
        }
        self.replace_edits(edits)?;
        self.put_the_carets(&carets);
        Ok(())
    }

    /// 在光标所在的那一行上面插一行。
    ///
    /// 原来那一行整个往下挪，文字一个字也不动，新行是空的，只有照抄过来的
    /// 缩进——抄的是上面那一行的缩进，和 VS Code 一样。
    ///
    /// 第一行是例外：VS Code 在最上面插一行的时候光标不动，因为它没有上面
    /// 那一行可以照抄。这里也是不动。
    ///
    /// 每一个光标都要一行，整件事是文本的一次变化：一次撤销就把它们全拿回来。
    pub fn insert_line_above(&mut self) -> Result<(), ApplyError> {
        let (edits, carets) = self.the_lines_above_the_carets();
        if edits.is_empty() {
            return Ok(());
        }
        self.replace_edits(edits)?;
        self.put_the_carets(&carets);
        Ok(())
    }

    /// 在每一个光标下面放一行的那些改动，以及跟着这些改动走的那些光标。
    ///
    /// 改动落在那一行的末尾：行尾多出一行，空的，只有缩进。文字没有被切开，
    /// 这是 VS Code 的做法——那一行里的东西都留在原行。
    fn the_lines_below_the_carets(&self) -> (Vec<(Range<TextOffset>, String)>, Vec<TextOffset>) {
        let mut edits = Vec::new();
        let mut carets = Vec::new();
        // 每一行的改动都排在前面那一行的后面，所以前面长出来多少，后面的
        // 光标就要往后挪多少。
        let mut shift = 0isize;
        for (line, offsets) in self.the_lines_of_the_carets() {
            let range = self.buffer.line_range(line);
            let text = self.buffer.slice(range.clone());
            let indent = self.indent_of_the_line(line);
            // 每一个光标都要一行：行尾多一行，空的，只有照抄过来的缩进。
            let mut new_text = String::new();
            new_text.push_str(&text);
            let mut ends = Vec::with_capacity(offsets.len());
            for _ in &offsets {
                new_text.push('\n');
                new_text.push_str(&indent);
                ends.push(new_text.len());
            }
            // 光标站在新行缩进后面：那正是人想写下一行的地方。
            for end in ends {
                let caret = range.start.0 as isize + shift + end as isize;
                carets.push(TextOffset(caret as usize));
            }
            shift += new_text.len() as isize - (range.end.0 - range.start.0) as isize;
            edits.push((range, new_text));
        }
        (edits, carets)
    }

    /// 在每一个光标上面放一行的那些改动，以及跟着这些改动走的那些光标。
    ///
    /// 新行放在原行的前面，原行的文字一个字也不动，只是往下挪了。改动的
    /// 位置是上面那一行的末尾：VS Code 就是在那一行的末尾按的回车。
    fn the_lines_above_the_carets(&self) -> (Vec<(Range<TextOffset>, String)>, Vec<TextOffset>) {
        let mut edits = Vec::new();
        let mut carets = Vec::new();
        let mut shift = 0isize;
        for (line, offsets) in self.the_lines_of_the_carets() {
            if line == 0 {
                // 最上面那一行：上面没有行可以照抄，VS Code 在这儿放一个空行，
                // 光标不动。这里也是不动：光标只是往后挪了那么多个字节。
                let mut new_text = String::new();
                for _ in &offsets {
                    new_text.push('\n');
                }
                for offset in &offsets {
                    let caret = offset.0 as isize + shift + offsets.len() as isize;
                    carets.push(TextOffset(caret as usize));
                }
                shift += new_text.len() as isize;
                edits.push((TextOffset(0)..TextOffset(0), new_text));
                continue;
            }
            let above = line - 1;
            let range = self.buffer.line_range(above);
            let text = self.buffer.slice(range.clone());
            // The indentation of the new line is the one of the line above:
            // VS Code presses the enter key at the end of that line.
            let indent = self.indent_of_the_line(above);
            let mut new_text = String::new();
            new_text.push_str(&text);
            let mut ends = Vec::with_capacity(offsets.len());
            for _ in &offsets {
                new_text.push('\n');
                new_text.push_str(&indent);
                ends.push(new_text.len());
            }
            // 光标站在新行缩进后面：那正是人想写上一行的地方。
            for end in ends {
                let caret = range.start.0 as isize + shift + end as isize;
                carets.push(TextOffset(caret as usize));
            }
            shift += new_text.len() as isize - (range.end.0 - range.start.0) as isize;
            edits.push((range, new_text));
        }
        (edits, carets)
    }

    /// 光标都在哪几行上，每一行上又有哪几个光标。
    ///
    /// 光标是按文字的顺序排着的，所以同一行上的光标在名单里是挨着的。
    fn the_lines_of_the_carets(&self) -> Vec<(usize, Vec<TextOffset>)> {
        let mut lines: Vec<(usize, Vec<TextOffset>)> = Vec::new();
        for selection in &self.selections {
            let caret = selection.head(&self.buffer);
            let line = self.buffer.line_of_offset(caret.0);
            if let Some((current, offsets)) = lines.last_mut()
                && *current == line
            {
                offsets.push(caret);
                continue;
            }
            lines.push((line, vec![caret]));
        }
        lines
    }

    /// 一行开头的那些空白，也就是这一行的缩进。
    ///
    /// 空格和制表符都算缩进：文件是怎么写的，就怎么认。
    fn indent_of_the_line(&self, line: usize) -> String {
        let text = self.buffer.line_text(line);
        let trimmed = text.trim_start_matches([' ', '\t']);
        text[..text.len() - trimmed.len()].to_owned()
    }

    /// Extends every selection one character to the left.
    ///
    /// The anchor of a selection stays where it is and its head moves, which
    /// is what holding Shift does.
    pub fn extend_left(&mut self) {
        let heads: Vec<TextOffset> = self
            .selections
            .iter()
            .map(|selection| self.buffer.prev_char_boundary(selection.head(&self.buffer)))
            .collect();
        self.set_selection_heads(&heads);
    }

    /// Extends every selection one character to the right.
    pub fn extend_right(&mut self) {
        let heads: Vec<TextOffset> = self
            .selections
            .iter()
            .map(|selection| self.buffer.next_char_boundary(selection.head(&self.buffer)))
            .collect();
        self.set_selection_heads(&heads);
    }

    /// Moves the head of every selection, keeping the anchors.
    pub fn set_selection_heads(&mut self, heads: &[TextOffset]) {
        self.remember_the_cursor();
        for (selection, head) in self.selections.iter_mut().zip(heads) {
            self.buffer.release_anchor(&selection.head);
            selection.head = self.buffer.anchor(*head, Bias::Right);
        }
    }

    pub fn move_left(&mut self) {
        let carets: Vec<TextOffset> = self
            .selections
            .iter()
            .map(|selection| {
                let range = selection.range(&self.buffer);
                if range.is_empty() {
                    self.buffer.prev_char_boundary(range.start)
                } else {
                    range.start
                }
            })
            .collect();
        self.set_carets(&carets);
    }

    pub fn move_right(&mut self) {
        let carets: Vec<TextOffset> = self
            .selections
            .iter()
            .map(|selection| {
                let range = selection.range(&self.buffer);
                if range.is_empty() {
                    self.buffer.next_char_boundary(range.start)
                } else {
                    range.end
                }
            })
            .collect();
        self.set_carets(&carets);
    }

    /// Selects the range `start..end`, dropping the other carets.
    pub fn select_range(&mut self, start: TextOffset, end: TextOffset) {
        self.remember_the_cursor();
        self.put_the_selection(start, end);
    }

    /// Selects the range `start..end` without remembering where the caret
    /// was.
    ///
    /// This is for the editor that has just changed the text and puts the
    /// caret where it belongs afterwards: the place the caret was in is a
    /// place in the text that is not there anymore.
    pub fn put_the_selection(&mut self, start: TextOffset, end: TextOffset) {
        self.release_selections();
        let anchor = self.buffer.anchor(start, Bias::Left);
        let head = self.buffer.anchor(end, Bias::Right);
        self.selections = vec![Selection { anchor, head }];
    }

    /// Selects every one of the ranges, dropping the other selections.
    ///
    /// The ranges are the places of a snippet that share one number: they are
    /// filled in together, so the caret stands in all of them at once and
    /// what is typed stands in all of them too. The selections are kept in
    /// the order of the text, so the first one is always the topmost caret.
    pub fn select_ranges(&mut self, ranges: &[(TextOffset, TextOffset)]) {
        self.remember_the_cursor();
        self.put_the_ranges(ranges);
    }

    /// Selects every one of the ranges without remembering where the caret
    /// was.
    fn put_the_ranges(&mut self, ranges: &[(TextOffset, TextOffset)]) {
        self.release_selections();
        let mut selections: Vec<Selection> = ranges
            .iter()
            .map(|(start, end)| {
                let anchor = self.buffer.anchor(*start, Bias::Left);
                let head = self.buffer.anchor(*end, Bias::Right);
                Selection { anchor, head }
            })
            .collect();
        // The selections are kept in the order of the text.
        selections.sort_by_key(|selection| selection.head(&self.buffer));
        self.selections = selections;
    }

    /// Selects the range `start..end` in the selection at `index`.
    ///
    /// The other selections are left alone, which is what a drag does: it
    /// moves the head of the selection it started on.
    pub fn select_range_at(&mut self, index: usize, start: TextOffset, end: TextOffset) {
        let Some(selection) = self.selections.get(index).copied() else {
            return;
        };
        self.remember_the_cursor();
        self.buffer.release_anchor(&selection.anchor);
        self.buffer.release_anchor(&selection.head);
        let anchor = self.buffer.anchor(start, Bias::Left);
        let head = self.buffer.anchor(end, Bias::Right);
        self.selections[index] = Selection { anchor, head };
    }

    /// Adds a caret at `offset`, keeping the other selections.
    ///
    /// Returns where the caret ended up: the index of the new selection, or
    /// the index of the caret that was already there.
    pub fn add_cursor(&mut self, offset: TextOffset) -> usize {
        if let Some(index) = self
            .selections
            .iter()
            .position(|selection| selection.head(&self.buffer) == offset)
        {
            return index;
        }
        self.remember_the_cursor();
        let anchor = self.buffer.anchor(offset, Bias::Right);
        let head = self.buffer.anchor(offset, Bias::Right);
        let selection = Selection { anchor, head };
        let mut position = self.selections.len();
        for (index, existing) in self.selections.iter().enumerate() {
            if existing.head(&self.buffer) > offset {
                position = index;
                break;
            }
        }
        self.selections.insert(position, selection);
        position
    }

    /// Adds a caret at every offset, keeping the other selections.
    ///
    /// The selections are kept in the order of the text, so the first one is
    /// always the topmost caret. An offset that already has a caret on it is
    /// skipped: two carets in the same place are one caret.
    pub fn add_cursors(&mut self, offsets: &[TextOffset]) {
        self.remember_the_cursor();
        for offset in offsets {
            if self
                .selections
                .iter()
                .any(|selection| selection.head(&self.buffer) == *offset)
            {
                continue;
            }
            // Two anchors, not one: extending the selection releases the head
            // on its own, and an anchor that is shared with the head would go
            // with it, leaving the selection anchored at the start of the
            // text.
            let anchor = self.buffer.anchor(*offset, Bias::Right);
            let head = self.buffer.anchor(*offset, Bias::Right);
            let selection = Selection { anchor, head };
            let mut position = self.selections.len();
            for (index, existing) in self.selections.iter().enumerate() {
                if existing.head(&self.buffer) > *offset {
                    position = index;
                    break;
                }
            }
            self.selections.insert(position, selection);
        }
    }

    /// 在每一行的末尾放一个光标。
    ///
    /// 有选区的时候，选区碰到的那些行的末尾各放一个；没有选区的时候，文件
    /// 的每一行末尾都放一个。第一行的光标就是原来那个光标，其余的是添上去
    /// 的。
    ///
    /// 这些光标都是空的，什么也没有选中，所以接下来打一个字，是所有这些行
    /// 的末尾一起变。
    pub fn add_cursors_at_the_line_ends(&mut self) -> Result<(), ApplyError> {
        let selected = self
            .selections
            .iter()
            .any(|selection| !selection.is_empty(&self.buffer));
        let lines = if selected {
            self.lines_of_the_selections()
        } else {
            (0..self.buffer.line_count()).collect()
        };
        let carets: Vec<TextOffset> = lines
            .iter()
            .map(|line| self.buffer.line_range(*line).end)
            .collect();
        self.set_carets(&carets);
        Ok(())
    }

    /// Drops every caret but the primary one.
    pub fn collapse_to_primary(&mut self) {
        if self.selections.len() <= 1 {
            return;
        }
        for selection in &self.selections[1..] {
            self.buffer.release_anchor(&selection.anchor);
            self.buffer.release_anchor(&selection.head);
        }
        self.selections.truncate(1);
    }

    /// Points the selections at `carets`, dropping the selections
    /// themselves.
    ///
    /// Where the caret was is remembered, so that the cursor undo can go
    /// back to it.
    pub fn set_carets(&mut self, carets: &[TextOffset]) {
        self.remember_the_cursor();
        self.put_the_carets(carets);
    }

    /// Points the selections at `carets` without remembering where the caret
    /// was.
    ///
    /// This is what an edit uses: the text changed, so the places the caret
    /// has been are of no use anymore.
    fn put_the_carets(&mut self, carets: &[TextOffset]) {
        self.release_selections();
        let mut selections = Vec::with_capacity(carets.len());
        for caret in carets {
            // The anchor and the head are two anchors, not one: they are
            // released one by one, and they may end up in different places.
            let anchor = self.buffer.anchor(*caret, Bias::Right);
            let head = self.buffer.anchor(*caret, Bias::Right);
            selections.push(Selection { anchor, head });
        }
        if selections.is_empty() {
            let anchor = self.buffer.anchor(TextOffset(0), Bias::Right);
            let head = self.buffer.anchor(TextOffset(0), Bias::Right);
            selections.push(Selection { anchor, head });
        }
        self.selections = selections;
    }

    /// Remembers where the caret is, so that the cursor undo can go back to
    /// it.
    fn remember_the_cursor(&mut self) {
        let state: Vec<(TextOffset, TextOffset)> = self
            .selections
            .iter()
            .map(|selection| {
                (
                    self.buffer
                        .resolve_anchor(&selection.anchor)
                        .unwrap_or_default(),
                    self.buffer
                        .resolve_anchor(&selection.head)
                        .unwrap_or_default(),
                )
            })
            .collect();
        // The same place twice in a row is not two places.
        if self.cursor_undo.last().is_some_and(|last| *last == state) {
            return;
        }
        self.cursor_undo.push(state);
        // The stack does not grow without end: fifty places are plenty.
        if self.cursor_undo.len() > 50 {
            self.cursor_undo.remove(0);
        }
    }

    /// Empties the stack of the places the caret has been.
    ///
    /// The text changed, so the places it has been are places in a text that
    /// is not there anymore.
    fn forget_the_cursors(&mut self) {
        self.cursor_undo.clear();
    }

    /// Puts the caret back where it was before the last move.
    ///
    /// This is the undo of the caret alone: the text is not touched. It is
    /// empty after a change of the text, because a place in the old text is
    /// no place in the new one.
    ///
    /// Returns whether the caret went anywhere.
    pub fn cursor_undo(&mut self) -> bool {
        let Some(state) = self.cursor_undo.pop() else {
            return false;
        };
        self.release_selections();
        let mut selections = Vec::with_capacity(state.len());
        for (anchor, head) in state {
            let anchor = self.buffer.anchor(anchor, Bias::Left);
            let head = self.buffer.anchor(head, Bias::Right);
            selections.push(Selection { anchor, head });
        }
        if selections.is_empty() {
            let anchor = self.buffer.anchor(TextOffset(0), Bias::Right);
            let head = self.buffer.anchor(TextOffset(0), Bias::Right);
            selections.push(Selection { anchor, head });
        }
        self.selections = selections;
        true
    }

    /// The ranges of every selection, in the order of the text.
    pub fn selection_ranges(&self) -> Vec<Range<TextOffset>> {
        self.selections
            .iter()
            .map(|selection| selection.range(&self.buffer))
            .collect()
    }

    /// Selects every range, dropping the other selections.
    ///
    /// The ranges that cover the same text are merged, so two carets in the
    /// same place are one caret. This is what "select all the matches" does:
    /// every match becomes a selection, and editing then reaches all of them
    /// at once.
    pub fn set_selection_ranges(&mut self, ranges: &[Range<TextOffset>]) {
        self.release_selections();
        let ranges = merge_ranges(ranges.to_vec());
        let mut selections = Vec::with_capacity(ranges.len());
        for range in ranges {
            let anchor = self.buffer.anchor(range.start, Bias::Left);
            let head = self.buffer.anchor(range.end, Bias::Right);
            selections.push(Selection { anchor, head });
        }
        if selections.is_empty() {
            let anchor = self.buffer.anchor(TextOffset(0), Bias::Right);
            let head = self.buffer.anchor(TextOffset(0), Bias::Right);
            selections.push(Selection { anchor, head });
        }
        self.selections = selections;
    }

    /// How many steps this document can still take back.
    ///
    /// The number says whether the document was changed after a change that
    /// touched several files at once: the depth is the same as it was then,
    /// nobody has touched this document since.
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn undo(&mut self) -> Result<(), ApplyError> {
        let Some(entry) = self.undo_stack.pop() else {
            return Ok(());
        };
        let applied = self.buffer.replay(entry.transaction.clone())?;
        self.last_change = Some(applied.change.clone());
        self.forget_the_cursors();
        self.put_the_carets(&entry.carets_to);
        self.redo_stack.push(HistoryEntry {
            transaction: applied.inverse,
            carets_from: entry.carets_to,
            carets_to: entry.carets_from,
        });
        Ok(())
    }

    pub fn redo(&mut self) -> Result<(), ApplyError> {
        let Some(entry) = self.redo_stack.pop() else {
            return Ok(());
        };
        let applied = self.buffer.replay(entry.transaction.clone())?;
        self.last_change = Some(applied.change.clone());
        self.forget_the_cursors();
        self.put_the_carets(&entry.carets_to);
        self.undo_stack.push(HistoryEntry {
            transaction: applied.inverse,
            carets_from: entry.carets_to,
            carets_to: entry.carets_from,
        });
        Ok(())
    }

    /// Applies an inverse transaction that comes from outside and takes this
    /// document back.
    ///
    /// One step of the workspace undo stack may have touched several files:
    /// when the user undoes, the stack sends the inverse transaction of every
    /// file back to its own editor, and this is where they land.
    ///
    /// This rollback is **not written into the undo / redo stack of this
    /// document**. The reason: that edit belongs to the workspace undo stack,
    /// and a second copy here would let the same edit be undone twice. The
    /// second time would take text that is already back once more, and the
    /// offsets in the inverse transaction were computed against the text
    /// before the edit. `Buffer::replay` does not check the version, so the
    /// second time would not fail, it would only corrupt the text.
    ///
    /// It uses `replay` and not `apply`: the inverse transaction was computed
    /// against another version, so a version that does not match is normal
    /// here, and `apply` would reject it as a stale write.
    ///
    /// `carets` are the carets this document should have after the rollback:
    /// the carets from before the edit.
    pub fn undo_external(
        &mut self,
        transaction: Transaction,
        carets: &[TextOffset],
    ) -> Result<(), ApplyError> {
        self.apply_external(transaction, carets)
    }

    /// Applies a forward transaction that comes from outside and changes this
    /// document again.
    ///
    /// The other half of [`Editor::undo_external`]: it does the edit that was
    /// rolled back one more time. This one is not written into the undo /
    /// redo stack of this document either, because that edit belongs to the
    /// workspace undo stack.
    ///
    /// `carets` are the carets this document should have after the redo: the
    /// carets from after the edit.
    pub fn redo_external(
        &mut self,
        transaction: Transaction,
        carets: &[TextOffset],
    ) -> Result<(), ApplyError> {
        self.apply_external(transaction, carets)
    }

    /// Writes a transaction that comes from outside into this document.
    fn apply_external(
        &mut self,
        transaction: Transaction,
        carets: &[TextOffset],
    ) -> Result<(), ApplyError> {
        let applied = self.buffer.replay(transaction)?;
        self.last_change = Some(applied.change.clone());
        self.forget_the_cursors();
        self.put_the_carets(carets);
        Ok(())
    }

    /// Replaces the given ranges with `replacement` and puts a caret after
    /// the text that replaced each of them.
    ///
    /// The ranges are replaced in one transaction, so the text changes in one
    /// step and the undo history has one entry for all of them.
    pub fn replace_ranges(
        &mut self,
        ranges: Vec<Range<TextOffset>>,
        replacement: &str,
    ) -> Result<(), ApplyError> {
        let ranges = merge_ranges(ranges);
        if ranges.is_empty() {
            return Ok(());
        }
        let carets_from = self.carets();

        // The ranges are sorted, so every range before a caret shifts it by
        // the size of the change that came before it.
        let mut shift = 0isize;
        let mut edits = Vec::with_capacity(ranges.len());
        let mut carets_to = Vec::with_capacity(ranges.len());
        for range in &ranges {
            edits.push(TextEdit::new(range.clone(), replacement));
            let caret = range.start.0 as isize + shift + replacement.len() as isize;
            carets_to.push(TextOffset(caret as usize));
            shift += replacement.len() as isize - (range.end.0 - range.start.0) as isize;
        }

        let version = self.buffer.version();
        let applied = self.buffer.apply(Transaction::new(version, edits))?;
        self.last_change = Some(applied.change.clone());
        // The undo step runs the edit backwards, so it starts at the carets
        // the edit produced and ends at the carets the edit started from.
        self.undo_stack.push(HistoryEntry {
            transaction: applied.inverse,
            carets_from: carets_to.clone(),
            carets_to: carets_from,
        });
        // A new edit invalidates the redo branch.
        self.redo_stack.clear();
        // The text changed, so the places the caret has been are places in a
        // text that is not there anymore.
        self.forget_the_cursors();
        self.put_the_carets(&carets_to);
        Ok(())
    }

    /// Replaces the given ranges with their own text and keeps the carets
    /// where they were.
    ///
    /// The edits are applied in one transaction, so the text changes in one
    /// step and the undo history has one entry for all of them. This is what
    /// a formatter needs: the server answers with a list of edits, and the
    /// user undoes the whole formatting with one undo.
    pub fn replace_edits(
        &mut self,
        edits: Vec<(Range<TextOffset>, String)>,
    ) -> Result<(), ApplyError> {
        if edits.is_empty() {
            return Ok(());
        }
        // The edits are sorted, so the shift of a caret can be worked out
        // from the edits that come before it.
        let mut sorted = edits;
        sorted.sort_by_key(|(range, _)| (range.start, range.end));
        let text_edits: Vec<TextEdit> = sorted
            .iter()
            .map(|(range, text)| TextEdit::new(range.clone(), text.clone()))
            .collect();
        let version = self.buffer.version();
        self.apply_transaction(Transaction::new(version, text_edits))?;
        Ok(())
    }

    /// Applies a transaction.
    ///
    /// A cross-file edit goes through this path: every file applies its own
    /// part of the edit with it, the inverse transaction and the carets are
    /// taken away with [`Editor::take_undo_entry`] and handed to the
    /// workspace undo stack, and the whole batch of files becomes one step of
    /// the workspace undo stack. The user undoes all of it with one Ctrl+Z.
    ///
    /// The base_version of the transaction must be the current version of
    /// this document: a transaction that was computed against an old version
    /// is rejected by the buffer instead of corrupting the document.
    ///
    /// This edit is also a step of the history of this document, so the undo
    /// stack grows by one entry. The caller that hands the edit to the
    /// workspace undo stack takes that entry away with
    /// [`Editor::take_undo_entry`], so the same edit is not undone twice.
    ///
    /// The edits have to be sorted by position and must not overlap: this is
    /// what the transactions of the buffer require.
    pub fn apply_transaction(&mut self, transaction: Transaction) -> Result<(), ApplyError> {
        let carets_from = self.carets();
        let changes: Vec<(usize, usize, usize)> = transaction
            .edits
            .iter()
            .map(|edit| (edit.range.start.0, edit.range.end.0, edit.replacement.len()))
            .collect();
        let carets_to = carets_after_edits(&carets_from, &changes, self.buffer.len().0);

        let applied = self.buffer.apply(transaction)?;
        self.last_change = Some(applied.change.clone());
        // The undo step runs the edits backwards, so it starts at the carets
        // the edits produced and ends at the carets they started from.
        self.undo_stack.push(HistoryEntry {
            transaction: applied.inverse,
            carets_from: carets_to.clone(),
            carets_to: carets_from,
        });
        // A new edit invalidates the redo branch.
        self.redo_stack.clear();
        // The text changed, so the places the caret has been are places in a
        // text that is not there anymore.
        self.forget_the_cursors();
        self.put_the_carets(&carets_to);
        Ok(())
    }

    /// Takes away the undo information of the last step of this document.
    ///
    /// After it is taken away, this step is no longer in the undo stack of
    /// this document: the inverse transaction has been handed outside, to the
    /// workspace undo stack for example, which keeps it. The same edit is
    /// therefore undone only once.
    ///
    /// To redo it, the forward transaction has to be kept separately: an
    /// inverse transaction cannot be turned back into a forward one, it only
    /// knows what it replaced, not what took its place.
    pub fn take_undo_entry(&mut self) -> Option<UndoEntry> {
        let entry = self.undo_stack.pop()?;
        Some(UndoEntry {
            inverse: entry.transaction,
            // The undo step starts at the carets the edit produced and ends
            // at the carets the edit started from.
            carets_from: entry.carets_to,
            carets_to: entry.carets_from,
        })
    }

    /// Releases the anchors of every selection.
    fn release_selections(&mut self) {
        for selection in self.selections.drain(..) {
            self.buffer.release_anchor(&selection.anchor);
            self.buffer.release_anchor(&selection.head);
        }
    }
}

/// Where the carets go after the edits are applied.
///
/// The edits are sorted, so the shift of a caret can be worked out from the
/// edits that come before it.
///
/// A caret moves with the text that came before it. A caret that sits *inside*
/// the text an edit replaces ends up after the text that took its place:
/// adding the size difference there would push it before the start of the file
/// when the replacement is shorter, and a byte offset below zero is not a
/// place in the text.
fn carets_after_edits(
    carets_from: &[TextOffset],
    changes: &[(usize, usize, usize)],
    old_len: usize,
) -> Vec<TextOffset> {
    let mut new_len = old_len as isize;
    for (start, end, length) in changes {
        new_len += *length as isize - (*end - *start) as isize;
    }
    let new_len = new_len.max(0) as usize;
    let mut carets_to = Vec::with_capacity(carets_from.len());
    for caret in carets_from {
        let mut shift = 0isize;
        let mut inside = None;
        for (start, end, length) in changes {
            if caret.0 < *start {
                // The edits are sorted: nothing after this one is before
                // the caret either.
                break;
            }
            if caret.0 < *end {
                // The caret is in the text this edit replaces.
                inside = Some((*start as isize + shift + *length as isize) as usize);
                break;
            }
            shift += *length as isize - (*end - *start) as isize;
        }
        let moved = inside.unwrap_or_else(|| {
            let moved = caret.0 as isize + shift;
            // A caret cannot be before the start of the text.
            moved.max(0) as usize
        });
        carets_to.push(TextOffset(moved.min(new_len)));
    }
    carets_to
}

/// Merges the ranges that cover the same text into one.
///
/// Two carets in the same place, or a caret inside another caret's selection,
/// would make the transaction invalid: the text only has one place to put the
/// new text. Merging keeps the edit well defined, and the carets that were
/// merged end up in the same place anyway.
fn merge_ranges(ranges: Vec<Range<TextOffset>>) -> Vec<Range<TextOffset>> {
    let mut sorted = ranges;
    sorted.sort_by_key(|range| (range.start, range.end));
    let mut merged: Vec<Range<TextOffset>> = Vec::with_capacity(sorted.len());
    for range in sorted {
        match merged.last_mut() {
            Some(last) if covers_same_text(last, &range) => {
                last.end = last.end.max(range.end);
            }
            _ => merged.push(range),
        }
    }
    merged
}

/// Whether two ranges cover the same text.
fn covers_same_text(a: &Range<TextOffset>, b: &Range<TextOffset>) -> bool {
    if a.start < a.end && b.start < b.end {
        return a.start < b.end && b.start < a.end;
    }
    // At least one of them is empty: it lies inside the other when its point
    // is inside the other range.
    let (point, range) = if a.is_empty() {
        (a.start, b)
    } else {
        (b.start, a)
    };
    range.start <= point && point <= range.end
}

/// 空白只有空格和制表符。
///
/// VS Code 也是这么认空白的：换行是行和行之间的事，不是一行里的空白。
fn is_a_space(ch: char) -> bool {
    ch == ' ' || ch == '\t'
}

/// 词是字母、数字和下划线连起来的东西。
///
/// 标点这些不算词：它们自己是一个词。
fn is_a_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// 光标左边那一串空白是从哪儿开始的。
///
/// 光标紧挨着的空白是一串：从光标那里往回数，数到第一个不是空白的地方。
/// 光标左边不是空白的时候，就是光标自己。
fn the_start_of_the_spaces_on_the_left(line: &str, caret: usize) -> usize {
    let mut start = caret;
    while start > 0 {
        let Some(ch) = line[..start].chars().next_back() else {
            break;
        };
        if !is_a_space(ch) {
            break;
        }
        start -= ch.len_utf8();
    }
    start
}

/// 光标右边那一串空白是到哪儿为止的。
fn the_end_of_the_spaces_on_the_right(line: &str, caret: usize) -> usize {
    let mut end = caret;
    let Some(rest) = line.get(caret..) else {
        return end;
    };
    for ch in rest.chars() {
        if !is_a_space(ch) {
            break;
        }
        end += ch.len_utf8();
    }
    end
}

/// 光标左边那一个词是从哪儿开始的。
///
/// 光标和词之间的空白先跳过去：空白不算词的一部分，它站在词和光标中间，
/// 删的时候跟着词一起走。
///
/// 左边只有空白的时候没有词。
fn the_start_of_the_word_on_the_left(line: &str, caret: usize) -> Option<usize> {
    let index = the_start_of_the_spaces_on_the_left(line, caret);
    if index == 0 {
        return None;
    }
    let ch = line[..index].chars().next_back()?;
    if !is_a_word_char(ch) {
        // 标点这些自己是一个词。
        return Some(index - ch.len_utf8());
    }
    // 一个词是字母、数字和下划线连起来的东西。
    let mut start = index;
    while start > 0 {
        let Some(ch) = line[..start].chars().next_back() else {
            break;
        };
        if !is_a_word_char(ch) {
            break;
        }
        start -= ch.len_utf8();
    }
    Some(start)
}

/// 光标右边那一个词是到哪儿为止的。
///
/// 光标右边是空白的时候没有词：空白先被吃掉了，到这里来的都是词或者标点。
fn the_end_of_the_word_on_the_right(line: &str, caret: usize) -> Option<usize> {
    let rest = line.get(caret..)?;
    let ch = rest.chars().next()?;
    if !is_a_word_char(ch) {
        // 标点这些自己是一个词。
        return Some(caret + ch.len_utf8());
    }
    let mut end = caret;
    for ch in rest.chars() {
        if !is_a_word_char(ch) {
            break;
        }
        end += ch.len_utf8();
    }
    Some(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_caret_goes_back_to_the_place_it_was_in() {
        let mut editor = Editor::new("one two");
        editor.move_right();
        editor.move_right();
        assert_eq!(editor.caret(), TextOffset(2));
        assert!(editor.cursor_undo());
        assert_eq!(editor.caret(), TextOffset(1));
        assert!(editor.cursor_undo());
        assert_eq!(editor.caret(), TextOffset(0));
        assert!(!editor.cursor_undo(), "there is nowhere left to go");
    }

    #[test]
    fn the_selection_goes_back_too() {
        let mut editor = Editor::new("one two");
        editor.select_range(TextOffset(0), TextOffset(3));
        editor.move_right();
        assert_eq!(editor.caret(), TextOffset(3));
        assert!(editor.cursor_undo());
        assert_eq!(
            editor.selection().range(editor.buffer()),
            TextOffset(0)..TextOffset(3)
        );
    }

    #[test]
    fn a_change_of_the_text_empties_the_places_the_caret_has_been() {
        let mut editor = Editor::new("one two");
        editor.move_right();
        editor.insert("x").unwrap();
        assert!(
            !editor.cursor_undo(),
            "a place in the old text is no place in the new one"
        );
    }

    #[test]
    fn the_text_undo_does_not_move_the_caret_back() {
        let mut editor = Editor::new("one two");
        editor.move_right();
        editor.insert("x").unwrap();
        editor.undo().unwrap();
        assert_eq!(editor.text(), "one two");
    }

    #[test]
    fn inserts_and_deletes_unicode_at_utf8_boundaries() {
        let mut editor = Editor::new("");
        editor.insert("A中文").unwrap();
        editor.backspace().unwrap();
        assert_eq!(editor.text(), "A中");
        assert_eq!(editor.caret(), TextOffset(4));
    }

    #[test]
    fn several_edits_are_one_change_of_the_document() {
        let mut editor = Editor::new("one two three\n");
        editor
            .replace_edits(vec![
                (TextOffset(0)..TextOffset(3), "1".to_owned()),
                (TextOffset(8)..TextOffset(13), "3".to_owned()),
            ])
            .expect("the edits go in");

        assert_eq!(editor.text(), "1 two 3\n");

        // One undo takes the whole thing back: the edits are one change of
        // the document, the way a formatter answers.
        editor.undo().expect("the undo goes through");
        assert_eq!(editor.text(), "one two three\n");
    }

    #[test]
    fn undo_and_redo_restore_text_and_selection() {
        let mut editor = Editor::new("");
        editor.insert("中文").unwrap();
        editor.insert("!").unwrap();
        editor.undo().unwrap();
        assert_eq!(editor.text(), "中文");
        assert_eq!(editor.caret(), TextOffset(6));
        editor.redo().unwrap();
        assert_eq!(editor.text(), "中文!");
        assert_eq!(editor.caret(), TextOffset(7));
    }

    #[test]
    fn moving_crosses_whole_unicode_scalars() {
        let mut editor = Editor::new("");
        editor.insert("A中B").unwrap();
        editor.move_left();
        editor.move_left();
        assert_eq!(editor.caret(), TextOffset(1));
        editor.move_right();
        assert_eq!(editor.caret(), TextOffset(4));
    }

    #[test]
    fn typing_over_a_selection_replaces_it_and_collapses_the_caret() {
        let mut editor = Editor::new("");
        editor.insert("hello").unwrap();
        editor.select_range(TextOffset(2), TextOffset(5));
        assert_eq!(
            editor.selection().range(editor.buffer()),
            TextOffset(2)..TextOffset(5)
        );

        editor.insert("X").unwrap();
        assert_eq!(editor.text(), "heX");
        assert_eq!(editor.caret(), TextOffset(3));
        assert!(editor.selection().range(editor.buffer()).is_empty());
    }

    #[test]
    fn backspace_deletes_the_selected_range() {
        let mut editor = Editor::new("");
        editor.insert("hello").unwrap();
        editor.select_range(TextOffset(1), TextOffset(4));
        editor.backspace().unwrap();
        assert_eq!(editor.text(), "ho");
        assert_eq!(editor.caret(), TextOffset(1));
    }

    #[test]
    fn undo_restores_the_text_and_the_caret() {
        let mut editor = Editor::new("");
        editor.insert("hello").unwrap();
        editor.backspace().unwrap();
        assert_eq!(editor.text(), "hell");
        editor.undo().unwrap();
        assert_eq!(editor.text(), "hello");
        assert_eq!(editor.caret(), TextOffset(5));
    }

    #[test]
    fn a_new_edit_drops_the_redo_branch() {
        let mut editor = Editor::new("");
        editor.insert("a").unwrap();
        editor.undo().unwrap();
        assert!(editor.can_redo());
        editor.insert("b").unwrap();
        assert!(!editor.can_redo());
        assert_eq!(editor.text(), "b");
    }

    #[test]
    fn backspace_at_the_start_of_the_text_does_nothing() {
        let mut editor = Editor::new("x");
        editor.move_left();
        editor.backspace().unwrap();
        assert_eq!(editor.text(), "x");
        assert_eq!(editor.caret(), TextOffset(0));
    }

    #[test]
    fn loading_text_replaces_the_buffer_and_clears_the_history() {
        let mut editor = Editor::new("old");
        editor.insert("!").unwrap();
        assert!(editor.can_undo());

        editor.load_text("new content");
        assert_eq!(editor.text(), "new content");
        assert_eq!(editor.caret(), TextOffset(0));
        assert!(
            !editor.can_undo(),
            "the old history must not survive a load"
        );
        assert!(!editor.can_redo());
    }

    #[test]
    fn loading_text_keeps_the_buffer_editable() {
        let mut editor = Editor::new("");
        editor.load_text("hello");
        editor.move_right();
        editor.insert("!").unwrap();
        assert_eq!(editor.text(), "h!ello");
        editor.undo().unwrap();
        assert_eq!(editor.text(), "hello");
    }

    #[test]
    fn a_caret_inside_a_replaced_range_lands_after_the_replacement() {
        // A formatter that rewrites a whole file answers with one edit that
        // covers it. The caret was in the middle of that range, and there is
        // no place for it that is "minus nine bytes".
        let mut editor = Editor::new("0123456789012345678901234567890123456789");
        editor.select_range(TextOffset(20), TextOffset(20));
        editor
            .replace_edits(vec![(TextOffset(0)..TextOffset(30), "x".to_owned())])
            .expect("the edit goes in");

        assert_eq!(editor.text(), "x0123456789");
        assert_eq!(
            editor.caret(),
            TextOffset(1),
            "the caret sits after the text that replaced the range it was in"
        );
    }

    #[test]
    fn a_caret_before_a_replaced_range_does_not_move() {
        let mut editor = Editor::new("one two three");
        editor.select_range(TextOffset(0), TextOffset(0));
        editor
            .replace_edits(vec![(TextOffset(4)..TextOffset(7), "2".to_owned())])
            .expect("the edit goes in");

        assert_eq!(editor.text(), "one 2 three");
        assert_eq!(editor.caret(), TextOffset(0));
    }

    #[test]
    fn a_caret_after_a_replaced_range_shifts_with_it() {
        let mut editor = Editor::new("one two three");
        editor.select_range(TextOffset(13), TextOffset(13));
        editor
            .replace_edits(vec![(TextOffset(4)..TextOffset(7), "2".to_owned())])
            .expect("the edit goes in");

        assert_eq!(editor.text(), "one 2 three");
        assert_eq!(editor.caret(), TextOffset(11));
    }

    #[test]
    fn typing_at_two_carets_writes_at_both_of_them() {
        let mut editor = Editor::new("one two");
        editor.move_right();
        editor.add_cursor(TextOffset(5));
        assert_eq!(editor.cursor_count(), 2);

        editor.insert("X").unwrap();
        assert_eq!(editor.text(), "oXne tXwo");
        assert_eq!(editor.carets(), vec![TextOffset(2), TextOffset(7)]);
    }

    #[test]
    fn a_caret_in_the_same_place_as_another_is_not_added_twice() {
        let mut editor = Editor::new("one");
        editor.move_right();
        editor.add_cursor(TextOffset(1));
        assert_eq!(editor.cursor_count(), 1);
    }

    #[test]
    fn a_caret_inside_another_selection_is_merged_into_it() {
        let mut editor = Editor::new("hello");
        editor.select_range(TextOffset(1), TextOffset(4));
        editor.add_cursor(TextOffset(2));
        assert_eq!(editor.cursor_count(), 2);

        editor.insert("X").unwrap();
        assert_eq!(editor.text(), "hXo");
        assert_eq!(editor.cursor_count(), 1);
    }

    #[test]
    fn backspace_at_two_carets_deletes_at_both_of_them() {
        let mut editor = Editor::new("one two");
        editor.move_right();
        editor.add_cursor(TextOffset(5));
        editor.backspace().unwrap();
        assert_eq!(editor.text(), "ne wo");
        assert_eq!(editor.carets(), vec![TextOffset(0), TextOffset(3)]);
    }

    #[test]
    fn the_carets_are_kept_in_the_order_of_the_text() {
        let mut editor = Editor::new("one two");
        editor.add_cursor(TextOffset(4));
        editor.add_cursor(TextOffset(2));
        assert_eq!(
            editor.carets(),
            vec![TextOffset(0), TextOffset(2), TextOffset(4)]
        );
    }

    #[test]
    fn the_ranges_that_are_picked_together_are_filled_in_at_the_same_time() {
        let mut editor = Editor::new("let a = 1;\nlet b = 2;\n");
        editor.select_ranges(&[
            (TextOffset(4), TextOffset(5)),
            (TextOffset(15), TextOffset(16)),
        ]);
        assert_eq!(editor.cursor_count(), 2);
        assert_eq!(
            editor.selection_ranges(),
            vec![TextOffset(4)..TextOffset(5), TextOffset(15)..TextOffset(16)]
        );

        // What is typed stands in both of them.
        editor.insert("xy").unwrap();
        assert_eq!(editor.text(), "let xy = 1;\nlet xy = 2;\n");
    }

    #[test]
    fn the_ranges_that_are_picked_together_are_kept_in_the_order_of_the_text() {
        let mut editor = Editor::new("one two");
        editor.select_ranges(&[
            (TextOffset(4), TextOffset(7)),
            (TextOffset(0), TextOffset(3)),
        ]);
        assert_eq!(
            editor.selection_ranges(),
            vec![TextOffset(0)..TextOffset(3), TextOffset(4)..TextOffset(7)]
        );
    }

    #[test]
    fn extending_a_caret_added_in_a_batch_keeps_its_own_anchor() {
        // Alt+Down adds a caret on the next line; Shift+Alt+Down then extends
        // it. The new selection must grow from its own caret, not from the
        // start of the text.
        let mut editor = Editor::new("alpha\nbravo\ncharlie\n");
        editor.select_range(TextOffset(0), TextOffset(0));
        editor.add_cursors(&[TextOffset(6)]);
        assert_eq!(editor.cursor_count(), 2);

        editor.set_selection_heads(&[TextOffset(0), TextOffset(12)]);
        assert_eq!(
            editor.selection_ranges(),
            vec![TextOffset(0)..TextOffset(0), TextOffset(6)..TextOffset(12)]
        );
    }

    #[test]
    fn dropping_the_extra_carets_keeps_the_primary_one() {
        let mut editor = Editor::new("one two");
        editor.add_cursor(TextOffset(4));
        editor.collapse_to_primary();
        assert_eq!(editor.cursor_count(), 1);
        assert_eq!(editor.caret(), TextOffset(0));
    }

    #[test]
    fn undo_puts_every_caret_back() {
        let mut editor = Editor::new("one two");
        editor.move_right();
        editor.add_cursor(TextOffset(5));
        editor.insert("X").unwrap();
        assert_eq!(editor.text(), "oXne tXwo");
        assert_eq!(editor.carets(), vec![TextOffset(2), TextOffset(7)]);

        editor.undo().unwrap();
        assert_eq!(editor.text(), "one two");
        assert_eq!(editor.carets(), vec![TextOffset(1), TextOffset(5)]);
    }

    #[test]
    fn a_multi_caret_edit_is_one_step_of_the_history() {
        let mut editor = Editor::new("one two");
        editor.move_right();
        editor.add_cursor(TextOffset(5));
        editor.insert("X").unwrap();
        editor.undo().unwrap();
        assert_eq!(editor.text(), "one two");
        assert!(!editor.can_undo(), "the whole edit was undone at once");
    }

    #[test]
    fn moving_left_moves_every_caret() {
        let mut editor = Editor::new("one two");
        editor.move_right();
        editor.add_cursor(TextOffset(5));
        editor.move_left();
        assert_eq!(editor.carets(), vec![TextOffset(0), TextOffset(4)]);
    }

    #[test]
    fn holding_shift_extends_the_selection() {
        let mut editor = Editor::new("hello");
        editor.extend_right();
        assert_eq!(
            editor.selection().range(editor.buffer()),
            TextOffset(0)..TextOffset(1)
        );
        editor.extend_right();
        assert_eq!(
            editor.selection().range(editor.buffer()),
            TextOffset(0)..TextOffset(2)
        );
    }

    #[test]
    fn extending_to_the_left_shrinks_the_selection() {
        let mut editor = Editor::new("hello");
        editor.select_range(TextOffset(0), TextOffset(3));
        editor.extend_left();
        assert_eq!(
            editor.selection().range(editor.buffer()),
            TextOffset(0)..TextOffset(2)
        );
    }

    #[test]
    fn extending_moves_every_head() {
        let mut editor = Editor::new("one two");
        editor.move_right();
        editor.add_cursor(TextOffset(5));
        editor.extend_right();
        let ranges: Vec<_> = editor
            .selections()
            .iter()
            .map(|selection| selection.range(editor.buffer()))
            .collect();
        assert_eq!(
            ranges,
            vec![TextOffset(1)..TextOffset(2), TextOffset(5)..TextOffset(6)]
        );
    }

    #[test]
    fn delete_removes_the_character_after_the_caret() {
        let mut editor = Editor::new("hello");
        editor.delete_forward().unwrap();
        assert_eq!(editor.text(), "ello");
        assert_eq!(editor.caret(), TextOffset(0));
    }

    #[test]
    fn deleting_at_the_end_of_the_text_does_nothing() {
        let mut editor = Editor::new("x");
        editor.move_right();
        editor.delete_forward().unwrap();
        assert_eq!(editor.text(), "x");
    }

    #[test]
    fn an_external_undo_takes_the_text_back() {
        let mut editor = Editor::new("hello");
        let transaction = Transaction::new(
            editor.version(),
            vec![TextEdit::new(TextOffset(0)..TextOffset(1), "H")],
        );
        editor
            .apply_transaction(transaction)
            .expect("the edit goes in");
        assert_eq!(editor.text(), "Hello");

        // The workspace undo stack sends the inverse transaction back to this
        // document, and the text goes back with it.
        let entry = editor.take_undo_entry().expect("there is a step");
        editor
            .undo_external(entry.inverse, &entry.carets_from)
            .expect("the rollback goes through");

        assert_eq!(editor.text(), "hello");
        assert_eq!(editor.caret(), TextOffset(0));
    }

    #[test]
    fn an_external_redo_makes_the_text_again() {
        let mut editor = Editor::new("hello");
        let transaction = Transaction::new(
            editor.version(),
            vec![TextEdit::new(TextOffset(0)..TextOffset(1), "H")],
        );
        editor
            .apply_transaction(transaction.clone())
            .expect("the edit goes in");
        let entry = editor.take_undo_entry().expect("there is a step");

        editor
            .undo_external(entry.inverse, &entry.carets_from)
            .expect("the rollback goes through");
        assert_eq!(editor.text(), "hello");

        editor
            .redo_external(transaction, &entry.carets_to)
            .expect("the change goes in again");
        assert_eq!(editor.text(), "Hello");
        assert_eq!(editor.caret(), TextOffset(1));
    }

    #[test]
    fn an_external_undo_is_not_written_into_the_document_history() {
        let mut editor = Editor::new("hello");
        let transaction = Transaction::new(
            editor.version(),
            vec![TextEdit::new(TextOffset(0)..TextOffset(1), "H")],
        );
        editor
            .apply_transaction(transaction)
            .expect("the edit goes in");
        let entry = editor.take_undo_entry().expect("there is a step");

        editor
            .undo_external(entry.inverse, &entry.carets_from)
            .expect("the rollback goes through");

        assert!(
            !editor.can_undo(),
            "the rollback belongs to the workspace stack, not to this document"
        );
        assert!(!editor.can_redo());
    }

    #[test]
    fn taking_the_undo_entry_removes_the_step_from_the_history() {
        let mut editor = Editor::new("hello");
        editor.insert("!").expect("the text goes in");
        assert!(editor.can_undo());

        let entry = editor.take_undo_entry().expect("there is a step");
        assert!(
            !editor.can_undo(),
            "the step was handed to the caller, the document must not undo it too"
        );

        // The entry that was taken away carries the inverse transaction of the
        // edit, and it can take the document back.
        editor
            .undo_external(entry.inverse, &entry.carets_from)
            .expect("the rollback goes through");
        assert_eq!(editor.text(), "hello");
    }

    #[test]
    fn the_selected_text_is_the_text_of_the_selection() {
        let mut editor = Editor::new("one two three");
        editor.select_range(TextOffset(4), TextOffset(7));
        assert_eq!(editor.selected_text().as_deref(), Some("two"));
    }

    #[test]
    fn a_caret_without_a_selection_has_no_text() {
        let editor = Editor::new("one two");
        assert_eq!(editor.selected_text(), None);
    }

    #[test]
    fn several_selections_are_joined_with_a_line_break() {
        let mut editor = Editor::new("one two three");
        editor.set_selection_ranges(&[TextOffset(0)..TextOffset(3), TextOffset(8)..TextOffset(13)]);
        assert_eq!(editor.selected_text().as_deref(), Some("one\nthree"));
    }

    #[test]
    fn deleting_the_selection_takes_the_text_out_in_one_step() {
        let mut editor = Editor::new("one two");
        editor.select_range(TextOffset(4), TextOffset(7));
        editor.delete_selections().expect("the text goes away");
        assert_eq!(editor.text(), "one ");

        editor.undo().expect("the text comes back");
        assert_eq!(editor.text(), "one two");
    }

    #[test]
    fn pasting_puts_the_text_where_the_selection_was() {
        let mut editor = Editor::new("one two");
        editor.select_range(TextOffset(4), TextOffset(7));
        editor.paste_text("three").expect("the text goes in");
        assert_eq!(editor.text(), "one three");

        editor.undo().expect("the text goes out again");
        assert_eq!(editor.text(), "one two");
    }

    #[test]
    fn pasting_at_several_carets_gives_out_the_lines_one_by_one() {
        let mut editor = Editor::new("ab");
        editor.set_selection_ranges(&[TextOffset(0)..TextOffset(0), TextOffset(2)..TextOffset(2)]);
        editor
            .paste_text("first\nsecond")
            .expect("the text goes in");
        assert_eq!(editor.text(), "firstabsecond");
    }

    #[test]
    fn the_lines_that_are_left_over_go_into_the_last_selection() {
        let mut editor = Editor::new("ab");
        editor.set_selection_ranges(&[TextOffset(0)..TextOffset(0), TextOffset(2)..TextOffset(2)]);
        editor.paste_text("1\n2\n3").expect("the text goes in");
        assert_eq!(editor.text(), "1ab2\n3");
    }

    #[test]
    fn a_selection_without_a_line_of_its_own_keeps_its_text() {
        let mut editor = Editor::new("a b c");
        editor.set_selection_ranges(&[
            TextOffset(0)..TextOffset(1),
            TextOffset(2)..TextOffset(3),
            TextOffset(4)..TextOffset(5),
        ]);
        editor.paste_text("X\nY").expect("the text goes in");
        assert_eq!(editor.text(), "X Y c");
    }

    fn editor_with(text: &str, caret: usize) -> Editor {
        let mut editor = Editor::new(text);
        editor.select_range(TextOffset(caret), TextOffset(caret));
        editor
    }

    #[test]
    fn a_line_below_the_caret_is_a_new_empty_line() {
        // VS Code presses the enter key at the end of the line: the text of
        // the line is not cut in two.
        let mut editor = editor_with("one two three", 4);
        editor.insert_line_below().expect("the line goes in");
        assert_eq!(editor.text(), "one two three\n");
        assert_eq!(editor.caret(), TextOffset(14));
    }

    #[test]
    fn the_new_line_takes_the_indentation_of_the_line_it_came_from() {
        let mut editor = editor_with("    one two", 8);
        editor.insert_line_below().expect("the line goes in");
        assert_eq!(editor.text(), "    one two\n    ");
        assert_eq!(editor.caret(), TextOffset(16));
    }

    #[test]
    fn a_line_below_the_end_of_a_line_is_an_empty_line() {
        let mut editor = editor_with("one\ntwo", 3);
        editor.insert_line_below().expect("the line goes in");
        assert_eq!(editor.text(), "one\n\ntwo");
        assert_eq!(editor.caret(), TextOffset(4));
    }

    #[test]
    fn the_selected_text_is_left_alone() {
        let mut editor = Editor::new("one two");
        editor.select_range(TextOffset(4), TextOffset(5));
        editor.insert_line_below().expect("the line goes in");
        assert_eq!(editor.text(), "one two\n");
        assert_eq!(editor.caret(), TextOffset(8));
    }

    #[test]
    fn a_line_above_the_caret_leaves_the_line_below_it_alone() {
        let mut editor = editor_with("one\ntwo", 4);
        editor.insert_line_above().expect("the line goes in");
        assert_eq!(editor.text(), "one\n\ntwo");
        assert_eq!(editor.caret(), TextOffset(4));
    }

    #[test]
    fn the_first_line_gets_a_blank_line_above_it_and_the_caret_stays() {
        // VS Code has no line above the first one to take the indentation
        // from, so the caret does not move.
        let mut editor = editor_with("    one\ntwo", 4);
        editor.insert_line_above().expect("the line goes in");
        assert_eq!(editor.text(), "\n    one\ntwo");
        assert_eq!(editor.caret(), TextOffset(5));
    }

    #[test]
    fn the_new_line_above_takes_the_indentation_of_the_line_above_it() {
        let mut editor = editor_with("one\n    two", 8);
        editor.insert_line_above().expect("the line goes in");
        assert_eq!(editor.text(), "one\n\n    two");
        assert_eq!(editor.caret(), TextOffset(4));
    }

    #[test]
    fn every_caret_gets_a_line_of_its_own_below_it() {
        let mut editor = Editor::new("one\ntwo\n");
        editor.set_selection_ranges(&[TextOffset(3)..TextOffset(3), TextOffset(7)..TextOffset(7)]);
        editor.insert_line_below().expect("the lines go in");
        assert_eq!(editor.text(), "one\n\ntwo\n\n");
        assert_eq!(editor.carets(), vec![TextOffset(4), TextOffset(9)]);
    }

    #[test]
    fn every_caret_gets_a_line_of_its_own_above_it() {
        let mut editor = Editor::new("one\ntwo\n");
        editor.set_selection_ranges(&[TextOffset(3)..TextOffset(3), TextOffset(7)..TextOffset(7)]);
        editor.insert_line_above().expect("the lines go in");
        assert_eq!(editor.text(), "\none\n\ntwo\n");
        assert_eq!(editor.carets(), vec![TextOffset(4), TextOffset(5)]);
    }

    #[test]
    fn the_line_below_is_one_step_of_the_undo_history() {
        let mut editor = editor_with("one\ntwo", 4);
        editor.insert_line_below().expect("the line goes in");
        editor.undo().expect("the undo goes through");
        assert_eq!(editor.text(), "one\ntwo");
    }

    #[test]
    fn every_line_of_the_file_gets_a_caret_at_its_end() {
        let mut editor = editor_with("one\ntwo\nthree", 0);
        editor
            .add_cursors_at_the_line_ends()
            .expect("the carets go in");
        assert_eq!(
            editor.carets(),
            vec![TextOffset(3), TextOffset(7), TextOffset(13)]
        );
    }

    #[test]
    fn the_lines_the_selection_touches_get_a_caret_at_their_end() {
        let mut editor = Editor::new("one\ntwo\nthree\nfour");
        editor.select_range(TextOffset(0), TextOffset(7));
        editor
            .add_cursors_at_the_line_ends()
            .expect("the carets go in");
        assert_eq!(editor.carets(), vec![TextOffset(3), TextOffset(7)]);
    }

    #[test]
    fn typing_at_the_line_ends_writes_at_all_of_them() {
        let mut editor = editor_with("one\ntwo", 0);
        editor
            .add_cursors_at_the_line_ends()
            .expect("the carets go in");
        editor.insert("!").expect("the text goes in");
        assert_eq!(editor.text(), "one!\ntwo!");
    }

    #[test]
    fn the_word_before_the_caret_goes_away() {
        let mut editor = editor_with("one two", 7);
        editor.delete_word_left().expect("the word goes away");
        assert_eq!(editor.text(), "one ");
        assert_eq!(editor.caret(), TextOffset(4));
    }

    #[test]
    fn the_space_right_before_the_caret_goes_with_the_word() {
        // One space is not enough to eat on its own, so the word goes with it.
        let mut editor = editor_with("one two", 4);
        editor.delete_word_left().expect("the word goes away");
        assert_eq!(editor.text(), "two");
        assert_eq!(editor.caret(), TextOffset(0));
    }

    #[test]
    fn a_run_of_spaces_right_before_the_caret_goes_instead_of_the_word() {
        // Two spaces are enough: the whitespace is eaten and both words stay.
        let mut editor = editor_with("one  two", 5);
        editor.delete_word_left().expect("the spaces go away");
        assert_eq!(editor.text(), "onetwo");
        assert_eq!(editor.caret(), TextOffset(3));
    }

    #[test]
    fn the_half_of_the_word_that_is_left_of_the_caret_goes_away() {
        let mut editor = editor_with("one two", 2);
        editor.delete_word_left().expect("the word goes away");
        assert_eq!(editor.text(), "e two");
        assert_eq!(editor.caret(), TextOffset(0));
    }

    #[test]
    fn the_punctuation_at_the_end_of_a_word_is_a_word_of_its_own() {
        // The full stop stands next to the caret, so it is the full stop that
        // goes away and not the word in front of it.
        let mut editor = editor_with("one.two", 4);
        editor.delete_word_left().expect("the word goes away");
        assert_eq!(editor.text(), "onetwo");
        assert_eq!(editor.caret(), TextOffset(3));
    }

    #[test]
    fn the_punctuation_does_not_go_with_the_word_before_it() {
        let mut editor = editor_with("one.two", 3);
        editor.delete_word_left().expect("the word goes away");
        assert_eq!(editor.text(), ".two");
        assert_eq!(editor.caret(), TextOffset(0));
    }

    #[test]
    fn the_word_before_the_caret_goes_away_even_when_it_is_one_letter() {
        let mut editor = editor_with("a bc", 1);
        editor.delete_word_left().expect("the word goes away");
        assert_eq!(editor.text(), " bc");
        assert_eq!(editor.caret(), TextOffset(0));
    }

    #[test]
    fn the_empty_line_is_joined_with_the_line_above_it() {
        let mut editor = editor_with("one\n\ntwo", 4);
        editor.delete_word_left().expect("the line goes away");
        assert_eq!(editor.text(), "one\ntwo");
        assert_eq!(editor.caret(), TextOffset(3));
    }

    #[test]
    fn there_is_nothing_to_delete_at_the_start_of_the_text() {
        let mut editor = editor_with("one two", 0);
        editor.delete_word_left().expect("nothing happens");
        assert_eq!(editor.text(), "one two");
        assert_eq!(editor.caret(), TextOffset(0));
    }

    #[test]
    fn the_word_after_the_caret_goes_away() {
        let mut editor = editor_with("one two", 0);
        editor.delete_word_right().expect("the word goes away");
        assert_eq!(editor.text(), " two");
        assert_eq!(editor.caret(), TextOffset(0));
    }

    #[test]
    fn the_half_of_the_word_that_is_right_of_the_caret_goes_away() {
        let mut editor = editor_with("one two", 2);
        editor.delete_word_right().expect("the word goes away");
        assert_eq!(editor.text(), "on two");
        assert_eq!(editor.caret(), TextOffset(2));
    }

    #[test]
    fn the_spaces_after_the_caret_go_instead_of_the_word() {
        let mut editor = editor_with("one  two", 3);
        editor.delete_word_right().expect("the spaces go away");
        assert_eq!(editor.text(), "onetwo");
        assert_eq!(editor.caret(), TextOffset(3));
    }

    #[test]
    fn the_line_below_comes_up_when_there_is_no_word_to_the_right() {
        let mut editor = editor_with("one\ntwo", 3);
        editor.delete_word_right().expect("the line goes away");
        assert_eq!(editor.text(), "onetwo");
        assert_eq!(editor.caret(), TextOffset(3));
    }

    #[test]
    fn there_is_nothing_to_delete_at_the_end_of_the_text() {
        let mut editor = editor_with("one two", 7);
        editor.delete_word_right().expect("nothing happens");
        assert_eq!(editor.text(), "one two");
        assert_eq!(editor.caret(), TextOffset(7));
    }

    #[test]
    fn every_caret_deletes_the_word_of_its_own() {
        let mut editor = Editor::new("one two three");
        editor.set_selection_ranges(&[TextOffset(3)..TextOffset(3), TextOffset(7)..TextOffset(7)]);
        editor.delete_word_left().expect("the words go away");
        assert_eq!(editor.text(), "  three");
        assert_eq!(editor.carets(), vec![TextOffset(0), TextOffset(1)]);
    }

    #[test]
    fn every_caret_deletes_the_word_on_its_right() {
        let mut editor = Editor::new("one two three");
        editor.set_selection_ranges(&[TextOffset(0)..TextOffset(0), TextOffset(4)..TextOffset(4)]);
        editor.delete_word_right().expect("the words go away");
        assert_eq!(editor.text(), "  three");
        assert_eq!(editor.carets(), vec![TextOffset(0), TextOffset(1)]);
    }

    #[test]
    fn the_words_of_all_the_carets_are_one_step_of_the_undo_history() {
        let mut editor = Editor::new("one two three");
        editor.set_selection_ranges(&[TextOffset(3)..TextOffset(3), TextOffset(7)..TextOffset(7)]);
        editor.delete_word_left().expect("the words go away");
        editor.undo().expect("the undo goes through");
        assert_eq!(editor.text(), "one two three");
        assert!(!editor.can_undo(), "the whole edit was undone at once");
    }
}
