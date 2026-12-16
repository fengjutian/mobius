//! A debug adapter that is not real, for the tests of the client.
//!
//! It speaks the protocol over its standard input and output, keeps the
//! breakpoints it is told about, and answers with what a test needs:
//!
//! - `initialize` says what the adapter can do, and then that it is ready;
//! - `setBreakpoints` answers with the breakpoints that were asked for;
//! - `launch` starts the program, and `configurationDone` says that
//!   everything is set up; the program begins when both of them have been
//!   said, the way a real adapter does it;
//! - `stackTrace` answers with three frames, `scopes` with one group of
//!   variables, and `variables` with two variables; every frame has
//!   variables of its own, so that the frame the editor asks about can be
//!   told from the answer;
//! - `threads` answers with the two threads of the program, and the program
//!   says that a thread began and that one ended;
//! - `variables` answers with the parts of a variable when the number that
//!   is asked for is one of the parts, and `setVariable` answers with the
//!   new worth of the variable;
//! - `next`, `stepIn` and `stepOut` stop the program again, `continue` lets
//!   it run on, and `terminate` ends the session.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

use mobius_dap::framing::{FrameReader, Framing, serialize};
use serde_json::{Value, json};

fn main() {
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut output = std::io::stdout();
    let mut frames = FrameReader::content_length();
    let mut chunk = [0u8; 8192];
    let mut adapter = Adapter::default();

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
            adapter.handle(&message, &mut output);
        }
    }
}

/// The adapter, and what it knows about the program that is being debugged.
#[derive(Default)]
struct Adapter {
    /// The number of the next message the adapter sends.
    seq: i64,
    /// The file the breakpoints are in.
    path: Option<String>,
    /// The lines the breakpoints are on.
    lines: Vec<u32>,
    /// The condition of every breakpoint, by the line it is on.
    ///
    /// The adapter does not work the condition out: it only says what it was
    /// told, so that the editor can be checked against the protocol.
    conditions: BTreeMap<u32, String>,
    /// How many times every breakpoint has to be reached before the program
    /// stops there, by the line it is on.
    ///
    /// Like the condition, it is only said back: the adapter of the tests
    /// does not count anything.
    hit_conditions: BTreeMap<u32, String>,
    /// Whether the program was asked to start.
    launched: bool,
    /// Whether everything was set up.
    configured: bool,
    /// Whether the program has begun.
    started: bool,
}

impl Adapter {
    /// Answers one message of the editor.
    fn handle(&mut self, message: &Value, output: &mut impl Write) {
        let command = message
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if command.is_empty() {
            // Not a request of the editor: nothing to answer.
            return;
        }
        let seq = message
            .get("seq")
            .and_then(Value::as_i64)
            .unwrap_or_default();

        match command {
            "initialize" => {
                self.answer(
                    output,
                    seq,
                    json!({
                        "capabilities": {
                            "supportsConfigurationDoneRequest": true,
                            "exceptionBreakpointFilters": [
                                { "filter": "uncaught", "label": "Uncaught Exceptions", "default": true },
                                { "filter": "caught", "label": "Caught Exceptions" }
                            ]
                        }
                    }),
                );
                // The adapter is ready for the breakpoints.
                self.event(output, "initialized", json!({}));
            }
            "setExceptionBreakpoints" => {
                // The adapter says back which exceptions it was told to
                // stop on: the editor has to send the names it picked.
                self.answer(output, seq, json!({}));
                let filters = message
                    .get("arguments")
                    .and_then(|arguments| arguments.get("filters"))
                    .and_then(Value::as_array)
                    .map(|filters| {
                        filters
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<&str>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                self.event(
                    output,
                    "output",
                    json!({ "category": "console", "output": format!("异常断点：{filters}") }),
                );
            }
            "setFunctionBreakpoints" => {
                self.answer(output, seq, json!({}));
                let names = message
                    .get("arguments")
                    .and_then(|arguments| arguments.get("breakpoints"))
                    .and_then(Value::as_array)
                    .map(|breakpoints| {
                        breakpoints
                            .iter()
                            .filter_map(|one| one.get("name").and_then(Value::as_str))
                            .collect::<Vec<&str>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                self.event(
                    output,
                    "output",
                    json!({ "category": "console", "output": format!("函数断点：{names}") }),
                );
            }
            "setDataBreakpoints" => {
                self.answer(output, seq, json!({}));
                let names = message
                    .get("arguments")
                    .and_then(|arguments| arguments.get("breakpoints"))
                    .and_then(Value::as_array)
                    .map(|breakpoints| {
                        breakpoints
                            .iter()
                            .filter_map(|one| one.get("dataId").and_then(Value::as_str))
                            .collect::<Vec<&str>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                self.event(
                    output,
                    "output",
                    json!({ "category": "console", "output": format!("数据断点：{names}") }),
                );
            }
            "restart" => {
                self.answer(output, seq, json!({}));
                self.event(
                    output,
                    "output",
                    json!({ "category": "console", "output": "重新开始" }),
                );
            }
            "setBreakpoints" => {
                // The adapter keeps the breakpoints, so that it knows where
                // the program is to stop.
                self.path = source_path(message);
                self.lines = breakpoint_lines(message);
                self.conditions = breakpoint_conditions(message);
                self.hit_conditions = breakpoint_hit_conditions(message);
                let breakpoints: Vec<Value> = self
                    .lines
                    .iter()
                    .enumerate()
                    .map(|(index, line)| {
                        let mut breakpoint =
                            json!({ "id": index + 1, "verified": true, "line": line });
                        // What the breakpoint was told is said back, so that
                        // the editor can be checked against the protocol.
                        let mut said = Vec::new();
                        if let Some(condition) = self.conditions.get(line) {
                            said.push(format!("条件：{condition}"));
                        }
                        if let Some(hit_condition) = self.hit_conditions.get(line) {
                            said.push(format!("第 {hit_condition} 次才停"));
                        }
                        if !said.is_empty() {
                            breakpoint["message"] = json!(said.join("，"));
                        }
                        breakpoint
                    })
                    .collect();
                let body = json!({ "breakpoints": breakpoints });
                self.answer(output, seq, body);
            }
            "configurationDone" => {
                self.answer(output, seq, json!({}));
                self.configured = true;
                self.start_the_program(output);
            }
            "launch" => {
                self.answer(output, seq, json!({}));
                self.launched = true;
                self.start_the_program(output);
            }
            "stackTrace" => {
                // The program stopped at the first breakpoint that was set.
                let line = self.lines.first().copied().unwrap_or(1);
                let path = self.path.clone().unwrap_or_else(|| "main.rs".to_owned());
                // The stack has more than one frame: the editor shows the
                // whole stack, and the person may pick any frame of it.
                //
                // The second frame is in another file of the same project:
                // the editor has to be able to open the file of a frame.
                let caller = caller_path(&path);
                let frames = [
                    (1, "main", line, path.clone()),
                    (2, "helper", line.saturating_sub(1).max(1), caller),
                    (3, "outer", line.saturating_sub(2).max(1), path.clone()),
                ];
                let stack: Vec<Value> = frames
                    .iter()
                    .map(|(id, name, line, path)| {
                        json!({
                            "id": id,
                            "name": name,
                            "line": line,
                            "column": 1,
                            "source": { "path": path },
                        })
                    })
                    .collect();
                let body = json!({
                    "stackFrames": stack,
                    "totalFrames": frames.len(),
                });
                self.answer(output, seq, body);
            }
            "scopes" => {
                // The number of the group of variables says which frame the
                // variables belong to: the editor asks for the group of the
                // frame it is showing.
                let frame_id = message
                    .get("arguments")
                    .and_then(|arguments| arguments.get("frameId"))
                    .and_then(Value::as_i64)
                    .unwrap_or(1);
                let body = json!({
                    "scopes": [{
                        "name": "Locals",
                        "variablesReference": 100 + frame_id,
                        "expensive": false,
                    }],
                });
                self.answer(output, seq, body);
            }
            "variables" => {
                // Every frame has variables of its own: the number of the
                // group says which frame they belong to.
                let reference = message
                    .get("arguments")
                    .and_then(|arguments| arguments.get("variablesReference"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let body = match reference {
                    // The parts of the struct of the locals. One of the
                    // parts is a struct itself, so that the parts of the
                    // parts can be asked for too, and the others have
                    // nothing under them.
                    200 => json!({
                        "variables": [
                            {
                                "name": "x",
                                "value": "1",
                                "type": "i32",
                                "variablesReference": 0,
                            },
                            {
                                "name": "y",
                                "value": "2",
                                "type": "i32",
                                "variablesReference": 0,
                            },
                            {
                                "name": "origin",
                                "value": "(0, 0)",
                                "type": "Point",
                                "variablesReference": 300,
                            },
                        ],
                    }),
                    300 => json!({
                        "variables": [
                            {
                                "name": "x",
                                "value": "0",
                                "type": "i32",
                                "variablesReference": 0,
                            },
                            {
                                "name": "y",
                                "value": "0",
                                "type": "i32",
                                "variablesReference": 0,
                            },
                        ],
                    }),
                    _ => json!({ "variables": locals(reference) }),
                };
                self.answer(output, seq, body);
            }
            "setVariable" => {
                // The adapter looks at what it is told: a variable without a
                // name, without a worth or without a group is refused, so
                // that the contract can be checked — the editor has to send
                // all three.
                let arguments = message.get("arguments");
                let name = arguments
                    .and_then(|arguments| arguments.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if name.is_empty() {
                    self.failure(output, seq, "the name of the variable is missing");
                    return;
                }
                let Some(value) = arguments
                    .and_then(|arguments| arguments.get("value"))
                    .and_then(Value::as_str)
                else {
                    self.failure(output, seq, "the worth of the variable is missing");
                    return;
                };
                if arguments
                    .and_then(|arguments| arguments.get("variablesReference"))
                    .and_then(Value::as_i64)
                    .is_none()
                {
                    self.failure(output, seq, "the group of the variable is missing");
                    return;
                }
                let body = json!({
                    "value": value,
                    "type": "i32",
                    "variablesReference": 0,
                });
                self.answer(output, seq, body);
            }
            "threads" => {
                // The program runs in one thread and has a worker that
                // does something else.
                let body = json!({
                    "threads": [
                        { "id": 1, "name": "Main Thread" },
                        { "id": 2, "name": "Worker" },
                    ],
                });
                self.answer(output, seq, body);
            }
            "completions" => {
                // The names that are in scope are the adapter's business: it
                // is the one that knows the language of the program. The
                // adapter of the tests offers the names of the frame, and it
                // says where the word that is to be replaced is — the way a
                // real adapter does.
                //
                // Two things have to be said with the question, and a real
                // adapter says no without them: the place of the caret and
                // the frame the names are asked about.
                let arguments = message.get("arguments");
                let text = arguments
                    .and_then(|arguments| arguments.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let Some(column) = arguments
                    .and_then(|arguments| arguments.get("column"))
                    .and_then(Value::as_i64)
                else {
                    self.failure(output, seq, "the place of the caret is missing");
                    return;
                };
                if arguments
                    .and_then(|arguments| arguments.get("frameId"))
                    .and_then(Value::as_i64)
                    .is_none()
                {
                    self.failure(output, seq, "the frame of the names is missing");
                    return;
                }
                let (word, start) = word_before_the_caret(text, column);
                let targets: Vec<Value> = NAMES
                    .iter()
                    .filter(|name| name.starts_with(&word))
                    .map(|name| {
                        json!({
                            "label": name,
                            "type": "field",
                            "start": start,
                            "length": word.len(),
                        })
                    })
                    .collect();
                let body = json!({ "targets": targets });
                self.answer(output, seq, body);
            }
            "evaluate" => {
                // The adapter does not really work the expression out: it
                // says a worth that is always the same. What it does look
                // at is the expression: an empty one is refused, so that the
                // contract can be checked — the editor has to send the
                // expression the person wrote.
                let expression = message
                    .get("arguments")
                    .and_then(|arguments| arguments.get("expression"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if expression.trim().is_empty() {
                    self.failure(output, seq, "the expression is empty");
                    return;
                }
                let body = json!({
                    "result": "42",
                    "type": "i32",
                    "variablesReference": 0,
                });
                self.answer(output, seq, body);
            }
            "next" | "stepIn" | "stepOut" => {
                self.answer(output, seq, json!({}));
                self.event(
                    output,
                    "stopped",
                    json!({
                        "reason": "step",
                        "threadId": 1,
                        "allThreadsStopped": true,
                    }),
                );
            }
            "continue" => {
                self.answer(output, seq, json!({}));
                self.event(output, "continued", json!({ "threadId": 1 }));
            }
            "terminate" => {
                self.answer(output, seq, json!({}));
                // The worker ends with the program: the editor has to hear
                // that the thread is gone.
                self.event(
                    output,
                    "thread",
                    json!({ "reason": "exited", "threadId": 2 }),
                );
                self.event(output, "terminated", json!({}));
            }
            _ => {
                // Every other request fails, and says why.
                self.failure(
                    output,
                    seq,
                    &format!("the adapter does not know the command {command}"),
                );
            }
        }
    }

    /// Starts the program, when everything that has to be said was said.
    ///
    /// The program begins when the editor has started it and has said that
    /// everything is set up. The order of the two does not matter: a real
    /// adapter waits for the setup, and debugpy waits for the program to be
    /// named.
    fn start_the_program(&mut self, output: &mut impl Write) {
        if self.started || !self.launched || !self.configured {
            return;
        }
        self.started = true;
        // The thread the program runs in begins with the program.
        self.event(
            output,
            "thread",
            json!({ "reason": "started", "threadId": 1 }),
        );
        self.event(
            output,
            "output",
            json!({ "category": "stdout", "output": "the program started\n" }),
        );
        self.event(
            output,
            "stopped",
            json!({
                "reason": "breakpoint",
                "threadId": 1,
                "allThreadsStopped": true,
            }),
        );
    }

    /// Answers a request of the editor.
    fn answer(&mut self, output: &mut impl Write, request_seq: i64, body: Value) {
        let message = json!({
            "seq": self.next_seq(),
            "type": "response",
            "request_seq": request_seq,
            "success": true,
            "body": body,
        });
        write(output, &message);
    }

    /// Says that a request of the editor could not be done.
    fn failure(&mut self, output: &mut impl Write, request_seq: i64, message: &str) {
        let message = json!({
            "seq": self.next_seq(),
            "type": "response",
            "request_seq": request_seq,
            "success": false,
            "message": message,
        });
        write(output, &message);
    }

    /// Says that something happened.
    fn event(&mut self, output: &mut impl Write, name: &str, body: Value) {
        let message = json!({
            "seq": self.next_seq(),
            "type": "event",
            "event": name,
            "body": body,
        });
        write(output, &message);
    }

    /// The number of the next message the adapter sends.
    fn next_seq(&mut self) -> i64 {
        self.seq += 1;
        self.seq
    }
}

/// The names the adapter of the tests offers for the console.
const NAMES: &[&str] = &["total", "count", "name", "print"];

/// The variables of a group of variables.
///
/// The second frame has a struct among its variables, so that the editor
/// can be checked against the protocol of the parts: the parts of a struct
/// are asked for by the number that comes with it.
fn locals(reference: i64) -> Vec<Value> {
    let (first, second) = match reference {
        102 => ("total", "6"),
        103 => ("depth", "2"),
        _ => ("count", "3"),
    };
    let mut variables = vec![
        json!({
            "name": first,
            "value": second,
            "type": "i32",
            "variablesReference": 0,
        }),
        json!({
            "name": "name",
            "value": "greeting",
            "type": "&str",
            "variablesReference": 0,
        }),
    ];
    if reference == 102 {
        variables.push(json!({
            "name": "point",
            "value": "(1, 2)",
            "type": "Point",
            "variablesReference": 200,
        }));
    }
    variables
}

/// The word before the caret, and where it begins.
///
/// The caret is counted from one, as the editor said in the hello: the text
/// before the caret is one character shorter than the number.
fn word_before_the_caret(text: &str, column: i64) -> (String, usize) {
    let column = column.max(1) as usize;
    let end = column.saturating_sub(1).min(text.len());
    let before = &text[..end];
    let start = before
        .char_indices()
        .rev()
        .find(|(_, character)| !is_part_of_a_word(*character))
        .map(|(index, character)| index + character.len_utf8())
        .unwrap_or(0);
    (before[start..].to_owned(), start)
}

/// Whether a character is part of a word.
fn is_part_of_a_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// The file the breakpoints of a request are in.
fn source_path(message: &Value) -> Option<String> {
    message
        .get("arguments")
        .and_then(|arguments| arguments.get("source"))
        .and_then(|source| source.get("path"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// The lines the breakpoints of a request are on.
fn breakpoint_lines(message: &Value) -> Vec<u32> {
    let Some(arguments) = message.get("arguments") else {
        return Vec::new();
    };
    let lines: Vec<u32> = arguments
        .get("breakpoints")
        .and_then(Value::as_array)
        .map(|breakpoints| {
            breakpoints
                .iter()
                .filter_map(|breakpoint| breakpoint.get("line").and_then(Value::as_u64))
                .map(|line| line as u32)
                .collect()
        })
        .unwrap_or_default();
    if !lines.is_empty() {
        return lines;
    }
    // The editor may send the lines on their own.
    arguments
        .get("lines")
        .and_then(Value::as_array)
        .map(|lines| {
            lines
                .iter()
                .filter_map(Value::as_u64)
                .map(|line| line as u32)
                .collect()
        })
        .unwrap_or_default()
}

/// The condition of every breakpoint of a request, by the line it is on.
fn breakpoint_conditions(message: &Value) -> BTreeMap<u32, String> {
    breakpoint_text_of(message, "condition")
}

/// The hit condition of every breakpoint of a request, by the line it is on.
fn breakpoint_hit_conditions(message: &Value) -> BTreeMap<u32, String> {
    breakpoint_text_of(message, "hitCondition")
}

/// One text of every breakpoint of a request, by the line it is on.
fn breakpoint_text_of(message: &Value, name: &str) -> BTreeMap<u32, String> {
    let Some(arguments) = message.get("arguments") else {
        return BTreeMap::new();
    };
    arguments
        .get("breakpoints")
        .and_then(Value::as_array)
        .map(|breakpoints| {
            breakpoints
                .iter()
                .filter_map(|breakpoint| {
                    let line = breakpoint.get("line").and_then(Value::as_u64)? as u32;
                    let text = breakpoint.get(name).and_then(Value::as_str)?.to_owned();
                    Some((line, text))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The file of the caller of a frame.
///
/// The caller is in another file of the same project: the editor has to be
/// able to open the file of a frame, and a file that is not there says
/// nothing about the stack.
///
/// The folder of the path is cut off with the rules of the machine: a path
/// that is cut at a slash is cut in the wrong place on a machine whose
/// paths do not have slashes, and the editor is then given a name and no
/// folder, and it opens nothing.
fn caller_path(path: &str) -> String {
    match Path::new(path).parent() {
        Some(folder) => folder.join("helper.rs").to_string_lossy().into_owned(),
        None => "helper.rs".to_owned(),
    }
}

/// Writes one message to the output.
fn write(output: &mut impl Write, message: &Value) {
    let Ok(text) = serde_json::to_string(message) else {
        return;
    };
    let _ = output.write_all(&serialize(&text, Framing::ContentLength));
    let _ = output.flush();
}
