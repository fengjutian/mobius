//! The file where a person changes the keys.
//!
//! The keys the editor has are written down once, in the registry of the
//! commands. The registry is the truth; a file is only a set of changes to it.
//! The file is called `keybindings.json` and reads the way a person writes it:
//!
//! ```json
//! [
//!   { "key": "ctrl+shift+p", "command": "editor.format" },
//!   { "key": "alt+shift+m", "command": "editor.rename" },
//!   { "key": "f12", "command": "editor.gotoDefinition", "when": "editorTextFocus" }
//! ]
//! ```
//!
//! The `when` of a binding is optional. It is written the way VS Code
//! writes it: `editorTextFocus && !editorReadonly`, or
//! `resourceLangId == rust`. It says when the key does its command; a
//! binding without one always does it.
//!
//! It is looked for in the folder of the project that is open and in the
//! folder of the user; the project wins when both name the same command.
//!
//! A key that is changed in the editor is **written down** in the file of the
//! user: a change that is only in the memory of the editor is gone when the
//! editor closes, and the person believes it is kept.
//!
//! A change that cannot be made is **said to be wrong**, one line per change,
//! with the reason: a file that is silently half applied is a file the person
//! cannot trust.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::commands::{CommandRegistry, Keybinding};
use crate::when::parse_clause;

/// One line of the file: this key runs that command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// The key, written the way a person writes it: `ctrl+shift+p`.
    pub key: String,
    /// The id of the command that it runs: `editor.format`.
    pub command: String,
    /// When the key does its command, when the file says so.
    pub when: Option<String>,
}

/// The name of the file.
pub const FILE_NAME: &str = "keybindings.json";

/// The changes a file asks for, and what was wrong with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The changes, in the order they were written.
    pub bindings: Vec<Binding>,
    /// What could not be read, one line per mistake.
    pub errors: Vec<String>,
}

/// Reads a `keybindings.json` from its text.
///
/// A line that cannot be read does not take the rest of the file with it: the
/// lines that are well written are still applied, and the ones that are not
/// are named one by one.
pub fn parse(text: &str) -> Changes {
    let mut changes = Changes::default();
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => {
            changes.errors.push(format!("键位文件读不出来：{error}"));
            return changes;
        }
    };
    let Some(entries) = value.as_array() else {
        changes
            .errors
            .push("键位文件要是一个列表：[{ \"key\": ..., \"command\": ... }]".to_owned());
        return changes;
    };
    for (index, entry) in entries.iter().enumerate() {
        let number = index + 1;
        let key = entry.get("key").and_then(Value::as_str);
        let command = entry.get("command").and_then(Value::as_str);
        match (key, command) {
            (Some(key), Some(command)) => {
                // The when of a line is read here, so that a line that cannot
                // be read is named while the line is still numbered. The
                // line itself is kept: a condition that cannot be read must
                // not take the key with it.
                let when = match entry.get("when").and_then(Value::as_str) {
                    Some(text) => match parse_clause(text) {
                        Ok(_) => Some(text.to_owned()),
                        Err(said) => {
                            changes
                                .errors
                                .push(format!("第 {number} 条的 when 读不出来：{said}"));
                            None
                        }
                    },
                    None => None,
                };
                changes.bindings.push(Binding {
                    key: key.to_owned(),
                    command: command.to_owned(),
                    when,
                });
            }
            (None, _) => changes
                .errors
                .push(format!("第 {number} 条没有 key，写不成键位")),
            (_, None) => changes
                .errors
                .push(format!("第 {number} 条没有 command，不知道是哪个命令的键")),
        }
    }
    changes
}

/// The place the file of the user lives in.
///
/// Windows keeps the settings of a user under `%APPDATA%`; the other systems
/// under the folder of the user or the one the environment names. A machine
/// that says none of them has no file of the user, which is not an error.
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

/// Reads one file, naming the file in what it says about a mistake.
///
/// A file that is not there is not a mistake: the editor starts without one.
pub fn read(path: &Path) -> Changes {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Changes::default(),
        Err(error) => {
            return Changes {
                bindings: Vec::new(),
                errors: vec![format!("{} 读不出来：{error}", path.display())],
            };
        }
    };
    let mut changes = parse(&text);
    if !changes.errors.is_empty() {
        let name = path.display().to_string();
        changes.errors = changes
            .errors
            .into_iter()
            .map(|error| format!("{name}：{error}"))
            .collect();
    }
    changes
}

/// The changes of the files that are in force here.
///
/// The file of the user is read first and the file of the project after it,
/// so that the project is the one that decides when both name one command.
pub fn load(project: Option<&Path>) -> Changes {
    load_from(project, user_path().as_deref())
}

/// The changes of the two files that are named.
///
/// This is the same as `load`, with the places given: a check does not want
/// to depend on the folder of the user of the machine it runs on.
pub fn load_from(project: Option<&Path>, user: Option<&Path>) -> Changes {
    let mut changes = Changes::default();
    if let Some(user) = user {
        let read = read(user);
        changes.bindings.extend(read.bindings);
        changes.errors.extend(read.errors);
    }
    if let Some(root) = project {
        let read = read(&root.join(FILE_NAME));
        changes.bindings.extend(read.bindings);
        changes.errors.extend(read.errors);
    }
    changes
}

/// Puts the changes into the registry.
///
/// Every change that cannot be made is named: a command that is not there, or
/// a key that cannot be read. The changes that can be made are made, whatever
/// the others did.
///
/// The `when` of a binding is the condition of the command it names: the
/// command keeps its own condition when the binding does not say one.
pub fn apply(registry: &mut CommandRegistry, bindings: &[Binding]) -> Vec<String> {
    let mut errors = Vec::new();
    for binding in bindings {
        match Keybinding::parse(&binding.key) {
            Ok(key) => {
                if let Err(said) = registry.rebind(&binding.command, key) {
                    errors.push(format!("键位文件：{said}"));
                }
            }
            Err(said) => errors.push(format!(
                "键位文件：命令 {} 的键位「{}」读不出来：{said}",
                binding.command, binding.key
            )),
        }
        if let Some(text) = binding.when.as_deref() {
            match parse_clause(text) {
                Ok(clause) => {
                    if let Err(said) = registry.set_when(&binding.command, clause) {
                        errors.push(format!("键位文件：{said}"));
                    }
                }
                Err(said) => errors.push(format!(
                    "键位文件：命令 {} 的 when「{}」读不出来：{said}",
                    binding.command, text
                )),
            }
        }
    }
    errors
}

/// Writes a change of a key into the file of the keys.
///
/// The file is read first: the entries of that command are taken out of it,
/// and the new entry is put at the end of it. The last entry of a command is
/// the one that is in force, so the key that is written down is the key that
/// will be used.
///
/// The file that is written is the one that is named. It is the file of the
/// user: the keys of a project belong to the project, and the person is the
/// one who changed the key.
///
/// A file that cannot be read is **not** written over: the person wrote it
/// by hand, and a file that is only half understood must not be made
/// shorter. The reason is named instead.
pub fn write_a_change(path: &Path, binding: &Binding) -> Result<(), String> {
    let mut entries = read_the_entries(path)?;
    // The entries of that command are taken out: the new one is the only one
    // that is left, and it is the last one, so it is the one that counts.
    entries.retain(|entry| {
        entry.get("command").and_then(Value::as_str) != Some(binding.command.as_str())
    });
    let mut entry = serde_json::Map::new();
    entry.insert("key".to_owned(), Value::String(binding.key.clone()));
    entry.insert("command".to_owned(), Value::String(binding.command.clone()));
    if let Some(when) = binding.when.as_deref() {
        entry.insert("when".to_owned(), Value::String(when.to_owned()));
    }
    entries.push(Value::Object(entry));
    write_the_entries(path, &entries)
}

/// The entries of a file of keys, as they are written down.
///
/// A file that is not there has no entries: it is the first change that is
/// made. A file that cannot be read is **said to be wrong**, and the file is
/// left alone.
fn read_the_entries(path: &Path) -> Result<Vec<Value>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{} 读不出来：{error}", path.display())),
    };
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("{} 读不出来：{error}", path.display()))?;
    match value {
        Value::Array(entries) => Ok(entries),
        _ => Err(format!(
            "{} 要是一个列表：[{{ \"key\": ..., \"command\": ... }}]",
            path.display()
        )),
    }
}

/// Writes the entries of a file of keys.
///
/// The file is written the way a person writes it: one entry under the other,
/// with a line at the end.
fn write_the_entries(path: &Path, entries: &[Value]) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(&Value::Array(entries.to_vec()))
        .map_err(|error| format!("键位文件写不出来：{error}"))?;
    text.push('\n');
    if let Some(folder) = path.parent()
        && !folder.as_os_str().is_empty()
    {
        fs::create_dir_all(folder)
            .map_err(|error| format!("{} 的文件夹建不出来：{error}", folder.display()))?;
    }
    fs::write(path, text).map_err(|error| format!("{} 写不进去：{error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{Command, CommandRegistry, Context};
    use crate::when::ContextKeys;

    fn registry() -> CommandRegistry {
        let mut registry = CommandRegistry::new();
        registry
            .register(
                Command::new("editor.format", "格式化文档", "编辑")
                    .with_key("alt+shift+f")
                    .expect("the key is read"),
            )
            .expect("the command is added");
        registry
            .register(
                Command::new("editor.rename", "重命名", "编辑")
                    .with_key("f2")
                    .expect("the key is read"),
            )
            .expect("the command is added");
        registry
    }

    #[test]
    fn a_file_is_read_into_the_changes_it_asks_for() {
        let changes = parse(
            r#"[{ "key": "ctrl+shift+p", "command": "editor.format" },
                { "key": "alt+shift+m", "command": "editor.rename" }]"#,
        );
        assert!(changes.errors.is_empty(), "got {:?}", changes.errors);
        assert_eq!(changes.bindings.len(), 2);
        assert_eq!(changes.bindings[1].command, "editor.rename");
        assert_eq!(changes.bindings[1].key, "alt+shift+m");
    }

    #[test]
    fn a_line_without_a_key_or_a_command_is_named_by_its_number() {
        let changes = parse(r#"[{ "command": "editor.format" }, { "key": "f2" }]"#);
        assert_eq!(changes.bindings.len(), 0);
        assert_eq!(changes.errors.len(), 2);
        assert!(
            changes.errors[0].contains("第 1 条"),
            "got {:?}",
            changes.errors
        );
        assert!(
            changes.errors[1].contains("第 2 条"),
            "got {:?}",
            changes.errors
        );
    }

    #[test]
    fn a_file_that_is_not_a_list_says_what_it_should_be() {
        let changes = parse(r#"{ "key": "f2" }"#);
        assert!(changes.bindings.is_empty());
        assert!(
            changes.errors[0].contains("列表"),
            "got {:?}",
            changes.errors
        );
    }

    #[test]
    fn a_file_that_is_not_json_says_so_and_nothing_more() {
        let changes = parse("this is not json");
        assert!(changes.bindings.is_empty());
        assert!(
            changes.errors[0].contains("读不出来"),
            "got {:?}",
            changes.errors
        );
    }

    #[test]
    fn a_change_of_a_command_that_is_not_there_is_refused() {
        let mut registry = registry();
        let errors = apply(
            &mut registry,
            &[Binding {
                key: "ctrl+shift+p".to_owned(),
                command: "editor.formt".to_owned(),
                when: None,
            }],
        );
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("editor.formt"), "got {errors:?}");
    }

    #[test]
    fn a_key_that_cannot_be_read_is_refused_and_the_others_are_made() {
        let mut registry = registry();
        let errors = apply(
            &mut registry,
            &[
                Binding {
                    key: "ctrl+strange+p".to_owned(),
                    command: "editor.format".to_owned(),
                    when: None,
                },
                Binding {
                    key: "alt+shift+m".to_owned(),
                    command: "editor.rename".to_owned(),
                    when: None,
                },
            ],
        );
        assert_eq!(errors.len(), 1, "got {errors:?}");
        assert!(errors[0].contains("strange"), "got {errors:?}");
        assert_eq!(
            registry
                .get("editor.rename")
                .and_then(|command| command.keybinding.as_ref())
                .map(|key| key.text()),
            Some("Alt+Shift+M".to_owned())
        );
    }

    #[test]
    fn the_key_a_command_has_after_a_change_is_the_new_one() {
        let mut registry = registry();
        apply(
            &mut registry,
            &[Binding {
                key: "ctrl+shift+p".to_owned(),
                command: "editor.format".to_owned(),
                when: None,
            }],
        );
        let pressed = crate::commands::PressedKey {
            letter: Some('p'),
            ctrl: true,
            shift: true,
            ..crate::commands::PressedKey::default()
        };
        assert_eq!(
            registry.by_key(&pressed).map(|command| command.id.as_str()),
            Some("editor.format")
        );
        let old = crate::commands::PressedKey {
            letter: Some('f'),
            alt: true,
            shift: true,
            ..crate::commands::PressedKey::default()
        };
        assert!(registry.by_key(&old).is_none(), "the old key is gone");
    }

    #[test]
    fn a_file_that_is_not_there_asks_for_nothing() {
        let missing = PathBuf::from("this-file-is-not-there").join(FILE_NAME);
        let changes = read(&missing);
        assert!(changes.bindings.is_empty());
        assert!(changes.errors.is_empty(), "got {:?}", changes.errors);
    }

    #[test]
    fn a_binding_with_a_when_keeps_the_when_it_was_written_with() {
        let changes =
            parse(r#"[{ "key": "f2", "command": "editor.rename", "when": "editorTextFocus" }]"#);
        assert!(changes.errors.is_empty(), "got {:?}", changes.errors);
        assert_eq!(changes.bindings.len(), 1);
        assert_eq!(
            changes.bindings[0].when.as_deref(),
            Some("editorTextFocus"),
            "the when is kept"
        );
    }

    #[test]
    fn a_binding_without_a_when_has_none() {
        // An old file has no when in it, and it still has to work.
        let changes = parse(r#"[{ "key": "f2", "command": "editor.rename" }]"#);
        assert!(changes.errors.is_empty(), "got {:?}", changes.errors);
        assert_eq!(changes.bindings.len(), 1);
        assert_eq!(changes.bindings[0].when, None);
    }

    #[test]
    fn a_when_that_cannot_be_read_is_named_and_the_binding_is_kept() {
        let changes =
            parse(r#"[{ "key": "f2", "command": "editor.rename", "when": "editorTextFocus &&" }]"#);
        assert_eq!(changes.errors.len(), 1, "got {:?}", changes.errors);
        assert!(
            changes.errors[0].contains("第 1 条"),
            "got {:?}",
            changes.errors
        );
        assert!(changes.errors[0].contains("&&"), "got {:?}", changes.errors);
        // The binding is still good: only its condition could not be read.
        assert_eq!(changes.bindings.len(), 1);
        assert_eq!(changes.bindings[0].command, "editor.rename");
        assert_eq!(changes.bindings[0].when, None);
    }

    #[test]
    fn a_binding_with_a_when_gives_the_command_that_condition() {
        let mut registry = registry();
        let errors = apply(
            &mut registry,
            &[Binding {
                key: "f2".to_owned(),
                command: "editor.rename".to_owned(),
                when: Some("editorTextFocus".to_owned()),
            }],
        );
        assert!(errors.is_empty(), "got {errors:?}");
        let mut keys = ContextKeys::new();
        keys.set_bool("editorTextFocus", true);
        assert!(
            registry.is_enabled_with("editor.rename", &Context::default(), &keys),
            "the editor has the focus"
        );
        let mut keys = ContextKeys::new();
        keys.set_bool("editorTextFocus", false);
        assert!(
            !registry.is_enabled_with("editor.rename", &Context::default(), &keys),
            "the editor does not have the focus"
        );
    }

    #[test]
    fn a_when_that_cannot_be_read_is_named_when_it_is_applied_and_the_others_are_made() {
        let mut registry = registry();
        let errors = apply(
            &mut registry,
            &[
                Binding {
                    key: "f2".to_owned(),
                    command: "editor.rename".to_owned(),
                    when: Some("editorTextFocus &&".to_owned()),
                },
                Binding {
                    key: "alt+shift+m".to_owned(),
                    command: "editor.format".to_owned(),
                    when: None,
                },
            ],
        );
        assert_eq!(errors.len(), 1, "got {errors:?}");
        assert!(errors[0].contains("when"), "got {errors:?}");
        // The other bindings are changed as they were.
        assert_eq!(
            registry
                .get("editor.format")
                .and_then(|command| command.keybinding.as_ref())
                .map(|key| key.text()),
            Some("Alt+Shift+M".to_owned())
        );
    }

    #[test]
    fn a_binding_without_a_when_leaves_the_command_as_it_was() {
        let mut registry = registry();
        let errors = apply(
            &mut registry,
            &[Binding {
                key: "alt+shift+m".to_owned(),
                command: "editor.rename".to_owned(),
                when: None,
            }],
        );
        assert!(errors.is_empty(), "got {errors:?}");
        let keys = ContextKeys::new();
        assert!(
            registry.is_enabled_with("editor.rename", &Context::default(), &keys),
            "the command keeps the condition it had"
        );
    }

    /// The file of a change of a key, in a folder of its own.
    fn the_file_of_a_change(name: &str) -> PathBuf {
        crate::testing::scratch_dir(name).join(FILE_NAME)
    }

    #[test]
    fn a_change_of_a_key_is_written_into_the_file() {
        let path = the_file_of_a_change("keybindings-write");
        write_a_change(
            &path,
            &Binding {
                key: "ctrl+shift+p".to_owned(),
                command: "editor.format".to_owned(),
                when: None,
            },
        )
        .expect("the change is written");
        let text = fs::read_to_string(&path).expect("the file is there");
        // The file that is written can be read again.
        let changes = parse(&text);
        assert!(changes.errors.is_empty(), "got {:?}", changes.errors);
        assert_eq!(changes.bindings.len(), 1);
        assert_eq!(changes.bindings[0].key, "ctrl+shift+p");
        assert_eq!(changes.bindings[0].command, "editor.format");
    }

    #[test]
    fn the_entries_of_the_same_command_are_replaced_and_the_others_are_left_alone() {
        let path = the_file_of_a_change("keybindings-replace");
        fs::write(
            &path,
            r#"[{ "key": "alt+shift+f", "command": "editor.format" },
                { "key": "f2", "command": "editor.rename" }]"#,
        )
        .expect("the file is written");
        write_a_change(
            &path,
            &Binding {
                key: "ctrl+shift+p".to_owned(),
                command: "editor.format".to_owned(),
                when: None,
            },
        )
        .expect("the change is written");
        let changes = parse(&fs::read_to_string(&path).expect("the file is there"));
        assert!(changes.errors.is_empty(), "got {:?}", changes.errors);
        assert_eq!(changes.bindings.len(), 2, "got {:?}", changes.bindings);
        let format = changes
            .bindings
            .iter()
            .find(|binding| binding.command == "editor.format")
            .expect("the command is there");
        assert_eq!(format.key, "ctrl+shift+p", "the old key is gone");
        assert!(
            changes
                .bindings
                .iter()
                .any(|binding| binding.command == "editor.rename"),
            "the other command is left alone"
        );
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_written_over() {
        let path = the_file_of_a_change("keybindings-broken");
        fs::write(&path, "this is not json").expect("the file is written");
        let said = write_a_change(
            &path,
            &Binding {
                key: "f2".to_owned(),
                command: "editor.rename".to_owned(),
                when: None,
            },
        )
        .expect_err("the file is not written");
        assert!(said.contains("读不出来"), "got {said}");
        assert_eq!(
            fs::read_to_string(&path).expect("the file is there"),
            "this is not json",
            "the file of the person is left alone"
        );
    }

    #[test]
    fn a_file_that_is_not_a_list_is_not_written_over() {
        let path = the_file_of_a_change("keybindings-not-a-list");
        fs::write(&path, r#"{ "key": "f2" }"#).expect("the file is written");
        let said = write_a_change(
            &path,
            &Binding {
                key: "f2".to_owned(),
                command: "editor.rename".to_owned(),
                when: None,
            },
        )
        .expect_err("the file is not written");
        assert!(said.contains("列表"), "got {said}");
        assert_eq!(
            fs::read_to_string(&path).expect("the file is there"),
            r#"{ "key": "f2" }"#,
            "the file of the person is left alone"
        );
    }

    #[test]
    fn the_when_of_a_command_is_written_when_it_has_one() {
        let path = the_file_of_a_change("keybindings-when");
        write_a_change(
            &path,
            &Binding {
                key: "f2".to_owned(),
                command: "editor.rename".to_owned(),
                when: Some("editorTextFocus".to_owned()),
            },
        )
        .expect("the change is written");
        let changes = parse(&fs::read_to_string(&path).expect("the file is there"));
        assert!(changes.errors.is_empty(), "got {:?}", changes.errors);
        assert_eq!(changes.bindings[0].when.as_deref(), Some("editorTextFocus"));
    }

    #[test]
    fn the_key_that_was_written_down_is_the_key_the_command_has() {
        let path = the_file_of_a_change("keybindings-round-trip");
        write_a_change(
            &path,
            &Binding {
                key: "ctrl+shift+p".to_owned(),
                command: "editor.format".to_owned(),
                when: None,
            },
        )
        .expect("the change is written");
        // The next run reads the file and puts the keys in: the key that was
        // changed is the key the command has.
        let changes = read(&path);
        assert!(changes.errors.is_empty(), "got {:?}", changes.errors);
        let mut registry = registry();
        let errors = apply(&mut registry, &changes.bindings);
        assert!(errors.is_empty(), "got {errors:?}");
        assert_eq!(
            registry
                .get("editor.format")
                .and_then(|command| command.keybinding.as_ref())
                .map(|key| key.text()),
            Some("Ctrl+Shift+P".to_owned())
        );
    }

    #[test]
    fn the_folder_of_the_file_is_made_when_it_is_not_there() {
        let directory = crate::testing::scratch_dir("keybindings-folder");
        let path = directory.join("keys").join(FILE_NAME);
        write_a_change(
            &path,
            &Binding {
                key: "f2".to_owned(),
                command: "editor.rename".to_owned(),
                when: None,
            },
        )
        .expect("the change is written");
        assert!(path.is_file(), "the file is there");
    }
}
