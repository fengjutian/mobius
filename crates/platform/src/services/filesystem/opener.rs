//! Running the thing a link points at.
//!
//! A document may link to a page of the web. The editor does not read the
//! page: it asks the machine to do what the person would have done with the
//! link, the way a browser hands an address to the system.
//!
//! The program is started and **not waited for**: the editor must not stop
//! while a browser starts, and the output of the program is none of its
//! business. A link that cannot be opened is said out loud, because a link
//! that does nothing when it is clicked looks broken.

use std::process::{Command, Stdio};

/// Opens an address that is not a file of the project.
///
/// The addresses the editor knows how to hand over are `http` and `https`.
/// Anything else is refused with a reason: the editor does not run a program
/// whose name came from a document.
pub fn open_outside(address: &str) -> Result<(), String> {
    let address = address.trim();
    let protocol = address
        .split_once("://")
        .map(|(protocol, _)| protocol.to_ascii_lowercase());
    if !matches!(protocol.as_deref(), Some("http" | "https")) {
        return Err(format!("这个地址不是网页，编辑器不打开它：{address}"));
    }
    let mut command = if cfg!(windows) {
        let mut command = Command::new("cmd");
        // The empty argument after `start` is the title of the window: without
        // it, `start` takes the address for a title and opens nothing.
        command.args(["/C", "start", "", address]);
        command
    } else if cfg!(target_os = "macos") {
        let mut command = Command::new("open");
        command.arg(address);
        command
    } else {
        let mut command = Command::new("xdg-open");
        command.arg(address);
        command
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("打不开 {address}：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_of_the_web_is_handed_to_the_machine() {
        // The command is only started for a real address: the check does not
        // start a browser, it checks what is refused.
        assert!(open_outside("not an address").is_err());
        assert!(open_outside("file:///C:/tmp/a.txt").is_err());
        assert!(open_outside("javascript:alert(1)").is_err());
        assert!(open_outside("cmd://calc").is_err());
    }
}
