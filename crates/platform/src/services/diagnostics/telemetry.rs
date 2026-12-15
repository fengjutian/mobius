//! What the editor tells about how it is used.
//!
//! The editor can write down what it did — which file was opened, which
//! command was run, how long the window took to start. That is **telemetry**.
//!
//! Two rules decide what is written:
//!
//! - **The person decides.** The level of telemetry is a setting
//!   (`telemetry.telemetryLevel`), and it is read at startup. The default is
//!   `off`: nothing is written until the person asks for it. A file that says
//!   `error` writes only the mistakes; `all` writes everything.
//! - **Nothing leaves the machine by itself.** The events are written to a
//!   file in the folder of the user. There is no network client here on
//!   purpose: sending data away is a decision of the person, not of the
//!   editor, and this module never makes that decision on its own.
//!
//! The names of the levels are the ones VS Code uses, so a person who has
//! written the setting for another editor gets the same behaviour here.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// How much is written down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    /// Nothing is written.
    #[default]
    Off,
    /// Only the mistakes are written.
    Error,
    /// Everything is written.
    All,
}

impl Level {
    /// The name of the level, as a person writes it.
    pub fn id(self) -> &'static str {
        match self {
            Level::Off => "off",
            Level::Error => "error",
            Level::All => "all",
        }
    }

    /// The name of the level in the setting.
    ///
    /// VS Code writes the crash level between `error` and `all`. It is
    /// accepted here so that the setting does not have to be rewritten when
    /// it is copied from another editor, but it means the same as `error`:
    /// only the mistakes are written.
    pub fn from_name(text: &str) -> Option<Level> {
        match text.trim().to_lowercase().as_str() {
            "off" | "none" | "false" => Some(Level::Off),
            "error" | "crash" => Some(Level::Error),
            "all" | "true" => Some(Level::All),
            _ => None,
        }
    }

    /// The name of the setting that holds this level.
    pub const SETTING: &'static str = "telemetry.telemetryLevel";

    /// Whether an event of this kind is written at this level.
    pub fn allows(self, event: Kind) -> bool {
        match self {
            Level::Off => false,
            Level::Error => event == Kind::Error,
            Level::All => true,
        }
    }
}

/// What kind of thing happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Something the person did.
    Usage,
    /// Something went wrong.
    Error,
}

impl Kind {
    /// The name of the kind, as it is written down.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Usage => "usage",
            Kind::Error => "error",
        }
    }
}

/// One thing that happened.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// The name of the thing that happened: `window.opened`.
    pub name: String,
    /// The kind of the thing that happened.
    pub kind: Kind,
    /// What else is known about it.
    pub details: Map<String, Value>,
}

impl Event {
    /// An event with nothing else known about it.
    pub fn new(name: &str, kind: Kind) -> Self {
        Event {
            name: name.to_owned(),
            kind,
            details: Map::new(),
        }
    }

    /// The event with one more thing known about it.
    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.details.insert(key.to_owned(), value.into());
        self
    }

    /// The event as it is written down.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("name".to_owned(), Value::String(self.name.clone()));
        map.insert("kind".to_owned(), Value::String(self.kind.id().to_owned()));
        if !self.details.is_empty() {
            map.insert("details".to_owned(), Value::Object(self.details.clone()));
        }
        Value::Object(map)
    }
}

/// The facts of a piece of work that went through the routing table.
///
/// [ADR-0013] §6 says what may be written down about the work of the models:
/// the kind of work, where the work went, how many tokens it was worth, how
/// long it took and whether it was called off. **Nothing else**: no prompt,
/// no code, no path of a file. The file of the events is on the machine of
/// the person, and it says how the work went and nothing about what the work
/// was about.
///
/// [ADR-0013]: ../../../docs/adr/0013-inference-backend.md
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Work {
    /// The kind of work: `completion`, `embedding` or `question`.
    pub task: &'static str,
    /// Where the work went: `local` or `remote`.
    pub placement: &'static str,
    /// How many tokens the work was worth.
    pub tokens: usize,
    /// How long the work took, in milliseconds.
    pub duration_ms: u64,
    /// Whether the work was called off before it could be used.
    pub cancelled: bool,
}

impl Work {
    /// A piece of work of a kind, that went somewhere.
    pub fn new(task: &'static str, placement: &'static str) -> Self {
        Self {
            task,
            placement,
            tokens: 0,
            duration_ms: 0,
            cancelled: false,
        }
    }

    /// Says how many tokens the work was worth.
    pub fn worth(mut self, tokens: usize) -> Self {
        self.tokens = tokens;
        self
    }

    /// Says how long the work took.
    pub fn took(mut self, duration_ms: u64) -> Self {
        self.duration_ms = duration_ms;
        self
    }

    /// Says that the work was called off.
    pub fn called_off(mut self) -> Self {
        self.cancelled = true;
        self
    }

    /// The event that says that this work happened.
    pub fn to_event(self, name: &str) -> Event {
        Event::new(name, Kind::Usage)
            .with("task", self.task)
            .with("placement", self.placement)
            .with("tokens", self.tokens)
            .with("duration_ms", self.duration_ms)
            .with("cancelled", self.cancelled)
    }
}

/// The place the events are written to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    path: PathBuf,
}

impl Destination {
    /// A place that is named.
    pub fn new(path: PathBuf) -> Self {
        Destination { path }
    }

    /// The place the events of a user live in.
    ///
    /// Windows keeps them under `%APPDATA%`; the other systems under the
    /// folder the environment names. A machine that says none of them has
    /// nowhere to write them, which is not an error: the events are then
    /// kept in the editor until it is closed.
    pub fn for_user() -> Option<Destination> {
        if let Some(base) = std::env::var_os("APPDATA") {
            return Some(Destination::new(
                PathBuf::from(base)
                    .join("CodeWeaver")
                    .join("telemetry.jsonl"),
            ));
        }
        if let Some(base) = std::env::var_os("XDG_CONFIG_HOME") {
            return Some(Destination::new(
                PathBuf::from(base)
                    .join("CodeWeaver")
                    .join("telemetry.jsonl"),
            ));
        }
        std::env::var_os("HOME").map(|home| {
            Destination::new(
                PathBuf::from(home)
                    .join(".config")
                    .join("CodeWeaver")
                    .join("telemetry.jsonl"),
            )
        })
    }
}

/// The recorder of the events.
///
/// The recorder is the thing that decides: it knows the level, and it knows
/// where the events go. A recorder that is turned off does not even keep the
/// events in memory, so a person who turns the telemetry off leaves nothing
/// behind.
#[derive(Clone, Debug, Default)]
pub struct Telemetry {
    level: Level,
    destination: Option<Destination>,
    /// The events that were written down and not yet written to the file.
    pending: Vec<Event>,
}

impl Telemetry {
    /// A recorder at the given level.
    pub fn with_level(level: Level) -> Self {
        Telemetry {
            level,
            destination: None,
            pending: Vec::new(),
        }
    }

    /// The recorder at the level the setting says.
    ///
    /// A setting that is missing, that cannot be read, or that names a level
    /// this editor does not know leaves the recorder **off**: the person did
    /// not ask for anything, so nothing is written.
    pub fn from_settings(settings: Option<&crate::user_settings::UserSettings>) -> Self {
        let level = settings
            .and_then(|settings| settings.text(Level::SETTING))
            .and_then(Level::from_name)
            .unwrap_or_default();
        Telemetry::with_level(level)
    }

    /// The level of the recorder.
    pub fn level(&self) -> Level {
        self.level
    }

    /// Whether anything is written at all.
    pub fn is_enabled(&self) -> bool {
        self.level != Level::Off
    }

    /// Sets the level of the recorder.
    pub fn set_level(&mut self, level: Level) {
        self.level = level;
        if level == Level::Off {
            // Turning the telemetry off throws away what was not written
            // yet: the person asked for nothing to be kept.
            self.pending.clear();
        }
    }

    /// Where the events are written.
    pub fn set_destination(&mut self, destination: Option<Destination>) {
        self.destination = destination;
    }

    /// Writes down that something happened.
    ///
    /// Returns whether it was written: an event that the level does not allow
    /// is dropped, and the person is not told about it every time.
    pub fn record(&mut self, event: Event) -> bool {
        if !self.level.allows(event.kind) {
            return false;
        }
        self.pending.push(event);
        true
    }

    /// Writes down that the person did something.
    pub fn record_usage(&mut self, name: &str) -> bool {
        self.record(Event::new(name, Kind::Usage))
    }

    /// Writes down that something went wrong.
    pub fn record_error(&mut self, name: &str) -> bool {
        self.record(Event::new(name, Kind::Error))
    }

    /// The events that were written down and not yet written to the file.
    pub fn pending(&self) -> &[Event] {
        &self.pending
    }

    /// Writes the events to the file and forgets them.
    ///
    /// Returns what went wrong, if anything did. A recorder that is turned
    /// off writes nothing and says nothing.
    pub fn flush(&mut self) -> Result<(), String> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let Some(destination) = self.destination.clone() else {
            // There is nowhere to write them: the events stay in the editor.
            return Ok(());
        };
        let mut text = String::new();
        for event in &self.pending {
            text.push_str(&event.to_json().to_string());
            text.push('\n');
        }
        write_appending(&destination.path, &text)?;
        self.pending.clear();
        Ok(())
    }
}

/// Appends text to a file, making the folder if it is not there.
fn write_appending(path: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;

    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)
            .map_err(|error| format!("{} 建不出来：{error}", folder.display()))?;
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("{} 打不开：{error}", path.display()))?;
    file.write_all(text.as_bytes())
        .map_err(|error| format!("{} 写不进去：{error}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_level_is_off_until_the_person_asks_for_it() {
        assert_eq!(Level::default(), Level::Off);
        let recorder = Telemetry::default();
        assert!(!recorder.is_enabled());
    }

    #[test]
    fn the_names_of_the_levels_are_the_ones_vs_code_uses() {
        assert_eq!(Level::from_name("off"), Some(Level::Off));
        assert_eq!(Level::from_name("error"), Some(Level::Error));
        assert_eq!(Level::from_name("crash"), Some(Level::Error));
        assert_eq!(Level::from_name("all"), Some(Level::All));
        assert_eq!(Level::from_name("nonsense"), None);
        assert_eq!(Level::Off.id(), "off");
        assert_eq!(Level::All.id(), "all");
    }

    #[test]
    fn an_error_level_writes_only_the_mistakes() {
        let mut recorder = Telemetry::with_level(Level::Error);
        assert!(!recorder.record_usage("window.opened"));
        assert!(recorder.record_error("save.failed"));
        assert_eq!(recorder.pending().len(), 1);
        assert_eq!(recorder.pending()[0].name, "save.failed");
    }

    #[test]
    fn an_all_level_writes_everything() {
        let mut recorder = Telemetry::with_level(Level::All);
        assert!(recorder.record_usage("window.opened"));
        assert!(recorder.record_error("save.failed"));
        assert_eq!(recorder.pending().len(), 2);
    }

    #[test]
    fn turning_the_telemetry_off_throws_away_what_was_not_written() {
        let mut recorder = Telemetry::with_level(Level::All);
        recorder.record_usage("window.opened");
        recorder.set_level(Level::Off);
        assert!(recorder.pending().is_empty());
        assert!(!recorder.record_usage("window.opened"));
    }

    #[test]
    fn a_setting_that_cannot_be_read_leaves_the_telemetry_off() {
        let settings = crate::user_settings::UserSettings::read(None);
        let recorder = Telemetry::from_settings(Some(&settings));
        assert_eq!(recorder.level(), Level::Off);
    }

    #[test]
    fn the_events_are_written_one_per_line() {
        let mut recorder = Telemetry::with_level(Level::All);
        recorder.record(Event::new("window.opened", Kind::Usage).with("file", "main.rs"));
        let text = recorder.pending()[0].to_json().to_string();
        assert!(text.contains("\"name\":\"window.opened\""), "got {text}");
        assert!(text.contains("\"file\":\"main.rs\""), "got {text}");
    }

    #[test]
    fn the_events_are_written_to_the_file_and_forgotten() {
        let folder = std::env::current_exe()
            .expect("the test binary has a place")
            .parent()
            .expect("the test binary is in a folder")
            .join("telemetry-test-write");
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("the folder is made");
        let path = folder.join("telemetry.jsonl");

        let mut recorder = Telemetry::with_level(Level::All);
        recorder.set_destination(Some(Destination::new(path.clone())));
        recorder.record_usage("window.opened");
        recorder.record_usage("command.run");
        recorder.flush().expect("the events are written");

        let text = fs::read_to_string(&path).expect("the file is read");
        let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
        assert_eq!(lines.len(), 2, "got {text}");
        assert!(lines[0].contains("window.opened"), "got {text}");

        // Writing again adds to the file rather than replacing it.
        recorder.record_usage("window.closed");
        recorder.flush().expect("the events are written");
        let text = fs::read_to_string(&path).expect("the file is read");
        assert_eq!(text.lines().filter(|line| !line.is_empty()).count(), 3);

        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_recorder_without_a_place_keeps_the_events_in_the_editor() {
        let mut recorder = Telemetry::with_level(Level::All);
        recorder.record_usage("window.opened");
        recorder.flush().expect("nothing goes wrong");
        assert_eq!(recorder.pending().len(), 1);
    }

    #[test]
    fn the_work_of_a_model_says_the_facts_and_nothing_else() {
        let work = Work::new("completion", "remote")
            .worth(12)
            .took(340)
            .called_off();
        let event = work.to_event("ai.completion");
        let details = &event.details;
        assert_eq!(details["task"], Value::from("completion"));
        assert_eq!(details["placement"], Value::from("remote"));
        assert_eq!(details["tokens"], Value::from(12));
        assert_eq!(details["duration_ms"], Value::from(340));
        assert_eq!(details["cancelled"], Value::from(true));
        // Nothing about the content: no prompt, no code, no path of a file.
        assert_eq!(details.len(), 5, "got {details:?}");
    }

    #[test]
    fn the_work_that_was_not_called_off_says_so() {
        let work = Work::new("embedding", "local").worth(3).took(9);
        let event = work.to_event("ai.embedding");
        assert_eq!(event.details["cancelled"], Value::from(false));
        assert_eq!(event.details["placement"], Value::from("local"));
    }
}
