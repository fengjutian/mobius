//! Syntax highlighting with tree-sitter.
//!
//! The crate turns a buffer into the ranges of text that are drawn in a
//! different colour: the keyword of a function, the name of a type, the text
//! of a comment.
//!
//! The work is split in two:
//!
//! - [`Syntax::update`] parses the buffer and keeps the syntax tree. When
//!   the change to the buffer is known, the tree of the last parse is
//!   followed instead of parsing the whole document again.
//! - [`Syntax::highlights`] turns the tree into the ranges of text that are
//!   highlighted. Only the range that is asked for is looked at, so the cost
//!   follows the size of the screen and not the size of the document.

pub mod brackets;
pub mod folding;
pub mod highlight;
pub mod language;
mod markdown;
pub mod packages;
pub mod policy;
pub mod registry;
pub mod symbols;
mod wasm_grammar;
pub mod worker;

use std::ops::Range;

use mobius_text::{Buffer, BufferChange, BufferVersion};
use tree_sitter::{InputEdit, Node, Parser, Point, Query, QueryCursor, StreamingIterator, Tree};

pub use brackets::{BracketKind, BracketMatch};
pub use folding::Foldable;
pub use highlight::{Highlight, HighlightKind};
pub use language::{language_of_name, language_of_path};
pub use packages::{LANGUAGE_PACKAGES, LanguagePackage};
pub use policy::HighlightPolicy;
pub use registry::{LanguageId, LanguageInfo};
pub use symbols::{Symbol, SymbolKind, SymbolScanner, symbols_of_text};
pub use worker::{Outcome, SyntaxWorker};

/// The syntax tree of a document, and the highlights it gives.
pub struct Syntax {
    markdown_cache: markdown::FenceCache,
    parser: Parser,
    the_language: Option<LanguageId>,
    /// Whether the language that is highlighted had a grammar.
    ///
    /// A language an extension brought has **no grammar** until it is
    /// loaded: the text is read as plain text until then. When the grammar
    /// arrives, the query and the tree have to be built again — even though
    /// the language itself did not change.
    has_grammar: bool,
    /// The queries an extension added to the ones of the language.
    ///
    /// They are kept so that the highlighter knows when they change: the
    /// query of the tree-sitter is built out of the queries of the language
    /// **and** these, and a change in either of them means a new query.
    extra_queries: Vec<String>,
    query: Option<Query>,
    tree: Option<Tree>,
    /// The version of the buffer that the tree was parsed from.
    version: Option<BufferVersion>,
    /// The highlights of the last range that was asked for.
    highlights: Vec<Highlight>,
    /// The range that the highlights cover.
    computed: Option<Range<usize>>,
    /// The sizes at which the highlighter gives up.
    policy: HighlightPolicy,
    /// Whether the document is too big to be highlighted.
    degraded: bool,
}

impl Default for Syntax {
    fn default() -> Self {
        Self::new()
    }
}

impl Syntax {
    pub fn new() -> Self {
        Syntax {
            markdown_cache: Default::default(),
            parser: Parser::new(),
            the_language: None,
            has_grammar: false,
            extra_queries: Vec::new(),
            query: None,
            tree: None,
            version: None,
            highlights: Vec::new(),
            computed: None,
            policy: HighlightPolicy::default(),
            degraded: false,
        }
    }

    /// The language that is highlighted, if any.
    ///
    /// It is the handle of the language, and it may name a language that the
    /// editor was not built with: one an extension brought.
    pub fn language(&self) -> Option<&LanguageId> {
        self.the_language.as_ref()
    }

    /// The language that is highlighted, by its handle.
    ///
    /// This is the handle of the language, and it may name a language that
    /// the editor was not built with: one an extension brought.
    pub fn the_language(&self) -> Option<&LanguageId> {
        self.the_language.as_ref()
    }

    /// Whether the text is Markdown.
    ///
    /// Markdown is not read with a grammar: the fences of it are read out of
    /// the text itself, and the code inside a fence is read with the grammar
    /// of the language of that fence.
    fn is_markdown(&self) -> bool {
        self.the_language
            .as_ref()
            .is_some_and(|language| language.name() == "markdown")
    }

    /// The sizes at which the highlighter gives up.
    pub fn policy(&self) -> &HighlightPolicy {
        &self.policy
    }

    /// Sets the sizes at which the highlighter gives up.
    ///
    /// A document that is already degraded is looked at again with the new
    /// policy, so lowering the limit takes effect without reopening the file.
    pub fn set_policy(&mut self, policy: HighlightPolicy) {
        self.policy = policy;
    }

    /// Whether the document is too big to be highlighted.
    ///
    /// A degraded document is still perfectly editable — it is only the
    /// colours that are missing.
    pub fn is_degraded(&self) -> bool {
        self.degraded
    }

    /// Gives up on the document: the tree and the highlights are dropped.
    ///
    /// The highlighter is not in a broken state afterwards; it simply has
    /// nothing to say about this text.
    pub fn degrade(&mut self) {
        self.markdown_cache = Default::default();
        self.tree = None;
        self.version = None;
        self.highlights.clear();
        self.computed = None;
        self.degraded = true;
    }

    /// Sets the language that is highlighted.
    ///
    /// Returns `true` when the language changed. The tree of the old language
    /// is then gone, and the document has to be parsed again.
    pub fn set_language(&mut self, language: Option<LanguageId>) -> bool {
        self.set_the_language(language, &[])
    }

    /// Sets the language that is highlighted, with the queries of an
    /// extension added to the ones of the language.
    ///
    /// An extension can add queries to a language it knows: the captures of
    /// the extension are **added** to the ones of the language, so an
    /// extension colours more of the language without taking the colour of
    /// what is already there away.
    ///
    /// Returns `true` when something changed: the language, or the queries.
    /// The tree of the old language is then gone, and the document has to be
    /// parsed again.
    pub fn set_language_with_queries(
        &mut self,
        language: Option<LanguageId>,
        extra_queries: &[String],
    ) -> bool {
        self.set_the_language(language, extra_queries)
    }

    /// Sets the language that is highlighted, by its handle.
    ///
    /// This is the way an extension's language is set: the handle may name a
    /// language that the editor was **not** built with, and the grammar of it
    /// is the one the extension brought.
    ///
    /// A language whose grammar is not loaded yet has no grammar: the text is
    /// read as plain text until the grammar is there. The tree of the old
    /// language is then gone, and the document has to be parsed again.
    pub fn set_the_language(
        &mut self,
        language: Option<LanguageId>,
        extra_queries: &[String],
    ) -> bool {
        // The grammar of the language is asked for first: a language an
        // extension brought has none until it is loaded, and the text is
        // read as plain text until then. When the grammar arrives, the query
        // and the tree have to be built again — even though the language
        // itself did not change.
        let has_grammar = language.as_ref().and_then(registry::grammar_of).is_some();
        if self.the_language == language
            && self.extra_queries == extra_queries
            && self.has_grammar == has_grammar
        {
            return false;
        }
        self.the_language = language.clone();
        self.has_grammar = has_grammar;
        self.extra_queries = extra_queries.to_vec();
        self.markdown_cache = Default::default();
        self.tree = None;
        self.version = None;
        self.highlights.clear();
        self.computed = None;

        self.query = language.as_ref().and_then(|language| {
            // The grammar of the language comes out of the registry: the
            // built-in languages are in the binary, the ones an extension
            // brings are loaded when they are used.
            let grammar = registry::grammar_of(language)?;
            let mut source = registry::queries_of(language)
                .iter()
                .map(|query| query.as_ref())
                .collect::<Vec<&str>>()
                .join("\n");
            for extra in &self.extra_queries {
                source.push('\n');
                source.push_str(extra);
            }
            match Query::new(&grammar, &source) {
                Ok(query) => Some(query),
                Err(error) => {
                    eprintln!(
                        "the queries of {} do not fit its grammar: {error}",
                        language.name()
                    );
                    None
                }
            }
        });
        if let Some(language) = language
            && let Some(grammar) = registry::grammar_of(&language)
        {
            // A grammar that is a Wasm module is not read: it is started, and
            // the place it is started in is a store that the **parser** holds.
            // A parser that has no store refuses a Wasm grammar, so the store
            // is made here — and only here, because a file of the editor that
            // is in a language that is built in does not need one.
            if crate::wasm_grammar::is_wasm(&grammar)
                && let Err(error) = crate::wasm_grammar::attach_a_store(&mut self.parser)
            {
                eprintln!(
                    "the grammar of {} has nowhere to run: {error}",
                    language.name()
                );
                return false;
            }
            if let Err(error) = self.parser.set_language(&grammar) {
                eprintln!(
                    "the grammar of {} does not fit the parser: {error}",
                    language.name()
                );
            }
        }
        true
    }

    /// Parses the buffer, and keeps the tree for the next change.
    ///
    /// `change` says what the buffer looks like now compared to the last
    /// parse. Without it, or with a change that the tree cannot follow, the
    /// whole document is parsed again.
    ///
    /// Returns `true` when the document was parsed again.
    pub fn update(&mut self, buffer: &Buffer, change: Option<&BufferChange>) -> bool {
        if self.the_language.is_none() {
            self.tree = None;
            self.version = None;
            self.highlights.clear();
            self.computed = None;
            return false;
        }
        // A document that is too big is not parsed at all. The parse is linear
        // in the size of the text, and a file that big costs more than a frame
        // is allowed to take.
        if !self.policy.allows(buffer.len().0, buffer.line_count()) {
            self.degrade();
            return false;
        }
        self.degraded = false;
        if self.version == Some(buffer.version()) {
            return false;
        }

        // The tree of the last parse can only be followed when the change is
        // known exactly: the parser has to know where the text moved. A
        // change of more than one edit moves the text in more than one place,
        // and the tree is left alone then.
        let mut tree = self.tree.take();
        let mut followed = false;
        if let (Some(change), Some(previous)) = (change, tree.as_mut())
            && change.edits.len() == 1
            && let Some(edit) = input_edit(buffer, change)
        {
            previous.edit(&edit);
            followed = true;
        }
        if !followed {
            tree = None;
        }

        let parsed = {
            let parser = &mut self.parser;
            parse(parser, buffer, tree.as_ref())
        };
        self.tree = parsed;
        self.version = Some(buffer.version());
        // The highlights were made from the tree that is gone now.
        self.highlights.clear();
        self.computed = None;
        true
    }

    /// The highlights of the byte range.
    ///
    /// The highlights are made from the tree of the last parse, so the buffer
    /// has to be parsed first with [`Syntax::update`].
    pub fn highlights(&mut self, buffer: &Buffer, range: Range<usize>) -> &[Highlight] {
        if self.computed.as_ref() != Some(&range) {
            if self.is_markdown() {
                self.compute_markdown(&buffer.text(), range);
            } else {
                self.compute(NodeText { buffer }, range);
            }
        }
        &self.highlights
    }

    /// Parses a plain text and keeps the tree.
    ///
    /// This is the way the background highlighter works: it is given the text
    /// of the document rather than the buffer, because the buffer lives on the
    /// thread that draws the picture.
    ///
    /// Returns `true` when the document was parsed again. A text that has the
    /// same version as the last parse is not parsed again — that is the case
    /// of a scroll, where only the range that is asked for changes.
    pub fn parse_text(&mut self, text: &str, version: BufferVersion, lines: usize) -> bool {
        if !self.policy.allows(text.len(), lines) {
            self.degrade();
            return false;
        }
        self.degraded = false;
        if self.version == Some(version) {
            return false;
        }
        let tree = self.parser.parse(text.as_bytes(), None);
        self.tree = tree;
        self.version = Some(version);
        self.highlights.clear();
        self.computed = None;
        true
    }

    /// The highlights of the byte range of a plain text.
    ///
    /// The text has to be parsed first with [`Syntax::parse_text`].
    pub fn highlights_of_text(&mut self, text: &str, range: Range<usize>) -> &[Highlight] {
        if self.computed.as_ref() != Some(&range) {
            if self.is_markdown() {
                self.compute_markdown(text, range);
            } else {
                self.compute(NodeTextStr { text }, range);
            }
        }
        &self.highlights
    }

    fn compute_markdown(&mut self, text: &str, range: Range<usize>) {
        self.highlights.clear();
        self.computed = Some(range.clone());
        if let Some(tree) = &self.tree {
            markdown::highlight_fences(
                tree.root_node(),
                text,
                &range,
                &mut self.highlights,
                &mut self.markdown_cache,
            );
        }
    }

    /// Makes the highlights of the byte range.
    fn compute<'a, T>(&mut self, provider: T, range: Range<usize>)
    where
        T: tree_sitter::TextProvider<&'a [u8]>,
    {
        self.highlights.clear();
        self.computed = Some(range.clone());
        let Some(query) = self.query.as_ref() else {
            return;
        };
        let Some(tree) = self.tree.as_ref() else {
            return;
        };

        let mut cursor = QueryCursor::new();
        cursor.set_byte_range(range);
        let mut captures = cursor.captures(query, tree.root_node(), provider);

        let mut found: Vec<Candidate> = Vec::new();
        while let Some((matched, index)) = captures.next() {
            let capture = matched.captures[*index];
            let name = query.capture_names()[capture.index as usize];
            let Some(kind) = HighlightKind::from_capture(name) else {
                continue;
            };
            let range = capture.node.byte_range();
            if range.is_empty() {
                continue;
            }
            found.push(Candidate {
                range,
                kind,
                pattern: matched.pattern_index,
            });
        }

        // The shortest capture wins: the escape inside a string is more
        // specific than the string around it. A tie goes to the capture that
        // comes last in the query, because that is the one that was written
        // to be the more specific of the two.
        found
            .sort_by_key(|candidate| (candidate.range.len(), std::cmp::Reverse(candidate.pattern)));
        let mut claimed: Vec<Range<usize>> = Vec::new();
        for candidate in found {
            for piece in subtract(&candidate.range, &claimed) {
                self.highlights.push(Highlight {
                    range: piece,
                    kind: candidate.kind,
                });
            }
            let at = claimed.partition_point(|taken| taken.start <= candidate.range.start);
            claimed.insert(at, candidate.range);
        }
        self.highlights
            .sort_by_key(|highlight| highlight.range.start);
    }
}

/// A capture that says something about a piece of text.
struct Candidate {
    range: Range<usize>,
    kind: HighlightKind,
    pattern: usize,
}

/// The parts of the range that no other capture has claimed yet.
///
/// The claimed ranges are in the order of the text.
fn subtract(range: &Range<usize>, claimed: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut pieces = Vec::new();
    let mut start = range.start;
    for taken in claimed {
        if taken.end <= start {
            continue;
        }
        if taken.start >= range.end {
            break;
        }
        if taken.start > start {
            pieces.push(start..taken.start);
        }
        start = start.max(taken.end);
        if start >= range.end {
            return pieces;
        }
    }
    if start < range.end {
        pieces.push(start..range.end);
    }
    pieces
}

/// Parses the buffer.
///
/// The text is read in the pieces the buffer is made of, so the whole
/// document is never copied into one string.
fn parse(parser: &mut Parser, buffer: &Buffer, old_tree: Option<&Tree>) -> Option<Tree> {
    let mut read = |offset: usize, _position: Point| -> &[u8] { buffer.slice_from(offset) };
    parser.parse_with_options(&mut read, old_tree, None)
}

/// The tree-sitter edit that goes with a change to the buffer.
fn input_edit(buffer: &Buffer, change: &BufferChange) -> Option<InputEdit> {
    let edit = change.edits.first()?;
    let replaced = change.replaced.first()?;
    let start = edit.range.start.0;
    let start_position = point_at(buffer, start)?;
    Some(InputEdit {
        start_byte: start,
        old_end_byte: edit.range.end.0,
        new_end_byte: start + edit.replacement.len(),
        start_position,
        old_end_position: advance(start_position, replaced),
        new_end_position: advance(start_position, &edit.replacement),
    })
}

/// The position of a byte offset in the buffer.
fn point_at(buffer: &Buffer, offset: usize) -> Option<Point> {
    let line = buffer.line_of_offset(offset);
    let line_start = buffer.line_range(line).start.0;
    Some(Point {
        row: line,
        column: offset.saturating_sub(line_start),
    })
}

/// The position that comes after the text, when the text starts at `start`.
fn advance(start: Point, text: &str) -> Point {
    let mut row = start.row;
    let mut column = start.column;
    for character in text.chars() {
        if character == '\n' {
            row += 1;
            column = 0;
        } else {
            column += character.len_utf8();
        }
    }
    Point { row, column }
}

/// Hands the text of a node to a query, without copying it.
struct NodeText<'a> {
    buffer: &'a Buffer,
}

impl<'a> tree_sitter::TextProvider<&'a [u8]> for NodeText<'a> {
    type I = std::vec::IntoIter<&'a [u8]>;

    fn text(&mut self, node: Node) -> Self::I {
        let mut pieces = Vec::new();
        let mut offset = node.start_byte();
        let end = node.end_byte();
        while offset < end {
            let piece = self.buffer.slice_from(offset);
            if piece.is_empty() {
                break;
            }
            let take = piece.len().min(end - offset);
            pieces.push(&piece[..take]);
            offset += take;
        }
        pieces.into_iter()
    }
}

/// Hands the text of a node to a query, when the text is a plain string.
///
/// The background highlighter is given the text of the document rather than
/// the buffer, so it needs a text provider of its own.
struct NodeTextStr<'a> {
    text: &'a str,
}

impl<'a> tree_sitter::TextProvider<&'a [u8]> for NodeTextStr<'a> {
    type I = std::vec::IntoIter<&'a [u8]>;

    fn text(&mut self, node: Node) -> Self::I {
        let bytes = self.text.as_bytes();
        let start = node.start_byte().min(bytes.len());
        let end = node.end_byte().min(bytes.len());
        let mut pieces = Vec::new();
        if start < end {
            pieces.push(&bytes[start..end]);
        }
        pieces.into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mobius_text::{TextEdit, TextOffset, Transaction};

    /// The handle of the language of that name.
    fn lang(name: &str) -> LanguageId {
        registry::language_of(name).unwrap_or_else(|| panic!("{name} is a language"))
    }

    /// A syntax that highlights the given language.
    fn syntax_of(language: LanguageId) -> Syntax {
        let mut syntax = Syntax::new();
        syntax.set_language(Some(language));
        syntax
    }

    /// The kinds of the text of a document, in the order of the text.
    fn kinds_of(syntax: &mut Syntax, text: &str) -> Vec<(String, HighlightKind)> {
        let buffer = Buffer::new(text);
        syntax.update(&buffer, None);
        let len = buffer.len().0;
        syntax
            .highlights(&buffer, 0..len)
            .iter()
            .map(|highlight| (text[highlight.range.clone()].to_owned(), highlight.kind))
            .collect()
    }

    #[test]
    fn every_language_has_queries_that_fit_its_grammar() {
        for package in LANGUAGE_PACKAGES {
            let grammar = crate::packages::grammar_of_name(package.grammar)
                .unwrap_or_else(|| panic!("{} has a grammar", package.id));
            let source = package.queries.join("\n");
            let query = Query::new(&grammar, &source);
            assert!(
                query.is_ok(),
                "the queries of {} do not fit its grammar: {:?}",
                package.name,
                query.err()
            );
        }
    }

    #[test]
    fn every_language_has_a_grammar_and_a_label() {
        for package in LANGUAGE_PACKAGES {
            assert!(
                crate::packages::grammar_of_name(package.grammar).is_some(),
                "{} has a grammar",
                package.id
            );
            let info = registry::info_of(&lang(package.id))
                .unwrap_or_else(|| panic!("{} is in the registry", package.id));
            assert_eq!(info.label.as_ref(), package.name);
            assert_eq!(info.extensions.len(), package.extensions.len());
        }
    }

    #[test]
    fn a_language_an_extension_brings_can_be_highlighted() {
        // A language that the editor was not built with: the extension brings
        // it, and the highlighter takes it.
        let name = "a-language-the-editor-does-not-know";
        let language = registry::add_a_language(
            name,
            "A Language The Editor Does Not Know",
            vec![".unknown".to_owned()],
            Some("#".to_owned()),
            None,
            Vec::new(),
            Vec::new(),
            None,
            "one.extension",
        )
        .expect("the language is added");

        let mut syntax = Syntax::new();
        assert!(syntax.set_the_language(Some(language.clone()), &[]));
        assert_eq!(syntax.the_language().map(|one| one.name()), Some(name));
        // The grammar of it is not there: the text is read as plain text, and
        // that is not a failure.
        let buffer = Buffer::new("hello\n");
        syntax.update(&buffer, None);
        assert!(syntax.highlights(&buffer, 0..buffer.len().0).is_empty());

        // The extension goes away, and the language goes with it.
        registry::forget_an_extension("one.extension");
    }

    #[test]
    fn a_language_that_is_not_there_is_not_set() {
        let mut syntax = Syntax::new();
        // The name of a language nobody has: there is no handle for it.
        assert!(registry::language_of("a-language-nobody-has").is_none());
        // The highlighter is left as it was.
        assert!(!syntax.set_the_language(None, &[]));
    }

    #[test]
    fn yaml_highlights_keys_values_and_comments() {
        for path in ["websites.yml", "websites.yaml"] {
            let language = language_of_path(std::path::Path::new(path)).unwrap();
            assert_eq!(language.name(), "yaml");
            let tokens = kinds_of(
                &mut syntax_of(language),
                "# sites\n- name: 示例\n  url: https://example.com/\n  count: 42\n",
            );
            for (text, kind) in [
                ("# sites", HighlightKind::Comment),
                ("name", HighlightKind::Property),
                ("示例", HighlightKind::String),
                ("https://example.com/", HighlightKind::String),
                ("42", HighlightKind::Number),
            ] {
                assert!(tokens.contains(&(text.to_owned(), kind)), "{tokens:?}");
            }
        }
    }

    #[test]
    fn html_highlights_tags_attributes_and_values() {
        let language = language_of_path(std::path::Path::new("index.html")).unwrap();
        assert_eq!(language.name(), "html");
        let mut syntax = syntax_of(language);
        let tokens = kinds_of(&mut syntax, "<main id=\"root\">你好</main><!-- note -->");
        assert!(tokens.contains(&("main".to_owned(), HighlightKind::Type)));
        assert!(tokens.contains(&("id".to_owned(), HighlightKind::Attribute)));
        assert!(tokens.contains(&("root".to_owned(), HighlightKind::String)));
        assert!(tokens.contains(&("<!-- note -->".to_owned(), HighlightKind::Comment)));
    }

    #[test]
    fn a_language_is_found_by_the_name_of_the_file() {
        let name_of = |path: &str| {
            language_of_path(std::path::Path::new(path)).map(|one| one.name().to_owned())
        };
        assert_eq!(name_of("src/main.rs"), Some("rust".to_owned()));
        // `Cargo.toml` is TOML: the extension of the file says what it is.
        assert_eq!(name_of("Cargo.toml"), Some("toml".to_owned()));
        assert_eq!(name_of("app/page.tsx"), Some("typescriptreact".to_owned()));
        // The languages that came with this migration.
        assert_eq!(name_of("style.css"), Some("css".to_owned()));
        assert_eq!(name_of("run.sh"), Some("bash".to_owned()));
        assert_eq!(name_of("Cargo.toml"), Some("toml".to_owned()));
        assert_eq!(name_of("pom.xml"), Some("xml".to_owned()));
        assert_eq!(name_of("notes"), None);
    }

    #[test]
    fn the_keywords_of_rust_are_keywords() {
        let mut syntax = syntax_of(lang("rust"));
        let kinds = kinds_of(&mut syntax, "fn main() {}\n");
        assert_eq!(kinds[0], ("fn".to_owned(), HighlightKind::Keyword));
        assert!(
            kinds
                .iter()
                .any(|(text, kind)| text == "main" && *kind == HighlightKind::Function)
        );
    }

    #[test]
    fn the_comments_of_rust_are_comments() {
        let mut syntax = syntax_of(lang("rust"));
        let kinds = kinds_of(&mut syntax, "// hello\nfn main() {}\n");
        assert_eq!(kinds[0], ("// hello".to_owned(), HighlightKind::Comment));
    }

    #[test]
    fn the_strings_of_rust_are_strings() {
        let mut syntax = syntax_of(lang("rust"));
        let kinds = kinds_of(&mut syntax, "let a = \"text\";\n");
        assert!(
            kinds
                .iter()
                .any(|(text, kind)| text == "\"text\"" && *kind == HighlightKind::String)
        );
    }

    #[test]
    fn the_highlights_do_not_cover_each_other() {
        let mut syntax = syntax_of(lang("rust"));
        let text = "fn main() {\n    let x: u32 = 42;\n    println!(\"{x}\");\n}\n";
        let buffer = Buffer::new(text);
        syntax.update(&buffer, None);
        let highlights = syntax.highlights(&buffer, 0..buffer.len().0);
        for (index, highlight) in highlights.iter().enumerate() {
            if index == 0 {
                continue;
            }
            let previous = &highlights[index - 1];
            assert!(
                previous.range.end <= highlight.range.start,
                "{previous:?} and {highlight:?} overlap"
            );
        }
    }

    #[test]
    fn the_tree_follows_a_change_to_the_text() {
        let mut syntax = syntax_of(lang("rust"));
        let mut buffer = Buffer::new("fn main() {}\n");
        syntax.update(&buffer, None);

        let applied = buffer
            .apply(Transaction::new(
                buffer.version(),
                vec![TextEdit::new(
                    TextOffset(13)..TextOffset(13),
                    "let x = 1;\n",
                )],
            ))
            .unwrap();
        syntax.update(&buffer, Some(&applied.change));

        let text = buffer.text();
        let kinds = kinds_of(&mut syntax, &text);
        assert!(
            kinds
                .iter()
                .any(|(word, kind)| word == "let" && *kind == HighlightKind::Keyword),
            "the tree did not follow the change: {kinds:?}"
        );
    }

    #[test]
    fn a_change_that_cannot_be_followed_still_parses() {
        let mut syntax = syntax_of(lang("rust"));
        let mut buffer = Buffer::new("fn main() {}\n");
        syntax.update(&buffer, None);

        // Two edits at once move the text in two places, so the tree is
        // parsed again from scratch.
        let applied = buffer
            .apply(Transaction::new(
                buffer.version(),
                vec![
                    TextEdit::new(TextOffset(0)..TextOffset(2), "let"),
                    TextEdit::new(TextOffset(3)..TextOffset(7), "let"),
                ],
            ))
            .unwrap();
        syntax.update(&buffer, Some(&applied.change));

        let text = buffer.text();
        let kinds = kinds_of(&mut syntax, &text);
        assert!(kinds.iter().any(|(word, _)| word == "let"));
    }

    #[test]
    fn the_policy_limits_the_size_and_the_number_of_lines() {
        let policy = HighlightPolicy {
            max_bytes: 100,
            max_lines: 10,
        };
        assert!(policy.allows(100, 10));
        assert!(!policy.allows(101, 10), "the size limit has to hold");
        assert!(!policy.allows(100, 11), "the line limit has to hold");
        assert!(HighlightPolicy::unlimited().allows(usize::MAX, usize::MAX));
    }

    #[test]
    fn a_document_that_is_too_big_is_not_parsed() {
        let mut syntax = syntax_of(lang("rust"));
        syntax.set_policy(HighlightPolicy {
            max_bytes: 10,
            max_lines: 1_000,
        });
        let text = "fn main() { let x = 1; }\n";
        let buffer = Buffer::new(text);

        assert!(
            !syntax.update(&buffer, None),
            "a big document is not parsed"
        );
        assert!(syntax.is_degraded());
        assert!(
            syntax.highlights(&buffer, 0..buffer.len().0).is_empty(),
            "a degraded document has no highlights to draw"
        );
    }

    #[test]
    fn a_degraded_document_is_highlighted_again_when_the_policy_allows_it() {
        let mut syntax = syntax_of(lang("rust"));
        syntax.set_policy(HighlightPolicy {
            max_bytes: 1,
            max_lines: 1,
        });
        let buffer = Buffer::new("fn main() {}\n");
        syntax.update(&buffer, None);
        assert!(syntax.is_degraded());

        syntax.set_policy(HighlightPolicy::unlimited());
        syntax.update(&buffer, None);
        assert!(!syntax.is_degraded());
        assert!(!syntax.highlights(&buffer, 0..buffer.len().0).is_empty());
    }

    #[test]
    fn parsing_a_plain_text_gives_the_same_highlights_as_the_buffer() {
        let text = "fn main() { let x = 1; }\n";

        let mut from_buffer = syntax_of(lang("rust"));
        let expected = kinds_of(&mut from_buffer, text);

        let mut from_text = syntax_of(lang("rust"));
        from_text.parse_text(text, 1, 1);
        let actual: Vec<(String, HighlightKind)> = from_text
            .highlights_of_text(text, 0..text.len())
            .iter()
            .map(|highlight| (text[highlight.range.clone()].to_owned(), highlight.kind))
            .collect();

        assert_eq!(expected, actual);
    }

    #[test]
    fn a_text_that_has_not_changed_is_not_parsed_again() {
        let mut syntax = syntax_of(lang("rust"));
        let text = "fn main() {}\n";
        assert!(syntax.parse_text(text, 7, 1));
        // The same version is a scroll, not an edit.
        assert!(!syntax.parse_text(text, 7, 1));
        assert!(syntax.parse_text(text, 8, 1));
    }
}
