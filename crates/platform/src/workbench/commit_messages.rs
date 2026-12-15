//! The messages of the commits that were made.
//!
//! The box that asks for the message of a commit remembers what was written
//! in it: the person who commits many times a day writes similar messages,
//! and the box should not make them write them again. The up and down keys
//! walk through the messages that were written, the way a shell walks through
//! the commands that were run.
//!
//! The messages are kept per repository: the message of a commit is about the
//! code of that repository, and the message of another one is of no use here.
//!
//! The list is kept in a file of its own, next to the session:
//!
//! ```json
//! {
//!   "c:/work/project": ["fix: 修好空指针", "feat: 加了命令面板"]
//! }
//! ```
//!
//! The name of the repository is written the same way every time, so that
//! the messages are found again after the editor is closed.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::Value;

/// The name of the file the messages are kept in.
pub const FILE_NAME: &str = "commit-messages.json";

/// How many messages are remembered for one repository.
pub const MAX_PER_REPOSITORY: usize = 20;

/// The messages that were written, by the repository they were written in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitMessages {
    /// The messages of each repository, the newest first.
    pub by_repository: BTreeMap<String, Vec<String>>,
}

impl CommitMessages {
    /// Remembers that a message was written in a repository.
    ///
    /// A message that was written before comes back to the front, and the
    /// list does not grow without end.
    pub fn remember(&mut self, repository: &Path, message: &str) {
        let message = message.trim();
        if message.is_empty() {
            return;
        }
        let list = self
            .by_repository
            .entry(the_key_of(repository))
            .or_default();
        list.retain(|kept| kept != message);
        list.insert(0, message.to_owned());
        list.truncate(MAX_PER_REPOSITORY);
    }

    /// The messages of a repository, the newest first.
    pub fn the_messages_of(&self, repository: &Path) -> &[String] {
        self.by_repository
            .get(&the_key_of(repository))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

/// The name a repository is known by.
///
/// The path is written the same way every time, so that the messages of a
/// repository are found again after the editor is closed. The letters are put
/// in lower case: on Windows two paths that differ in letters are the same
/// folder.
fn the_key_of(repository: &Path) -> String {
    the_key_of_text(&repository.to_string_lossy())
}

/// The name a repository is known by, when it is written as text.
///
/// The name in the file is written the same way every time, so that the
/// messages of a repository are found again after the editor is closed. The
/// letters are put in lower case: on Windows two paths that differ in
/// letters are the same folder.
fn the_key_of_text(text: &str) -> String {
    text.replace('\\', "/").to_lowercase()
}

/// Reads the messages from the text of a file.
///
/// A repository that is written wrong does not take the rest of the file with
/// it: the parts that can be read are read, and what was wrong is named one
/// repository at a time.
pub fn parse(text: &str) -> (CommitMessages, Vec<String>) {
    let mut errors = Vec::new();
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => {
            return (
                CommitMessages::default(),
                vec![format!("提交说明的历史读不出来：{error}")],
            );
        }
    };
    let Some(object) = value.as_object() else {
        return (
            CommitMessages::default(),
            vec!["提交说明的历史要是一个对象".to_owned()],
        );
    };
    let mut by_repository = BTreeMap::new();
    for (repository, messages) in object {
        let Some(items) = messages.as_array() else {
            errors.push(format!("{repository} 的说明不是一个列表"));
            continue;
        };
        let mut list: Vec<String> = Vec::new();
        for (number, item) in items.iter().enumerate() {
            let Some(text) = item.as_str() else {
                errors.push(format!(
                    "{repository} 的第 {} 条说明不是一个词，没有用上",
                    number + 1
                ));
                continue;
            };
            if text.is_empty() || list.iter().any(|kept| kept == text) {
                continue;
            }
            list.push(text.to_owned());
        }
        list.truncate(MAX_PER_REPOSITORY);
        by_repository.insert(the_key_of_text(repository), list);
    }
    (CommitMessages { by_repository }, errors)
}

/// Reads the messages from a file.
///
/// A file that is not there is not a mistake: it is the first run.
pub fn read(path: &Path) -> (CommitMessages, Vec<String>) {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (CommitMessages::default(), Vec::new());
        }
        Err(error) => {
            return (
                CommitMessages::default(),
                vec![format!("{} 读不出来：{error}", path.display())],
            );
        }
    };
    let (messages, errors) = parse(&text);
    if errors.is_empty() {
        return (messages, errors);
    }
    let name = path.display().to_string();
    (
        messages,
        errors
            .into_iter()
            .map(|error| format!("{name}：{error}"))
            .collect(),
    )
}

/// Writes the messages into a file.
pub fn write(path: &Path, messages: &CommitMessages) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(&messages.by_repository)
        .map_err(|error| format!("提交说明的历史写不出来：{error}"))?;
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
    fn a_message_that_was_written_again_comes_back_to_the_front() {
        let mut messages = CommitMessages::default();
        let repository = Path::new("C:\\work\\project");

        messages.remember(repository, "fix: 修好空指针");
        messages.remember(repository, "feat: 加了命令面板");
        messages.remember(repository, "fix: 修好空指针");

        assert_eq!(
            messages.the_messages_of(repository),
            &[
                "fix: 修好空指针".to_owned(),
                "feat: 加了命令面板".to_owned()
            ]
        );
    }

    #[test]
    fn the_messages_of_one_repository_are_not_the_messages_of_another() {
        let mut messages = CommitMessages::default();

        messages.remember(Path::new("C:\\work\\one"), "fix: 一个");
        messages.remember(Path::new("C:\\work\\two"), "fix: 两个");

        assert_eq!(
            messages.the_messages_of(Path::new("C:\\work\\one")),
            &["fix: 一个".to_owned()]
        );
        assert_eq!(
            messages.the_messages_of(Path::new("C:\\work\\two")),
            &["fix: 两个".to_owned()]
        );
        assert!(
            messages
                .the_messages_of(Path::new("C:\\work\\three"))
                .is_empty(),
            "a repository that has nothing is not in the list"
        );
    }

    #[test]
    fn the_list_does_not_grow_without_end() {
        let mut messages = CommitMessages::default();
        let repository = Path::new("C:\\work\\project");
        for number in 0..50 {
            messages.remember(repository, &format!("fix: 改 {number}"));
        }
        assert_eq!(
            messages.the_messages_of(repository).len(),
            MAX_PER_REPOSITORY
        );
        assert_eq!(messages.the_messages_of(repository)[0], "fix: 改 49");
    }

    #[test]
    fn an_empty_message_is_not_remembered() {
        let mut messages = CommitMessages::default();
        messages.remember(Path::new("C:\\work\\project"), "   ");
        assert!(
            messages
                .the_messages_of(Path::new("C:\\work\\project"))
                .is_empty()
        );
    }

    #[test]
    fn the_messages_are_read_from_the_file() {
        let (messages, errors) =
            parse(r#"{ "C:/work/project": ["fix: 修好空指针", "feat: 加了命令面板"] }"#);
        assert!(errors.is_empty(), "got {errors:?}");
        assert_eq!(
            messages.the_messages_of(Path::new("C:\\work\\project")),
            &[
                "fix: 修好空指针".to_owned(),
                "feat: 加了命令面板".to_owned()
            ]
        );
    }

    #[test]
    fn the_name_of_a_repository_is_the_same_however_it_is_written() {
        let (messages, errors) = parse(r#"{ "C:/Work/Project": ["fix: 好的"] }"#);
        assert!(errors.is_empty(), "got {errors:?}");
        assert_eq!(
            messages.the_messages_of(Path::new("C:\\work\\project")),
            &["fix: 好的".to_owned()],
            "the letters of a path do not make another folder on Windows"
        );
    }

    #[test]
    fn a_repository_that_is_written_wrong_is_named_and_the_rest_is_read() {
        let (messages, errors) =
            parse(r#"{ "C:/work/one": "not a list", "C:/work/two": ["fix: 好的"] }"#);
        assert_eq!(errors.len(), 1, "got {errors:?}");
        assert_eq!(
            messages.the_messages_of(Path::new("C:\\work\\two")),
            &["fix: 好的".to_owned()]
        );
    }

    #[test]
    fn the_messages_are_written_and_read_again() {
        let folder = scratch_dir("commit-messages-file");
        let path = folder.join(FILE_NAME);
        let mut messages = CommitMessages::default();
        messages.remember(Path::new("C:\\work\\project"), "fix: 修好空指针");

        write(&path, &messages).expect("the messages are written");

        let (read, errors) = read(&path);
        assert!(errors.is_empty(), "got {errors:?}");
        assert_eq!(read, messages);
    }

    #[test]
    fn a_file_that_is_not_there_is_not_a_mistake() {
        let folder = scratch_dir("commit-messages-missing");
        let (messages, errors) = read(&folder.join(FILE_NAME));
        assert!(errors.is_empty(), "got {errors:?}");
        assert!(messages.by_repository.is_empty());
    }
}
