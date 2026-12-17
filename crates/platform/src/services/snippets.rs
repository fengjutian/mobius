//! The snippets that come with the editor.
//!
//! A **snippet** is a text with places in it that the person fills in: the
//! snippet of JavaScript that goes by `for` is a `for` loop with three places
//! in it, and the tab key walks through them afterwards.
//!
//! The files of the snippets are **the ones VS Code ships**, taken as they
//! are (MIT, see `vendor/vscode-snippets/LICENSE.txt`). A person who knows
//! the snippets of that editor finds the same ones here, with the same
//! prefixes and the same words.
//!
//! The files are **inside the binary**: they are read once, when the first
//! file of that language is opened, and kept afterwards. A file of snippets
//! that is not JSON is said in the log of the editor and left out; the rest
//! of the snippets still work.
//!
//! The languages are the ones VS Code names them by: `javascript`,
//! `typescript`, `c`, `cpp`, `html`, `markdown`. The snippets of TypeScript
//! are the snippets of TSX as well, the way VS Code has them: one file, two
//! languages.
//!
//! A snippet may be a **template of a whole file**: the file says so, and then
//! it is in the list of the command that inserts a snippet. It may have a
//! prefix as well, and then the word brings it out as well: the class of
//! JavaScript is both.

use std::collections::HashMap;
use std::sync::OnceLock;

use mobius_lsp::protocol::CompletionItem;

/// One file of snippets that comes with the editor.
struct SnippetFile {
    /// The languages the snippets of the file are for.
    languages: &'static [&'static str],
    /// The text of the file.
    source: &'static str,
}

/// The files of snippets that come with the editor.
///
/// They are the files of the extensions of VS Code that have snippets of
/// their own: `cpp`, `html`, `javascript`, `markdown-basics` and
/// `typescript-basics`. The extensions of the languages that are only in the
/// market — Rust and Python among them — are not here, so neither are their
/// snippets.
const SNIPPET_FILES: &[SnippetFile] = &[
    SnippetFile {
        languages: &["c"],
        source: include_str!("../../../../vendor/vscode-snippets/c.code-snippets"),
    },
    SnippetFile {
        languages: &["cpp"],
        source: include_str!("../../../../vendor/vscode-snippets/cpp.code-snippets"),
    },
    SnippetFile {
        languages: &["html"],
        source: include_str!("../../../../vendor/vscode-snippets/html.code-snippets"),
    },
    SnippetFile {
        languages: &["javascript"],
        source: include_str!("../../../../vendor/vscode-snippets/javascript.code-snippets"),
    },
    SnippetFile {
        languages: &["markdown"],
        source: include_str!("../../../../vendor/vscode-snippets/markdown.code-snippets"),
    },
    SnippetFile {
        // The snippets of TypeScript are the snippets of TSX as well: that is
        // how VS Code has them, one file for the two languages.
        languages: &["typescript", "typescriptreact"],
        source: include_str!("../../../../vendor/vscode-snippets/typescript.code-snippets"),
    },
];

/// One snippet, as it is written in a file of snippets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Snippet {
    /// The name the person reads: `For Loop`.
    pub name: String,
    /// The words that bring the snippet out: `for`.
    pub prefixes: Vec<String>,
    /// The text of the snippet.
    ///
    /// It is nothing when the file does not say what the text is: a snippet
    /// without a text is not one.
    pub body: Option<String>,
    /// What the snippet is for, when the file says.
    pub description: Option<String>,
    /// Whether the snippet is a template of a whole file.
    ///
    /// The file says so. A template may have a prefix as well, and then it is
    /// both: the word brings it out, and it is a template of a whole file.
    pub is_file_template: bool,
}

/// Reads the snippets of a file of snippets.
///
/// The file is a table of **name → snippet**, the shape VS Code uses. A
/// snippet says the words that bring it out (`prefix`), the text of it
/// (`body`), and what it is for (`description`).
///
/// What is wrong with the file is said: a file that is not JSON, a file that
/// is not a table, a thing in the table that is not a snippet.
pub(crate) fn parse(text: &str) -> Result<Vec<Snippet>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| format!("片段不是 JSON：{error}"))?;
    let Some(table) = value.as_object() else {
        return Err("片段不是一个表".to_owned());
    };
    let mut snippets = Vec::new();
    for (name, entry) in table {
        let Some(entry) = entry.as_object() else {
            return Err(format!("片段 {name} 不是一个东西"));
        };
        let prefixes = prefixes_of(entry.get("prefix"));
        // The file says whether the snippet is a template of a whole file.
        // A template may have a prefix as well, and then the word brings it
        // out as well: that is how the class of JavaScript is both.
        let is_file_template = entry
            .get("isFileTemplate")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        snippets.push(Snippet {
            name: name.clone(),
            prefixes,
            body: body_of(entry.get("body")),
            description: entry
                .get("description")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            is_file_template,
        });
    }
    Ok(snippets)
}

/// The words that bring a snippet out.
///
/// The words are either one word or a list of them.
fn prefixes_of(value: Option<&serde_json::Value>) -> Vec<String> {
    match value {
        Some(serde_json::Value::String(prefix)) => {
            let prefix = prefix.trim();
            if prefix.is_empty() {
                Vec::new()
            } else {
                vec![prefix.to_owned()]
            }
        }
        Some(serde_json::Value::Array(prefixes)) => prefixes
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|prefix| !prefix.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// The text of a snippet.
///
/// The text is either one text or a list of lines: a snippet of more than
/// one line is written as a list, and the lines are put back together.
fn body_of(value: Option<&serde_json::Value>) -> Option<String> {
    match value {
        Some(serde_json::Value::String(body)) => Some(body.clone()),
        Some(serde_json::Value::Array(lines)) => {
            let lines: Vec<String> = lines
                .iter()
                .map(|line| match line {
                    serde_json::Value::String(line) => line.clone(),
                    other => other.to_string(),
                })
                .collect();
            Some(lines.join("\n"))
        }
        _ => None,
    }
}

/// The snippets that come with the editor, for a language.
///
/// The name of the language is the one the editor knows a language by:
/// `javascript`, `typescript`, `typescriptreact`, `c`, `cpp`, `html`,
/// `markdown`. A language that has no snippets gets nothing.
pub(crate) fn snippets_of(language: &str) -> &'static [Snippet] {
    let parsed = the_parsed_snippets();
    parsed.get(language).map(Vec::as_slice).unwrap_or(&[])
}

/// The files of snippets, read once.
///
/// The reading happens the first time a snippet is wanted: the files are
/// inside the binary, and reading them is the work of a moment.
fn the_parsed_snippets() -> &'static HashMap<String, Vec<Snippet>> {
    static PARSED: OnceLock<HashMap<String, Vec<Snippet>>> = OnceLock::new();
    PARSED.get_or_init(|| {
        let mut parsed: HashMap<String, Vec<Snippet>> = HashMap::new();
        for file in SNIPPET_FILES {
            let snippets = match parse(file.source) {
                Ok(snippets) => snippets,
                Err(reason) => {
                    tracing::warn!("the snippets that come with the editor are not read: {reason}");
                    continue;
                }
            };
            for language in file.languages {
                parsed
                    .entry((*language).to_owned())
                    .or_default()
                    .extend(snippets.clone());
            }
        }
        parsed
    })
}

/// The items of a completion list that the snippets of a language make.
///
/// A snippet is a text with places in it that the person fills in, and the
/// list says so: the item is a **snippet** (`insert_text_format` is two), the
/// text that goes in is the body of the snippet, and the words that bring it
/// out are what the list is filtered by.
///
/// A snippet without a prefix is not one of these: no word brings it out, so
/// it never comes out of a list of completions. The HTML document is one of
/// them — it is a template of a whole file.
pub(crate) fn items_of(language: &str) -> Vec<CompletionItem> {
    snippets_of(language)
        .iter()
        .flat_map(|snippet| {
            let body = snippet.body.clone().unwrap_or_default();
            snippet.prefixes.iter().map(move |prefix| CompletionItem {
                label: prefix.clone(),
                detail: Some(snippet.name.clone()),
                documentation: snippet.description.clone().map(serde_json::Value::String),
                kind: Some(15),
                insert_text: Some(body.clone()),
                insert_text_format: Some(2),
                text_edit: None,
                sort_text: None,
                filter_text: Some(prefix.clone()),
                commit_characters: None,
                preselect: None,
                additional_text_edits: None,
            })
        })
        .collect()
}

/// The templates of a whole file that a language has.
///
/// A template is a text that is the beginning of a **whole file**: the file
/// says so, and the HTML document is one of them. A template may have a
/// prefix as well, and then it is in the list of the completions too: the
/// class of JavaScript is both.
pub(crate) fn templates_of(language: &str) -> Vec<CompletionItem> {
    snippets_of(language)
        .iter()
        .filter(|snippet| snippet.is_file_template)
        .map(|snippet| CompletionItem {
            label: snippet.name.clone(),
            detail: Some("文件模板".to_owned()),
            documentation: snippet.description.clone().map(serde_json::Value::String),
            kind: Some(15),
            insert_text: Some(snippet.body.clone().unwrap_or_default()),
            insert_text_format: Some(2),
            text_edit: None,
            sort_text: None,
            filter_text: Some(snippet.name.clone()),
            commit_characters: None,
            preselect: None,
            additional_text_edits: None,
        })
        .collect()
}

/// The snippet whose prefix is that text, when there is one.
///
/// The text is the text in front of the caret, and the prefix has to be at
/// the end of it and at the edge of a word: the word `for` is the prefix of
/// the snippet of the `for` loop, but `before` is not.
///
/// The longest prefix wins: the prefix of `async function` is longer than the
/// one of `function`, and it is the one that was typed.
pub(crate) fn the_snippet_of<'a>(
    text: &str,
    snippets: &'a [Snippet],
) -> Option<(&'a Snippet, &'a str)> {
    // The snippet that is found, and the word that brought it out.
    let mut found: Option<(&'a Snippet, &'a str)> = None;
    for snippet in snippets {
        for prefix in &snippet.prefixes {
            if !text.ends_with(prefix) {
                continue;
            }
            let before = &text[..text.len() - prefix.len()];
            // The prefix has to be a word of its own: what stands before it
            // cannot be a letter or a digit.
            if before
                .chars()
                .next_back()
                .is_some_and(|character| character.is_alphanumeric() || character == '_')
            {
                continue;
            }
            if found.is_none_or(|(_, word)| prefix.len() > word.len()) {
                found = Some((snippet, prefix.as_str()));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file of the snippets of JavaScript, as VS Code writes it.
    const A_FILE: &str = r#"{
        "For Loop": {
            "prefix": "for",
            "body": ["for (let ${1:index} = 0; ${1:index} < ${2:array}.length; ${1:index}++) {", "\t$0", "}"],
            "description": "For Loop"
        },
        "Many Prefixes": {
            "prefix": ["one", "two"],
            "body": "text"
        },
        "A Template": {
            "isFileTemplate": true,
            "body": "<!DOCTYPE html>"
        },
        "Both": {
            "isFileTemplate": true,
            "prefix": "both",
            "body": "text"
        }
    }"#;

    #[test]
    fn the_words_that_bring_a_snippet_out_are_read() {
        let snippets = parse(A_FILE).expect("the file is read");
        let for_loop = snippets
            .iter()
            .find(|snippet| snippet.name == "For Loop")
            .expect("the snippet is there");
        assert_eq!(for_loop.prefixes, vec!["for".to_owned()]);
        assert_eq!(for_loop.description.as_deref(), Some("For Loop"));
        assert!(for_loop.body.as_deref().expect("the body is there").contains("for (let"));
    }

    #[test]
    fn a_snippet_may_have_more_than_one_word_that_brings_it_out() {
        let snippets = parse(A_FILE).expect("the file is read");
        let many = snippets
            .iter()
            .find(|snippet| snippet.name == "Many Prefixes")
            .expect("the snippet is there");
        assert_eq!(many.prefixes, vec!["one".to_owned(), "two".to_owned()]);
    }

    #[test]
    fn a_snippet_the_file_calls_a_template_is_one() {
        let snippets = parse(A_FILE).expect("the file is read");
        let template = snippets
            .iter()
            .find(|snippet| snippet.name == "A Template")
            .expect("the snippet is there");
        assert!(template.is_file_template);
        assert!(template.prefixes.is_empty());
        // A snippet the file does not call a template is not one.
        let for_loop = snippets
            .iter()
            .find(|snippet| snippet.name == "For Loop")
            .expect("the snippet is there");
        assert!(!for_loop.is_file_template);
    }

    #[test]
    fn a_snippet_may_be_a_template_and_have_a_word_at_the_same_time() {
        // The class of JavaScript is both: the word brings it out, and it is
        // the beginning of a whole file.
        let snippets = parse(A_FILE).expect("the file is read");
        let both = snippets
            .iter()
            .find(|snippet| snippet.name == "Both")
            .expect("the snippet is there");
        assert!(both.is_file_template);
        assert_eq!(both.prefixes, vec!["both".to_owned()]);
    }

    #[test]
    fn a_file_that_is_not_json_is_refused() {
        let reason = parse("not json at all").expect_err("the file is refused");
        assert!(reason.contains("JSON"), "got {reason}");
    }

    #[test]
    fn a_file_that_is_not_a_table_is_refused() {
        let reason = parse("[1, 2, 3]").expect_err("the file is refused");
        assert!(reason.contains("表"), "got {reason}");
    }

    #[test]
    fn the_snippets_that_come_with_the_editor_are_there() {
        // The snippets of the languages VS Code has them for are here.
        assert!(!items_of("javascript").is_empty(), "javascript");
        assert!(!items_of("typescript").is_empty(), "typescript");
        assert!(!items_of("typescriptreact").is_empty(), "tsx");
        assert!(!items_of("c").is_empty(), "c");
        assert!(!items_of("cpp").is_empty(), "cpp");
        assert!(!items_of("markdown").is_empty(), "markdown");
        // The HTML file of VS Code holds one template and no snippet.
        assert!(items_of("html").is_empty(), "html has no prefix");
        assert_eq!(templates_of("html").len(), 1, "the html document");
        // A language that has no snippets gets nothing.
        assert!(items_of("rust").is_empty(), "rust");
    }

    #[test]
    fn a_snippet_that_is_a_template_too_is_in_both_the_lists() {
        // The class of JavaScript is a template of a whole file, and it has
        // the word "class" as well: the word brings it out, and it is a
        // template. This is how VS Code has it.
        assert!(
            items_of("javascript")
                .iter()
                .any(|item| item.label == "class"),
            "the word of the class brings it out"
        );
        assert!(
            templates_of("javascript")
                .iter()
                .any(|item| item.label == "Class Definition"),
            "the class is a template of a whole file as well"
        );
    }

    #[test]
    fn an_item_of_a_snippet_is_a_snippet() {
        let items = items_of("javascript");
        let item = items
            .iter()
            .find(|item| item.label == "for")
            .expect("the item of the for loop is there");
        assert_eq!(item.insert_text_format, Some(2));
        assert_eq!(item.kind, Some(15));
        assert_eq!(item.detail.as_deref(), Some("For Loop"));
        assert!(
            item.insert_text
                .as_deref()
                .expect("the text is there")
                .contains("${1:"),
            "the text of the snippet has places in it"
        );
    }

    #[test]
    fn the_prefix_that_was_typed_is_the_snippet_that_is_found() {
        let snippets = parse(A_FILE).expect("the file is read");
        let (found, prefix) = the_snippet_of("for", &snippets).expect("the snippet is found");
        assert_eq!(found.name, "For Loop");
        assert_eq!(prefix, "for");
    }

    #[test]
    fn a_word_that_only_ends_in_a_prefix_is_not_the_snippet() {
        let snippets = parse(A_FILE).expect("the file is read");
        assert!(
            the_snippet_of("before", &snippets).is_none(),
            "the word before is not the for loop"
        );
    }

    #[test]
    fn the_longest_prefix_that_was_typed_wins() {
        let snippets = parse(
            r#"{
                "Short": { "prefix": "function", "body": "short" },
                "Long": { "prefix": "async function", "body": "long" }
            }"#,
        )
        .expect("the file is read");
        let (found, prefix) = the_snippet_of("async function", &snippets)
            .expect("the snippet is found");
        assert_eq!(found.name, "Long");
        assert_eq!(prefix, "async function");
    }
}
