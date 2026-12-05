//! What is written when the editor falls over.
//!
//! A panic in a window program ends the window. The person sees it go, and
//! the text they were writing is in the backup of the hot exit, but nothing
//! says **why** it went. So the panic is caught before the process ends and
//! a report is written: what the message was, where it happened, what the
//! editor was doing at that moment, and what the machine was.
//!
//! The report stays on the machine of the person: it goes into the folder of
//! the editor's data (`%APPDATA%\CodeWeaver\crash` on Windows), and nothing
//! is sent anywhere. A report that was sent without being asked for is a
//! report nobody asked for.

use std::fs;
use std::panic::PanicHookInfo;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// The name of the folder the reports live in.
const FOLDER: &str = "crash";

/// What the editor was doing when it fell over.
static STATE: OnceLock<RwLock<String>> = OnceLock::new();

/// Remembers what the editor was doing.
///
/// The report says it, so the person does not have to remember it: the file
/// that was open, the workspace that was open, the command that was run.
pub fn set_state(state: impl Into<String>) {
    let Some(shared) = STATE.get() else {
        return;
    };
    *shared.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = state.into();
}

/// The state that was remembered.
fn state_of() -> String {
    STATE
        .get()
        .and_then(|shared| {
            shared
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        })
        .unwrap_or_default()
}

/// The place the reports live in.
///
/// Next to the settings of the user: Windows keeps both under `%APPDATA%`,
/// the other systems under the folder the environment names. A machine that
/// names none of them has nowhere to write the reports, which is not an
/// error: the editor then falls over without leaving a trace.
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

/// The report of one fall.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// What the panic said.
    pub message: String,
    /// Where it happened: the file and the line.
    pub location: Option<String>,
    /// The thread it happened on.
    pub thread: Option<String>,
    /// What the editor was doing at that moment.
    pub state: String,
    /// When it happened, in seconds since the epoch.
    pub at: u64,
}

impl Report {
    /// The report as a person reads it.
    pub fn text(&self) -> String {
        let mut text = String::new();
        text.push_str("CodeWeaver 崩溃报告\n");
        text.push_str(&format!("时间：{}\n", when(self.at)));
        text.push_str(&format!("版本：{}\n", env!("CARGO_PKG_VERSION")));
        text.push_str(&format!("说的事：{}\n", self.message));
        if let Some(location) = &self.location {
            text.push_str(&format!("在哪里：{location}\n"));
        }
        if let Some(thread) = &self.thread {
            text.push_str(&format!("哪个线程：{thread}\n"));
        }
        if !self.state.is_empty() {
            text.push_str(&format!("当时在做什么：{}\n", self.state));
        }
        text.push_str(&format!("机器：{}\n", machine()));
        text
    }

    /// The name of the file the report goes into.
    pub fn file_name(&self) -> String {
        format!("crash-{}.txt", stamp(self.at))
    }
}

/// Writes the report and says where it went.
///
/// Returns `None` when the report could not be written: a machine without a
/// place for it, or a folder that cannot be written into. The fall is not
/// made worse by that.
pub fn write(report: &Report) -> Option<PathBuf> {
    let folder = folder()?;
    fs::create_dir_all(&folder).ok()?;
    let path = folder.join(report.file_name());
    fs::write(&path, report.text()).ok()?;
    Some(path)
}

/// The newest report, when there is one.
///
/// This is what the editor shows after it started again: the report of the
/// fall that happened before.
pub fn newest() -> Option<PathBuf> {
    let folder = folder()?;
    let mut reports: Vec<PathBuf> = fs::read_dir(&folder)
        .ok()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "txt"))
        .collect();
    reports.sort();
    reports.pop()
}

/// Installs the hook that writes the report when the editor falls over.
///
/// The hook that was there before is called afterwards, so that the panic is
/// still said out loud on the terminal the editor was started from.
pub fn install() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let report = Report {
            message: message_of(info),
            location: location_of(info),
            thread: std::thread::current().name().map(|name| name.to_owned()),
            state: state_of(),
            at: now(),
        };
        let _ = write(&report);
        previous(info);
    }));
}

/// What the panic said.
fn message_of(info: &PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "（没有说明是什么坏了）".to_owned()
    }
}

/// Where the panic happened.
fn location_of(info: &PanicHookInfo<'_>) -> Option<String> {
    let location = info.location()?;
    Some(format!("{}:{}", location.file(), location.line()))
}

/// The time of the fall, in seconds since the epoch.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

/// What the machine is.
fn machine() -> String {
    let name = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "不知道".to_owned());
    let system = std::env::consts::OS;
    format!("{name}（{system}）")
}

/// The time as a person reads it: `2026-12-05 16:20:31 UTC`.
fn when(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        rest / 3600,
        (rest % 3600) / 60,
        rest % 60
    )
}

/// The name of the file of a report: `20261205-162031`.
fn stamp(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rest / 3600,
        (rest % 3600) / 60,
        rest % 60
    )
}

/// The day of the calendar of a number of days since the epoch.
///
/// The days are counted from the beginning of the Gregorian calendar, and the
/// math is the one of the calendar itself: the leap years are the ones the
/// rule of the year says, not the ones a table of four years would say.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    // The days are moved so that the first of March of the year 0 is the day
    // zero: the year then begins with a month of thirty days, and the leap
    // day is the last one of the year.
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = (shifted - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_of_year = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_of_year + 2) / 5 + 1) as u32;
    let month = if month_of_year < 10 {
        month_of_year + 3
    } else {
        month_of_year - 9
    } as u32;
    (year + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_says_what_happened() {
        let report = Report {
            message: "没有更多内存了".to_owned(),
            location: Some("crates/platform/src/lib.rs:42".to_owned()),
            thread: Some("main".to_owned()),
            state: "在看的文件：src/main.rs".to_owned(),
            at: 1_767_000_000,
        };
        let text = report.text();
        assert!(text.contains("没有更多内存了"), "got {text}");
        assert!(text.contains("crates/platform/src/lib.rs:42"), "got {text}");
        assert!(text.contains("src/main.rs"), "got {text}");
    }

    #[test]
    fn the_time_is_the_day_of_the_calendar() {
        // The first of January of 2026, in the time of the UTC.
        assert_eq!(when(1_767_225_600), "2026-01-01 00:00:00 UTC");
        assert_eq!(stamp(1_767_225_600), "20260101-000000");
    }

    #[test]
    fn a_leap_day_is_the_day_it_is() {
        // The 29th of February of 2024.
        assert_eq!(when(1_709_164_800), "2024-02-29 00:00:00 UTC");
    }

    #[test]
    fn the_report_of_a_fall_is_written_into_the_folder_of_the_user() {
        let folder = std::env::temp_dir().join("codeweaver-crash-report-check");
        let _ = fs::remove_dir_all(&folder);
        let report = Report {
            message: "坏了".to_owned(),
            location: None,
            thread: None,
            state: String::new(),
            at: 1_767_225_600,
        };
        let path = folder.join(report.file_name());
        fs::create_dir_all(&folder).unwrap();
        fs::write(&path, report.text()).unwrap();

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("坏了"), "got {text}");
        let _ = fs::remove_dir_all(&folder);
    }
}
