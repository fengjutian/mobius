//! The things that were used lately.
//!
//! The command panel and the quick open put the things that were used lately
//! first: the person reaches for the same command and the same file every
//! day, and the editor should not make them look for them again.
//!
//! The list is kept in a file of its own, next to the session:
//!
//! ```json
//! {
//!   "commands": ["editor.undo", "workbench.quickOpen"],
//!   "files": ["C:\\work\\project\\src\\main.rs"]
//! }
//! ```
//!
//! The newest thing is the first one. A thing that is used again comes back
//! to the front, and the list does not grow without end.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// The name of the file the list is kept in.
pub const FILE_NAME: &str = "recent.json";

/// How many commands are remembered.
const MAX_COMMANDS: usize = 20;
/// How many files are remembered.
const MAX_FILES: usize = 20;

/// The things that were used lately.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recent {
    /// The commands that were run, the newest first.
    pub commands: Vec<String>,
    /// The files that were opened, the newest first.
    pub files: Vec<String>,
}

impl Recent {
    /// Remembers that a command was run.
    ///
    /// A command that was run before comes back to the front.
    pub fn remember_command(&mut self, id: &str) {
        if id.is_empty() {
            return;
        }
        self.commands.retain(|kept| kept != id);
        self.commands.insert(0, id.to_owned());
        self.commands.truncate(MAX_COMMANDS);
    }

    /// Remembers that a file was opened.
    ///
    /// A file that was opened before comes back to the front.
    pub fn remember_file(&mut self, path: &Path) {
        let path = path.to_string_lossy().to_string();
        if path.is_empty() {
            return;
        }
        self.files.retain(|kept| *kept != path);
        self.files.insert(0, path);
        self.files.truncate(MAX_FILES);
    }

    /// The commands that were run lately, the newest first.
    pub fn the_commands(&self) -> Vec<String> {
        self.commands.clone()
    }

    /// The files that were opened lately, the newest first.
    pub fn the_files(&self) -> Vec<PathBuf> {
        self.files.iter().map(PathBuf::from).collect()
    }
}

/// Reads the list from the text of a file.
///
/// A line that is wrong does not take the rest of the file with it: the parts
/// that can be read are read, and what was wrong is named one line at a time.
pub fn parse(text: &str) -> (Recent, Vec<String>) {
    let mut errors = Vec::new();
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => {
            return (
                Recent::default(),
                vec![format!("最近使用的文件读不出来：{error}")],
            );
        }
    };
    let Some(object) = value.as_object() else {
        return (
            Recent::default(),
            vec!["最近使用的文件要是一个对象".to_owned()],
        );
    };
    let commands = list_of(object.get("commands"), "commands", MAX_COMMANDS, &mut errors);
    let files = list_of(object.get("files"), "files", MAX_FILES, &mut errors);
    (
        Recent { commands, files },
        errors,
    )
}

/// Reads a list of words out of the file.
fn list_of(
    value: Option<&Value>,
    name: &str,
    max: usize,
    errors: &mut Vec<String>,
) -> Vec<String> {
    match value {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => {
            let mut list: Vec<String> = Vec::new();
            for (number, item) in items.iter().enumerate() {
                let Some(text) = item.as_str() else {
                    errors.push(format!("{name} 的第 {} 项不是一个词，没有用上", number + 1));
                    continue;
                };
                if text.is_empty() {
                    continue;
                }
                if list.iter().any(|kept| kept == text) {
                    continue;
                }
                list.push(text.to_owned());
            }
            list.truncate(max);
            list
        }
        Some(_) => {
            errors.push(format!("{name} 不是一个列表"));
            Vec::new()
        }
    }
}

/// The list, as the file writes it.
fn to_json(recent: &Recent) -> Value {
    json!({
        "commands": recent.commands,
        "files": recent.files,
    })
}

/// Reads the list from a file.
///
/// A file that is not there is not a mistake: it is the first run.
pub fn read(path: &Path) -> (Recent, Vec<String>) {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (Recent::default(), Vec::new());
        }
        Err(error) => {
            return (
                Recent::default(),
                vec![format!("{} 读不出来：{error}", path.display())],
            );
        }
    };
    let (recent, errors) = parse(&text);
    if errors.is_empty() {
        return (recent, errors);
    }
    let name = path.display().to_string();
    (
        recent,
        errors
            .into_iter()
            .map(|error| format!("{name}：{error}"))
            .collect(),
    )
}

/// Writes the list into a file.
pub fn write(path: &Path, recent: &Recent) -> Result<(), String> {
    let value = to_json(recent);
    let mut text = serde_json::to_string_pretty(&value)
        .map_err(|error| format!("最近使用的文件写不出来：{error}"))?;
    text.push('\n');
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)
            .map_err(|error| format!("{} 建不出来：{error}", folder.display()))?;
    }
    fs::write(path, text).map_err(|error| format!("{} 写不进去：{error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::scratch_dir;

    #[test]
    fn the_list_is_read_from_the_file() {
        let (recent, errors) = parse(
            r#"{ "commands": ["editor.undo"], "files": ["C:\\work\\main.rs"] }"#,
        );
        assert!(errors.is_empty(), "got {errors:?}");
        assert_eq!(recent.commands, vec!["editor.undo".to_owned()]);
        assert_eq!(recent.files, vec!["C:\\work\\main.rs".to_owned()]);
    }

    #[test]
    fn a_command_that_was_used_again_comes_back_to_the_front() {
        let mut recent = Recent::default();
        recent.remember_command("editor.undo");
        recent.remember_command("workbench.quickOpen");
        recent.remember_command("editor.undo");
        assert_eq!(
            recent.commands,
            vec![
                "editor.undo".to_owned(),
                "workbench.quickOpen".to_owned()
            ]
        );
    }

    #[test]
    fn a_file_that_was_opened_again_comes_back_to_the_front() {
        let mut recent = Recent::default();
        recent.remember_file(Path::new("C:\\work\\a.rs"));
        recent.remember_file(Path::new("C:\\work\\b.rs"));
        recent.remember_file(Path::new("C:\\work\\a.rs"));
        assert_eq!(recent.files.len(), 2);
        assert_eq!(recent.files[0], "C:\\work\\a.rs");
    }

    #[test]
    fn the_list_does_not_grow_without_end() {
        let mut recent = Recent::default();
        for number in 0..50 {
            recent.remember_command(&format!("command{number}"));
        }
        assert_eq!(recent.commands.len(), MAX_COMMANDS);
        assert_eq!(recent.commands[0], "command49");
    }

    #[test]
    fn the_list_is_written_and_read_again() {
        let folder = scratch_dir("recent-file");
        let path = folder.join(FILE_NAME);
        let mut recent = Recent::default();
        recent.remember_command("editor.undo");
        recent.remember_file(Path::new("C:\\work\\main.rs"));
        write(&path, &recent).expect("the list is written");

        let (read, errors) = read(&path);
        assert!(errors.is_empty(), "got {errors:?}");
        assert_eq!(read, recent);
    }

    #[test]
    fn a_file_that_is_not_there_is_not_a_mistake() {
        let folder = scratch_dir("recent-missing");
        let (recent, errors) = read(&folder.join(FILE_NAME));
        assert!(errors.is_empty(), "got {errors:?}");
        assert!(recent.commands.is_empty());
        assert!(recent.files.is_empty());
    }

    #[test]
    fn a_word_that_is_wrong_is_named_and_the_rest_is_read() {
        let (recent, errors) = parse(r#"{ "commands": [1, "editor.undo"] }"#);
        assert_eq!(errors.len(), 1, "got {errors:?}");
        assert_eq!(recent.commands, vec!["editor.undo".to_owned()]);
    }
}
