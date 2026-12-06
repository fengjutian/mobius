//! The languages the editor knows how to highlight.

use std::path::Path;

use tree_sitter::Language as Grammar;

/// The queries of Rust.
const RUST: &str = include_str!("../queries/rust.scm");
/// The queries of Python.
const PYTHON: &str = include_str!("../queries/python.scm");
/// The queries of JavaScript.
const JAVASCRIPT: &str = include_str!("../queries/javascript.scm");
/// The queries that TypeScript adds to the ones of JavaScript.
const TYPESCRIPT: &str = include_str!("../queries/typescript.scm");
/// The queries of JSON.
const JSON: &str = include_str!("../queries/json.scm");
/// The queries of C.
const C: &str = include_str!("../queries/c.scm");
/// The queries that C++ adds to the ones of C.
const CPP: &str = include_str!("../queries/cpp.scm");
/// The queries of Go.
const GO: &str = include_str!("../queries/go.scm");

/// The queries of the symbols of Rust.
const RUST_TAGS: &str = include_str!("../queries/rust_tags.scm");
/// The queries of the symbols of Python.
const PYTHON_TAGS: &str = include_str!("../queries/python_tags.scm");
/// The queries of the symbols of JavaScript.
const JAVASCRIPT_TAGS: &str = include_str!("../queries/javascript_tags.scm");
/// The queries of the symbols that TypeScript adds to the ones of JavaScript.
const TYPESCRIPT_TAGS: &str = include_str!("../queries/typescript_tags.scm");
/// The queries of the symbols of Go.
const GO_TAGS: &str = include_str!("../queries/go_tags.scm");

/// A language that the editor can highlight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Tsx,
    Json,
    Yaml,
    Html,
    C,
    Cpp,
    Go,
    Markdown,
}

impl Language {
    /// The language of a file, by its name.
    ///
    /// Some files are named after the language they hold, and their name
    /// says more than their extension does.
    pub fn from_path(path: &Path) -> Option<Language> {
        let name = path.file_name()?.to_str()?;
        match name {
            "Cargo.toml" => return Some(Language::Rust),
            "package.json" | "tsconfig.json" => return Some(Language::Json),
            _ => {}
        }
        let extension = path.extension()?.to_str()?;
        Language::from_extension(extension)
    }

    /// The language of a file, by its extension.
    pub fn from_extension(extension: &str) -> Option<Language> {
        Some(match extension {
            "rs" => Language::Rust,
            "py" | "pyi" => Language::Python,
            "js" | "jsx" | "mjs" | "cjs" => Language::JavaScript,
            "ts" | "mts" | "cts" => Language::TypeScript,
            "tsx" => Language::Tsx,
            "json" => Language::Json,
            "yaml" | "yml" => Language::Yaml,
            "html" | "htm" => Language::Html,
            "c" | "h" => Language::C,
            "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => Language::Cpp,
            "go" => Language::Go,
            "md" | "markdown" => Language::Markdown,
            _ => return None,
        })
    }

    /// The language of a name.
    ///
    /// The name is the one the person reads and the one an extension says in
    /// its manifest: `rust`, `Rust`, `c++`, `ts`. The name is compared
    /// without regard to case and without the spaces around it, because the
    /// way a name is written is not what it means.
    ///
    /// A name that is not a language of the editor is **not** a language: the
    /// grammars of the editor are the ones it was built with, and a language
    /// it does not know cannot be highlighted.
    pub fn of_name(name: &str) -> Option<Language> {
        let name = name.trim().to_lowercase();
        Some(match name.as_str() {
            "rust" | "rs" => Language::Rust,
            "python" | "py" => Language::Python,
            "javascript" | "js" => Language::JavaScript,
            "typescript" | "ts" => Language::TypeScript,
            "tsx" => Language::Tsx,
            "json" => Language::Json,
            "yaml" | "yml" => Language::Yaml,
            "html" => Language::Html,
            "c" => Language::C,
            "cpp" | "c++" | "cxx" => Language::Cpp,
            "go" | "golang" => Language::Go,
            "markdown" | "md" => Language::Markdown,
            _ => return None,
        })
    }

    /// The name of the language, as it is shown to the user.
    pub fn name(self) -> &'static str {
        match self {
            Language::Rust => "Rust",
            Language::Python => "Python",
            Language::JavaScript => "JavaScript",
            Language::TypeScript => "TypeScript",
            Language::Tsx => "TSX",
            Language::Json => "JSON",
            Language::Yaml => "YAML",
            Language::Html => "HTML",
            Language::C => "C",
            Language::Cpp => "C++",
            Language::Go => "Go",
            Language::Markdown => "Markdown",
        }
    }

    /// The grammar that parses the language.
    pub fn grammar(self) -> Grammar {
        match self {
            Language::Rust => Grammar::new(tree_sitter_rust::LANGUAGE),
            Language::Python => Grammar::new(tree_sitter_python::LANGUAGE),
            Language::JavaScript => Grammar::new(tree_sitter_javascript::LANGUAGE),
            Language::TypeScript => Grammar::new(tree_sitter_typescript::LANGUAGE_TYPESCRIPT),
            Language::Tsx => Grammar::new(tree_sitter_typescript::LANGUAGE_TSX),
            Language::Json => Grammar::new(tree_sitter_json::LANGUAGE),
            Language::Yaml => Grammar::new(tree_sitter_yaml::LANGUAGE),
            Language::Html => Grammar::new(tree_sitter_html::LANGUAGE),
            Language::C => Grammar::new(tree_sitter_c::LANGUAGE),
            Language::Cpp => Grammar::new(tree_sitter_cpp::LANGUAGE),
            Language::Go => Grammar::new(tree_sitter_go::LANGUAGE),
            Language::Markdown => Grammar::new(tree_sitter_md::LANGUAGE),
        }
    }

    /// The queries that say what to highlight.
    ///
    /// A language can need more than one file. The queries of TypeScript and
    /// of C++ only hold what is special about them; the rest comes from the
    /// language they are built on. Tree-sitter has no way of saying that
    /// itself, so the queries are put together here.
    pub fn queries(self) -> Vec<&'static str> {
        match self {
            Language::Rust => vec![RUST],
            Language::Python => vec![PYTHON],
            Language::JavaScript => vec![JAVASCRIPT],
            Language::TypeScript | Language::Tsx => vec![JAVASCRIPT, TYPESCRIPT],
            Language::Json => vec![JSON],
            Language::Yaml => vec![tree_sitter_yaml::HIGHLIGHTS_QUERY],
            Language::Html => vec![tree_sitter_html::HIGHLIGHTS_QUERY],
            Language::C => vec![C],
            Language::Cpp => vec![C, CPP],
            Language::Go => vec![GO],
            Language::Markdown => Vec::new(),
        }
    }

    /// The token that starts a comment of a line, if the language has one.
    ///
    /// The token is what the language writes in front of a line of comment:
    /// `//` for Rust, `#` for Python. A language that has no comment of a
    /// line says so, and the editor does not put anything in front of a line
    /// of it.
    pub fn line_comment(self) -> Option<&'static str> {
        Some(match self {
            Language::Rust
            | Language::JavaScript
            | Language::TypeScript
            | Language::Tsx
            | Language::C
            | Language::Cpp
            | Language::Go => "//",
            Language::Python | Language::Yaml => "#",
            Language::Json | Language::Html | Language::Markdown => return None,
        })
    }

    /// The tokens that start and end a block of comments, if the language has
    /// them.
    ///
    /// A block of comment is one that goes around the text: `/* ... */`.
    pub fn block_comment(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Language::Rust
            | Language::JavaScript
            | Language::TypeScript
            | Language::Tsx
            | Language::C
            | Language::Cpp
            | Language::Go => ("/*", "*/"),
            Language::Python
            | Language::Yaml
            | Language::Json
            | Language::Html
            | Language::Markdown => return None,
        })
    }

    /// The queries that say what is defined in the language.
    ///
    /// A language can need more than one file, the same way the queries of
    /// the colours do. A language that has no such query has no symbols:
    /// JSON holds no names, and the functions of C are buried under a pile
    /// of declarators that is not worth digging through yet.
    pub fn tag_queries(self) -> Vec<&'static str> {
        match self {
            Language::Rust => vec![RUST_TAGS],
            Language::Python => vec![PYTHON_TAGS],
            Language::JavaScript => vec![JAVASCRIPT_TAGS],
            Language::TypeScript | Language::Tsx => vec![JAVASCRIPT_TAGS, TYPESCRIPT_TAGS],
            Language::Json | Language::Yaml | Language::Html | Language::Markdown => Vec::new(),
            Language::C | Language::Cpp => Vec::new(),
            Language::Go => vec![GO_TAGS],
        }
    }
}
