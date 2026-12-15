use mobius_editor_core::Editor;
use mobius_text::{ApplyError, TextOffset};

/// The pairs that can go around a selection.
///
/// These are the pairs the language server of VS Code knows by default. A
/// selection that is wrapped keeps the text it had: the pair goes around it
/// and the text stays selected.
const THE_PAIRS: [(&str, &str); 7] = [
    ("{", "}"),
    ("[", "]"),
    ("(", ")"),
    ("<", ">"),
    ("\"", "\""),
    ("'", "'"),
    ("`", "`"),
];

/// Whether the character is a quote.
fn is_a_quote(character: char) -> bool {
    matches!(character, '"' | '\'' | '`')
}

/// Inserts a newline with the indentation implied by the current line.
///
/// Only the caret's line and the characters on either side of the caret are
/// read. Copying the text before and after the caret would walk the whole
/// document on every keystroke, which is what large files cannot afford.
pub fn enter(editor: &mut Editor) -> Result<String, ApplyError> {
    let line = editor.line_prefix_at_caret();
    let indent: String = line
        .chars()
        .take_while(|character| character.is_whitespace())
        .collect();
    let opener = line
        .trim_end()
        .chars()
        .last()
        .filter(|character| matches!(character, '{' | '[' | '('));
    let closer = editor.char_after_caret();
    let matching = matches!(
        (opener, closer),
        (Some('{'), Some('}')) | (Some('['), Some(']')) | (Some('('), Some(')'))
    );
    let extra = if opener.is_some() { "    " } else { "" };
    let inserted = if matching {
        format!("\n{indent}{extra}\n{indent}")
    } else {
        format!("\n{indent}{extra}")
    };
    editor.insert(&inserted)?;
    if matching {
        for _ in 0..indent.chars().count() + 1 {
            editor.move_left();
        }
    }
    Ok(inserted)
}

/// Does what typing `text` does.
///
/// The text may go around a selection, it may bring its pair with it, or it
/// may go in as it is. What was typed is returned: it is empty when the
/// character only stepped over another one and nothing went into the
/// document.
pub fn type_text(editor: &mut Editor, text: &str) -> Result<String, ApplyError> {
    // A selection that is not empty: the character may go around it.
    if let Some(outcome) = surround_selection(editor, text) {
        return outcome;
    }
    // A pair of delimiters: the character may bring its other half with it.
    if let Some(outcome) = type_pair(editor, text) {
        return outcome;
    }
    editor.insert(text)?;
    Ok(text.to_owned())
}

/// Puts the character that was typed around the selection.
///
/// The selection stays on the text it was on: the pair goes around it, and
/// the text is still selected afterwards.
///
/// Returns `None` when the selection is not wrapped: then the character is
/// typed in the ordinary way.
pub fn surround_selection(editor: &mut Editor, text: &str) -> Option<Result<String, ApplyError>> {
    // More than one selection: the pairs would fight over the text, so the
    // character is typed in the ordinary way.
    if editor.cursor_count() != 1 {
        return None;
    }
    let mut characters = text.chars();
    let character = characters.next()?;
    if characters.next().is_some() {
        return None;
    }
    let (open, close) = THE_PAIRS
        .iter()
        .find(|(open, _)| open.starts_with(character))?;
    let range = editor.selection().range(editor.buffer());
    if range.is_empty() {
        return None;
    }
    let selected = editor.buffer().slice(range.clone());
    // A selection of nothing but spaces is not wrapped: the person is
    // indenting, not quoting.
    if selected.chars().all(char::is_whitespace) {
        return None;
    }
    // A quote typed on top of a quote takes the place of it, it does not go
    // around it.
    if is_a_quote(character)
        && selected.chars().count() == 1
        && selected.chars().next().is_some_and(is_a_quote)
    {
        return None;
    }
    // The pair goes around the text in one change: one undo takes it off.
    let edits = vec![
        (range.start..range.start, (*open).to_owned()),
        (range.end..range.end, (*close).to_owned()),
    ];
    let applied = editor.replace_edits(edits);
    if applied.is_ok() {
        // The text is still the text that was selected: the pair went around
        // it and did not take it away.
        let start = range.start.0 + open.len();
        let end = range.end.0 + open.len();
        editor.put_the_selection(TextOffset(start), TextOffset(end));
    }
    Some(applied.map(|()| text.to_owned()))
}

/// Inserts paired delimiters or steps over a closing delimiter already there.
/// Returns `None` when ordinary text insertion should handle the text.
pub fn type_pair(editor: &mut Editor, text: &str) -> Option<Result<String, ApplyError>> {
    if editor.cursor_count() != 1 || !editor.selection().is_empty(editor.buffer()) {
        return None;
    }
    let character = text.chars().next()?;
    if text.chars().count() != 1 {
        return None;
    }
    let after = editor.char_after_caret();
    if matches!(character, ')' | ']' | '}') && after == Some(character) {
        editor.move_right();
        return Some(Ok(String::new()));
    }
    let close = match character {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '"' | '\'' | '`' => character,
        _ => return None,
    };
    if matches!(character, '"' | '\'' | '`') {
        if editor
            .char_before_caret()
            .is_some_and(|previous| previous.is_alphanumeric() || previous == '_')
        {
            return None;
        }
        if after == Some(character) {
            editor.move_right();
            return Some(Ok(String::new()));
        }
    }
    let pair = format!("{character}{close}");
    Some(editor.insert(&pair).map(|()| {
        editor.move_left();
        pair
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_keeps_the_current_indentation() {
        let mut editor = Editor::new("    value".to_owned());
        for _ in 0..9 {
            editor.move_right();
        }
        let inserted = enter(&mut editor).unwrap();
        assert_eq!(inserted, "\n    ");
        assert_eq!(editor.text(), "    value\n    ");
    }

    #[test]
    fn enter_between_braces_makes_an_indented_blank_line() {
        let mut editor = Editor::new("{}".to_owned());
        editor.move_right();
        enter(&mut editor).unwrap();
        assert_eq!(editor.text(), "{\n    \n}");
        editor.insert("value").unwrap();
        assert_eq!(editor.text(), "{\n    value\n}");
        editor.undo().unwrap();
        editor.undo().unwrap();
        assert_eq!(editor.text(), "{}");
    }

    #[test]
    fn enter_only_looks_at_the_text_left_of_the_caret() {
        // The caret sits inside the indentation, so the indentation is what
        // precedes it, not the indentation of the whole line.
        let mut editor = Editor::new("    value".to_owned());
        editor.move_right();
        let inserted = enter(&mut editor).unwrap();
        assert_eq!(inserted, "\n ");
        assert_eq!(editor.text(), " \n    value");
    }

    #[test]
    fn an_opening_delimiter_inserts_its_pair() {
        let mut editor = Editor::new(String::new());
        type_pair(&mut editor, "(").unwrap().unwrap();
        editor.insert("x").unwrap();
        type_pair(&mut editor, ")").unwrap().unwrap();
        assert_eq!(editor.text(), "(x)");
        assert_eq!(editor.caret().0, 3);
    }

    #[test]
    fn a_quote_inside_a_word_is_not_paired() {
        let mut editor = Editor::new("can".to_owned());
        for _ in 0..3 {
            editor.move_right();
        }
        assert!(type_pair(&mut editor, "'").is_none());
    }

    #[test]
    fn a_pair_steps_over_the_closing_delimiter_already_there() {
        let mut editor = Editor::new("()".to_owned());
        editor.move_right();
        let stepped = type_pair(&mut editor, ")").unwrap().unwrap();
        assert_eq!(stepped, "");
        assert_eq!(editor.caret().0, 2);
        assert_eq!(editor.text(), "()");
    }

    #[test]
    fn a_pair_before_wide_characters_keeps_the_offsets() {
        let mut editor = Editor::new("中 文".to_owned());
        for _ in 0..2 {
            editor.move_right();
        }
        type_pair(&mut editor, "\"").unwrap().unwrap();
        assert_eq!(editor.text(), "中 \"\"文");
        assert_eq!(editor.caret().0, 5);
    }

    #[test]
    fn a_quote_goes_around_a_selection() {
        let mut editor = Editor::new("say hi".to_owned());
        editor.select_range(TextOffset(0), TextOffset(3));
        let typed = type_text(&mut editor, "\"").unwrap();
        assert_eq!(typed, "\"");
        assert_eq!(editor.text(), "\"say\" hi");
        assert_eq!(
            editor.selected_text().as_deref(),
            Some("say"),
            "the text that was selected is still selected"
        );
    }

    #[test]
    fn a_bracket_goes_around_a_selection() {
        let mut editor = Editor::new("value".to_owned());
        editor.select_range(TextOffset(0), TextOffset(5));
        type_text(&mut editor, "(").unwrap();
        assert_eq!(editor.text(), "(value)");
    }

    #[test]
    fn a_pair_goes_around_a_selection_in_one_step() {
        let mut editor = Editor::new("say hi".to_owned());
        editor.select_range(TextOffset(0), TextOffset(3));
        type_text(&mut editor, "\"").unwrap();
        editor.undo().unwrap();
        assert_eq!(editor.text(), "say hi");
    }

    #[test]
    fn the_wrap_leaves_no_place_for_the_caret_to_go_back_to() {
        let mut editor = Editor::new("say hi".to_owned());
        editor.select_range(TextOffset(0), TextOffset(3));
        type_text(&mut editor, "\"").unwrap();
        assert!(
            !editor.cursor_undo(),
            "the text changed, so the old place is no place"
        );
    }

    #[test]
    fn a_selection_of_nothing_but_spaces_is_not_wrapped() {
        let mut editor = Editor::new("a   b".to_owned());
        editor.select_range(TextOffset(1), TextOffset(4));
        // The person is indenting, not quoting: the spaces are typed over.
        type_text(&mut editor, "\"").unwrap();
        assert_eq!(editor.text(), "a\"b");
    }

    #[test]
    fn a_quote_on_top_of_a_quote_is_not_wrapped() {
        let mut editor = Editor::new("\"".to_owned());
        editor.select_range(TextOffset(0), TextOffset(1));
        type_text(&mut editor, "\"").unwrap();
        assert_eq!(editor.text(), "\"");
    }

    #[test]
    fn a_character_that_is_not_a_pair_is_not_wrapped() {
        let mut editor = Editor::new("say".to_owned());
        editor.select_range(TextOffset(0), TextOffset(3));
        type_text(&mut editor, "x").unwrap();
        assert_eq!(editor.text(), "x");
    }

    #[test]
    fn a_selection_is_not_wrapped_when_nothing_is_selected() {
        let mut editor = Editor::new(String::new());
        assert!(surround_selection(&mut editor, "\"").is_none());
        // The quote brings its other half with it, the way it always does.
        assert_eq!(type_text(&mut editor, "\"").unwrap(), "\"\"");
        assert_eq!(editor.text(), "\"\"");
    }
}
