use mobius_editor_core::Editor;
use mobius_editor_core::indent::Indent;
use mobius_text::{ApplyError, TextOffset};

use crate::services::language_configuration::{
    AutoClosingPair, EnterAction, IndentAction, LanguageConfiguration,
};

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

/// Inserts a newline with the indentation the language asks for.
///
/// The language says what the enter key does: the rules of the file of VS
/// Code, the brackets of the language, and the rules of the indentation. A
/// language that says nothing gets what the editor has always done: a line
/// that ends with an opening bracket grows by one step.
///
/// Only the caret's line and the characters on either side of the caret are
/// read. Copying the text before and after the caret would walk the whole
/// document on every keystroke, which is what large files cannot afford.
pub fn enter(
    editor: &mut Editor,
    indent: &Indent,
    configuration: Option<&LanguageConfiguration>,
) -> Result<String, ApplyError> {
    let before = editor.line_prefix_at_caret();
    let after = the_text_after_the_caret(editor);
    let previous = the_line_above(editor);
    let line = the_line_of_the_caret(editor);
    // What the language says the key does. A language that says nothing gets
    // what the editor has always done.
    let action = match configuration {
        Some(configuration) => configuration.the_enter_action(&before, &after, &previous, &line),
        None => None,
    };
    let action = action.unwrap_or_else(|| what_the_editor_has_always_done(&before, &after));
    // The indentation of the line the caret is on.
    let indentation = take_away_from_the_end(&the_leading_whitespace(&before), action.remove_text);
    // The text that goes after the indentation: the text of the rule, or one
    // step of the indentation when the rule says nothing.
    let step = indent.unit();
    let written = match &action.append_text {
        Some(text) => match action.indent {
            IndentAction::Indent => format!("{step}{text}"),
            _ => text.clone(),
        },
        None => match action.indent {
            IndentAction::Indent | IndentAction::IndentOutdent => step.clone(),
            _ => String::new(),
        },
    };
    match action.indent {
        IndentAction::None => {
            let inserted = format!("\n{indentation}{written}");
            editor.insert(&inserted)?;
            Ok(inserted)
        }
        IndentAction::Indent => {
            let inserted = format!("\n{indentation}{written}");
            editor.insert(&inserted)?;
            Ok(inserted)
        }
        IndentAction::Outdent => {
            let less = one_step_less(&indentation, indent);
            let inserted = format!("\n{less}{written}");
            editor.insert(&inserted)?;
            Ok(inserted)
        }
        IndentAction::IndentOutdent => {
            // The line that closes the block stays where it is, and the new
            // line goes in front of it with one more step of the indentation.
            let inserted = format!("\n{indentation}{written}\n{indentation}");
            editor.insert(&inserted)?;
            // The caret goes to the end of the new line, before the line that
            // closes the block.
            for _ in 0..indentation.chars().count() + 1 {
                editor.move_left();
            }
            Ok(inserted)
        }
    }
}

/// What the editor has always done when the language says nothing.
///
/// A line that ends with an opening bracket grows by one step, and the line
/// that closes the block stays where it is.
fn what_the_editor_has_always_done(before: &str, after: &str) -> EnterAction {
    let opener = before
        .trim_end()
        .chars()
        .last()
        .filter(|character| matches!(character, '{' | '[' | '('));
    let closer = after.trim_start().chars().next();
    let matching = matches!(
        (opener, closer),
        (Some('{'), Some('}')) | (Some('['), Some(']')) | (Some('('), Some(')'))
    );
    let indent = if matching {
        IndentAction::IndentOutdent
    } else if opener.is_some() {
        IndentAction::Indent
    } else {
        IndentAction::None
    };
    EnterAction {
        indent,
        append_text: None,
        remove_text: 0,
    }
}

/// The text of the line the caret is on, behind the caret.
///
/// It is the text from the caret to the end of the line, and nothing at all
/// when the caret is at the end of the line. This is what VS Code does, and
/// the rules of the files are written for it: the rule that writes the
/// comment of the next line asks that there be something behind the caret.
fn the_text_after_the_caret(editor: &Editor) -> String {
    let buffer = editor.buffer();
    let caret = editor.caret().0;
    let line = buffer.line_of_offset(caret);
    let text = buffer.line_text(line);
    let start = buffer.line_range(line).start.0;
    let column = caret.saturating_sub(start).min(text.len());
    text[column..].to_owned()
}

/// The line above the one the caret is on.
///
/// It is nothing when the caret is on the first line of the document.
fn the_line_above(editor: &Editor) -> String {
    let buffer = editor.buffer();
    let line = buffer.line_of_offset(editor.caret().0);
    if line == 0 {
        return String::new();
    }
    buffer.line_text(line - 1)
}

/// The whole line the caret is on.
fn the_line_of_the_caret(editor: &Editor) -> String {
    let buffer = editor.buffer();
    buffer.line_text(buffer.line_of_offset(editor.caret().0))
}

/// The whitespace at the start of the text.
fn the_leading_whitespace(text: &str) -> String {
    text.chars()
        .take_while(|character| character.is_whitespace())
        .collect()
}

/// Takes that many characters away from the end of the text.
fn take_away_from_the_end(text: &str, count: usize) -> String {
    let mut characters: Vec<char> = text.chars().collect();
    for _ in 0..count {
        characters.pop();
    }
    characters.into_iter().collect()
}

/// The text without one step of the indentation.
///
/// A line that has less indentation than one step keeps what it has: taking
/// away more than there is would take the text of the line away with it.
fn one_step_less(indentation: &str, indent: &Indent) -> String {
    let trimmed = indentation.trim_end();
    if let Some(rest) = trimmed.strip_suffix('\t') {
        return rest.to_owned();
    }
    let step = indent.tab_size.max(1);
    let mut characters: Vec<char> = trimmed.chars().collect();
    for _ in 0..step {
        characters.pop();
    }
    characters.into_iter().collect()
}

/// Does what typing `text` does.
///
/// The text may go around a selection, it may bring its pair with it, or it
/// may go in as it is. What was typed is returned: it is empty when the
/// character only stepped over another one and nothing went into the
/// document.
///
/// The language says which pairs close themselves: a language the editor has
/// no configuration for gets the pairs the editor has always known.
pub fn type_text(
    editor: &mut Editor,
    text: &str,
    configuration: Option<&LanguageConfiguration>,
) -> Result<String, ApplyError> {
    // A selection that is not empty: the character may go around it.
    if let Some(outcome) = surround_selection(editor, text, configuration) {
        return outcome;
    }
    // A pair of delimiters: the character may bring its other half with it.
    if let Some(outcome) = type_pair(editor, text, configuration) {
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
pub fn surround_selection(
    editor: &mut Editor,
    text: &str,
    configuration: Option<&LanguageConfiguration>,
) -> Option<Result<String, ApplyError>> {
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
    let (open, close) = the_surrounding_pair(configuration, character)?;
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
        (range.start..range.start, open.clone()),
        (range.end..range.end, close.clone()),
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

/// The pair that goes around a selection, when the character is one.
///
/// The language says which pairs those are. A language the editor has no
/// configuration for gets the pairs the editor has always known.
fn the_surrounding_pair(
    configuration: Option<&LanguageConfiguration>,
    character: char,
) -> Option<(String, String)> {
    match configuration {
        Some(configuration) => configuration
            .surrounding_pairs
            .iter()
            .find(|(open, _)| open.starts_with(character))
            .map(|(open, close)| (open.clone(), close.clone())),
        None => THE_PAIRS
            .iter()
            .find(|(open, _)| open.starts_with(character))
            .map(|(open, close)| ((*open).to_owned(), (*close).to_owned())),
    }
}

/// Inserts paired delimiters or steps over a closing delimiter already there.
/// Returns `None` when ordinary text insertion should handle the text.
pub fn type_pair(
    editor: &mut Editor,
    text: &str,
    configuration: Option<&LanguageConfiguration>,
) -> Option<Result<String, ApplyError>> {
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
    let Some(configuration) = configuration else {
        // No language: the pairs the editor has always known.
        return the_pair_the_editor_has_always_known(editor, character, after);
    };
    let pair = the_pair_that_closes_itself(configuration, editor, character)?;
    // The character behind the caret may stop the pair from closing itself.
    if let Some(character_after) = after
        && configuration
            .the_auto_close_before(is_a_quote(character))
            .contains(character_after)
    {
        return None;
    }
    // A quote does not close itself after a word: `don't` is not a quote
    // that opens a string.
    if is_a_quote(character)
        && editor
            .char_before_caret()
            .is_some_and(|previous| previous.is_alphanumeric() || previous == '_')
    {
        return None;
    }
    // A pair does not close itself inside a string or a comment when the
    // language says so.
    if pair.not_in.iter().any(|place| place == "string" || place == "comment") {
        let (in_a_string, in_a_comment) = where_the_caret_is(editor, configuration);
        let in_a_string = pair.not_in.iter().any(|place| place == "string") && in_a_string;
        let in_a_comment = pair.not_in.iter().any(|place| place == "comment") && in_a_comment;
        if in_a_string || in_a_comment {
            return None;
        }
    }
    let close = pair.close.clone();
    let pair = format!("{character}{close}");
    let length = close.chars().count();
    Some(editor.insert(&pair).map(|()| {
        // The caret goes between the two halves of the pair.
        for _ in 0..length {
            editor.move_left();
        }
        pair
    }))
}

/// The pairs the editor has always known, for a language it knows nothing
/// about.
fn the_pair_the_editor_has_always_known(
    editor: &mut Editor,
    character: char,
    after: Option<char>,
) -> Option<Result<String, ApplyError>> {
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

/// The pair that closes itself when this character is typed.
///
/// The language says which pairs those are. The pair whose opening text is
/// the longest wins: a language may have a pair of one character and a pair
/// of several, and the longer one is the one that was meant.
fn the_pair_that_closes_itself<'a>(
    configuration: &'a LanguageConfiguration,
    editor: &Editor,
    character: char,
) -> Option<&'a AutoClosingPair> {
    let before = editor.line_prefix_at_caret();
    let mut found: Option<&AutoClosingPair> = None;
    for pair in &configuration.auto_closing_pairs {
        if !pair.open.ends_with(character) {
            continue;
        }
        // The text in front of the caret and the character that was typed
        // must be the opening text of the pair.
        let wanted = pair.open.chars().count();
        let taken = wanted.saturating_sub(1);
        let prefix: String = before
            .chars()
            .rev()
            .take(taken)
            .collect::<Vec<char>>()
            .into_iter()
            .rev()
            .collect();
        if format!("{prefix}{character}") != pair.open {
            continue;
        }
        if found.is_none_or(|current| pair.open.len() > current.open.len()) {
            found = Some(pair);
        }
    }
    found
}

/// Where the caret is: inside a string, or inside a comment.
///
/// The text of the line in front of the caret is read, and the tokens of the
/// language are used: the quotes that the language says do not close
/// themselves inside a string, and the tokens that start a comment.
fn where_the_caret_is(
    editor: &Editor,
    configuration: &LanguageConfiguration,
) -> (bool, bool) {
    let text = editor.line_prefix_at_caret();
    let quotes = configuration.the_quotes_inside_a_string();
    let line_comment = configuration.comments.line.as_deref();
    let block_comment = configuration
        .comments
        .block
        .as_ref()
        .map(|(start, end)| (start.as_str(), end.as_str()));
    scan_the_line(&text, &quotes, line_comment, block_comment)
}

/// Reads the line and says where the caret is.
///
/// It is a reading of the line and not a reading of the whole file: a
/// string or a comment of a line does not go past the end of the line,
/// except for a block of comments, which does.
fn scan_the_line(
    text: &str,
    quotes: &[&str],
    line_comment: Option<&str>,
    block_comment: Option<(&str, &str)>,
) -> (bool, bool) {
    let mut in_a_string = false;
    let mut in_a_comment = false;
    let mut closing = '\0';
    let mut index = 0;
    while index < text.len() {
        let rest = &text[index..];
        let character = rest.chars().next().unwrap_or('\0');
        if in_a_string {
            // A backslash takes the character after it into the string.
            if character == '\\' {
                index += 1;
                if let Some(next) = text[index..].chars().next() {
                    index += next.len_utf8();
                }
                continue;
            }
            if character == closing {
                in_a_string = false;
            }
            index += character.len_utf8();
            continue;
        }
        if in_a_comment {
            // The rest of a line that is a comment of a line is a comment.
            if let Some((_, end)) = block_comment
                && !end.is_empty()
                && rest.starts_with(end)
            {
                in_a_comment = false;
                index += end.len();
                continue;
            }
            index += character.len_utf8();
            continue;
        }
        // A comment of a line takes the rest of the line with it.
        if let Some(token) = line_comment
            && !token.is_empty()
            && rest.starts_with(token)
        {
            in_a_comment = true;
            break;
        }
        // A block of comments.
        if let Some((start, _)) = block_comment
            && !start.is_empty()
            && rest.starts_with(start)
        {
            in_a_comment = true;
            index += start.len();
            continue;
        }
        // A quote opens a string.
        if let Some(quote) = quotes.iter().find(|quote| rest.starts_with(**quote)) {
            in_a_string = true;
            closing = quote.chars().last().unwrap_or('\0');
            index += quote.len();
            continue;
        }
        index += character.len_utf8();
    }
    (in_a_string, in_a_comment)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The configuration of a language, when the editor has one.
    fn the_configuration_of(language: &str) -> Option<&'static LanguageConfiguration> {
        crate::services::language_configuration::configuration_of(language)
    }

    #[test]
    fn enter_keeps_the_current_indentation() {
        let mut editor = Editor::new("    value".to_owned());
        for _ in 0..9 {
            editor.move_right();
        }
        let inserted = enter(&mut editor, &Indent::default(), None).unwrap();
        assert_eq!(inserted, "\n    ");
        assert_eq!(editor.text(), "    value\n    ");
    }

    #[test]
    fn enter_between_braces_makes_an_indented_blank_line() {
        let mut editor = Editor::new("{}".to_owned());
        editor.move_right();
        enter(&mut editor, &Indent::default(), None).unwrap();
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
        let inserted = enter(&mut editor, &Indent::default(), None).unwrap();
        assert_eq!(inserted, "\n ");
        assert_eq!(editor.text(), " \n    value");
    }

    #[test]
    fn the_enter_key_of_rust_grows_the_line_that_opens_a_block() {
        let configuration = the_configuration_of("rust").expect("rust has a configuration");
        let mut editor = Editor::new("fn main() {".to_owned());
        for _ in 0..11 {
            editor.move_right();
        }
        let inserted = enter(&mut editor, &Indent::default(), Some(configuration)).unwrap();
        assert_eq!(inserted, "\n    ");
        assert_eq!(editor.text(), "fn main() {\n    ");
    }

    #[test]
    fn the_enter_key_of_rust_shrinks_the_line_that_closes_a_block() {
        let configuration = the_configuration_of("rust").expect("rust has a configuration");
        let mut editor = Editor::new("    let x = 1;\n    }".to_owned());
        for _ in 0..20 {
            editor.move_right();
        }
        let inserted = enter(&mut editor, &Indent::default(), Some(configuration)).unwrap();
        assert_eq!(inserted, "\n");
        assert_eq!(editor.text(), "    let x = 1;\n    }\n");
    }

    #[test]
    fn the_enter_key_of_rust_writes_the_comment_of_the_next_line() {
        let configuration = the_configuration_of("rust").expect("rust has a configuration");
        // The rule of the language asks that there be something behind the
        // caret: the caret is in the middle of the line.
        let mut editor = Editor::new("// hello world".to_owned());
        for _ in 0..8 {
            editor.move_right();
        }
        let inserted = enter(&mut editor, &Indent::default(), Some(configuration)).unwrap();
        assert_eq!(inserted, "\n// ");
        assert_eq!(editor.text(), "// hello\n//  world");
    }

    #[test]
    fn the_enter_key_of_rust_says_nothing_at_the_end_of_a_comment() {
        // At the end of the line there is nothing behind the caret, and the
        // rule of the language says nothing. This is what VS Code does.
        let configuration = the_configuration_of("rust").expect("rust has a configuration");
        let mut editor = Editor::new("// hello".to_owned());
        for _ in 0..8 {
            editor.move_right();
        }
        let inserted = enter(&mut editor, &Indent::default(), Some(configuration)).unwrap();
        assert_eq!(inserted, "\n");
        assert_eq!(editor.text(), "// hello\n");
    }

    #[test]
    fn the_enter_key_of_python_grows_the_line_after_a_colon() {
        let configuration = the_configuration_of("python").expect("python has a configuration");
        let mut editor = Editor::new("def name():".to_owned());
        for _ in 0..11 {
            editor.move_right();
        }
        let inserted = enter(&mut editor, &Indent::default(), Some(configuration)).unwrap();
        assert_eq!(inserted, "\n    ");
        assert_eq!(editor.text(), "def name():\n    ");
    }

    #[test]
    fn the_enter_key_of_typescript_writes_the_star_of_the_next_line() {
        let configuration = the_configuration_of("typescript").expect("typescript has one");
        let mut editor = Editor::new("/** something".to_owned());
        for _ in 0..13 {
            editor.move_right();
        }
        let inserted = enter(&mut editor, &Indent::default(), Some(configuration)).unwrap();
        assert_eq!(inserted, "\n * ");
        assert_eq!(editor.text(), "/** something\n * ");
    }

    #[test]
    fn the_enter_key_of_typescript_keeps_the_line_that_closes_the_comment() {
        let configuration = the_configuration_of("typescript").expect("typescript has one");
        let mut editor = Editor::new("/** */".to_owned());
        for _ in 0..3 {
            editor.move_right();
        }
        let inserted = enter(&mut editor, &Indent::default(), Some(configuration)).unwrap();
        assert_eq!(inserted, "\n * \n");
        assert_eq!(editor.text(), "/**\n * \n */");
        // The caret goes to the end of the new line, before the line that
        // closes the comment.
        assert_eq!(editor.caret().0, 7);
    }

    #[test]
    fn a_language_without_a_configuration_does_what_the_editor_always_did() {
        // TOML has no configuration in VS Code, and so it has none here.
        assert!(the_configuration_of("toml").is_none(), "toml");
        let mut editor = Editor::new("fn main() {".to_owned());
        for _ in 0..11 {
            editor.move_right();
        }
        let inserted = enter(&mut editor, &Indent::default(), None).unwrap();
        assert_eq!(inserted, "\n    ");
    }

    #[test]
    fn the_pair_of_the_language_closes_itself() {
        let configuration = the_configuration_of("rust").expect("rust has a configuration");
        let mut editor = Editor::new(String::new());
        type_text(&mut editor, "(", Some(configuration)).unwrap();
        assert_eq!(editor.text(), "()");
        assert_eq!(editor.caret().0, 1);
    }

    #[test]
    fn a_quote_of_the_language_closes_itself() {
        let configuration = the_configuration_of("rust").expect("rust has a configuration");
        let mut editor = Editor::new(String::new());
        type_text(&mut editor, "\"", Some(configuration)).unwrap();
        assert_eq!(editor.text(), "\"\"");
        assert_eq!(editor.caret().0, 1);
    }

    #[test]
    fn a_quote_does_not_close_itself_inside_a_string() {
        let configuration = the_configuration_of("python").expect("python has a configuration");
        // The caret is inside a string: a quote that closes itself would
        // open a second string.
        let mut editor = Editor::new("x = \"hello ".to_owned());
        for _ in 0..11 {
            editor.move_right();
        }
        type_text(&mut editor, "\"", Some(configuration)).unwrap();
        assert_eq!(editor.text(), "x = \"hello \"");
    }

    #[test]
    fn a_quote_does_not_close_itself_inside_a_comment() {
        let configuration = the_configuration_of("typescript").expect("typescript has one");
        // The quote of TypeScript does not close itself inside a comment.
        let mut editor = Editor::new("// note ".to_owned());
        for _ in 0..8 {
            editor.move_right();
        }
        type_text(&mut editor, "'", Some(configuration)).unwrap();
        assert_eq!(editor.text(), "// note '");
    }

    #[test]
    fn the_pair_does_not_close_itself_before_a_character_that_cannot_start_an_expression() {
        let configuration = the_configuration_of("rust").expect("rust has a configuration");
        // A closing bracket is already there: the pair does not close itself.
        let mut editor = Editor::new("()".to_owned());
        editor.move_right();
        type_text(&mut editor, "(", Some(configuration)).unwrap();
        assert_eq!(editor.text(), "(()");
    }

    #[test]
    fn the_pair_of_typescript_closes_itself_before_a_quote() {
        // TypeScript says which characters stop a pair from closing itself,
        // and a quote is not one of them.
        let configuration = the_configuration_of("typescript").expect("typescript has one");
        let mut editor = Editor::new("\"".to_owned());
        type_text(&mut editor, "(", Some(configuration)).unwrap();
        assert_eq!(editor.text(), "()\"");
    }

    #[test]
    fn the_longest_pair_that_closes_itself_wins() {
        // TypeScript has a pair of several characters: `/**` closes itself
        // with ` */`.
        let configuration = the_configuration_of("typescript").expect("typescript has one");
        let mut editor = Editor::new(String::new());
        for character in ["/", "*", "*"] {
            type_text(&mut editor, character, Some(configuration)).unwrap();
        }
        assert_eq!(editor.text(), "/** */");
        // The caret goes between the two halves of the pair.
        assert_eq!(editor.caret().0, 3);
    }

    #[test]
    fn a_quote_of_markdown_does_not_close_itself() {
        // Markdown has no quote that closes itself: it has one that goes
        // around a selection.
        let configuration = the_configuration_of("markdown").expect("markdown has one");
        let mut editor = Editor::new(String::new());
        type_text(&mut editor, "\"", Some(configuration)).unwrap();
        assert_eq!(editor.text(), "\"");
    }

    #[test]
    fn the_pairs_that_go_around_a_selection_are_the_pairs_of_the_language() {
        let configuration = the_configuration_of("markdown").expect("markdown has one");
        let mut editor = Editor::new("word".to_owned());
        editor.select_range(TextOffset(0), TextOffset(4));
        type_text(&mut editor, "\"", Some(configuration)).unwrap();
        assert_eq!(editor.text(), "\"word\"");
    }

    #[test]
    fn a_language_without_a_configuration_keeps_the_pairs_the_editor_always_knew() {
        let mut editor = Editor::new(String::new());
        type_text(&mut editor, "(", None).unwrap();
        assert_eq!(editor.text(), "()");
    }

    #[test]
    fn an_opening_delimiter_inserts_its_pair() {
        let mut editor = Editor::new(String::new());
        type_pair(&mut editor, "(", None).unwrap().unwrap();
        editor.insert("x").unwrap();
        type_pair(&mut editor, ")", None).unwrap().unwrap();
        assert_eq!(editor.text(), "(x)");
        assert_eq!(editor.caret().0, 3);
    }

    #[test]
    fn a_quote_inside_a_word_is_not_paired() {
        let mut editor = Editor::new("can".to_owned());
        for _ in 0..3 {
            editor.move_right();
        }
        assert!(type_pair(&mut editor, "'", None).is_none());
    }

    #[test]
    fn a_pair_steps_over_the_closing_delimiter_already_there() {
        let mut editor = Editor::new("()".to_owned());
        editor.move_right();
        let stepped = type_pair(&mut editor, ")", None).unwrap().unwrap();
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
        type_pair(&mut editor, "\"", None).unwrap().unwrap();
        assert_eq!(editor.text(), "中 \"\"文");
        assert_eq!(editor.caret().0, 5);
    }

    #[test]
    fn a_quote_goes_around_a_selection() {
        let mut editor = Editor::new("say hi".to_owned());
        editor.select_range(TextOffset(0), TextOffset(3));
        let typed = type_text(&mut editor, "\"", None).unwrap();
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
        type_text(&mut editor, "(", None).unwrap();
        assert_eq!(editor.text(), "(value)");
    }

    #[test]
    fn a_pair_goes_around_a_selection_in_one_step() {
        let mut editor = Editor::new("say hi".to_owned());
        editor.select_range(TextOffset(0), TextOffset(3));
        type_text(&mut editor, "\"", None).unwrap();
        editor.undo().unwrap();
        assert_eq!(editor.text(), "say hi");
    }

    #[test]
    fn the_wrap_leaves_no_place_for_the_caret_to_go_back_to() {
        let mut editor = Editor::new("say hi".to_owned());
        editor.select_range(TextOffset(0), TextOffset(3));
        type_text(&mut editor, "\"", None).unwrap();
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
        type_text(&mut editor, "\"", None).unwrap();
        assert_eq!(editor.text(), "a\"b");
    }

    #[test]
    fn a_quote_on_top_of_a_quote_is_not_wrapped() {
        let mut editor = Editor::new("\"".to_owned());
        editor.select_range(TextOffset(0), TextOffset(1));
        type_text(&mut editor, "\"", None).unwrap();
        assert_eq!(editor.text(), "\"");
    }

    #[test]
    fn a_character_that_is_not_a_pair_is_not_wrapped() {
        let mut editor = Editor::new("say".to_owned());
        editor.select_range(TextOffset(0), TextOffset(3));
        type_text(&mut editor, "x", None).unwrap();
        assert_eq!(editor.text(), "x");
    }

    #[test]
    fn a_selection_is_not_wrapped_when_nothing_is_selected() {
        let mut editor = Editor::new(String::new());
        assert!(surround_selection(&mut editor, "\"", None).is_none());
        // The quote brings its other half with it, the way it always does.
        assert_eq!(type_text(&mut editor, "\"", None).unwrap(), "\"\"");
        assert_eq!(editor.text(), "\"\"");
    }
}
