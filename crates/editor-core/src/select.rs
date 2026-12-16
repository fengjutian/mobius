//! The selections that are smarter than the caret.
//!
//! A double click picks the word under the pointer, a triple click picks the
//! line, and the "expand selection" command grows the selection outwards:
//! from the word to the line, from the line to the brackets around it, and
//! from there to the whole document.
//!
//! The rules are the ones VS Code uses, because a person who learned one
//! editor expects the same gesture to do the same thing in the next one:
//!
//! - a word is a run of characters that are neither a separator nor a space;
//!   the characters `~!@#$%^&*()-=+[{]}\\|;:'",.<>/?` stand between two
//!   words, and a number with a dot in it (`3.14`) is a word of its own;
//! - inside a word, the parts that are written apart are words of their own:
//!   `fooBar` is `foo` and `Bar`, `foo_bar` is `foo` and `bar`;
//! - a line is the line with its line break, so that selecting a line and
//!   typing over it leaves the document with the same number of lines.

use std::ops::Range;
use std::sync::OnceLock;

use mobius_text::{Buffer, TextOffset};

/// The characters that stand between two words.
///
/// This is the list VS Code uses, in the same order: the same characters
/// separate words in the same editor.
const WORD_SEPARATORS: &str = "`~!@#$%^&*()-=+[{]}\\|;:'\",.<>/?";

/// The brackets that come in pairs.
const BRACKETS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')];

/// The pattern that says what a word is.
///
/// It is the pattern VS Code uses: a number with a dot in it (`3.14`) is a
/// word of its own, and everything else that is neither a separator nor a
/// space is a word.
fn the_word_pattern() -> &'static regex::Regex {
    static PATTERN: OnceLock<regex::Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        // The separators go into a character class, so the ones that mean
        // something inside a class are escaped.
        let mut source = String::from(r"(-?\d*\.\d\w*)|([^");
        for character in WORD_SEPARATORS.chars() {
            if r"\\^-[]".contains(character) {
                source.push('\\');
            }
            source.push(character);
        }
        source.push_str(r"\s]+)");
        regex::Regex::new(&source).expect("the pattern of a word is a pattern that compiles")
    })
}

/// The range of the word at the offset.
///
/// Returns `None` when there is no word there: the offset is on a space or
/// on a character that separates words.
pub fn the_word_at(buffer: &Buffer, offset: TextOffset) -> Option<Range<TextOffset>> {
    let (line, text) = the_line_of_the_buffer(buffer, offset);
    let inside = offset.0.saturating_sub(line.start.0);
    if inside > text.len() {
        return None;
    }
    let pattern = the_word_pattern();
    for found in pattern.find_iter(&text) {
        if found.start() <= inside && inside < found.end() {
            return Some(
                TextOffset(line.start.0 + found.start())..TextOffset(line.start.0 + found.end()),
            );
        }
        if found.start() > inside {
            break;
        }
    }
    None
}

/// The range of the part of the word at the offset.
///
/// The parts of a word that are written apart are parts of their own:
/// `fooBar` is `foo` and `Bar`, `foo_bar` is `foo` and `bar`.
pub fn the_part_of_the_word_at(buffer: &Buffer, offset: TextOffset) -> Option<Range<TextOffset>> {
    let word = the_word_at(buffer, offset)?;
    let text = buffer.slice(word.clone());
    let characters: Vec<char> = text.chars().collect();
    // Where in the word the pointer is, counted in characters.
    let inside = offset.0.saturating_sub(word.start.0);
    let pointer = text[..inside.min(text.len())].chars().count();
    // The left end of the part: a dash or an underscore ends it, and so does
    // a lower case letter that follows an upper case one.
    let mut start = pointer.min(characters.len());
    let mut last: Option<char> = None;
    while start > 0 {
        let character = characters[start - 1];
        if start - 1 != pointer && (character == '_' || character == '-') {
            break;
        }
        if character.is_ascii_lowercase() && last.is_some_and(|last| last.is_ascii_uppercase()) {
            break;
        }
        last = Some(character);
        start -= 1;
    }
    // The right end of the part: the same rules, the other way round.
    let mut end = pointer.min(characters.len());
    let mut last: Option<char> = None;
    while end < characters.len() {
        let character = characters[end];
        if character.is_ascii_uppercase() && last.is_some_and(|last| last.is_ascii_lowercase()) {
            break;
        }
        if character == '_' || character == '-' {
            break;
        }
        last = Some(character);
        end += 1;
    }
    if start >= end {
        return None;
    }
    let from: usize = characters[..start]
        .iter()
        .map(|character| character.len_utf8())
        .sum();
    let to: usize = characters[..end]
        .iter()
        .map(|character| character.len_utf8())
        .sum();
    Some(TextOffset(word.start.0 + from)..TextOffset(word.start.0 + to))
}

/// The range of the line the offset is on, with its line break.
///
/// A line that has no line break of its own — the last line of a document
/// that does not end with one — is the range of its text.
pub fn the_line_at(buffer: &Buffer, offset: TextOffset) -> Range<TextOffset> {
    let line = buffer.line_of_offset(offset.0);
    let range = buffer.line_range(line);
    let text = buffer.slice(range.clone());
    if text.is_empty() && line + 1 < buffer.line_count() {
        // The line is empty, so it is only the line break that belongs to it.
        return TextOffset(range.start.0)..TextOffset(range.start.0 + 1);
    }
    let end = buffer
        .char_after(range.end)
        .filter(|character| *character == '\n')
        .map(|_| TextOffset(range.end.0 + 1))
        .unwrap_or(range.end);
    range.start..end
}

/// The range of the lines a selection reaches into.
///
/// The lines come with their line breaks: the range ends at the first
/// column of the line after the last one the selection reaches into. A
/// selection that ends at the first column of a line has not reached that
/// line — it has reached the line above it, and the line above it is the
/// last one of the range.
///
/// This is the rule VS Code uses for its Ctrl+L (`expandLineSelection`): the
/// line is taken with its break, so that a selection that is typed over
/// leaves the document with the same number of lines.
pub fn the_lines_of_the_selection(
    buffer: &Buffer,
    selection: Range<TextOffset>,
) -> Range<TextOffset> {
    let first = buffer.line_of_offset(selection.start.0);
    let last = buffer.line_of_offset(selection.end.0);
    let start = buffer.line_range(first).start;
    let end = if last + 1 < buffer.line_count() {
        buffer.line_range(last + 1).start
    } else {
        buffer.len()
    };
    start..end
}

/// The text of the line the offset is on, with the range it starts at.
fn the_line_of_the_buffer(buffer: &Buffer, offset: TextOffset) -> (Range<TextOffset>, String) {
    let line = buffer.line_of_offset(offset.0);
    let range = buffer.line_range(line);
    let text = buffer.slice(range.clone());
    (range, text)
}

/// The range of the brackets around the offset.
///
/// The range is the text between the brackets, without the brackets
/// themselves; the pair of ranges around it are the brackets themselves.
pub fn the_brackets_around(
    buffer: &Buffer,
    offset: TextOffset,
) -> Option<(Range<TextOffset>, Range<TextOffset>)> {
    let text = buffer.slice(TextOffset(0)..buffer.len());
    let offset = offset.0.min(text.len());
    // The brackets that are open at the offset are the ones that come before
    // it and are not closed yet.
    let mut open: Vec<(usize, char)> = Vec::new();
    for (at, character) in text.char_indices() {
        if at >= offset {
            break;
        }
        for (opening, closing) in BRACKETS {
            if character == closing {
                // The bracket that closes the last one that is open is that
                // one.
                if let Some(at) = open.iter().rposition(|(_, open)| *open == opening) {
                    open.remove(at);
                }
            } else if character == opening {
                open.push((at, character));
            }
        }
    }
    // The innermost bracket that is open at the offset.
    let (at, opening) = open.pop()?;
    let closing = BRACKETS
        .iter()
        .find(|(open, _)| *open == opening)
        .map(|(_, close)| *close)?;
    let inside = at + opening.len_utf8();
    let end = text[inside..]
        .char_indices()
        .find(|(_, character)| *character == closing)
        .map(|(at, _)| inside + at)?;
    let inner = TextOffset(inside)..TextOffset(end);
    let outer = TextOffset(at)..TextOffset(end + closing.len_utf8());
    Some((inner, outer))
}

/// The ranges the selection grows through, from the smallest to the largest.
///
/// The order is the one VS Code uses: the part of the word, the word, the
/// line, the brackets around it, the brackets themselves, and the whole
/// document.
pub fn the_ranges_around(buffer: &Buffer, offset: TextOffset) -> Vec<Range<TextOffset>> {
    let mut ranges = Vec::new();
    if let Some(part) = the_part_of_the_word_at(buffer, offset) {
        ranges.push(part);
    }
    if let Some(word) = the_word_at(buffer, offset)
        && !ranges.contains(&word)
    {
        ranges.push(word);
    }
    let line = the_line_at(buffer, offset);
    if !ranges.contains(&line) {
        ranges.push(line);
    }
    if let Some((inner, outer)) = the_brackets_around(buffer, offset) {
        for range in [inner, outer] {
            if !ranges.contains(&range) {
                ranges.push(range);
            }
        }
    }
    let whole = TextOffset(0)..buffer.len();
    if !ranges.contains(&whole) {
        ranges.push(whole);
    }
    ranges
}

/// Grows the selection to the range that holds it.
///
/// The ranges are the ones around the start of the selection: the selection
/// that was made by a double click grows from the word to the line, and from
/// the line to the brackets around it.
///
/// Returns `None` when the selection is already as large as it gets.
pub fn grow(buffer: &Buffer, selection: Range<TextOffset>) -> Option<Range<TextOffset>> {
    let ranges = the_ranges_around(buffer, selection.start);
    // The first range that holds the selection and is larger than it.
    ranges.into_iter().find(|range| {
        range.start <= selection.start && range.end >= selection.end && *range != selection
    })
}

/// Makes the selection smaller, to the range inside it.
///
/// The ranges are the ones around the start of the selection, the same ones
/// the selection grew through, so a selection that grew from a word shrinks
/// back to that word.
///
/// Returns `None` when the selection is already as small as it gets.
pub fn shrink(buffer: &Buffer, selection: Range<TextOffset>) -> Option<Range<TextOffset>> {
    let ranges = the_ranges_around(buffer, selection.start);
    ranges
        .into_iter()
        .filter(|range| {
            range.start >= selection.start && range.end <= selection.end && *range != selection
        })
        .max_by_key(|range| range.end.0 - range.start.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(text: &str) -> Buffer {
        Buffer::new(text)
    }

    #[test]
    fn the_word_under_the_pointer_is_picked() {
        let text = buffer("let value = 1;");
        assert_eq!(
            the_word_at(&text, TextOffset(5)),
            Some(TextOffset(4)..TextOffset(9))
        );
    }

    #[test]
    fn a_separator_is_not_a_word() {
        let text = buffer("a b");
        assert_eq!(the_word_at(&text, TextOffset(1)), None);
    }

    #[test]
    fn a_number_with_a_dot_in_it_is_a_word_of_its_own() {
        let text = buffer("x = 3.14;");
        assert_eq!(
            the_word_at(&text, TextOffset(5)),
            Some(TextOffset(4)..TextOffset(8))
        );
    }

    #[test]
    fn the_parts_of_a_word_are_words_of_their_own() {
        let text = buffer("fooBar baz_qux");
        // The pointer is on `Bar`: the part is `Bar`.
        assert_eq!(
            the_part_of_the_word_at(&text, TextOffset(4)),
            Some(TextOffset(3)..TextOffset(6))
        );
        // The pointer is on `baz`: the part is `baz`.
        assert_eq!(
            the_part_of_the_word_at(&text, TextOffset(8)),
            Some(TextOffset(7)..TextOffset(10))
        );
    }

    #[test]
    fn a_line_is_picked_with_its_line_break() {
        let text = buffer("one\ntwo\n");
        assert_eq!(
            the_line_at(&text, TextOffset(1)),
            TextOffset(0)..TextOffset(4)
        );
    }

    #[test]
    fn the_brackets_around_the_pointer_are_found() {
        let text = buffer("call(a, b)");
        let (inner, outer) = the_brackets_around(&text, TextOffset(6)).expect("there are brackets");
        assert_eq!(inner, TextOffset(5)..TextOffset(9));
        assert_eq!(outer, TextOffset(4)..TextOffset(10));
    }

    #[test]
    fn a_bracket_that_is_closed_is_not_open() {
        let text = buffer("(a) + (b)");
        let (inner, _) = the_brackets_around(&text, TextOffset(8)).expect("there are brackets");
        assert_eq!(inner, TextOffset(7)..TextOffset(8));
    }

    #[test]
    fn the_selection_grows_from_the_word_to_the_line() {
        let text = buffer("fn main() {\n    let x = 1;\n}\n");
        let word = the_word_at(&text, TextOffset(5)).expect("there is a word");
        let line = grow(&text, word).expect("the selection grows");
        assert_eq!(line, the_line_at(&text, TextOffset(5)));
    }

    #[test]
    fn the_selection_shrinks_back_to_the_word_it_starts_on() {
        let text = buffer("fn main() {\n    let x = 1;\n}\n");
        let word = the_word_at(&text, TextOffset(0)).expect("there is a word");
        let line = the_line_at(&text, TextOffset(0));
        let smaller = shrink(&text, line).expect("the selection shrinks");
        assert_eq!(smaller, word);
    }

    #[test]
    fn the_whole_document_is_the_last_range() {
        let text = buffer("one\n");
        let ranges = the_ranges_around(&text, TextOffset(0));
        assert_eq!(ranges.last(), Some(&(TextOffset(0)..TextOffset(4))));
    }

    #[test]
    fn the_line_of_a_caret_comes_with_its_break() {
        let text = buffer("one\ntwo\nthree\n");
        let line = the_lines_of_the_selection(&text, TextOffset(1)..TextOffset(1));
        assert_eq!(line, TextOffset(0)..TextOffset(4));
    }

    #[test]
    fn the_lines_of_a_selection_end_at_the_line_below_them() {
        let text = buffer("one\ntwo\nthree\n");
        let lines = the_lines_of_the_selection(&text, TextOffset(1)..TextOffset(5));
        assert_eq!(lines, TextOffset(0)..TextOffset(8));
    }

    #[test]
    fn the_last_line_of_a_document_has_no_line_below_it() {
        let text = buffer("one\ntwo");
        let lines = the_lines_of_the_selection(&text, TextOffset(4)..TextOffset(7));
        assert_eq!(lines, TextOffset(4)..TextOffset(7));
    }
}
