//! The editor's agent session.
//!
//! The session owns the ACP client, the ACP session id and the panel that
//! shows the agent's output. It is created lazily, on the first prompt, so
//! that starting the editor does not spawn a runtime the user never asks for.
//!
//! Nothing here blocks the event loop: a prompt is started with
//! [`Client::start_prompt`], and the agent's output is collected by draining
//! the event stream once per frame.

use std::{
    env,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use mobius_agent_acp::{Client, EndpointConfig, PermissionOutcome, PromptBlock};
use mobius_agent_ui::{AgentPanel, ContextItem};

pub const COMMAND: &str = "ai.acpCommand";
pub const ARGS: &str = "ai.acpArgs";
pub const CWD: &str = "ai.acpCwd";
pub const PROVIDER: &str = "ai.chatProvider";
pub const BASE_URL: &str = "ai.chatBaseUrl";
pub const MODEL: &str = "ai.chatModel";
pub const DEEPSEEK_KEY: &str = "ai.deepseekApiKey";
pub const MINIMAX_KEY: &str = "ai.minimaxApiKey";
pub const KIMI_KEY: &str = "ai.kimiApiKey";
pub const QWEN_KEY: &str = "ai.qwenApiKey";

pub fn is_endpoint_setting(id: &str) -> bool {
    matches!(
        id,
        COMMAND
            | ARGS
            | CWD
            | PROVIDER
            | BASE_URL
            | MODEL
            | DEEPSEEK_KEY
            | MINIMAX_KEY
            | KIMI_KEY
            | QWEN_KEY
    )
}

/// How the editor finds the agent endpoint.
///
/// The endpoint is a separate process configured by user settings or the
/// environment.
#[derive(Clone, Debug)]
pub struct EndpointSettings {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
}

impl EndpointSettings {
    pub fn from_user_settings(
        settings: &crate::user_settings::UserSettings,
    ) -> Result<Option<Self>, String> {
        let Some(program) = settings
            .text(COMMAND)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Ok(None);
        };
        let args = match settings.text(ARGS).map(str::trim).filter(|s| !s.is_empty()) {
            Some(args) => serde_json::from_str::<Vec<String>>(args).map_err(|_| {
                "请在设置 → 用户 → AI 中将 ACP 启动参数填写为 JSON 字符串数组。".to_owned()
            })?,
            None => Vec::new(),
        };
        let configured_cwd = settings
            .text(CWD)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        if args.is_empty()
            && let Some(mut bundled) = Self::discover_bundled()
        {
            bundled.program = program.to_owned();
            if let Some(cwd) = configured_cwd {
                bundled.cwd = cwd;
            }
            return Ok(Some(bundled));
        }
        let cwd = configured_cwd
            .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        Ok(Some(Self {
            program: program.to_owned(),
            args,
            cwd,
        }))
    }
    /// Reads the endpoint settings from the environment.
    ///
    /// `CODEWEAVER_ACP_COMMAND` names the program and `CODEWEAVER_ACP_ARGS`
    /// holds its arguments, separated by spaces. The session's working
    /// directory comes from `CODEWEAVER_ACP_CWD`, and defaults to the
    /// editor's own working directory.
    pub fn from_env() -> Option<Self> {
        let program = env::var(mobius_inference::AGENT_COMMAND).ok()?;
        let args = env::var("CODEWEAVER_ACP_ARGS")
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let cwd = env::var("CODEWEAVER_ACP_CWD")
            .map(PathBuf::from)
            .unwrap_or_else(|_| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        Some(EndpointSettings { program, args, cwd })
    }

    /// Finds the Hermes ACP runtime shipped next to the editor checkout.
    ///
    /// A development build commonly runs from `editor/target/...` while the
    /// runtime lives in the sibling `codeweaver-hermes-lab` repository. The
    /// user setting remains authoritative; this is only the zero-config
    /// fallback when no command was saved.
    pub fn discover_bundled() -> Option<Self> {
        let mut roots = Vec::new();
        if let Ok(cwd) = env::current_dir() {
            roots.extend(cwd.ancestors().map(PathBuf::from));
        }
        if let Ok(executable) = env::current_exe()
            && let Some(folder) = executable.parent()
        {
            roots.extend(folder.ancestors().map(PathBuf::from));
        }
        discover_bundled_from(&roots)
    }
}

fn discover_bundled_from(roots: &[PathBuf]) -> Option<EndpointSettings> {
    let node = executable_on_path("node")?;
    const SERVER: &str = "dist/runners/acp-server.js";
    for root in roots {
        let sibling = root
            .parent()
            .map(|parent| parent.join("codeweaver-hermes-lab"));
        for lab in [
            root.join("codeweaver-hermes-lab"),
            sibling.unwrap_or_default(),
            root.to_path_buf(),
        ] {
            let server = lab.join(SERVER);
            if !server.is_file() {
                continue;
            }
            return Some(EndpointSettings {
                program: node.to_string_lossy().into_owned(),
                args: vec![server.to_string_lossy().into_owned()],
                cwd: lab,
            });
        }
    }
    None
}

fn executable_on_path(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    let names: &[&str] = if cfg!(windows) {
        &["node.exe", "node.cmd", "node.bat"]
    } else {
        &[name]
    };
    env::split_paths(&path)
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .find(|candidate| candidate.is_file())
}

/// The agent session shown in the panel.
pub struct AgentSession {
    client: Client,
    session_id: String,
    panel: AgentPanel,
    started_at: Instant,
    /// When the turn started, in the shape of a time that can be written
    /// down.
    ///
    /// The clock of the turn is a monotonic clock, and it cannot be written
    /// down: it says how long the turn has been running, not when it
    /// started. This is the wall clock of the same moment.
    started_at_text: String,
}

impl AgentSession {
    /// Wakes the UI after the ACP reader queues protocol data.
    pub(crate) fn set_wake(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.client.set_wake(wake);
    }

    /// Starts the endpoint and opens a session.
    #[cfg(test)]
    pub fn start(settings: &EndpointSettings) -> Result<Self, String> {
        Self::start_with_env(settings, Vec::new())
    }

    pub(crate) fn start_with_env(
        settings: &EndpointSettings,
        env: Vec<(String, String)>,
    ) -> Result<Self, String> {
        let mut config = EndpointConfig::new(settings.program.clone(), settings.args.clone());
        config.env = env;
        let client = Client::start(&config).map_err(|error| error.to_string())?;
        let session = client
            .new_session(&settings.cwd)
            .map_err(|error| error.to_string())?;
        Ok(AgentSession {
            client,
            session_id: session.session_id,
            panel: AgentPanel::new(),
            started_at: Instant::now(),
            started_at_text: the_time_now(),
        })
    }

    /// When the current turn started, in the shape of a time that can be
    /// written down.
    pub fn started_at_text(&self) -> String {
        self.started_at_text.clone()
    }

    /// The panel to draw.
    pub fn panel(&self) -> &AgentPanel {
        &self.panel
    }

    /// The panel, for the callers that change what it shows.
    pub fn panel_mut(&mut self) -> &mut AgentPanel {
        &mut self.panel
    }

    /// Starts a turn made of an instruction and the context the user chose.
    ///
    /// The instruction and the material travel as separate blocks: the
    /// endpoint tells the model which is which, so the model can tell a
    /// request from a file.
    pub fn start_prompt_with_context(
        &mut self,
        instruction: &str,
        context: &[ContextItem],
    ) -> Result<(), String> {
        let mut blocks = vec![PromptBlock::text(instruction)];
        for item in context {
            // The block says what it is before it says what it holds: the
            // model has to be able to tell the lines around the caret from
            // the top of the file, and it cannot tell them by looking.
            let mut text = String::new();
            if !item.piece.reason.is_empty() {
                text.push_str(&format!("（{}）\n", item.piece.reason));
            }
            text.push_str(item.piece.text.as_str());
            blocks.push(PromptBlock::resource(item.piece.path.clone(), text));
        }
        self.client
            .start_prompt_blocks(&self.session_id, &blocks)
            .map_err(|error| error.to_string())?;
        self.panel.begin_turn_with_prompt(instruction);
        self.started_at = Instant::now();
        self.started_at_text = the_time_now();
        Ok(())
    }

    /// Cancels the running turn.
    pub fn cancel(&mut self) -> Result<(), String> {
        self.client
            .cancel(&self.session_id)
            .map_err(|error| error.to_string())
    }

    /// Answers the pending permission request.
    pub fn answer_permission(&mut self, allow: bool) -> Result<(), String> {
        let Some(pending) = self.panel.pending_permission() else {
            return Err("no permission request is waiting".to_owned());
        };
        let outcome = if allow {
            PermissionOutcome::selected(
                pending
                    .option_for("allow_once")
                    .ok_or("The agent did not offer a one-time approval")?,
            )
        } else {
            pending
                .option_for("reject_once")
                .map_or_else(PermissionOutcome::cancelled, PermissionOutcome::selected)
        };
        self.client
            .respond_to_permission(pending.request_id, outcome)
            .map_err(|error| error.to_string())?;
        // The agent may have asked for another tool call while this one was
        // waiting: the next request takes its turn now.
        self.panel.clear_pending_permission();
        Ok(())
    }

    /// Collects the agent's output.
    ///
    /// The editor calls this once per frame, so the agent's output appears
    /// while it is still arriving.
    pub fn pump(&mut self) -> bool {
        let events = self.client.drain_events();
        if events.is_empty() {
            return false;
        }
        for event in events {
            self.panel.apply(event);
        }
        true
    }

    /// Whether the agent is still working.
    pub fn is_running(&self) -> bool {
        self.panel.running
    }

    /// How long the current turn has been running.
    pub fn elapsed(&self) -> Duration {
        self.started_at.elapsed()
    }
}

/// The time now, in the shape that can be written down.
///
/// It is ISO 8601 in UTC: the file of the history is read by people as well
/// as by the editor, and a time that everybody can read is better than one
/// that only the editor understands.
fn the_time_now() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default();
    format_the_time(seconds)
}

/// The shape of a time, given the seconds since the epoch.
///
/// The calendar is worked out here rather than brought in: the editor
/// already has a calendar of its own for the file names, and a day has a
/// fixed number of seconds, so the arithmetic is the same one the file names
/// use.
fn format_the_time(seconds: u64) -> String {
    const DAYS_IN_MONTH: [u64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    let (hour, minute, second) = (rest / 3600, (rest % 3600) / 60, rest % 60);
    let mut year = 1970u64;
    let mut day = days;
    loop {
        let length = if is_a_leap_year(year) { 366 } else { 365 };
        if day < length {
            break;
        }
        day -= length;
        year += 1;
    }
    let mut month = 0;
    let mut day = day + 1;
    loop {
        let mut length = DAYS_IN_MONTH[month];
        if month == 1 && is_a_leap_year(year) {
            length += 1;
        }
        if day <= length {
            break;
        }
        day -= length;
        month += 1;
    }
    format!(
        "{year:04}-{:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z",
        month + 1
    )
}

/// Whether a year has a day of its own in February.
fn is_a_leap_year(year: u64) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

/// Translation key for the session state shown in the panel header.
pub(crate) fn session_status_key(session: Option<&AgentSession>, has_error: bool) -> &'static str {
    match session {
        Some(session) if session.is_running() => "panel.agent.running",
        Some(_) => "panel.agent.connected",
        None if has_error => "panel.agent.error",
        None => "panel.agent.idle",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_runtime_is_found_in_a_sibling_repository() {
        let base = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!("mobius-acp-discovery-{}", std::process::id()));
        let editor = base.join("editor");
        let lab = base.join("codeweaver-hermes-lab");
        let server = lab.join("dist/runners/acp-server.js");
        std::fs::create_dir_all(server.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&editor).unwrap();
        std::fs::write(&server, "").unwrap();

        let endpoint = discover_bundled_from(&[editor]).expect("the sibling runtime is found");
        assert!(std::path::Path::new(&endpoint.program).is_file());
        assert_eq!(endpoint.args, [server.to_string_lossy().into_owned()]);
        assert_eq!(endpoint.cwd, lab);

        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_time_is_written_in_the_shape_that_can_be_read() {
        assert_eq!(format_the_time(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_the_time(1_700_000_000), "2023-11-14T22:13:20Z");
    }

    #[test]
    fn a_leap_year_has_a_day_of_its_own_in_february() {
        assert!(is_a_leap_year(2024));
        assert!(!is_a_leap_year(2023));
        assert!(is_a_leap_year(2000));
        assert!(!is_a_leap_year(1900));
    }
}
