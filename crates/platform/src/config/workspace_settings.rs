//! The settings of a workspace, and the settings of the user.
//!
//! There are two layers of settings:
//!
//! - the file of the user (`%APPDATA%\CodeWeaver\settings.json`), which says
//!   how the editor looks for everybody, on every project;
//! - the `settings` of the workspace file, which says how the editor looks
//!   for the one project that file is about.
//!
//! The **workspace wins**. A person who writes a setting down in a workspace
//! file writes it down for that one project, and not for every project they
//! open afterwards. That is the way VS Code has it, and it is the reason a
//! project can be handed to somebody else with a size that suits them.
//!
//! The two layers do not use the same names, and they do not use the same
//! unit: the workspace file is the shape VS Code writes, where the size of
//! the text is `editor.fontSize` in **pixels**; the file of the user is the
//! shape this editor writes, where it is `fontSize` in **percent**. They say
//! the same thing — 16 pixels is the usual size, which is 100 percent — and the
//! change between the two is made here, in one place.
//!
//! The values of a workspace file are all **strings**: the file turns every
//! value into a string when it reads it, so a switch is the text `true` or
//! `false` and a number is the text of the number. A value that cannot be
//! read as what it says it is — `true` spelled `yes`, a size spelled `big` —
//! is **named** and the setting of the user is used instead. A broken setting
//! must not take the editor down with it, and it must not be swallowed
//! either: the person has to know that what they wrote down is not in force.

use std::collections::BTreeMap;

use crate::zoom::{Zoom, DEFAULT_FONT_SIZE};

/// The name of the setting that says how big the text is.
pub const FONT_SIZE: &str = "editor.fontSize";

/// The name of the setting that says whether the file is formatted when it is
/// saved.
pub const FORMAT_ON_SAVE: &str = "editor.formatOnSave";

/// The name of the setting that says whether the line is formatted while it
/// is typed.
pub const FORMAT_ON_TYPE: &str = "editor.formatOnType";

/// The name of the setting that says whether the spaces at the end of a line
/// are taken away when a file is saved.
pub const TRIM_TRAILING_WHITESPACE: &str = "files.trimTrailingWhitespace";

/// The name of the setting that says when the editor saves a file by itself.
pub const AUTO_SAVE: &str = "files.autoSave";

/// The name of the setting that says how long the editor waits before it
/// saves a file by itself, in milliseconds.
pub const AUTO_SAVE_DELAY: &str = "files.autoSaveDelay";

/// The name of the setting that says which theme the editor is drawn with.
pub const COLOR_THEME: &str = "workbench.colorTheme";

/// The name of the setting that says how many columns one step of the
/// indentation takes.
pub const TAB_SIZE: &str = "editor.tabSize";

/// The name of the setting that says whether the indentation is written with
/// spaces.
pub const INSERT_SPACES: &str = "editor.insertSpaces";

/// The name of the setting that says whether the indentation is read from the
/// file itself.
pub const DETECT_INDENTATION: &str = "editor.detectIndentation";

/// Every setting the editor understands in a workspace file.
///
/// A setting that is not in this list is not wrong: it may be a setting of
/// another editor. It is named all the same, so that the person knows it has
/// no effect here.
const KNOWN: &[&str] = &[
    FONT_SIZE,
    FORMAT_ON_SAVE,
    FORMAT_ON_TYPE,
    TRIM_TRAILING_WHITESPACE,
    AUTO_SAVE,
    AUTO_SAVE_DELAY,
    COLOR_THEME,
    TAB_SIZE,
    INSERT_SPACES,
    DETECT_INDENTATION,
];

/// The settings of one layer.
///
/// The values are the way the file writes them: the workspace file turns
/// every value into a string when it reads the file, and a number is read
/// back from that string here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    values: BTreeMap<String, String>,
}

impl Settings {
    /// The settings of this layer.
    pub fn new(values: BTreeMap<String, String>) -> Self {
        Settings { values }
    }

    /// The value of one setting, the way the file writes it.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// Whether one setting is on, when the layer says something about it.
    ///
    /// `Ok(None)` means the layer says nothing about it.
    /// `Err` means it does say something, and what it says cannot be used:
    /// the reason is in the error, because a setting that is broken must be
    /// named and not swallowed.
    pub fn flag(&self, key: &str) -> Result<Option<bool>, String> {
        let Some(value) = self.get(key) else {
            return Ok(None);
        };
        match value.trim() {
            "true" => Ok(Some(true)),
            "false" => Ok(Some(false)),
            other => Err(format!("{key}（{other}）不是 true 也不是 false，没有用上")),
        }
    }

    /// The number one setting says, when the layer says something about it.
    pub fn number(&self, key: &str) -> Result<Option<f64>, String> {
        let Some(value) = self.get(key) else {
            return Ok(None);
        };
        match value.trim().parse::<f64>() {
            Ok(number) => Ok(Some(number)),
            Err(_) => Err(format!("{key}（{value}）不是一个数字，没有用上")),
        }
    }

    /// The text one setting says, when the layer says something about it.
    ///
    /// A setting that is there but empty says nothing: an empty theme is not
    /// a theme, and an empty mode is not a mode.
    pub fn text(&self, key: &str) -> Option<&str> {
        self.get(key)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    }

    /// The size of the text this layer asks for.
    ///
    /// `Ok(None)` means the layer does not say anything about the size.
    /// `Err` means it does say something, and what it says cannot be used:
    /// the reason is in the error, because a setting that is broken must be
    /// named and not swallowed.
    ///
    /// The size in the workspace file is in pixels; the usual size is 16
    /// pixels, which is 100 percent.
    pub fn font_size(&self) -> Result<Option<Zoom>, String> {
        let Some(value) = self.get(FONT_SIZE) else {
            return Ok(None);
        };
        match value.trim().parse::<f32>() {
            Ok(pixels) => Ok(Some(Zoom::of(pixels / DEFAULT_FONT_SIZE * 100.0))),
            Err(_) => Err(format!("{FONT_SIZE}（{value}）不是一个数字，没有用上")),
        }
    }

    /// The settings of this layer that the editor does not know.
    ///
    /// A setting that is not known is not wrong: it may be a setting of
    /// another editor. It is named all the same, so that the person knows it
    /// has no effect here.
    pub fn unknown(&self) -> Vec<&str> {
        self.values
            .keys()
            .map(String::as_str)
            .filter(|key| !KNOWN.contains(key))
            .collect()
    }
}

/// The settings that are in force.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resolved {
    /// The size of the text that is in force.
    pub zoom: Zoom,
    /// Whether the size comes from the workspace rather than from the user.
    pub from_the_workspace: bool,
    /// What could not be used, one line per mistake.
    pub errors: Vec<String>,
    /// The settings of the workspace that the editor does not know.
    pub unknown: Vec<String>,
    /// Whether the workspace says the file is formatted when it is saved.
    pub format_on_save: Option<bool>,
    /// Whether the workspace says the line is formatted while it is typed.
    pub format_on_type: Option<bool>,
    /// Whether the workspace says the spaces at the end of a line are taken
    /// away when a file is saved.
    pub trim_trailing_whitespace: Option<bool>,
    /// When the workspace says the editor saves a file by itself.
    pub auto_save: Option<String>,
    /// How long the workspace says the editor waits before it saves a file by
    /// itself, in milliseconds.
    pub auto_save_delay: Option<u64>,
    /// Which theme the workspace says the editor is drawn with.
    pub color_theme: Option<String>,
    /// How many columns one step of the indentation takes, if the workspace
    /// says so.
    pub tab_size: Option<u32>,
    /// Whether the indentation is written with spaces, if the workspace says
    /// so.
    pub insert_spaces: Option<bool>,
    /// Whether the indentation is read from the file itself, if the workspace
    /// says so.
    pub detect_indentation: Option<bool>,
}

impl Resolved {
    /// The settings the workspace has fixed.
    ///
    /// These are the settings the person cannot change here: the workspace
    /// wins over them, and saying so is better than letting the person
    /// change something that does not happen.
    pub fn fixed(&self) -> Vec<&'static str> {
        let mut fixed = Vec::new();
        if self.from_the_workspace {
            fixed.push(FONT_SIZE);
        }
        if self.format_on_save.is_some() {
            fixed.push(FORMAT_ON_SAVE);
        }
        if self.format_on_type.is_some() {
            fixed.push(FORMAT_ON_TYPE);
        }
        if self.trim_trailing_whitespace.is_some() {
            fixed.push(TRIM_TRAILING_WHITESPACE);
        }
        if self.auto_save.is_some() {
            fixed.push(AUTO_SAVE);
        }
        if self.auto_save_delay.is_some() {
            fixed.push(AUTO_SAVE_DELAY);
        }
        if self.color_theme.is_some() {
            fixed.push(COLOR_THEME);
        }
        if self.tab_size.is_some() {
            fixed.push(TAB_SIZE);
        }
        if self.insert_spaces.is_some() {
            fixed.push(INSERT_SPACES);
        }
        if self.detect_indentation.is_some() {
            fixed.push(DETECT_INDENTATION);
        }
        fixed
    }
}

/// Works out the settings that are in force.
///
/// The workspace wins over the user. A value that cannot be used is **named**
/// and the setting of the user is used instead: a broken setting must not
/// take the editor down with it.
///
/// A setting the workspace does not say is `None` here: the editor keeps the
/// setting of the person, and only the workspace that says something changes
/// what is in force.
pub fn resolve(user: Zoom, workspace: Option<&Settings>) -> Resolved {
    let mut resolved = Resolved {
        zoom: user,
        ..Resolved::default()
    };
    let Some(workspace) = workspace else {
        return resolved;
    };
    resolved.unknown = workspace
        .unknown()
        .iter()
        .map(|key| (*key).to_owned())
        .collect();
    match workspace.font_size() {
        Ok(None) => {}
        Ok(Some(size)) => {
            resolved.zoom = size;
            resolved.from_the_workspace = true;
        }
        Err(error) => resolved.errors.push(error),
    }
    resolved.format_on_save = flag_of(workspace, FORMAT_ON_SAVE, &mut resolved.errors);
    resolved.format_on_type = flag_of(workspace, FORMAT_ON_TYPE, &mut resolved.errors);
    resolved.trim_trailing_whitespace = flag_of(
        workspace,
        TRIM_TRAILING_WHITESPACE,
        &mut resolved.errors,
    );
    resolved.auto_save = workspace.text(AUTO_SAVE).map(str::to_owned);
    match workspace.number(AUTO_SAVE_DELAY) {
        Ok(Some(delay)) if delay >= 0.0 => resolved.auto_save_delay = Some(delay as u64),
        Ok(Some(delay)) => resolved.errors.push(format!(
            "{AUTO_SAVE_DELAY}（{delay}）不是一个可以等待的时间，没有用上"
        )),
        Ok(None) => {}
        Err(error) => resolved.errors.push(error),
    }
    resolved.color_theme = workspace.text(COLOR_THEME).map(str::to_owned);
    match workspace.number(TAB_SIZE) {
        Ok(Some(size)) if size >= 1.0 => resolved.tab_size = Some(size as u32),
        Ok(Some(size)) => resolved.errors.push(format!(
            "{TAB_SIZE}（{size}）不是一个可以用的步长，没有用上"
        )),
        Ok(None) => {}
        Err(error) => resolved.errors.push(error),
    }
    resolved.insert_spaces = flag_of(workspace, INSERT_SPACES, &mut resolved.errors);
    resolved.detect_indentation = flag_of(
        workspace,
        DETECT_INDENTATION,
        &mut resolved.errors,
    );
    resolved
}

/// Reads one switch of the workspace, and names the ones that are broken.
fn flag_of(workspace: &Settings, key: &str, errors: &mut Vec<String>) -> Option<bool> {
    match workspace.flag(key) {
        Ok(value) => value,
        Err(error) => {
            errors.push(error);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(pairs: &[(&str, &str)]) -> Settings {
        let mut values = BTreeMap::new();
        for (key, value) in pairs {
            values.insert((*key).to_owned(), (*value).to_owned());
        }
        Settings::new(values)
    }

    #[test]
    fn a_layer_without_a_size_leaves_the_size_alone() {
        let layer = settings(&[("editor.tabSize", "4")]);
        assert_eq!(layer.font_size().expect("the size is read"), None);
    }

    #[test]
    fn the_size_of_the_workspace_is_read_in_pixels() {
        // Workspace settings are pixels; the editor's usual size is 14px.
        let layer = settings(&[(FONT_SIZE, "16")]);
        let size = layer
            .font_size()
            .expect("the size is read")
            .expect("the layer says what the size is");
        assert_eq!(size.percent, 16.0 / 14.0 * 100.0);
        let layer = settings(&[(FONT_SIZE, "20")]);
        let size = layer
            .font_size()
            .expect("the size is read")
            .expect("the layer says what the size is");
        assert_eq!(size.percent, 20.0 / 14.0 * 100.0);
    }

    #[test]
    fn a_size_that_is_not_a_number_is_named() {
        let layer = settings(&[(FONT_SIZE, "big")]);
        let said = layer.font_size().expect_err("the size is not a number");
        assert!(said.contains("editor.fontSize"), "got {said}");
        assert!(said.contains("big"), "got {said}");
    }

    #[test]
    fn the_settings_the_editor_does_not_know_are_named() {
        let layer = settings(&[(FONT_SIZE, "16"), ("editor.wordWrap", "on")]);
        let unknown = layer.unknown();
        assert_eq!(unknown, vec!["editor.wordWrap"]);
    }

    #[test]
    fn the_settings_the_editor_knows_are_not_named_as_unknown() {
        let layer = settings(&[
            (FONT_SIZE, "16"),
            (FORMAT_ON_SAVE, "true"),
            (FORMAT_ON_TYPE, "false"),
            (TRIM_TRAILING_WHITESPACE, "true"),
            (AUTO_SAVE, "afterDelay"),
            (AUTO_SAVE_DELAY, "500"),
            (COLOR_THEME, "Dark 2026"),
            (TAB_SIZE, "4"),
            (INSERT_SPACES, "true"),
            (DETECT_INDENTATION, "true"),
        ]);
        assert!(
            layer.unknown().is_empty(),
            "every one of them is known: {:?}",
            layer.unknown()
        );
    }

    #[test]
    fn a_switch_of_the_workspace_is_read() {
        let layer = settings(&[(FORMAT_ON_SAVE, "true"), (FORMAT_ON_TYPE, "false")]);
        assert_eq!(
            layer.flag(FORMAT_ON_SAVE).expect("the switch is read"),
            Some(true)
        );
        assert_eq!(
            layer.flag(FORMAT_ON_TYPE).expect("the switch is read"),
            Some(false)
        );
    }

    #[test]
    fn a_switch_that_is_not_a_switch_is_named() {
        let layer = settings(&[(FORMAT_ON_SAVE, "yes")]);
        let said = layer.flag(FORMAT_ON_SAVE).expect_err("it is not a switch");
        assert!(said.contains("editor.formatOnSave"), "got {said}");
        assert!(said.contains("yes"), "got {said}");
    }

    #[test]
    fn a_layer_that_says_nothing_about_a_switch_leaves_it_alone() {
        let layer = settings(&[(FONT_SIZE, "16")]);
        assert_eq!(layer.flag(FORMAT_ON_SAVE).expect("the switch is read"), None);
    }

    #[test]
    fn without_a_workspace_the_size_of_the_user_is_in_force() {
        let user = Zoom::of(120.0);
        let resolved = resolve(user, None);
        assert_eq!(resolved.zoom.percent, 120.0);
        assert!(!resolved.from_the_workspace, "the user says what the size is");
        assert!(resolved.errors.is_empty());
        assert!(resolved.unknown.is_empty());
        assert!(
            resolved.format_on_save.is_none(),
            "the workspace says nothing, so the setting of the user is in force"
        );
    }

    #[test]
    fn the_workspace_wins_over_the_user() {
        let user = Zoom::of(120.0);
        let workspace = settings(&[(FONT_SIZE, "20")]);
        let resolved = resolve(user, Some(&workspace));
        assert_eq!(resolved.zoom.percent, 20.0 / 14.0 * 100.0, "the workspace says what the size is");
        assert!(resolved.from_the_workspace);
        assert!(resolved.errors.is_empty());
    }

    #[test]
    fn a_workspace_that_says_nothing_about_the_size_leaves_the_users_size() {
        let user = Zoom::of(120.0);
        let workspace = settings(&[("editor.wordWrap", "on")]);
        let resolved = resolve(user, Some(&workspace));
        assert_eq!(resolved.zoom.percent, 120.0);
        assert!(!resolved.from_the_workspace);
        assert_eq!(resolved.unknown, vec!["editor.wordWrap".to_owned()]);
    }

    #[test]
    fn a_broken_size_of_the_workspace_falls_back_to_the_size_of_the_user() {
        let user = Zoom::of(120.0);
        let workspace = settings(&[(FONT_SIZE, "big")]);
        let resolved = resolve(user, Some(&workspace));
        assert_eq!(resolved.zoom.percent, 120.0, "the size of the user is in force");
        assert!(!resolved.from_the_workspace);
        assert_eq!(resolved.errors.len(), 1);
        assert!(resolved.errors[0].contains("editor.fontSize"), "got {:?}", resolved.errors);
    }

    #[test]
    fn the_settings_the_workspace_says_are_the_ones_that_are_in_force() {
        let workspace = settings(&[
            (FORMAT_ON_SAVE, "true"),
            (FORMAT_ON_TYPE, "false"),
            (TRIM_TRAILING_WHITESPACE, "true"),
            (AUTO_SAVE, "afterDelay"),
            (AUTO_SAVE_DELAY, "500"),
            (COLOR_THEME, "Dark 2026"),
        ]);

        let resolved = resolve(Zoom::of(120.0), Some(&workspace));

        assert_eq!(resolved.format_on_save, Some(true));
        assert_eq!(resolved.format_on_type, Some(false));
        assert_eq!(resolved.trim_trailing_whitespace, Some(true));
        assert_eq!(resolved.auto_save, Some("afterDelay".to_owned()));
        assert_eq!(resolved.auto_save_delay, Some(500));
        assert_eq!(resolved.color_theme, Some("Dark 2026".to_owned()));
        assert!(resolved.errors.is_empty(), "got {:?}", resolved.errors);
    }

    #[test]
    fn a_broken_switch_of_the_workspace_is_named_and_the_users_one_is_used() {
        let workspace = settings(&[(FORMAT_ON_SAVE, "maybe")]);

        let resolved = resolve(Zoom::of(120.0), Some(&workspace));

        assert_eq!(resolved.format_on_save, None, "the setting of the user is in force");
        assert_eq!(resolved.errors.len(), 1);
        assert!(
            resolved.errors[0].contains("editor.formatOnSave"),
            "got {:?}",
            resolved.errors
        );
    }

    #[test]
    fn a_delay_that_cannot_be_waited_for_is_named() {
        let workspace = settings(&[(AUTO_SAVE_DELAY, "-1")]);

        let resolved = resolve(Zoom::of(120.0), Some(&workspace));

        assert_eq!(resolved.auto_save_delay, None);
        assert_eq!(resolved.errors.len(), 1);
        assert!(
            resolved.errors[0].contains("files.autoSaveDelay"),
            "got {:?}",
            resolved.errors
        );
    }
}
