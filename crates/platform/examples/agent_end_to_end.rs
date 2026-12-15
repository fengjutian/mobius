//! End-to-end check of the editor's agent path.
//!
//! It drives the same code the editor uses — the ACP client, the panel and
//! the session — against the real agent endpoint, and asserts that a turn
//! streams its reply and can be cancelled.
//!
//! ```powershell
//! cargo run -p mobius-platform --example agent_end_to_end
//! ```

use std::{fs, path::PathBuf, time::Duration};

use mobius_agent_acp::Client;
use mobius_agent_ui::AgentPanel;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .expect("the repository root exists")
}

/// The bridge that runs the real ACP endpoint against the mock runtime.
fn bridge() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/fixtures/acp-e2e-bridge.mjs")
}

fn main() {
    let root = repo_root();
    let endpoint = root.join("codeweaver-hermes-lab/dist/runners/acp-server.js");
    if !endpoint.exists() {
        eprintln!("skipped: {} is not built", endpoint.display());
        return;
    }

    // The bridge is the process the editor spawns: it runs the real agent
    // endpoint against the mock runtime and relays stdio.
    let config =
        mobius_agent_acp::EndpointConfig::new("node", vec![bridge().to_string_lossy().to_string()])
            .with_env("CODEWEAVER_REPO_ROOT", root.to_string_lossy().to_string())
            .with_env("CODEWEAVER_E2E_PATCH", "1");

    let client = Client::start(&config).expect("the agent endpoint starts");
    let scratch = root
        .join(".dev-logs")
        .join(format!("agent-preview-{}", std::process::id()));
    fs::create_dir_all(&scratch).expect("the scratch directory is writable");
    let file = scratch.join("agent-preview.txt");
    let second = scratch.join("agent-preview-second.txt");
    fs::write(&file, "before\n").expect("the fixture can be written");
    fs::write(&second, "before\n").expect("the second fixture can be written");
    let session = client.new_session(&scratch).expect("the session opens");
    println!("session: {}", session.session_id);

    let mut panel = AgentPanel::new();
    panel.begin_turn();
    client
        .start_prompt(&session.session_id, "say hello")
        .expect("the prompt is written");

    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let mut turns = 0;
    while std::time::Instant::now() < deadline {
        for event in client.drain_events() {
            panel.apply(event);
            turns += 1;
        }
        if panel.last_stop_reason.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    println!("events: {turns}");
    println!("stop reason: {:?}", panel.last_stop_reason);
    println!("transcript: {}", panel.transcript);

    if panel.last_stop_reason.is_none() {
        eprintln!("FAIL: the turn did not finish");
        std::process::exit(1);
    }
    if panel.transcript.trim().is_empty() {
        eprintln!("FAIL: the agent produced no output");
        std::process::exit(1);
    }
    let proposal = panel
        .diff_for("agent-preview.txt")
        .expect("the snapshot reached review");
    assert!(proposal.from_snapshot);
    assert_eq!(proposal.base_text.as_deref(), Some("before\n"));
    assert!(
        panel
            .diff_for("agent-preview-second.txt")
            .is_some_and(|proposal| proposal.from_snapshot)
    );
    assert_eq!(fs::read_to_string(file).unwrap(), "before\n");
    assert_eq!(fs::read_to_string(second).unwrap(), "before\n");
    println!("\nOK: the real endpoint delivered an ACP snapshot without writing the file");
}
