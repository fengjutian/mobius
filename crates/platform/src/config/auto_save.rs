//! When the editor writes a file back to disk by itself.
//!
//! Three moments, named the way VS Code names them:
//!
//! - `afterDelay`: the file is written back after a pause in typing;
//! - `onFocusChange`: it is written back when the keyboard leaves the
//!   editor;
//! - `onWindowChange`: it is written back when the window loses the focus.
//!
//! An automatic save is an ordinary save: it goes through the same path a
//! save by hand goes through. A file that changed on disk behind the
//! editor's back is therefore not overwritten — the editor asks the person
//! about it, the same way it does when they press Ctrl+S.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use mobius_text::BufferVersion;
use mobius_workbench::TabId;

/// The name of the setting that says when the editor saves by itself.
pub const MODE: &str = "files.autoSave";
/// The name of the setting that says how long the editor waits before it
/// saves by itself, in milliseconds.
pub const DELAY: &str = "files.autoSaveDelay";

/// How long the editor waits before it saves by itself, when nothing says
/// otherwise.
pub const DEFAULT_DELAY: u64 = 1000;

/// When the editor saves by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Never.
    #[default]
    Off,
    /// After a pause in typing.
    AfterDelay,
    /// When the keyboard leaves the editor.
    OnFocusChange,
    /// When the window loses the focus.
    OnWindowChange,
}

impl Mode {
    /// Every mode, in the order the settings page shows them.
    pub fn all() -> [Mode; 4] {
        [
            Mode::Off,
            Mode::AfterDelay,
            Mode::OnFocusChange,
            Mode::OnWindowChange,
        ]
    }

    /// Reads the name the settings file uses.
    ///
    /// A name that is not one of ours means "off": a thing that is not
    /// understood is not done, and not doing it is the safe half of that.
    pub fn parse(text: Option<&str>) -> Mode {
        match text {
            Some("afterDelay") => Mode::AfterDelay,
            Some("onFocusChange") => Mode::OnFocusChange,
            Some("onWindowChange") => Mode::OnWindowChange,
            _ => Mode::Off,
        }
    }

    /// The name this mode has in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::AfterDelay => "afterDelay",
            Mode::OnFocusChange => "onFocusChange",
            Mode::OnWindowChange => "onWindowChange",
        }
    }

    /// The name the settings page shows.
    pub fn title(self) -> &'static str {
        match self {
            Mode::Off => "关闭",
            Mode::AfterDelay => "停手一会儿之后",
            Mode::OnFocusChange => "键盘离开编辑器时",
            Mode::OnWindowChange => "窗口失去焦点时",
        }
    }
}

/// Remembers when each file was last changed.
///
/// The delay is counted from the last change of **that** file: two files
/// changed at different moments wait for different lengths of time.
#[derive(Clone, Debug, Default)]
pub struct Timer {
    stamps: HashMap<TabId, Stamp>,
}

/// What the timer knows about one file.
#[derive(Clone, Copy, Debug)]
struct Stamp {
    /// The version of the text when it was last seen.
    version: BufferVersion,
    /// When it was last seen.
    at: Instant,
}

impl Timer {
    /// Remembers the state of a file.
    ///
    /// A version that is not the one that was remembered is a change: the
    /// clock starts again from now.
    pub fn note(&mut self, tab: TabId, version: BufferVersion, now: Instant) {
        match self.stamps.get_mut(&tab) {
            Some(stamp) if stamp.version != version => {
                stamp.version = version;
                stamp.at = now;
            }
            Some(_) => {}
            None => {
                self.stamps.insert(tab, Stamp { version, at: now });
            }
        }
    }

    /// Whether the file has been quiet for long enough to be saved.
    ///
    /// A file that is being changed all the time is not quiet: it is saved
    /// when the hands stop moving, not while they move.
    pub fn quiet_for(
        &self,
        tab: TabId,
        version: BufferVersion,
        now: Instant,
        delay: Duration,
    ) -> bool {
        match self.stamps.get(&tab) {
            Some(stamp) if stamp.version == version => now.duration_since(stamp.at) >= delay,
            _ => false,
        }
    }

    /// A file that is not open any more is not watched any more.
    pub fn forget(&mut self, tab: TabId) {
        self.stamps.remove(&tab);
    }

    /// Starts the clock of a file again.
    ///
    /// A file that could not be written is not written again and again: it
    /// is tried once per delay, and the clock starts again after every try.
    pub fn restart(&mut self, tab: TabId, version: BufferVersion, now: Instant) {
        if let Some(stamp) = self.stamps.get_mut(&tab) {
            stamp.version = version;
            stamp.at = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mobius_workbench::TabBar;

    /// A tab of its own, for a test that needs one.
    ///
    /// The ids are made by the strip of the tabs, and a strip that is made
    /// for a test is the only way to get one that is not a real tab.
    fn a_tab() -> TabId {
        let mut tabs = TabBar::new();
        tabs.open_scratch("file.txt")
    }

    #[test]
    fn the_name_in_the_settings_file_is_read_back() {
        assert_eq!(Mode::parse(Some("afterDelay")), Mode::AfterDelay);
        assert_eq!(Mode::parse(Some("onFocusChange")), Mode::OnFocusChange);
        assert_eq!(Mode::parse(Some("onWindowChange")), Mode::OnWindowChange);
        assert_eq!(Mode::parse(Some("off")), Mode::Off);
    }

    #[test]
    fn a_name_that_is_not_known_means_off() {
        // A setting of another editor, or one from a future version of this
        // editor, must not make the editor write files behind the back of
        // the person.
        assert_eq!(Mode::parse(Some("onTypeChange")), Mode::Off);
        assert_eq!(Mode::parse(None), Mode::Off);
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

    #[test]
    fn a_file_that_has_not_been_seen_is_not_quiet() {
        let tab = a_tab();
        let timer = Timer::default();
        let now = Instant::now();
        assert!(
            !timer.quiet_for(tab, 1, now, Duration::from_millis(0)),
            "a file the timer knows nothing about is not ready to be saved"
        );
    }

    #[test]
    fn a_file_is_saved_after_the_delay_and_not_before() {
        let tab = a_tab();
        let mut timer = Timer::default();
        let start = Instant::now();
        timer.note(tab, 1, start);

        assert!(
            !timer.quiet_for(tab, 1, start, Duration::from_millis(1000)),
            "a file that was just changed is not saved right away"
        );
        assert!(
            timer.quiet_for(
                tab,
                1,
                start + Duration::from_millis(1000),
                Duration::from_millis(1000)
            ),
            "a file that was left alone for the delay is saved"
        );
    }

    #[test]
    fn a_change_starts_the_clock_again() {
        let tab = a_tab();
        let mut timer = Timer::default();
        let start = Instant::now();
        timer.note(tab, 1, start);

        let later = start + Duration::from_millis(900);
        timer.note(tab, 2, later);

        assert!(
            !timer.quiet_for(
                tab,
                2,
                later + Duration::from_millis(900),
                Duration::from_millis(1000)
            ),
            "the file was changed again, so the wait starts again"
        );
        assert!(
            timer.quiet_for(
                tab,
                2,
                later + Duration::from_millis(1000),
                Duration::from_millis(1000)
            ),
            "the file was left alone after the last change"
        );
    }

    #[test]
    fn a_file_that_is_forgotten_is_not_watched_any_more() {
        let tab = a_tab();
        let mut timer = Timer::default();
        let now = Instant::now();
        timer.note(tab, 1, now);
        timer.forget(tab);

        assert!(
            !timer.quiet_for(
                tab,
                1,
                now + Duration::from_millis(10_000),
                Duration::from_millis(0)
            ),
            "a closed tab is not saved"
        );
    }

    #[test]
    fn a_try_that_failed_waits_for_the_delay_again() {
        let tab = a_tab();
        let mut timer = Timer::default();
        let start = Instant::now();
        timer.note(tab, 1, start);

        // The file was written, and the write did not work.
        timer.restart(tab, 1, start + Duration::from_millis(1000));

        assert!(
            !timer.quiet_for(
                tab,
                1,
                start + Duration::from_millis(1000),
                Duration::from_millis(1000)
            ),
            "the file is not tried again right away"
        );
        assert!(
            timer.quiet_for(
                tab,
                1,
                start + Duration::from_millis(2000),
                Duration::from_millis(1000)
            ),
            "the file is tried again after the delay"
        );
    }
}
