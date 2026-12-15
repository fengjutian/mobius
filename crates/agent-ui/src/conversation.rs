//! Persistent, branchable AI conversations.

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationMode {
    Ask,
    Plan,
    #[default]
    Agent,
}

impl ConversationMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ask => "Ask",
            Self::Plan => "Plan",
            Self::Agent => "Agent",
        }
    }
    pub const fn next(self) -> Self {
        match self {
            Self::Ask => Self::Plan,
            Self::Plan => Self::Agent,
            Self::Agent => Self::Ask,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    User,
    Assistant,
    System,
    Tool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Feedback {
    #[default]
    None,
    Helpful,
    NotHelpful,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub name: String,
    pub uri: String,
    pub mime: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: u64,
    pub parent_id: Option<u64>,
    pub role: MessageRole,
    pub text: String,
    #[serde(default)]
    pub feedback: Feedback,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: u64,
    pub title: String,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    #[serde(default)]
    pub mode: ConversationMode,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub messages: Vec<Message>,
    pub active_leaf: Option<u64>,
    #[serde(default)]
    pub plan: Vec<PlanStep>,
    #[serde(default)]
    pub validation: Vec<ValidationEvidence>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanStep {
    pub id: u64,
    pub title: String,
    #[serde(default)]
    pub completed: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationEvidence {
    pub command: String,
    pub success: bool,
    pub summary: String,
    pub recorded_at_ms: u64,
}

impl Conversation {
    pub fn new(id: u64, title: impl Into<String>) -> Self {
        let now = now_ms();
        Self {
            id,
            title: title.into(),
            created_at_ms: now,
            updated_at_ms: now,
            mode: ConversationMode::Agent,
            provider: String::new(),
            model: String::new(),
            messages: Vec::new(),
            active_leaf: None,
            plan: Vec::new(),
            validation: Vec::new(),
        }
    }

    pub fn push(&mut self, role: MessageRole, text: impl Into<String>) -> u64 {
        let id = next_id();
        self.messages.push(Message {
            id,
            parent_id: self.active_leaf,
            role,
            text: text.into(),
            feedback: Feedback::None,
            attachments: Vec::new(),
        });
        self.active_leaf = Some(id);
        self.updated_at_ms = now_ms();
        id
    }

    pub fn edit_and_branch(&mut self, message_id: u64, text: impl Into<String>) -> Option<u64> {
        let old = self
            .messages
            .iter()
            .find(|message| message.id == message_id)?;
        if old.role != MessageRole::User {
            return None;
        }
        let id = next_id();
        self.messages.push(Message {
            id,
            parent_id: old.parent_id,
            role: MessageRole::User,
            text: text.into(),
            feedback: Feedback::None,
            attachments: old.attachments.clone(),
        });
        self.active_leaf = Some(id);
        self.updated_at_ms = now_ms();
        Some(id)
    }

    pub fn regenerate_from(&mut self, assistant_id: u64) -> Option<u64> {
        let message = self
            .messages
            .iter()
            .find(|message| message.id == assistant_id)?;
        if message.role != MessageRole::Assistant {
            return None;
        }
        self.active_leaf = message.parent_id;
        self.updated_at_ms = now_ms();
        self.active_leaf
    }

    pub fn set_feedback(&mut self, message_id: u64, feedback: Feedback) -> bool {
        let Some(message) = self
            .messages
            .iter_mut()
            .find(|message| message.id == message_id)
        else {
            return false;
        };
        message.feedback = feedback;
        self.updated_at_ms = now_ms();
        true
    }

    pub fn active_messages(&self) -> Vec<&Message> {
        let mut result = Vec::new();
        let mut next = self.active_leaf;
        while let Some(id) = next {
            let Some(message) = self.messages.iter().find(|message| message.id == id) else {
                break;
            };
            result.push(message);
            next = message.parent_id;
        }
        result.reverse();
        result
    }

    pub fn set_plan(&mut self, titles: impl IntoIterator<Item = String>) {
        self.plan = titles
            .into_iter()
            .map(|title| PlanStep {
                id: next_id(),
                title,
                completed: false,
            })
            .collect();
        self.updated_at_ms = now_ms();
    }

    pub fn complete_plan_step(&mut self, id: u64) -> bool {
        let Some(step) = self.plan.iter_mut().find(|step| step.id == id) else {
            return false;
        };
        step.completed = true;
        self.updated_at_ms = now_ms();
        true
    }

    pub fn record_validation(
        &mut self,
        command: impl Into<String>,
        success: bool,
        summary: impl Into<String>,
    ) {
        self.validation.push(ValidationEvidence {
            command: command.into(),
            success,
            summary: summary.into(),
            recorded_at_ms: now_ms(),
        });
        self.updated_at_ms = now_ms();
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationStore {
    #[serde(default)]
    pub conversations: Vec<Conversation>,
    pub active_id: Option<u64>,
}

impl ConversationStore {
    pub fn create(&mut self, title: impl Into<String>) -> u64 {
        let id = next_id();
        self.conversations.push(Conversation::new(id, title));
        self.active_id = Some(id);
        id
    }
    pub fn active(&self) -> Option<&Conversation> {
        let id = self.active_id?;
        self.conversations.iter().find(|item| item.id == id)
    }
    pub fn active_mut(&mut self) -> Option<&mut Conversation> {
        let id = self.active_id?;
        self.conversations.iter_mut().find(|item| item.id == id)
    }
    pub fn select(&mut self, id: u64) -> bool {
        if self.conversations.iter().any(|item| item.id == id) {
            self.active_id = Some(id);
            true
        } else {
            false
        }
    }
    pub fn rename(&mut self, id: u64, title: impl Into<String>) -> bool {
        let Some(item) = self.conversations.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        item.title = title.into();
        item.updated_at_ms = now_ms();
        true
    }
    pub fn delete(&mut self, id: u64) -> bool {
        let before = self.conversations.len();
        self.conversations.retain(|item| item.id != id);
        if self.conversations.len() == before {
            return false;
        }
        if self.active_id == Some(id) {
            self.active_id = self.conversations.last().map(|item| item.id);
        }
        true
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn next_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    now_ms().saturating_mul(1_000) + SEQUENCE.fetch_add(1, Ordering::Relaxed) % 1_000
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn management_round_trip() {
        let mut store = ConversationStore::default();
        let first = store.create("First");
        let second = store.create("Second");
        assert!(store.select(first));
        assert!(store.rename(first, "Renamed"));
        assert!(store.delete(first));
        assert_eq!(store.active_id, Some(second));
        let json = serde_json::to_string(&store).unwrap();
        assert_eq!(
            serde_json::from_str::<ConversationStore>(&json).unwrap(),
            store
        );
    }
    #[test]
    fn edits_and_regeneration_branch() {
        let mut c = Conversation::new(1, "work");
        let q = c.push(MessageRole::User, "old");
        let a = c.push(MessageRole::Assistant, "answer");
        assert_eq!(c.regenerate_from(a), Some(q));
        c.push(MessageRole::Assistant, "another");
        let edited = c.edit_and_branch(q, "new").unwrap();
        c.push(MessageRole::Assistant, "new answer");
        assert_eq!(c.active_messages()[0].id, edited);
        assert_eq!(c.messages.len(), 5);
    }
}
