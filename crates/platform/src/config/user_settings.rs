//! The settings of the person who uses the editor.
//!
//! They live in one file: `%APPDATA%\CodeWeaver\settings.json` on Windows,
//! `~/.config/CodeWeaver/settings.json` everywhere else. The file is JSON,
//! and the names of the settings are the names **VS Code uses**:
//!
//! ```json
//! {
//!     "editor.fontSize": 16,
//!     "editor.maxTokenizationLineLength": 50000
//! }
//! ```
//!
//! Two rules matter here:
//!
//! - **The file is not ours alone.** A person may write settings in it that
//!   the editor does not know (they may be on their way to a version that
//!   knows them), and they may write settings of other editors in it. So the
//!   file is read as a whole, and it is written back as a whole: a setting
//!   the editor does not know is kept, not dropped.
//! - **A setting is written where it is changed.** Changing a setting writes
//!   the file again with that one setting changed, and the other settings of
//!   the file stay as they were.
//!
//! The file of the workspace is a different thing: it belongs to a project
//! and it is written by [`crate::workspace_file`].

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// The name of the file the settings of the user live in.
pub const FILE_NAME: &str = "settings.json";

/// The settings of the user, as the file writes them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserSettings {
    /// The file the settings are in, when there is one.
    ///
    /// A machine that has no place for them (no `%APPDATA%`, no `HOME`) has
    /// no file: the settings live in the editor until it is closed.
    path: Option<PathBuf>,
    /// What the file says.
    ///
    /// The settings are kept in a map, so they are written back in the order
    /// of their names: a file that is written twice the same way is the same
    /// file.
    values: Map<String, Value>,
    /// What could not be read, one line per mistake.
    errors: Vec<String>,
}

impl UserSettings {
    /// Reads the settings of the user.
    ///
    /// A file that is not there is not a mistake: the editor starts with the
    /// values it has of its own. A file that cannot be read is named, and the
    /// editor starts with the same values.
    pub fn read(path: Option<PathBuf>) -> Self {
        let mut settings = UserSettings {
            path,
            values: Map::new(),
            errors: Vec::new(),
        };
        let Some(path) = settings.path.clone() else {
            return settings;
        };
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return settings,
            Err(error) => {
                settings
                    .errors
                    .push(format!("{} 读不出来：{error}", path.display()));
                return settings;
            }
        };
        match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(values)) => settings.values = values,
            Ok(_) => settings.errors.push(format!(
                "{} 不是一个装着设置的对象，没有用上",
                path.display()
            )),
            Err(error) => settings
                .errors
                .push(format!("{} 读不出来：{error}", path.display())),
        }
        settings
    }

    /// The file the settings are in.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// What the file says about one setting.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    /// What the file says about one setting, as a number.
    pub fn number(&self, key: &str) -> Option<f64> {
        self.values.get(key).and_then(Value::as_f64)
    }

    /// What the file says about one setting, as a switch.
    pub fn flag(&self, key: &str) -> Option<bool> {
        self.values.get(key).and_then(Value::as_bool)
    }

    /// What the file says about one setting, as text.
    pub fn text(&self, key: &str) -> Option<&str> {
        self.values.get(key).and_then(Value::as_str)
    }

    /// What the file says about one setting, as a list of texts.
    ///
    /// A setting that is not a list is no list at all: the values that are
    /// not texts are left out, and the rest is what is left.
    pub fn texts(&self, key: &str) -> Vec<String> {
        self.values
            .get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Every setting the file has, by name.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.values.keys().map(String::as_str)
    }

    /// What could not be read, one line per mistake.
    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    /// Writes a setting into the file.
    ///
    /// The file is written again with that one setting changed; the settings
    /// the editor does not know stay as they were. Returns the mistake, if
    /// there was one.
    pub fn set(&mut self, key: &str, value: Value) -> Result<(), String> {
        self.values.insert(key.to_owned(), value);
        self.write()
    }

    /// Writes several related settings as one file replacement.
    pub fn set_all(
        &mut self,
        values: impl IntoIterator<Item = (String, Value)>,
    ) -> Result<(), String> {
        let previous = self.values.clone();
        for (key, value) in values {
            self.values.insert(key, value);
        }
        if let Err(error) = self.write() {
            self.values = previous;
            return Err(error);
        }
        Ok(())
    }

    /// Takes a setting out of the file.
    pub fn remove(&mut self, key: &str) -> Result<(), String> {
        self.values.remove(key);
        self.write()
    }

    /// Writes the file.
    ///
    /// A machine with no file for the settings has nowhere to write them:
    /// the setting is kept in the editor, and the editor says so.
    pub fn write(&self) -> Result<(), String> {
        let Some(path) = self.path.as_ref() else {
            return Err("这台机器上没有地方放设置文件".to_owned());
        };
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)
                .map_err(|error| format!("{} 建不出来：{error}", folder.display()))?;
        }
        let text = self.to_text();
        match fs::write(path, &text) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                replace_a_file(path, text.as_bytes()).map_err(|replacement_error| {
                    format!(
                        "{} 写不进去：{error}；替换文件也失败：{replacement_error}",
                        path.display()
                    )
                })
            }
            Err(error) => Err(format!("{} 写不进去：{error}", path.display())),
        }
    }

    /// The file as it is written.
    ///
    /// The settings are written the way VS Code writes them: four spaces for
    /// one step of the indentation, and a new line at the end of the file.
    pub fn to_text(&self) -> String {
        let mut keys: Vec<&String> = self.values.keys().collect();
        keys.sort();
        let mut text = String::from("{\n");
        for (index, key) in keys.iter().enumerate() {
            let name = serde_json::to_string(key).unwrap_or_else(|_| "\"\"".to_owned());
            let value =
                serde_json::to_string(&self.values[*key]).unwrap_or_else(|_| "null".to_owned());
            text.push_str(&format!("    {name}: {value}"));
            if index + 1 < keys.len() {
                text.push(',');
            }
            text.push('\n');
        }
        text.push_str("}\n");
        text
    }
}

/// Replaces a settings file through its parent directory.
///
/// Some Windows launchers give an existing file a narrower ACL than its
/// directory. That file can refuse to be opened for truncation, or refuse to
/// be renamed aside, while still allowing a fresh file beside it to replace
/// it. A fresh file inherits the directory ACL, so it is filled first and then
/// renamed directly over the old file. The old file is only moved aside when
/// that direct replacement is refused (a read-only target does this), and is
/// put back if the fresh file still cannot take its place.
fn replace_a_file(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let Some(folder) = path.parent() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the settings file has no parent directory",
        ));
    };
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("settings.json");
    let nonce = std::process::id();
    let mut last_collision = None;
    for attempt in 0..100_u32 {
        let temporary = folder.join(format!(".{name}.{nonce}.{attempt}.tmp"));
        let backup = folder.join(format!(".{name}.{nonce}.{attempt}.bak"));
        let mut output = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(output) => output,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                last_collision = Some(error);
                continue;
            }
            Err(error) => return Err(error),
        };
        if let Err(error) = output.write_all(contents).and_then(|()| output.sync_all()) {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        drop(output);

        if let Err(error) = fs::rename(&temporary, path) {
            // A read-only target refuses a direct replacement. Move it aside
            // and put the fresh file in its place, with the old file restored
            // if that second step fails.
            if let Err(move_error) = fs::rename(path, &backup) {
                let _ = fs::remove_file(&temporary);
                return Err(if move_error.kind() == std::io::ErrorKind::NotFound {
                    error
                } else {
                    move_error
                });
            }
            if let Err(error) = fs::rename(&temporary, path) {
                let _ = fs::rename(&backup, path);
                let _ = fs::remove_file(&temporary);
                return Err(error);
            }
            remove_backup(&backup);
        }
        return Ok(());
    }
    Err(last_collision.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "no temporary settings filename was available",
        )
    }))
}

/// Removes the old file after the fresh one is in place.
fn remove_backup(path: &Path) {
    if fs::remove_file(path).is_ok() {
        return;
    }
    // A read-only old file cannot be removed until that bit is cleared.
    if let Ok(mut permissions) = fs::metadata(path).map(|data| data.permissions()) {
        permissions.set_readonly(false);
        let _ = fs::set_permissions(path, permissions);
    }
    let _ = fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own, for a test that needs one.
    ///
    /// Every test has a folder of its own: tests that share one folder take
    /// the files of each other away, and a test that reads a file another test
    /// has just removed fails for a reason that has nothing to do with the
    /// code.
    fn a_folder(name: &str) -> PathBuf {
        let folder = std::env::current_exe()
            .expect("the test binary has a place")
            .parent()
            .expect("the test binary is in a folder")
            .join(format!("user-settings-test-{name}"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("the folder is made");
        folder
    }

    /// A file of its own, with a text in it.
    fn a_file_with(name: &str, text: &str) -> (PathBuf, UserSettings) {
        let folder = a_folder(name);
        let path = folder.join(FILE_NAME);
        fs::write(&path, text).expect("the file is written");
        let settings = UserSettings::read(Some(path.clone()));
        (path, settings)
    }

    #[test]
    fn the_settings_of_the_user_are_read_from_the_file() {
        let (path, settings) = a_file_with("read", "{ \"editor.fontSize\": 18 }");
        assert_eq!(settings.number("editor.fontSize"), Some(18.0));
        assert!(settings.errors().is_empty());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_file_that_is_not_there_leaves_the_settings_alone() {
        // The file of the person who runs the tests is not read: the settings
        // of the editor are the ones of the test, or there are none.
        let path = a_folder("not-there").join(FILE_NAME);
        let settings = UserSettings::read(Some(path));
        assert!(settings.errors().is_empty());
        assert_eq!(settings.number("editor.fontSize"), None);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_named() {
        let (path, settings) = a_file_with("broken", "{ not a file");
        assert_eq!(settings.errors().len(), 1);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_setting_that_is_written_can_be_read_again() {
        let (path, mut settings) = a_file_with("written", "{}");
        settings
            .set("editor.fontSize", Value::from(20))
            .expect("the setting is written");
        let again = UserSettings::read(Some(path.clone()));
        assert_eq!(again.number("editor.fontSize"), Some(20.0));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_setting_the_editor_does_not_know_is_kept() {
        let (path, mut settings) = a_file_with("unknown", "{ \"editor.tabSize\": 4 }");
        settings
            .set("editor.fontSize", Value::from(20))
            .expect("the setting is written");
        let again = UserSettings::read(Some(path.clone()));
        assert_eq!(again.number("editor.tabSize"), Some(4.0));
        assert_eq!(again.number("editor.fontSize"), Some(20.0));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn the_file_is_written_the_way_vs_code_writes_it() {
        let settings = UserSettings {
            path: None,
            values: Map::new(),
            errors: Vec::new(),
        };
        let mut settings = settings;
        settings
            .values
            .insert("editor.fontSize".to_owned(), Value::from(16));
        let text = settings.to_text();
        assert!(
            text.starts_with("{\n    \"editor.fontSize\": 16\n}\n"),
            "got {text}"
        );
    }

    #[test]
    fn a_settings_file_can_be_replaced_without_truncating_the_old_file() {
        let folder = a_folder("replace");
        let path = folder.join(FILE_NAME);
        fs::write(&path, "old").expect("the old file is written");

        replace_a_file(&path, b"new").expect("the file is replaced");

        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(
            fs::read_dir(&folder).unwrap().count(),
            1,
            "the temporary file and backup are cleaned up"
        );
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn a_read_only_settings_file_can_be_replaced() {
        let folder = a_folder("read-only-replace");
        let path = folder.join(FILE_NAME);
        fs::write(&path, "old").expect("the old file is written");
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).unwrap();

        replace_a_file(&path, b"new").expect("the read-only file is replaced");

        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(
            fs::read_dir(&folder).unwrap().count(),
            1,
            "the temporary file is cleaned up"
        );
        let _ = fs::remove_dir_all(folder);
    }
}
