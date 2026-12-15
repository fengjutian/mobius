//! UTF-8-safe single-line text editing state without platform dependencies.

use std::ops::Range;

use crate::action::Direction;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub const fn caret(offset: usize) -> Self {
        Self {
            anchor: offset,
            head: offset,
        }
    }

    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub const fn is_empty(self) -> bool {
        self.anchor == self.head
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Composition {
    /// Preedit text owned by the input method. It is not part of `text()`.
    pub text: String,
    /// Selection inside `text`, expressed as UTF-8 byte offsets.
    pub selection: Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFieldCommand {
    Move {
        direction: Direction,
        extend: bool,
        by_word: bool,
    },
    Backspace {
        by_word: bool,
    },
    Delete {
        by_word: bool,
    },
    SelectAll,
    Undo,
    Redo,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    text: String,
    selection: Selection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextFieldState {
    text: String,
    selection: Selection,
    composition: Option<Composition>,
    max_chars: Option<usize>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl Default for TextFieldState {
    fn default() -> Self {
        Self::new("")
    }
}

impl TextFieldState {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let end = text.len();
        Self {
            text,
            selection: Selection::caret(end),
            composition: None,
            max_chars: None,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub const fn selection(&self) -> Selection {
        self.selection
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selection.range()]
    }

    pub fn composition(&self) -> Option<&Composition> {
        self.composition.as_ref()
    }

    pub fn set_max_chars(&mut self, maximum: Option<usize>) {
        self.max_chars = maximum;
        if let Some(maximum) = maximum {
            let end = byte_after_chars(&self.text, maximum);
            if end < self.text.len() {
                self.record_edit();
                self.text.truncate(end);
                self.selection = Selection::caret(self.selection.head.min(end));
            }
        }
    }

    pub fn set_selection(&mut self, anchor: usize, head: usize) -> bool {
        if !self.text.is_char_boundary(anchor) || !self.text.is_char_boundary(head) {
            return false;
        }
        self.selection = Selection { anchor, head };
        self.composition = None;
        true
    }

    pub fn select_all(&mut self) {
        self.selection = Selection {
            anchor: 0,
            head: self.text.len(),
        };
        self.composition = None;
    }

    /// Replaces the current selection as one undoable semantic edit.
    pub fn insert(&mut self, value: &str) -> bool {
        let range = self.selection.range();
        let replacement = self.allowed_prefix(value, range.clone());
        if range.is_empty() && replacement.is_empty() {
            self.composition = None;
            return false;
        }
        if &self.text[range.clone()] == replacement {
            self.composition = None;
            return false;
        }
        self.record_edit();
        self.text.replace_range(range.clone(), replacement);
        let caret = range.start + replacement.len();
        self.selection = Selection::caret(caret);
        self.composition = None;
        true
    }

    pub fn apply(&mut self, command: TextFieldCommand) -> bool {
        match command {
            TextFieldCommand::Move {
                direction,
                extend,
                by_word,
            } => self.move_caret(direction, extend, by_word),
            TextFieldCommand::Backspace { by_word } => self.backspace(by_word),
            TextFieldCommand::Delete { by_word } => self.delete(by_word),
            TextFieldCommand::SelectAll => {
                let changed = self.selection
                    != Selection {
                        anchor: 0,
                        head: self.text.len(),
                    };
                self.select_all();
                changed
            }
            TextFieldCommand::Undo => self.undo(),
            TextFieldCommand::Redo => self.redo(),
        }
    }

    pub fn move_caret(&mut self, direction: Direction, extend: bool, by_word: bool) -> bool {
        let old = self.selection;
        let range = old.range();
        let head = if !extend && !old.is_empty() {
            match direction {
                Direction::Previous
                | Direction::Left
                | Direction::Start
                | Direction::Up
                | Direction::PageUp => range.start,
                _ => range.end,
            }
        } else {
            match direction {
                Direction::Previous | Direction::Left => {
                    if by_word {
                        previous_word(&self.text, old.head)
                    } else {
                        previous_boundary(&self.text, old.head)
                    }
                }
                Direction::Next | Direction::Right => {
                    if by_word {
                        next_word(&self.text, old.head)
                    } else {
                        next_boundary(&self.text, old.head)
                    }
                }
                Direction::Start | Direction::Up | Direction::PageUp => 0,
                Direction::End | Direction::Down | Direction::PageDown => self.text.len(),
            }
        };
        self.selection = if extend {
            Selection {
                anchor: old.anchor,
                head,
            }
        } else {
            Selection::caret(head)
        };
        self.composition = None;
        self.selection != old
    }

    pub fn backspace(&mut self, by_word: bool) -> bool {
        if !self.selection.is_empty() {
            return self.insert("");
        }
        let end = self.selection.head;
        let start = if by_word {
            previous_word(&self.text, end)
        } else {
            previous_boundary(&self.text, end)
        };
        if start == end {
            return false;
        }
        self.selection = Selection {
            anchor: start,
            head: end,
        };
        self.insert("")
    }

    pub fn delete(&mut self, by_word: bool) -> bool {
        if !self.selection.is_empty() {
            return self.insert("");
        }
        let start = self.selection.head;
        let end = if by_word {
            next_word(&self.text, start)
        } else {
            next_boundary(&self.text, start)
        };
        if start == end {
            return false;
        }
        self.selection = Selection {
            anchor: start,
            head: end,
        };
        self.insert("")
    }

    /// Updates IME preedit without changing the committed text or undo history.
    pub fn set_composition(&mut self, text: impl Into<String>, selection: Range<usize>) -> bool {
        let text = text.into();
        if !text.is_char_boundary(selection.start)
            || !text.is_char_boundary(selection.end)
            || selection.start > selection.end
        {
            return false;
        }
        self.composition = (!text.is_empty()).then_some(Composition { text, selection });
        true
    }

    pub fn clear_composition(&mut self) {
        self.composition = None;
    }

    /// Commits IME text through the normal undoable insertion path.
    pub fn commit_composition(&mut self, text: &str) -> bool {
        self.composition = None;
        self.insert(text)
    }

    pub fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.snapshot());
        self.restore(snapshot);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snapshot) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.snapshot());
        self.restore(snapshot);
        true
    }

    fn allowed_prefix<'a>(&self, value: &'a str, replaced: Range<usize>) -> &'a str {
        let Some(maximum) = self.max_chars else {
            return value;
        };
        let existing = self.text.chars().count() - self.text[replaced].chars().count();
        byte_prefix_chars(value, maximum.saturating_sub(existing))
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.text.clone(),
            selection: self.selection,
        }
    }

    fn record_edit(&mut self) {
        self.undo.push(self.snapshot());
        self.redo.clear();
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.text = snapshot.text;
        self.selection = snapshot.selection;
        self.composition = None;
    }
}

fn previous_boundary(text: &str, offset: usize) -> usize {
    text[..offset]
        .char_indices()
        .next_back()
        .map_or(0, |(index, _)| index)
}

fn next_boundary(text: &str, offset: usize) -> usize {
    text[offset..]
        .char_indices()
        .nth(1)
        .map_or(text.len(), |(index, _)| offset + index)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Word,
    Space,
    Punctuation,
}

fn class(character: char) -> CharClass {
    if character.is_alphanumeric() || character == '_' {
        CharClass::Word
    } else if character.is_whitespace() {
        CharClass::Space
    } else {
        CharClass::Punctuation
    }
}

fn previous_word(text: &str, offset: usize) -> usize {
    let mut cursor = offset;
    while cursor > 0 {
        let previous = previous_boundary(text, cursor);
        if class(text[previous..cursor].chars().next().unwrap()) != CharClass::Space {
            break;
        }
        cursor = previous;
    }
    let Some(target) = (cursor > 0).then(|| {
        let previous = previous_boundary(text, cursor);
        class(text[previous..cursor].chars().next().unwrap())
    }) else {
        return 0;
    };
    while cursor > 0 {
        let previous = previous_boundary(text, cursor);
        if class(text[previous..cursor].chars().next().unwrap()) != target {
            break;
        }
        cursor = previous;
    }
    cursor
}

fn next_word(text: &str, offset: usize) -> usize {
    let mut cursor = offset;
    if cursor < text.len() {
        let next = next_boundary(text, cursor);
        let target = class(text[cursor..next].chars().next().unwrap());
        while cursor < text.len() {
            let next = next_boundary(text, cursor);
            if class(text[cursor..next].chars().next().unwrap()) != target {
                break;
            }
            cursor = next;
        }
    }
    while cursor < text.len() {
        let next = next_boundary(text, cursor);
        if class(text[cursor..next].chars().next().unwrap()) != CharClass::Space {
            break;
        }
        cursor = next;
    }
    cursor
}

fn byte_after_chars(text: &str, count: usize) -> usize {
    text.char_indices()
        .nth(count)
        .map_or(text.len(), |(index, _)| index)
}

fn byte_prefix_chars(text: &str, count: usize) -> &str {
    &text[..byte_after_chars(text, count)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_preserves_utf8_boundaries_and_selection_direction() {
        let mut field = TextFieldState::new("a你好z");
        field.move_caret(Direction::Left, false, false);
        field.move_caret(Direction::Left, true, false);
        assert_eq!(field.selected_text(), "好");
        assert!(field.insert("世"));
        assert_eq!(field.text(), "a你世z");
        assert_eq!(field.selection(), Selection::caret("a你世".len()));
        assert!(!field.set_selection(2, 3));
    }

    #[test]
    fn word_navigation_groups_words_spaces_and_punctuation() {
        let mut field = TextFieldState::new("one  two.三");
        assert!(field.move_caret(Direction::Left, false, true));
        assert_eq!(field.selection().head, "one  two.".len());
        assert!(field.move_caret(Direction::Left, false, true));
        assert_eq!(field.selection().head, "one  two".len());
        assert!(field.move_caret(Direction::Left, false, true));
        assert_eq!(field.selection().head, "one  ".len());
        assert!(field.delete(true));
        assert_eq!(field.text(), "one  .三");
    }

    #[test]
    fn edits_are_undoable_and_new_edits_clear_redo() {
        let mut field = TextFieldState::new("abc");
        field.insert("d");
        field.backspace(false);
        assert_eq!(field.text(), "abc");
        assert!(field.undo());
        assert_eq!(field.text(), "abcd");
        assert!(field.undo());
        assert_eq!(field.text(), "abc");
        assert!(field.redo());
        field.insert("!");
        assert!(!field.redo());
    }

    #[test]
    fn composition_does_not_touch_committed_text_until_commit() {
        let mut field = TextFieldState::new("搜索");
        assert!(field.set_composition("文档", 0..3));
        assert_eq!(field.text(), "搜索");
        assert_eq!(field.composition().unwrap().text, "文档");
        assert!(field.commit_composition("文档"));
        assert_eq!(field.text(), "搜索文档");
        assert!(field.undo());
        assert_eq!(field.text(), "搜索");
    }

    #[test]
    fn maximum_length_counts_characters_not_bytes() {
        let mut field = TextFieldState::new("你");
        field.set_max_chars(Some(3));
        assert!(field.insert("好ab"));
        assert_eq!(field.text(), "你好a");
        field.select_all();
        assert!(field.insert("世界和平"));
        assert_eq!(field.text(), "世界和");
    }
}
