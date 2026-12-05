//! The processes the extensions start.
//!
//! An extension that asks for a process does not start one itself: it asks
//! the **editor** to start it, and the editor holds the handle. A process is
//! something a person has to be able to see and to stop, and the editor is
//! the one that knows which extension it belongs to.
//!
//! The rules are short:
//!
//! * **The program has to be named.** A process without a command is not a
//!   process.
//! * **The folder it runs in has to be there.** A process that is started in
//!   a folder that does not exist would fail later, in a way nobody could
//!   account for.
//! * **The editor keeps the handle.** The process belongs to the extension
//!   that asked for it, and the editor stops it when the extension goes.

use std::path::Path;
use std::process::{Child, Command, Stdio};

/// One process an extension started.
#[derive(Debug)]
pub struct Spawned {
    /// The extension that asked for it.
    pub extension: String,
    /// What was run.
    pub command: String,
    /// The process itself.
    pub child: Child,
}

impl Spawned {
    /// The number of the process, as the system names it.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Whether the process is still running.
    ///
    /// A process that has ended is **taken back**: the editor does not leave
    /// the shell of a process that is gone behind.
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

/// Starts a process for an extension.
///
/// The process does not take the terminal of the editor: its output goes
/// nowhere, and the person is not shown a window that pops up over the
/// editor. What the person gets is the number of the process, and the
/// process itself is the editor's to hold.
pub fn spawn(
    extension: &str,
    command: &str,
    args: &[String],
    cwd: Option<&str>,
) -> Result<Spawned, String> {
    let command = command.trim();
    if command.is_empty() {
        return Err("要起一个进程，得说清是什么：command 不是命令".to_owned());
    }
    let mut process = Command::new(command);
    process
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(cwd) = cwd {
        let folder = Path::new(cwd);
        if !folder.is_dir() {
            return Err(format!(
                "扩展 {extension} 要在 {cwd} 里起进程，那里不是一个文件夹"
            ));
        }
        process.current_dir(folder);
    }
    let child = process
        .spawn()
        .map_err(|error| format!("扩展 {extension} 起不来进程 {command}：{error}"))?;
    Ok(Spawned {
        extension: extension.to_owned(),
        command: command.to_owned(),
        child,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_without_a_command_is_refused() {
        let said = spawn("one", "  ", &[], None).expect_err("there is no command");
        assert!(said.contains("command"), "got {said}");
    }

    #[test]
    fn a_process_in_a_folder_that_is_not_there_is_refused() {
        let said = spawn(
            "one",
            "cmd",
            &[],
            Some("C:/this-folder-is-not-there-at-all"),
        )
        .expect_err("the folder is not there");
        assert!(said.contains("不是一个文件夹"), "got {said}");
    }

    #[test]
    fn a_process_is_started_and_the_editor_holds_it() {
        let mut spawned = spawn("one", "cmd", &["/c".to_owned(), "exit".to_owned()], None)
            .expect("the process starts");
        assert!(spawned.pid() > 0);
        assert_eq!(spawned.extension, "one");
        // The editor holds the handle: the process is asked whether it is
        // still there.
        let _ = spawned.is_running();
    }
}
