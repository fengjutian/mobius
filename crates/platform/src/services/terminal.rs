//! A shell attached to the operating system's pseudoterminal.

use std::{
    io::{Read, Write},
    path::Path,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc},
};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

use crate::task::{TaskOutput, TaskState};
use crate::shell_integration::{Osc633Parser, ShellState};

pub struct Terminal {
    master: Option<Box<dyn MasterPty + Send>>,
    child: Option<Box<dyn Child + Send + Sync>>,
    input: Option<Arc<mpsc::SyncSender<Vec<u8>>>>,
    screen: Arc<Mutex<vt100::Parser>>,
    drained: Arc<AtomicBool>,
    exit: Option<TaskState>,
    /// What the shell has said about the commands that ran.
    shell: Arc<Mutex<ShellState>>,
}

impl Terminal {
    /// Starts the shell with the environment it inherits.
    ///
    /// The editor starts its own terminal with
    /// [`Terminal::start_with_environment`], which adds the secrets of the
    /// person.
    #[allow(dead_code)]
    pub fn start(program: &str, args: &[String], directory: &Path, size: PtySize) -> anyhow::Result<Self> {
        Self::start_with_environment(program, args, directory, size, &[])
    }

    /// Starts the shell with environment variables of its own.
    ///
    /// The variables are the **extra** ones: the ones the shell already has
    /// are still there. This is how the secrets of the person are given to a
    /// build that runs in the terminal: the value of `github.token` is the
    /// variable `GITHUB_TOKEN`.
    pub fn start_with_environment(
        program: &str,
        args: &[String],
        directory: &Path,
        size: PtySize,
        environment: &[(String, String)],
    ) -> anyhow::Result<Self> {
        let pair = native_pty_system().openpty(size)?;
        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let mut command = CommandBuilder::new(program);
        command.args(args);
        command.cwd(directory);
        command.env("TERM", "xterm");
        for (name, value) in environment {
            command.env(name, value);
        }
        let child = pair.slave.spawn_command(command)?;
        drop(pair.slave);

        let screen = Arc::new(Mutex::new(vt100::Parser::new(size.rows, size.cols, 2_000)));
        let parsed = Arc::clone(&screen);
        let drained = Arc::new(AtomicBool::new(false));
        let read_finished = Arc::clone(&drained);
        let shell = Arc::new(Mutex::new(ShellState::new()));
        let told = Arc::clone(&shell);
        let (input, pending) = mpsc::sync_channel::<Vec<u8>>(128);
        let input = Arc::new(input);
        #[cfg(windows)]
        let startup_input = Arc::downgrade(&input);
        std::thread::spawn(move || {
            let mut bytes = [0; 8192];
            // The shell says when a command is done and how it went: the
            // sequences are taken out of the screen and are kept apart.
            let mut sequences = Osc633Parser::new();
            #[cfg(windows)]
            let mut cursor_query = Some(0);
            while let Ok(count) = reader.read(&mut bytes) {
                if count == 0 {
                    break;
                }
                #[cfg(windows)]
                if let Some(matched) = &mut cursor_query {
                    // ConPTY inherits the cursor and waits for this reply
                    // before it starts presenting the shell's screen.
                    const QUERY: &[u8] = b"\x1b[6n";
                    for &byte in &bytes[..count] {
                        if byte == QUERY[*matched] {
                            *matched += 1;
                            if *matched == QUERY.len() {
                                if let Some(input) = startup_input.upgrade() {
                                    let _ = input.send(b"\x1b[1;1R".to_vec());
                                }
                                cursor_query = None;
                                break;
                            }
                        } else {
                            *matched = usize::from(byte == QUERY[0]);
                        }
                    }
                }
                let (text, events) = sequences.feed_raw(&bytes[..count]);
                if !events.is_empty() {
                    let mut state = told.lock().expect("the shell lock is not poisoned");
                    for event in &events {
                        state.take(event);
                    }
                }
                if !text.is_empty() {
                    parsed.lock().unwrap().process(&text);
                }
            }
            read_finished.store(true, Ordering::Release);
        });

        std::thread::spawn(move || {
            while let Ok(bytes) = pending.recv() {
                if writer.write_all(&bytes).is_err() {
                    break;
                }
            }
        });
        Ok(Self { master: Some(pair.master), child: Some(child), input: Some(input),
            screen, drained, exit: None, shell })
    }

    /// What the shell has said about the commands that ran.
    ///
    /// A shell that says nothing leaves the state empty: the editor does
    /// not know where one command ends and the next one begins.
    pub fn shell(&self) -> ShellState {
        self.shell.lock().expect("the shell lock is not poisoned").clone()
    }

    pub fn resize(&self, size: PtySize) -> anyhow::Result<()> {
        if let Some(master) = &self.master
            && self.screen.lock().unwrap().screen().size() != (size.rows, size.cols)
        {
            master.resize(size)?;
            self.screen.lock().unwrap().set_size(size.rows, size.cols);
        }
        Ok(())
    }

    pub fn application_cursor(&self) -> bool {
        self.screen.lock().unwrap().screen().application_cursor()
    }

    pub fn write_input(&self, text: &str) -> Result<(), String> {
        let input = self.input.as_ref().ok_or("终端输入已关闭")?;
        self.screen.lock().unwrap().set_scrollback(0);
        input.try_send(text.as_bytes().to_vec()).map_err(|error| match error {
            mpsc::TrySendError::Full(_) => "终端输入队列已满".to_owned(),
            mpsc::TrySendError::Disconnected(_) => "终端输入已关闭".to_owned(),
        })
    }

    pub fn scroll(&self, lines: isize) {
        let mut parser = self.screen.lock().unwrap();
        let offset = parser.screen().scrollback().saturating_add_signed(lines);
        parser.set_scrollback(offset);
    }

    pub fn output(&mut self) -> TaskOutput {
        if let Some(child) = self.child.as_mut() {
            self.exit = match child.try_wait() {
                Ok(Some(status)) => Some(TaskState::Finished(status.exit_code() as i32)),
                Ok(None) => None,
                Err(error) => Some(TaskState::Failed(error.to_string())),
            };
            if self.exit.is_some() {
                self.input.take();
                if let Some(master) = self.master.take() {
                    std::thread::spawn(move || drop(master));
                }
                if matches!(self.exit, Some(TaskState::Finished(_))) {
                    self.child.take();
                }
            }
        }
        let state = if self.drained.load(Ordering::Acquire) {
            self.exit.clone().unwrap_or_default()
        } else {
            TaskState::Running
        };
        let parser = self.screen.lock().unwrap();
        let screen = parser.screen();
        let lines = screen.rows(0, screen.size().1).collect();
        TaskOutput { lines, state }
    }

    pub fn cursor(&self) -> Option<(u16, u16)> {
        let parser = self.screen.lock().unwrap();
        let screen = parser.screen();
        (screen.scrollback() == 0 && !screen.hide_cursor()).then(|| screen.cursor_position())
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.input.take();
        let master = self.master.take();
        if let Some(mut child) = self.child.take() {
            std::thread::spawn(move || {
                if !matches!(child.try_wait(), Ok(Some(_))) {
                    let _ = child.kill();
                }
                drop(master);
                let _ = child.wait();
            });
        }
    }
}
