//! ACP protocol types, limited to what the editor needs.
//!
//! These mirror the agent endpoint's contract in
//! `codeweaver-hermes-lab/src/acp/protocol.ts`. The types here are the
//! *wire* types: they exist so the editor can talk to the endpoint, and they
//! are deliberately separate from the editor's own event model so that an ACP
//! upgrade does not leak into the rest of the editor.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The protocol version this client speaks.
pub const PROTOCOL_VERSION: u32 = 1;

/// A JSON-RPC request id.
pub type RequestId = i64;

/// Why a turn ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// The agent finished its turn.
    EndTurn,
    /// The turn hit a token limit.
    MaxTokens,
    /// The turn hit a request limit.
    MaxTurnRequests,
    /// The agent refused.
    Refusal,
    /// The turn was cancelled.
    Cancelled,
    /// A reason the endpoint reported that this client does not know.
    Unknown,
}

impl StopReason {
    pub fn from_wire(value: &str) -> Self {
        match value {
            "end_turn" => StopReason::EndTurn,
            "max_tokens" => StopReason::MaxTokens,
            "max_turn_requests" => StopReason::MaxTurnRequests,
            "refusal" => StopReason::Refusal,
            "cancelled" => StopReason::Cancelled,
            _ => StopReason::Unknown,
        }
    }

    /// Whether the turn ended without producing a usable result.
    pub fn is_failure(self) -> bool {
        matches!(
            self,
            StopReason::Refusal | StopReason::MaxTokens | StopReason::MaxTurnRequests
        )
    }
}

/// A content block inside a prompt.
///
/// The text block is what the user asked for. The resource block is a piece
/// of material the user chose to attach: a file, a selection, another tab.
/// They are different things and the endpoint keeps them apart, because the
/// model has to know which is the instruction and which is the material.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PromptBlock {
    Text { text: String },
    Resource { uri: String, text: String },
}

impl PromptBlock {
    /// A block of plain text.
    pub fn text(text: impl Into<String>) -> Self {
        PromptBlock::Text { text: text.into() }
    }

    /// A block of attached material.
    pub fn resource(uri: impl Into<String>, text: impl Into<String>) -> Self {
        PromptBlock::Resource {
            uri: uri.into(),
            text: text.into(),
        }
    }
}

/// A message chunk the agent streamed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageChunk {
    pub text: String,
}

/// The status of a tool call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolStatus {
    InProgress,
    Completed,
    Failed,
}

impl ToolStatus {
    pub fn from_wire(value: &str) -> Self {
        match value {
            "completed" => ToolStatus::Completed,
            "failed" => ToolStatus::Failed,
            _ => ToolStatus::InProgress,
        }
    }
}

/// A tool call the agent started or updated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCall {
    pub tool_call_id: String,
    pub title: String,
    pub status: ToolStatus,
    /// What kind of tool this is: `edit`, `read`, `execute` and so on.
    pub kind: String,
    /// The content the tool produced, such as a proposed diff.
    pub content: Vec<ToolCallContent>,
}

/// One piece of content a tool call produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolCallContent {
    /// A change the agent proposes to make.
    ///
    /// The patch is a unified diff. It is kept as text rather than as parsed
    /// hunks on purpose: the editor parses it against the text that is in the
    /// buffer, so a proposal that was computed against an older version of
    /// the file is caught instead of being applied where it no longer fits.
    Diff {
        /// The path the change is about.
        path: String,
        /// The unified diff.
        patch: String,
    },
    /// Before and after text reported by an ACP tool update.
    DiffSnapshot {
        path: String,
        old_text: String,
        new_text: String,
    },
    /// Plain text the tool produced.
    Text {
        /// The text.
        text: String,
    },
}

/// One option of a permission request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionOption {
    pub option_id: String,
    pub name: String,
    pub kind: String,
}

/// A permission request from the agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionRequest {
    pub session_id: String,
    pub tool_call_id: String,
    pub title: String,
    pub options: Vec<PermissionOption>,
}

/// The result of `initialize`.
///
/// The endpoint speaks camelCase on the wire; the Rust fields stay in the
/// project's snake_case style.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeResult {
    #[serde(default)]
    pub protocol_version: u32,
    #[serde(default)]
    pub agent_info: Option<AgentInfo>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
}

/// The result of `session/new`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCreated {
    pub session_id: String,
}

/// The result of `session/prompt`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptCompleted {
    pub stop_reason: String,
}

impl PromptCompleted {
    pub fn reason(&self) -> StopReason {
        StopReason::from_wire(&self.stop_reason)
    }
}

/// How many tokens a turn used.
///
/// The endpoint may or may not say: the field is optional in the protocol,
/// and an endpoint that does not send it leaves the editor without a number
/// rather than making one up. A number that is made up is worse than no
/// number, because a person reading it would believe it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// The tokens that went into the prompt.
    pub input: Option<u64>,
    /// The tokens the model wrote.
    pub output: Option<u64>,
    /// The tokens in all, when the endpoint says so.
    pub total: Option<u64>,
}

impl Usage {
    /// Whether the endpoint said anything about the tokens at all.
    pub fn is_reported(&self) -> bool {
        self.input.is_some() || self.output.is_some() || self.total.is_some()
    }

    /// The tokens in all, when they are not given but can be worked out.
    pub fn total_or_worked_out(&self) -> Option<u64> {
        self.total.or_else(|| match (self.input, self.output) {
            (Some(input), Some(output)) => Some(input + output),
            _ => None,
        })
    }

    /// What the panel says about the usage.
    ///
    /// An endpoint that does not report the tokens is said to not report
    /// them: the panel does not show a zero, because a zero says the turn
    /// used nothing, which is not what happened.
    pub fn summary(&self) -> String {
        if !self.is_reported() {
            return "未上报".to_owned();
        }
        let mut parts = Vec::new();
        if let Some(input) = self.input {
            parts.push(format!("输入 {input}"));
        }
        if let Some(output) = self.output {
            parts.push(format!("输出 {output}"));
        }
        if let Some(total) = self.total_or_worked_out() {
            parts.push(format!("共 {total}"));
        }
        parts.join(" · ")
    }

    /// Reads the usage out of a payload.
    ///
    /// The field names of the different runtimes are different, so several
    /// of them are tried: `inputTokens`/`input_tokens` and so on. A payload
    /// that says nothing gives an empty usage.
    pub fn parse(value: &Value) -> Self {
        let usage = value.get("usage").unwrap_or(value);
        let pick = |names: &[&str]| -> Option<u64> {
            names.iter().find_map(|name| {
                value
                    .get(*name)
                    .or_else(|| usage.get(*name))
                    .and_then(|number| number.as_u64())
            })
        };
        Usage {
            input: pick(&[
                "inputTokens",
                "input_tokens",
                "promptTokens",
                "prompt_tokens",
            ]),
            output: pick(&[
                "outputTokens",
                "output_tokens",
                "completionTokens",
                "completion_tokens",
            ]),
            total: pick(&["totalTokens", "total_tokens"]),
        }
    }
}

/// A `session/update` payload.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionUpdate {
    Message(MessageChunk),
    ToolCall(ToolCall),
    /// The endpoint said how many tokens the turn used.
    Usage(Usage),
    Unknown(String),
}

impl SessionUpdate {
    /// Parses one `session/update` update.
    ///
    /// The endpoint emits `agent_message_chunk`, `tool_call` and
    /// `tool_call_update`; anything else is kept as `Unknown` so a newer
    /// endpoint does not break the editor.
    pub fn parse(value: &Value) -> Option<Self> {
        let kind = value.get("sessionUpdate")?.as_str()?;
        match kind {
            "agent_message_chunk" => {
                let text = value
                    .get("content")
                    .and_then(|content| content.get("text"))
                    .and_then(|text| text.as_str())
                    .unwrap_or_default();
                Some(SessionUpdate::Message(MessageChunk {
                    text: text.to_owned(),
                }))
            }
            "tool_call" | "tool_call_update" => {
                let tool_call_id = value
                    .get("toolCallId")
                    .and_then(|id| id.as_str())
                    .unwrap_or_default()
                    .to_owned();
                let title = value
                    .get("title")
                    .and_then(|title| title.as_str())
                    .unwrap_or_default()
                    .to_owned();
                let status = value
                    .get("status")
                    .and_then(|status| status.as_str())
                    .map(ToolStatus::from_wire)
                    .unwrap_or(ToolStatus::InProgress);
                let kind = value
                    .get("kind")
                    .and_then(|kind| kind.as_str())
                    .unwrap_or_default()
                    .to_owned();
                let content = parse_tool_content(value.get("content"));
                Some(SessionUpdate::ToolCall(ToolCall {
                    tool_call_id,
                    title,
                    status,
                    kind,
                    content,
                }))
            }
            // The endpoint says how many tokens the turn used. An endpoint
            // that does not send this never produces this event, and the
            // editor then says the tokens were not reported.
            "usage" | "token_usage" | "usage_update" => {
                Some(SessionUpdate::Usage(Usage::parse(value)))
            }
            other => Some(SessionUpdate::Unknown(other.to_owned())),
        }
    }
}

/// Parses the content blocks a tool call carries.
///
/// A block the editor does not know is dropped rather than kept: an unknown
/// kind of content cannot be shown, and showing nothing is better than
/// showing something wrong.
fn parse_tool_content(value: Option<&Value>) -> Vec<ToolCallContent> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let kind = item.get("type").and_then(|kind| kind.as_str())?;
            match kind {
                "diff" => {
                    let path = item
                        .get("path")
                        .and_then(|path| path.as_str())
                        .unwrap_or_default()
                        .to_owned();
                    if let Some(patch) = item.get("patch").and_then(Value::as_str) {
                        Some(ToolCallContent::Diff {
                            path,
                            patch: patch.to_owned(),
                        })
                    } else {
                        let new_text = item.get("newText")?.as_str()?.to_owned();
                        let old_text = match item.get("oldText") {
                            None | Some(Value::Null) => String::new(),
                            Some(text) => text.as_str()?.to_owned(),
                        };
                        Some(ToolCallContent::DiffSnapshot {
                            path,
                            old_text,
                            new_text,
                        })
                    }
                }
                "text" => {
                    let text = item
                        .get("text")
                        .and_then(|text| text.as_str())
                        .unwrap_or_default()
                        .to_owned();
                    Some(ToolCallContent::Text { text })
                }
                _ => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_a_tool_update_with_an_added_file() {
        let update = SessionUpdate::parse(&serde_json::json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "edit-1",
            "content": [{"type": "diff", "path": "demo.rs", "oldText": null, "newText": "new\n"}]
        }));
        let Some(SessionUpdate::ToolCall(call)) = update else {
            panic!("expected a tool call update");
        };
        assert_eq!(call.status, ToolStatus::InProgress);
        assert_eq!(
            call.content,
            [ToolCallContent::DiffSnapshot {
                path: "demo.rs".into(),
                old_text: String::new(),
                new_text: "new\n".into(),
            }]
        );
    }

    #[test]
    fn a_usage_update_is_decoded() {
        let update = SessionUpdate::parse(&serde_json::json!({
            "sessionUpdate": "usage",
            "usage": { "inputTokens": 1200, "outputTokens": 340, "totalTokens": 1540 }
        }));
        let Some(SessionUpdate::Usage(usage)) = update else {
            panic!("expected a usage update");
        };
        assert_eq!(usage.input, Some(1200));
        assert_eq!(usage.output, Some(340));
        assert_eq!(usage.total, Some(1540));
        assert!(usage.is_reported());
    }

    #[test]
    fn the_field_names_of_the_other_runtimes_are_read_too() {
        let update = SessionUpdate::parse(&serde_json::json!({
            "sessionUpdate": "token_usage",
            "usage": { "input_tokens": 26, "output_tokens": 5 }
        }));
        let Some(SessionUpdate::Usage(usage)) = update else {
            panic!("expected a usage update");
        };
        assert_eq!(usage.input, Some(26));
        assert_eq!(usage.output, Some(5));
        // The sum is worked out when the endpoint does not say it.
        assert_eq!(usage.total_or_worked_out(), Some(31));
    }

    #[test]
    fn an_endpoint_that_reports_nothing_says_so() {
        let usage = Usage::default();
        assert!(!usage.is_reported());
        // Not a zero: a zero says the turn used nothing, which is not the
        // same as nobody having said.
        assert_eq!(usage.summary(), "未上报");
    }

    #[test]
    fn an_update_that_is_not_a_usage_one_is_kept_as_unknown() {
        let update = SessionUpdate::parse(&serde_json::json!({
            "sessionUpdate": "something_new"
        }));
        assert!(matches!(update, Some(SessionUpdate::Unknown(name)) if name == "something_new"));
    }
}

/// The outcome of a permission request, as the editor answers it.
#[derive(Clone, Debug, Serialize)]
pub struct PermissionOutcome {
    pub outcome: String,
    pub option_id: String,
}

impl PermissionOutcome {
    /// The outcome shape the endpoint expects for a chosen option.
    pub fn selected(option_id: impl Into<String>) -> Self {
        PermissionOutcome {
            outcome: "selected".to_owned(),
            option_id: option_id.into(),
        }
    }

    /// The outcome shape for a cancelled request.
    pub fn cancelled() -> Self {
        PermissionOutcome {
            outcome: "cancelled".to_owned(),
            option_id: String::new(),
        }
    }
}

/// Serializes a `PermissionOutcome` into the wire shape the endpoint reads.
///
/// The endpoint accepts either `{ outcome: { outcome, optionId } }` or a flat
/// `{ outcome, optionId }`; the nested shape is what its own runner produces,
/// so the editor sends that.
pub fn permission_result(outcome: PermissionOutcome) -> Value {
    serde_json::json!({
        "outcome": {
            "outcome": outcome.outcome,
            "optionId": outcome.option_id,
        }
    })
}
