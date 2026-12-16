//! The client for the Debug Adapter Protocol.
//!
//! The client owns one child process — the debug adapter. Requests are
//! written to its stdin, and a background thread reads its stdout, decoding
//! frames and dispatching them:
//!
//! - an event becomes a [`DapEvent`];
//! - a response resolves the request that is waiting for it;
//! - a request from the adapter is answered with an empty result, so the
//!   adapter carries on.
//!
//! The editor's event loop never blocks on the adapter: it drains
//! [`Client::drain_events`] once per frame, and the steps of a debug session
//! are driven from there.
//!
//! Two things the editor has to know are kept by the client itself, because
//! the adapter only says them once in a while:
//!
//! - the threads of the program. The adapter names them, and the editor has
//!   to be able to say which one the program is in, so that the steps it
//!   asks for are about the thread that is stopped;
//! - the parts of a variable. A variable that is a struct carries the number
//!   its parts are asked for by, and the parts are asked for with the same
//!   request as the variables of a group.

pub use mobius_rpc_framing as framing;
pub mod handshake;
pub mod protocol;

use std::{
    collections::HashMap,
    io::{BufReader, Read, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread::JoinHandle,
};

use serde_json::{Value, json};

use crate::framing::{FrameReader, Framing, serialize};
use crate::handshake::Step;
use crate::protocol::{
    Breakpoint, BreakpointRequest, Children, CompletionItem, EvaluateResult, LaunchRequest, Scope,
    SetVariableResult, StackFrame, Thread, Variable,
};

type Wake = Arc<dyn Fn() + Send + Sync>;
type WakeSlot = Arc<Mutex<Option<Wake>>>;

fn notify(slot: &WakeSlot) {
    let callback = slot.lock().expect("the wake lock is not poisoned").clone();
    if let Some(callback) = callback {
        callback();
    }
}

/// Something went wrong while talking to the adapter.
#[derive(Debug, thiserror::Error)]
pub enum DapError {
    #[error("could not start the debug adapter: {0}")]
    Spawn(#[source] std::io::Error),
    #[error("could not write to the debug adapter: {0}")]
    Write(#[source] std::io::Error),
    #[error("the debug adapter closed its output")]
    Closed,
    #[error("the debug adapter reported an error: {message}")]
    Remote { message: String },
    #[error("the debug adapter sent a malformed message: {0}")]
    Protocol(String),
}

/// What the adapter says, in the editor's own words.
#[derive(Clone, Debug, PartialEq)]
pub enum DapEvent {
    /// The adapter is ready for the breakpoints.
    Initialized,
    /// The program stopped.
    Stopped {
        reason: String,
        thread_id: i64,
        all_threads_stopped: bool,
        /// The numbers of the breakpoints the program stopped at.
        ///
        /// These are the numbers the adapter gave the breakpoints when they
        /// were set: the program says which breakpoints it stopped at, and
        /// the editor counts the hits of those and of no other.
        hit_breakpoint_ids: Vec<i64>,
    },
    /// The program is running again.
    Continued { thread_id: i64 },
    /// The adapter said something.
    Output { category: String, text: String },
    /// The adapter says something about one of the breakpoints.
    Breakpoint {
        /// Why the adapter says it: the breakpoint is new, changed or gone.
        reason: String,
        verified: bool,
        line: Option<u32>,
        message: Option<String>,
        /// How many times the breakpoint has been hit.
        ///
        /// The adapter says it only when it wants to; the editor counts the
        /// hits by itself when the adapter does not.
        hit_count: Option<u64>,
    },
    /// The debug session is over.
    Terminated,
    /// The program itself is over.
    Exited { code: i64 },
    /// The adapter went away.
    Disconnected { reason: String },
}

/// Something about a thread of the program.
///
/// This is not one of the events the editor shows: it says that a thread
/// began or ended, and the client keeps track of the threads because of
/// it. The editor is told about it all the same, so that it can read the
/// list of the threads again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadEvent {
    /// Why the adapter says it: the thread began or the thread ended.
    pub reason: ThreadEventReason,
    /// The number of the thread.
    pub thread_id: i64,
}

/// Why the adapter says something about a thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadEventReason {
    /// The thread began.
    Started,
    /// The thread ended.
    Exited,
}

/// How to start the debug adapter.
#[derive(Clone, Debug)]
pub struct AdapterConfig {
    /// The program to run.
    pub program: String,
    /// Its arguments.
    pub args: Vec<String>,
}

impl AdapterConfig {
    pub fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        AdapterConfig {
            program: program.into(),
            args,
        }
    }
}

/// A request that is waiting for its answer.
enum Pending {
    /// The answer of the hello goes back to the caller that asked for it.
    ///
    /// The hello has an answer of its own: the program starts once the
    /// adapter has answered it, and the driver has to know when that was.
    Hello(Sender<Result<Value, DapError>>),
    /// The answer of `setBreakpoints` is the list of the breakpoints that
    /// were placed.
    Breakpoints(Sender<Result<Vec<Breakpoint>, DapError>>),
    /// The answer of `stackTrace` is the list of the frames.
    StackTrace(Sender<Result<Vec<StackFrame>, DapError>>),
    /// The answer of `scopes` is the list of the groups of variables.
    ///
    /// The answer carries the frame the groups belong to: the editor has to
    /// know whose groups these are.
    Scopes {
        /// The frame the groups belong to.
        frame_id: i64,
        /// The channel the answer goes to.
        sender: Sender<Result<(i64, Vec<Scope>), DapError>>,
    },
    /// The answer of `variables` is the list of the variables.
    ///
    /// The answer carries the frame the variables belong to: the request
    /// itself does not say it, and the editor has to know whose variables
    /// it is looking at.
    Variables {
        /// The frame the variables belong to.
        frame_id: i64,
        /// The channel the answer goes to.
        sender: Sender<Result<(i64, Vec<Variable>), DapError>>,
    },
    /// The answer of `variables` for the parts of a variable.
    ///
    /// The answer carries the frame the parts belong to and the number they
    /// were asked for by: the parts of one variable are not the parts of
    /// another, and the editor has to know whose parts they are.
    Children {
        /// The frame the parts belong to.
        frame_id: i64,
        /// The number the parts were asked for by.
        reference: i64,
        /// The channel the answer goes to.
        sender: Sender<Result<Children, DapError>>,
    },
    /// The answer of `threads` is the list of the threads.
    Threads(Sender<Result<Vec<Thread>, DapError>>),
    /// The answer of `setVariable` is the new worth of the variable.
    SetVariable(Sender<Result<SetVariableResult, DapError>>),
    /// The answer of `evaluate` is the worth of the expression.
    Evaluation(Sender<Result<EvaluateResult, DapError>>),
    /// The answer of `evaluate` for a watched expression.
    ///
    /// A watched expression has an answer of its own: the person sees the
    /// worth of the expression next to it, and not in the transcript of the
    /// adapter.
    Watch(Sender<Result<EvaluateResult, DapError>>),
    /// The answer of `completions` is the list of the names that are on offer.
    Completions(Sender<Result<Vec<CompletionItem>, DapError>>),
}

/// What a message of the adapter says.
#[derive(Clone, Debug, PartialEq)]
enum Message {
    /// Something happened.
    Event(DapEvent),
    /// A thread began or ended.
    Thread(ThreadEvent),
    /// The answer of a request of the editor.
    Response {
        seq: i64,
        success: bool,
        body: Value,
        message: Option<String>,
    },
    /// The adapter asks the editor to do something.
    Request { seq: i64, command: String },
}

/// Reads a message of the adapter.
///
/// A message that cannot be read is nothing: the adapter said something the
/// editor does not understand, and that must not stop the session.
fn parse(text: &str) -> Option<Message> {
    let value: Value = serde_json::from_str(text).ok()?;
    match value.get("type")?.as_str()? {
        "event" => parse_event(&value),
        "response" => Some(Message::Response {
            seq: value
                .get("request_seq")
                .and_then(Value::as_i64)
                .unwrap_or_default(),
            success: value
                .get("success")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            body: value.get("body").cloned().unwrap_or(Value::Null),
            message: value
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned),
        }),
        "request" => Some(Message::Request {
            seq: value.get("seq").and_then(Value::as_i64).unwrap_or_default(),
            command: value
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }),
        _ => None,
    }
}

/// Reads an event of the adapter.
///
/// The thread event is kept apart from the others: it is not something the
/// editor shows, and it changes what the client knows about the threads.
fn parse_event(value: &Value) -> Option<Message> {
    if value.get("event")?.as_str()? == "thread" {
        return parse_thread_event(value).map(Message::Thread);
    }
    parse_known_event(value).map(Message::Event)
}

/// Reads an event of the adapter that the editor knows.
///
/// An event of another kind is nothing: the adapter may say many things,
/// and the ones that are not understood must not stop the session.
fn parse_known_event(value: &Value) -> Option<DapEvent> {
    let body = value.get("body");
    let number = |name: &str| {
        body.and_then(|body| body.get(name))
            .and_then(Value::as_i64)
            .unwrap_or_default()
    };
    let text = |name: &str| {
        body.and_then(|body| body.get(name))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    // The breakpoint event carries the breakpoint itself inside the body:
    // `{"reason": "changed", "breakpoint": {…}}`. Reading the fields of the
    // breakpoint at the top of the body finds nothing, and the adapter then
    // says nothing that the person hears.
    let breakpoint = body.and_then(|body| body.get("breakpoint"));
    let break_text = |name: &str| {
        breakpoint
            .and_then(|breakpoint| breakpoint.get(name))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    match value.get("event")?.as_str()? {
        "initialized" => Some(DapEvent::Initialized),
        "stopped" => Some(DapEvent::Stopped {
            reason: text("reason"),
            thread_id: number("threadId"),
            all_threads_stopped: body
                .and_then(|body| body.get("allThreadsStopped"))
                .and_then(Value::as_bool)
                .unwrap_or(true),
            hit_breakpoint_ids: body
                .and_then(|body| body.get("hitBreakpointIds"))
                .and_then(Value::as_array)
                .map(|ids| ids.iter().filter_map(Value::as_i64).collect::<Vec<i64>>())
                .unwrap_or_default(),
        }),
        "continued" => Some(DapEvent::Continued {
            thread_id: number("threadId"),
        }),
        "output" => {
            let category = text("category");
            // The telemetry of the adapter is not for the person: debugpy
            // says what it is and what it does in it, and the panel of the
            // debugger is not the place for that.
            if category == "telemetry" {
                return None;
            }
            Some(DapEvent::Output {
                category,
                text: text("output"),
            })
        }
        "breakpoint" => Some(DapEvent::Breakpoint {
            reason: text("reason"),
            verified: breakpoint
                .and_then(|breakpoint| breakpoint.get("verified"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            line: breakpoint
                .and_then(|breakpoint| breakpoint.get("line"))
                .and_then(Value::as_u64)
                .map(|line| line as u32),
            message: Some(break_text("message")),
            hit_count: breakpoint
                .and_then(|breakpoint| breakpoint.get("hitCount"))
                .and_then(Value::as_u64),
        }),
        "terminated" => Some(DapEvent::Terminated),
        "exited" => Some(DapEvent::Exited {
            code: number("exitCode"),
        }),
        _ => None,
    }
}

/// Reads the event that says a thread began or ended.
///
/// The event without a thread is nothing: a thread that cannot be named is
/// not a thread the editor can ask about. The same goes for a reason that
/// is neither of the two the protocol knows.
fn parse_thread_event(value: &Value) -> Option<ThreadEvent> {
    let body = value.get("body")?;
    let thread_id = body.get("threadId").and_then(Value::as_i64)?;
    let reason = match body.get("reason").and_then(Value::as_str)? {
        "started" => ThreadEventReason::Started,
        "exited" => ThreadEventReason::Exited,
        _ => return None,
    };
    Some(ThreadEvent { reason, thread_id })
}

/// What the client knows about the threads of the program.
///
/// The list is written by the thread that reads the adapter and read by the
/// one that drives the editor, so it is behind a lock. The threads are
/// remembered rather than asked for again: the adapter names them once, and
/// the editor has to know the threads of the program between two stops.
#[derive(Default)]
struct Threads {
    /// Every thread the client has heard of.
    known: Vec<Thread>,
    /// The thread the program is in.
    current: Option<i64>,
}

impl Threads {
    /// Remembers a thread, with the name it has now.
    ///
    /// A thread that is already known keeps its place in the list: the
    /// order of the threads is the order the adapter named them in, and the
    /// panel of the threads shows them in that order.
    fn remember(&mut self, thread: Thread) {
        match self.known.iter_mut().find(|known| known.id == thread.id) {
            Some(known) => {
                // A thread that only says that it began has no name yet:
                // the name it had is better than no name at all.
                if !thread.name.is_empty() {
                    known.name = thread.name;
                }
            }
            None => self.known.push(thread),
        }
    }

    /// Forgets a thread that ended.
    ///
    /// A thread that ended is not a thread of the program any more, and the
    /// program is not in it either.
    fn forget(&mut self, thread_id: i64) {
        self.known.retain(|thread| thread.id != thread_id);
        if self.current == Some(thread_id) {
            self.current = None;
        }
    }

    /// Says that the program is in a thread.
    fn set_current(&mut self, thread_id: i64) {
        self.current = Some(thread_id);
    }
}

/// A connection to a debug adapter.
pub struct Client {
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    next_seq: Arc<Mutex<i64>>,
    pending: Arc<Mutex<HashMap<i64, Pending>>>,
    /// The sending halves of the channels.
    ///
    /// Every request needs a channel of its own kind to answer on, so the
    /// sending half has to be within reach: the reader thread has a copy,
    /// and the client keeps one for the requests it sends.
    senders: Senders,
    events: Receiver<DapEvent>,
    breakpoints: Receiver<Result<Vec<Breakpoint>, DapError>>,
    stack_traces: Receiver<Result<Vec<StackFrame>, DapError>>,
    scopes: Receiver<Result<(i64, Vec<Scope>), DapError>>,
    variables: Receiver<Result<(i64, Vec<Variable>), DapError>>,
    children: Receiver<Result<Children, DapError>>,
    threads: Receiver<Result<Vec<Thread>, DapError>>,
    thread_events: Receiver<ThreadEvent>,
    set_variables: Receiver<Result<SetVariableResult, DapError>>,
    evaluations: Receiver<Result<EvaluateResult, DapError>>,
    /// The answers of the watched expressions.
    ///
    /// A watched expression has an answer of its own: the person sees the
    /// worth of the expression next to it, and not in the transcript of the
    /// adapter.
    watch_evaluations: Receiver<Result<EvaluateResult, DapError>>,
    completions: Receiver<Result<Vec<CompletionItem>, DapError>>,
    /// What the client knows about the threads of the program.
    ///
    /// The reader thread writes into it as the events come in, and the
    /// editor reads from it: the threads are known between two stops, and
    /// the editor asks about them when it draws them.
    thread_state: Arc<Mutex<Threads>>,
    /// Whether the adapter has said that it is ready.
    ready: Arc<AtomicBool>,
    /// Whether the adapter is still there.
    running: Arc<AtomicBool>,
    /// The answer of the hello.
    hello: Receiver<Result<Value, DapError>>,
    reader: Option<JoinHandle<()>>,
    child: Option<Child>,
    /// Wakes the owner after protocol data has been dispatched.
    wake: WakeSlot,
}

/// The channels the reader thread writes to.
#[derive(Clone)]
struct Senders {
    hello: Sender<Result<Value, DapError>>,
    events: Sender<DapEvent>,
    breakpoints: Sender<Result<Vec<Breakpoint>, DapError>>,
    stack_traces: Sender<Result<Vec<StackFrame>, DapError>>,
    scopes: Sender<Result<(i64, Vec<Scope>), DapError>>,
    variables: Sender<Result<(i64, Vec<Variable>), DapError>>,
    children: Sender<Result<Children, DapError>>,
    threads: Sender<Result<Vec<Thread>, DapError>>,
    thread_events: Sender<ThreadEvent>,
    set_variables: Sender<Result<SetVariableResult, DapError>>,
    evaluations: Sender<Result<EvaluateResult, DapError>>,
    watch_evaluations: Sender<Result<EvaluateResult, DapError>>,
    completions: Sender<Result<Vec<CompletionItem>, DapError>>,
    wake: WakeSlot,
}

impl Client {
    /// Starts the debug adapter.
    ///
    /// This returns as soon as the process is up: the session itself is
    /// driven by the editor, one frame at a time.
    pub fn start(config: &AdapterConfig) -> Result<Self, DapError> {
        let mut command = Command::new(&config.program);
        command
            .args(&config.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        let mut child = command.spawn().map_err(DapError::Spawn)?;
        let stdin = Arc::new(Mutex::new(Some(
            child.stdin.take().expect("stdin was piped"),
        )));
        let stdout = child.stdout.take().expect("stdout was piped");

        let (event_sender, events) = channel();
        let (hello_sender, hello) = channel();
        let (breakpoint_sender, breakpoints) = channel();
        let (stack_trace_sender, stack_traces) = channel();
        let (scope_sender, scopes) = channel();
        let (variable_sender, variables) = channel();
        let (child_sender, children) = channel();
        let (thread_sender, threads) = channel();
        let (thread_event_sender, thread_events) = channel();
        let (set_variable_sender, set_variables) = channel();
        let (evaluation_sender, evaluations) = channel();
        let (watch_evaluation_sender, watch_evaluations) = channel();
        let (completion_sender, completions) = channel();
        let wake = Arc::new(Mutex::new(None::<Wake>));
        let senders = Senders {
            hello: hello_sender,
            events: event_sender,
            breakpoints: breakpoint_sender,
            stack_traces: stack_trace_sender,
            scopes: scope_sender,
            variables: variable_sender,
            children: child_sender,
            threads: thread_sender,
            thread_events: thread_event_sender,
            set_variables: set_variable_sender,
            evaluations: evaluation_sender,
            watch_evaluations: watch_evaluation_sender,
            completions: completion_sender,
            wake: Arc::clone(&wake),
        };
        let pending: Arc<Mutex<HashMap<i64, Pending>>> = Arc::new(Mutex::new(HashMap::new()));
        let next_seq = Arc::new(Mutex::new(1));
        let ready = Arc::new(AtomicBool::new(false));
        let running = Arc::new(AtomicBool::new(true));
        let thread_state = Arc::new(Mutex::new(Threads::default()));

        let reader = {
            let pending = Arc::clone(&pending);
            let ready = Arc::clone(&ready);
            let running = Arc::clone(&running);
            let stdin = Arc::clone(&stdin);
            let thread_state = Arc::clone(&thread_state);
            let thread_senders = senders.clone();
            std::thread::spawn(move || {
                read_loop(
                    stdout,
                    stdin,
                    pending,
                    thread_senders,
                    thread_state,
                    ready,
                    running,
                )
            })
        };

        Ok(Client {
            stdin,
            next_seq,
            pending,
            senders,
            events,
            hello,
            breakpoints,
            stack_traces,
            scopes,
            variables,
            children,
            threads,
            thread_events,
            set_variables,
            evaluations,
            watch_evaluations,
            completions,
            thread_state,
            ready,
            running,
            reader: Some(reader),
            child: Some(child),
            wake,
        })
    }

    /// Installs the callback that wakes the owner when adapter data arrives.
    pub fn set_wake(&mut self, wake: Wake) {
        *self.wake.lock().expect("the wake lock is not poisoned") = Some(wake);
    }

    /// Whether the adapter has said that it is ready for the breakpoints.
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }

    /// Whether the adapter is still there.
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Starts the handshake of the protocol.
    ///
    /// The adapter answers with what it can do. The program starts after
    /// that answer, not before: see [`crate::handshake`].
    pub fn initialize(&self) -> Result<(), DapError> {
        self.request(
            "initialize",
            json!({
                "clientID": "codeweaver",
                "adapterID": "codeweaver",
                "pathFormat": "path",
                "linesStartAt1": true,
                "columnsStartAt1": true,
                "supportsVariableType": true,
            }),
            Some(Pending::Hello(self.hello_sender())),
        )
    }

    /// Sends one step of the handshake.
    ///
    /// The order of the steps is the business of [`crate::handshake`]; this
    /// only says what one step means on the wire.
    pub fn send_step(&self, step: &Step) -> Result<(), DapError> {
        match step {
            Step::Initialize => self.initialize(),
            Step::Launch(request) => self.launch(request),
            Step::SetBreakpoints { path, breakpoints } => {
                self.set_breakpoints_with_conditions(path, breakpoints)
            }
            Step::ConfigurationDone => self.configuration_done(),
        }
    }

    /// Tells the adapter where the breakpoints are.
    pub fn set_breakpoints(&self, path: &str, lines: &[u32]) -> Result<(), DapError> {
        let breakpoints: Vec<BreakpointRequest> = lines
            .iter()
            .map(|line| BreakpointRequest::every_time(*line))
            .collect();
        self.set_breakpoints_with_conditions(path, &breakpoints)
    }

    /// Tells the adapter where the breakpoints are, what has to be true for
    /// the program to stop at them, and how many times it has to come to that
    /// line before it stops there.
    ///
    /// A breakpoint without a condition stops the program every time it comes
    /// to that line. A breakpoint with one stops it only when the condition
    /// is true, which is what the adapter has to work out. A breakpoint with
    /// a hit condition stops it the Nth time it comes to that line, which is
    /// also the adapter's business.
    ///
    /// The path is the path of the file on the disk: an adapter reads the
    /// file of the program from there, and an address of the editor
    /// (`file:///...`) is of no use to it.
    pub fn set_breakpoints_with_conditions(
        &self,
        path: &str,
        breakpoints: &[BreakpointRequest],
    ) -> Result<(), DapError> {
        let source_breakpoints: Vec<crate::protocol::SourceBreakpoint> = breakpoints
            .iter()
            .map(|breakpoint| crate::protocol::SourceBreakpoint {
                line: breakpoint.line,
                source: Some(crate::protocol::Source {
                    path: Some(path.to_owned()),
                    name: None,
                }),
                condition: breakpoint.condition.clone(),
                hit_condition: breakpoint.hit_condition.clone(),
                log_message: breakpoint.log_message.clone(),
            })
            .collect();
        let lines: Vec<u32> = breakpoints
            .iter()
            .map(|breakpoint| breakpoint.line)
            .collect();
        self.request(
            "setBreakpoints",
            json!({
                "source": { "path": path },
                "breakpoints": source_breakpoints,
                "lines": lines,
            }),
            Some(Pending::Breakpoints(self.breakpoints_sender())),
        )
    }

    /// Tells the adapter that everything is set up.
    pub fn configuration_done(&self) -> Result<(), DapError> {
        self.request("configurationDone", json!({}), None)
    }

    /// Starts the program.
    pub fn launch(&self, request: &LaunchRequest) -> Result<(), DapError> {
        self.request("launch", request.to_arguments(), None)
    }

    /// Runs one line and does not go into what it calls.
    pub fn next(&self, thread_id: i64) -> Result<(), DapError> {
        self.request("next", json!({ "threadId": thread_id }), None)
    }

    /// Runs one line and goes into what it calls.
    pub fn step_in(&self, thread_id: i64) -> Result<(), DapError> {
        self.request("stepIn", json!({ "threadId": thread_id }), None)
    }

    /// Runs until the frame it is in is over.
    pub fn step_out(&self, thread_id: i64) -> Result<(), DapError> {
        self.request("stepOut", json!({ "threadId": thread_id }), None)
    }

    /// Lets the program run on.
    pub fn continue_(&self, thread_id: i64) -> Result<(), DapError> {
        self.request("continue", json!({ "threadId": thread_id }), None)
    }

    /// Ends the session.
    pub fn terminate(&self) -> Result<(), DapError> {
        self.request("terminate", json!({}), None)
    }

    /// Asks for the frames of the stack.
    pub fn stack_trace(&self, thread_id: i64) -> Result<(), DapError> {
        self.request(
            "stackTrace",
            json!({ "threadId": thread_id, "startFrame": 0, "levels": 20 }),
            Some(Pending::StackTrace(self.stack_trace_sender())),
        )
    }

    /// Asks what threads the program has.
    ///
    /// The answer is the list of the threads with their numbers: the number
    /// is what the stack, the steps and the variables are asked for by.
    ///
    /// The list is asked for again when the program stops: threads begin
    /// and end while the program runs, and the list of the last time is a
    /// list of the past.
    pub fn threads(&self) -> Result<(), DapError> {
        self.request(
            "threads",
            json!({}),
            Some(Pending::Threads(self.threads_sender())),
        )
    }

    /// Asks for the groups of variables of a frame.
    ///
    /// The answer carries the frame the groups belong to: the groups of one
    /// frame are not the groups of another.
    pub fn scopes(&self, frame_id: i64) -> Result<(), DapError> {
        self.request(
            "scopes",
            json!({ "frameId": frame_id }),
            Some(Pending::Scopes {
                frame_id,
                sender: self.scopes_sender(),
            }),
        )
    }

    /// Asks for the variables of a group.
    ///
    /// The frame is not part of the request: the adapter is asked for the
    /// group of variables alone. The editor keeps the frame with the
    /// answer, because the variables of one frame are not the variables of
    /// another.
    pub fn variables(&self, frame_id: i64, reference: i64) -> Result<(), DapError> {
        self.request(
            "variables",
            json!({ "variablesReference": reference }),
            Some(Pending::Variables {
                frame_id,
                sender: self.variables_sender(),
            }),
        )
    }

    /// Asks for the parts of a variable.
    ///
    /// The parts are asked for with the same request as the variables of a
    /// group: the number that comes with a variable says what its parts are
    /// asked for by, and the number is zero when the variable has nothing
    /// under it.
    ///
    /// The frame is not part of the request, and the editor keeps it with
    /// the answer: the parts of one frame are not the parts of another.
    pub fn children(&self, frame_id: i64, reference: i64) -> Result<(), DapError> {
        self.request(
            "variables",
            json!({ "variablesReference": reference }),
            Some(Pending::Children {
                frame_id,
                reference,
                sender: self.children_sender(),
            }),
        )
    }

    /// Asks the adapter what an expression is worth.
    ///
    /// The expression is in the language of the program that is being
    /// debugged: the adapter is the one that knows it.
    pub fn evaluate(&self, expression: &str, frame_id: i64) -> Result<(), DapError> {
        self.evaluate_in(expression, frame_id, "repl")
    }

    /// Asks the adapter what an expression is worth, in a certain place.
    ///
    /// The place says why the question is asked: `repl` for the line of the
    /// console, `watch` for a watched expression, `hover` for the mouse
    /// that is over the text. The adapter may answer differently in each
    /// of them.
    pub fn evaluate_in(
        &self,
        expression: &str,
        frame_id: i64,
        context: &str,
    ) -> Result<(), DapError> {
        self.request(
            "evaluate",
            json!({
                "expression": expression,
                "frameId": frame_id,
                "context": context,
            }),
            Some(Pending::Evaluation(self.evaluations_sender())),
        )
    }

    /// Asks the adapter what a watched expression is worth.
    ///
    /// The answer goes to a channel of its own: the person sees the worth
    /// of the expression next to it, and not in the transcript of the
    /// adapter.
    pub fn evaluate_a_watch(&self, expression: &str, frame_id: i64) -> Result<(), DapError> {
        self.request(
            "evaluate",
            json!({
                "expression": expression,
                "frameId": frame_id,
                "context": "watch",
            }),
            Some(Pending::Watch(self.watch_evaluations_sender())),
        )
    }

    /// Tells the adapter which exceptions the program is to stop on.
    ///
    /// The names are the ones the adapter gave in its answer to the hello:
    /// the editor does not make them up. A filter that is not in the list
    /// is one the adapter does not know.
    pub fn set_exception_breakpoints(&self, filters: &[String]) -> Result<(), DapError> {
        self.request(
            "setExceptionBreakpoints",
            json!({ "filters": filters }),
            None,
        )
    }

    /// Tells the adapter which functions the program is to stop in.
    pub fn set_function_breakpoints(
        &self,
        breakpoints: &[crate::protocol::FunctionBreakpoint],
    ) -> Result<(), DapError> {
        self.request(
            "setFunctionBreakpoints",
            json!({ "breakpoints": breakpoints }),
            None,
        )
    }

    /// Tells the adapter which variables the program is to stop at when
    /// they change.
    pub fn set_data_breakpoints(
        &self,
        breakpoints: &[crate::protocol::DataBreakpoint],
    ) -> Result<(), DapError> {
        self.request(
            "setDataBreakpoints",
            json!({ "breakpoints": breakpoints }),
            None,
        )
    }

    /// Asks the adapter to start the program over.
    ///
    /// The adapter decides what that means: some of them start the program
    /// again, some of them say that they cannot.
    pub fn restart(&self) -> Result<(), DapError> {
        self.request("restart", json!({}), None)
    }

    /// Sets the worth of a variable.
    ///
    /// The variable is named inside the group of variables it is in: the
    /// adapter is given the number of the group, the name of the variable
    /// and the worth it is to have.
    ///
    /// The answer is the new worth of the variable, and the adapter is the
    /// one that decides it: what is asked for is not always what is given
    /// back.
    pub fn set_variable(&self, reference: i64, name: &str, value: &str) -> Result<(), DapError> {
        self.request(
            "setVariable",
            json!({
                "variablesReference": reference,
                "name": name,
                "value": value,
            }),
            Some(Pending::SetVariable(self.set_variables_sender())),
        )
    }

    /// Asks the adapter what names it offers for the text of the console.
    ///
    /// The names that are in scope are the adapter's business: it is the one
    /// that knows the language of the program. Two things have to be said
    /// with the question:
    ///
    /// - `column` is where the caret is in the text, counted from one, as the
    ///   editor said in the hello;
    /// - `frame_id` is the frame the names are asked about. An adapter that
    ///   has no frame for it says so, and the names of a frame that is not
    ///   there are the names of nowhere.
    pub fn completions(&self, text: &str, column: u32, frame_id: i64) -> Result<(), DapError> {
        self.request(
            "completions",
            json!({
                "text": text,
                "line": 1,
                "column": column,
                "frameId": frame_id,
            }),
            Some(Pending::Completions(self.completions_sender())),
        )
    }

    /// Everything the adapter has said since the last time.
    pub fn drain_events(&self) -> Vec<DapEvent> {
        drain(&self.events)
    }
    /// The answers of the hello.
    ///
    /// The program starts once the adapter has answered the hello, so the
    /// driver has to know when that was.
    pub fn drain_hello(&self) -> Vec<Result<Value, DapError>> {
        drain(&self.hello)
    }

    /// The answers of the requests for the breakpoints.
    pub fn drain_breakpoints(&self) -> Vec<Result<Vec<Breakpoint>, DapError>> {
        drain(&self.breakpoints)
    }

    /// The answers of the requests for the frames.
    pub fn drain_stack_traces(&self) -> Vec<Result<Vec<StackFrame>, DapError>> {
        drain(&self.stack_traces)
    }

    /// The answers of the requests for the groups of variables.
    ///
    /// Every answer says the frame the groups belong to.
    pub fn drain_scopes(&self) -> Vec<Result<(i64, Vec<Scope>), DapError>> {
        drain(&self.scopes)
    }

    /// The answers of the requests for the variables.
    ///
    /// Every answer says the frame the variables belong to.
    pub fn drain_variables(&self) -> Vec<Result<(i64, Vec<Variable>), DapError>> {
        drain(&self.variables)
    }

    /// The answers of the requests for the parts of a variable.
    ///
    /// Every answer says the frame the parts belong to and the number they
    /// were asked for by.
    pub fn drain_children(&self) -> Vec<Result<Children, DapError>> {
        drain(&self.children)
    }

    /// The answers of the requests for the threads.
    ///
    /// The answer is the list of the threads with their numbers.
    pub fn drain_threads(&self) -> Vec<Result<Vec<Thread>, DapError>> {
        drain(&self.threads)
    }

    /// The events that say that a thread began or ended.
    ///
    /// The editor is told about them, so that it can read the list of the
    /// threads again: a thread that begins is not in the list of the last
    /// time.
    pub fn drain_thread_events(&self) -> Vec<ThreadEvent> {
        drain(&self.thread_events)
    }

    /// The answers of the requests that set a variable.
    ///
    /// The answer does not name the variable: the editor keeps the ones it
    /// asked for, the way it does with the expressions.
    pub fn drain_set_variables(&self) -> Vec<Result<SetVariableResult, DapError>> {
        drain(&self.set_variables)
    }

    /// Every thread the client knows.
    ///
    /// The threads are the ones the adapter named and the ones it said
    /// began since. The list is what the editor draws: the threads of the
    /// program are the threads of the last answer and of the events since.
    pub fn known_threads(&self) -> Vec<Thread> {
        let threads = self
            .thread_state
            .lock()
            .expect("the thread lock is not poisoned");
        threads.known.clone()
    }

    /// The thread the program is in.
    ///
    /// There is no thread until the adapter says one: the program is in a
    /// thread from the first stop on, and the steps of the debugger are
    /// about that thread.
    pub fn current_thread_id(&self) -> Option<i64> {
        let threads = self
            .thread_state
            .lock()
            .expect("the thread lock is not poisoned");
        threads.current
    }

    /// Whether a thread is known.
    ///
    /// The editor asks this before it uses a number: the number of a thread
    /// that was never named is the number of nowhere.
    pub fn has_thread(&self, thread_id: i64) -> bool {
        let threads = self
            .thread_state
            .lock()
            .expect("the thread lock is not poisoned");
        threads.known.iter().any(|thread| thread.id == thread_id)
    }

    /// The answers of the requests for the worth of an expression.
    pub fn drain_evaluations(&self) -> Vec<Result<EvaluateResult, DapError>> {
        drain(&self.evaluations)
    }

    /// The answers of the requests for the worth of a watched expression.
    pub fn drain_watch_evaluations(&self) -> Vec<Result<EvaluateResult, DapError>> {
        drain(&self.watch_evaluations)
    }

    /// The answers of the requests for the names that are on offer.
    pub fn drain_completions(&self) -> Vec<Result<Vec<CompletionItem>, DapError>> {
        drain(&self.completions)
    }

    /// Stops the adapter and waits for it.
    pub fn shutdown(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.child = None;
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }

    /// Sends a request to the adapter.
    fn request(
        &self,
        command: &str,
        arguments: Value,
        pending: Option<Pending>,
    ) -> Result<(), DapError> {
        let seq = {
            let mut next = self
                .next_seq
                .lock()
                .expect("the sequence lock is not poisoned");
            let seq = *next;
            *next += 1;
            seq
        };
        let message = json!({
            "seq": seq,
            "type": "request",
            "command": command,
            "arguments": arguments,
        });
        let text = serde_json::to_string(&message)
            .map_err(|error| DapError::Protocol(error.to_string()))?;

        if let Some(pending) = pending {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .insert(seq, pending);
        }

        let mut guard = self.stdin.lock().expect("the stdin lock is not poisoned");
        let Some(stdin) = guard.as_mut() else {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&seq);
            return Err(DapError::Closed);
        };
        if let Err(error) = stdin
            .write_all(&serialize(&text, Framing::ContentLength))
            .and_then(|_| stdin.flush())
        {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&seq);
            return Err(DapError::Write(error));
        }
        Ok(())
    }

    /// A channel for the answers of the hello.
    fn hello_sender(&self) -> Sender<Result<Value, DapError>> {
        self.senders.hello.clone()
    }

    /// A channel for the answers of the requests for the breakpoints.
    fn breakpoints_sender(&self) -> Sender<Result<Vec<Breakpoint>, DapError>> {
        self.senders.breakpoints.clone()
    }

    /// A channel for the answers of the requests for the frames.
    fn stack_trace_sender(&self) -> Sender<Result<Vec<StackFrame>, DapError>> {
        self.senders.stack_traces.clone()
    }

    /// A channel for the answers of the requests for the groups of variables.
    fn scopes_sender(&self) -> Sender<Result<(i64, Vec<Scope>), DapError>> {
        self.senders.scopes.clone()
    }

    /// A channel for the answers of the requests for the variables.
    fn variables_sender(&self) -> Sender<Result<(i64, Vec<Variable>), DapError>> {
        self.senders.variables.clone()
    }

    /// A channel for the answers of the requests for the parts of a
    /// variable.
    fn children_sender(&self) -> Sender<Result<Children, DapError>> {
        self.senders.children.clone()
    }

    /// A channel for the answers of the requests for the threads.
    fn threads_sender(&self) -> Sender<Result<Vec<Thread>, DapError>> {
        self.senders.threads.clone()
    }

    /// A channel for the answers of the requests that set a variable.
    fn set_variables_sender(&self) -> Sender<Result<SetVariableResult, DapError>> {
        self.senders.set_variables.clone()
    }

    /// A channel for the answers of the requests for the worth of an
    /// expression.
    fn evaluations_sender(&self) -> Sender<Result<EvaluateResult, DapError>> {
        self.senders.evaluations.clone()
    }

    /// A channel for the answers of the requests for the worth of a watched
    /// expression.
    fn watch_evaluations_sender(&self) -> Sender<Result<EvaluateResult, DapError>> {
        self.senders.watch_evaluations.clone()
    }

    /// A channel for the answers of the requests for the names that are on
    /// offer.
    fn completions_sender(&self) -> Sender<Result<Vec<CompletionItem>, DapError>> {
        self.senders.completions.clone()
    }
}

/// Takes everything that is in a channel.
fn drain<T>(receiver: &Receiver<T>) -> Vec<T> {
    let mut items = Vec::new();
    while let Ok(item) = receiver.try_recv() {
        items.push(item);
    }
    items
}

/// Reads the frames of the adapter and dispatches them.
fn read_loop(
    stdout: ChildStdout,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    pending: Arc<Mutex<HashMap<i64, Pending>>>,
    senders: Senders,
    thread_state: Arc<Mutex<Threads>>,
    ready: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
) {
    let mut reader = BufReader::new(stdout);
    let mut frames = FrameReader::content_length();
    let mut buffer = [0u8; 8192];
    loop {
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(_) => break,
        };
        for text in frames.push(&buffer[..read]) {
            dispatch(&text, &pending, &senders, &thread_state, &ready, &stdin);
            notify(&senders.wake);
        }
    }
    running.store(false, Ordering::SeqCst);
    let _ = senders.events.send(DapEvent::Disconnected {
        reason: "调试适配器退出了".to_owned(),
    });
    notify(&senders.wake);
}

/// Gives one message of the adapter to whoever is waiting for it.
fn dispatch(
    text: &str,
    pending: &Arc<Mutex<HashMap<i64, Pending>>>,
    senders: &Senders,
    thread_state: &Arc<Mutex<Threads>>,
    ready: &Arc<AtomicBool>,
    stdin: &Arc<Mutex<Option<ChildStdin>>>,
) {
    let Some(message) = parse(text) else {
        return;
    };
    match message {
        Message::Event(event) => {
            if event == DapEvent::Initialized {
                ready.store(true, Ordering::SeqCst);
            }
            // The program is in the thread the adapter says: the stack, the
            // steps and the variables of the editor are about that thread.
            let thread_id = match &event {
                DapEvent::Stopped { thread_id, .. } | DapEvent::Continued { thread_id } => {
                    Some(*thread_id)
                }
                _ => None,
            };
            if let Some(thread_id) = thread_id {
                let mut threads = thread_state
                    .lock()
                    .expect("the thread lock is not poisoned");
                threads.set_current(thread_id);
            }
            let _ = senders.events.send(event);
        }
        Message::Thread(event) => {
            // A thread began or ended. The client keeps track of the threads
            // itself, and the editor is told about it, so that it can read
            // the list of the threads again.
            {
                let mut threads = thread_state
                    .lock()
                    .expect("the thread lock is not poisoned");
                match event.reason {
                    ThreadEventReason::Started => {
                        threads.remember(Thread {
                            id: event.thread_id,
                            name: String::new(),
                        });
                        // The first thread of the program is the one the
                        // program is in: the threads that begin later are
                        // workers, and the program is not in them.
                        if threads.current.is_none() {
                            threads.set_current(event.thread_id);
                        }
                    }
                    ThreadEventReason::Exited => threads.forget(event.thread_id),
                }
            }
            let _ = senders.thread_events.send(event);
        }
        Message::Response {
            seq,
            success,
            body,
            message,
        } => {
            let waiting = pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&seq);
            let Some(waiting) = waiting else {
                return;
            };
            let error = if success {
                None
            } else {
                Some(DapError::Remote {
                    message: message.unwrap_or_else(|| "适配器没有说为什么失败".to_owned()),
                })
            };
            match waiting {
                Pending::Hello(sender) => {
                    let _ = sender.send(match error {
                        Some(error) => Err(error),
                        None => Ok(body),
                    });
                }
                Pending::Breakpoints(sender) => {
                    let _ = sender.send(match error {
                        Some(error) => Err(error),
                        None => read_list(&body, "breakpoints"),
                    });
                }
                Pending::StackTrace(sender) => {
                    let _ = sender.send(match error {
                        Some(error) => Err(error),
                        None => read_list(&body, "stackFrames"),
                    });
                }
                Pending::Scopes { frame_id, sender } => {
                    let _ = sender.send(match error {
                        Some(error) => Err(error),
                        None => read_list(&body, "scopes").map(|scopes| (frame_id, scopes)),
                    });
                }
                Pending::Variables { frame_id, sender } => {
                    let _ = sender.send(match error {
                        Some(error) => Err(error),
                        None => {
                            read_list(&body, "variables").map(|variables| (frame_id, variables))
                        }
                    });
                }
                Pending::Children {
                    frame_id,
                    reference,
                    sender,
                } => {
                    let _ = sender.send(match error {
                        Some(error) => Err(error),
                        None => read_list(&body, "variables").map(|variables| Children {
                            frame_id,
                            reference,
                            variables,
                        }),
                    });
                }
                Pending::Threads(sender) => {
                    let answer: Result<Vec<Thread>, DapError> = match error {
                        Some(error) => Err(error),
                        None => read_list(&body, "threads"),
                    };
                    // The threads of the answer are remembered: the editor
                    // asks about a thread by its number, and the number of a
                    // thread that was never named is the number of nowhere.
                    if let Ok(list) = &answer {
                        let mut threads = thread_state
                            .lock()
                            .expect("the thread lock is not poisoned");
                        for thread in list {
                            threads.remember(thread.clone());
                        }
                    }
                    let _ = sender.send(answer);
                }
                Pending::SetVariable(sender) => {
                    let _ = sender.send(match error {
                        Some(error) => Err(error),
                        None => read_one(&body),
                    });
                }
                Pending::Evaluation(sender) => {
                    let _ = sender.send(match error {
                        Some(error) => Err(error),
                        None => read_one(&body),
                    });
                }
                Pending::Watch(sender) => {
                    let _ = sender.send(match error {
                        Some(error) => Err(error),
                        None => read_one(&body),
                    });
                }
                Pending::Completions(sender) => {
                    let _ = sender.send(match error {
                        Some(error) => Err(error),
                        None => read_list(&body, "targets"),
                    });
                }
            }
        }
        Message::Request { seq, .. } => {
            // The adapter asks the editor to do something. The editor does
            // not do anything yet, but the adapter must not wait for an
            // answer that never comes.
            let message = json!({
                "seq": seq,
                "type": "response",
                "request_seq": seq,
                "success": true,
                "command": "unsupported",
                "body": {},
            });
            if let Ok(text) = serde_json::to_string(&message) {
                let mut guard = stdin.lock().expect("the stdin lock is not poisoned");
                if let Some(stdin) = guard.as_mut() {
                    let _ = stdin.write_all(&serialize(&text, Framing::ContentLength));
                    let _ = stdin.flush();
                }
            }
        }
    }
}

/// Reads a list out of the body of an answer.
///
/// The protocol puts the list in a named field: the answer of
/// `setBreakpoints` has `breakpoints`, the answer of `stackTrace` has
/// `stackFrames`, the answer of `scopes` has `scopes`, the answer of
/// `variables` has `variables`, and the answer of `threads` has `threads`.
///
/// A body that does not have the field is an error and not an empty list:
/// an empty list and a wrong shape look the same, and only one of them is
/// true.
fn read_list<T: serde::de::DeserializeOwned>(body: &Value, name: &str) -> Result<Vec<T>, DapError> {
    let list = body.get(name).ok_or_else(|| {
        DapError::Protocol(format!("the answer of the adapter has no `{name}` in it"))
    })?;
    serde_json::from_value(list.clone()).map_err(|error| DapError::Protocol(error.to_string()))
}

/// Reads the answer of `evaluate` or of `setVariable`: the worth of
/// something.
///
/// A body that is not the shape of an answer is an error and not an empty
/// value: an empty value and a wrong shape look the same, and only one of
/// them is true.
fn read_one<T: serde::de::DeserializeOwned>(body: &Value) -> Result<T, DapError> {
    serde_json::from_value(body.clone()).map_err(|error| DapError::Protocol(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_of_the_adapter_is_read() {
        let message = parse(
            r#"{"seq":2,"type":"event","event":"stopped","body":{"reason":"breakpoint","threadId":3,"allThreadsStopped":true}}"#,
        )
        .expect("the message is read");
        assert_eq!(
            message,
            Message::Event(DapEvent::Stopped {
                reason: "breakpoint".to_owned(),
                thread_id: 3,
                all_threads_stopped: true,
                hit_breakpoint_ids: Vec::new(),
            })
        );
    }

    #[test]
    fn the_breakpoints_the_program_stopped_at_are_read() {
        // This is what the adapter says when the program stops at a
        // breakpoint: the numbers of the breakpoints it stopped at.
        let message = parse(
            r#"{"seq":4,"type":"event","event":"stopped","body":{"reason":"breakpoint","threadId":3,"allThreadsStopped":true,"hitBreakpointIds":[0,2]}}"#,
        )
        .expect("the message is read");
        assert_eq!(
            message,
            Message::Event(DapEvent::Stopped {
                reason: "breakpoint".to_owned(),
                thread_id: 3,
                all_threads_stopped: true,
                hit_breakpoint_ids: vec![0, 2],
            })
        );
    }

    #[test]
    fn the_event_of_a_breakpoint_is_read() {
        // The breakpoint is inside the body of the event: reading the
        // fields at the top of the body finds nothing, and the adapter
        // then says nothing that the person hears.
        let message = parse(
            r#"{"seq":5,"type":"event","event":"breakpoint","body":{"reason":"changed","breakpoint":{"id":1,"verified":true,"line":9,"message":"条件不认","hitCount":3}}}"#,
        )
        .expect("the message is read");
        assert_eq!(
            message,
            Message::Event(DapEvent::Breakpoint {
                reason: "changed".to_owned(),
                verified: true,
                line: Some(9),
                message: Some("条件不认".to_owned()),
                hit_count: Some(3),
            })
        );
    }

    #[test]
    fn the_output_of_the_adapter_is_read() {
        let message = parse(
            r#"{"seq":3,"type":"event","event":"output","body":{"category":"stdout","output":"hello\n"}}"#,
        )
        .expect("the message is read");
        assert_eq!(
            message,
            Message::Event(DapEvent::Output {
                category: "stdout".to_owned(),
                text: "hello\n".to_owned(),
            })
        );
    }

    #[test]
    fn a_response_is_read_with_the_request_it_answers() {
        let message =
            parse(r#"{"seq":9,"type":"response","request_seq":4,"success":true,"body":{"id":7}}"#)
                .expect("the message is read");
        match message {
            Message::Response {
                seq,
                success,
                body,
                message,
            } => {
                assert_eq!(seq, 4);
                assert!(success);
                assert_eq!(body["id"], 7);
                assert!(message.is_none());
            }
            other => panic!("got {other:?}"),
        }
    }

    #[test]
    fn a_response_that_failed_says_why() {
        let message = parse(
            r#"{"seq":9,"type":"response","request_seq":4,"success":false,"message":"no launch configuration"}"#,
        )
        .expect("the message is read");
        match message {
            Message::Response {
                success, message, ..
            } => {
                assert!(!success);
                assert_eq!(message.as_deref(), Some("no launch configuration"));
            }
            other => panic!("got {other:?}"),
        }
    }

    #[test]
    fn an_event_the_editor_does_not_know_is_not_a_problem() {
        // The editor knows the events of the protocol it has business
        // with; the others are the adapter's own talk.
        assert!(parse(r#"{"seq":1,"type":"event","event":"module"}"#).is_none());
    }

    #[test]
    fn a_message_that_is_not_json_is_not_a_problem() {
        assert!(parse("not json at all").is_none());
    }

    #[test]
    fn the_event_of_a_thread_that_began_is_read() {
        let message = parse(
            r#"{"seq":11,"type":"event","event":"thread","body":{"reason":"started","threadId":7}}"#,
        )
        .expect("the message is read");
        assert_eq!(
            message,
            Message::Thread(ThreadEvent {
                reason: ThreadEventReason::Started,
                thread_id: 7,
            })
        );
    }

    #[test]
    fn the_event_of_a_thread_that_ended_is_read() {
        let message = parse(
            r#"{"seq":12,"type":"event","event":"thread","body":{"reason":"exited","threadId":7}}"#,
        )
        .expect("the message is read");
        assert_eq!(
            message,
            Message::Thread(ThreadEvent {
                reason: ThreadEventReason::Exited,
                thread_id: 7,
            })
        );
    }

    #[test]
    fn an_event_of_a_thread_without_a_thread_is_nothing() {
        // The event says something about a thread that cannot be named:
        // there is no thread to keep, and nothing to show either.
        assert!(
            parse(r#"{"seq":13,"type":"event","event":"thread","body":{"reason":"started"}}"#)
                .is_none()
        );
    }

    #[test]
    fn the_threads_of_the_program_are_read() {
        let body = json!({
            "threads": [
                { "id": 1, "name": "Main Thread" },
                { "id": 2, "name": "Worker" },
            ],
        });
        let threads: Vec<Thread> = read_list(&body, "threads").expect("the threads are read");
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0].id, 1);
        assert_eq!(threads[0].name, "Main Thread");
        assert_eq!(threads[1].id, 2);
        assert_eq!(threads[1].name, "Worker");
    }

    #[test]
    fn a_body_without_the_threads_is_an_error_and_not_an_empty_list() {
        let body = json!({ "totalThreads": 0 });
        let threads: Result<Vec<Thread>, DapError> = read_list(&body, "threads");
        assert!(
            threads.is_err(),
            "the wrong shape must not look like an empty list"
        );
    }

    #[test]
    fn the_parts_of_a_variable_are_read_with_the_number_they_are_asked_for_by() {
        let body = json!({
            "variables": [
                { "name": "x", "value": "1", "type": "i32", "variablesReference": 0 },
                { "name": "origin", "value": "(0, 0)", "type": "Point", "variablesReference": 300 },
            ],
        });
        let parts: Vec<Variable> = read_list(&body, "variables").expect("the parts are read");
        assert_eq!(parts.len(), 2);
        assert!(
            !parts[0].has_children(),
            "a number of zero has nothing under the variable"
        );
        assert!(parts[1].has_children());
        assert_eq!(parts[1].variables_reference, 300);
    }

    #[test]
    fn a_body_without_the_parts_is_an_error_and_not_an_empty_list() {
        let body = json!({ "variablesReference": 300 });
        let parts: Result<Vec<Variable>, DapError> = read_list(&body, "variables");
        assert!(
            parts.is_err(),
            "the wrong shape must not look like an empty list"
        );
    }

    #[test]
    fn the_new_worth_of_a_variable_that_was_set_is_read() {
        let body = json!({ "value": "7", "type": "i32", "variablesReference": 0 });
        let answer: SetVariableResult = read_one(&body).expect("the answer is read");
        assert_eq!(answer.value, "7");
        assert_eq!(answer.type_.as_deref(), Some("i32"));
        assert_eq!(answer.variables_reference, 0);
    }

    #[test]
    fn an_answer_that_is_not_a_worth_is_an_error_and_not_an_empty_one() {
        let body = json!({ "value": 7 });
        let answer: Result<SetVariableResult, DapError> = read_one(&body);
        assert!(
            answer.is_err(),
            "the wrong shape must not look like an empty worth"
        );
    }

    #[test]
    fn the_thread_the_program_is_in_is_remembered() {
        let mut threads = Threads::default();
        threads.remember(Thread {
            id: 1,
            name: "Main Thread".to_owned(),
        });
        threads.set_current(1);
        assert_eq!(threads.current, Some(1));
        assert!(threads.known.iter().any(|thread| thread.id == 1));
    }

    #[test]
    fn a_thread_that_began_keeps_the_name_it_had() {
        // The event that says that a thread began says nothing about its
        // name: the name it had is better than no name at all.
        let mut threads = Threads::default();
        threads.remember(Thread {
            id: 1,
            name: "Main Thread".to_owned(),
        });
        threads.remember(Thread {
            id: 1,
            name: String::new(),
        });
        assert_eq!(threads.known.len(), 1);
        assert_eq!(threads.known[0].name, "Main Thread");
    }

    #[test]
    fn a_thread_that_ended_is_forgotten() {
        let mut threads = Threads::default();
        threads.remember(Thread {
            id: 2,
            name: "Worker".to_owned(),
        });
        threads.set_current(2);
        threads.forget(2);
        assert!(
            !threads.known.iter().any(|thread| thread.id == 2),
            "a thread that ended is not a thread of the program"
        );
        assert_eq!(threads.current, None);
    }

    #[test]
    fn a_request_of_the_adapter_is_read() {
        let message = parse(r#"{"seq":8,"type":"request","command":"runInTerminal"}"#)
            .expect("the message is read");
        assert_eq!(
            message,
            Message::Request {
                seq: 8,
                command: "runInTerminal".to_owned()
            }
        );
    }

    #[test]
    fn a_list_is_read_out_of_the_field_it_is_in() {
        let body = json!({
            "stackFrames": [{"id": 3, "name": "main", "line": 7}],
            "totalFrames": 1,
        });
        let frames: Vec<StackFrame> = read_list(&body, "stackFrames").expect("the frames are read");
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].name, "main");
        assert_eq!(frames[0].line, Some(7));
    }

    #[test]
    fn a_body_without_the_field_is_an_error_and_not_an_empty_list() {
        let body = json!({ "totalFrames": 0 });
        let frames: Result<Vec<StackFrame>, DapError> = read_list(&body, "stackFrames");
        assert!(
            frames.is_err(),
            "the wrong shape must not look like an empty list"
        );
    }

    #[test]
    fn an_empty_list_is_an_empty_list() {
        let body = json!({ "variables": [] });
        let variables: Vec<Variable> =
            read_list(&body, "variables").expect("the variables are read");
        assert!(variables.is_empty());
    }
}
