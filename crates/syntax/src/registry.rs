//! The languages the editor knows, and the ones an extension adds.
//!
//! The editor is built with a set of grammars: Rust, Python, JavaScript, and
//! the rest. They are **compiled into the binary**, because a grammar is a
//! parser, not a piece of text.
//!
//! An extension can add a language of its own. That is possible because the
//! grammars of an extension are **Wasm modules**: the extension brings a file
//! of `.wasm`, and the editor loads it when it needs it. The grammar is then
//! read inside a Wasm sandbox — the parser of an extension never becomes code
//! of the editor.
//!
//! So there are two kinds of language here:
//!
//! - The **built-in** ones: they are in the binary, they are always there,
//!   and their grammar is reached without loading anything.
//! - The **added** ones: they are in the registry, they come with a grammar
//!   that is loaded when the language is used for the first time, and they
//!   go away when the extension that brought them is gone.
//!
//! ## The registry
//!
//! The registry is **global**: there is one of them in the editor, and the
//! syntax crate asks it about a language by its name. A grammar that is
//! loaded is kept in the registry, so that the second file of that language
//! does not load it again.
//!
//! The registry is behind a lock, and the lock is only held for the time it
//! takes to read or write a table — the loading of a grammar happens outside
//! of it, because loading is slow and the editor must not wait for it.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

use tree_sitter::Language as Grammar;

/// A language the editor can highlight.
///
/// This is the **identity** of a language: the name it is known by, and the
/// things that say what it is like — the files that are in it, the comment
/// tokens, the grammar that reads it.
///
/// A language is **not** a plain number or a plain string: it is a handle to
/// something in the registry, so that the editor can ask about it later
/// without carrying everything with it.
#[derive(Clone, Debug)]
pub struct LanguageId {
    /// The name of the language, as it is known: `rust`, `mylang`.
    ///
    /// This is the name that goes to the language server and that the
    /// extensions name their queries after.
    name: Arc<str>,
}

impl LanguageId {
    /// The name of the language.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The handle of a built-in language.
    ///
    /// The built-in languages are in the binary, so their handle is only the
    /// name: there is nothing to load and nothing to look up.
    pub fn of_builtin(language: crate::language::Language) -> LanguageId {
        LanguageId {
            name: Arc::from(language.id_name()),
        }
    }
}

impl PartialEq for LanguageId {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for LanguageId {}

impl std::hash::Hash for LanguageId {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.name.hash(state);
    }
}

impl std::fmt::Display for LanguageId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.name)
    }
}

/// What a language is like: the files that are in it, the comments, and the
/// grammar that reads it.
#[derive(Clone)]
pub struct LanguageInfo {
    /// The name of the language, as it is known.
    pub name: Arc<str>,
    /// The name the person reads.
    pub label: Arc<str>,
    /// The extensions of the files that are in it, with the dot: `.rs`.
    pub extensions: Vec<Arc<str>>,
    /// The token that starts a comment of a line, if the language has one.
    pub line_comment: Option<Arc<str>>,
    /// The tokens that start and end a block of comments, if it has them.
    pub block_comment: Option<(Arc<str>, Arc<str>)>,
    /// The grammar that reads the language.
    ///
    /// A built-in language always has one. An added language has one when its
    /// grammar has been loaded; **before** that it has none, and the text is
    /// read as plain text until the grammar is there.
    pub grammar: Option<Grammar>,
    /// The queries that say what to highlight.
    ///
    /// The queries of a built-in language are in the binary. The queries of an
    /// added language come from the extension: they are read when the
    /// extension is read.
    pub queries: Vec<Arc<str>>,
    /// The queries that say what is defined in the language.
    pub tag_queries: Vec<Arc<str>>,
    /// The extension that brought the language, when it is not built-in.
    ///
    /// A built-in language has none: it is not an extension's.
    pub extension: Option<Arc<str>>,
}

/// The state of the registry.
#[derive(Default)]
struct State {
    /// The languages that are known, **in the order they were added**.
    ///
    /// The order matters: the built-in languages are there first, so a file
    /// that the editor knows by its extension is still that language, even
    /// when an extension says the same extension for a language of its own.
    ///
    /// A table would not keep the order, and the order is the rule.
    languages: Vec<Arc<LanguageInfo>>,
    /// Where each language is in that list, by its name.
    by_name: HashMap<Arc<str>, usize>,
    /// The grammars that are waiting to be loaded, by the name of the
    /// language.
    ///
    /// The path of the file of the grammar is in it: the file is read and
    /// loaded the first time the language is used.
    pending: HashMap<Arc<str>, Arc<std::path::PathBuf>>,
}

/// The registry of the languages.
struct Registry {
    state: Mutex<State>,
}

impl Registry {
    fn new() -> Self {
        Registry {
            state: Mutex::new(State::default()),
        }
    }

    /// The language of that name, when it is known.
    fn get(&self, name: &str) -> Option<Arc<LanguageInfo>> {
        let state = self
            .state
            .lock()
            .expect("the lock of the registry is not poisoned");
        let at = state.by_name.get(name).copied()?;
        state.languages.get(at).cloned()
    }

    /// Adds a language to the registry.
    ///
    /// A language that is already there is **not** replaced: the built-in
    /// languages are the ones the editor has, and an extension does not take
    /// them away. The second one to say the same name is refused, and the
    /// reason is said.
    fn add(&self, info: LanguageInfo) -> Result<(), String> {
        let mut state = self
            .state
            .lock()
            .expect("the lock of the registry is not poisoned");
        if state.by_name.contains_key(&info.name) {
            return Err(format!("语言 {} 已经有人了", info.name));
        }
        let name = info.name.clone();
        state.languages.push(Arc::new(info));
        let at = state.languages.len() - 1;
        state.by_name.insert(name, at);
        Ok(())
    }

    /// Says that the grammar of a language is on its way.
    ///
    /// The grammar itself is not read yet: the file is read the first time the
    /// language is used, because most of the languages an extension brings
    /// are never opened.
    fn expect_a_grammar(&self, name: &str, path: std::path::PathBuf) {
        let mut state = self
            .state
            .lock()
            .expect("the lock of the registry is not poisoned");
        state.pending.insert(Arc::from(name), Arc::new(path));
    }

    /// The file of the grammar of a language, when it is waiting to be
    /// loaded.
    fn take_a_pending_grammar(&self, name: &str) -> Option<Arc<std::path::PathBuf>> {
        let mut state = self
            .state
            .lock()
            .expect("the lock of the registry is not poisoned");
        state.pending.remove(name)
    }

    /// Puts the grammar of a language in place.
    fn set_the_grammar(&self, name: &str, grammar: Grammar) {
        let mut state = self
            .state
            .lock()
            .expect("the lock of the registry is not poisoned");
        let Some(at) = state.by_name.get(name).copied() else {
            return;
        };
        if let Some(info) = state.languages.get_mut(at) {
            let info = Arc::make_mut(info);
            info.grammar = Some(grammar);
        }
    }

    /// Takes the languages that an extension brought away.
    ///
    /// A built-in language is not taken away: it is not the extension's.
    fn forget_the_extension(&self, extension: &str) {
        let mut state = self
            .state
            .lock()
            .expect("the lock of the registry is not poisoned");
        for name in state
            .languages
            .iter()
            .filter(|info| info.extension.as_deref() == Some(extension))
            .map(|info| info.name.clone())
            .collect::<Vec<_>>()
        {
            state.pending.remove(&name);
        }
        // The languages that stay keep their place: the order of them is the
        // order they were added in, and it is what decides which language a
        // file belongs to.
        let kept: Vec<Arc<LanguageInfo>> = state
            .languages
            .iter()
            .filter(|info| info.extension.as_deref() != Some(extension))
            .cloned()
            .collect();
        let mut by_name: HashMap<Arc<str>, usize> = HashMap::with_capacity(kept.len());
        for (at, info) in kept.iter().enumerate() {
            by_name.insert(info.name.clone(), at);
        }
        state.languages = kept;
        state.by_name = by_name;
    }

    /// The names of the languages that are known.
    fn names(&self) -> Vec<Arc<str>> {
        let state = self
            .state
            .lock()
            .expect("the lock of the registry is not poisoned");
        state
            .languages
            .iter()
            .map(|info| info.name.clone())
            .collect()
    }
}

/// The registry of the languages of the editor.
fn the_registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let registry = Registry::new();
        // The built-in languages are put in when the registry is made: they
        // are the ones the editor was built with, and they are always there.
        for language in crate::language::Language::all() {
            let _ = registry.add(language.as_info());
        }
        registry
    })
}

/// The language of that name, when it is known.
///
/// The name is the one the person reads and the one an extension says in its
/// manifest: `rust`, `Rust`, `c++`, `ts`.
pub fn language_of(name: &str) -> Option<LanguageId> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    if the_registry().get(name).is_some() {
        return Some(LanguageId {
            name: Arc::from(name),
        });
    }
    // The name may be written the way the person writes it and the language
    // may be known by another one: `c++` is `cpp`, `ts` is `typescript`.
    let wanted = name.to_lowercase();
    let found = the_registry()
        .names()
        .into_iter()
        .find(|known| known.to_lowercase() == wanted || the_aliases_of(known).contains(&wanted))?;
    Some(LanguageId { name: found })
}

/// The names that mean the same language.
fn the_aliases_of(name: &str) -> Vec<String> {
    let lowered = name.to_lowercase();
    match lowered.as_str() {
        "rust" | "rs" => vec!["rust".to_owned(), "rs".to_owned()],
        "python" | "py" => vec!["python".to_owned(), "py".to_owned()],
        "javascript" | "js" => vec!["javascript".to_owned(), "js".to_owned()],
        "typescript" | "ts" => vec!["typescript".to_owned(), "ts".to_owned()],
        "typescriptreact" | "tsx" => {
            vec!["typescriptreact".to_owned(), "tsx".to_owned()]
        }
        "json" => vec!["json".to_owned()],
        "yaml" | "yml" => vec!["yaml".to_owned(), "yml".to_owned()],
        "html" => vec!["html".to_owned()],
        "c" => vec!["c".to_owned()],
        "cpp" | "c++" | "cxx" => vec!["cpp".to_owned(), "c++".to_owned(), "cxx".to_owned()],
        "go" | "golang" => vec!["go".to_owned(), "golang".to_owned()],
        "markdown" | "md" => vec!["markdown".to_owned(), "md".to_owned()],
        _ => vec![lowered],
    }
}

/// The key of an extension, the way it is compared.
///
/// The extension may be written with the dot or without it: `.rs` and `rs`
/// are the same extension, and the person who writes the name of an
/// extension in a manifest should not have to remember which way it goes.
///
/// The key is the one **with** the dot, in small letters. Every extension
/// that is compared goes through here, so the two sides of the comparison
/// are always written the same way.
fn the_extension_key(extension: &str) -> Option<String> {
    let trimmed = extension.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lowered = trimmed.to_lowercase();
    Some(if lowered.starts_with('.') {
        lowered
    } else {
        format!(".{lowered}")
    })
}

/// The language of the files with that extension, when it is known.
///
/// The extension may be written with the dot or without it: `.rs` and `rs`
/// are the same extension. This is how a file that is in a language an
/// extension brought is recognized: the editor asks by the extension of the
/// file, and the registry says which language it is.
///
/// The **first** language that says the extension wins. Two extensions that
/// say the same extension are a mistake in one of them, and the one that
/// was read first is the one that counts.
pub fn language_of_the_extension(extension: &str) -> Option<LanguageId> {
    let wanted = the_extension_key(extension)?;
    let state = the_registry()
        .state
        .lock()
        .expect("the lock of the registry is not poisoned");
    // The languages are looked at in the order they were added: the built-in
    // ones are there first, so an extension does not take a file away from
    // the editor.
    let found = state.languages.iter().find(|info| {
        info.extensions
            .iter()
            .any(|one| the_extension_key(one).as_deref() == Some(wanted.as_str()))
    })?;
    Some(LanguageId {
        name: found.name.clone(),
    })
}

/// The information of a language, when it is known.
pub fn info_of(language: &LanguageId) -> Option<Arc<LanguageInfo>> {
    the_registry().get(&language.name)
}

/// The grammar of a language, when it is known and is loaded.
///
/// A language whose grammar is not loaded yet has no grammar: the text is
/// read as plain text until the grammar is there.
pub fn grammar_of(language: &LanguageId) -> Option<Grammar> {
    the_registry().get(&language.name)?.grammar.clone()
}

/// The queries of a language, when it is known.
pub fn queries_of(language: &LanguageId) -> Vec<Arc<str>> {
    the_registry()
        .get(&language.name)
        .map(|info| info.queries.clone())
        .unwrap_or_default()
}

/// The queries that say what is defined in a language, when it is known.
pub fn tag_queries_of(language: &LanguageId) -> Vec<Arc<str>> {
    the_registry()
        .get(&language.name)
        .map(|info| info.tag_queries.clone())
        .unwrap_or_default()
}

/// The name the protocol uses for a language.
///
/// The name of the language is the name itself: the language server is told
/// `rust` for Rust, and the name an extension gives its language is the one
/// the server is told as well.
pub fn protocol_name_of(language: &LanguageId) -> &str {
    &language.name
}

/// Adds a language that an extension brought.
///
/// The language is **not** loaded here: its grammar is loaded the first time
/// the language is used. The file of the grammar is remembered, and the
/// loading happens outside the lock of the registry.
///
/// The nine arguments are the things that say what a language is like, and
/// they are nine because a language really is nine things: a name, a label,
/// the files that are in it, two kinds of comment, two kinds of query, the
/// file of its grammar, and the extension it came from. A struct of them
/// would only be the same nine things with another name on it.
#[allow(clippy::too_many_arguments)]
pub fn add_a_language(
    name: &str,
    label: &str,
    extensions: Vec<String>,
    line_comment: Option<String>,
    block_comment: Option<(String, String)>,
    queries: Vec<String>,
    tag_queries: Vec<String>,
    grammar_path: Option<std::path::PathBuf>,
    extension: &str,
) -> Result<LanguageId, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("语言没有名字".to_owned());
    }
    let name: Arc<str> = Arc::from(name);
    // The extensions are kept **with the dot**, however the manifest wrote
    // them: the file tree and the search panel read them as they are, and a
    // list where half of the entries have a dot and half do not is a list
    // that is wrong in half of its entries.
    let extensions: Vec<Arc<str>> = extensions
        .iter()
        .filter_map(|extension| the_extension_key(extension))
        .map(|extension| Arc::from(extension.as_str()))
        .collect();
    let info = LanguageInfo {
        name: name.clone(),
        label: Arc::from(label),
        extensions,
        line_comment: line_comment.map(Arc::from),
        block_comment: block_comment.map(|(begin, end)| (Arc::from(begin), Arc::from(end))),
        grammar: None,
        queries: queries.into_iter().map(Arc::from).collect(),
        tag_queries: tag_queries.into_iter().map(Arc::from).collect(),
        extension: Some(Arc::from(extension)),
    };
    the_registry().add(info)?;
    if let Some(path) = grammar_path {
        the_registry().expect_a_grammar(&name, path);
    }
    Ok(LanguageId { name })
}

/// Takes the languages that an extension brought away.
///
/// The extension is gone, so the languages it brought are gone with it.
pub fn forget_an_extension(extension: &str) {
    the_registry().forget_the_extension(extension);
}

/// Loads the grammar of a language, when it is waiting to be loaded.
///
/// The file is read and the grammar is put in place. It is **not** an error
/// when the file cannot be read: the language is still there, it is only read
/// as plain text, and the reason is said.
pub fn load_the_grammar(language: &LanguageId) -> Result<(), String> {
    let Some(path) = the_registry().take_a_pending_grammar(&language.name) else {
        return Ok(());
    };
    let bytes = std::fs::read(&*path)
        .map_err(|error| format!("语法 {} 读不出来：{error}", path.display()))?;
    let grammar = crate::wasm_grammar::load(&language.name, &bytes)?;
    the_registry().set_the_grammar(&language.name, grammar);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_that_is_not_there_is_not_found() {
        assert!(language_of("a-language-nobody-has").is_none());
        assert!(language_of("").is_none());
    }

    #[test]
    fn the_built_in_languages_are_there() {
        for language in crate::language::Language::all() {
            let found = language_of(language.id_name())
                .unwrap_or_else(|| panic!("{} is there", language.id_name()));
            assert_eq!(found.name(), language.id_name());
        }
    }

    #[test]
    fn the_aliases_of_a_language_are_the_same_language() {
        // `c++` and `cpp` are one language, and the name may be written the
        // way the person writes it.
        let one = language_of("c++").expect("c++ is there");
        let other = language_of("cpp").expect("cpp is there");
        assert_eq!(one, other);
        assert_eq!(language_of("C++").expect("C++ is there"), one);
        // `ts` is TypeScript.
        assert_eq!(
            language_of("ts").expect("ts is there"),
            language_of("typescript").expect("typescript is there")
        );
    }

    #[test]
    fn a_language_an_extension_brings_is_there() {
        let name = "a-language-of-a-test";
        let language = add_a_language(
            name,
            "A Language Of A Test",
            vec![".alot".to_owned()],
            Some("#".to_owned()),
            Some(("/*".to_owned(), "*/".to_owned())),
            vec!["(comment) @comment".to_owned()],
            Vec::new(),
            None,
            "extension.of.the.first.test",
        )
        .expect("the language is added");
        assert_eq!(language.name(), name);

        let info = info_of(&language).expect("the language is known");
        assert_eq!(info.label.as_ref(), "A Language Of A Test");
        assert_eq!(info.extensions.len(), 1);
        assert_eq!(info.extensions[0].as_ref(), ".alot");
        assert_eq!(info.line_comment.as_ref(), Some(&"#".into()));
        assert_eq!(
            info.extension.as_ref(),
            Some(&"extension.of.the.first.test".into())
        );
        // The queries are there, and the grammar is not: there was no file of
        // a grammar to load.
        assert_eq!(queries_of(&language).len(), 1);
        assert!(grammar_of(&language).is_none());

        // The extension goes away, and the language goes with it.
        forget_an_extension("extension.of.the.first.test");
        assert!(language_of(name).is_none());
    }

    #[test]
    fn a_language_that_is_already_there_is_not_taken_away() {
        // The built-in languages are the editor's: an extension that says the
        // same name does not get them.
        let said = add_a_language(
            "rust",
            "Not Rust",
            vec![".notrust".to_owned()],
            None,
            None,
            Vec::new(),
            Vec::new(),
            None,
            "extension.of.the.second.test",
        )
        .expect_err("the name is taken");
        assert!(said.contains("rust"), "got {said}");
    }

    #[test]
    fn a_file_is_recognized_by_its_extension() {
        // The built-in languages are found by the extension of the file, the
        // same way they always were.
        assert_eq!(
            language_of_the_extension(".rs").map(|one| one.name().to_owned()),
            Some("rust".to_owned())
        );
        assert_eq!(
            language_of_the_extension(".py").map(|one| one.name().to_owned()),
            Some("python".to_owned())
        );
        // The extension may be written with or without the dot.
        assert_eq!(
            language_of_the_extension("go").map(|one| one.name().to_owned()),
            Some("go".to_owned())
        );
        assert!(language_of_the_extension(".nothing").is_none());
        assert!(language_of_the_extension("").is_none());
    }

    #[test]
    fn a_file_of_a_language_an_extension_brings_is_recognized() {
        let name = "a-language-with-an-extension-of-its-own";
        add_a_language(
            name,
            "A Language With An Extension Of Its Own",
            vec![".mine".to_owned()],
            None,
            None,
            Vec::new(),
            Vec::new(),
            None,
            "extension.of.the.third.test",
        )
        .expect("the language is added");
        assert_eq!(
            language_of_the_extension(".mine").map(|one| one.name().to_owned()),
            Some(name.to_owned())
        );
        // The manifest of the extension may write the extension without the
        // dot: it is the same extension.
        assert_eq!(
            language_of_the_extension("mine").map(|one| one.name().to_owned()),
            Some(name.to_owned())
        );
        // The built-in languages are still found: an extension does not take
        // the files of the editor away.
        assert_eq!(
            language_of_the_extension(".rs").map(|one| one.name().to_owned()),
            Some("rust".to_owned())
        );
        forget_an_extension("extension.of.the.third.test");
        assert!(language_of_the_extension(".mine").is_none());
    }
}
