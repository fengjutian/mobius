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
    // The store is the place the grammars live. It holds the Wasm engine
    // and the modules that are loaded into it.
    //
    // The engine is the one of the Wasm runtime of tree-sitter: it is the
    // sandbox the grammar runs in, and it is not the sandbox the extension
    // host uses.
    let engine = tree_sitter::wasmtime::Engine::default();
    let mut store = tree_sitter::WasmStore::new(&engine)
        .map_err(|error| format!("语法的 Wasm 引擎起不来：{error}"))?;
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
}
