//! The find bar: searching the text and replacing what was found.
//!
//! The find bar sits in the corner of the window. It holds the text that is
//! searched for, the text that replaces it, and the matches that were found.
//! The text itself stays in the editor's core: the find bar only knows where
//! the matches are.
//!
//! The bar is built on the editor's multi-cursor model: replacing every match
//! is one transaction, and "select every match" turns the matches into
//! selections, so an edit then reaches all of them at once.
//!
//! The rules of the search are the same rules the search panel of the
//! sidebar has — case, whole word, regular expression — so that the two ways
//! of finding text in a project do not disagree about what a match is.

use std::ops::Range;

use mobius_editor_core::Editor;
use mobius_text::{FindError, FindOptions, TextOffset};
use mobius_ui::{action::Direction, text_field::TextFieldState};

/// Which field the user is typing into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FindField {
    /// The text that is searched for.
    #[default]
    Query,
    /// The text that replaces what was found.
    Replacement,
}

/// The find bar.
#[derive(Clone, Debug, Default)]
pub struct FindBar {
    /// The text that is searched for.
    query: TextFieldState,
    /// The text that replaces what was found.
    replacement: TextFieldState,
    /// The field the user is typing into.
    field: FindField,
    /// Whether the search looks for the exact case.
    case_sensitive: bool,
    /// Whether the text has to be a whole word.
    ///
    /// It does not have to be by default: `cat` is found in `catalog` too.
    whole_word: bool,
    /// Whether the text that is searched for is a regular expression.
    regex: bool,
    /// The bar replaces as well as finds.
    replacing: bool,
    /// The matches, in the order of the text.
    matches: Vec<Range<TextOffset>>,
    /// Which match is the current one.
    current: usize,
    /// The error of the last search, if the regular expression is not one.
    error: Option<String>,
}

impl FindBar {
    pub fn new() -> Self {
        Self::default()
    }

    /// The text that is searched for.
    pub fn query(&self) -> &str {
        self.query.text()
    }

    /// The text that replaces what was found.
    pub fn replacement(&self) -> &str {
        self.replacement.text()
    }

    /// The caret of a field, as a UTF-8 byte offset.
    pub fn caret(&self, field: FindField) -> usize {
        self.text_field(field).selection().head
    }

    pub fn selection(&self, field: FindField) -> Range<usize> {
        self.text_field(field).selection().range()
    }

    /// The field the user is typing into.
    pub fn field(&self) -> FindField {
        self.field
    }

    /// Whether the bar replaces as well as finds.
    pub fn replacing(&self) -> bool {
        self.replacing
    }

    /// Whether the search looks for the exact case.
    pub fn case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    /// Whether the text has to be a whole word.
    pub fn whole_word(&self) -> bool {
        self.whole_word
    }

    /// Whether the text that is searched for is a regular expression.
    pub fn regex(&self) -> bool {
        self.regex
    }

    /// The error of the last search, if it had one.
    ///
    /// A regular expression that does not compile is said out loud: a search
    /// that finds nothing because the expression is broken looks the same as a
    /// search that found nothing.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The matches, in the order of the text.
    pub fn matches(&self) -> &[Range<TextOffset>] {
        &self.matches
    }

    /// The match that is current, if there is one.
    pub fn current(&self) -> Option<&Range<TextOffset>> {
        self.matches.get(self.current)
    }

    /// Which match is current, counted from the first one.
    pub fn current_index(&self) -> usize {
        self.current
    }

    /// How many matches the search found.
    pub fn match_count(&self) -> usize {
        self.matches.len()
    }

    /// Opens the bar and searches for what the editor has selected.
    ///
    /// The selected text is what the user is most likely looking for, so it
    /// becomes the query.
    pub fn open(&mut self, editor: &mut Editor, replacing: bool) {
        self.replacing = replacing;
        self.field = FindField::Query;
        let selected = editor.selection_ranges();
        if selected.len() == 1 {
            let range = selected[0].clone();
            if range.start < range.end {
                let text = editor.buffer().slice(range);
                // A selection that reaches over a line break is not a query.
                if !text.contains('\n') {
                    self.query = TextFieldState::new(text);
                }
            }
        }
        self.search(editor);
    }

    /// Adds text to the field the user is typing into.
    pub fn type_text(&mut self, editor: &Editor, text: &str) {
        match self.field {
            FindField::Query => self.query.insert(text),
            FindField::Replacement => self.replacement.insert(text),
        };
        self.search(editor);
    }

    /// Removes the last character of the field the user is typing into.
    pub fn backspace(&mut self, editor: &Editor, by_word: bool) {
        match self.field {
            FindField::Query => self.query.backspace(by_word),
            FindField::Replacement => self.replacement.backspace(by_word),
        };
        self.search(editor);
    }

    /// Applies a platform-independent editing command to the active field.
    pub fn edit(&mut self, editor: &Editor, direction: Direction, extend: bool, by_word: bool) {
        self.focused_field_mut()
            .move_caret(direction, extend, by_word);
        self.search(editor);
    }

    pub fn delete(&mut self, editor: &Editor, by_word: bool) {
        self.focused_field_mut().delete(by_word);
        self.search(editor);
    }

    pub fn select_all(&mut self) {
        self.focused_field_mut().select_all();
    }

    fn text_field(&self, field: FindField) -> &TextFieldState {
        match field {
            FindField::Query => &self.query,
            FindField::Replacement => &self.replacement,
        }
    }

    fn focused_field_mut(&mut self) -> &mut TextFieldState {
        match self.field {
            FindField::Query => &mut self.query,
            FindField::Replacement => &mut self.replacement,
        }
    }

    /// Switches between the query and the replacement field.
    pub fn toggle_field(&mut self) {
        self.field = match self.field {
            FindField::Query => FindField::Replacement,
            FindField::Replacement => FindField::Query,
        };
    }

    /// Turns the case sensitivity on or off and searches again.
    pub fn toggle_case_sensitive(&mut self, editor: &Editor) {
        self.case_sensitive = !self.case_sensitive;
        self.search(editor);
    }

    /// Turns the whole word rule on or off and searches again.
    pub fn toggle_whole_word(&mut self, editor: &Editor) {
        self.whole_word = !self.whole_word;
        self.search(editor);
    }

    /// Turns the regular expression rule on or off and searches again.
    pub fn toggle_regex(&mut self, editor: &Editor) {
        self.regex = !self.regex;
        self.search(editor);
    }

    /// Searches the text again.
    ///
    /// The current match becomes the first one at or after the caret, so
    /// opening the bar where the user is working starts there.
    pub fn search(&mut self, editor: &Editor) {
        let options = FindOptions {
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
        };
        match editor.buffer().find_all_with(self.query.text(), options) {
            Ok(matches) => {
                self.matches = matches;
                self.error = None;
            }
            Err(FindError::InvalidRegex(detail)) => {
                // A pattern that does not compile finds nothing, and says why:
                // a search that finds nothing because the pattern is broken
                // looks the same as a search that found nothing.
                self.matches.clear();
                self.error = Some(detail);
            }
        }
        let caret = editor.caret().0;
        self.current = self
            .matches
            .iter()
            .position(|range| range.start.0 >= caret)
            .unwrap_or(0);
    }

    /// Moves to the next match.
    pub fn next_match(&mut self) {
        if self.matches.is_empty() {
            return;
        }
        self.current = (self.current + 1) % self.matches.len();
    }

    /// Moves to the previous match.
    pub fn previous_match(&mut self) {
        if self.matches.is_empty() {
            return;
        }
        self.current = if self.current == 0 {
            self.matches.len() - 1
        } else {
            self.current - 1
        };
    }

    /// Replaces the current match with the replacement text.
    ///
    /// Returns `true` when something was replaced.
    pub fn replace_current(&mut self, editor: &mut Editor) -> bool {
        let Some(range) = self.matches.get(self.current).cloned() else {
            return false;
        };
        let replacement = self.replacement.text().to_owned();
        if let Err(error) = editor.replace_ranges(vec![range], &replacement) {
            tracing::warn!("could not replace the match: {error}");
            return false;
        }
        self.search(editor);
        true
    }

    /// Replaces every match with the replacement text.
    ///
    /// All of them are replaced in one step, so one undo puts the text back.
    /// Returns how many were replaced.
    pub fn replace_all(&mut self, editor: &mut Editor) -> usize {
        if self.matches.is_empty() {
            return 0;
        }
        let ranges = self.matches.clone();
        let count = ranges.len();
        let replacement = self.replacement.text().to_owned();
        if let Err(error) = editor.replace_ranges(ranges, &replacement) {
            tracing::warn!("could not replace the matches: {error}");
            return 0;
        }
        self.search(editor);
        count
    }

    /// Turns every match into a selection.
    ///
    /// The user can then edit all of them at once, which is what the
    /// multi-cursor model is for. Returns how many matches were selected.
    pub fn select_all_matches(&mut self, editor: &mut Editor) -> usize {
        if self.matches.is_empty() {
            return 0;
        }
        let ranges = self.matches.clone();
        let count = ranges.len();
        editor.set_selection_ranges(&ranges);
        count
    }

    /// What the bar shows about the search: "3/12", or that nothing was found.
    ///
    /// The rule that is in force is said as well: a search that finds less
    /// than the person expects is because of a rule they did not see.
    pub fn status(&self, translator: &crate::i18n::Translator) -> String {
        if self.query.text().is_empty() {
            return String::new();
        }
        if let Some(error) = self.error.as_deref() {
            return translator.t_with("find.invalid_regex", &[("error", error)]);
        }
        let mut rules = Vec::new();
        if self.case_sensitive {
            rules.push(translator.t("find.rule.case_sensitive"));
        }
        if self.whole_word {
            rules.push(translator.t("find.rule.whole_word"));
        }
        if self.regex {
            rules.push(translator.t("find.rule.regex"));
        }
        let rule = if rules.is_empty() {
            String::new()
        } else {
            format!(" ({})", rules.join(" · "))
        };
        if self.matches.is_empty() {
            return format!("{}{rule}", translator.t("find.no_results"));
        }
        format!("{}/{}{}", self.current + 1, self.matches.len(), rule)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Locale, Translator};

    /// An editor with the given text and the caret at the given offset.
    fn editor_with(text: &str, caret: usize) -> Editor {
        let mut editor = Editor::new(text);
        editor.select_range(TextOffset(caret), TextOffset(caret));
        editor
    }

    #[test]
    fn a_search_finds_the_matches_in_the_text() {
        let mut editor = editor_with("one two one", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "one");
        assert_eq!(find.match_count(), 2);
        assert_eq!(find.matches()[0], TextOffset(0)..TextOffset(3));
        assert_eq!(find.matches()[1], TextOffset(8)..TextOffset(11));
    }

    #[test]
    fn the_query_edits_at_its_caret_and_replaces_a_selection() {
        let mut editor = editor_with("one two one", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "one");
        find.edit(&editor, Direction::Left, false, false);
        find.type_text(&editor, "c");
        assert_eq!(find.query(), "once");

        find.edit(&editor, Direction::Left, true, false);
        assert_eq!(find.selection(FindField::Query), 2..3);
        find.type_text(&editor, "i");
        assert_eq!(find.query(), "onie");
    }

    #[test]
    fn the_current_match_starts_at_the_caret() {
        let mut editor = editor_with("one two one", 8);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "one");
        assert_eq!(find.current(), Some(&(TextOffset(8)..TextOffset(11))));
    }

    #[test]
    fn the_next_match_wraps_around() {
        let mut editor = editor_with("one two one", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "one");
        find.next_match();
        assert_eq!(find.current(), Some(&(TextOffset(8)..TextOffset(11))));
        find.next_match();
        assert_eq!(find.current(), Some(&(TextOffset(0)..TextOffset(3))));
        find.previous_match();
        assert_eq!(find.current(), Some(&(TextOffset(8)..TextOffset(11))));
    }

    #[test]
    fn the_query_starts_from_the_selected_text() {
        let mut editor = editor_with("one two one", 0);
        editor.select_range(TextOffset(4), TextOffset(7));
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        assert_eq!(find.query(), "two");
        assert_eq!(find.match_count(), 1);
    }

    #[test]
    fn a_selection_that_reaches_over_a_line_break_is_not_a_query() {
        let mut editor = editor_with("one\ntwo", 0);
        editor.select_range(TextOffset(2), TextOffset(5));
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        assert_eq!(find.query(), "");
    }

    #[test]
    fn replacing_the_current_match_changes_the_text() {
        let mut editor = editor_with("one two one", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "one");
        find.toggle_field();
        find.type_text(&editor, "three");
        assert!(find.replace_current(&mut editor));
        assert_eq!(editor.text(), "three two one");
        // The caret sits after the text that replaced the match, so the
        // search looks for the match that comes next.
        assert_eq!(find.current(), Some(&(TextOffset(10)..TextOffset(13))));
    }

    #[test]
    fn replacing_every_match_is_one_step() {
        let mut editor = editor_with("one two one", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "one");
        find.toggle_field();
        find.type_text(&editor, "three");
        assert_eq!(find.replace_all(&mut editor), 2);
        assert_eq!(editor.text(), "three two three");
        // One undo puts the whole text back.
        editor.undo().unwrap();
        assert_eq!(editor.text(), "one two one");
    }

    #[test]
    fn selecting_every_match_makes_a_selection_at_each_of_them() {
        let mut editor = editor_with("one two one", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "one");
        assert_eq!(find.select_all_matches(&mut editor), 2);
        assert_eq!(editor.cursor_count(), 2);
        // Editing now reaches every match at once.
        editor.insert("X").unwrap();
        assert_eq!(editor.text(), "X two X");
    }

    #[test]
    fn a_search_ignores_the_case_until_it_is_asked_not_to() {
        let mut editor = editor_with("One ONE one", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "one");
        assert_eq!(find.match_count(), 3);
        find.toggle_case_sensitive(&editor);
        assert_eq!(find.match_count(), 1);
    }

    #[test]
    fn the_status_says_how_many_matches_were_found() {
        let mut editor = editor_with("one two one", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        let english = Translator::new(Locale::EnUs);
        assert_eq!(find.status(&english), "");
        find.type_text(&editor, "one");
        assert_eq!(find.status(&english), "1/2");
        find.type_text(&editor, "zzz");
        assert_eq!(find.status(&english), "No results");
        assert_eq!(find.status(&Translator::new(Locale::ZhCn)), "没有找到");
    }

    #[test]
    fn the_status_says_when_the_case_counts() {
        let mut editor = editor_with("One ONE one", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "one");
        find.toggle_case_sensitive(&editor);

        let status = find.status(&Translator::new(Locale::EnUs));
        assert!(status.contains("Match Case"), "the status says: {status}");
    }

    #[test]
    fn the_text_has_to_be_a_whole_word_when_it_is_asked_for() {
        let mut editor = editor_with("cat catalog cat", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "cat");
        assert_eq!(find.match_count(), 3);
        find.toggle_whole_word(&editor);
        assert_eq!(find.match_count(), 2);
        assert!(find.whole_word());
    }

    #[test]
    fn the_query_can_be_a_regular_expression() {
        let mut editor = editor_with("a1 b2 c3", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "[a-c]\\d");
        assert_eq!(find.match_count(), 0);
        find.toggle_regex(&editor);
        assert_eq!(find.match_count(), 3);
        assert!(find.regex());
    }

    #[test]
    fn a_regular_expression_that_does_not_compile_says_what_is_wrong() {
        let mut editor = editor_with("one two", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "[unclosed");
        find.toggle_regex(&editor);

        assert_eq!(find.match_count(), 0);
        let error = find.error().expect("the error is said out loud");
        let status = find.status(&Translator::new(Locale::EnUs));
        assert!(
            status.starts_with("Invalid regular expression: "),
            "got {status}"
        );
        assert!(
            status.contains(error),
            "the status preserves the parser detail"
        );
    }

    #[test]
    fn the_status_says_which_rules_are_in_force() {
        let mut editor = editor_with("cat catalog cat", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "cat");
        find.toggle_whole_word(&editor);
        find.toggle_case_sensitive(&editor);

        let status = find.status(&Translator::new(Locale::ZhCn));
        assert!(status.contains("全字"), "the status says: {status}");
        assert!(status.contains("区分大小写"), "the status says: {status}");
    }

    #[test]
    fn replacing_every_match_of_a_regular_expression_is_one_step() {
        let mut editor = editor_with("a1 b2 c3", 0);
        let mut find = FindBar::new();
        find.open(&mut editor, false);
        find.type_text(&editor, "[a-c]\\d");
        find.toggle_regex(&editor);
        find.toggle_field();
        find.type_text(&editor, "X");
        assert_eq!(find.replace_all(&mut editor), 3);
        assert_eq!(editor.text(), "X X X");
        // One undo puts the whole text back.
        editor.undo().unwrap();
        assert_eq!(editor.text(), "a1 b2 c3");
    }
}
