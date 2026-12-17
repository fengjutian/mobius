//! The languages the editor is built with, written down as data.
//!
//! A language of the editor is two things: a **grammar** (a parser, compiled
//! into the binary) and a few facts about it — which files are in it, how a
//! comment is written in it, and which queries say what is highlighted in it.
//!
//! The facts are data, and they are written down here, in one place. Before
//! this they were spread over a dozen `match` arms of one enum: a language
//! was added by touching twelve places, and forgetting one of them was a bug
//! that only showed up when somebody opened a file of that language.
//!
//! The shape of an entry follows the one Zed writes for a language
//! (`config.toml` beside the grammar): the name the person reads, the files
//! that are in the language, the tokens of the comments, the queries. What is
//! different is that the facts live in the binary instead of in a file that
//! is read at runtime, and that the grammar is still named here — a grammar
//! is code, and code cannot be data.
//!
//! The names of the extensions and the aliases are the ones VS Code uses, so
//! that a `settings.json` written for that editor works here too.

use tree_sitter::Language as Grammar;

/// What one language of the editor is like.
pub struct LanguagePackage {
    /// The name the language is known by: `rust`.
    ///
    /// This is the name that goes to the language server, and the name an
    /// extension names its queries after. It is not the name the person
    /// reads: that one is [`LanguagePackage::name`].
    pub id: &'static str,
    /// The name the person reads: `Rust`.
    pub name: &'static str,
    /// The name of the grammar that parses the language: `rust`.
    pub grammar: &'static str,
    /// The extensions of the files that are in it, with the dot: `.rs`.
    pub extensions: &'static [&'static str],
    /// The other names the language goes by: `rs`.
    ///
    /// A name that is not a language of the editor is **not** a language: the
    /// grammars of the editor are the ones it was built with, and a language
    /// it does not know cannot be highlighted.
    pub aliases: &'static [&'static str],
    /// The token that starts a comment of a line, if the language has one.
    pub line_comment: Option<&'static str>,
    /// The tokens that start and end a block of comments, if it has them.
    pub block_comment: Option<(&'static str, &'static str)>,
    /// The queries that say what to highlight.
    ///
    /// A language can need more than one file. The queries of TypeScript and
    /// of C++ only hold what is special about them; the rest comes from the
    /// language they are built on. Tree-sitter has no way of saying that
    /// itself, so the queries are put together here.
    pub queries: &'static [&'static str],
    /// The queries that say what is defined in the language.
    pub tag_queries: &'static [&'static str],
}

/// The languages the editor is built with.
///
/// They are the ones the registry holds from the start: the editor has them,
/// and an extension does not take them away.
pub const LANGUAGE_PACKAGES: &[LanguagePackage] = &[
    LanguagePackage {
        id: "rust",
        name: "Rust",
        grammar: "rust",
        extensions: &[".rs"],
        aliases: &["rs"],
        line_comment: Some("//"),
        block_comment: Some(("/*", "*/")),
        queries: &[include_str!("../queries/rust.scm")],
        tag_queries: &[include_str!("../queries/rust_tags.scm")],
    },
    LanguagePackage {
        id: "python",
        name: "Python",
        grammar: "python",
        extensions: &[".py", ".pyi"],
        aliases: &["py"],
        line_comment: Some("#"),
        block_comment: None,
        queries: &[include_str!("../queries/python.scm")],
        tag_queries: &[include_str!("../queries/python_tags.scm")],
    },
    LanguagePackage {
        id: "javascript",
        name: "JavaScript",
        grammar: "javascript",
        extensions: &[".js", ".jsx", ".mjs", ".cjs"],
        aliases: &["js"],
        line_comment: Some("//"),
        block_comment: Some(("/*", "*/")),
        queries: &[include_str!("../queries/javascript.scm")],
        tag_queries: &[include_str!("../queries/javascript_tags.scm")],
    },
    LanguagePackage {
        id: "typescript",
        name: "TypeScript",
        grammar: "typescript",
        extensions: &[".ts", ".mts", ".cts"],
        aliases: &["ts"],
        line_comment: Some("//"),
        block_comment: Some(("/*", "*/")),
        queries: &[
            include_str!("../queries/javascript.scm"),
            include_str!("../queries/typescript.scm"),
        ],
        tag_queries: &[
            include_str!("../queries/javascript_tags.scm"),
            include_str!("../queries/typescript_tags.scm"),
        ],
    },
    LanguagePackage {
        // The name of TSX is `typescriptreact`, because that is the name the
        // protocol of the language server knows it by.
        id: "typescriptreact",
        name: "TypeScript React",
        grammar: "typescriptreact",
        extensions: &[".tsx"],
        aliases: &["tsx"],
        line_comment: Some("//"),
        block_comment: Some(("/*", "*/")),
        queries: &[
            include_str!("../queries/javascript.scm"),
            include_str!("../queries/typescript.scm"),
        ],
        tag_queries: &[
            include_str!("../queries/javascript_tags.scm"),
            include_str!("../queries/typescript_tags.scm"),
        ],
    },
    LanguagePackage {
        id: "json",
        name: "JSON",
        grammar: "json",
        extensions: &[".json"],
        aliases: &[],
        line_comment: None,
        block_comment: None,
        queries: &[include_str!("../queries/json.scm")],
        tag_queries: &[],
    },
    LanguagePackage {
        id: "yaml",
        name: "YAML",
        grammar: "yaml",
        extensions: &[".yaml", ".yml"],
        aliases: &["yml"],
        line_comment: Some("#"),
        block_comment: None,
        queries: &[tree_sitter_yaml::HIGHLIGHTS_QUERY],
        tag_queries: &[],
    },
    LanguagePackage {
        id: "html",
        name: "HTML",
        grammar: "html",
        extensions: &[".html", ".htm"],
        aliases: &[],
        line_comment: None,
        block_comment: Some(("<!--", "-->")),
        queries: &[tree_sitter_html::HIGHLIGHTS_QUERY],
        tag_queries: &[],
    },
    LanguagePackage {
        id: "c",
        name: "C",
        grammar: "c",
        extensions: &[".c", ".h"],
        aliases: &[],
        line_comment: Some("//"),
        block_comment: Some(("/*", "*/")),
        queries: &[include_str!("../queries/c.scm")],
        tag_queries: &[],
    },
    LanguagePackage {
        id: "cpp",
        name: "C++",
        grammar: "cpp",
        extensions: &[".cc", ".cpp", ".cxx", ".hpp", ".hh", ".hxx"],
        aliases: &["c++", "cxx"],
        line_comment: Some("//"),
        block_comment: Some(("/*", "*/")),
        queries: &[
            include_str!("../queries/c.scm"),
            include_str!("../queries/cpp.scm"),
        ],
        tag_queries: &[],
    },
    LanguagePackage {
        id: "go",
        name: "Go",
        grammar: "go",
        extensions: &[".go"],
        aliases: &["golang"],
        line_comment: Some("//"),
        block_comment: Some(("/*", "*/")),
        queries: &[include_str!("../queries/go.scm")],
        tag_queries: &[include_str!("../queries/go_tags.scm")],
    },
    LanguagePackage {
        id: "markdown",
        name: "Markdown",
        grammar: "markdown",
        extensions: &[".md", ".markdown"],
        aliases: &["md"],
        line_comment: None,
        block_comment: None,
        queries: &[],
        tag_queries: &[],
    },
    LanguagePackage {
        id: "css",
        name: "CSS",
        grammar: "css",
        extensions: &[".css"],
        aliases: &[],
        // CSS has no comment of a line: it has one kind of comment.
        line_comment: None,
        block_comment: Some(("/*", "*/")),
        queries: &[tree_sitter_css::HIGHLIGHTS_QUERY],
        tag_queries: &[],
    },
    LanguagePackage {
        id: "bash",
        name: "Shell",
        grammar: "bash",
        extensions: &[".sh", ".bash", ".zsh", ".ksh"],
        aliases: &["sh", "shell", "shellscript", "zsh", "ksh"],
        line_comment: Some("#"),
        block_comment: None,
        queries: &[tree_sitter_bash::HIGHLIGHT_QUERY],
        tag_queries: &[],
    },
    LanguagePackage {
        id: "toml",
        name: "TOML",
        grammar: "toml",
        extensions: &[".toml"],
        aliases: &[],
        line_comment: Some("#"),
        block_comment: None,
        queries: &[tree_sitter_toml_ng::HIGHLIGHTS_QUERY],
        tag_queries: &[],
    },
    LanguagePackage {
        id: "xml",
        name: "XML",
        grammar: "xml",
        extensions: &[
            ".xml", ".xsd", ".xsl", ".xslt", ".svg", ".plist", ".csproj", ".props", ".targets",
            ".xaml", ".wsdl", ".rss", ".atom", ".opml", ".storyboard", ".iml", ".fxml",
        ],
        aliases: &[],
        line_comment: None,
        block_comment: Some(("<!--", "-->")),
        queries: &[tree_sitter_xml::XML_HIGHLIGHT_QUERY],
        tag_queries: &[],
    },
];

/// The grammar of that name, when the editor has one.
///
/// The name is the one of the package: `rust`, `css`, `toml`. The grammar is
/// code, so it cannot be written down as data — this is the one place where
/// a language of the editor is named twice.
pub fn grammar_of_name(name: &str) -> Option<Grammar> {
    Some(match name {
        "rust" => Grammar::new(tree_sitter_rust::LANGUAGE),
        "python" => Grammar::new(tree_sitter_python::LANGUAGE),
        "javascript" => Grammar::new(tree_sitter_javascript::LANGUAGE),
        "typescript" => Grammar::new(tree_sitter_typescript::LANGUAGE_TYPESCRIPT),
        "typescriptreact" => Grammar::new(tree_sitter_typescript::LANGUAGE_TSX),
        "json" => Grammar::new(tree_sitter_json::LANGUAGE),
        "yaml" => Grammar::new(tree_sitter_yaml::LANGUAGE),
        "html" => Grammar::new(tree_sitter_html::LANGUAGE),
        "c" => Grammar::new(tree_sitter_c::LANGUAGE),
        "cpp" => Grammar::new(tree_sitter_cpp::LANGUAGE),
        "go" => Grammar::new(tree_sitter_go::LANGUAGE),
        "markdown" => Grammar::new(tree_sitter_md::LANGUAGE),
        "css" => Grammar::new(tree_sitter_css::LANGUAGE),
        "bash" => Grammar::new(tree_sitter_bash::LANGUAGE),
        "toml" => Grammar::new(tree_sitter_toml_ng::LANGUAGE),
        "xml" => Grammar::new(tree_sitter_xml::LANGUAGE_XML),
        _ => return None,
    })
}

/// The package of the language of that name, when the editor has one.
pub fn package_of_name(name: &str) -> Option<&'static LanguagePackage> {
    LANGUAGE_PACKAGES
        .iter()
        .find(|package| package.id == name)
}

/// The names that mean the same language.
pub fn the_aliases_of(name: &str) -> Vec<&'static str> {
    match package_of_name(name) {
        Some(package) => {
            let mut aliases = vec![package.id];
            aliases.extend_from_slice(package.aliases);
            aliases
        }
        // A language an extension brought has no aliases of its own: only the
        // name it is known by.
        None => vec![],
    }
}
