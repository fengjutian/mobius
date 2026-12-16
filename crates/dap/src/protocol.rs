//! The shapes of the Debug Adapter Protocol.
//!
//! Only the parts the editor needs are here: the breakpoints, the threads,
//! the frames of the stack, the groups of variables and the variables
//! themselves. The rest of the protocol is the adapter's business.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A breakpoint as the adapter is told about it.
///
/// The line the program is to stop at, what has to be true for it to stop
/// there, and how many times the line has to be reached before it stops.
///
/// A breakpoint without a condition stops the program every time it comes to
/// that line. A breakpoint with a hit condition stops it the Nth time it comes
/// to that line.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BreakpointRequest {
    /// The line the program is to stop at.
    pub line: u32,
    /// The condition that has to be true for the program to stop there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    /// How many times the line has to be reached before the program stops there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
    /// The message that is written down when the program comes to that line.
    ///
    /// A breakpoint with a message is a **log point**: the program does not
    /// stop there, the adapter writes the message down and goes on. It is
    /// the way VS Code does it too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_message: Option<String>,
}

impl BreakpointRequest {
    /// A breakpoint that stops the program every time it comes to that line.
    pub fn every_time(line: u32) -> Self {
        BreakpointRequest {
            line,
            condition: None,
            hit_condition: None,
            log_message: None,
        }
    }
}

/// What the adapter is told when the program starts.
///
/// The adapter needs to know what to start and where to start it. Some
/// adapters want more than that: the fields that belong to the adapter alone
/// go into `extra`, and they are put into the request as they are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaunchRequest {
    /// The program that is to be debugged.
    pub program: String,
    /// The arguments of the program.
    pub args: Vec<String>,
    /// The folder the program is started in.
    ///
    /// Without it the adapter decides, and the program may look for its own
    /// files somewhere else than where it is.
    pub cwd: Option<String>,
    /// The kind of the debugger: `node`, `python`.
    ///
    /// It is the `type` that VS Code writes in `launch.json`, and it is the
    /// name the adapter is chosen by.
    pub kind: Option<String>,
    /// The fields that belong to the adapter alone.
    pub extra: BTreeMap<String, Value>,
}

impl LaunchRequest {
    /// A request for one program.
    pub fn new(program: impl Into<String>) -> Self {
        LaunchRequest {
            program: program.into(),
            ..Default::default()
        }
    }

    /// Starts the program in a folder.
    pub fn in_folder(mut self, cwd: impl Into<String>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    /// Adds a field that belongs to the adapter alone.
    ///
    /// The field is put into the request as it is: the editor does not know
    /// what every adapter wants, and it says what it wants.
    pub fn with(mut self, name: impl Into<String>, value: Value) -> Self {
        self.extra.insert(name.into(), value);
        self
    }

    /// The request as the adapter is to receive it.
    pub fn to_arguments(&self) -> Value {
        let mut arguments = json!({
            "program": self.program,
            "args": self.args,
            "stopOnEntry": false,
        });
        if let Some(cwd) = &self.cwd {
            arguments["cwd"] = json!(cwd);
        }
        if let Some(kind) = &self.kind {
            arguments["type"] = json!(kind);
        }
        for (name, value) in &self.extra {
            arguments[name] = value.clone();
        }
        arguments
    }
}

/// A file of the program that is being debugged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// The path of the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The name of the file, when the path alone is not enough.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A breakpoint the editor asks the adapter for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceBreakpoint {
    /// The line the program is to stop at.
    pub line: u32,
    /// The file the line is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    /// The condition that has to be true for the program to stop here.
    ///
    /// A breakpoint without a condition stops the program every time it
    /// comes to that line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    /// How many times the line has to be reached before the program stops here.
    ///
    /// `3` means that the program stops the third time it comes to that line.
    /// This is the adapter's business: the editor only says what the person
    /// asked for.
    #[serde(rename = "hitCondition", skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
    /// The message that is written down when the program comes to that line.
    ///
    /// A breakpoint with a message is a **log point**: the program does not
    /// stop there, the adapter writes the message down and goes on.
    #[serde(rename = "logMessage", skip_serializing_if = "Option::is_none")]
    pub log_message: Option<String>,
}

/// One way of catching exceptions, as the adapter says it.
///
/// The adapter says in its answer to `initialize` which exceptions it can
/// catch and what they are called. The person picks the ones the program is
/// to stop on, and the editor tells the adapter with
/// `setExceptionBreakpoints`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExceptionFilter {
    /// The name the adapter knows the filter by.
    ///
    /// This is the name that goes into the request.
    #[serde(default)]
    pub filter: String,
    /// The name a person reads.
    #[serde(default)]
    pub label: String,
    /// What the filter is about, said under its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Whether the filter is on to begin with.
    #[serde(default)]
    pub default: bool,
    /// Whether a condition may be given for this filter.
    #[serde(default, rename = "supportsCondition")]
    pub supports_condition: bool,
}

/// The ways of catching exceptions that the adapter offers.
///
/// The adapter says them in its answer to the hello: it is the one that
/// knows which exceptions it can catch. An adapter that says nothing has
/// no exceptions to catch.
pub fn the_exception_filters_of(hello: &Value) -> Vec<ExceptionFilter> {
    let Some(list) = hello
        .get("capabilities")
        .and_then(|capabilities| capabilities.get("exceptionBreakpointFilters"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|one| serde_json::from_value(one.clone()).ok())
        .filter(|filter: &ExceptionFilter| !filter.filter.is_empty())
        .collect()
}

/// A function the program is to stop in.
///
/// It is not a line in a file: the adapter knows the name of the function
/// and stops when it comes to it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FunctionBreakpoint {
    /// The name of the function.
    pub name: String,
    /// The condition that has to be true for the program to stop there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    /// How many times the function has to be reached before it stops there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
}

/// A variable the program is to stop at when it changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct DataBreakpoint {
    /// The name the adapter gave the variable.
    #[serde(rename = "dataId")]
    pub data_id: String,
    /// When the program stops there: when it is read, when it is written,
    /// or both.
    #[serde(rename = "accessType", skip_serializing_if = "Option::is_none")]
    pub access_type: Option<String>,
    /// The condition that has to be true for the program to stop there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    /// How many times it has to change before the program stops there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
}

/// A breakpoint the adapter says it has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Breakpoint {
    /// The number the adapter gave the breakpoint.
    #[serde(default)]
    pub id: Option<i64>,
    /// Whether the breakpoint really is where it was asked to be.
    #[serde(default)]
    pub verified: bool,
    /// The line the breakpoint ended up on.
    #[serde(default)]
    pub line: Option<u32>,
    /// The file the breakpoint is in.
    #[serde(default)]
    pub source: Option<Source>,
    /// What the adapter says about it.
    #[serde(default)]
    pub message: Option<String>,
    /// How many times the breakpoint has been hit.
    ///
    /// The adapter says it only when it wants to; the editor counts the hits
    /// by itself when the adapter does not.
    #[serde(rename = "hitCount", default)]
    pub hit_count: Option<u64>,
}

/// One thread of the program that is being debugged.
///
/// The number of the thread is what the stack, the steps and the variables
/// are asked for by: the frames of one thread are not the frames of
/// another.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    /// The number the thread is asked for by.
    pub id: i64,
    /// The name of the thread, as the adapter says it.
    ///
    /// The name is empty when the adapter says nothing about it: a thread
    /// without a name is still a thread.
    #[serde(default)]
    pub name: String,
}

impl Thread {
    /// The thread in one line, the way the panel shows it.
    ///
    /// The name says what the thread is and the number says which one it
    /// is: two threads may carry the same name.
    pub fn line(&self) -> String {
        if self.name.is_empty() {
            format!("线程 {}", self.id)
        } else {
            format!("{} ({})", self.name, self.id)
        }
    }
}

/// One frame of the stack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackFrame {
    /// The number the frames of the variables are asked for by.
    pub id: i64,
    /// The name of the function of the frame.
    #[serde(default)]
    pub name: String,
    /// The line the frame is on.
    #[serde(default)]
    pub line: Option<u32>,
    /// The column the frame is on.
    #[serde(default)]
    pub column: Option<u32>,
    /// The file the frame is in.
    #[serde(default)]
    pub source: Option<Source>,
}

impl StackFrame {
    /// The name of the file the frame is in, when the adapter says it.
    ///
    /// The path of the file is long and says nothing that the name does not
    /// say: only the last part of it is of use in a panel.
    pub fn file_name(&self) -> Option<&str> {
        let source = self.source.as_ref()?;
        if let Some(path) = source.path.as_deref() {
            // The path may be a path of Windows or one of another system.
            let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
            if !name.is_empty() {
                return Some(name);
            }
        }
        source.name.as_deref().filter(|name| !name.is_empty())
    }

    /// The frame in one line, the way the panel shows it.
    ///
    /// The line says the function, the file and the line of the program: the
    /// three things that say where the program is.
    pub fn line(&self) -> String {
        let name = if self.name.is_empty() {
            "?"
        } else {
            self.name.as_str()
        };
        match (self.file_name(), self.line) {
            (Some(file), Some(line)) => format!("{name}() at {file}:{line}"),
            (Some(file), None) => format!("{name}() at {file}"),
            (None, Some(line)) => format!("{name}() at line {line}"),
            (None, None) => format!("{name}()"),
        }
    }
}

/// A group of variables.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    /// The name of the group.
    pub name: String,
    /// The number the variables of the group are asked for by.
    ///
    /// The protocol writes the number as `variablesReference`: without that
    /// name the number is read as zero, and the editor asks the adapter for
    /// the variables of a group that does not exist.
    #[serde(rename = "variablesReference", default)]
    pub variables_reference: i64,
    /// Whether the variables of the group are expensive to ask for.
    #[serde(default)]
    pub expensive: bool,
}

/// One variable of a frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    /// The name of the variable.
    pub name: String,
    /// The value of the variable, as the adapter says it.
    #[serde(default)]
    pub value: String,
    /// The type of the variable, when the adapter says it.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    /// The number the children of the variable are asked for by.
    #[serde(rename = "variablesReference", default)]
    pub variables_reference: i64,
}

/// The answer of the adapter to an expression that was written.
///
/// The adapter is the one that knows the language of the program: the
/// expression `count + 1` means what it means there, not here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluateResult {
    /// What the expression is worth, as the adapter says it.
    #[serde(default)]
    pub result: String,
    /// The type of the value, when the adapter says it.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    /// The number the children of the value are asked for by.
    #[serde(rename = "variablesReference", default)]
    pub variables_reference: i64,
}

impl EvaluateResult {
    /// The value in one line, the way the panel shows it.
    pub fn line(&self, expression: &str) -> String {
        match self.type_.as_ref() {
            Some(kind) => format!("{expression}: {kind} = {}", self.result),
            None => format!("{expression} = {}", self.result),
        }
    }
}

impl Variable {
    /// Whether the variable has parts that can be asked for.
    ///
    /// The number the parts are asked for by is the only way to know: a
    /// panel that shows an arrow on every variable asks the adapter about
    /// the leaves it cannot answer, and the leaves look like a mistake.
    pub fn has_children(&self) -> bool {
        self.variables_reference != 0
    }

    /// The variable in one line, the way the panel shows it.
    pub fn line(&self) -> String {
        match self.type_.as_ref() {
            Some(kind) => format!("{}: {} = {}", self.name, kind, self.value),
            None => format!("{} = {}", self.name, self.value),
        }
    }
}

/// The parts of a variable.
///
/// The parts of a variable are the fields of a struct, the items of a
/// list: the adapter gives every variable the number its parts are asked
/// for by, and the parts are asked for with the same request as the
/// variables of a group.
///
/// The parts carry the frame they belong to and the number they were asked
/// for by: the parts of one variable are not the parts of another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Children {
    /// The frame the parts belong to.
    pub frame_id: i64,
    /// The number the parts were asked for by.
    pub reference: i64,
    /// The parts themselves.
    pub variables: Vec<Variable>,
}

/// The answer of the adapter to a variable that was set.
///
/// The adapter is the one that knows what a variable may be worth: the
/// worth that is asked for is not always the worth that is given back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetVariableResult {
    /// The new worth of the variable, as the adapter says it.
    #[serde(default)]
    pub value: String,
    /// The type of the new worth, when the adapter says it.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    /// The number the children of the new worth are asked for by.
    #[serde(rename = "variablesReference", default)]
    pub variables_reference: i64,
}

/// One completion the adapter offers for the debug console.
///
/// The names that are in scope are the adapter's business: it is the one that
/// knows the language of the program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletionItem {
    /// The name of the thing that is offered.
    pub label: String,
    /// The text to put into the line, when the adapter says something else
    /// than the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// What kind of thing it is: `function`, `field`, `class`, `keyword`.
    ///
    /// The protocol writes the kind under the name `type`, and `type` is a
    /// word Rust gives to something else: the field is called `kind` here and
    /// is written out under the name of the protocol.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Where the word that is to be replaced begins, counted from the start of
    /// the text that was asked about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u32>,
    /// How long the word that is to be replaced is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<u32>,
}

impl CompletionItem {
    /// The text that goes into the line when the item is picked.
    ///
    /// Most adapters say nothing but the name, and then the name is what goes
    /// in.
    pub fn insert_text(&self) -> &str {
        self.text.as_deref().unwrap_or(self.label.as_str())
    }

    /// The word that is to be replaced: where it begins and how long it is.
    ///
    /// Nothing means the adapter did not say, and the editor has to work the
    /// word out itself.
    pub fn replaced_word(&self) -> Option<(u32, u32)> {
        match (self.start, self.length) {
            (Some(start), Some(length)) => Some((start, length)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variable_is_read_with_its_type() {
        let variable: Variable = serde_json::from_str(
            r#"{"name":"count","value":"3","type":"i32","variablesReference":0}"#,
        )
        .expect("the variable is read");
        assert_eq!(variable.name, "count");
        assert_eq!(variable.value, "3");
        assert_eq!(variable.type_.as_deref(), Some("i32"));
        assert_eq!(variable.line(), "count: i32 = 3");
    }

    #[test]
    fn a_variable_with_parts_is_read_with_the_number_of_them() {
        let variable: Variable = serde_json::from_str(
            r#"{"name":"point","value":"(1, 2)","type":"Point","variablesReference":300}"#,
        )
        .expect("the variable is read");
        assert!(variable.has_children());
        assert_eq!(variable.variables_reference, 300);
    }

    #[test]
    fn a_variable_without_parts_has_none() {
        let variable: Variable = serde_json::from_str(
            r#"{"name":"count","value":"3","type":"i32","variablesReference":0}"#,
        )
        .expect("the variable is read");
        assert!(!variable.has_children());
    }

    #[test]
    fn a_thread_is_read_with_its_name() {
        let thread: Thread =
            serde_json::from_str(r#"{"id":2,"name":"Worker"}"#).expect("the thread is read");
        assert_eq!(thread.id, 2);
        assert_eq!(thread.name, "Worker");
        assert_eq!(thread.line(), "Worker (2)");
    }

    #[test]
    fn a_thread_without_a_name_still_says_something() {
        let thread: Thread = serde_json::from_str(r#"{"id":3}"#).expect("the thread is read");
        assert_eq!(thread.name, "");
        assert_eq!(thread.line(), "线程 3");
    }

    #[test]
    fn the_new_worth_of_a_variable_that_was_set_is_read() {
        let answer: SetVariableResult =
            serde_json::from_str(r#"{"value":"7","type":"i32","variablesReference":0}"#)
                .expect("the answer is read");
        assert_eq!(answer.value, "7");
        assert_eq!(answer.type_.as_deref(), Some("i32"));
        assert_eq!(answer.variables_reference, 0);
    }

    #[test]
    fn a_variable_without_a_type_still_says_something() {
        let variable: Variable = serde_json::from_str(r#"{"name":"name","value":"greeting"}"#)
            .expect("the variable is read");
        assert_eq!(variable.type_, None);
        assert_eq!(variable.line(), "name = greeting");
    }

    #[test]
    fn a_frame_is_read_with_its_file() {
        let frame: StackFrame = serde_json::from_str(
            r#"{"id":7,"name":"main","line":12,"column":3,"source":{"path":"C:/main.rs"}}"#,
        )
        .expect("the frame is read");
        assert_eq!(frame.id, 7);
        assert_eq!(frame.name, "main");
        assert_eq!(frame.line, Some(12));
        assert_eq!(
            frame
                .source
                .as_ref()
                .and_then(|source| source.path.as_deref()),
            Some("C:/main.rs")
        );
    }

    #[test]
    fn a_frame_is_one_line_with_its_file() {
        let frame: StackFrame = serde_json::from_str(
            r#"{"id":7,"name":"main","line":12,"source":{"path":"C:/work/main.rs"}}"#,
        )
        .expect("the frame is read");
        assert_eq!(frame.file_name(), Some("main.rs"));
        assert_eq!(frame.line(), "main() at main.rs:12");
    }

    #[test]
    fn a_frame_of_windows_keeps_the_name_of_its_file() {
        let frame: StackFrame = serde_json::from_str(
            r#"{"id":8,"name":"helper","line":3,"source":{"path":"C:\\work\\helper.rs"}}"#,
        )
        .expect("the frame is read");
        assert_eq!(frame.file_name(), Some("helper.rs"));
        assert_eq!(frame.line(), "helper() at helper.rs:3");
    }

    #[test]
    fn a_frame_without_a_file_still_says_something() {
        let frame: StackFrame =
            serde_json::from_str(r#"{"id":9,"name":"setup","line":4}"#).expect("the frame is read");
        assert_eq!(frame.file_name(), None);
        assert_eq!(frame.line(), "setup() at line 4");
    }

    #[test]
    fn a_scope_is_read_with_its_number() {
        let scope: Scope =
            serde_json::from_str(r#"{"name":"Locals","variablesReference":10,"expensive":false}"#)
                .expect("the scope is read");
        assert_eq!(scope.name, "Locals");
        assert_eq!(scope.variables_reference, 10);
    }

    #[test]
    fn a_breakpoint_that_was_verified_is_read() {
        let breakpoint: Breakpoint = serde_json::from_str(r#"{"id":3,"verified":true,"line":9}"#)
            .expect("the breakpoint is read");
        assert_eq!(breakpoint.id, Some(3));
        assert!(breakpoint.verified);
        assert_eq!(breakpoint.line, Some(9));
    }

    #[test]
    fn a_breakpoint_with_a_condition_says_it() {
        let breakpoint = SourceBreakpoint {
            line: 9,
            source: None,
            condition: Some("count > 3".to_owned()),
            hit_condition: None,
            log_message: None,
        };
        let json = serde_json::to_value(&breakpoint).expect("the breakpoint is written");
        assert_eq!(json["line"], 9);
        assert_eq!(json["condition"], "count > 3");
    }

    #[test]
    fn a_breakpoint_with_a_hit_condition_says_it() {
        let breakpoint = SourceBreakpoint {
            line: 9,
            source: None,
            condition: None,
            hit_condition: Some("3".to_owned()),
            log_message: None,
        };
        let json = serde_json::to_value(&breakpoint).expect("the breakpoint is written");
        assert_eq!(
            json["hitCondition"], "3",
            "the adapter reads the hit condition under its own name: {json}"
        );
    }

    #[test]
    fn a_breakpoint_without_a_condition_does_not_mention_one() {
        let breakpoint = SourceBreakpoint {
            line: 9,
            source: None,
            condition: None,
            hit_condition: None,
            log_message: None,
        };
        let json = serde_json::to_value(&breakpoint).expect("the breakpoint is written");
        assert!(
            json.get("condition").is_none(),
            "the adapter does not have to read a condition that is not there: {}",
            json
        );
        assert!(
            json.get("hitCondition").is_none(),
            "the adapter does not have to read a hit condition that is not there: {}",
            json
        );
    }

    #[test]
    fn a_breakpoint_that_was_hit_says_how_many_times() {
        let breakpoint: Breakpoint =
            serde_json::from_str(r#"{"id":3,"verified":true,"line":9,"hitCount":7}"#)
                .expect("the breakpoint is read");
        assert_eq!(breakpoint.hit_count, Some(7));
    }

    #[test]
    fn a_breakpoint_that_was_not_hit_does_not_say_a_count() {
        let breakpoint: Breakpoint = serde_json::from_str(r#"{"id":3,"verified":true,"line":9}"#)
            .expect("the breakpoint is read");
        assert_eq!(breakpoint.hit_count, None);
    }

    #[test]
    fn the_ways_of_catching_exceptions_are_read_out_of_the_hello() {
        let hello: Value = serde_json::from_str(
            r#"{
              "capabilities": {
                "exceptionBreakpointFilters": [
                  { "filter": "uncaught", "label": "Uncaught Exceptions", "default": true },
                  { "filter": "caught", "label": "Caught Exceptions" }
                ]
              }
            }"#,
        )
        .expect("the hello is read");
        let filters = the_exception_filters_of(&hello);
        assert_eq!(filters.len(), 2);
        assert_eq!(filters[0].filter, "uncaught");
        assert_eq!(filters[0].label, "Uncaught Exceptions");
        assert!(filters[0].default);
        assert!(!filters[1].default);
    }

    #[test]
    fn an_adapter_that_says_nothing_about_exceptions_has_none() {
        let hello: Value =
            serde_json::from_str(r#"{"capabilities": {}}"#).expect("the hello is read");
        assert!(the_exception_filters_of(&hello).is_empty());
    }

    #[test]
    fn a_breakpoint_with_a_message_is_a_log_point() {
        let mut request = BreakpointRequest::every_time(12);
        request.log_message = Some("到了 {value}".to_owned());
        let text = serde_json::to_string(&request).expect("the request is written");
        assert!(text.contains("到了 {value}"), "{text}");
        // The one that goes to the adapter is the one the protocol names
        // the way it does.
        let breakpoint = SourceBreakpoint {
            line: 12,
            source: None,
            condition: None,
            hit_condition: None,
            log_message: request.log_message.clone(),
        };
        let json = serde_json::to_value(&breakpoint).expect("the breakpoint is written");
        assert_eq!(json["logMessage"], "到了 {value}");
    }

    #[test]
    fn a_breakpoint_without_a_message_says_nothing_about_one() {
        let request = BreakpointRequest::every_time(12);
        let breakpoint = SourceBreakpoint {
            line: 12,
            source: None,
            condition: None,
            hit_condition: None,
            log_message: request.log_message.clone(),
        };
        let json = serde_json::to_value(&breakpoint).expect("the breakpoint is written");
        assert!(
            json.get("logMessage").is_none(),
            "the adapter does not have to read a message that is not there: {json}"
        );
    }

    #[test]
    fn the_answer_to_an_expression_is_read() {
        let answer: EvaluateResult =
            serde_json::from_str(r#"{"result":"42","type":"i32","variablesReference":0}"#)
                .expect("the answer is read");
        assert_eq!(answer.result, "42");
        assert_eq!(answer.type_.as_deref(), Some("i32"));
        assert_eq!(answer.variables_reference, 0);
        assert_eq!(answer.line("count + 1"), "count + 1: i32 = 42");
    }

    #[test]
    fn an_answer_without_a_type_still_says_something() {
        let answer: EvaluateResult =
            serde_json::from_str(r#"{"result":"greeting"}"#).expect("the answer is read");
        assert_eq!(answer.type_, None);
        assert_eq!(answer.line("name"), "name = greeting");
    }

    #[test]
    fn a_launch_says_what_to_start() {
        let request = LaunchRequest::new("C:\\work\\main.py");
        let arguments = request.to_arguments();
        assert_eq!(arguments["program"], "C:\\work\\main.py");
        assert_eq!(arguments["stopOnEntry"], false);
        assert!(
            arguments.get("cwd").is_none(),
            "the folder is only said when it is known: {arguments}"
        );
    }

    #[test]
    fn a_launch_says_the_folder_it_starts_in() {
        let request = LaunchRequest::new("main.py").in_folder("C:\\work");
        let arguments = request.to_arguments();
        assert_eq!(arguments["cwd"], "C:\\work");
    }

    #[test]
    fn a_launch_carries_the_fields_of_the_adapter() {
        let request = LaunchRequest::new("main.py")
            .with("justMyCode", json!(false))
            .with("python", json!("C:\\Python\\python.exe"));
        let arguments = request.to_arguments();
        assert_eq!(arguments["justMyCode"], false);
        assert_eq!(arguments["python"], "C:\\Python\\python.exe");
        // The fields of the editor are still there.
        assert_eq!(arguments["program"], "main.py");
    }

    #[test]
    fn a_launch_says_the_arguments_of_the_program() {
        let mut request = LaunchRequest::new("main.py");
        request.args = vec!["--fast".to_owned(), "in.txt".to_owned()];
        let arguments = request.to_arguments();
        assert_eq!(arguments["args"], json!(["--fast", "in.txt"]));
        assert_eq!(arguments["program"], "main.py", "the program is unchanged");
    }

    #[test]
    fn a_completion_is_read_with_its_kind_and_its_place() {
        let item: CompletionItem =
            serde_json::from_str(r#"{"label":"total","type":"field","start":0,"length":3}"#)
                .expect("the completion is read");
        assert_eq!(item.label, "total");
        assert_eq!(item.kind.as_deref(), Some("field"));
        assert_eq!(item.replaced_word(), Some((0, 3)));
        assert_eq!(item.insert_text(), "total");
    }

    #[test]
    fn a_completion_with_a_text_of_its_own_says_what_goes_in() {
        let item: CompletionItem =
            serde_json::from_str(r#"{"label":"total","text":"total()","type":"function"}"#)
                .expect("the completion is read");
        assert_eq!(item.insert_text(), "total()");
    }

    #[test]
    fn a_completion_that_says_nothing_about_the_word_leaves_it_to_the_editor() {
        let item: CompletionItem =
            serde_json::from_str(r#"{"label":"total"}"#).expect("the completion is read");
        assert_eq!(item.start, None);
        assert_eq!(item.length, None);
        assert_eq!(
            item.replaced_word(),
            None,
            "the editor has to work the word out itself"
        );
    }
    #[test]
    fn the_launch_request_says_the_kind_of_the_debugger() {
        let mut request = LaunchRequest::new("C:/work/main.exe");
        request.kind = Some("one".to_owned());
        let arguments = request.to_arguments();
        assert_eq!(arguments["type"], "one");
    }

    #[test]
    fn a_launch_request_without_a_kind_does_not_say_one() {
        let request = LaunchRequest::new("C:/work/main.exe");
        let arguments = request.to_arguments();
        assert!(arguments.get("type").is_none(), "got {arguments}");
    }
}
