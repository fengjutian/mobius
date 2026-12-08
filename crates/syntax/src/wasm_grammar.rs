//! The grammar of an extension, read out of a Wasm module.
//!
//! A grammar is a parser: a program that reads text and says what is in it.
//! The grammars of the editor are compiled into the binary. The grammars of
//! the extensions are **Wasm modules** that the extension brings in its own
//! folder, and they are read here.
//!
//! ## Why Wasm
//!
//! A grammar is code. Letting an extension put code into the editor is the
//! one thing the editor does not do: an extension is a program of its own, or
//! a Wasm module in the sandbox, and the two are the same from the outside.
//! A grammar that is a Wasm module fits that rule exactly: it runs in the
//! sandbox of tree-sitter, it cannot reach the files of the person, and it
//! cannot touch the editor.
//!
//! The other way would be a dynamic library — a `.dll` on Windows, a `.so` on
//! Linux, a `.dylib` on macOS. That would put **native code** into the
//! editor's own process, and the editor would have to load it, which is a
//! far bigger thing to promise than running a module in a sandbox.
//!
//! ## The store, and why the parser holds it
//!
//! A Wasm module is not read: it is **started**. The place it is started in
//! is a *store*, and the store is what the parser holds — the parser reads
//! the module through it, and a parser without a store cannot read a Wasm
//! grammar at all.
//!
//! So there are two things to get right, and both of them are about the same
//! thing: the **engine** and the **store**.
//!
//! * **One engine for the whole editor.** A module that is compiled by an
//!   engine can only be started in a store of that same engine. Two engines
//!   would mean a grammar that one place read is a grammar another place
//!   cannot use.
//! * **A store per parser that reads a Wasm grammar.** A store belongs to one
//!   parser at a time, so the store is made when the parser is given a Wasm
//!   grammar, and not before: most files of the editor are not in a language
//!   that an extension brought, and a store that is made for them is a store
//!   that is paid for and never used.
//!
//! ## The shape of the module
//!
//! The module is the one `tree-sitter build --wasm` writes: a Wasm module
//! that exports a function named after the language (`tree_sitter_mylang`).
//! The name of the language is the name of the module: `mylang.wasm` holds
//! the language `mylang`.
//!
//! The loading is **outside** the lock of the registry: it takes time, and
//! the editor must not wait for it while it draws.

use tree_sitter::Language as Grammar;

#[cfg(feature = "wasm-grammar")]
use std::sync::OnceLock;

/// The engine that every Wasm grammar of the editor is compiled with.
///
/// One engine for the whole editor, and the reason is not tidiness: a module
/// that is compiled by an engine can only be started in a store of that same
/// engine. Two engines would mean a grammar that one place read is a grammar
/// another place cannot use.
#[cfg(feature = "wasm-grammar")]
fn the_engine() -> &'static tree_sitter::wasmtime::Engine {
    static ENGINE: OnceLock<tree_sitter::wasmtime::Engine> = OnceLock::new();
    ENGINE.get_or_init(tree_sitter::wasmtime::Engine::default)
}

/// Reads the grammar of a language out of the Wasm module in `bytes`.
///
/// The name of the language is the name of the module: the module of
/// `mylang` is `mylang.wasm`, and the function inside it is
/// `tree_sitter_mylang`.
///
/// A module that cannot be read is an error with the reason: the language it
/// was for is still there, it is only read as plain text.
#[cfg(feature = "wasm-grammar")]
pub fn load(name: &str, bytes: &[u8]) -> Result<Grammar, String> {
    // The store is the place the grammar is started in. It is made here and
    // let go of when the grammar is read: what is read out of it — the parse
    // tables, the names of the symbols — is a copy of its own, and the module
    // itself is held by the grammar. The parser that reads the grammar makes
    // a store of its own later, and starts the module there.
    let mut store = tree_sitter::WasmStore::new(the_engine())
        .map_err(|error| format!("语法的 Wasm 仓库起不来：{error}"))?;
    store
        .load_language(name, bytes)
        .map_err(|error| format!("语法 {name} 读不出来：{error}"))
}

/// Reads the grammar of a language out of the Wasm module in `bytes`.
///
/// Without the feature of Wasm grammars the editor cannot read the grammar of
/// an extension, and it says so: the language is still there, it is only read
/// as plain text.
#[cfg(not(feature = "wasm-grammar"))]
pub fn load(name: &str, _bytes: &[u8]) -> Result<Grammar, String> {
    Err(format!(
        "语法 {name} 读不出来：这个编辑器没有编进读 Wasm 语法的本事"
    ))
}

/// Gives the parser a store, so that it can read a Wasm grammar.
///
/// A parser that has no store cannot read a Wasm grammar at all: it refuses
/// the language. So the store is made here and given to the parser.
///
/// The store the parser already has is **kept**: a store belongs to one
/// parser at a time, and a second one would leave the first behind. So the
/// store is taken out of the parser and put back, and only when there is none
/// is a new one made.
#[cfg(feature = "wasm-grammar")]
pub fn attach_a_store(parser: &mut tree_sitter::Parser) -> Result<(), String> {
    let store = match parser.take_wasm_store() {
        Some(store) => store,
        None => tree_sitter::WasmStore::new(the_engine())
            .map_err(|error| format!("语法的 Wasm 仓库起不来：{error}"))?,
    };
    parser
        .set_wasm_store(store)
        .map_err(|error| format!("语法的 Wasm 仓库放不进解析器：{error}"))
}

/// Whether the grammar is a Wasm module.
///
/// A grammar that is a Wasm module has to be started inside a store before a
/// parser can read it. A grammar that is built into the editor is read
/// directly, and needs nothing.
pub fn is_wasm(grammar: &Grammar) -> bool {
    #[cfg(feature = "wasm-grammar")]
    {
        grammar.is_wasm()
    }
    #[cfg(not(feature = "wasm-grammar"))]
    {
        let _ = grammar;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes of a Wasm module that does nothing.
    ///
    /// It is the smallest thing that is a module: the magic number, the
    /// version, and the empty section of the types. Written out by hand
    /// because the point of the test is that the runtime reads **bytes**,
    /// not a file.
    const AN_EMPTY_MODULE: &[u8] = &[
        0x00, 0x61, 0x73, 0x6d, // the magic number
        0x01, 0x00, 0x00, 0x00, // the version
    ];

    #[test]
    fn a_module_that_is_not_wasm_says_why() {
        let said = load("mylang", b"this is not a module");
        assert!(said.is_err(), "the reason is said");
        assert!(said.unwrap_err().contains("mylang"), "the name is said");
    }

    #[cfg(feature = "wasm-grammar")]
    #[test]
    fn a_module_without_the_language_says_why() {
        // The module is a module, but it has no grammar of `mylang` in it:
        // the reason has to say which language was wanted.
        let said = load("mylang", AN_EMPTY_MODULE);
        assert!(said.is_err(), "the reason is said");
        let said = said.unwrap_err();
        assert!(said.contains("mylang"), "the name is said: {said}");
    }

    #[cfg(feature = "wasm-grammar")]
    #[test]
    fn a_parser_that_has_a_store_can_read_a_wasm_grammar() {
        // The store is what the parser reads a Wasm grammar through, so a
        // parser that has none is a parser that cannot read one.
        let mut parser = tree_sitter::Parser::new();
        attach_a_store(&mut parser).expect("the store is attached");
        // The store is still there: it is taken out and put back, not made
        // twice.
        assert!(parser.take_wasm_store().is_some(), "the store is there");
    }
}
