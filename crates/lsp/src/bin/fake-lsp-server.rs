//! A language server that is not real, for the tests of the client.
//!
//! It speaks the protocol over its standard input and output, keeps the
//! document it is told about, and answers with what a test needs:
//!
//! - `initialize` says the server wants the ranges that changed;
//! - `textDocument/didOpen` and `textDocument/didChange` publish a
//!   diagnostic that says how much text the server has;
//! - `textDocument/completion` answers with two items;
//! - `textDocument/formatting` answers with two edits of the document;
//! - `textDocument/semanticTokens/full` answers with two tokens;
//! - `textDocument/signatureHelp` answers with one signature of two
//!   arguments;
//! - `textDocument/codeLens` answers with one lens that has a title;
//! - `textDocument/documentSymbol` answers with two symbols, one of them
//!   with a symbol of its own;
//! - `workspace/symbol` answers with two symbols of the workspace;
//! - `textDocument/definition` answers with one place;
//! - `textDocument/typeDefinition` answers with another place;
//! - `textDocument/implementation` answers with a third place;
//! - `textDocument/references` answers with two places;
//! - `textDocument/documentHighlight` answers with two highlights.
//!
//! A root whose name ends with `quiet` gets a server that says it can do
//! none of the things it says it can do otherwise: the client has to
//! refuse to ask it.

use std::collections::HashMap;
use std::io::{Read, Write};

use codeweaver_lsp::framing::{FrameReader, Framing, serialize};
use serde_json::{Value, json};

/// The document the tests ask about when a request names none.
const DEFAULT_URI: &str = "file:///tmp/main.rs";

fn main() {
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut output = std::io::stdout();
    let mut frames = FrameReader::content_length();
    let mut chunk = [0u8; 8192];
    // The documents the server knows about, by URI.
    let mut documents: HashMap<String, String> = HashMap::new();

    // The server says what it was given on its error output: the test uses
    // it to see that the client gives the server the variables it was told
    // to give it.
    if let Ok(value) = std::env::var("CODEWEAVER_TEST_ENV") {
        eprintln!("env CODEWEAVER_TEST_ENV={value}");
    }

    loop {
        let read = match input.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(_) => break,
        };
        for frame in frames.push(&chunk[..read]) {
            let Ok(message) = serde_json::from_str::<Value>(&frame) else {
                continue;
            };
            handle(&message, &mut output, &mut documents);
        }
    }
}

/// The document the server has, and the URI it belongs to.
struct Document {
    uri: String,
    text: String,
}

/// Answers one message.
fn handle(message: &Value, output: &mut impl Write, documents: &mut HashMap<String, String>) {
    let method = message
        .get("method")
        .and_then(|method| method.as_str())
        .unwrap_or_default();
    let id = message.get("id").and_then(|id| id.as_i64());

    match (id, method) {
        (Some(id), "initialize") => {
            let mut capabilities = json!({
                "textDocumentSync": 2,
                "completionProvider": { "triggerCharacters": ["."], "resolveProvider": true },
                "inlayHintProvider": {}
            });
            // A root whose name ends with "quiet" gets a server that can do
            // none of the things, so that the client has to refuse to ask
            // it.
            if !is_quiet(message) {
                capabilities["semanticTokensProvider"] = json!({
                    "legend": {
                        "tokenTypes": ["keyword", "function", "variable"],
                        "tokenModifiers": ["declaration", "definition"]
                    },
                    "full": true
                });
                capabilities["signatureHelpProvider"] = json!({ "triggerCharacters": ["(", ","] });
                capabilities["codeLensProvider"] = json!({ "resolveProvider": false });
                capabilities["codeActionProvider"] = json!({ "resolveProvider": true });
                capabilities["documentSymbolProvider"] = json!(true);
                capabilities["workspaceSymbolProvider"] = json!(true);
                capabilities["definitionProvider"] = json!(true);
                capabilities["typeDefinitionProvider"] = json!(true);
                capabilities["implementationProvider"] = json!(true);
                capabilities["referencesProvider"] = json!(true);
                capabilities["documentHighlightProvider"] = json!(true);
            }
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "capabilities": capabilities }
            });
            write(output, &answer);
        }
        (Some(id), "textDocument/completion") => {
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "isIncomplete": false,
                    "items": [
                        { "label": "alpha", "kind": 3, "detail": "fn alpha()" },
                        { "label": "beta", "kind": 3, "detail": "fn beta()" }
                    ]
                }
            });
            write(output, &answer);
        }
        (Some(id), "completionItem/resolve") => {
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "label": "alpha",
                    "kind": 3,
                    "detail": "fn alpha()",
                    "documentation": {
                        "kind": "markdown",
                        "value": "The whole text about alpha."
                    }
                }
            });
            write(output, &answer);
        }
        (Some(id), "textDocument/inlayHint") => {
            write(
                output,
                &json!({
                    "jsonrpc": "2.0", "id": id,
                    "result": [{ "position": message["params"]["range"]["start"], "label": ": i32" }],
                }),
            );
        }
        (Some(id), "textDocument/rangeFormatting") => {
            write(
                output,
                &json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": [{ "range": message["params"]["range"], "newText": "formatted" }],
                }),
            );
        }
        (Some(id), "textDocument/formatting") => {
            // Two edits, the way a formatter answers: one that replaces a
            // piece of text and one that puts something in.
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": [
                    {
                        "range": {
                            "start": { "line": 0, "character": 8 },
                            "end": { "line": 0, "character": 9 }
                        },
                        "newText": ") {"
                    },
                    {
                        "range": {
                            "start": { "line": 0, "character": 12 },
                            "end": { "line": 0, "character": 12 }
                        },
                        "newText": "\n"
                    }
                ]
            });
            write(output, &answer);
        }
        (Some(id), "textDocument/rename") => {
            // A rename says which files change: the file that was asked
            // about and another one, the way the rename of a function
            // reaches the file that calls it.
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "changes": {
                        "file:///tmp/main.rs": [
                            {
                                "range": {
                                    "start": { "line": 0, "character": 3 },
                                    "end": { "line": 0, "character": 7 }
                                },
                                "newText": "run"
                            }
                        ],
                        "file:///tmp/other.rs": [
                            {
                                "range": {
                                    "start": { "line": 0, "character": 0 },
                                    "end": { "line": 0, "character": 4 }
                                },
                                "newText": "run"
                            }
                        ]
                    }
                }
            });
            write(output, &answer);
        }
        (Some(id), "textDocument/codeAction") => {
            // Three actions: one that changes the text of the document, one
            // that runs a command, and one that the server keeps to itself.
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": [
                    {
                        "title": "Rename the function",
                        "kind": "quickfix",
                        "edit": {
                            "changes": {
                                "file:///tmp/main.rs": [
                                    {
                                        "range": {
                                            "start": { "line": 0, "character": 3 },
                                            "end": { "line": 0, "character": 7 }
                                        },
                                        "newText": "run"
                                    }
                                ]
                            }
                        }
                    },
                    {
                        "title": "Run the tests",
                        "command": "cargo.test"
                    },
                    {
                        "title": "Do it later",
                        "kind": "refactor",
                        "data": { "id": 7 }
                    }
                ]
            });
            write(output, &answer);
        }
        (Some(id), "codeAction/resolve") => {
            // The whole thing, with the changes in it.
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "title": "Do it later",
                    "kind": "refactor",
                    "data": message["params"]["data"],
                    "edit": {
                        "changes": {
                            "file:///tmp/main.rs": [
                                {
                                    "range": {
                                        "start": { "line": 0, "character": 3 },
                                        "end": { "line": 0, "character": 7 }
                                    },
                                    "newText": "later"
                                }
                            ]
                        }
                    }
                }
            });
            write(output, &answer);
        }
        (Some(id), "textDocument/semanticTokens/full") => {
            // Two tokens: the word "fn" and the name of the function. The
            // numbers are the ones of the protocol: five for each token.
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "data": [0, 0, 2, 0, 0, 0, 3, 4, 1, 1] }
            });
            write(output, &answer);
        }
        (Some(id), "textDocument/signatureHelp") => {
            // One signature with two arguments. The second one is given as
            // the two places of the label that it is written in.
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "signatures": [
                        {
                            "label": "fn main(a: i32, b: &str)",
                            "documentation": { "kind": "markdown", "value": "The entry point." },
                            "parameters": [
                                { "label": "a: i32", "documentation": "The first argument." },
                                { "label": [16, 23] }
                            ]
                        }
                    ],
                    "activeSignature": 0,
                    "activeParameter": 0
                }
            });
            write(output, &answer);
        }
        (Some(id), "textDocument/codeLens") => {
            // One lens with a title and the command that runs it.
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": [
                    {
                        "range": {
                            "start": { "line": 0, "character": 0 },
                            "end": { "line": 0, "character": 12 }
                        },
                        "command": {
                            "title": "Run the tests",
                            "command": "cargo.test",
                            "arguments": ["--all"]
                        }
                    }
                ]
            });
            write(output, &answer);
        }
        (Some(id), "textDocument/documentSymbol") => {
            // Two symbols: a function and a class that has a method of its
            // own, so that the symbols that have children are covered too.
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": [
                    {
                        "name": "alpha",
                        "detail": "fn alpha()",
                        "kind": 12,
                        "range": {
                            "start": { "line": 1, "character": 0 },
                            "end": { "line": 1, "character": 13 }
                        },
                        "selectionRange": {
                            "start": { "line": 1, "character": 3 },
                            "end": { "line": 1, "character": 8 }
                        },
                        "children": []
                    },
                    {
                        "name": "Beta",
                        "detail": "class Beta",
                        "kind": 5,
                        "range": {
                            "start": { "line": 2, "character": 0 },
                            "end": { "line": 3, "character": 1 }
                        },
                        "selectionRange": {
                            "start": { "line": 2, "character": 6 },
                            "end": { "line": 2, "character": 10 }
                        },
                        "children": [
                            {
                                "name": "beta",
                                "detail": "fn beta()",
                                "kind": 12,
                                "range": {
                                    "start": { "line": 3, "character": 2 },
                                    "end": { "line": 3, "character": 12 }
                                },
                                "selectionRange": {
                                    "start": { "line": 3, "character": 2 },
                                    "end": { "line": 3, "character": 6 }
                                },
                                "children": []
                            }
                        ]
                    }
                ]
            });
            write(output, &answer);
        }
        (Some(id), "workspace/symbol") => {
            // Two symbols of the workspace, each of them with the place
            // where it is written.
            let uri = DEFAULT_URI;
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": [
                    {
                        "name": "alpha",
                        "kind": 12,
                        "location": {
                            "uri": uri,
                            "range": {
                                "start": { "line": 1, "character": 3 },
                                "end": { "line": 1, "character": 8 }
                            }
                        },
                        "containerName": "root"
                    },
                    {
                        "name": "Beta",
                        "kind": 5,
                        "location": {
                            "uri": uri,
                            "range": {
                                "start": { "line": 2, "character": 6 },
                                "end": { "line": 2, "character": 10 }
                            }
                        },
                        "containerName": "root"
                    }
                ]
            });
            write(output, &answer);
        }
        (Some(id), "textDocument/definition") => {
            // One place: where the name that was asked about is written.
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": [{
                    "uri": requested_uri(message),
                    "range": {
                        "start": { "line": 1, "character": 0 },
                        "end": { "line": 1, "character": 5 }
                    }
                }]
            });
            write(output, &answer);
        }
        (Some(id), "textDocument/typeDefinition") => {
            // One place as well, but another one: the type of the name is
            // written somewhere else than the name itself.
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": [{
                    "uri": requested_uri(message),
                    "range": {
                        "start": { "line": 2, "character": 0 },
                        "end": { "line": 2, "character": 5 }
                    }
                }]
            });
            write(output, &answer);
        }
        (Some(id), "textDocument/implementation") => {
            // One place again, and a third one: the body of the name is
            // written somewhere else than the name and its type.
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": [{
                    "uri": requested_uri(message),
                    "range": {
                        "start": { "line": 3, "character": 0 },
                        "end": { "line": 3, "character": 5 }
                    }
                }]
            });
            write(output, &answer);
        }
        (Some(id), "textDocument/references") => {
            // Two places of the same document: the name and the place that
            // uses it.
            let uri = requested_uri(message);
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": [
                    {
                        "uri": uri,
                        "range": {
                            "start": { "line": 1, "character": 0 },
                            "end": { "line": 1, "character": 5 }
                        }
                    },
                    {
                        "uri": uri,
                        "range": {
                            "start": { "line": 4, "character": 0 },
                            "end": { "line": 4, "character": 5 }
                        }
                    }
                ]
            });
            write(output, &answer);
        }
        (Some(id), "textDocument/documentHighlight") => {
            // Two highlights of the same document, the kind of them being
            // the one of plain text.
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": [
                    {
                        "range": {
                            "start": { "line": 1, "character": 0 },
                            "end": { "line": 1, "character": 5 }
                        },
                        "kind": 1
                    },
                    {
                        "range": {
                            "start": { "line": 4, "character": 0 },
                            "end": { "line": 4, "character": 5 }
                        },
                        "kind": 1
                    }
                ]
            });
            write(output, &answer);
        }
        (Some(id), _) => {
            // Every other request gets an empty answer, so that the server
            // carries on with what it was doing.
            let answer = json!({ "jsonrpc": "2.0", "id": id, "result": null });
            write(output, &answer);
        }
        (None, "textDocument/didOpen") => {
            let uri = document_uri(message);
            let text = message
                .get("params")
                .and_then(|params| params.get("textDocument"))
                .and_then(|document| document.get("text"))
                .and_then(|text| text.as_str())
                .unwrap_or_default()
                .to_owned();
            documents.insert(uri.clone(), text.clone());
            publish(output, &Document { uri, text });
        }
        (None, "textDocument/didChange") => {
            let uri = document_uri(message);
            let mut text = documents.get(&uri).cloned().unwrap_or_default();
            if let Some(changes) = message
                .get("params")
                .and_then(|params| params.get("contentChanges"))
                .and_then(|changes| changes.as_array())
            {
                for change in changes {
                    let new = change
                        .get("text")
                        .and_then(|text| text.as_str())
                        .unwrap_or_default();
                    match change.get("range") {
                        Some(range) => {
                            let start = offset_of(&text, range.get("start"));
                            let end = offset_of(&text, range.get("end"));
                            text.replace_range(start..end, new);
                        }
                        None => text = new.to_owned(),
                    }
                }
            }
            documents.insert(uri.clone(), text.clone());
            publish(output, &Document { uri, text });
        }
        _ => {}
    }
}

/// Whether the server was told to be quiet.
///
/// A root whose name ends with "quiet" makes a server that says it can do
/// none of the things, so that the client has to refuse to ask it.
fn is_quiet(message: &Value) -> bool {
    message
        .get("params")
        .and_then(|params| params.get("rootUri"))
        .and_then(|uri| uri.as_str())
        .is_some_and(|uri| uri.ends_with("quiet"))
}

/// The URI of the document a message is about.
fn document_uri(message: &Value) -> String {
    message
        .get("params")
        .and_then(|params| params.get("textDocument"))
        .and_then(|document| document.get("uri"))
        .and_then(|uri| uri.as_str())
        .unwrap_or_default()
        .to_owned()
}

/// The URI of the document a message is about, or the one the tests use.
///
/// A request that names no document is answered about the document that
/// the tests always ask about.
fn requested_uri(message: &Value) -> String {
    let uri = document_uri(message);
    if uri.is_empty() {
        DEFAULT_URI.to_owned()
    } else {
        uri
    }
}

/// The byte offset of a place in the text.
///
/// The protocol counts columns in UTF-16 code units; the text of the tests
/// is plain ASCII, so the two are the same here.
fn offset_of(text: &str, position: Option<&Value>) -> usize {
    let Some(position) = position else {
        return 0;
    };
    let line = position
        .get("line")
        .and_then(|line| line.as_u64())
        .unwrap_or(0) as usize;
    let character = position
        .get("character")
        .and_then(|character| character.as_u64())
        .unwrap_or(0) as usize;
    let mut offset = 0;
    for _ in 0..line {
        let Some(rest) = text.get(offset..) else {
            return text.len();
        };
        match rest.find('\n') {
            Some(index) => offset += index + 1,
            None => return text.len(),
        }
    }
    offset + character.min(text.get(offset..).map(str::len).unwrap_or(0))
}

/// Tells the client what is wrong with the document.
///
/// The message says how much text the server has, so that a test can see
/// that the changes arrived the way they were meant to.
fn publish(output: &mut impl Write, document: &Document) {
    let notification = json!({
        "jsonrpc": "2.0",
        "method": "textDocument/publishDiagnostics",
        "params": {
            "uri": document.uri,
            "diagnostics": [{
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": 0, "character": 3 }
                },
                "severity": 1,
                "message": format!("the server has {} bytes", document.text.len())
            }]
        }
    });
    write(output, &notification);
}

/// Writes one message to the output.
fn write(output: &mut impl Write, message: &Value) {
    let Ok(text) = serde_json::to_string(message) else {
        return;
    };
    let _ = output.write_all(&serialize(&text, Framing::ContentLength));
    let _ = output.flush();
}
