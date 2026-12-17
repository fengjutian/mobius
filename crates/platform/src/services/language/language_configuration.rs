//! The configuration of a language: the pairs that close themselves, the
//! rules of the indentation, and the rules of the enter key.
//!
//! The files are **the ones VS Code ships** (MIT, see
//! `vendor/vscode-language-configuration/LICENSE.txt`), taken as they are.
//! A language VS Code has no configuration for — TOML and XML among them —
//! has none here either, and the editor does what it does without one.
//!
//! The files are **inside the binary**: they are read once, when the first
//! file of that language is opened, and kept afterwards.
//!
//! The rules are **regular expressions**, the same ones VS Code writes. Some
//! of them look ahead — `(?!\s*$)` says that the text is not empty — and the
//! plain regular expressions of Rust cannot do that: the ones that need it
//! are read by `fancy-regex`, and the ones that cannot be read at all are
//! left out and said in the log of the editor.

use std::collections::HashMap;
use std::sync::OnceLock;

use fancy_regex::Regex;
use serde_json::Value;

use crate::jsonc;

/// How the indentation changes when the enter key is pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndentAction {
    /// The indentation stays as it is.
    None,
    /// The indentation grows by one step.
    Indent,
    /// The indentation grows by one step, and the line that closes the block
    /// loses one step.
    IndentOutdent,
    /// The indentation loses one step.
    Outdent,
}

/// What the enter key does when it is pressed in a language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnterAction {
    /// How the indentation changes.
    pub indent: IndentAction,
    /// The text that is written at the caret.
    pub append_text: Option<String>,
    /// How many characters are taken away from the end of the indentation.
    pub remove_text: usize,
}

impl Default for EnterAction {
    fn default() -> Self {
        EnterAction {
            indent: IndentAction::None,
            append_text: None,
            remove_text: 0,
        }
    }
}

/// One pair of brackets that closes itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoClosingPair {
    /// The text that is typed: `(`.
    pub open: String,
    /// The text that comes with it: `)`.
    pub close: String,
    /// The places where the pair does not close itself.
    ///
    /// The words are the ones VS Code uses: `string` and `comment`.
    pub not_in: Vec<String>,
}

/// The rules of the indentation of a language.
#[derive(Clone, Debug)]
pub struct IndentationRules {
    /// The line grows by one step when it matches this.
    pub increase: Option<Regex>,
    /// The line loses one step when it matches this.
    pub decrease: Option<Regex>,
    /// The next line grows by one step when the line matches this.
    pub indent_next_line: Option<Regex>,
    /// The line is not indented at all when it matches this.
    pub un_indented_line: Option<Regex>,
}

/// One rule of the enter key.
#[derive(Clone, Debug)]
pub struct OnEnterRule {
    /// The text in front of the caret, on the line the caret is on.
    pub before_text: Option<Regex>,
    /// The text behind the caret, on the line the caret is on.
    pub after_text: Option<Regex>,
    /// The line above the one the caret is on.
    pub previous_line_text: Option<Regex>,
    /// What the key does.
    pub action: EnterAction,
}

/// The comments of a language.
#[derive(Clone, Debug, Default)]
pub struct Comments {
    /// The token that starts a comment of a line: `//`.
    pub line: Option<String>,
    /// The tokens that start and end a block of comments: `/*` and `*/`.
    pub block: Option<(String, String)>,
}

/// The configuration of a language.
#[derive(Clone, Debug, Default)]
pub struct LanguageConfiguration {
    /// The brackets of the language: the pairs that open and close a block.
    pub brackets: Vec<(String, String)>,
    /// The pairs that close themselves.
    pub auto_closing_pairs: Vec<AutoClosingPair>,
    /// The pairs that go around a selection.
    pub surrounding_pairs: Vec<(String, String)>,
    /// The characters that stand in front of the caret when a pair does not
    /// close itself.
    pub auto_close_before: Option<String>,
    /// The comments of the language.
    pub comments: Comments,
    /// The rules of the indentation.
    pub indentation_rules: Option<IndentationRules>,
    /// The rules of the enter key.
    pub on_enter_rules: Vec<OnEnterRule>,
    /// The words a double click takes.
    pub word_pattern: Option<String>,
}

/// One file of configuration that comes with the editor.
struct ConfigurationFile {
    /// The languages the file is the configuration of.
    languages: &'static [&'static str],
    /// The text of the file.
    source: &'static str,
}

/// The files of configuration that come with the editor.
///
/// They are the files of the extensions of VS Code that have one: `cpp`
/// (which is the configuration of C as well), `css`, `go`, `html`,
/// `javascript`, `json`, `markdown-basics`, `python`, `rust`, `shellscript`,
/// `typescript-basics` and `yaml`.
///
/// The extensions of the languages that are only in the market are not here,
/// so neither are their configurations.
const CONFIGURATION_FILES: &[ConfigurationFile] = &[
    ConfigurationFile {
        // The configuration of C is the configuration of C++: VS Code has
        // them in one file as well.
        languages: &["c", "cpp"],
        source: include_str!("../../../../../vendor/vscode-language-configuration/cpp.json"),
    },
    ConfigurationFile {
        languages: &["css"],
        source: include_str!("../../../../../vendor/vscode-language-configuration/css.json"),
    },
    ConfigurationFile {
        languages: &["go"],
        source: include_str!("../../../../../vendor/vscode-language-configuration/go.json"),
    },
    ConfigurationFile {
        languages: &["html"],
        source: include_str!("../../../../../vendor/vscode-language-configuration/html.json"),
    },
    ConfigurationFile {
        languages: &["javascript"],
        source: include_str!("../../../../../vendor/vscode-language-configuration/javascript.json"),
    },
    ConfigurationFile {
        languages: &["json"],
        source: include_str!("../../../../../vendor/vscode-language-configuration/json.json"),
    },
    ConfigurationFile {
        languages: &["markdown"],
        source: include_str!("../../../../../vendor/vscode-language-configuration/markdown.json"),
    },
    ConfigurationFile {
        languages: &["python"],
        source: include_str!("../../../../../vendor/vscode-language-configuration/python.json"),
    },
    ConfigurationFile {
        languages: &["rust"],
        source: include_str!("../../../../../vendor/vscode-language-configuration/rust.json"),
    },
    ConfigurationFile {
        languages: &["bash"],
        source: include_str!("../../../../../vendor/vscode-language-configuration/shellscript.json"),
    },
    ConfigurationFile {
        // The configuration of TypeScript is the configuration of TSX: that
        // is how VS Code has them, one file for the two languages.
        languages: &["typescript", "typescriptreact"],
        source: include_str!("../../../../../vendor/vscode-language-configuration/typescript.json"),
    },
    ConfigurationFile {
        languages: &["yaml"],
        source: include_str!("../../../../../vendor/vscode-language-configuration/yaml.json"),
    },
];

/// The configuration of a language, when the editor has one.
///
/// The name is the name of the language as the editor knows it: `rust`,
/// `python`, `javascript`, `typescript`, `typescriptreact`, `json`, `yaml`,
/// `html`, `css`, `c`, `cpp`, `go`, `markdown`, `bash`.
///
/// A language the editor has no configuration for gets nothing, and the
/// editor does what it does without one.
pub(crate) fn configuration_of(language: &str) -> Option<&'static LanguageConfiguration> {
    the_configurations().get(language)
}

/// The configurations of the languages, read once.
fn the_configurations() -> &'static HashMap<String, LanguageConfiguration> {
    static CONFIGURATIONS: OnceLock<HashMap<String, LanguageConfiguration>> = OnceLock::new();
    CONFIGURATIONS.get_or_init(|| {
        let mut configurations: HashMap<String, LanguageConfiguration> = HashMap::new();
        for file in CONFIGURATION_FILES {
            match parse(file.source) {
                Ok(configuration) => {
                    for language in file.languages {
                        configurations.insert((*language).to_owned(), configuration.clone());
                    }
                }
                Err(reason) => {
                    tracing::warn!("the configuration of the language is not read: {reason}");
                }
            }
        }
        configurations
    })
}

/// Reads the configuration of a language out of the file of VS Code.
fn parse(text: &str) -> Result<LanguageConfiguration, String> {
    let value = jsonc::read(text)?;
    let brackets = pairs_of(value.get("brackets"));
    // A language that has no pairs of its own uses its brackets: this is
    // what VS Code does.
    let auto_closing_pairs = match value.get("autoClosingPairs") {
        Some(_) => auto_closing_pairs_of(value.get("autoClosingPairs")),
        None => brackets
            .iter()
            .map(|(open, close)| AutoClosingPair {
                open: open.clone(),
                close: close.clone(),
                not_in: Vec::new(),
            })
            .collect(),
    };
    // The pairs that go around a selection are the pairs that close
    // themselves, when the language says nothing about it.
    let surrounding_pairs = match value.get("surroundingPairs") {
        Some(_) => pairs_of(value.get("surroundingPairs")),
        None => auto_closing_pairs
            .iter()
            .map(|pair| (pair.open.clone(), pair.close.clone()))
            .collect(),
    };
    Ok(LanguageConfiguration {
        brackets,
        auto_closing_pairs,
        surrounding_pairs,
        auto_close_before: value
            .get("autoCloseBefore")
            .and_then(Value::as_str)
            .map(str::to_owned),
        comments: comments_of(value.get("comments")),
        indentation_rules: indentation_rules_of(value.get("indentationRules")),
        on_enter_rules: on_enter_rules_of(value.get("onEnterRules")),
        word_pattern: pattern_text_of(value.get("wordPattern")),
    })
}

/// The comments of a language, as the file writes them.
fn comments_of(value: Option<&Value>) -> Comments {
    let Some(object) = value.and_then(Value::as_object) else {
        return Comments::default();
    };
    let line = object
        .get("lineComment")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let block = object
        .get("blockComment")
        .and_then(Value::as_array)
        .and_then(|items| {
            let start = items.first().and_then(Value::as_str)?;
            let end = items.get(1).and_then(Value::as_str)?;
            Some((start.to_owned(), end.to_owned()))
        });
    Comments { line, block }
}

/// The pairs of brackets, as the file writes them: `[["{", "}"], ...]`.
fn pairs_of(value: Option<&Value>) -> Vec<(String, String)> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let Value::Array(pair) = item else {
                return None;
            };
            let open = pair.first().and_then(Value::as_str)?;
            let close = pair.get(1).and_then(Value::as_str)?;
            Some((open.to_owned(), close.to_owned()))
        })
        .collect()
}

/// The pairs that close themselves.
///
/// They are written in two ways: as a pair of texts, and as a thing with the
/// texts in it and the places where it does not close itself.
fn auto_closing_pairs_of(value: Option<&Value>) -> Vec<AutoClosingPair> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| match item {
            Value::Array(pair) => {
                let open = pair.first().and_then(Value::as_str)?;
                let close = pair.get(1).and_then(Value::as_str)?;
                Some(AutoClosingPair {
                    open: open.to_owned(),
                    close: close.to_owned(),
                    not_in: Vec::new(),
                })
            }
            Value::Object(object) => {
                let open = object.get("open").and_then(Value::as_str)?;
                let close = object.get("close").and_then(Value::as_str)?;
                let not_in = object
                    .get("notIn")
                    .and_then(Value::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                Some(AutoClosingPair {
                    open: open.to_owned(),
                    close: close.to_owned(),
                    not_in,
                })
            }
            _ => None,
        })
        .collect()
}

/// The rules of the indentation.
fn indentation_rules_of(value: Option<&Value>) -> Option<IndentationRules> {
    let object = value?.as_object()?;
    Some(IndentationRules {
        increase: pattern_of(object.get("increaseIndentPattern")),
        decrease: pattern_of(object.get("decreaseIndentPattern")),
        indent_next_line: pattern_of(object.get("indentNextLinePattern")),
        un_indented_line: pattern_of(object.get("unIndentedLinePattern")),
    })
}

/// The rules of the enter key.
fn on_enter_rules_of(value: Option<&Value>) -> Vec<OnEnterRule> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let object = item.as_object()?;
            let action = object.get("action")?.as_object()?;
            // A rule whose pattern cannot be read is left out: a rule that
            // matches less than it should would do the wrong thing.
            let before_text = read_pattern(object.get("beforeText"))?;
            let after_text = read_pattern(object.get("afterText"))?;
            let previous_line_text = read_pattern(object.get("previousLineText"))?;
            Some(OnEnterRule {
                before_text,
                after_text,
                previous_line_text,
                action: EnterAction {
                    indent: indent_action_of(action.get("indent")),
                    append_text: action
                        .get("appendText")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    remove_text: action
                        .get("removeText")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize,
                },
            })
        })
        .collect()
}

/// How the indentation changes, as the file writes it.
fn indent_action_of(value: Option<&Value>) -> IndentAction {
    match value.and_then(Value::as_str) {
        Some("indent") => IndentAction::Indent,
        Some("indentOutdent") => IndentAction::IndentOutdent,
        Some("outdent") => IndentAction::Outdent,
        _ => IndentAction::None,
    }
}

/// The text of a pattern.
///
/// A pattern is either the pattern itself, or a thing with the pattern in
/// it. VS Code writes it in both ways.
fn pattern_text_of(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Object(object) => object
            .get("pattern")
            .and_then(Value::as_str)
            .map(str::to_owned),
        _ => None,
    }
}

/// A pattern that is read, when it can be read.
fn pattern_of(value: Option<&Value>) -> Option<Regex> {
    read_pattern(value).and_then(|pattern| pattern)
}

/// A pattern of a rule.
///
/// It is nothing when the rule does not have it: a rule without a pattern is
/// about every text. It is nothing when the pattern cannot be read — but then
/// the rule is left out, because a rule that matches less than it should does
/// the wrong thing.
fn read_pattern(value: Option<&Value>) -> Option<Option<Regex>> {
    let Some(value) = value else {
        // The rule does not have this pattern: it says nothing about it.
        return Some(None);
    };
    let Some(text) = pattern_text_of(Some(value)) else {
        // The pattern is there, but it is not a pattern.
        return None;
    };
    match Regex::new(&text) {
        Ok(pattern) => Some(Some(pattern)),
        Err(error) => {
            tracing::warn!("the rule of the language is not read: the pattern is not one: {error}");
            None
        }
    }
}

impl LanguageConfiguration {
    /// The characters that stand in front of the caret when a pair does not
    /// close itself.
    ///
    /// A language that says nothing gets the characters VS Code uses: the
    /// ones that cannot start an expression. A quote has fewer of them than
    /// a bracket: a quote may follow a bracket.
    pub fn the_auto_close_before(&self, for_quotes: bool) -> &str {
        if let Some(text) = &self.auto_close_before {
            return text;
        }
        if for_quotes {
            ";:.,=}])> \n\t"
        } else {
            "\"'`;:.,=}])> \n\t"
        }
    }

    /// The quotes of the language that do not close themselves inside a
    /// string.
    ///
    /// They are the ones the language says so: a quote that closes itself
    /// inside a string would open a second string.
    pub fn the_quotes_inside_a_string(&self) -> Vec<&str> {
        self.auto_closing_pairs
            .iter()
            .filter(|pair| pair.not_in.iter().any(|place| place == "string"))
            .map(|pair| pair.open.as_str())
            .collect()
    }

    /// What the enter key does, when it is pressed in this language.
    ///
    /// The text is the text of the line the caret is on: `before` is the text
    /// in front of the caret, `after` is the text behind it, `previous` is
    /// the line above, and `line` is the whole line the caret is on.
    ///
    /// The rules of the file come first. Then come the brackets: a line that
    /// opens a block and a line that closes it. Then come the rules of the
    /// indentation.
    pub fn the_enter_action(
        &self,
        before: &str,
        after: &str,
        previous: &str,
        line: &str,
    ) -> Option<EnterAction> {
        // (1) The rules of the file.
        for rule in &self.on_enter_rules {
            if rule.matches(before, after, previous) {
                return Some(rule.action.clone());
            }
        }
        // (2) A line that opens a block, and a line that closes it.
        if !before.is_empty() && !after.is_empty() {
            for (open, close) in &self.brackets {
                if ends_with_a_bracket(before, open) && starts_with_a_bracket(after, close) {
                    return Some(EnterAction {
                        indent: IndentAction::IndentOutdent,
                        ..EnterAction::default()
                    });
                }
            }
        }
        // (3) A line that opens a block.
        for (open, _) in &self.brackets {
            if ends_with_a_bracket(before, open) {
                return Some(EnterAction {
                    indent: IndentAction::Indent,
                    ..EnterAction::default()
                });
            }
        }
        // (4) The rules of the indentation.
        if let Some(rules) = &self.indentation_rules {
            if rules
                .increase
                .as_ref()
                .is_some_and(|rule| rule.is_match(line).unwrap_or(false))
                || rules
                    .indent_next_line
                    .as_ref()
                    .is_some_and(|rule| rule.is_match(line).unwrap_or(false))
            {
                return Some(EnterAction {
                    indent: IndentAction::Indent,
                    ..EnterAction::default()
                });
            }
            if rules
                .decrease
                .as_ref()
                .is_some_and(|rule| rule.is_match(line).unwrap_or(false))
            {
                return Some(EnterAction {
                    indent: IndentAction::Outdent,
                    ..EnterAction::default()
                });
            }
            if rules
                .un_indented_line
                .as_ref()
                .is_some_and(|rule| rule.is_match(line).unwrap_or(false))
            {
                return Some(EnterAction {
                    indent: IndentAction::None,
                    ..EnterAction::default()
                });
            }
        }
        None
    }
}

impl OnEnterRule {
    /// Whether the rule is about that text.
    ///
    /// The rule is about the text when every pattern of it matches. A rule
    /// without a pattern is about every text.
    fn matches(&self, before: &str, after: &str, previous: &str) -> bool {
        let matches = |pattern: &Option<Regex>, text: &str| {
            pattern
                .as_ref()
                .is_none_or(|pattern| pattern.is_match(text).unwrap_or(false))
        };
        matches(&self.before_text, before)
            && matches(&self.after_text, after)
            && matches(&self.previous_line_text, previous)
    }
}

/// Whether the text ends with that bracket.
///
/// The bracket is a word of its own: a letter in front of it means it is
/// part of a word, and a word is not a bracket.
fn ends_with_a_bracket(text: &str, bracket: &str) -> bool {
    let text = text.trim_end();
    let Some(before) = text.strip_suffix(bracket) else {
        return false;
    };
    !before.chars().next_back().is_some_and(|character| {
        character.is_alphanumeric() || character == '_'
    })
}

/// Whether the text starts with that bracket.
fn starts_with_a_bracket(text: &str, bracket: &str) -> bool {
    let text = text.trim_start();
    let Some(after) = text.strip_prefix(bracket) else {
        return false;
    };
    !after.chars().next().is_some_and(|character| {
        character.is_alphanumeric() || character == '_'
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_configurations_of_the_languages_are_read() {
        // The languages VS Code has a configuration for have one here.
        for language in [
            "rust",
            "python",
            "javascript",
            "typescript",
            "typescriptreact",
            "json",
            "yaml",
            "html",
            "css",
            "c",
            "cpp",
            "go",
            "markdown",
            "bash",
        ] {
            assert!(
                configuration_of(language).is_some(),
                "{language} has a configuration"
            );
        }
        // The languages VS Code has none for have none here either.
        assert!(configuration_of("toml").is_none(), "toml");
        assert!(configuration_of("xml").is_none(), "xml");
    }

    #[test]
    fn the_pairs_of_the_language_are_read() {
        let configuration = configuration_of("rust").expect("rust has a configuration");
        assert!(
            configuration
                .brackets
                .iter()
                .any(|(open, close)| open == "{" && close == "}"),
            "the brackets of rust are read"
        );
        assert!(
            configuration
                .auto_closing_pairs
                .iter()
                .any(|pair| pair.open == "(" && pair.close == ")"),
            "the pairs that close themselves are read"
        );
    }

    #[test]
    fn the_places_where_a_pair_does_not_close_itself_are_read() {
        let configuration = configuration_of("rust").expect("rust has a configuration");
        let quote = configuration
            .auto_closing_pairs
            .iter()
            .find(|pair| pair.open == "\"")
            .expect("the quote is a pair");
        assert_eq!(quote.not_in, vec!["string".to_owned()]);
    }

    #[test]
    fn the_rules_of_the_enter_key_are_read() {
        let configuration = configuration_of("rust").expect("rust has a configuration");
        assert!(
            !configuration.on_enter_rules.is_empty(),
            "rust has rules for the enter key"
        );
        let rule = &configuration.on_enter_rules[0];
        assert!(rule.before_text.is_some(), "the rule says what it is about");
        assert_eq!(
            rule.action.append_text.as_deref(),
            Some("// "),
            "the rule writes the comment of the next line"
        );
    }

    #[test]
    fn the_rules_of_the_indentation_are_read() {
        let configuration = configuration_of("rust").expect("rust has a configuration");
        let rules = configuration
            .indentation_rules
            .as_ref()
            .expect("rust has rules of the indentation");
        assert!(rules.increase.is_some(), "the line grows");
        assert!(rules.decrease.is_some(), "the line shrinks");
    }

    #[test]
    fn the_enter_key_grows_the_line_that_opens_a_block() {
        let configuration = configuration_of("rust").expect("rust has a configuration");
        let action = configuration
            .the_enter_action("fn main() {", "", "use something;", "fn main() {")
            .expect("the key does something");
        assert_eq!(action.indent, IndentAction::Indent);
    }

    #[test]
    fn the_enter_key_shrinks_the_line_that_closes_a_block() {
        let configuration = configuration_of("rust").expect("rust has a configuration");
        let action = configuration
            .the_enter_action("}", "", "    let x = 1;", "}")
            .expect("the key does something");
        assert_eq!(action.indent, IndentAction::Outdent);
    }

    #[test]
    fn the_enter_key_writes_the_comment_of_the_next_line() {
        let configuration = configuration_of("rust").expect("rust has a configuration");
        // The rule asks that there be something behind the caret: at the end
        // of the line there is nothing, and the rule says nothing.
        let action = configuration
            .the_enter_action("// hello", "world", "use something;", "// hello")
            .expect("the key does something");
        assert_eq!(action.append_text.as_deref(), Some("// "));
    }

    #[test]
    fn the_enter_key_says_nothing_at_the_end_of_a_comment() {
        let configuration = configuration_of("rust").expect("rust has a configuration");
        let action = configuration.the_enter_action("// hello", "", "use something;", "// hello");
        assert_eq!(action, None);
    }

    #[test]
    fn the_enter_key_of_python_grows_the_line_after_a_colon() {
        let configuration = configuration_of("python").expect("python has a configuration");
        let action = configuration
            .the_enter_action("def name():", "", "", "def name():")
            .expect("the key does something");
        assert_eq!(action.indent, IndentAction::Indent);
    }

    #[test]
    fn a_word_that_is_not_a_bracket_is_not_a_bracket() {
        let configuration = configuration_of("rust").expect("rust has a configuration");
        // The word ends in a letter, so the bracket in it is part of the word.
        let action = configuration.the_enter_action("let begin", "", "", "let begin");
        assert_eq!(action, None);
    }
}
