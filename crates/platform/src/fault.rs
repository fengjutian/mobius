//! The fault that is put into the editor on purpose: the device is lost.
//!
//! The red line of the roadmap ([GPU_AI_ROADMAP](../../docs/GPU_AI_ROADMAP.md)
//! §2) is about a device that is lost **on purpose**: the editor has to make
//! another one within two seconds, and the work that was not saved may not be
//! lost with it.
//!
//! The fault is armed by the environment, and only by the environment:
//!
//! - `CODEWEAVER_FAULT_DEVICE_LOSS` names the file whose appearing sets the
//!   fault off. Until that file is there, nothing happens at all.
//! - `CODEWEAVER_FAULT_REPORT` names the file the report is written into.
//!
//! Without those two names the editor does not even know that the fault
//! exists: an editor that runs normally has none of this in its way.
//!
//! The device is **really** destroyed — not flagged as lost, not simulated —
//! so that the editor's own path is the one that is measured: the callback of
//! the device writes the reason down, the window notices, and another device
//! is made.

use std::path::{Path, PathBuf};
use std::time::Instant;

/// The environment variable that names the file that sets the fault off.
pub const TRIGGER: &str = "CODEWEAVER_FAULT_DEVICE_LOSS";

/// The environment variable that names the file the report is written into.
pub const REPORT: &str = "CODEWEAVER_FAULT_REPORT";

/// The text that is put into the document that is on screen when the fault is
/// set off.
///
/// The red line is about the work that was **not saved**: a device that is
/// lost may not take the unsaved text of the person with it. There has to be
/// unsaved text for that to be a question at all, so the fault puts some
/// there — through the editor's own way of writing text into a document.
pub const MARKER: &str = "unsaved-marker-of-the-lost-device";

/// How long the device has to come back, in milliseconds.
///
/// The red line of the roadmap: a device that is lost on purpose has to be
/// made again within two seconds.
pub const RECOVERY_LIMIT_MS: u64 = 2_000;

/// What the document on screen looked like.
///
/// The text itself is not kept: it is hashed, so that the text before the
/// device was lost and the text after it came back can be compared without
/// carrying a whole document around.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// The file the document is, when it has one.
    pub path: Option<PathBuf>,
    /// How long the text is.
    pub length: usize,
    /// The hash of the text.
    pub hash: u64,
    /// Whether the document has changes that are not on the disk yet.
    pub dirty: bool,
    /// Whether the marker is in the text.
    pub marker: bool,
}

impl Snapshot {
    /// Looks at the text of a document.
    pub fn of(text: &str, path: Option<PathBuf>, dirty: bool) -> Self {
        Self {
            path,
            length: text.len(),
            hash: hash_of(text),
            dirty,
            marker: text.contains(MARKER),
        }
    }
}

/// The hash of a text, so that two texts can be compared without keeping them.
///
/// It is the same hash the cache of a project uses: it does not have to be
/// hard to break, only to tell two texts apart.
pub fn hash_of(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// What the fault found.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// Whether the device was really lost.
    pub lost: bool,
    /// What the device said when it was lost.
    pub reason: String,
    /// Whether another device was made.
    pub recovered: bool,
    /// How long the whole thing took, in milliseconds.
    pub recovery_ms: f32,
    /// How long the device had to come back, in milliseconds.
    pub limit_ms: u64,
    /// The file the document on screen is.
    pub path: Option<PathBuf>,
    /// Whether the text of the document is the same as it was before the loss.
    pub text_kept: bool,
    /// Whether the document still has changes that are not on the disk.
    pub dirty_kept: bool,
    /// Whether the marker is still in the text.
    pub marker_kept: bool,
}

impl Report {
    /// Whether the fault held.
    ///
    /// It held when the device was really lost, another one was made within
    /// the two seconds of the red line, and the work that was not saved is
    /// still there.
    pub fn passed(&self) -> bool {
        self.lost
            && self.recovered
            && (self.recovery_ms as u64) <= self.limit_ms
            && self.text_kept
            && self.dirty_kept
    }

    /// The line the log says.
    pub fn line(&self) -> String {
        format!(
            "fault=device lost={} recovered={} recovery_ms={:.1} text_kept={} dirty={} marker={}",
            self.lost,
            self.recovered,
            self.recovery_ms,
            self.text_kept,
            self.dirty_kept,
            self.marker_kept
        )
    }

    /// The report as JSON, in the shape the check under `tools/` reads it.
    pub fn as_json(&self) -> serde_json::Value {
        serde_json::json!({
            "fault": "device-loss",
            "lost": self.lost,
            "reason": self.reason,
            "recovered": self.recovered,
            "recoveryMs": self.recovery_ms,
            "limitMs": self.limit_ms,
            "withinLimit": (self.recovery_ms as u64) <= self.limit_ms,
            "path": self.path.as_ref().map(|path| path.to_string_lossy().into_owned()),
            "textKept": self.text_kept,
            "dirtyKept": self.dirty_kept,
            "markerKept": self.marker_kept,
            "passed": self.passed(),
            "line": self.line(),
        })
    }
}

/// The fault of the device that is lost on purpose.
///
/// The fault waits for the file that sets it off, and then the device of the
/// window in front is destroyed. What happens after that is the editor's own
/// business: the fault only watches, and writes down what it saw.
#[derive(Clone, Debug, Default)]
pub struct DeviceLoss {
    /// The file whose appearing sets the fault off.
    trigger: Option<PathBuf>,
    /// The file the report is written into.
    report: Option<PathBuf>,
    /// Whether the fault has been set off already.
    fired: bool,
    /// Whether the report has been written already.
    reported: bool,
    /// When the device was destroyed.
    lost_at: Option<Instant>,
    /// What the document on screen looked like before the device was lost.
    before: Option<Snapshot>,
}

impl DeviceLoss {
    /// The fault, if the environment asks for one.
    pub fn from_env() -> Self {
        Self {
            trigger: std::env::var_os(TRIGGER).map(PathBuf::from),
            report: std::env::var_os(REPORT).map(PathBuf::from),
            ..Default::default()
        }
    }

    /// The fault, armed by hand.
    ///
    /// The environment arms the fault in the editor; a test arms it here.
    #[cfg(test)]
    pub fn armed(trigger: PathBuf, report: PathBuf) -> Self {
        Self {
            trigger: Some(trigger),
            report: Some(report),
            ..Default::default()
        }
    }

    /// Whether the fault is set off: the file that sets it off is there.
    pub fn should_fire(&self) -> bool {
        !self.fired && self.trigger.as_ref().is_some_and(|path| path.exists())
    }

    /// The fault is set off: the device is about to be destroyed.
    ///
    /// What the document on screen looked like is written down now, so that
    /// the work that was not saved can be looked for after the device comes
    /// back.
    pub fn fired(&mut self, before: Snapshot) {
        self.fired = true;
        self.lost_at = Some(Instant::now());
        self.before = Some(before);
    }

    /// The device came back: the report is written.
    ///
    /// The report is written once, and only when the fault was armed and set
    /// off: an editor that runs normally writes nothing at all.
    pub fn write_the_report(&mut self, after: Snapshot, reason: &str, recovered: bool) {
        if self.reported || !self.fired {
            return;
        }
        self.reported = true;
        let before = self.before.clone().unwrap_or_default();
        let recovery_ms = self
            .lost_at
            .map(|at| at.elapsed().as_secs_f32() * 1000.0)
            .unwrap_or(0.0);
        let report = Report {
            lost: true,
            reason: reason.to_owned(),
            recovered,
            recovery_ms,
            limit_ms: RECOVERY_LIMIT_MS,
            path: after.path.clone().or(before.path.clone()),
            text_kept: before.hash == after.hash && before.length == after.length,
            dirty_kept: before.dirty && after.dirty,
            marker_kept: after.marker,
        };
        let Some(path) = self.report.clone() else {
            tracing::error!("{}", report.line());
            return;
        };
        self.write_out(&path, &report);
    }

    /// Writes the report into the file the environment named.
    fn write_out(&self, path: &Path, report: &Report) {
        let text = report.as_json().to_string();
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        match std::fs::write(path, text) {
            Ok(()) => tracing::error!("{}", report.line()),
            Err(error) => {
                tracing::error!("the report of the fault is not written: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A folder of its own, for a test that needs one.
    fn a_folder(name: &str) -> PathBuf {
        let folder = std::env::current_exe()
            .expect("the test binary has a place")
            .parent()
            .expect("the test binary is in a folder")
            .join(format!("fault-test-{name}"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("the folder is made");
        folder
    }

    #[test]
    fn a_fault_that_is_not_armed_never_goes_off() {
        let fault = DeviceLoss {
            trigger: None,
            ..Default::default()
        };

        assert!(!fault.should_fire());
    }

    #[test]
    fn a_fault_goes_off_only_when_the_file_is_there() {
        let folder = a_folder("trigger");
        let trigger = folder.join("go");
        let fault = DeviceLoss {
            trigger: Some(trigger.clone()),
            ..Default::default()
        };

        assert!(
            !fault.should_fire(),
            "the file that sets the fault off is not there"
        );

        fs::write(&trigger, "go").expect("the file is written");
        assert!(fault.should_fire());
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_fault_goes_off_only_once() {
        let folder = a_folder("once");
        let trigger = folder.join("go");
        fs::write(&trigger, "go").expect("the file is written");
        let mut fault = DeviceLoss {
            trigger: Some(trigger),
            ..Default::default()
        };

        assert!(fault.should_fire());
        fault.fired(Snapshot::of("the text", None, true));
        assert!(
            !fault.should_fire(),
            "the fault goes off once and not again"
        );
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_work_that_was_not_saved_is_still_there_after_the_device_comes_back() {
        let folder = a_folder("kept");
        let report_file = folder.join("report.json");
        let mut fault = DeviceLoss {
            trigger: Some(folder.join("go")),
            report: Some(report_file.clone()),
            ..Default::default()
        };
        let text = format!("the text of the file\n{MARKER}");
        let before = Snapshot::of(&text, Some(PathBuf::from("C:\\work\\notes.txt")), true);

        fault.fired(before.clone());
        fault.write_the_report(before.clone(), "Destroyed: on purpose", true);

        let written = fs::read_to_string(&report_file).expect("the report is written");
        let value: serde_json::Value = serde_json::from_str(&written).expect("the report is JSON");
        assert_eq!(value["lost"], true);
        assert_eq!(value["recovered"], true);
        assert_eq!(value["textKept"], true);
        assert_eq!(value["dirtyKept"], true);
        assert_eq!(value["markerKept"], true);
        assert_eq!(value["passed"], true);
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_device_that_came_back_too_late_is_not_a_pass() {
        let report = Report {
            lost: true,
            reason: "Destroyed".to_owned(),
            recovered: true,
            recovery_ms: 2_001.0,
            limit_ms: RECOVERY_LIMIT_MS,
            path: None,
            text_kept: true,
            dirty_kept: true,
            marker_kept: true,
        };

        assert!(!report.passed(), "got {}", report.line());
    }

    #[test]
    fn work_that_was_lost_is_not_a_pass() {
        let report = Report {
            lost: true,
            reason: "Destroyed".to_owned(),
            recovered: true,
            recovery_ms: 42.0,
            limit_ms: RECOVERY_LIMIT_MS,
            path: None,
            text_kept: false,
            dirty_kept: false,
            marker_kept: false,
        };

        assert!(!report.passed(), "got {}", report.line());
    }

    #[test]
    fn a_device_that_is_not_lost_is_not_a_pass() {
        let report = Report {
            lost: false,
            reason: String::new(),
            recovered: false,
            recovery_ms: 0.0,
            limit_ms: RECOVERY_LIMIT_MS,
            path: None,
            text_kept: true,
            dirty_kept: true,
            marker_kept: true,
        };

        assert!(!report.passed(), "got {}", report.line());
    }

    #[test]
    fn two_texts_are_told_apart_by_their_hash() {
        assert_eq!(hash_of("the text"), hash_of("the text"));
        assert_ne!(hash_of("the text"), hash_of("another text"));
    }
}
