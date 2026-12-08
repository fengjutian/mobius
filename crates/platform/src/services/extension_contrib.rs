//! What the extensions add to the editor.
//!
//! An extension can add a theme, a language, a file of snippets and a
//! grammar. This module reads those out of the extensions that are on, and
//! says what could not be read: a contribution that cannot be used is said
//! out loud, not dropped in silence.
//!
//! The paths in a manifest are **relative to the folder of the extension**.
//! The extension cannot point at a file outside of it: a manifest that says
//! `../../etc/passwd` is refused, because the file an extension brings is
//! the one that is in its own folder.
//!
//! Two of the four are **not** what they look like:
//!
//! * A **language** an extension adds may be a language the editor was not
//!   built with. Such a language comes with a grammar of its own: a Wasm
//!   module in the folder of the extension, which the editor reads the first
//!   time the language is used. The name of it has to be its own — the
//!   languages the editor was built with are not taken away by an extension.
//! * A **grammar** an extension adds is not a grammar either: it is a file of
//!   tree-sitter **queries**. The captures in it are added to the ones of the
//!   language, so an extension colours more of the language without taking
//!   the colour of what is already there away.

use std::path::{Path, PathBuf};

use codeweaver_extensions::Installed;
use codeweaver_lsp::protocol::CompletionItem;
use codeweaver_syntax::Language;

use crate::theme::{self, Kind};

/// The themes the extensions add.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeOf {
    /// The id the settings file uses to name this theme.
    pub id: String,
    /// The name the person reads.
    pub label: String,
    /// The theme itself.
    pub theme: theme::Theme,
}

/// A language an extension adds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageOf {
    /// The language the files are in, as the extension writes it.
    pub id: String,
    /// The name the person reads.
    ///
    /// Without a name in the manifest it is the id.
    pub label: String,
    /// The language the editor knows, when it knows it.
    ///
    /// An extension may say which files are in a language the editor was
    /// built with. A language the editor does not know has none here: it is
    /// a language of its own.
    pub language: Option<Language>,
    /// The extensions of the files, with the dot.
    pub extensions: Vec<String>,
    /// The token that starts a comment of a line, if the language has one.
    pub line_comment: Option<String>,
    /// The tokens that start and end a block of comments, if it has them.
    pub block_comment: Option<(String, String)>,
    /// The queries that say what to highlight.
    ///
    /// They are read out of the files the extension named. They are the
    /// queries of the language **itself** — not the ones that are added to a
    /// language of the editor.
    pub queries: Vec<String>,
    /// The file of the grammar of the language.
    ///
    /// It is a Wasm module, and it is **not** read here: reading it is
    /// slow, so the editor reads it the first time the language is used.
    pub grammar: Option<PathBuf>,
    /// The extension that added it.
    pub extension: String,
}

/// A language server an extension brings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageServerOf {
    /// The id of the server: `publisher.name.something`.
    pub id: String,
    /// The name the person reads.
    pub label: String,
    /// The languages the server is for.
    ///
    /// They are the names the languages are known by: `rust`, or the name an
    /// extension gives the language it brings.
    pub languages: Vec<String>,
    /// The program that is the server.
    ///
    /// It is in the folder of the extension: the editor does not run a
    /// program of the machine because an extension said so.
    pub program: PathBuf,
    /// The arguments the server is started with.
    pub args: Vec<String>,
    /// The environment the server is started with.
    ///
    /// These are the variables the extension declared, and only them: the
    /// environment of the editor is not handed over as a whole.
    pub env: Vec<(String, String)>,
    /// The extension that brought it.
    pub extension: String,
}

/// One snippet an extension adds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetOf {
    /// The language the snippet is for.
    pub language: String,
    /// The name the person reads.
    pub name: String,
    /// The words that bring the snippet out.
    pub prefixes: Vec<String>,
    /// The text of the snippet.
    pub body: String,
    /// What the snippet is for, when the file says.
    pub description: Option<String>,
    /// The extension that added it.
    pub extension: String,
}

/// A grammar an extension adds: the queries that colour a language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrammarOf {
    /// The language the queries are for.
    pub language: String,
    /// The file the queries are in.
    pub path: PathBuf,
    /// The queries themselves.
    pub source: String,
    /// The extension that added it.
    pub extension: String,
}

/// Everything the extensions add.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contributions {
    /// The themes.
    pub themes: Vec<ThemeOf>,
    /// The languages.
    pub languages: Vec<LanguageOf>,
    /// The snippets.
    pub snippets: Vec<SnippetOf>,
    /// The grammars.
    pub grammars: Vec<GrammarOf>,
    /// The language servers.
    pub servers: Vec<LanguageServerOf>,
    /// What could not be read, one line per mistake.
    pub refusals: Vec<String>,
}

impl Contributions {
    /// Reads what the extensions that are on add.
    ///
    /// An extension that is off adds nothing: it is not in the list of the
    /// extensions, so there is nothing to read.
    pub fn of(extensions: &[Installed]) -> Contributions {
        let mut contributions = Contributions::default();
        for installed in extensions {
            if !installed.enabled {
                continue;
            }
            let id = installed.manifest.id();
            let folder = installed.folder.clone();
            for theme in &installed.manifest.themes {
                match read_theme(&id, theme, &folder) {
                    Ok(theme) => contributions.themes.push(theme),
                    Err(reason) => contributions.refusals.push(reason),
                }
            }
            for language in &installed.manifest.languages {
                match read_language(&id, language, &folder) {
                    Ok(language) => contributions.languages.push(language),
                    Err(reason) => contributions.refusals.push(reason),
                }
            }
            for snippet in &installed.manifest.snippets {
                let Some(path) = inside_the_folder(&folder, &snippet.path) else {
                    contributions.refusals.push(format!(
                        "扩展 {id} 的片段 {} 不在扩展的文件夹里",
                        snippet.path
                    ));
                    continue;
                };
                match read_snippets(&id, &snippet.language, &path) {
                    Ok(snippets) => contributions.snippets.extend(snippets),
                    Err(reason) => contributions.refusals.push(reason),
                }
            }
            for grammar in &installed.manifest.grammars {
                let Some(path) = inside_the_folder(&folder, &grammar.path) else {
                    contributions.refusals.push(format!(
                        "扩展 {id} 的语法 {} 不在扩展的文件夹里",
                        grammar.path
                    ));
                    continue;
                };
                match read_grammar(&id, &grammar.language, &path) {
                    Ok(grammar) => contributions.grammars.push(grammar),
                    Err(reason) => contributions.refusals.push(reason),
                }
            }
            for server in &installed.manifest.language_servers {
                match read_language_server(&id, server, &folder) {
                    Ok(server) => contributions.servers.push(server),
                    Err(reason) => contributions.refusals.push(reason),
                }
            }
        }
        contributions
    }

    /// The language of a file, when an extension says which language it is.
    ///
    /// The extension that says so is the one that had the word: the first
    /// one wins, and the others are left alone. A file the editor knows by
    /// itself is not changed: an extension adds files, it does not take the
    /// files of the editor away.
    pub fn language_of(&self, path: &Path) -> Option<Language> {
        let extension = path.extension()?.to_str()?;
        let extension = format!(".{extension}");
        let found = self
            .languages
            .iter()
            .find(|language| language.extensions.contains(&extension))?;
        found.language
    }

    /// The language server of a language, when an extension brings one.
    ///
    /// The name of the language is the one it is known by: `rust`, or the
    /// name an extension gives the language it brings. The extension that
    /// says so is the one that had the word: the first one wins.
    pub fn server_for(&self, language: &str) -> Option<&LanguageServerOf> {
        let wanted = language.trim();
        self.servers.iter().find(|server| {
            server
                .languages
                .iter()
                .any(|name| name.trim().eq_ignore_ascii_case(wanted))
        })
    }

    /// The queries an extension adds to a language.
    ///
    /// The queries of the extensions are **added** to the ones of the
    /// language: an extension colours more of the language, and does not take
    /// the colour of what is already there away.
    pub fn queries_of(&self, language: &str) -> Vec<String> {
        self.grammars
            .iter()
            .filter(|grammar| same_language(&grammar.language, language))
            .map(|grammar| grammar.source.clone())
            .collect()
    }

    /// The snippets of a language, as the items of a completion list.
    ///
    /// A snippet is a text with places in it that the person fills in, and
    /// the list says so: the item is a **snippet** (`insertTextFormat` is
    /// two), the text that goes in is the body of the snippet, and the words
    /// that bring it out are what the list is filtered by.
    pub fn items_of(&self, language: &str) -> Vec<CompletionItem> {
        let mut items = Vec::new();
        for snippet in self
            .snippets
            .iter()
            .filter(|snippet| same_language(&snippet.language, language))
        {
            for prefix in &snippet.prefixes {
                items.push(CompletionItem {
                    label: prefix.clone(),
                    detail: Some(snippet.name.clone()),
                    documentation: snippet.description.clone().map(serde_json::Value::String),
                    kind: Some(15),
                    insert_text: Some(snippet.body.clone()),
                    insert_text_format: Some(2),
                    text_edit: None,
                    sort_text: None,
                    filter_text: Some(prefix.clone()),
                    commit_characters: None,
                    preselect: None,
                    additional_text_edits: None,
                });
            }
        }
        items
    }
}

/// Whether two names are the name of one language.
///
/// The name an extension writes and the name the editor knows may be written
/// differently: `Rust` and `rust` are one language, and so are `c++` and
/// `cpp`.
fn same_language(one: &str, other: &str) -> bool {
    match (Language::of_name(one), Language::of_name(other)) {
        (Some(one), Some(other)) => one == other,
        _ => one.trim().eq_ignore_ascii_case(other.trim()),
    }
}

/// Reads the theme of an extension.
fn read_theme(
    extension: &str,
    contribution: &codeweaver_extensions::ThemeContribution,
    folder: &Path,
) -> Result<ThemeOf, String> {
    let Some(path) = inside_the_folder(folder, &contribution.path) else {
        return Err(format!(
            "扩展 {extension} 的主题 {} 不在扩展的文件夹里",
            contribution.path
        ));
    };
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("扩展 {extension} 的主题读不出来：{error}"))?;
    let theme = theme::parse::parse(
        &contribution.id,
        &contribution.label,
        Kind::of_name(&contribution.label),
        &text,
        &|name| {
            let path = inside_the_folder(folder, name)?;
            std::fs::read_to_string(path).ok()
        },
    );
    Ok(ThemeOf {
        id: contribution.id.clone(),
        label: contribution.label.clone(),
        theme,
    })
}

/// Reads the language an extension adds.
///
/// The language may be one the editor was built with — an extension may say
/// which files are in Rust — or one it was not: such a language brings a
/// grammar of its own, a Wasm module in the folder of the extension.
///
/// The file of the grammar and the files of the queries have to be **in the
/// folder of the extension**: a manifest that points somewhere else is
/// refused, and the reason is said.
fn read_language(
    extension: &str,
    contribution: &codeweaver_extensions::LanguageContribution,
    folder: &Path,
) -> Result<LanguageOf, String> {
    let extensions: Vec<String> = contribution
        .extensions
        .iter()
        .map(|extension| {
            let extension = extension.trim();
            if extension.is_empty() || extension.starts_with('.') {
                extension.to_owned()
            } else {
                format!(".{extension}")
            }
        })
        .filter(|extension| extension.len() > 1)
        .collect();
    if extensions.is_empty() {
        return Err(format!(
            "扩展 {extension} 要注册的语言 {} 没有说哪些文件是它的",
            contribution.id
        ));
    }
    // The grammar of the language is a Wasm module in the folder of the
    // extension. It is **not** read here: reading it is slow, and the
    // editor reads it the first time the language is used.
    let grammar = match contribution.grammar.as_deref() {
        Some(relative) => match inside_the_folder(folder, relative) {
            Some(path) => Some(path),
            None => {
                return Err(format!(
                    "扩展 {extension} 的语言 {} 的语法 {relative} 不在扩展的文件夹里",
                    contribution.id
                ));
            }
        },
        None => None,
    };
    // The queries of the language are read now: they are small, and the
    // highlighter needs them when the language is set.
    let mut queries = Vec::new();
    for relative in &contribution.queries {
        let Some(path) = inside_the_folder(folder, relative) else {
            return Err(format!(
                "扩展 {extension} 的语言 {} 的查询 {relative} 不在扩展的文件夹里",
                contribution.id
            ));
        };
        let source = std::fs::read_to_string(&path).map_err(|error| {
            format!(
                "扩展 {extension} 的语言 {} 的查询 {relative} 读不出来：{error}",
                contribution.id
            )
        })?;
        if source.trim().is_empty() {
            return Err(format!(
                "扩展 {extension} 的语言 {} 的查询 {relative} 是空的",
                contribution.id
            ));
        }
        queries.push(source);
    }
    let label = contribution
        .label
        .clone()
        .filter(|label| !label.trim().is_empty())
        .unwrap_or_else(|| contribution.id.clone());
    Ok(LanguageOf {
        id: contribution.id.clone(),
        label,
        // A language the editor knows is the one the extension is naming.
        // One it does not know is a language of its own, and the registry
        // is where it is put.
        language: Language::of_name(&contribution.id),
        extensions,
        line_comment: contribution.line_comment.clone(),
        block_comment: contribution.block_comment.clone(),
        queries,
        grammar,
        extension: extension.to_owned(),
    })
}

/// Reads the language server an extension brings.
///
/// The program of the server is **in the folder of the extension**: the
/// editor does not run a program of the machine because an extension said
/// so, and a manifest that points somewhere else is refused.
fn read_language_server(
    extension: &str,
    contribution: &codeweaver_extensions::LanguageServerContribution,
    folder: &Path,
) -> Result<LanguageServerOf, String> {
    let Some(program) = inside_the_folder(folder, &contribution.program) else {
        return Err(format!(
            "扩展 {extension} 的语言服务器 {} 的程序 {} 不在扩展的文件夹里",
            contribution.id, contribution.program
        ));
    };
    let languages: Vec<String> = contribution
        .languages
        .iter()
        .map(|language| language.trim().to_owned())
        .filter(|language| !language.is_empty())
        .collect();
    if languages.is_empty() {
        return Err(format!(
            "扩展 {extension} 的语言服务器 {} 没有说是哪些语言的",
            contribution.id
        ));
    }
    let label = contribution
        .label
        .clone()
        .filter(|label| !label.trim().is_empty())
        .unwrap_or_else(|| contribution.id.clone());
    Ok(LanguageServerOf {
        id: contribution.id.clone(),
        label,
        languages,
        program,
        args: contribution.args.clone(),
        env: contribution.env.clone(),
        extension: extension.to_owned(),
    })
}

/// Reads the snippets of an extension.
///
/// The file is a file of snippets of the shape VS Code uses: a table of
/// **name → snippet**. A snippet says the words that bring it out (`prefix`),
/// the text of it (`body`), and what it is for (`description`).
fn read_snippets(extension: &str, language: &str, path: &Path) -> Result<Vec<SnippetOf>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("扩展 {extension} 的片段读不出来：{error}"))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("扩展 {extension} 的片段不是 JSON：{error}"))?;
    let Some(table) = value.as_object() else {
        return Err(format!("扩展 {extension} 的片段不是一个表"));
    };
    let mut snippets = Vec::new();
    for (name, entry) in table {
        let Some(entry) = entry.as_object() else {
            return Err(format!("扩展 {extension} 的片段 {name} 不是一个东西"));
        };
        let prefixes = prefixes_of(entry.get("prefix"));
        if prefixes.is_empty() {
            return Err(format!("扩展 {extension} 的片段 {name} 没有说前缀"));
        }
        let Some(body) = body_of(entry.get("body")) else {
            return Err(format!("扩展 {extension} 的片段 {name} 没有正文"));
        };
        let description = entry
            .get("description")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        snippets.push(SnippetOf {
            language: language.to_owned(),
            name: name.clone(),
            prefixes,
            body,
            description,
            extension: extension.to_owned(),
        });
    }
    Ok(snippets)
}

/// The words that bring a snippet out.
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
/// The body is either one text or a list of lines: a snippet of more than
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

/// Reads the grammar an extension adds.
fn read_grammar(extension: &str, language: &str, path: &Path) -> Result<GrammarOf, String> {
    let source = std::fs::read_to_string(path)
        .map_err(|error| format!("扩展 {extension} 的语法读不出来：{error}"))?;
    if source.trim().is_empty() {
        return Err(format!("扩展 {extension} 的语法是空的"));
    }
    Ok(GrammarOf {
        language: language.to_owned(),
        path: path.to_path_buf(),
        source,
        extension: extension.to_owned(),
    })
}

/// The path of a file of an extension, when it is inside the folder of it.
///
/// A path that climbs out of the folder is refused: the file an extension
/// brings is the one that is in its own folder, and a manifest that points
/// somewhere else is pointing at something that is not its own.
pub fn inside_the_folder(folder: &Path, relative: &str) -> Option<PathBuf> {
    let path = Path::new(relative);
    if path.is_absolute() {
        return None;
    }
    let mut out = folder.to_path_buf();
    for part in path.components() {
        match part {
            std::path::Component::Normal(part) => out.push(part),
            std::path::Component::CurDir => {}
            // A path that climbs out of the folder of the extension is not a
            // file of the extension.
            _ => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use codeweaver_extensions::{Manifest, parse};

    /// An extension as the discovery found it.
    fn installed(folder: &Path, manifest: &str) -> Installed {
        let loaded = parse(manifest);
        let manifest: Manifest = loaded.manifest.expect("the manifest is whole");
        Installed {
            folder: folder.to_path_buf(),
            manifest,
            enabled: true,
        }
    }

    fn a_manifest(extra: &str) -> String {
        format!(
            r#"{{
                "name": "one",
                "version": "1.0.0",
                "engines": {{ "codeweaver": ">=0.10.0" }},
                {extra}
            }}"#
        )
    }

    #[test]
    fn a_language_says_which_files_are_in_it() {
        let folder = Path::new("C:/ext/one");
        let installed = installed(
            folder,
            &a_manifest(
                r#""contributes": { "languages": [ { "id": "rust", "extensions": [".rs"] } ] }"#,
            ),
        );
        let contributions = Contributions::of(&[installed]);
        assert_eq!(contributions.languages.len(), 1);
        assert_eq!(
            contributions.language_of(Path::new("a/b.rs")),
            Some(Language::Rust)
        );
        assert_eq!(contributions.language_of(Path::new("a/b.py")), None);
    }

    #[test]
    fn an_extension_that_is_off_adds_nothing() {
        let folder = Path::new("C:/ext/one");
        let mut installed = installed(
            folder,
            &a_manifest(
                r#""contributes": { "languages": [ { "id": "rust", "extensions": [".rs"] } ] }"#,
            ),
        );
        installed.enabled = false;
        let contributions = Contributions::of(&[installed]);
        assert!(contributions.languages.is_empty());
    }

    #[test]
    fn a_language_the_editor_does_not_know_is_taken_in() {
        let folder = Path::new("C:/ext/one");
        let installed = installed(
            folder,
            &a_manifest(
                r#""contributes": { "languages": [ { "id": "brainfuck", "extensions": [".bf"] } ] }"#,
            ),
        );
        let contributions = Contributions::of(&[installed]);
        assert_eq!(contributions.languages.len(), 1, "the language is taken in");
        let language = &contributions.languages[0];
        assert_eq!(language.id, "brainfuck");
        assert_eq!(language.extensions, vec![".bf".to_owned()]);
        assert!(
            language.language.is_none(),
            "the editor does not know this language"
        );
        assert!(
            contributions.refusals.is_empty(),
            "got {:?}",
            contributions.refusals
        );
    }

    #[test]
    fn the_grammar_of_a_language_outside_the_folder_of_the_extension_is_refused() {
        let folder = Path::new("C:/ext/one");
        let installed = installed(
            folder,
            &a_manifest(
                r#""contributes": { "languages": [ { "id": "mylang", "extensions": [".ml"],
                    "grammar": "../../secret.wasm" } ] }"#,
            ),
        );
        let contributions = Contributions::of(&[installed]);
        assert!(contributions.languages.is_empty());
        assert!(
            contributions
                .refusals
                .iter()
                .any(|refusal| refusal.contains("文件夹")),
            "got {:?}",
            contributions.refusals
        );
    }

    #[test]
    fn the_queries_of_a_language_outside_the_folder_of_the_extension_are_refused() {
        let folder = Path::new("C:/ext/one");
        let installed = installed(
            folder,
            &a_manifest(
                r#""contributes": { "languages": [ { "id": "mylang", "extensions": [".ml"],
                    "queries": ["../secret.scm"] } ] }"#,
            ),
        );
        let contributions = Contributions::of(&[installed]);
        assert!(contributions.languages.is_empty());
        assert!(
            contributions
                .refusals
                .iter()
                .any(|refusal| refusal.contains("文件夹")),
            "got {:?}",
            contributions.refusals
        );
    }

    #[test]
    fn the_language_server_of_an_extension_is_read() {
        let folder = std::env::temp_dir().join("codeweaver-language-server-of-an-extension");
        std::fs::create_dir_all(&folder).expect("the folder is there");
        let installed = installed(
            &folder,
            &a_manifest(
                r#""contributes": { "languageServers": [ { "id": "one.server", "label": "One",
                    "languages": [ "mylang" ], "program": "server.exe", "args": [ "--stdio" ],
                    "env": { "ONE_TOKEN": "abc" } } ] }"#,
            ),
        );
        let contributions = Contributions::of(&[installed]);
        assert_eq!(contributions.servers.len(), 1, "got {:?}", contributions.servers);
        let server = &contributions.servers[0];
        assert_eq!(server.id, "one.server");
        assert_eq!(server.languages, vec!["mylang".to_owned()]);
        assert_eq!(server.args, vec!["--stdio".to_owned()]);
        assert_eq!(
            server.env,
            vec![("ONE_TOKEN".to_owned(), "abc".to_owned())],
            "the server is given the variables it declared"
        );
        assert!(
            server.program.ends_with("server.exe"),
            "the program is in the folder of the extension: {:?}",
            server.program
        );
        assert!(
            contributions.server_for("mylang").is_some(),
            "the server is found by the name of the language"
        );
        assert!(contributions.server_for("rust").is_none());
    }

    #[test]
    fn the_program_of_a_language_server_outside_the_folder_is_refused() {
        let folder = Path::new("C:/ext/one");
        let installed = installed(
            folder,
            &a_manifest(
                r#""contributes": { "languageServers": [ { "id": "one.server",
                    "languages": [ "mylang" ], "program": "../../evil.exe" } ] }"#,
            ),
        );
        let contributions = Contributions::of(&[installed]);
        assert!(contributions.servers.is_empty());
        assert!(
            contributions
                .refusals
                .iter()
                .any(|refusal| refusal.contains("文件夹")),
            "got {:?}",
            contributions.refusals
        );
    }

    #[test]
    fn the_extensions_of_a_language_may_be_written_with_or_without_the_dot() {
        let folder = Path::new("C:/ext/one");
        let installed = installed(
            folder,
            &a_manifest(
                r#""contributes": { "languages": [ { "id": "rust", "extensions": ["rs"] } ] }"#,
            ),
        );
        let contributions = Contributions::of(&[installed]);
        assert_eq!(
            contributions.language_of(Path::new("a/b.rs")),
            Some(Language::Rust)
        );
    }

    #[test]
    fn the_snippets_of_an_extension_become_items_of_a_list() {
        let folder = std::env::temp_dir().join("codeweaver-snippets-of-an-extension");
        std::fs::create_dir_all(&folder).expect("the folder is there");
        let file = folder.join("rust.json");
        std::fs::write(
            &file,
            r#"{
                "打印": {
                    "prefix": ["dbg", "dbgp"],
                    "body": ["dbg!($1);", "$2"],
                    "description": "打印一个值"
                }
            }"#,
        )
        .expect("the file is written");
        let installed = installed(
            &folder,
            &a_manifest(
                r#""contributes": { "snippets": [ { "language": "rust", "path": "rust.json" } ] }"#,
            ),
        );
        let contributions = Contributions::of(&[installed]);
        assert_eq!(contributions.snippets.len(), 1);
        let items = contributions.items_of("rust");
        assert_eq!(items.len(), 2, "one item for every prefix");
        assert_eq!(items[0].label, "dbg");
        assert_eq!(items[0].insert_text.as_deref(), Some("dbg!($1);\n$2"));
        assert_eq!(items[0].insert_text_format, Some(2));
        assert!(contributions.items_of("python").is_empty());
    }

    #[test]
    fn the_queries_of_an_extension_are_added_to_the_language() {
        let folder = std::env::temp_dir().join("codeweaver-queries-of-an-extension");
        std::fs::create_dir_all(&folder).expect("the folder is there");
        let file = folder.join("extra.scm");
        std::fs::write(&file, "(identifier) @function").expect("the file is written");
        let installed = installed(
            &folder,
            &a_manifest(
                r#""contributes": { "grammars": [ { "language": "rust", "path": "extra.scm" } ] }"#,
            ),
        );
        let contributions = Contributions::of(&[installed]);
        assert_eq!(contributions.grammars.len(), 1);
        assert_eq!(contributions.queries_of("rust").len(), 1);
        assert!(contributions.queries_of("python").is_empty());
    }

    #[test]
    fn a_file_outside_the_folder_of_the_extension_is_refused() {
        let folder = Path::new("C:/ext/one");
        let installed = installed(
            folder,
            &a_manifest(
                r#""contributes": { "snippets": [ { "language": "rust", "path": "../../secret.json" } ] }"#,
            ),
        );
        let contributions = Contributions::of(&[installed]);
        assert!(contributions.snippets.is_empty());
        assert!(
            contributions
                .refusals
                .iter()
                .any(|refusal| refusal.contains("文件夹")),
            "got {:?}",
            contributions.refusals
        );
    }

    #[test]
    fn a_path_inside_the_folder_is_kept() {
        let folder = Path::new("C:/ext/one");
        let path = inside_the_folder(folder, "./snippets/rust.json");
        assert_eq!(path, Some(PathBuf::from("C:/ext/one/snippets/rust.json")));
    }

    #[test]
    fn a_path_that_climbs_out_is_refused() {
        let folder = Path::new("C:/ext/one");
        assert_eq!(inside_the_folder(folder, "../other/file.json"), None);
        assert_eq!(inside_the_folder(folder, "C:/other/file.json"), None);
    }
}
