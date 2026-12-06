//! Context keys: the conditions under which a command can be used.
//!
//! They are written the way VS Code writes them:
//! `editorTextFocus && !editorReadonly`, `resourceLangId == rust`,
//! `editorHasSelection || terminalFocus`, `resourceFilename =~ /\.md$/`.
//! The text is read into a tree of [`Clause`]s, and the tree is then asked
//! whether it holds, with the editor as it is now ([`ContextKeys`]).
//!
//! Two things are kept apart:
//!
//! - **Reading** ([`parse_clause`]) turns one line of text into one tree. A line
//!   that cannot be read says which part of it cannot be read, so that the
//!   person can find it in the line.
//! - **Asking** ([`Clause::allows`]) asks the tree one question with the
//!   keys as they are now. A key that is not defined is false: a command
//!   should not be unusable because of a key nobody told it about.
//!
//! This module touches no window and no buffer: it is only about how words
//! relate to words, so it can be tested on its own.

use std::collections::HashMap;

use regex::{Regex, RegexBuilder};

/// The value of a context key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextValue {
    /// Whether it is true or false.
    Bool(bool),
    /// A piece of text.
    Text(String),
}

impl ContextValue {
    /// What the value says when it is read as text.
    ///
    /// A bool reads as `true` or `false`, so it can be compared with a word.
    pub fn as_text(&self) -> &str {
        match self {
            ContextValue::Bool(true) => "true",
            ContextValue::Bool(false) => "false",
            ContextValue::Text(text) => text,
        }
    }

    /// Whether the value counts as being there.
    ///
    /// An empty text counts as nothing: an empty thing is not a thing.
    pub fn is_truthy(&self) -> bool {
        match self {
            ContextValue::Bool(value) => *value,
            ContextValue::Text(text) => !text.is_empty(),
        }
    }
}

/// The editor as it is now: the table of context keys.
///
/// A key is a name (`editorTextFocus`) and a value is a bool or a piece of text.
/// A key that is not in the table is false.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextKeys {
    values: HashMap<String, ContextValue>,
}

impl ContextKeys {
    /// An empty table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets a key.
    pub fn set(&mut self, key: &str, value: ContextValue) {
        self.values.insert(key.to_owned(), value);
    }

    /// Sets a key to a bool.
    pub fn set_bool(&mut self, key: &str, value: bool) {
        self.set(key, ContextValue::Bool(value));
    }

    /// Sets a key to a piece of text.
    pub fn set_text(&mut self, key: &str, text: &str) {
        self.set(key, ContextValue::Text(text.to_owned()));
    }

    /// The value of a key.
    pub fn get(&self, key: &str) -> Option<&ContextValue> {
        self.values.get(key)
    }

    /// Whether a key is in the table.
    pub fn contains(&self, key: &str) -> bool {
        self.values.contains_key(key)
    }

    /// Takes a key away and leaves its value.
    pub fn remove(&mut self, key: &str) -> Option<ContextValue> {
        self.values.remove(key)
    }
}

/// One when clause: what it looks like after it has been read.
///
/// The tree is shaped like this:
///
/// ```text
/// editorTextFocus && !editorReadonly
/// └─ and
///    ├─ key editorTextFocus
///    └─ not
///       └─ key editorReadonly
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clause {
    /// No condition at all: always allowed.
    Always,
    /// One context key: `editorTextFocus`.
    Key(String),
    /// One context key compared with a word: `resourceLangId == rust`.
    Equal {
        /// The key that is compared.
        key: String,
        /// The value it is compared with.
        value: String,
    },
    /// One context key compared with a word: `resourceLangId != rust`.
    NotEqual {
        /// The key that is compared.
        key: String,
        /// The value it is compared with.
        value: String,
    },
    /// One context key matched by a regular expression:
    /// `resourceFilename =~ /\.md$/`.
    Matches {
        /// The key that is matched.
        key: String,
        /// The pattern it is matched by.
        pattern: Pattern,
    },
    /// Negation: `!editorReadonly`.
    Not(Box<Clause>),
    /// And: `a && b`.
    And(Box<Clause>, Box<Clause>),
    /// Or: `a || b`.
    Or(Box<Clause>, Box<Clause>),
}

/// A regular expression, read once and kept.
///
/// The pattern is written the way VS Code writes it: `/pattern/flags`. The
/// text is kept as well, because the regex itself cannot be compared: two
/// patterns are the same when the text of them is the same.
#[derive(Clone, Debug)]
pub struct Pattern {
    /// The pattern as it was written.
    text: String,
    /// The regex that was read out of it.
    regex: Regex,
}

impl Pattern {
    /// Reads a pattern.
    ///
    /// The flags are the ones VS Code knows: `i` (the case does not matter),
    /// `m` (the line ends are the ends of lines) and `s` (the dot is also
    /// the end of a line). A pattern that cannot be read is **said to be
    /// wrong**, so that the person can fix it.
    pub fn new(pattern: &str, flags: &str) -> Result<Self, String> {
        let regex = RegexBuilder::new(pattern)
            .case_insensitive(flags.contains('i'))
            .multi_line(flags.contains('m'))
            .dot_matches_new_line(flags.contains('s'))
            .build()
            .map_err(|error| format!("正则 /{pattern}/ 读不出来：{error}"))?;
        Ok(Pattern {
            text: format!("/{pattern}/{flags}"),
            regex,
        })
    }

    /// Whether the text matches the pattern.
    ///
    /// It is a **part** of the text that has to match: `/\.md$/` matches
    /// "readme.md", the way VS Code's `RegExp.test` does.
    pub fn matches(&self, text: &str) -> bool {
        self.regex.is_match(text)
    }

    /// The pattern as it was written.
    pub fn text(&self) -> &str {
        &self.text
    }
}

impl PartialEq for Pattern {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for Pattern {}

impl Clause {
    /// Whether the condition holds with the keys as they are now.
    ///
    /// A key that is not in the table is false: `key == value` is false and
    /// `key != value` is true.
    pub fn allows(&self, keys: &ContextKeys) -> bool {
        match self {
            Clause::Always => true,
            Clause::Key(key) => keys.get(key).is_some_and(ContextValue::is_truthy),
            Clause::Equal { key, value } => match keys.get(key) {
                Some(found) => found.as_text() == value,
                None => false,
            },
            Clause::NotEqual { key, value } => match keys.get(key) {
                Some(found) => found.as_text() != value,
                None => true,
            },
            Clause::Matches { key, pattern } => match keys.get(key) {
                Some(found) => pattern.matches(found.as_text()),
                None => false,
            },
            Clause::Not(inner) => !inner.allows(keys),
            Clause::And(left, right) => left.allows(keys) && right.allows(keys),
            Clause::Or(left, right) => left.allows(keys) || right.allows(keys),
        }
    }

    /// The condition as a line of text.
    ///
    /// The text that comes back is close to the text that went in: parentheses
    /// show up only where they are needed.
    pub fn text(&self) -> String {
        self.text_with(0)
    }

    /// The condition as text, with the tightness of the clause around it.
    fn text_with(&self, tightness: u8) -> String {
        match self {
            Clause::Always => String::new(),
            Clause::Key(key) => key.clone(),
            Clause::Equal { key, value } => format!("{key} == {value}"),
            Clause::NotEqual { key, value } => format!("{key} != {value}"),
            Clause::Matches { key, pattern } => format!("{key} =~ {}", pattern.text()),
            Clause::Not(inner) => {
                let text = format!("!{}", inner.text_with(3));
                if self.tightness() < tightness {
                    format!("({text})")
                } else {
                    text
                }
            }
            Clause::And(left, right) => {
                let text = format!("{} && {}", left.text_with(2), right.text_with(2));
                if self.tightness() < tightness {
                    format!("({text})")
                } else {
                    text
                }
            }
            Clause::Or(left, right) => {
                let text = format!("{} || {}", left.text_with(1), right.text_with(1));
                if self.tightness() < tightness {
                    format!("({text})")
                } else {
                    text
                }
            }
        }
    }

    /// How tight the condition is: the smaller the number, the looser.
    ///
    /// `Or` is the loosest, `And` comes next, `Not` is the tightest. It decides
    /// whether parentheses are needed.
    fn tightness(&self) -> u8 {
        match self {
            Clause::Always | Clause::Key(_) | Clause::Equal { .. } | Clause::NotEqual { .. } => 4,
            Clause::Matches { .. } => 4,
            Clause::Not(_) => 3,
            Clause::And(_, _) => 2,
            Clause::Or(_, _) => 1,
        }
    }
}

/// Reads one when clause.
///
/// An empty text is a clause with no condition at all: it is always allowed.
/// A clause that cannot be read says which part of it cannot be read.
pub fn parse_clause(text: &str) -> Result<Clause, String> {
    let tokens = lex(text)?;
    if tokens.is_empty() {
        return Ok(Clause::Always);
    }
    let mut parser = Parser { tokens, at: 0 };
    let clause = parser.clause()?;
    if let Some(token) = parser.peek() {
        return Err(format!(
            "when 子句后面多出来的 {} 读不出来",
            describe(token)
        ));
    }
    Ok(clause)
}

/// One thing in the line of text.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    /// One word: a context key, or a value.
    Word(String),
    /// Text in quotes.
    Quoted(String),
    /// `!`
    Not,
    /// `&&`
    And,
    /// `||`
    Or,
    /// `==`
    Equal,
    /// `!=`
    NotEqual,
    /// `=~`
    RegexOp,
    /// A regular expression: `/pattern/flags`.
    Regex { pattern: String, flags: String },
    /// `(`
    Open,
    /// `)`
    Close,
}

/// What a token says when it is read as words.
fn describe(token: &Token) -> String {
    match token {
        Token::Word(word) => word.clone(),
        Token::Quoted(text) => format!("「{text}」"),
        Token::Not => "!".to_owned(),
        Token::And => "&&".to_owned(),
        Token::Or => "||".to_owned(),
        Token::Equal => "==".to_owned(),
        Token::NotEqual => "!=".to_owned(),
        Token::RegexOp => "=~".to_owned(),
        Token::Regex { pattern, flags } => format!("/{pattern}/{flags}"),
        Token::Open => "(".to_owned(),
        Token::Close => ")".to_owned(),
    }
}

/// Whether a character can be part of a name.
fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '.' || ch == '-'
}

/// Cuts a line of text into the things in it.
fn lex(text: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let ch = chars[at];
        match ch {
            ' ' | '\t' | '\n' | '\r' => at += 1,
            '&' => {
                if chars.get(at + 1) == Some(&'&') {
                    tokens.push(Token::And);
                    at += 2;
                } else {
                    return Err("when 子句里的 & 读不出来：与要写成 &&".to_owned());
                }
            }
            '|' => {
                if chars.get(at + 1) == Some(&'|') {
                    tokens.push(Token::Or);
                    at += 2;
                } else {
                    return Err("when 子句里的 | 读不出来：或要写成 ||".to_owned());
                }
            }
            '=' => {
                if chars.get(at + 1) == Some(&'=') {
                    tokens.push(Token::Equal);
                    at += 2;
                } else if chars.get(at + 1) == Some(&'~') {
                    tokens.push(Token::RegexOp);
                    at += 2;
                } else {
                    return Err("when 子句里的 = 读不出来：比较要写成 ==".to_owned());
                }
            }
            '!' => {
                if chars.get(at + 1) == Some(&'=') {
                    tokens.push(Token::NotEqual);
                    at += 2;
                } else {
                    tokens.push(Token::Not);
                    at += 1;
                }
            }
            '(' => {
                tokens.push(Token::Open);
                at += 1;
            }
            ')' => {
                tokens.push(Token::Close);
                at += 1;
            }
            '"' | '\'' => {
                let quote = ch;
                at += 1;
                let mut word = String::new();
                let mut closed = false;
                while at < chars.len() {
                    if chars[at] == quote {
                        closed = true;
                        at += 1;
                        break;
                    }
                    word.push(chars[at]);
                    at += 1;
                }
                if !closed {
                    return Err(format!("when 子句里的 {quote} 没有关上"));
                }
                tokens.push(Token::Quoted(word));
            }
            '/' => {
                // A regular expression, the way VS Code writes it:
                // `/pattern/flags`. The slash that is in the pattern is
                // escaped, or it is inside a character class.
                let (pattern, flags) = read_the_regex(&chars, &mut at)?;
                tokens.push(Token::Regex { pattern, flags });
            }
            _ if is_word_char(ch) => {
                let mut word = String::new();
                while at < chars.len() && is_word_char(chars[at]) {
                    word.push(chars[at]);
                    at += 1;
                }
                tokens.push(Token::Word(word));
            }
            _ => return Err(format!("when 子句里的 {ch} 读不出来：不是条件里能用的字")),
        }
    }
    Ok(tokens)
}

/// Reads the regular expression that starts at the slash.
///
/// The pattern is the way VS Code writes it: `/pattern/flags`. The slash
/// that ends the pattern is the first one that is neither escaped nor
/// inside a character class. The letters after it are the flags.
///
/// A pattern that is not closed is **said to be wrong**: a condition that
/// cannot be read is named, not guessed.
fn read_the_regex(chars: &[char], at: &mut usize) -> Result<(String, String), String> {
    *at += 1;
    let mut pattern = String::new();
    let mut escaped = false;
    let mut in_class = false;
    let mut closed = false;
    while *at < chars.len() {
        let ch = chars[*at];
        if escaped {
            pattern.push(ch);
            escaped = false;
            *at += 1;
            continue;
        }
        match ch {
            '\\' => {
                pattern.push(ch);
                escaped = true;
            }
            '[' => {
                in_class = true;
                pattern.push(ch);
            }
            ']' => {
                in_class = false;
                pattern.push(ch);
            }
            '/' if !in_class => {
                *at += 1;
                closed = true;
                break;
            }
            _ => pattern.push(ch),
        }
        *at += 1;
    }
    if !closed {
        return Err("when 子句里的正则没有关上".to_owned());
    }
    let mut flags = String::new();
    while *at < chars.len() && chars[*at].is_ascii_alphabetic() {
        flags.push(chars[*at]);
        *at += 1;
    }
    Ok((pattern, flags))
}

/// The one that reads the tree.
struct Parser {
    tokens: Vec<Token>,
    at: usize,
}

impl Parser {
    /// The next thing, without taking it.
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    /// One clause: or.
    fn clause(&mut self) -> Result<Clause, String> {
        let mut left = self.and()?;
        while matches!(self.peek(), Some(Token::Or)) {
            self.at += 1;
            if self.peek().is_none() {
                return Err("when 子句里的 || 后面没有条件".to_owned());
            }
            let right = self.and()?;
            left = Clause::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    /// And.
    fn and(&mut self) -> Result<Clause, String> {
        let mut left = self.unary()?;
        while matches!(self.peek(), Some(Token::And)) {
            self.at += 1;
            if self.peek().is_none() {
                return Err("when 子句里的 && 后面没有条件".to_owned());
            }
            let right = self.unary()?;
            left = Clause::And(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    /// Negation, or a condition by itself.
    fn unary(&mut self) -> Result<Clause, String> {
        if matches!(self.peek(), Some(Token::Not)) {
            self.at += 1;
            if self.peek().is_none() {
                return Err("when 子句里的 ! 后面没有条件".to_owned());
            }
            let inner = self.unary()?;
            return Ok(Clause::Not(Box::new(inner)));
        }
        self.primary()
    }

    /// A condition by itself: one in parentheses, one comparison, or one key.
    fn primary(&mut self) -> Result<Clause, String> {
        match self.peek().cloned() {
            Some(Token::Open) => {
                self.at += 1;
                let inner = self.clause()?;
                if !matches!(self.peek(), Some(Token::Close)) {
                    return Err("when 子句里的 ( 没有关上".to_owned());
                }
                self.at += 1;
                Ok(inner)
            }
            Some(Token::Word(word)) => {
                self.at += 1;
                match self.peek().cloned() {
                    Some(Token::Equal) => {
                        self.at += 1;
                        let value = self.comparison_value("==")?;
                        Ok(Clause::Equal { key: word, value })
                    }
                    Some(Token::NotEqual) => {
                        self.at += 1;
                        let value = self.comparison_value("!=")?;
                        Ok(Clause::NotEqual { key: word, value })
                    }
                    Some(Token::RegexOp) => {
                        self.at += 1;
                        let Some(Token::Regex { pattern, flags }) = self.peek().cloned() else {
                            return Err("when 子句里的 =~ 后面没有正则".to_owned());
                        };
                        self.at += 1;
                        let pattern = Pattern::new(&pattern, &flags)?;
                        Ok(Clause::Matches { key: word, pattern })
                    }
                    _ => Ok(Clause::Key(word)),
                }
            }
            Some(Token::Quoted(_)) => Err("when 子句里的引号用错了：引号只能包住值".to_owned()),
            Some(token) => Err(format!("when 子句里的 {} 前面没有条件", describe(&token))),
            None => Err("when 子句读完了，但还缺一个条件".to_owned()),
        }
    }

    /// The value after a comparison: one word, or text in quotes.
    fn comparison_value(&mut self, operator: &str) -> Result<String, String> {
        match self.peek().cloned() {
            Some(Token::Word(word)) => {
                self.at += 1;
                Ok(word)
            }
            Some(Token::Quoted(text)) => {
                self.at += 1;
                Ok(text)
            }
            _ => Err(format!("when 子句里的 {operator} 后面没有值")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> ContextKeys {
        let mut keys = ContextKeys::new();
        keys.set_bool("editorTextFocus", true);
        keys.set_bool("editorReadonly", false);
        keys.set_bool("editorHasSelection", true);
        keys.set_bool("terminalFocus", false);
        keys.set_text("resourceLangId", "rust");
        keys
    }

    #[test]
    fn a_bare_key_is_the_key_itself() {
        let clause = parse_clause("editorTextFocus").expect("the clause is read");
        assert!(clause.allows(&keys()), "the editor has the focus");
        let clause = parse_clause("editorReadonly").expect("the clause is read");
        assert!(!clause.allows(&keys()), "the editor is not read only");
    }

    #[test]
    fn a_key_that_is_not_there_is_false() {
        let clause = parse_clause("editorSomethingElse").expect("the clause is read");
        assert!(!clause.allows(&keys()), "nobody said it is true");
    }

    #[test]
    fn the_not_flips_the_condition() {
        let clause = parse_clause("!editorReadonly").expect("the clause is read");
        assert!(clause.allows(&keys()), "the editor is not read only");
        let clause = parse_clause("!editorTextFocus").expect("the clause is read");
        assert!(!clause.allows(&keys()), "the editor has the focus");
    }

    #[test]
    fn the_and_needs_both_sides() {
        let clause =
            parse_clause("editorTextFocus && !editorReadonly").expect("the clause is read");
        assert!(clause.allows(&keys()), "both sides hold");
        let clause = parse_clause("editorTextFocus && terminalFocus").expect("the clause is read");
        assert!(
            !clause.allows(&keys()),
            "the terminal does not have the focus"
        );
    }

    #[test]
    fn the_or_needs_only_one_side() {
        let clause =
            parse_clause("editorHasSelection || terminalFocus").expect("the clause is read");
        assert!(clause.allows(&keys()), "the selection is there");
        let clause = parse_clause("terminalFocus || editorTextFocus").expect("the clause is read");
        assert!(clause.allows(&keys()), "the editor has the focus");
    }

    #[test]
    fn the_parentheses_change_the_meaning() {
        // Without parentheses the and binds tighter than the or:
        // editorTextFocus && (terminalFocus || editorHasSelection).
        let clause = parse_clause("editorTextFocus && terminalFocus || editorHasSelection")
            .expect("the clause is read");
        assert!(clause.allows(&keys()), "the selection is there");
        // With parentheses it is another thing:
        // (editorTextFocus && terminalFocus) || editorHasSelection.
        let clause = parse_clause("(editorTextFocus && terminalFocus) || editorHasSelection")
            .expect("the clause is read");
        assert!(clause.allows(&keys()), "the selection is there");
        let clause =
            parse_clause("!(editorTextFocus && terminalFocus)").expect("the clause is read");
        assert!(
            clause.allows(&keys()),
            "the terminal does not have the focus"
        );
    }

    #[test]
    fn the_not_binds_tighter_than_the_and() {
        let clause = parse_clause("!terminalFocus && editorTextFocus").expect("the clause is read");
        assert!(clause.allows(&keys()), "both sides hold");
    }

    #[test]
    fn a_key_can_be_compared_with_a_value() {
        let clause = parse_clause("resourceLangId == rust").expect("the clause is read");
        assert!(clause.allows(&keys()), "the file is rust");
        let clause = parse_clause("resourceLangId == go").expect("the clause is read");
        assert!(!clause.allows(&keys()), "the file is not go");
        let clause = parse_clause("resourceLangId != go").expect("the clause is read");
        assert!(clause.allows(&keys()), "the file is not go");
        let clause = parse_clause("resourceLangId != rust").expect("the clause is read");
        assert!(!clause.allows(&keys()), "the file is rust");
    }

    #[test]
    fn a_value_can_be_written_in_quotes() {
        let clause = parse_clause("resourceLangId == \"rust\"").expect("the clause is read");
        assert!(clause.allows(&keys()), "the file is rust");
        let clause = parse_clause("resourceLangId != \"go\"").expect("the clause is read");
        assert!(clause.allows(&keys()), "the file is not go");
    }

    #[test]
    fn a_key_that_is_not_there_is_not_equal_to_anything() {
        let clause = parse_clause("resourceNothing == rust").expect("the clause is read");
        assert!(!clause.allows(&keys()), "nobody said what it is");
        let clause = parse_clause("resourceNothing != rust").expect("the clause is read");
        assert!(clause.allows(&keys()), "nobody said what it is");
    }

    #[test]
    fn a_boolean_key_can_be_compared_too() {
        let clause = parse_clause("editorTextFocus == true").expect("the clause is read");
        assert!(clause.allows(&keys()), "the editor has the focus");
        let clause = parse_clause("editorReadonly == true").expect("the clause is read");
        assert!(!clause.allows(&keys()), "the editor is not read only");
    }

    #[test]
    fn the_spaces_around_the_operators_do_not_matter() {
        let clause =
            parse_clause("  editorTextFocus   &&   !editorReadonly  ").expect("the clause is read");
        assert!(clause.allows(&keys()), "both sides hold");
    }

    #[test]
    fn an_empty_clause_asks_nothing() {
        let clause = parse_clause("").expect("the clause is read");
        assert_eq!(clause, Clause::Always);
        assert!(clause.allows(&keys()), "nothing can stop it");
        let clause = parse_clause("   ").expect("the clause is read");
        assert_eq!(clause, Clause::Always);
    }

    #[test]
    fn a_clause_that_cannot_be_read_says_which_part_is_wrong() {
        let said = parse_clause("editorTextFocus &&").expect_err("there is no second condition");
        assert!(said.contains("&&"), "got {said}");
        let said =
            parse_clause("editorTextFocus && terminalFocus ||").expect_err("it is not finished");
        assert!(said.contains("||"), "got {said}");
        let said = parse_clause("editorTextFocus !").expect_err("the ! has nothing");
        assert!(said.contains('!'), "got {said}");
        let said = parse_clause("(editorTextFocus").expect_err("the parenthesis is not closed");
        assert!(said.contains('('), "got {said}");
        let said = parse_clause("resourceLangId ==").expect_err("there is no value");
        assert!(said.contains("=="), "got {said}");
        let said = parse_clause("editorTextFocus @ terminalFocus").expect_err("the @ is nothing");
        assert!(said.contains('@'), "got {said}");
        let said = parse_clause("editorTextFocus & terminalFocus").expect_err("the & is alone");
        assert!(said.contains('&'), "got {said}");
        let said =
            parse_clause("editorTextFocus editorReadonly").expect_err("there are two conditions");
        assert!(said.contains("editorReadonly"), "got {said}");
    }

    #[test]
    fn the_keys_can_be_set_and_taken_away() {
        let mut keys = ContextKeys::new();
        assert!(!keys.contains("editorTextFocus"));
        keys.set_bool("editorTextFocus", true);
        assert!(keys.contains("editorTextFocus"));
        assert_eq!(keys.get("editorTextFocus"), Some(&ContextValue::Bool(true)));
        assert!(keys.remove("editorTextFocus").is_some());
        assert!(!keys.contains("editorTextFocus"));
        assert_eq!(keys.get("editorTextFocus"), None);
    }

    #[test]
    fn a_value_of_text_that_is_empty_is_nothing() {
        let mut keys = ContextKeys::new();
        keys.set_text("resourceLangId", "");
        assert!(keys.contains("resourceLangId"), "the key is there");
        let clause = parse_clause("resourceLangId").expect("the clause is read");
        assert!(!clause.allows(&keys), "an empty text is nothing");
    }

    #[test]
    fn a_clause_can_be_written_back_as_words() {
        let clause =
            parse_clause("editorTextFocus && !editorReadonly").expect("the clause is read");
        assert_eq!(clause.text(), "editorTextFocus && !editorReadonly");
        let clause = parse_clause("resourceLangId == rust").expect("the clause is read");
        assert_eq!(clause.text(), "resourceLangId == rust");
        let clause = parse_clause("!(a && b) || c").expect("the clause is read");
        assert_eq!(clause.text(), "!(a && b) || c");
    }

    #[test]
    fn a_key_can_be_matched_by_a_regex() {
        let clause = parse_clause(r"resourceFilename =~ /\.md$/").expect("the clause is read");
        let mut keys = ContextKeys::new();
        keys.set_text("resourceFilename", "readme.md");
        assert!(clause.allows(&keys), "the file is markdown");
        keys.set_text("resourceFilename", "main.rs");
        assert!(!clause.allows(&keys), "the file is not markdown");
    }

    #[test]
    fn a_key_that_is_not_there_does_not_match_a_regex() {
        let clause = parse_clause(r"resourceFilename =~ /md/").expect("the clause is read");
        let keys = ContextKeys::new();
        assert!(!clause.allows(&keys), "nobody said the file is there");
    }

    #[test]
    fn the_case_can_be_ignored_with_a_flag() {
        let clause = parse_clause(r"resourceFilename =~ /README.MD/i").expect("the clause is read");
        let mut keys = ContextKeys::new();
        keys.set_text("resourceFilename", "readme.md");
        assert!(clause.allows(&keys), "the case does not matter");
    }

    #[test]
    fn a_regex_that_cannot_be_read_is_named() {
        let said = parse_clause(r"resourceFilename =~ /[/").expect_err("the regex is not read");
        assert!(said.contains("正则"), "got {said}");
    }

    #[test]
    fn a_regex_that_is_not_closed_is_named() {
        let said = parse_clause("resourceFilename =~ /abc").expect_err("the regex is not closed");
        assert!(said.contains("没有关上"), "got {said}");
    }

    #[test]
    fn a_regex_without_one_behind_the_operator_is_named() {
        let said = parse_clause("resourceFilename =~ md").expect_err("there is no regex");
        assert!(said.contains("=~"), "got {said}");
    }

    #[test]
    fn the_regex_is_written_back_as_it_was() {
        let clause = parse_clause(r"resourceFilename =~ /\.md$/").expect("the clause is read");
        assert_eq!(clause.text(), r"resourceFilename =~ /\.md$/");
        let clause = parse_clause(r"resourceFilename =~ /\.md$/i").expect("the clause is read");
        assert_eq!(clause.text(), r"resourceFilename =~ /\.md$/i");
    }
}
