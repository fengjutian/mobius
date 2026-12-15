//! The work that was not saved, kept so that a crash does not throw it away.
//!
//! A file that has changes in it is written to a backup every few seconds.
//! The backups go to the folder of the user, next to the file of the
//! settings: they belong to the person, not to the project.
//!
//! When the editor starts again, the backups are read and the text of the
//! files that were being worked on is put back into the editor. The file on
//! disk is **not** touched: the person decides what to do with the text that
//! came back, and saving it goes through the same road as every other save —
//! a file that changed on the disk in the meantime is not overwritten.
//!
//! A backup is thrown away when the file is saved. What is left in the
//! folder when the editor is closed is the work that was not saved, and it
//! is put back the next time the editor starts.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The name of the folder the backups live in.
pub const FOLDER: &str = "hot-exit";

/// The name of the setting that says when the work that is not saved is
/// kept.
pub const SETTING: &str = "files.hotExit";

/// The biggest file that is backed up.
///
/// A file that is bigger than this is not written to the backup: a hundred
/// megabyte of text, written again every few seconds, is a cost nobody
/// asked for. The file is still edited and still saved by hand.
pub const MAX_BYTES: u64 = 10 * 1024 * 1024;

/// When the work that is not saved is kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// The work is thrown away when the editor is closed.
    Off,
    /// The work is kept, and put back the next time the editor starts.
    #[default]
    OnExit,
}

impl Mode {
    /// Every mode, in the order the settings page shows them.
    pub fn all() -> [Mode; 2] {
        [Mode::Off, Mode::OnExit]
    }

    /// Reads the name the settings file uses.
    ///
    /// A name that is not one of ours keeps the work: throwing it away is
    /// the worse mistake of the two, and a name from a future version of
    /// the editor is not a reason to lose a file.
    pub fn parse(text: Option<&str>) -> Mode {
        match text {
            Some("off") => Mode::Off,
            _ => Mode::OnExit,
        }
    }

    /// The name this mode has in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::OnExit => "onExit",
        }
    }

    /// The name the settings page shows.
    pub fn title(self) -> &'static str {
        match self {
            Mode::Off => "关闭",
            Mode::OnExit => "退出时保留",
        }
    }
}

/// One backup: the text of a file that was not saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    /// The file the text belongs to.
    pub path: PathBuf,
    /// The text that was in the editor.
    pub text: String,
    /// When the backup was written, in seconds since the epoch.
    pub at: u64,
    /// When the file on the disk was changed the last time, in seconds since
    /// the epoch.
    ///
    /// It is zero when the time is not known. The time is what tells the
    /// person that the file was changed behind the editor's back while the
    /// work was in the backup.
    pub mtime: u64,
}

/// The place the backups live in.
///
/// Next to the settings of the user: Windows keeps both under `%APPDATA%`,
/// the other systems under the folder the environment names. A machine that
/// names none of them has no place for the backups, which is not an error:
/// the work is then only in the editor.
pub fn folder() -> Option<PathBuf> {
    if let Some(base) = std::env::var_os("APPDATA") {
        return Some(PathBuf::from(base).join("CodeWeaver").join(FOLDER));
    }
    if let Some(base) = std::env::var_os("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(base).join("CodeWeaver").join(FOLDER));
    }
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join(".config")
            .join("CodeWeaver")
            .join(FOLDER)
    })
}

/// The name of the folder the backups of a window without a project live in.
pub const NO_PROJECT: &str = "no-project";

/// The folder the backups of one project live in.
///
/// Every project has a folder of its own, named after its roots the way the
/// caches of a project are named ([`mobius_workspace::cache`]). That is
/// what keeps the work of one window out of another window's editor: a window
/// that opens a project reads the backups of **that** project, and the work
/// of the projects that were open in other windows is left where it is.
///
/// A window without a project keeps its work in `no-project`: there is
/// nothing to tell one such window from another, so they share one folder.
pub fn folder_for(base: &Path, roots: &[PathBuf]) -> PathBuf {
    if roots.is_empty() {
        return base.join(NO_PROJECT);
    }
    base.join(mobius_workspace::cache::the_name_of(roots))
}

/// The name of the file a backup is kept in.
///
/// The path of a file cannot be the name of a file on Windows, so the name
/// is a number the path gives: the same path always has the same name, and
/// two different paths never have the same one.
///
/// The number is one that never changes: the same path must have the same
/// name in every version of the editor, or the backups of one version would
/// be lost in the next.
pub fn file_name_of(path: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}.json")
}

/// The time, in seconds since the epoch.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

/// The time a file was changed the last time, in seconds since the epoch.
///
/// It is zero when the time is not known: a file that is not there, or a
/// machine whose files do not say when they were changed.
pub fn mtime_of(path: &Path) -> u64 {
    path.metadata()
        .and_then(|data| data.modified())
        .ok()
        .and_then(|when| when.duration_since(UNIX_EPOCH).ok())
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

/// Writes the text of a file into the folder of the backups.
pub fn write(folder: &Path, path: &Path, text: &str, at: u64) -> Result<(), String> {
    fs::create_dir_all(folder)
        .map_err(|error| format!("{} 建不出来：{error}", folder.display()))?;
    let data = serde_json::to_vec(&serde_json::json!({
        "path": path.to_string_lossy(),
        "text": text,
        "at": at,
        "mtime": mtime_of(path),
    }))
    .map_err(|error| format!("备份写不出来：{error}"))?;
    let file = folder.join(file_name_of(path));
    fs::write(&file, data).map_err(|error| format!("{} 写不进去：{error}", file.display()))
}

/// Reads every backup in the folder.
///
/// A backup that cannot be read is skipped: one broken file does not take
/// the work of the others with it.
pub fn read_all(folder: &Path) -> Vec<Backup> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut backups = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let Ok(data) = fs::read(&path) else {
            continue;
        };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&data) else {
            continue;
        };
        let (Some(file), Some(text)) = (value["path"].as_str(), value["text"].as_str()) else {
            continue;
        };
        backups.push(Backup {
            path: PathBuf::from(file),
            text: text.to_owned(),
            at: value["at"].as_u64().unwrap_or(0),
            mtime: value["mtime"].as_u64().unwrap_or(0),
        });
    }
    backups.sort_by(|left, right| left.path.cmp(&right.path));
    backups
}

/// Throws the backup of a file away.
///
/// The file was saved: the work is on the disk now, and the backup is only
/// in the way.
pub fn remove(folder: &Path, path: &Path) -> Result<(), String> {
    let file = folder.join(file_name_of(path));
    match fs::remove_file(&file) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{} 删不掉：{error}", file.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own, for a test that needs one.
    fn a_folder(name: &str) -> PathBuf {
        let folder = std::env::current_exe()
            .expect("the test binary has a place")
            .parent()
            .expect("the test binary is in a folder")
            .join(format!("hot-exit-test-{name}"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("the folder is made");
        folder
    }

    #[test]
    fn the_name_of_a_backup_is_the_same_every_time() {
        let path = PathBuf::from("C:\\work\\main.rs");
        assert_eq!(file_name_of(&path), file_name_of(&path));
        assert_ne!(
            file_name_of(&path),
            file_name_of(&PathBuf::from("C:\\work\\other.rs"))
        );
        assert!(file_name_of(&path).ends_with(".json"));
    }

    #[test]
    fn a_text_that_is_written_can_be_read_again() {
        let folder = a_folder("round-trip");
        let path = PathBuf::from("C:\\work\\main.rs");

        write(&folder, &path, "the text that was not saved\n", 42).expect("the backup is written");

        let backups = read_all(&folder);
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].path, path);
        assert_eq!(backups[0].text, "the text that was not saved\n");
        assert_eq!(backups[0].at, 42);
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_time_the_file_was_changed_is_remembered() {
        let folder = a_folder("time");
        let file = folder.join("main.rs");
        fs::write(&file, "one\n").expect("the file is written");

        write(&folder, &file, "the text\n", 1).expect("the backup is written");

        let backups = read_all(&folder);
        assert_eq!(backups.len(), 1);
        assert_eq!(
            backups[0].mtime,
            mtime_of(&file),
            "the time the file was changed is the one of the file"
        );
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_backup_that_is_thrown_away_is_not_read_again() {
        let folder = a_folder("removed");
        let path = PathBuf::from("C:\\work\\main.rs");
        write(&folder, &path, "text\n", 1).expect("the backup is written");

        remove(&folder, &path).expect("the backup is thrown away");

        assert!(
            read_all(&folder).is_empty(),
            "the work is not in the way any more"
        );
        // Throwing away a backup that is not there is not a mistake.
        remove(&folder, &path).expect("nothing to throw away");
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_file_that_is_not_a_backup_is_skipped() {
        let folder = a_folder("broken");
        fs::write(folder.join("not-a-backup.json"), "{ not a file").expect("the file is written");
        fs::write(folder.join("something.txt"), "text").expect("the file is written");

        assert!(
            read_all(&folder).is_empty(),
            "a broken file is not a backup"
        );
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_folder_that_is_not_there_has_no_backups() {
        assert!(read_all(&PathBuf::from("nowhere-at-all")).is_empty());
    }

    #[test]
    fn the_mode_is_read_from_the_name_the_settings_file_uses() {
        assert_eq!(Mode::parse(Some("onExit")), Mode::OnExit);
        assert_eq!(Mode::parse(Some("off")), Mode::Off);
        assert_eq!(
            Mode::parse(None),
            Mode::OnExit,
            "the work is kept by default"
        );
        assert_eq!(
            Mode::parse(Some("onTypeChange")),
            Mode::OnExit,
            "a name that is not known keeps the work"
        );
    }

    #[test]
    fn every_mode_has_a_name_in_the_settings_file_and_a_name_on_the_page() {
        for mode in Mode::all() {
            assert_eq!(
                Mode::parse(Some(mode.id())),
                mode,
                "the name of {mode:?} is read back"
            );
            assert!(!mode.title().is_empty(), "the page has a name for {mode:?}");
        }
    }
}
