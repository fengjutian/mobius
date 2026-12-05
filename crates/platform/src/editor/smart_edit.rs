use codeweaver_editor_core::Editor;
use codeweaver_text::ApplyError;

/// Inserts a newline with the indentation implied by the current line.
///
/// Only the caret's line and the characters on either side of the caret are
/// read. Copying the text before and after the caret would walk the whole
/// document on every keystroke, which is what large files cannot afford.
pub fn enter(editor: &mut Editor) -> Result<String, ApplyError> {
    let line = editor.line_prefix_at_caret();
    let indent: String = line.chars().take_while(|character| character.is_whitespace()).collect();
    let opener = line.trim_end().chars().last().filter(|character| matches!(character, '{' | '[' | '('));
    let closer = editor.char_after_caret();
    let matching = matches!((opener, closer), (Some('{'), Some('}')) | (Some('['), Some(']')) | (Some('('), Some(')')));
    let extra = if opener.is_some() { "    " } else { "" };
    let inserted = if matching {
        format!("\n{indent}{extra}\n{indent}")
    } else {
        format!("\n{indent}{extra}")
    };
    editor.insert(&inserted)?;
    if matching {
        for _ in 0..indent.chars().count() + 1 { editor.move_left(); }
    }
    Ok(inserted)
}

/// Inserts paired delimiters or steps over a closing delimiter already there.
/// Returns `None` when ordinary text insertion should handle the text.
pub fn type_pair(editor: &mut Editor, text: &str) -> Option<Result<String, ApplyError>> {
    if editor.cursor_count() != 1 || !editor.selection().is_empty(editor.buffer()) {
        return None;
    }
    let character = text.chars().next()?;
    if text.chars().count() != 1 { return None; }
    let after = editor.char_after_caret();
    if matches!(character, ')' | ']' | '}') && after == Some(character) {
        editor.move_right();
        return Some(Ok(String::new()));
    }
    let close = match character {
        '(' => ')', '[' => ']', '{' => '}',
        '"' | '\'' | '`' => character,
        _ => return None,
    };
    if matches!(character, '"' | '\'' | '`') {
        if editor.char_before_caret().is_some_and(|previous| previous.is_alphanumeric() || previous == '_') {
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
        for _ in 0..9 { editor.move_right(); }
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
        for _ in 0..3 { editor.move_right(); }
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
        for _ in 0..2 { editor.move_right(); }
        type_pair(&mut editor, "\"").unwrap().unwrap();
        assert_eq!(editor.text(), "中 \"\"文");
        assert_eq!(editor.caret().0, 5);
    }
}
