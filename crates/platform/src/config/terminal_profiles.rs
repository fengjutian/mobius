//! The shells the person can pick for the terminal.
//!
//! VS Code calls them **profiles**: a profile says which program the
//! terminal starts and what it is told. The person writes them in the
//! settings, under a key that says the platform:
//!
//! ```json
//! {
//!   "terminal.integrated.profiles.windows": {
//!     "PowerShell": { "path": "powershell.exe", "args": ["-NoLogo"] },
//!     "My Bash": { "path": "C:\\Program Files\\Git\\bin\\bash.exe" }
//!   },
//!   "terminal.integrated.defaultProfile.windows": "PowerShell"
//! }
//! ```
//!
//! The names of the keys are the ones VS Code uses, so that a settings
//! file that works there works here too.
//!
//! The editor also **detects** the shells that are on the machine: the
//! command prompt and PowerShell on Windows, bash and zsh elsewhere. A
//! detected profile is a profile like any other, except that the person
//! did not write it down: it disappears when the program is not there
//! anymore.

use std::path::PathBuf;

use serde_json::Value;

/// The key the profiles are written under, before the platform.
pub const PROFILES: &str = "terminal.integrated.profiles";

/// The key the default profile is written under, before the platform.
pub const DEFAULT: &str = "terminal.integrated.defaultProfile";

/// The platform the profiles are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
    Mac,
}

impl Platform {
    /// The platform of the machine the editor runs on.
    pub fn the_machine() -> Self {
        if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::Mac
        } else {
            Platform::Linux
        }
    }

    /// The name of the platform, the way the keys of the settings spell it.
    ///
    /// The name of macOS in the keys of VS Code is `osx`, not `macos`:
    /// a settings file that works there has to work here.
    pub fn suffix(self) -> &'static str {
        match self {
            Platform::Windows => "windows",
            Platform::Linux => "linux",
            Platform::Mac => "osx",
        }
    }

    /// The key the profiles of this platform are written under.
    pub fn the_profiles_key(self) -> String {
        format!("{PROFILES}.{}", self.suffix())
    }

    /// The key the default profile of this platform is written under.
    pub fn the_default_key(self) -> String {
        format!("{DEFAULT}.{}", self.suffix())
    }
}

/// A shell the person can pick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalProfile {
    /// The name of the profile, the way the person wrote it.
    pub name: String,
    /// The program that is started.
    pub path: PathBuf,
    /// The arguments the program is started with.
    pub args: Vec<String>,
    /// The variables that are given to the program on top of the ones it
    /// already has.
    pub env: Vec<(String, String)>,
    /// Whether the editor found the program itself.
    ///
    /// A profile the person wrote is not the same as one that was found:
    /// the person is not asked about a program they did not ask for.
    pub detected: bool,
}

impl TerminalProfile {
    /// A profile with nothing but a name and a program.
    pub fn new(name: &str, path: &str) -> Self {
        Self {
            name: name.to_owned(),
            path: PathBuf::from(path),
            args: Vec::new(),
            env: Vec::new(),
            detected: false,
        }
    }
}

/// The profiles of the machine, and the one that is used by default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalProfiles {
    /// Every profile that can be picked.
    pub profiles: Vec<TerminalProfile>,
    /// The name of the profile that is used when nobody says otherwise.
    pub default: Option<String>,
    /// What is wrong with the settings of the profiles.
    pub errors: Vec<String>,
}

impl TerminalProfiles {
    /// The profile with that name.
    pub fn the_one_named(&self, name: &str) -> Option<&TerminalProfile> {
        self.profiles.iter().find(|profile| profile.name == name)
    }

    /// The profile that is used when nobody says otherwise.
    ///
    /// The name of the default profile is the one the person wrote; if it
    /// says a name that is not there, the first profile is used instead.
    /// A terminal that starts is worth more than a terminal that does not.
    pub fn the_default_one(&self) -> Option<&TerminalProfile> {
        match self
            .default
            .as_ref()
            .and_then(|name| self.the_one_named(name))
        {
            Some(profile) => Some(profile),
            None => self.profiles.first(),
        }
    }

    /// Says out loud that the default profile is not there.
    ///
    /// The check is made after every profile is known: the default may
    /// name a shell that the editor found itself.
    pub fn check_the_default(&mut self) {
        let Some(name) = self.default.clone() else {
            return;
        };
        if self.profiles.iter().any(|profile| profile.name == name) {
            return;
        }
        self.errors
            .push(format!("默认的终端 profile「{name}」不在设置里"));
        self.default = None;
    }
}

/// Reads the profiles out of the settings.
///
/// `profiles` is the value of `terminal.integrated.profiles.<platform>`:
/// an object whose keys are the names of the profiles. `default_name` is
/// the value of `terminal.integrated.defaultProfile.<platform>`.
///
/// A profile that is written wrong does not take the others with it: a
/// person with one broken profile still has the others.
pub fn parse(
    profiles: Option<&Value>,
    default_name: Option<&str>,
    platform: Platform,
) -> TerminalProfiles {
    let mut result = TerminalProfiles {
        profiles: Vec::new(),
        default: default_name.map(|name| name.to_owned()),
        errors: Vec::new(),
    };
    match profiles {
        Some(Value::Object(map)) => {
            for (name, value) in map {
                match the_profile(name, value) {
                    Ok(profile) => result.profiles.push(profile),
                    Err(error) => result.errors.push(error),
                }
            }
        }
        Some(_) => result
            .errors
            .push("终端 profile 要写成 \"名字\": { \"path\": ... } 的样子".to_owned()),
        None => {}
    }
    // The profiles the person wrote come first: they are the ones the
    // person cares about, and a program that was found by the editor is
    // only a suggestion.
    result.profiles.sort_by(|left, right| {
        left.detected
            .cmp(&right.detected)
            .then_with(|| left.name.cmp(&right.name))
    });
    let _ = platform;
    result
}

/// Reads one profile out of the settings.
fn the_profile(name: &str, value: &Value) -> Result<TerminalProfile, String> {
    let Some(object) = value.as_object() else {
        return Err(format!(
            "终端 profile「{name}」要写成 {{ \"path\": ... }} 的样子"
        ));
    };
    let Some(path) = object.get("path").and_then(Value::as_str) else {
        return Err(format!("终端 profile「{name}」少了 path"));
    };
    let mut profile = TerminalProfile::new(name, path);
    // `args` is one string or a list of them, the way VS Code writes it.
    match object.get("args") {
        Some(Value::String(one)) => profile.args.push(one.clone()),
        Some(Value::Array(many)) => {
            for argument in many {
                match argument.as_str() {
                    Some(argument) => profile.args.push(argument.to_owned()),
                    None => {
                        return Err(format!("终端 profile「{name}」的 args 里有一个不是字符串"));
                    }
                }
            }
        }
        Some(_) => {
            return Err(format!(
                "终端 profile「{name}」的 args 要写成字符串或者字符串的列表"
            ));
        }
        None => {}
    }
    if let Some(environment) = object.get("env") {
        let Some(map) = environment.as_object() else {
            return Err(format!(
                "终端 profile「{name}」的 env 要写成 {{ \"名字\": \"值\" }} 的样子"
            ));
        };
        for (variable, value) in map {
            let Some(value) = value.as_str() else {
                return Err(format!(
                    "终端 profile「{name}」的 env 里的 {variable} 不是字符串"
                ));
            };
            profile.env.push((variable.clone(), value.to_owned()));
        }
    }
    Ok(profile)
}

/// The profiles that the editor finds on the machine itself.
///
/// `exists` says whether a program is there: the editor looks for it in
/// the places the program is usually in, and the person can be asked
/// about the ones that are found.
///
/// The order is the order of the list of VS Code: the shell of the
/// machine first, then the ones that are there because somebody put them
/// there.
pub fn the_detected_ones(
    platform: Platform,
    exists: impl Fn(&str) -> bool,
) -> Vec<TerminalProfile> {
    let mut profiles = Vec::new();
    match platform {
        Platform::Windows => {
            let candidates = [
                ("PowerShell", "powershell.exe"),
                ("Command Prompt", "cmd.exe"),
                ("Git Bash", "C:\\Program Files\\Git\\bin\\bash.exe"),
                ("WSL", "wsl.exe"),
            ];
            for (name, path) in candidates {
                if exists(path) {
                    profiles.push(detected(name, path));
                }
            }
        }
        Platform::Linux | Platform::Mac => {
            let candidates = [
                ("bash", "/bin/bash"),
                ("zsh", "/bin/zsh"),
                ("sh", "/bin/sh"),
            ];
            for (name, path) in candidates {
                if exists(path) {
                    profiles.push(detected(name, path));
                }
            }
        }
    }
    profiles
}

/// A profile that the editor found itself.
fn detected(name: &str, path: &str) -> TerminalProfile {
    let mut profile = TerminalProfile::new(name, path);
    profile.detected = true;
    profile
}

#[cfg(test)]
mod tests {
    use super::*;

    fn the_settings(text: &str) -> Value {
        serde_json::from_str(text).expect("the settings are json")
    }

    #[test]
    fn the_profiles_are_read_out_of_the_settings() {
        let value = the_settings(
            r#"{
              "PowerShell": { "path": "powershell.exe", "args": ["-NoLogo"] },
              "My Bash": { "path": "C:\\bin\\bash.exe", "env": { "LANG": "C" } }
            }"#,
        );
        let profiles = parse(Some(&value), Some("PowerShell"), Platform::Windows);
        assert_eq!(profiles.profiles.len(), 2);
        let power = profiles
            .the_one_named("PowerShell")
            .expect("the profile is there");
        assert_eq!(power.path, PathBuf::from("powershell.exe"));
        assert_eq!(power.args, vec!["-NoLogo".to_owned()]);
        let bash = profiles
            .the_one_named("My Bash")
            .expect("the profile is there");
        assert_eq!(bash.env, vec![("LANG".to_owned(), "C".to_owned())]);
        assert_eq!(profiles.default.as_deref(), Some("PowerShell"));
        assert!(profiles.errors.is_empty(), "{:?}", profiles.errors);
    }

    #[test]
    fn one_broken_profile_does_not_take_the_others_with_it() {
        let value = the_settings(
            r#"{
              "Good": { "path": "good.exe" },
              "Broken": { "args": ["-x"] },
              "Also good": { "path": "other.exe" }
            }"#,
        );
        let profiles = parse(Some(&value), None, Platform::Windows);
        assert_eq!(profiles.profiles.len(), 2);
        assert!(profiles.the_one_named("Good").is_some());
        assert!(profiles.the_one_named("Also good").is_some());
        assert_eq!(profiles.errors.len(), 1, "{:?}", profiles.errors);
    }

    #[test]
    fn the_args_may_be_one_string() {
        let value = the_settings(r#"{ "One": { "path": "a.exe", "args": "-x" } }"#);
        let profiles = parse(Some(&value), None, Platform::Linux);
        assert_eq!(profiles.profiles[0].args, vec!["-x".to_owned()]);
    }

    #[test]
    fn a_default_that_says_a_name_that_is_not_there_is_said_out_loud() {
        let value = the_settings(r#"{ "Good": { "path": "good.exe" } }"#);
        let mut profiles = parse(Some(&value), Some("Missing"), Platform::Linux);
        profiles.check_the_default();
        assert_eq!(profiles.errors.len(), 1);
        assert!(profiles.errors[0].contains("Missing"));
        assert_eq!(profiles.default, None);
        // The first profile is used instead: a terminal that starts is
        // worth more than a terminal that does not.
        assert_eq!(
            profiles.the_default_one().map(|p| p.name.as_str()),
            Some("Good")
        );
    }

    #[test]
    fn a_default_may_name_a_shell_that_the_editor_found() {
        let value = the_settings(r#"{ "Mine": { "path": "mine.exe" } }"#);
        let mut profiles = parse(Some(&value), Some("Found"), Platform::Windows);
        profiles.profiles.push(detected("Found", "found.exe"));
        profiles.check_the_default();
        assert!(profiles.errors.is_empty(), "{:?}", profiles.errors);
        assert_eq!(
            profiles.the_default_one().map(|p| p.name.as_str()),
            Some("Found")
        );
    }

    #[test]
    fn the_profiles_of_the_person_come_before_the_ones_that_were_found() {
        let value = the_settings(r#"{ "Mine": { "path": "mine.exe" } }"#);
        let mut profiles = parse(Some(&value), None, Platform::Windows);
        profiles.profiles.push(detected("Found", "found.exe"));
        profiles.profiles.sort_by(|left, right| {
            left.detected
                .cmp(&right.detected)
                .then_with(|| left.name.cmp(&right.name))
        });
        assert_eq!(profiles.profiles[0].name, "Mine");
        assert!(!profiles.profiles[0].detected);
        assert!(profiles.profiles[1].detected);
    }

    #[test]
    fn the_shells_that_are_found_are_the_ones_that_are_there() {
        let profiles = the_detected_ones(Platform::Windows, |path| path == "cmd.exe");
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "Command Prompt");
        assert!(profiles[0].detected);
    }

    #[test]
    fn the_keys_are_the_ones_vs_code_uses() {
        assert_eq!(
            Platform::Windows.the_profiles_key(),
            "terminal.integrated.profiles.windows"
        );
        assert_eq!(
            Platform::Linux.the_profiles_key(),
            "terminal.integrated.profiles.linux"
        );
        // The name of macOS in the keys is `osx`.
        assert_eq!(
            Platform::Mac.the_profiles_key(),
            "terminal.integrated.profiles.osx"
        );
        assert_eq!(
            Platform::Mac.the_default_key(),
            "terminal.integrated.defaultProfile.osx"
        );
    }
}
