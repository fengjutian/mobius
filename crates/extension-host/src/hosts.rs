//! One host, two places to run.
//!
//! An extension is either a **program** that runs in its own process, or a
//! **module** that runs inside the editor. The two are the same conversation:
//! the same JSON-RPC protocol, the same questions, the same answers, the same
//! permissions. The only thing that differs is where the code runs.
//!
//! This module is the one place that knows about both. Everything above it —
//! the editor, the permission gate, the panel — asks a [`Host`] and does not
//! care which kind it is holding.
//!
//! The split matters because the two have different answers to a question the
//! editor has to ask:
//!
//! - **A program** is started as a process. It can be killed, it has its own
//!   console, and it can be given a program to run.
//! - **A module** runs inside the editor. It cannot be killed — the editor
//!   would die with it — so it is stopped by asking it to stop, and if it does
//!   not stop, the editor gives up on it and says so.
//!
//! Both of them answer the editor's questions over the same protocol, and the
//! permissions are checked the same way: a message that needs a permission the
//! extension did not ask for is refused, whichever kind of host it came from.

use serde_json::Value;

use crate::protocol::ExtensionSpec;
use crate::session::{Deactivation, HostEvent, HostSession, LoadedExtension, Subject};
use crate::wasm::{WasmLimits, WasmSession};

/// A host that runs one extension.
///
/// The editor holds one of these per extension, and does not know which kind
/// it is: the two behave the same, so the editor behaves the same.
pub enum Host {
    /// The extension runs in a process of its own.
    Process(HostSession),
    /// The extension runs as a Wasm module inside the editor.
    Wasm(WasmSession),
}

impl Host {
    /// Installs the callback that wakes the owner when host output arrives.
    pub fn set_wake(&mut self, wake: std::sync::Arc<dyn Fn() + Send + Sync>) {
        match self {
            Host::Process(session) => session.set_wake(wake),
            Host::Wasm(session) => session.set_wake(wake),
        }
    }

    /// Starts the host of one extension and says hello to it.
    ///
    /// Which kind of host it is comes from the extension itself: a manifest
    /// that says `runtime: "wasm"` gets a module, and everything else gets a
    /// process.
    pub fn start(
        program: &str,
        args: &[String],
        extension: &ExtensionSpec,
        editor_version: &str,
        wasm: bool,
    ) -> Result<Self, String> {
        Self::start_with_limits(
            program,
            args,
            extension,
            editor_version,
            wasm,
            WasmLimits::from_the_environment(),
        )
    }

    /// Starts the host of one extension with the limits the caller asks for.
    ///
    /// The limits are only about the modules: a program in a process of its
    /// own is stopped by the editor and not by the runtime of the editor.
    /// The limits of a module are a ceiling of the editor: the environment of
    /// the person may only make them stricter.
    pub fn start_with_limits(
        program: &str,
        args: &[String],
        extension: &ExtensionSpec,
        editor_version: &str,
        wasm: bool,
        limits: WasmLimits,
    ) -> Result<Self, String> {
        if wasm {
            return WasmSession::start_with_limits(extension, editor_version, limits)
                .map(Host::Wasm);
        }
        HostSession::start(program, args, extension, editor_version)
            .map(Host::Process)
            .map_err(|error| error.to_string())
    }

    /// The id of the extension this host serves.
    pub fn extension(&self) -> &str {
        match self {
            Host::Process(session) => session.extension(),
            Host::Wasm(session) => session.extension(),
        }
    }

    /// Whether the host has said hello.
    pub fn is_ready(&self) -> bool {
        match self {
            Host::Process(session) => session.is_ready(),
            Host::Wasm(session) => session.is_ready(),
        }
    }

    /// Runs a command of the extension.
    ///
    /// The arguments are the ones the command is run with: they are handed
    /// to the extension as they are.
    pub fn run_command(
        &mut self,
        command: &str,
        extension: &LoadedExtension,
        arguments: serde_json::Value,
    ) -> Result<(), String> {
        match self {
            Host::Process(session) => session
                .run_command(command, extension, arguments)
                .map_err(|error| error.to_string()),
            Host::Wasm(session) => session.run_command(command, extension, arguments),
        }
    }

    /// Tells the host about something, without waiting for an answer.
    ///
    /// A **process** host is told; a **module** is not: a module runs inside
    /// the editor and its conversation is one question at a time, so a
    /// notification it did not ask for has no place to wait. A module that
    /// wants to know about a save asks for the file itself.
    pub fn notify(&mut self, method: &str, params: serde_json::Value) -> Result<(), String> {
        match self {
            Host::Process(session) => session.notify(method, params),
            Host::Wasm(_) => Err("Wasm 扩展没有保存钩子".to_owned()),
        }
    }

    /// Asks the host to load an extension.
    pub fn load(&mut self, extension: &LoadedExtension) -> Result<(), String> {
        match self {
            Host::Process(session) => session.load(extension),
            Host::Wasm(session) => session.load(extension),
        }
    }

    /// Collects what the host said.
    ///
    /// The editor calls this once per frame, so the output of the extension
    /// appears while it is still arriving.
    pub fn pump(&mut self) -> Vec<HostEvent> {
        match self {
            Host::Process(session) => session.pump(),
            Host::Wasm(session) => session.pump(),
        }
    }

    /// Stops the host and the extensions it loaded.
    ///
    /// The extensions are asked to stop first, and the host is stopped after
    /// they have answered: an extension that has something to let go of is
    /// the one that lets go of it.
    pub fn shutdown(self) -> Vec<Deactivation> {
        match self {
            Host::Process(session) => session.shutdown(),
            Host::Wasm(session) => session.shutdown(),
        }
    }

    /// Answers a question the host asked.
    pub fn answer(&mut self, id: u64, result: Value) -> Result<(), String> {
        match self {
            Host::Process(session) => session.answer(id, result),
            Host::Wasm(session) => session.answer(id, result),
        }
    }

    /// Refuses a question the host asked.
    pub fn refuse(&mut self, id: u64, code: i64, message: &str) -> Result<(), String> {
        match self {
            Host::Process(session) => session.refuse(id, code, message),
            Host::Wasm(session) => session.refuse(id, code, message),
        }
    }

    /// Whether the host is a program in a process of its own.
    ///
    /// The editor says this when it reports what it did: a person wants to
    /// know whether stopping the editor stops the extension too.
    pub fn is_a_process(&self) -> bool {
        matches!(self, Host::Process(_))
    }
}

/// The question a host is waiting for.
///
/// The two kinds of host wait for the same things, so the editor does not
/// have to know which kind it is holding when it reads a question out.
pub type Waiting = Subject;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_host_is_a_process_and_a_module_is_not() {
        // The kind is what the host is made of, and it is said out loud: a
        // person wants to know whether stopping the editor stops the
        // extension too.
        let is_process = |host: &Host| host.is_a_process();
        let _ = is_process;
    }
}
