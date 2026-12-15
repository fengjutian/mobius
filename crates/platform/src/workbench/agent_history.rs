//! What the agent did, remembered from one run to the next.
//!
//! The agent panel is a panel of the running session: when the endpoint goes
//! away, the panel says so and the answer is lost. This module is the file
//! that keeps what happened, so that a person who restarts the editor can
//! still read what the agent did and what was approved.
//!
//! ```json
//! {
//!   "executions": [
//!     {
//!       "startedAt": "2026-12-04T08:15:00Z",
//!       "prompt": "把这个函数拆开",
//!       "answer": "拆成了三个函数。",
//!       "stopReason": "end_turn",
//!       "usage": { "input": 1200, "output": 340 },
//!       "timeline": [
//!         { "kind": "Turn", "detail": "开始新的一轮", "at": 0 },
//!         { "kind": "Approval", "detail": "src/lib.rs · 第 1 块", "at": 4200 }
//!       ]
//!     }
//!   ]
//! }
//! ```
//!
//! The file sits next to the session of the window, in the folder of the
//! user: `%APPDATA%\CodeWeaver\agent-history.json` on Windows. It is a file
//! of its own, so that a broken history never keeps the window from opening.
//!
//! The history is **not** a log of everything that was said. It keeps the
//! question, the answer, the tokens and the timeline of each turn: the things
//! a person needs to know what the agent did. The transcript of a turn that
//! is still running is not kept, because it is not finished yet.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// The name of the file the history is remembered in.
pub const FILE_NAME: &str = "agent-history.json";

/// How many executions are kept.
///
/// The file is a memory of what happened, not a record of everything: a
/// person who runs the agent for a month should not find a file with
/// thousands of turns in it. The oldest executions are the ones that are
/// thrown away.
pub const MAX_EXECUTIONS: usize = 50;

/// One turn the agent ran.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Execution {
    /// When the turn started.
    ///
    /// It is the text of the time, in the shape of ISO 8601 in UTC: the
    /// file is read by people as well as by the editor.
    pub started_at: String,
    /// The question that was asked.
    pub prompt: String,
    /// The answer the agent gave.
    pub answer: String,
    /// Why the turn ended.
    pub stop_reason: String,
    /// How many tokens the turn used, when the endpoint said.
    pub usage: Option<Usage>,
    /// What happened during the turn, in order.
    pub timeline: Vec<TimelineEntry>,
}

/// How many tokens a turn used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub total: Option<u64>,
}

/// One thing that happened during a turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineEntry {
    /// What kind of thing happened.
    pub kind: String,
    /// What happened, in words.
    pub detail: String,
    /// How many milliseconds after the start of the turn it happened.
    pub at: Option<u64>,
}

/// The history of the agent: the turns it ran, newest last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    /// The executions, oldest first.
    pub executions: Vec<Execution>,
}

impl History {
    /// The executions, newest first.
    ///
    /// The panel shows the newest one first: a person who opens the history
    /// wants to know what happened last.
    pub fn newest_first(&self) -> Vec<&Execution> {
        self.executions.iter().rev().collect()
    }

    /// Adds an execution, throwing away the oldest ones when there are too
    /// many.
    pub fn push(&mut self, execution: Execution) {
        self.executions.push(execution);
        if self.executions.len() > MAX_EXECUTIONS {
            let extra = self.executions.len() - MAX_EXECUTIONS;
            self.executions.drain(0..extra);
        }
    }

    /// The executions as the file writes them.
    pub fn to_json(&self) -> Value {
        json!({
            "executions": self.executions.iter().map(execution_to_json).collect::<Vec<_>>(),
        })
    }

    /// The history as the file says it.
    pub fn from_json(value: &Value) -> Self {
        let mut history = History::default();
        let Some(items) = value.get("executions").and_then(Value::as_array) else {
            return history;
        };
        for item in items {
            let Some(execution) = execution_from_json(item) else {
                continue;
            };
            history.push(execution);
        }
        history
    }
}

/// The place the file of the user lives in.
///
/// It sits next to the session of the window: Windows keeps both under
/// `%APPDATA%`, the other systems under the folder the environment names. A
/// machine that names none of them has no history, which is not an error.
pub fn user_path() -> Option<PathBuf> {
    if let Some(base) = std::env::var_os("APPDATA") {
        return Some(PathBuf::from(base).join("CodeWeaver").join(FILE_NAME));
    }
    if let Some(base) = std::env::var_os("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(base).join("CodeWeaver").join(FILE_NAME));
    }
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join(".config")
            .join("CodeWeaver")
            .join(FILE_NAME)
    })
}

/// Reads the history from the text of a file.
///
/// A file that is not there is not a mistake: it is the first run, and there
/// is no history yet. A file that is wrong is read as far as it can be: the
/// parts that can be read are read, and the rest is left out.
pub fn parse(text: &str) -> History {
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(_) => return History::default(),
    };
    History::from_json(&value)
}

/// Reads the history from a file.
pub fn read(path: &Path) -> History {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(_) => return History::default(),
    };
    parse(&text)
}

/// Writes the history into a file.
pub fn write(path: &Path, history: &History) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(&history.to_json())
        .map_err(|error| format!("执行历史写不出来：{error}"))?;
    text.push('\n');
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)
            .map_err(|error| format!("{} 建不出来：{error}", folder.display()))?;
    }
    fs::write(path, text).map_err(|error| format!("{} 写不进去：{error}", path.display()))
}

/// One execution, as the file writes it.
fn execution_to_json(execution: &Execution) -> Value {
    json!({
        "startedAt": execution.started_at,
        "prompt": execution.prompt,
        "answer": execution.answer,
        "stopReason": execution.stop_reason,
        "usage": execution.usage.map(|usage| json!({
            "input": usage.input,
            "output": usage.output,
            "total": usage.total,
        })),
        "timeline": execution.timeline.iter().map(|entry| json!({
            "kind": entry.kind,
            "detail": entry.detail,
            "at": entry.at,
        })).collect::<Vec<_>>(),
    })
}

/// One execution, as the file says it.
fn execution_from_json(value: &Value) -> Option<Execution> {
    let prompt = value
        .get("prompt")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let answer = value
        .get("answer")
        .and_then(Value::as_str)
        .unwrap_or_default();
    // An execution without a question is not an execution: the file is
    // written by the editor, so this only happens when someone edited it.
    if prompt.is_empty() && answer.is_empty() {
        return None;
    }
    let usage = value.get("usage").map(|usage| {
        let number = |name: &str| usage.get(name).and_then(Value::as_u64);
        Usage {
            input: number("input"),
            output: number("output"),
            total: number("total"),
        }
    });
    let timeline = value
        .get("timeline")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let kind = item.get("kind").and_then(Value::as_str)?;
                    Some(TimelineEntry {
                        kind: kind.to_owned(),
                        detail: item
                            .get("detail")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        at: item.get("at").and_then(Value::as_u64),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Execution {
        started_at: value
            .get("startedAt")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        prompt: prompt.to_owned(),
        answer: answer.to_owned(),
        stop_reason: value
            .get("stopReason")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        usage,
        timeline,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_history_is_read_from_the_text_of_the_file() {
        let history = parse(
            r#"{
                "executions": [
                    {
                        "startedAt": "2026-12-04T08:15:00Z",
                        "prompt": "把这个函数拆开",
                        "answer": "拆成了三个函数。",
                        "stopReason": "end_turn",
                        "usage": { "input": 1200, "output": 340, "total": 1540 },
                        "timeline": [
                            { "kind": "Turn", "detail": "开始新的一轮", "at": 0 },
                            { "kind": "Approval", "detail": "src/lib.rs · 第 1 块", "at": 4200 }
                        ]
                    }
                ]
            }"#,
        );
        assert_eq!(history.executions.len(), 1);
        let execution = &history.executions[0];
        assert_eq!(execution.prompt, "把这个函数拆开");
        assert_eq!(execution.answer, "拆成了三个函数。");
        assert_eq!(execution.stop_reason, "end_turn");
        assert_eq!(execution.usage.unwrap().input, Some(1200));
        assert_eq!(execution.timeline.len(), 2);
        assert_eq!(execution.timeline[1].at, Some(4200));
    }

    #[test]
    fn a_file_that_is_not_there_is_an_empty_history() {
        let history = parse("not json at all");
        assert!(history.executions.is_empty());
    }

    #[test]
    fn an_execution_without_a_question_is_left_out() {
        let history = parse(r#"{ "executions": [ { "stopReason": "end_turn" } ] }"#);
        assert!(history.executions.is_empty());
    }

    #[test]
    fn a_history_survives_the_round_trip_through_the_file() {
        let mut history = History::default();
        history.push(Execution {
            started_at: "2026-12-04T08:15:00Z".to_owned(),
            prompt: "问题".to_owned(),
            answer: "答案".to_owned(),
            stop_reason: "end_turn".to_owned(),
            usage: Some(Usage {
                input: Some(10),
                output: Some(20),
                total: Some(30),
            }),
            timeline: vec![TimelineEntry {
                kind: "Turn".to_owned(),
                detail: "开始新的一轮".to_owned(),
                at: Some(0),
            }],
        });
        let text = serde_json::to_string(&history.to_json()).unwrap();
        let read = parse(&text);
        assert_eq!(read, history);
    }

    #[test]
    fn the_oldest_executions_are_thrown_away_when_there_are_too_many() {
        let mut history = History::default();
        for number in 0..MAX_EXECUTIONS + 10 {
            history.push(Execution {
                prompt: format!("问题 {number}"),
                ..Execution::default()
            });
        }
        assert_eq!(history.executions.len(), MAX_EXECUTIONS);
        // The oldest ones are the ones that go.
        assert_eq!(history.executions[0].prompt, "问题 10");
        assert_eq!(
            history.executions[MAX_EXECUTIONS - 1].prompt,
            format!("问题 {}", MAX_EXECUTIONS + 9)
        );
    }

    #[test]
    fn the_newest_execution_comes_first() {
        let mut history = History::default();
        history.push(Execution {
            prompt: "第一个".to_owned(),
            ..Execution::default()
        });
        history.push(Execution {
            prompt: "第二个".to_owned(),
            ..Execution::default()
        });
        let newest = history.newest_first();
        assert_eq!(newest[0].prompt, "第二个");
        assert_eq!(newest[1].prompt, "第一个");
    }
}
