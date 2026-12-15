//! The process of the extension host.
//!
//! The host is a program of its own: the editor starts it, writes lines to
//! its input and reads lines from its output. Nothing of the host runs inside
//! the editor — that is the point: a host that crashes takes its own process
//! with it, not the window.
//!
//! The lines are [`crate::protocol`] messages. The reading happens on a
//! thread of its own, the way the language server and the debug adapter are
//! read: the window must not wait for a program it started.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::protocol::{self, Message, Response};

type Wake = Arc<dyn Fn() + Send + Sync>;
type WakeSlot = Arc<Mutex<Option<Wake>>>;

fn notify(slot: &WakeSlot) {
    let callback = slot.lock().expect("the wake lock is not poisoned").clone();
    if let Some(callback) = callback {
        callback();
    }
}

/// How long the host is given to stop before it is killed.
const STOP_TIMEOUT: Duration = Duration::from_millis(300);
/// How long the host is given to answer a request of its own stopping.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(800);

/// Something went wrong while talking to the host.
#[derive(Debug, thiserror::Error)]
pub enum HostError {
    #[error("could not start the extension host: {0}")]
    Spawn(#[source] std::io::Error),
    #[error("the extension host has no input or no output")]
    Pipes,
    #[error("could not write to the extension host: {0}")]
    Write(#[source] std::io::Error),
    #[error("the message could not be written: {0}")]
    Message(#[from] serde_json::Error),
}

/// The extension host, running.
pub struct Client {
    /// The process.
    child: Child,
    /// Where the messages go. It is closed when the client stops, which is
    /// the way a host is told that no more messages are coming.
    stdin: Option<ChildStdin>,
    /// What the host has said, one line at a time.
    lines: Receiver<Result<String, String>>,
    /// The messages that were read but not looked at yet.
    ///
    /// A message that is read while the editor waits for one particular
    /// answer is **kept**: it is the host's own word, and the editor has not
    /// read it yet.
    kept: Vec<Result<Message, String>>,
    /// The number the next request gets.
    next_id: u64,
    /// Wakes the owner after the reader queues a line or reaches the end.
    wake: WakeSlot,
}

impl Client {
    /// Starts a host program.
    ///
    /// The host's own log (its error output) is not mixed into the messages:
    /// a host that writes a warning to its error output must not break the
    /// conversation on its output.
    pub fn start(program: &str, args: &[String]) -> Result<Client, HostError> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(HostError::Spawn)?;
        let stdin = child.stdin.take().ok_or(HostError::Pipes)?;
        let stdout = child.stdout.take().ok_or(HostError::Pipes)?;
        let (sender, lines) = channel();
        let wake = Arc::new(Mutex::new(None::<Wake>));
        let reader_wake = Arc::clone(&wake);
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                match line {
                    Ok(line) => {
                        if sender.send(Ok(line)).is_err() {
                            break;
                        }
                        notify(&reader_wake);
                    }
                    Err(error) => {
                        let _ = sender.send(Err(error.to_string()));
                        notify(&reader_wake);
                        break;
                    }
                }
            }
            notify(&reader_wake);
        });
        Ok(Client {
            child,
            stdin: Some(stdin),
            lines,
            kept: Vec::new(),
            next_id: 1,
            wake,
        })
    }

    /// Installs the callback that wakes the owner when host output arrives.
    pub fn set_wake(&mut self, wake: Wake) {
        *self.wake.lock().expect("the wake lock is not poisoned") = Some(wake);
    }

    /// Asks the host something, and returns the number the answer will carry.
    pub fn request(&mut self, method: &str, params: Value) -> Result<u64, HostError> {
        let id = self.next_id;
        self.next_id += 1;
        let request = protocol::request(id, method, params);
        self.write(&request)?;
        Ok(id)
    }

    /// Tells the host something that is not answered.
    pub fn notify(&mut self, method: &str, params: Value) -> Result<(), HostError> {
        let notification = protocol::notification(method, params);
        self.write(&notification)
    }

    /// Answers a question of the host.
    ///
    /// The number of the question is the number of the answer, so that the
    /// host knows which question is answered — the host may have more than
    /// one question waiting at the same time.
    pub fn answer(&mut self, id: u64, result: Value) -> Result<(), HostError> {
        let response = protocol::response(id, result);
        self.write(&response)
    }

    /// Answers a question of the host that cannot be answered.
    pub fn refuse(&mut self, id: u64, code: i64, message: &str) -> Result<(), HostError> {
        let response = protocol::refusal(id, code, message);
        self.write(&response)
    }

    /// Writes one message as one line.
    fn write<M: serde::Serialize>(&mut self, message: &M) -> Result<(), HostError> {
        let mut line = serde_json::to_string(message)?;
        line.push('\n');
        let stdin = self.stdin.as_mut().ok_or(HostError::Pipes)?;
        stdin.write_all(line.as_bytes()).map_err(HostError::Write)?;
        stdin.flush().map_err(HostError::Write)
    }

    /// Takes what the host has said since the last time, without waiting.
    ///
    /// A line that is not a message is kept as an error: a host that talks
    /// nonsense has to be seen, not dropped.
    pub fn drain(&mut self) -> Vec<Result<Message, String>> {
        let mut messages = std::mem::take(&mut self.kept);
        loop {
            match self.lines.try_recv() {
                Ok(Ok(line)) => {
                    if line.trim().is_empty() {
                        continue;
                    }
                    messages.push(protocol::parse_line(&line));
                }
                Ok(Err(error)) => {
                    messages.push(Err(error));
                    break;
                }
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }
        messages
    }

    /// Waits for the answer to one request, until the deadline.
    ///
    /// The messages that are not the answer are **kept**: they are the
    /// host's own words, and the editor has not read them yet.
    ///
    /// The wait is **bounded**: a host that does not answer is a host that is
    /// not there any more, and the editor must not wait for it for ever.
    pub fn wait_for_the_answer(&mut self, id: u64, deadline: Instant) -> Option<Response> {
        loop {
            for message in self.drain() {
                match message {
                    Ok(Message::Response(response)) if response.id == id => return Some(response),
                    other => self.kept.push(other),
                }
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Whether the host is still running.
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Asks the host to stop, and waits for it a little.
    ///
    /// A host that does not stop is killed: a program the editor started is a
    /// program the editor is responsible for.
    pub fn shutdown(self) {
        self.shutdown_before(Instant::now() + ANSWER_TIMEOUT);
    }

    /// Asks the host to stop, and waits for its answer until the deadline.
    ///
    /// The answer is **waited for**: a host that was asked to stop may still
    /// have something to say — it may still be letting go of what it holds —
    /// and a host that is killed before it answered did not get the chance to
    /// finish.
    ///
    /// The wait is **bounded**: a host that does not answer is a host that is
    /// not there any more, and the editor must not wait for it for ever.
    pub fn shutdown_before(mut self, deadline: Instant) {
        let answer = self.request(protocol::SHUTDOWN, Value::Null).ok();
        // Closing the input is the polite second half of "stop": a host
        // reading lines sees the end of its input.
        self.stdin = None;
        if let Some(id) = answer {
            let _ = self.wait_for_the_answer(id, deadline);
        }
        let deadline = Instant::now() + STOP_TIMEOUT;
        while Instant::now() < deadline {
            if !self.is_running() {
                let _ = self.child.wait();
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Kills the host without asking.
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_is_not_there_cannot_be_started() {
        let error = match Client::start("this-program-is-not-there-at-all", &[]) {
            Ok(_) => panic!("there is no such program"),
            Err(error) => error,
        };
        assert!(matches!(error, HostError::Spawn(_)), "got {error:?}");
    }
}
