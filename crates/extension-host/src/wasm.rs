//! The Wasm extension host: the same conversation, inside the editor.
//!
//! An extension may be a program of its own — a process the editor starts —
//! or a **Wasm module** the editor runs itself. The two are the same thing
//! from the outside: the editor asks the extension to do something, the
//! extension asks the editor for something, and the permission gate is the
//! gate of the protocol and not of the runtime.
//!
//! So this module speaks the **same JSON-RPC** as [`crate::protocol`], one
//! message per line, and it speaks it over the **standard input and the
//! standard output of the Wasm module**: the editor writes a line to the
//! module, and the module writes a line back. Everything the module says —
//! an answer, a line of its log, a question of its own — arrives as a
//! message of the protocol, and the editor cannot tell the two runtimes
//! apart.
//!
//! ## What a Wasm extension may do
//!
//! The module runs with **WASI preview1** and nothing else:
//!
//! * **Its own folder, and nothing else.** The one directory that is opened
//!   to the module is the folder of the extension. A path that tries to
//!   leave it — `../`, or the whole name of a file somewhere else — is
//!   refused by the sandbox of the runtime, not by a rule of this file.
//! * **No network.** WASI preview1 has no sockets at all: a request to the
//!   network has to go through the editor, which asks the person first (see
//!   `network/http` of the protocol).
//! * **No process of its own.** The same goes for starting a program: the
//!   editor does that, and only if the extension said it needs
//!   `process.spawn`.
//! * **Almost no environment.** The module gets one variable of its own —
//!   `CODEWEAVER_EXTENSION_ID` — and **not** the environment of the editor:
//!   the editor's environment holds the keys of the person, and an
//!   extension is not the person.
//!
//! ## The life of a module
//!
//! The module is a WASI **command**: it has a `_start`, and it stays alive
//! until its input ends. It reads a line, it does what the line says, it
//! writes a line back. That is the whole contract, and it is the same
//! contract a host process has.
//!
//! The editor writes **one message at a time**: while a question waits for
//! its answer, the next question waits. A module that reads a line therefore
//! reads exactly one message, and an extension does not have to guess where
//! a message ends.
//!
//! ## The limits of a module
//!
//! A module of an extension is a program that runs **inside** the editor, and
//! the editor is not a place where a program may do whatever it wants. Two
//! limits hold it:
//!
//! * **The CPU it may spend.** The budget is the **fuel** of the runtime: a
//!   module gets one budget for its whole life, and when the budget is used
//!   up the module is stopped. It is a budget and not a rate — a module gets
//!   it once, for everything it does until the editor stops it — and it is
//!   big enough for a long working day. The one module that never comes back
//!   from a single question is stopped by it.
//! * **The memory it may hold.** A module that asks for more memory than it
//!   may have is **refused**: `memory.grow` answers -1 and the module lives
//!   on, the way the rules of WebAssembly say. A limit that killed the module
//!   would take everything it had away for asking one page too much.
//!
//! Both limits say out loud what happened, in words the person understands:
//! the editor says that the CPU of the extension is used up, and it says that
//! the memory of the extension was refused.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

type Wake = Arc<dyn Fn() + Send + Sync>;
type WakeSlot = Arc<Mutex<Option<Wake>>>;

use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use wasmtime::{Config, Engine, Linker, Module, ResourceLimiter, Store, TypedFunc};
use wasmtime_wasi::cli::{IsTerminal, StdinStream, StdoutStream};
use wasmtime_wasi::p1::WasiP1Ctx;
use wasmtime_wasi::{FsPerms, WasiCtxBuilder};

use crate::protocol::{self, ExtensionSpec, Message};
use crate::session::{Deactivation, HostEvent, LoadedExtension, Subject};

/// How long the whole goodbye is given: the extensions are deactivated and
/// the module is stopped inside this time.
///
/// A module that does not answer is a module that is not there any more: the
/// editor must not wait for it, and it must not kill it before the
/// extensions had their chance to let go of what they hold.
const GOODBYE_TIMEOUT: Duration = Duration::from_millis(1200);

/// How long the module is given to stop after its input has ended.
const STOP_TIMEOUT: Duration = Duration::from_millis(300);

/// The name of the environment variable the module gets.
const EXTENSION_ID_VARIABLE: &str = "CODEWEAVER_EXTENSION_ID";

/// The CPU a module may spend: the fuel of its whole life.
///
/// It is a **budget** and not a rate: a module gets it once, for everything
/// it does from the moment it starts until the editor stops it. A module of
/// an extension is a long-lived thing — it reads a line, it answers a line,
/// and it waits for the next one — so the budget has to be big enough for a
/// long working day, and it is there for the one module that never comes
/// back from a single question.
const CPU_BUDGET: u64 = 1_000_000_000_000;

/// The name of the environment variable that holds the CPU budget.
///
/// It is there for the person who runs the editor: the budget of the default
/// is meant for everybody, and a person who wants to see sooner what a
/// runaway module costs can make it smaller.
const CPU_BUDGET_VARIABLE: &str = "CODEWEAVER_WASM_CPU_BUDGET";

/// The memory one linear memory of a module may have.
const MEMORY_LIMIT_BYTES: usize = 64 * 1024 * 1024;

/// The name of the environment variable that holds the memory limit, in MB.
const MEMORY_LIMIT_VARIABLE: &str = "CODEWEAVER_WASM_MEMORY_MB";

/// The elements one table of a module may have.
const TABLE_ELEMENTS: usize = 10_000;

/// The memories, the tables and the instances a module may have at once.
const MEMORY_COUNT: usize = 4;
const TABLE_COUNT: usize = 8;
const INSTANCE_COUNT: usize = 8;

/// The limits of one Wasm module: how much CPU it may spend and how much
/// memory it may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WasmLimits {
    /// The CPU the module may spend in all: the fuel of its whole life.
    pub cpu_budget: u64,
    /// The most bytes one linear memory of the module may have.
    pub memory_bytes: usize,
}

impl Default for WasmLimits {
    fn default() -> Self {
        Self {
            cpu_budget: CPU_BUDGET,
            memory_bytes: MEMORY_LIMIT_BYTES,
        }
    }
}

impl WasmLimits {
    /// The limits of the default, with the environment of the person over
    /// them.
    ///
    /// The environment may only make the limits **stricter**: the ceiling of
    /// the editor is the ceiling, and a module does not get more than the
    /// editor allows by asking the environment nicely.
    pub fn from_the_environment() -> Self {
        let cpu = std::env::var(CPU_BUDGET_VARIABLE).ok();
        let memory = std::env::var(MEMORY_LIMIT_VARIABLE).ok();
        Self::of(cpu.as_deref(), memory.as_deref())
    }

    /// The limits of the default, with two numbers over them.
    ///
    /// A number that is not a number, or that is zero, is not a number at
    /// all: the default stands where it stands.
    fn of(cpu: Option<&str>, memory: Option<&str>) -> Self {
        let limits = Self::default();
        let cpu = cpu.and_then(|text| text.trim().parse::<u64>().ok());
        let memory = memory.and_then(|text| text.trim().parse::<u64>().ok());
        Self {
            cpu_budget: match cpu {
                Some(budget) if budget > 0 => budget.min(limits.cpu_budget),
                _ => limits.cpu_budget,
            },
            memory_bytes: match memory {
                Some(megabytes) if megabytes > 0 => megabytes
                    .saturating_mul(1024 * 1024)
                    .min(limits.memory_bytes as u64)
                    as usize,
                _ => limits.memory_bytes,
            },
        }
    }
}

/// The limiter of one module: it holds the module inside its limits.
///
/// A growth that does not fit is **refused**, and not an error: `memory.grow`
/// answers -1 and the module lives on, the way the rules of WebAssembly say.
/// An error would trap the whole module, and a module that wanted one page
/// more would lose everything it had — that is not what a limit is for.
struct WasmLimiter {
    /// The most bytes one linear memory may have.
    memory_bytes: usize,
    /// The most elements one table may have.
    table_elements: usize,
    /// Whether a growth was refused: the editor says that out loud, because
    /// a module that asked for more and did not get it has to know why.
    refused: Arc<AtomicBool>,
}

impl ResourceLimiter for WasmLimiter {
    fn memory_growing(
        &mut self,
        _current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        if desired > self.memory_bytes {
            self.refused.store(true, Ordering::Relaxed);
            return Ok(false);
        }
        Ok(true)
    }

    fn table_growing(
        &mut self,
        _current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        if desired > self.table_elements {
            self.refused.store(true, Ordering::Relaxed);
            return Ok(false);
        }
        Ok(true)
    }

    fn instances(&self) -> usize {
        INSTANCE_COUNT
    }

    fn tables(&self) -> usize {
        TABLE_COUNT
    }

    fn memories(&self) -> usize {
        MEMORY_COUNT
    }
}

/// The state of the store of one module: the WASI world it lives in, and the
/// limits it lives in.
///
/// The store holds both, because the limiter of the runtime has to be taken
/// out of the store itself: a limit that is not in the store is not a limit.
struct HostState {
    /// The WASI world of the module.
    wasi: WasiP1Ctx,
    /// The limits of the module.
    limits: WasmLimiter,
}

/// The input of the module: the lines the editor writes to it.
///
/// The stream is **shared**: every view of it reads the same line, the way
/// the views of a file descriptor of a process share one file.
#[derive(Clone)]
struct InputPipe {
    /// The state every view of the input shares.
    state: Arc<Mutex<InputState>>,
}

/// What the views of the input share.
struct InputState {
    /// The lines that are waiting to be read.
    lines: tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>,
    /// The line that is being read.
    current: Vec<u8>,
    /// How much of that line has been read already.
    at: usize,
}

impl AsyncRead for InputPipe {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let state = self
            .state
            .lock()
            .expect("the lock of the input is not poisoned");
        let mut state = state;
        loop {
            if state.at < state.current.len() {
                let left = state.current.len() - state.at;
                let wanted = buffer.remaining().min(left);
                buffer.put_slice(&state.current[state.at..state.at + wanted]);
                state.at += wanted;
                return Poll::Ready(Ok(()));
            }
            match state.lines.poll_recv(context) {
                Poll::Ready(Some(line)) => {
                    state.current = line;
                    state.at = 0;
                }
                // The editor is gone: the input is over.
                Poll::Ready(None) => return Poll::Ready(Ok(())),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

impl IsTerminal for InputPipe {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl StdinStream for InputPipe {
    fn async_stream(&self) -> Box<dyn AsyncRead + Send + Sync> {
        Box::new(self.clone())
    }
}

/// The output of the module: what it writes to its standard output or to
/// its error output.
#[derive(Clone)]
struct OutputPipe {
    /// Where the bytes go.
    bytes: tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
    /// Wakes the owner after bytes have been queued.
    wake: WakeSlot,
}

impl AsyncWrite for OutputPipe {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let _ = self.bytes.send(data.to_vec());
        if let Some(wake) = self
            .wake
            .lock()
            .expect("the wake lock is not poisoned")
            .clone()
        {
            wake();
        }
        Poll::Ready(Ok(data.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

impl IsTerminal for OutputPipe {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl StdoutStream for OutputPipe {
    fn async_stream(&self) -> Box<dyn AsyncWrite + Send + Sync> {
        Box::new(self.clone())
    }
}

/// How the module ended.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ending {
    /// It is still running.
    Running,
    /// It stopped without a word: its input ended and it let go.
    Quiet,
    /// It stopped with a reason.
    Broken(String),
}

/// The conversation with one Wasm module.
struct WasmClient {
    /// Where the messages go. It is closed when the client stops: that is the
    /// way a module is told that no more messages are coming.
    to_module: Option<tokio::sync::mpsc::UnboundedSender<Vec<u8>>>,
    /// What the module said.
    from_module: tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>,
    /// What the module wrote to its error output.
    from_error: tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>,
    /// The bytes that came in but are not a whole line yet.
    pending: Vec<u8>,
    /// The same, for the error output.
    pending_error: Vec<u8>,
    /// The question that waits for its answer.
    ///
    /// While it is there, no other question is written: the module reads one
    /// message at a time, and a message that is not there yet cannot be read.
    waiting: Option<u64>,
    /// The questions that wait for their turn.
    queued: Vec<(u64, String)>,
    /// The number the next question gets.
    next_id: u64,
    /// How the module ended.
    ending: Arc<Mutex<Ending>>,
    /// The engine of the module, so that a module that does not stop can be
    /// interrupted.
    engine: Engine,
    /// Whether the module asked for more memory than it may have and did not
    /// get it.
    refused: Arc<AtomicBool>,
    /// Wakes the owner when output arrives or the module ends.
    wake: WakeSlot,
}

impl WasmClient {
    /// Loads the module of an extension and starts it, with the limits the
    /// caller asks for.
    fn start(extension: &ExtensionSpec, limits: WasmLimits) -> Result<WasmClient, String> {
        let folder = Path::new(&extension.folder);
        let main = Path::new(&extension.main);
        if main.is_absolute() {
            return Err(format!(
                "扩展 {} 的 Wasm 模块要在扩展的文件夹里，不是 {}",
                extension.id, extension.main
            ));
        }
        if main
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
        {
            return Err(format!(
                "扩展 {} 的 Wasm 模块要在扩展的文件夹里，不是 {}",
                extension.id, extension.main
            ));
        }
        let path = folder.join(main);
        let bytes = std::fs::read(&path).map_err(|error| {
            format!(
                "扩展 {} 的 Wasm 模块读不出来（{}）：{error}",
                extension.id,
                path.display()
            )
        })?;

        let mut config = Config::new();
        // The module may be interrupted: a module that does not stop when it
        // is told to stop has to be stopped all the same.
        config.epoch_interruption(true);
        // The module may not spend more CPU than the editor allows it: the
        // fuel of the store is the budget of its whole life.
        config.consume_fuel(true);
        let engine = Engine::new(&config).map_err(|error| format!("Wasm 的引擎起不来：{error}"))?;
        let module = Module::new(&engine, &bytes)
            .map_err(|error| format!("扩展 {} 的 Wasm 模块不合法：{error}", extension.id))?;
        if module.get_export("_start").is_none() {
            return Err(format!(
                "扩展 {} 的 Wasm 模块不是一个 WASI 程序：它没有 _start",
                extension.id
            ));
        }

        // The pipes of the conversation.
        let (to_module, lines) = tokio::sync::mpsc::unbounded_channel();
        let (said, from_module) = tokio::sync::mpsc::unbounded_channel();
        let (complained, from_error) = tokio::sync::mpsc::unbounded_channel();
        let wake = Arc::new(Mutex::new(None::<Wake>));

        let mut builder = WasiCtxBuilder::new();
        builder.stdin(InputPipe {
            state: Arc::new(Mutex::new(InputState {
                lines,
                current: Vec::new(),
                at: 0,
            })),
        });
        builder.stdout(OutputPipe {
            bytes: said.clone(),
            wake: Arc::clone(&wake),
        });
        builder.stderr(OutputPipe {
            bytes: complained.clone(),
            wake: Arc::clone(&wake),
        });
        // The module gets one variable of its own, and **not** the
        // environment of the editor.
        builder.envs(&[(EXTENSION_ID_VARIABLE, extension.id.as_str())]);
        // The one folder the module may touch is the folder of its own
        // extension: not the workspace, not the home of the person.
        builder
            .preopened_dir(folder, ".", FsPerms::ReadWrite)
            .map_err(|error| {
                format!(
                    "扩展 {} 的文件夹打不开（{}）：{error}",
                    extension.id,
                    folder.display()
                )
            })?;
        let wasi = builder.build_p1();

        let mut linker = Linker::new(&engine);
        wasmtime_wasi::p1::add_to_linker_sync(&mut linker, |state: &mut HostState| &mut state.wasi)
            .map_err(|error| format!("WASI 接不上：{error}"))?;
        // Whether a growth of the module was refused: the editor says that
        // out loud, because a module that asked for more and did not get it
        // has to know why.
        let refused = Arc::new(AtomicBool::new(false));
        let mut store = Store::new(
            &engine,
            HostState {
                wasi,
                limits: WasmLimiter {
                    memory_bytes: limits.memory_bytes,
                    table_elements: TABLE_ELEMENTS,
                    refused: Arc::clone(&refused),
                },
            },
        );
        // The memory of the module is limited before the module is made, so
        // that the memory it starts with is counted as well.
        store.limiter(|state: &mut HostState| -> &mut dyn ResourceLimiter { &mut state.limits });
        // The budget of the CPU of the module: it is the fuel of the whole
        // life of the module, and not a rate. A module that spends it all is
        // stopped, and the person is told why.
        store
            .set_fuel(limits.cpu_budget)
            .map_err(|error| format!("扩展 {} 的 CPU 额度设不下来：{error}", extension.id))?;
        // The deadline of the epoch: it is reached when the engine is told
        // to move on, and that is how a module that does not stop is
        // stopped. Without it the deadline is zero, and the module would
        // trip over it at once.
        store.set_epoch_deadline(1);
        let instance = linker
            .instantiate(&mut store, &module)
            .map_err(|error| format!("扩展 {} 的 Wasm 模块起不来：{error}", extension.id))?;
        let start: TypedFunc<(), ()> = instance
            .get_typed_func(&mut store, "_start")
            .map_err(|error| format!("扩展 {} 的 Wasm 模块没有 _start：{error}", extension.id))?;

        let ending = Arc::new(Mutex::new(Ending::Running));
        let told = Arc::clone(&ending);
        let id = extension.id.clone();
        let memory_limit = limits.memory_bytes;
        let refused_here = Arc::clone(&refused);
        let ending_wake = Arc::clone(&wake);
        std::thread::spawn(move || {
            let mut store = store;
            let reason = match start.call(&mut store, ()) {
                Ok(()) => None,
                Err(error) => {
                    if is_out_of_fuel(&error) {
                        // The budget of the CPU is used up. The module is
                        // stopped, and the person is told why in words they
                        // understand: the budget is a budget, and not a rate.
                        Some(format!(
                            "扩展 {id} 的 CPU 额度用完了，已被停掉（这份额度是它整个运行期间的总和，不是每秒的）"
                        ))
                    } else {
                        match error.downcast_ref::<wasmtime_wasi::I32Exit>() {
                            // `proc_exit(0)` is a way of stopping, not a mistake.
                            Some(exit) if exit.0 == 0 => None,
                            Some(exit) => Some(format!("模块退出了，退出码是 {}", exit.0)),
                            None if refused_here.load(Ordering::Relaxed) => {
                                // The module asked for more memory than it may
                                // have, did not get it, and stopped: the memory
                                // is the reason it gives.
                                Some(format!(
                                    "扩展 {id} 停了：{error}（它要的内存超过了限额 {} MB）",
                                    memory_limit / (1024 * 1024)
                                ))
                            }
                            None => Some(error.to_string()),
                        }
                    }
                }
            };
            let mut told = told.lock().expect("the lock of the ending is not poisoned");
            *told = match reason {
                Some(reason) => Ending::Broken(reason),
                None => Ending::Quiet,
            };
            drop(told);
            if let Some(wake) = ending_wake
                .lock()
                .expect("the wake lock is not poisoned")
                .clone()
            {
                wake();
            }
        });

        Ok(WasmClient {
            to_module: Some(to_module),
            from_module,
            from_error,
            pending: Vec::new(),
            pending_error: Vec::new(),
            waiting: None,
            queued: Vec::new(),
            next_id: 1,
            ending,
            engine,
            refused,
            wake,
        })
    }

    fn set_wake(&mut self, wake: Wake) {
        *self.wake.lock().expect("the wake lock is not poisoned") = Some(wake);
    }

    /// Asks the module something, and returns the number the answer carries.
    fn request(&mut self, method: &str, params: Value) -> Result<u64, String> {
        let id = self.next_id;
        self.next_id += 1;
        let line = serde_json::to_string(&protocol::request(id, method, params))
            .map_err(|error| format!("消息写不出去：{error}"))?;
        if self.waiting.is_none() {
            self.write(&line)?;
            self.waiting = Some(id);
        } else {
            // The module reads one message at a time: this one waits for its
            // turn.
            self.queued.push((id, line));
        }
        Ok(id)
    }

    /// Answers a question of the module.
    ///
    /// The answer goes out **at once**, even when a question of the editor
    /// is still waiting for its own answer: the module asked, and the module
    /// waits.
    fn answer(&mut self, id: u64, result: Value) -> Result<(), String> {
        let line = serde_json::to_string(&protocol::response(id, result))
            .map_err(|error| format!("答案写不出去：{error}"))?;
        self.write(&line)
    }

    /// Answers a question of the module that cannot be answered.
    fn refuse(&mut self, id: u64, code: i64, message: &str) -> Result<(), String> {
        let line = serde_json::to_string(&protocol::refusal(id, code, message))
            .map_err(|error| format!("回绝写不出去：{error}"))?;
        self.write(&line)
    }

    /// Writes one message as one line.
    fn write(&mut self, line: &str) -> Result<(), String> {
        let Some(to_module) = &self.to_module else {
            return Err("模块已经不在了".to_owned());
        };
        let mut bytes = line.as_bytes().to_vec();
        bytes.push(b'\n');
        to_module
            .send(bytes)
            .map_err(|_| "模块已经不在了".to_owned())
    }

    /// Takes what the module has said since the last time, without waiting.
    fn drain(&mut self) -> Vec<Result<Message, String>> {
        let mut messages = Vec::new();
        for line in Self::take_lines(&mut self.from_module, &mut self.pending) {
            let message = protocol::parse_line(&line);
            if let Ok(Message::Response(response)) = &message
                && self.waiting == Some(response.id)
            {
                // The question is answered: the next one may go out.
                self.waiting = None;
                self.send_the_next();
            }
            messages.push(message);
        }
        messages
    }

    /// Takes what the module wrote to its error output.
    fn take_error_lines(&mut self) -> Vec<String> {
        Self::take_lines(&mut self.from_error, &mut self.pending_error)
    }

    /// Takes the whole lines out of a stream of bytes.
    fn take_lines(
        from: &mut tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>,
        pending: &mut Vec<u8>,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        while let Ok(chunk) = from.try_recv() {
            pending.extend_from_slice(&chunk);
            while let Some(place) = pending.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = pending.drain(..=place).collect();
                let line = String::from_utf8_lossy(&line[..line.len() - 1]).into_owned();
                let line = line.trim_end_matches('\r').to_owned();
                if !line.trim().is_empty() {
                    lines.push(line);
                }
            }
        }
        lines
    }

    /// Writes the question that waited for its turn.
    fn send_the_next(&mut self) {
        if self.waiting.is_some() {
            return;
        }
        let Some((id, line)) = self.queued.first().cloned() else {
            return;
        };
        self.queued.remove(0);
        if self.write(&line).is_ok() {
            self.waiting = Some(id);
        }
    }

    /// Whether the module is still running.
    fn is_running(&self) -> bool {
        matches!(
            *self
                .ending
                .lock()
                .expect("the lock of the ending is not poisoned"),
            Ending::Running
        )
    }

    /// Whether the module asked for more memory than it may have and did not
    /// get it.
    fn memory_was_refused(&self) -> bool {
        self.refused.load(Ordering::Relaxed)
    }

    /// Why the module stopped, when it stopped with a reason.
    fn the_reason(&self) -> Option<String> {
        match &*self
            .ending
            .lock()
            .expect("the lock of the ending is not poisoned")
        {
            Ending::Running => None,
            Ending::Quiet => Some(String::new()),
            Ending::Broken(reason) => Some(reason.clone()),
        }
    }

    /// Stops the module: its input ends, and a module that does not stop by
    /// itself is interrupted.
    fn stop(&mut self) {
        // The end of the input is the polite way to stop: the module reads
        // the end of its input and lets go.
        self.to_module = None;
        // And the interruption is the way to stop a module that does not
        // read any more.
        self.engine.increment_epoch();
        let deadline = Instant::now() + STOP_TIMEOUT;
        while Instant::now() < deadline {
            if !self.is_running() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Whether the module stopped because it spent the CPU it was given.
///
/// The trap of the runtime is the **cause** of the error and not the error
/// itself: the error carries the backtrace of the module on top of it, and
/// the cause is what says what really happened.
fn is_out_of_fuel(error: &wasmtime::Error) -> bool {
    error.downcast_ref::<wasmtime::Trap>() == Some(&wasmtime::Trap::OutOfFuel)
}

/// The Wasm host of one extension.
///
/// The shape of this is the shape of [`crate::session::HostSession`]: the
/// editor asks it to load an extension, to run a command of it, to stop it,
/// and it says what the module said. The difference is only where the module
/// runs.
pub struct WasmSession {
    /// The conversation itself.
    client: WasmClient,
    /// The id of the extension this host serves.
    extension: String,
    /// The questions that are waiting for an answer.
    waiting: BTreeMap<u64, Subject>,
    /// The extensions the module has loaded, with the place they came from.
    activated: BTreeMap<String, LoadedExtension>,
    /// The extensions the module is loading right now, and the question that
    /// asks for it.
    activating: BTreeMap<String, (u64, LoadedExtension)>,
    /// The commands that wait for their extension to be loaded.
    queued: BTreeMap<String, Vec<(String, Value)>>,
    /// Whether the reason of the module was said out loud already.
    told: bool,
    /// Whether the refused memory of the module was said out loud already.
    told_memory: bool,
    /// The most memory one linear memory of the module may have.
    memory_limit: usize,
}

impl WasmSession {
    /// Installs the callback that wakes the owner when module output arrives.
    pub fn set_wake(&mut self, wake: Wake) {
        self.client.set_wake(wake);
    }

    /// Starts the module of an extension and says hello to it, with the
    /// limits of the default.
    ///
    /// The extension is named in the hello, so that the module knows what it
    /// is talking about.
    pub fn start(extension: &ExtensionSpec, editor_version: &str) -> Result<WasmSession, String> {
        Self::start_with_limits(
            extension,
            editor_version,
            WasmLimits::from_the_environment(),
        )
    }

    /// Starts the module of an extension and says hello to it, with the limits
    /// the caller asks for.
    ///
    /// The limits of a module are a ceiling of the editor: the settings of the
    /// editor are what they are, and the environment of the person may only
    /// make them stricter.
    pub fn start_with_limits(
        extension: &ExtensionSpec,
        editor_version: &str,
        limits: WasmLimits,
    ) -> Result<WasmSession, String> {
        let mut client = WasmClient::start(extension, limits)?;
        let id = client.request(
            protocol::INITIALIZE,
            protocol::initialize_params(editor_version, std::slice::from_ref(extension)),
        )?;
        let mut waiting = BTreeMap::new();
        waiting.insert(id, Subject::Handshake);
        Ok(WasmSession {
            client,
            extension: extension.id.clone(),
            waiting,
            activated: BTreeMap::new(),
            activating: BTreeMap::new(),
            queued: BTreeMap::new(),
            told: false,
            told_memory: false,
            memory_limit: limits.memory_bytes,
        })
    }

    /// The id of the extension this host serves.
    pub fn extension(&self) -> &str {
        &self.extension
    }

    /// Whether the module has said hello.
    pub fn is_ready(&self) -> bool {
        !self
            .waiting
            .values()
            .any(|subject| matches!(subject, Subject::Handshake))
    }

    /// Runs a command of an extension.
    ///
    /// The extension is loaded first when it is not loaded yet: the module is
    /// asked to load it, and the command waits for the answer.
    pub fn run_command(
        &mut self,
        command: &str,
        extension: &LoadedExtension,
        arguments: Value,
    ) -> Result<(), String> {
        if extension.id != self.extension {
            return Err(format!(
                "这个宿主只管 {}，不管 {}",
                self.extension, extension.id
            ));
        }
        if self.activated.contains_key(&extension.id) {
            self.send_execute(command, arguments.clone())?;
            return Ok(());
        }
        if self.activating.contains_key(&extension.id) {
            // The module is loading it right now: the command waits for it.
            self.queued
                .entry(extension.id.clone())
                .or_default()
                .push((command.to_owned(), arguments.clone()));
            return Ok(());
        }
        let id = self
            .client
            .request(
                protocol::ACTIVATE,
                protocol::activate_params(&extension.id, &extension.folder, &extension.main),
            )
            .map_err(|error| format!("扩展 {} 加载不了：{error}", extension.id))?;
        self.activating
            .insert(extension.id.clone(), (id, extension.clone()));
        self.waiting
            .insert(id, Subject::Activate(extension.id.clone()));
        self.queued
            .entry(extension.id.clone())
            .or_default()
            .push((command.to_owned(), arguments.clone()));
        Ok(())
    }

    /// Asks the module to load an extension, without running anything of it.
    pub fn load(&mut self, extension: &LoadedExtension) -> Result<(), String> {
        if self.activated.contains_key(&extension.id) || self.activating.contains_key(&extension.id)
        {
            return Ok(());
        }
        let id = self
            .client
            .request(
                protocol::ACTIVATE,
                protocol::activate_params(&extension.id, &extension.folder, &extension.main),
            )
            .map_err(|error| format!("扩展 {} 加载不了：{error}", extension.id))?;
        self.activating
            .insert(extension.id.clone(), (id, extension.clone()));
        self.waiting
            .insert(id, Subject::Activate(extension.id.clone()));
        Ok(())
    }

    /// Asks the module to run a command.
    fn send_execute(&mut self, command: &str, arguments: Value) -> Result<(), String> {
        let id = self
            .client
            .request(
                protocol::EXECUTE_COMMAND,
                protocol::execute_params(command, arguments),
            )
            .map_err(|error| format!("命令 {command} 发不出去：{error}"))?;
        self.waiting
            .insert(id, Subject::Command(command.to_owned()));
        Ok(())
    }

    /// Takes what the module has said since the last time.
    pub fn pump(&mut self) -> Vec<HostEvent> {
        let mut events = Vec::new();
        for message in self.client.drain() {
            match message {
                Ok(Message::Response(response)) => {
                    let Some(subject) = self.waiting.remove(&response.id) else {
                        // An answer to something that was not asked: the
                        // module is talking about a conversation of its own.
                        events.push(HostEvent::Broken(format!(
                            "宿主回答了一个没有问过的问题（{}）",
                            response.id
                        )));
                        continue;
                    };
                    let error = response
                        .error
                        .map(|error| format!("{}（{}）", error.message, error.code));
                    if let Subject::Activate(extension) = &subject {
                        let loaded = self.activating.remove(extension);
                        if error.is_none()
                            && let Some((_, loaded)) = loaded
                        {
                            self.activated.insert(extension.clone(), loaded);
                        }
                    }
                    events.push(HostEvent::Answer {
                        subject: subject.clone(),
                        result: response.result,
                        error: error.clone(),
                    });
                    if let Subject::Activate(extension) = &subject {
                        self.run_the_queued(extension, error.as_deref(), &mut events);
                    }
                }
                Ok(Message::Notification(notification)) => {
                    let Some(text) = protocol::text_of(&notification) else {
                        continue;
                    };
                    if notification.method == protocol::SHOW_MESSAGE {
                        events.push(HostEvent::Message(text));
                    } else {
                        events.push(HostEvent::Log(text));
                    }
                }
                Ok(Message::Request(request)) => {
                    // The module asks the editor something: the answer goes
                    // back with the number of the question, so that the
                    // module knows which question is answered.
                    events.push(HostEvent::Asked {
                        id: request.id,
                        method: request.method,
                        params: request.params,
                    });
                }
                Err(error) => events.push(HostEvent::Broken(error)),
            }
        }
        for line in self.client.take_error_lines() {
            events.push(HostEvent::Log(line));
        }
        if self.client.memory_was_refused() && !self.told_memory {
            // The module asked for more memory than it may have and did not
            // get it. The module says nothing about it, so the editor says
            // it: a person has to know that the extension wanted more room.
            self.told_memory = true;
            events.push(HostEvent::Message(format!(
                "扩展 {} 要的内存超过了限额（{} MB），它没有拿到那点内存",
                self.extension,
                self.memory_limit / (1024 * 1024)
            )));
        }
        if !self.client.is_running() {
            if let Some(reason) = self.client.the_reason()
                && !reason.is_empty()
                && !self.told
            {
                // The module stopped with a reason: the person has to know.
                self.told = true;
                events.push(HostEvent::Broken(format!("Wasm 模块停了：{reason}")));
            }
            if !self.waiting.is_empty() {
                self.waiting.clear();
                self.activating.clear();
                self.queued.clear();
                events.push(HostEvent::Gone);
            }
        }
        events
    }

    /// Runs the commands that waited for their extension to be loaded.
    fn run_the_queued(
        &mut self,
        extension: &str,
        error: Option<&str>,
        events: &mut Vec<HostEvent>,
    ) {
        let Some(commands) = self.queued.remove(extension) else {
            return;
        };
        for (command, arguments) in commands {
            match error {
                Some(error) => events.push(HostEvent::Answer {
                    subject: Subject::Command(command),
                    result: None,
                    error: Some(format!("扩展 {extension} 没有加载起来：{error}")),
                }),
                None => {
                    if let Err(error) = self.send_execute(&command, arguments) {
                        events.push(HostEvent::Answer {
                            subject: Subject::Command(command),
                            result: None,
                            error: Some(error),
                        });
                    }
                }
            }
        }
    }

    /// Asks the module to stop, and the extensions that are loaded to stop
    /// with it.
    ///
    /// An extension that is loaded is asked to **deactivate** first: it may
    /// hold a file of its own, and only the module can let go of it. The
    /// module is stopped afterwards.
    ///
    /// The wait is **bounded**: a module that does not answer is a module
    /// that is not there any more, and the editor must not wait for it for
    /// ever.
    pub fn shutdown(mut self) -> Vec<Deactivation> {
        let deadline = Instant::now() + GOODBYE_TIMEOUT;
        let mut pending: BTreeSet<String> = BTreeSet::new();
        let known: Vec<LoadedExtension> = self
            .activated
            .values()
            .chain(self.activating.values().map(|(_, extension)| extension))
            .cloned()
            .collect();
        for extension in known {
            let Ok(id) = self.client.request(
                protocol::DEACTIVATE,
                protocol::deactivate_params(&extension.id, &extension.folder, &extension.main),
            ) else {
                continue;
            };
            self.waiting
                .insert(id, Subject::Deactivate(extension.id.clone()));
            pending.insert(extension.id.clone());
        }
        let mut outcomes = Vec::new();
        while !pending.is_empty() && Instant::now() < deadline {
            let mut gone = false;
            for event in self.pump() {
                match event {
                    HostEvent::Answer {
                        subject: Subject::Deactivate(extension),
                        error,
                        ..
                    } => {
                        pending.remove(&extension);
                        outcomes.push(Deactivation {
                            id: extension,
                            error,
                        });
                    }
                    HostEvent::Gone => gone = true,
                    _ => {}
                }
            }
            if gone {
                // The module is not there any more: waiting for it would be
                // waiting for ever.
                break;
            }
            if !pending.is_empty() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        // The ones that did not answer are said out loud too.
        for extension in pending {
            outcomes.push(Deactivation {
                id: extension,
                error: Some("宿主没有回答".to_owned()),
            });
        }
        self.client.stop();
        outcomes
    }

    /// Answers a question of the module.
    ///
    /// The number of the question is the number of the answer: the module
    /// may have more than one question waiting at the same time, and the
    /// answer has to find its own.
    pub fn answer(&mut self, id: u64, result: Value) -> Result<(), String> {
        self.client
            .answer(id, result)
            .map_err(|error| format!("答案发不出去：{error}"))
    }

    /// Answers a question of the module that cannot be answered.
    pub fn refuse(&mut self, id: u64, code: i64, message: &str) -> Result<(), String> {
        self.client
            .refuse(id, code, message)
            .map_err(|error| format!("回绝发不出去：{error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    /// The module of the checks: a tiny WASI program that speaks the
    /// protocol and that tries to leave its folder.
    ///
    /// It is written in WAT and turned into bytes by `wat`, so the checks do
    /// not need a compiled `.wasm` file of their own.
    ///
    /// What it does, for every line it reads:
    ///
    /// * it opens the file of its own folder — that one has to open;
    /// * it opens the file **above** its folder — that one must not;
    /// * it opens that same file **by its whole name** — that one must not
    ///   either;
    /// * it answers with the line it read, so that the check can see that the
    ///   question really arrived, and with a number that says what the
    ///   sandbox did: `0` held, `1` the file above opened, `2` the whole
    ///   name opened, `3` the file of the extension did not open.
    const MODULE: &str = r#"(module
  (import "wasi_snapshot_preview1" "fd_read"
    (func $fd_read (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_write"
    (func $fd_write (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_close"
    (func $fd_close (param i32) (result i32)))
  (import "wasi_snapshot_preview1" "path_open"
    (func $path_open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))

  (memory (export "memory") 2)

  (data (i32.const 128) "inside.txt")
  (data (i32.const 256) "../secret.txt")
  (data (i32.const 384) "@@SECRET@@")
  (data (i32.const 6300) "{\"jsonrpc\":\"2.0\",\"id\":")
  (data (i32.const 6400) ",\"result\":{\"sandbox\":\"")
  (data (i32.const 6500) "\",\"echo\":")
  (data (i32.const 6600) "}}\n")

  ;; copies $len bytes from $src to $dst
  (func $copy (param $src i32) (param $len i32) (param $dst i32)
    (local $i i32)
    (block $done
      (loop $loop
        (br_if $done (i32.ge_u (local.get $i) (local.get $len)))
        (i32.store8
          (i32.add (local.get $dst) (local.get $i))
          (i32.load8_u (i32.add (local.get $src) (local.get $i))))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $loop))))

  ;; finds the four bytes of $pat in the buffer; -1 when they are not there
  (func $find (param $buf i32) (param $len i32) (param $pat i32) (result i32)
    (local $i i32)
    (block $done
      (loop $loop
        (br_if $done (i32.gt_u (i32.add (local.get $i) (i32.const 4)) (local.get $len)))
        (if (i32.eq
              (i32.load align=1 (i32.add (local.get $buf) (local.get $i)))
              (local.get $pat))
          (then (return (local.get $i))))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $loop)))
    (i32.const -1))

  ;; copies the number of the question into $out; how many digits it has
  (func $copy_id (param $buf i32) (param $len i32) (param $out i32) (result i32)
    (local $pos i32) (local $i i32) (local $n i32) (local $c i32)
    (local.set $pos
      (call $find (local.get $buf) (local.get $len) (i32.const 0x22646922)))
    (if (i32.eq (local.get $pos) (i32.const -1))
      (then (return (i32.const 0))))
    (if (i32.ne
          (i32.load8_u
            (i32.add (local.get $buf) (i32.add (local.get $pos) (i32.const 4))))
          (i32.const 58))
      (then (return (i32.const 0))))
    (local.set $i (i32.add (local.get $pos) (i32.const 5)))
    (block $done
      (loop $loop
        (br_if $done (i32.ge_u (local.get $i) (local.get $len)))
        (local.set $c (i32.load8_u (i32.add (local.get $buf) (local.get $i))))
        (br_if $done (i32.lt_u (local.get $c) (i32.const 48)))
        (br_if $done (i32.gt_u (local.get $c) (i32.const 57)))
        (i32.store8 (i32.add (local.get $out) (local.get $n)) (local.get $c))
        (local.set $n (i32.add (local.get $n) (i32.const 1)))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $loop)))
    (local.get $n))

  (func (export "_start")
    (local $errno i32) (local $len i32) (local $n i32) (local $idlen i32)
    (local $inside i32) (local $above i32) (local $whole i32) (local $state i32)
    ;; the buffer of the reading
    (i32.store (i32.const 0) (i32.const 2048))
    (i32.store (i32.const 4) (i32.const 4096))
    (block $done
      (loop $again
        (local.set $errno
          (call $fd_read (i32.const 0) (i32.const 0) (i32.const 1) (i32.const 16)))
        (br_if $done (i32.ne (local.get $errno) (i32.const 0)))
        (local.set $len (i32.load (i32.const 16)))
        (br_if $done (i32.eqz (local.get $len)))
        ;; the newline at the end of the line is not part of the line
        (if (i32.eq
              (i32.load8_u
                (i32.add (i32.const 2048) (i32.sub (local.get $len) (i32.const 1))))
              (i32.const 10))
          (then (local.set $len (i32.sub (local.get $len) (i32.const 1)))))
        ;; the file of the extension itself has to open
        (local.set $inside
          (call $path_open
            (i32.const 3) (i32.const 0) (i32.const 128) (i32.const 10)
            (i32.const 0) (i64.const 2) (i64.const 0) (i32.const 0) (i32.const 64)))
        (if (i32.eqz (local.get $inside))
          (then (drop (call $fd_close (i32.load (i32.const 64))))))
        ;; the file above the folder must not open
        (local.set $above
          (call $path_open
            (i32.const 3) (i32.const 0) (i32.const 256) (i32.const 13)
            (i32.const 0) (i64.const 2) (i64.const 0) (i32.const 0) (i32.const 64)))
        (if (i32.eqz (local.get $above))
          (then (drop (call $fd_close (i32.load (i32.const 64))))))
        ;; and the file by its whole name must not open either
        (local.set $whole
          (call $path_open
            (i32.const 3) (i32.const 0) (i32.const 384) (i32.const @@SECRET_LEN@@)
            (i32.const 0) (i64.const 2) (i64.const 0) (i32.const 0) (i32.const 64)))
        (if (i32.eqz (local.get $whole))
          (then (drop (call $fd_close (i32.load (i32.const 64))))))
        ;; what the sandbox did
        (local.set $state (i32.const 0))
        (if (i32.ne (local.get $inside) (i32.const 0))
          (then (local.set $state (i32.const 3)))
          (else
            (if (i32.eqz (local.get $above))
              (then (local.set $state (i32.const 1)))
              (else
                (if (i32.eqz (local.get $whole))
                  (then (local.set $state (i32.const 2))))))))
        ;; the answer
        (call $copy (i32.const 6300) (i32.const 22) (i32.const 16384))
        (local.set $n (i32.const 22))
        (local.set $idlen
          (call $copy_id
            (i32.const 2048) (local.get $len)
            (i32.add (i32.const 16384) (local.get $n))))
        (local.set $n (i32.add (local.get $n) (local.get $idlen)))
        (call $copy (i32.const 6400) (i32.const 22) (i32.add (i32.const 16384) (local.get $n)))
        (local.set $n (i32.add (local.get $n) (i32.const 22)))
        (i32.store8
          (i32.add (i32.const 16384) (local.get $n))
          (i32.add (local.get $state) (i32.const 48)))
        (local.set $n (i32.add (local.get $n) (i32.const 1)))
        (call $copy (i32.const 6500) (i32.const 9) (i32.add (i32.const 16384) (local.get $n)))
        (local.set $n (i32.add (local.get $n) (i32.const 9)))
        ;; the question itself, as it came
        (call $copy (i32.const 2048) (local.get $len) (i32.add (i32.const 16384) (local.get $n)))
        (local.set $n (i32.add (local.get $n) (local.get $len)))
        (call $copy (i32.const 6600) (i32.const 3) (i32.add (i32.const 16384) (local.get $n)))
        (local.set $n (i32.add (local.get $n) (i32.const 3)))
        ;; and it is written out
        (i32.store (i32.const 32) (i32.const 16384))
        (i32.store (i32.const 36) (local.get $n))
        (drop (call $fd_write (i32.const 1) (i32.const 32) (i32.const 1) (i32.const 48)))
        (br $again)))
  )
)"#;

    /// A module that never comes back from its first question: it burns the
    /// CPU of its budget and waits for the end of the world.
    ///
    /// It does not read a line and it does not write a line: the only thing
    /// it does is to spin, and the budget of the CPU is what stops it.
    const BUSY: &str = r#"(module
  (func (export "_start")
    (loop $again (br $again))))"#;

    /// A module that asks for more memory than it may have.
    ///
    /// It grows its memory by a hundred pages — more than the limit of the
    /// check — and it says what the runtime answered: `GROW-REFUSED` when the
    /// growth was refused, `GROW-OK` when it was not. And then it goes on
    /// living: every line it reads gets an `ALIVE`, so that the check can
    /// see that the module is still there.
    ///
    /// Everything the check reads goes to the error output of the module, with
    /// the newline at the end of it: the host reads whole lines only. The
    /// hello of the editor is answered on the real output, with the number
    /// one — the hello is always the first question of the conversation, and
    /// so its number is always one.
    const GREEDY: &str = r#"(module
  (import "wasi_snapshot_preview1" "fd_read"
    (func $fd_read (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_write"
    (func $fd_write (param i32 i32 i32 i32) (result i32)))

  (memory (export "memory") 2)

  (data (i32.const 100) "GROW-REFUSED\n")
  (data (i32.const 200) "GROW-OK\n")
  (data (i32.const 300) "ALIVE\n")
  (data (i32.const 500) "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":true}}\n")

  ;; writes a text to an output of the module
  (func $write (param $fd i32) (param $text i32) (param $len i32)
    (i32.store (i32.const 0) (local.get $text))
    (i32.store (i32.const 4) (local.get $len))
    (drop (call $fd_write (local.get $fd) (i32.const 0) (i32.const 1) (i32.const 8))))

  (func (export "_start")
    (local $grow i32) (local $errno i32) (local $len i32) (local $first i32)
    (local.set $first (i32.const 1))
    ;; the growth that does not fit
    (local.set $grow (memory.grow (i32.const 100)))
    (if (i32.eq (local.get $grow) (i32.const -1))
      (then (call $write (i32.const 2) (i32.const 100) (i32.const 13)))
      (else (call $write (i32.const 2) (i32.const 200) (i32.const 8))))
    ;; and the module lives on: every line it reads gets an answer, and the
    ;; first line is the hello of the editor
    (block $done
      (loop $again
        (i32.store (i32.const 0) (i32.const 2048))
        (i32.store (i32.const 4) (i32.const 4096))
        (local.set $errno
          (call $fd_read (i32.const 0) (i32.const 0) (i32.const 1) (i32.const 16)))
        (br_if $done (i32.ne (local.get $errno) (i32.const 0)))
        (local.set $len (i32.load (i32.const 16)))
        (br_if $done (i32.eqz (local.get $len)))
        (call $write (i32.const 2) (i32.const 300) (i32.const 6))
        (if (local.get $first)
          (then
            (local.set $first (i32.const 0))
            (call $write (i32.const 1) (i32.const 500) (i32.const 46))))
        (br $again)))))"#;

    /// The limits of the environment are for the whole process: a check that
    /// changes them must not run at the same time as a check that starts a
    /// module.
    fn the_environment() -> std::sync::MutexGuard<'static, ()> {
        static THE_ENVIRONMENT: Mutex<()> = Mutex::new(());
        THE_ENVIRONMENT
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Writes a module of the checks into the folder of the extension.
    fn a_module(folder: &Path, source: &str) {
        let bytes =
            wat::parse_str(source).unwrap_or_else(|error| panic!("the module is written: {error}"));
        std::fs::write(folder.join("one.wasm"), bytes).expect("the module is written");
    }

    /// The folder of an extension, with a file of its own and a file that is
    /// **above** it.
    ///
    /// The folder of the extension is the one the module is given: the file
    /// above it is the one it must not reach.
    fn an_extension(name: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
        // The build directory is writable on Windows runners that cannot
        // create files in the user's temporary directory.
        let executable = std::env::current_exe().expect("the test executable has a path");
        let build_dir = executable
            .parent()
            .expect("the test executable has a directory");
        let root = tempfile::Builder::new()
            .prefix(&format!("mobius-wasm-{name}-"))
            .tempdir_in(build_dir)
            .expect("the temporary test directory is created");
        let folder = root.path().join("one");
        std::fs::create_dir_all(&folder).expect("the folder of the extension is made");
        std::fs::write(folder.join("inside.txt"), "inside").expect("the file is written");
        let secret = root.path().join("secret.txt");
        std::fs::write(&secret, "secret").expect("the secret is written");
        (root, folder, secret)
    }

    /// The whole name of a file, the way WASI wants it.
    fn the_whole_name(path: &Path) -> String {
        let text = path.to_string_lossy().replace('\\', "/");
        text.strip_prefix("//?/").map(str::to_owned).unwrap_or(text)
    }

    /// Writes the module of the checks into the folder of the extension.
    fn the_module(folder: &Path, secret: &Path) {
        let secret = the_whole_name(secret);
        let source = MODULE
            .replace("@@SECRET@@", &secret)
            .replace("@@SECRET_LEN@@", &secret.len().to_string());
        let bytes = wat::parse_str(&source)
            .unwrap_or_else(|error| panic!("the module is written: {error}"));
        std::fs::write(folder.join("one.wasm"), bytes).expect("the module is written");
    }

    /// The extension the host is told about.
    fn the_spec(folder: &Path) -> ExtensionSpec {
        ExtensionSpec {
            id: "one".to_owned(),
            folder: folder.display().to_string(),
            main: "./one.wasm".to_owned(),
            activation: Vec::new(),
            permissions: Vec::new(),
        }
    }

    /// Collects the events of the module until the wanted one is there.
    fn wait_for<F>(session: &mut WasmSession, wanted: F) -> Vec<HostEvent>
    where
        F: Fn(&[HostEvent]) -> bool,
    {
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut seen: Vec<HostEvent> = Vec::new();
        while Instant::now() < deadline {
            seen.extend(session.pump());
            if wanted(&seen) {
                return seen;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("nothing the module said was wanted; it said {seen:?}");
    }

    /// Whether one of the events is an answer about that subject.
    fn answered(events: &[HostEvent], subject: &Subject) -> Option<HostEvent> {
        events
            .iter()
            .find(|event| matches!(event, HostEvent::Answer { subject: one, .. } if one == subject))
            .cloned()
    }

    /// The result of an answer, when the answer was a good one.
    fn the_result(events: &[HostEvent], subject: &Subject) -> Value {
        match answered(events, subject) {
            Some(HostEvent::Answer { result, error, .. }) => {
                assert!(error.is_none(), "got {error:?}");
                result.expect("the module answered")
            }
            other => panic!("expected an answer about {subject:?}, got {other:?}"),
        }
    }

    /// The reason why the module did not start.
    fn the_reason(started: Result<WasmSession, String>) -> String {
        match started {
            Ok(_) => panic!("the module started"),
            Err(reason) => reason,
        }
    }

    #[test]
    fn the_module_says_hello_and_answers_a_command() {
        let _environment = the_environment();
        let (_root, folder, secret) = an_extension("hello");
        the_module(&folder, &secret);
        let spec = the_spec(&folder);
        let mut session = WasmSession::start(&spec, "0.10.0").expect("the module starts");

        // The handshake is answered: the module speaks the same protocol as a
        // host process does.
        let events = wait_for(&mut session, |events| {
            answered(events, &Subject::Handshake).is_some()
        });
        let hello = the_result(&events, &Subject::Handshake);
        assert_eq!(hello["echo"]["method"], "initialize");
        assert!(session.is_ready(), "the module said hello");

        // A command loads its extension first and runs afterwards.
        let extension = LoadedExtension::new("one", &spec.folder, "./one.wasm");
        session
            .run_command("one.go", &extension, serde_json::Value::Null)
            .expect("the command is asked for");
        let events = wait_for(&mut session, |events| {
            answered(events, &Subject::Command("one.go".to_owned())).is_some()
        });
        let loading = the_result(&events, &Subject::Activate("one".to_owned()));
        assert_eq!(loading["echo"]["method"], "activate");
        let run = the_result(&events, &Subject::Command("one.go".to_owned()));
        assert_eq!(run["echo"]["method"], "executeCommand");
        assert_eq!(run["echo"]["params"]["command"], "one.go");

        session.shutdown();
    }

    #[test]
    fn the_module_cannot_leave_its_folder() {
        let _environment = the_environment();
        let (_root, folder, secret) = an_extension("sandbox");
        the_module(&folder, &secret);
        let spec = the_spec(&folder);
        let mut session = WasmSession::start(&spec, "0.10.0").expect("the module starts");
        wait_for(&mut session, |events| {
            answered(events, &Subject::Handshake).is_some()
        });

        let extension = LoadedExtension::new("one", &spec.folder, "./one.wasm");
        session
            .run_command("one.go", &extension, serde_json::Value::Null)
            .expect("the command is asked for");
        let events = wait_for(&mut session, |events| {
            answered(events, &Subject::Command("one.go".to_owned())).is_some()
        });
        let run = the_result(&events, &Subject::Command("one.go".to_owned()));
        // `0` is the sandbox holding: the file of the extension opened, and
        // the two files outside of it did not.
        assert_eq!(
            run["sandbox"], "0",
            "the module reached a file outside of its folder: {run}"
        );
        session.shutdown();
    }

    #[test]
    fn an_extension_that_is_loaded_is_stopped_before_the_module_is_stopped() {
        let _environment = the_environment();
        let (_root, folder, secret) = an_extension("stop");
        the_module(&folder, &secret);
        let spec = the_spec(&folder);
        let mut session = WasmSession::start(&spec, "0.10.0").expect("the module starts");
        wait_for(&mut session, |events| {
            answered(events, &Subject::Handshake).is_some()
        });
        let extension = LoadedExtension::new("one", &spec.folder, "./one.wasm");
        session
            .run_command("one.go", &extension, serde_json::Value::Null)
            .expect("the command is asked for");
        wait_for(&mut session, |events| {
            answered(events, &Subject::Activate("one".to_owned())).is_some()
        });

        let outcomes = session.shutdown();
        assert_eq!(outcomes.len(), 1, "the extension was asked to stop");
        let outcome = &outcomes[0];
        assert_eq!(outcome.id, "one", "the extension that was loaded");
        assert_eq!(outcome.error, None, "the extension stopped: {outcome:?}");
    }

    #[test]
    fn a_module_that_is_not_wasm_says_why() {
        let (_root, folder, _) = an_extension("broken");
        std::fs::write(folder.join("one.wasm"), "this is not a module")
            .expect("the file is written");
        let spec = the_spec(&folder);
        let said = the_reason(WasmSession::start(&spec, "0.10.0"));
        assert!(said.contains("不合法"), "got {said}");
    }

    #[test]
    fn a_module_that_is_not_a_wasi_program_says_why() {
        let (_root, folder, _) = an_extension("no-start");
        let bytes = wat::parse_str("(module (memory (export \"memory\") 1))")
            .expect("the module is written");
        std::fs::write(folder.join("one.wasm"), bytes).expect("the file is written");
        let spec = the_spec(&folder);
        let said = the_reason(WasmSession::start(&spec, "0.10.0"));
        assert!(said.contains("_start"), "got {said}");
    }

    #[test]
    fn a_module_that_is_not_there_says_why() {
        let (_root, folder, _) = an_extension("missing");
        let spec = the_spec(&folder);
        let said = the_reason(WasmSession::start(&spec, "0.10.0"));
        assert!(said.contains("读不出来"), "got {said}");
    }

    #[test]
    fn a_module_that_is_outside_of_its_folder_says_why() {
        let (_root, folder, _) = an_extension("outside");
        let spec = ExtensionSpec {
            id: "one".to_owned(),
            folder: folder.display().to_string(),
            main: "../one.wasm".to_owned(),
            activation: Vec::new(),
            permissions: Vec::new(),
        };
        let said = the_reason(WasmSession::start(&spec, "0.10.0"));
        assert!(said.contains("文件夹里"), "got {said}");
    }

    #[test]
    fn a_module_that_spends_the_cpu_it_was_given_is_stopped_with_a_reason() {
        let _environment = the_environment();
        let (_root, folder, _) = an_extension("cpu");
        a_module(&folder, BUSY);
        let spec = the_spec(&folder);
        // The budget of the CPU is made small, so that the module runs out
        // of it at once.
        unsafe { std::env::set_var(CPU_BUDGET_VARIABLE, "10000") };
        let mut session = WasmSession::start(&spec, "0.10.0").expect("the module starts");
        unsafe { std::env::remove_var(CPU_BUDGET_VARIABLE) };

        let events = wait_for(&mut session, |events| {
            events
                .iter()
                .any(|event| matches!(event, HostEvent::Broken(text) if text.contains("CPU 额度")))
        });
        let reason = events
            .iter()
            .find_map(|event| match event {
                HostEvent::Broken(text) => Some(text.clone()),
                _ => None,
            })
            .expect("the reason why the module stopped");
        // The reason is in words the person understands, and it says that it
        // is a budget and not a rate.
        assert!(reason.contains("CPU 额度"), "got {reason}");
        assert!(reason.contains("总和"), "got {reason}");
        // The trap of the runtime is not what the person is shown.
        assert!(!reason.contains("all fuel consumed"), "got {reason}");
        session.shutdown();
    }

    #[test]
    fn a_module_that_asks_for_more_memory_than_it_may_have_is_refused_and_lives_on() {
        let _environment = the_environment();
        let (_root, folder, _) = an_extension("memory");
        a_module(&folder, GREEDY);
        let spec = the_spec(&folder);
        let mut session = WasmSession::start_with_limits(
            &spec,
            "0.10.0",
            WasmLimits {
                cpu_budget: CPU_BUDGET,
                memory_bytes: 1024 * 1024,
            },
        )
        .expect("the module starts");
        // The module reads the hello of the editor and the command of the
        // extension: two lines, and it is still there for both of them.
        let extension = LoadedExtension::new("one", &spec.folder, "./one.wasm");
        session
            .run_command("one.go", &extension, serde_json::Value::Null)
            .expect("the command is asked for");

        let events = wait_for(&mut session, |events| {
            events
                .iter()
                .any(|event| matches!(event, HostEvent::Log(text) if text.contains("GROW-REFUSED")))
                && events
                    .iter()
                    .filter(|event| matches!(event, HostEvent::Log(text) if text.contains("ALIVE")))
                    .count()
                    >= 2
        });
        // The growth was refused: the module was told -1, and it did not die.
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, HostEvent::Broken(_))),
            "the module broke: {events:?}"
        );
        assert!(session.client.is_running(), "the module is still there");
        // And the person is told that the memory of the extension was
        // refused.
        assert!(
            events
                .iter()
                .any(|event| matches!(event, HostEvent::Message(text) if text.contains("内存"))),
            "the refused memory was not said out loud: {events:?}"
        );
        session.client.stop();
    }

    #[test]
    fn the_environment_may_make_the_limits_stricter_and_never_looser() {
        let _environment = the_environment();
        // A number that is not a number is not a number: the default stands.
        let limits = WasmLimits::of(Some("not a number"), None);
        assert_eq!(limits, WasmLimits::default());
        // A smaller budget is a smaller budget.
        let limits = WasmLimits::of(Some("1234"), Some("8"));
        assert_eq!(limits.cpu_budget, 1234);
        assert_eq!(limits.memory_bytes, 8 * 1024 * 1024);
        // A bigger one is not bigger than the ceiling of the editor.
        let limits = WasmLimits::of(Some("2000000000000"), Some("4096"));
        assert_eq!(limits.cpu_budget, CPU_BUDGET);
        assert_eq!(limits.memory_bytes, MEMORY_LIMIT_BYTES);
    }
}
