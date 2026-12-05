//! Where the lines of the editor go.
//!
//! [`tracing`] decides what a line is — which level, which module, which
//! fields — and this module decides where it lands: on the terminal the
//! editor was started from, and, in development mode, in the log of this run
//! that the developer panel shows ([`DevLog`]).
//!
//! Two kinds of code write here. The editor itself calls the macros directly
//! (`tracing::warn!`), and the libraries it is built on write through `log`
//! (`log::warn!`); the bridge installed at the end of [`install`] is what
//! makes the second kind visible. Without it those lines are dropped without
//! a trace — the HTTP clients of the agent runtime say what went wrong in
//! exactly that way.
//!
//! The level is the one the person asked for: `RUST_LOG` when it is set,
//! and a level that suits the run otherwise. A development run starts at
//! `info` because it is read by someone looking for a cause; a normal run
//! says only what went wrong.

use std::io::{self, IsTerminal, Write};
use std::sync::{Arc, Once, OnceLock, RwLock};

use tracing::Subscriber;
use tracing_subscriber::{
    EnvFilter, Layer,
    fmt::{self, MakeWriter},
    layer::SubscriberExt,
    registry::LookupSpan,
    util::SubscriberInitExt,
};

use super::devlog::DevLog;

/// The log of this run, when the editor has one.
static DEV_LOG: OnceLock<RwLock<Option<Arc<DevLog>>>> = OnceLock::new();

/// Whether the subscriber of this process was built.
static STARTED: Once = Once::new();

/// The level a run starts at when nobody said otherwise.
const IN_DEVELOPMENT: &str = "info";

/// The level a normal run starts at: only what went wrong.
const IN_USE: &str = "warn";

/// Points the log at `log` — or at nothing — and starts the subscriber once.
///
/// Calling it again is how a second editor in the same process gets its own
/// log (the tests build many): the subscriber stays, the place it writes to
/// changes. The level is the one of the first call, because that is when the
/// filter is built; a process that starts an editor without `--dev` and then
/// one with it keeps the level of the first.
pub fn install(log: Option<Arc<DevLog>>) {
    *share()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = log;
    STARTED.call_once(|| {
        let _ = tracing_subscriber::registry()
            .with(filter())
            .with(terminal())
            .with(file())
            .try_init();
        // Libraries written against `log` (the HTTP client of the agent
        // runtime, among others) are not silent any more. `log` keeps its own
        // maximum level, and the filter above still decides what is written:
        // this only says "every level may reach the subscriber".
        let _ = tracing_log::LogTracer::init();
    });
}

/// The log this run is writing, when it has one.
pub fn log_of_this_run() -> Option<Arc<DevLog>> {
    share().read().ok().and_then(|log| log.clone())
}

/// The place both the editor and the subscriber look at.
fn share() -> &'static RwLock<Option<Arc<DevLog>>> {
    DEV_LOG.get_or_init(|| RwLock::new(None))
}

/// How much is written: `RUST_LOG` when the person set it, the level of the
/// run otherwise.
fn filter() -> EnvFilter {
    match std::env::var("RUST_LOG") {
        Ok(value) if !value.trim().is_empty() => match EnvFilter::try_new(&value) {
            Ok(filter) => filter,
            Err(error) => {
                // A filter that cannot be read is worth saying out loud: the
                // person who wrote it will otherwise wonder why nothing is
                // in the log.
                let _ = writeln!(
                    io::stderr(),
                    "RUST_LOG={value} 读不出来（{error}），改用默认级别"
                );
                EnvFilter::new(default_level())
            }
        },
        _ => EnvFilter::new(default_level()),
    }
}

/// The level a run starts at when `RUST_LOG` says nothing.
fn default_level() -> &'static str {
    if log_of_this_run().is_some() {
        IN_DEVELOPMENT
    } else {
        IN_USE
    }
}

/// What goes to the terminal the editor was started from.
///
/// Colour is used only when the terminal is one: redirecting the output of
/// the editor into a file should not fill it with escape sequences.
fn terminal<S>() -> impl Layer<S>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fmt::layer::<S>()
        .with_writer(io::stderr)
        .with_ansi(io::stderr().is_terminal())
        .with_target(false)
}

/// What goes into the log of this run.
///
/// The line has no time of its own: [`DevLog::write`] puts the time since the
/// start in front of every line, and two times in one line read worse than
/// one.
fn file<S>() -> impl Layer<S>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fmt::layer::<S>()
        .with_writer(Sink)
        .with_ansi(false)
        .with_target(true)
        .with_level(true)
        .without_time()
}

/// A writer that hands the lines of the subscriber to the log of this run.
///
/// The log is looked up when a line is written and not when the writer is
/// made: an editor that starts before its log is open still ends up in it.
#[derive(Clone, Copy, Debug)]
struct Sink;

impl<'a> MakeWriter<'a> for Sink {
    type Writer = SinkWriter;

    fn make_writer(&'a self) -> Self::Writer {
        SinkWriter {
            pending: Vec::new(),
        }
    }
}

/// One event of the subscriber, on its way into the log.
#[derive(Debug)]
struct SinkWriter {
    /// The bytes that are not a line yet.
    pending: Vec<u8>,
}

impl Write for SinkWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.pending.extend_from_slice(bytes);
        while let Some(end) = self.pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            write_the_line(&line);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.pending.is_empty() {
            let line = std::mem::take(&mut self.pending);
            write_the_line(&line);
        }
        Ok(())
    }
}

impl Drop for SinkWriter {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

/// Writes one formatted line into the log of this run.
fn write_the_line(bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    let line = text.trim_end_matches(['\r', '\n']);
    if line.is_empty() {
        return;
    }
    if let Some(log) = log_of_this_run() {
        log.write(line);
    }
}
