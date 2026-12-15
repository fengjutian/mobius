//! Persistence for restorable AI conversations.

use mobius_agent_ui::conversation::ConversationStore;
use std::fs;
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "agent-conversations.json";

pub fn beside(history_path: &Path) -> PathBuf {
    history_path.with_file_name(FILE_NAME)
}

pub fn read(path: &Path) -> ConversationStore {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn write(path: &Path, store: &ConversationStore) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(store)
        .map_err(|error| format!("AI 对话序列化失败：{error}"))?;
    text.push('\n');
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("{} 建不出来：{error}", parent.display()))?;
    }
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, text)
        .map_err(|error| format!("{} 写不进去：{error}", temporary.display()))?;
    fs::rename(&temporary, path).map_err(|error| format!("{} 换不进去：{error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conversations_round_trip() {
        let root = std::env::current_dir()
            .unwrap()
            .join("target")
            .join(format!(
                "mobius-conversations-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        let path = root.join(FILE_NAME);
        let mut store = ConversationStore::default();
        store.create("one");
        write(&path, &store).unwrap();
        assert_eq!(read(&path), store);
        store.create("two");
        write(&path, &store).unwrap();
        assert_eq!(read(&path), store);
        let _ = fs::remove_dir_all(root);
    }
}
