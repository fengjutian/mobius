//! The log of a run: everything that is said ends up in the same file.
//!
//! These checks are an integration test on purpose. The subscriber of a
//! process is installed once, so a test binary of its own is the only place
//! where "once" means what it says: the unit tests of the platform build many
//! editors in one process, and each of them would be fighting over the
//! subscriber of the others.
//!
//! What is checked is the two kinds of line the editor has to keep:
//!
//! - its own, written with the macros of `tracing`;
//! - the ones of the libraries it is built on, written with `log` and carried
//!   over by the bridge — without it those lines are dropped silently.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use mobius_platform::devlog::DevLog;
use mobius_platform::logging;

#[test]
fn everything_that_is_said_lands_in_the_log_of_the_run() {
    const CHILD: &str = "MOBIUS_LOGGING_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = Command::new(std::env::current_exe().expect("the test executable has a path"))
            .args([
                "--exact",
                "everything_that_is_said_lands_in_the_log_of_the_run",
            ])
            .env(CHILD, "1")
            .env("RUST_LOG", "info")
            .output()
            .expect("the logging test child starts");
        assert!(
            output.status.success(),
            "logging test child failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
        return;
    }

    let folder = folder("logging-both");
    let path = folder.join("editor.log");
    let log = Arc::new(DevLog::open(path.clone()));

    logging::install(Some(Arc::clone(&log)));

    tracing::info!("编辑器自己说的话");
    log::info!("库说的小声的话");
    log::warn!("库说的话");
    log::error!("库说的大事不好");

    let text = std::fs::read_to_string(&path).expect("the log is read");
    assert!(text.contains("编辑器自己说的话"), "got {text}");
    assert!(text.contains("库说的小声的话"), "got {text}");
    assert!(text.contains("库说的话"), "got {text}");
    assert!(text.contains("库说的大事不好"), "got {text}");

    // The panel reads the memory and not the file: it has to have the same
    // lines.
    let tail = log.last(10);
    for said in [
        "编辑器自己说的话",
        "库说的小声的话",
        "库说的话",
        "库说的大事不好",
    ] {
        assert!(
            tail.iter().any(|line| line.contains(said)),
            "{said} is in the log the panel shows: {tail:?}"
        );
    }

    // A line says how bad it is: a warning that reads like an error would be
    // worse than no level at all.
    let line = tail
        .iter()
        .find(|line| line.contains("库说的话"))
        .expect("the line of the library is there");
    assert!(line.contains("WARN"), "the level is in the line: {line}");
}

/// A folder of this test, emptied before it is used.
///
/// It lives in the build directory of the crate and not in the folder of the
/// user: the checks run with the low integrity label of the workspace, and a
/// low integrity process cannot write to `%TEMP%` (see `support/testing.rs`).
fn folder(name: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/test-scratch")
        .join(format!("run-{}", std::process::id()));
    let folder = root.join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("the folder of the test is made");
    folder
}
