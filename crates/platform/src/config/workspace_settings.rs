//! The settings of a workspace, and the settings of the user.
//!
//! There are three layers of settings:
//!
//! - the file of the user (`%APPDATA%\CodeWeaver\settings.json`), which says
//!   how the editor looks for everybody, on every project;
//! - the file of the folder (`.vscode/settings.json`), which says how the
//!   editor looks for the one folder it is in;
//! - the `settings` of the workspace file, which says how the editor looks
//!   for the one project that file is about.
//!
//! The **workspace wins**, and the folder wins over the user. That is the
//! order VS Code has, and it is the reason a project can be handed to
//! somebody else with a size that suits them.
//!
//! The file of the workspace and the file of the folder are the shape VS
//! Code writes: the size of the text is `editor.fontSize` in **pixels**, and
//! 16 pixels is the usual size, which is 100 percent of it. The change
//! between the pixels and the percent is made here, in one place.
//!
//! The values of a workspace file are all **strings**: the file turns every
//! value into a string when it reads it, so a switch is the text `true` or
//! `false` and a number is the text of the number. A value that cannot be
//! read as what it says it is — `true` spelled `yes`, a size spelled `big` —
//! is **named** and the setting of the user is used instead. A broken setting
//! must not take the editor down with it, and it must not be swallowed
//! either: the person has to know that what they wrote down is not in force.
//!
//! The file of a folder is the shape VS Code writes too, but there the values
//! keep their kinds: a number is a number and a switch is a switch. They are
//! read as texts here, so that the rest of this module does not have to care.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::zoom::{DEFAULT_FONT_SIZE, Zoom};
use mobius_workspace::{Encoding, Eol};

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

/// The name of the setting that says which line ending a file is written
/// with.
pub const EOL: &str = "files.eol";

/// The name of the setting that says which encoding a file is written in.
///
/// It is the name VS Code uses, so a `settings.json` written for that editor
/// works here too. The value is the name of the encoding — `gbk`,
/// `shiftjis` — or `auto`, which means that the editor works it out from
/// the file itself.
pub const ENCODING: &str = "files.encoding";

/// The name of the setting that says whether a line break is put at the end
/// of the file when it is saved.
pub const INSERT_FINAL_NEWLINE: &str = "files.insertFinalNewline";

/// The name of the setting that says whether the empty lines at the end of the
/// file are taken away when it is saved.
pub const TRIM_FINAL_NEWLINES: &str = "files.trimFinalNewlines";

/// The name of the folder the settings of a folder live in.
///
/// This is the way VS Code keeps them: a folder has settings of its own in
/// the `.vscode` folder of that folder.
pub const FOLDER_DIR: &str = ".vscode";

/// The name of the file the settings of a folder live in.
pub const FOLDER_FILE: &str = "settings.json";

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
    EOL,
    ENCODING,
    INSERT_FINAL_NEWLINE,
    TRIM_FINAL_NEWLINES,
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
        self.get(key).map(str::trim).filter(|text| !text.is_empty())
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

    /// The line ending this layer asks for, when it says something about it.
    ///
    /// A value that is not one of the three names is **named**: a file that
    /// is written with the wrong ending because a setting was misspelled is
    /// worse than a setting that does nothing.
    pub fn eol(&self) -> Result<Option<Eol>, String> {
        let Some(value) = self.get(EOL) else {
            return Ok(None);
        };
        match Eol::parse(value) {
            Some(eol) => Ok(Some(eol)),
            None => Err(format!(
                "{EOL}（{value}）不是 auto、\\n 或 \\r\\n，没有用上"
            )),
        }
    }

    /// The encoding this layer asks for, when it says something about it.
    ///
    /// `auto` is not an encoding but the absence of one: it means that the
    /// editor works out from the file itself what it is written in, which is
    /// what almost every file needs.
    ///
    /// A name that is not one the editor knows is **named**: a file that is
    /// read with the wrong encoding is a file that cannot be read, and a
    /// misspelled setting must not do that quietly.
    pub fn encoding(&self) -> Result<Option<Encoding>, String> {
        let Some(value) = self.get(ENCODING) else {
            return Ok(None);
        };
        if value.trim().eq_ignore_ascii_case("auto") {
            return Ok(None);
        }
        match Encoding::of_label(value) {
            Some(encoding) => Ok(Some(encoding)),
            None => Err(format!(
                "{ENCODING}（{value}）不是这个编辑器认识的编码，没有用上"
            )),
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

/// The file the settings of a folder live in.
///
/// This is the way VS Code writes it: the settings of a folder are in the
/// `.vscode` folder of that folder, in a file called `settings.json`.
pub fn folder_file(root: &Path) -> PathBuf {
    root.join(FOLDER_DIR).join(FOLDER_FILE)
}

/// Reads the settings of a folder, and what could not be read.
///
/// A folder that has no file of settings is not a mistake: the folder says
/// nothing about the settings, and the layers above it are in force.
///
/// The values of the file keep their kinds when they are read: a number is a
/// number and a switch is a switch. They are read as texts here, so that the
/// rest of this module does not have to care.
pub fn read_the_folder(root: &Path) -> (Option<Settings>, Vec<String>) {
    let path = folder_file(root);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        // A folder without a file of settings says nothing: that is not a
        // mistake, and the person is not told about it.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (None, Vec::new());
        }
        Err(error) => {
            return (None, vec![format!("{} 读不出来：{error}", path.display())]);
        }
    };
    let value: serde_json::Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(error) => {
            return (None, vec![format!("{} 读不出来：{error}", path.display())]);
        }
    };
    let serde_json::Value::Object(map) = value else {
        return (
            None,
            vec![format!(
                "{} 不是一个装着设置的对象，没有用上",
                path.display()
            )],
        );
    };
    let mut values = BTreeMap::new();
    let mut errors = Vec::new();
    for (key, value) in map {
        match the_text_of(&value) {
            Some(text) => {
                values.insert(key, text);
            }
            None => errors.push(format!("{key} 的值不是一个能用上的值，没有用上")),
        }
    }
    (Some(Settings::new(values)), errors)
}

/// The text of one value of a file of settings.
///
/// A number is the text of the number, a switch is `true` or `false`, and a
/// text is the text. The other kinds are not used here: a list of choices is
/// not a setting this editor knows.
fn the_text_of(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Bool(flag) => Some(flag.to_string()),
        serde_json::Value::Number(number) => {
            let number = number.as_f64()?;
            // A whole number is written without its tail: `16`, and not
            // `16.0`. The file of the user is written that way too.
            if number.fract() == 0.0 && number.abs() < 1e15 {
                Some(format!("{}", number as i64))
            } else {
                Some(number.to_string())
            }
        }
        serde_json::Value::String(text) => Some(text.clone()),
        _ => None,
    }
}

/// Writes a setting into the file of the settings of a folder.
///
/// The file is read again before it is written: the settings the editor does
/// not know have to stay, and the file may have been changed by another
/// program since the editor read it.
///
/// A file that is not there is made, with the one setting in it. A file that
/// is there and cannot be read is **not** written over: what the person
/// wrote down by hand is worth more than one setting.
pub fn set_the_folder(root: &Path, key: &str, value: &serde_json::Value) -> Result<(), String> {
    let path = folder_file(root);
    let mut values = serde_json::Map::new();
    match fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(serde_json::Value::Object(map)) => values = map,
            // The file is not an object of settings: it is left alone, and
            // what is wrong with it is said out loud.
            Ok(_) => {
                return Err(format!(
                    "{} 不是一个装着设置的对象，没有用上",
                    path.display()
                ));
            }
            Err(error) => {
                return Err(format!("{} 读不出来：{error}", path.display()));
            }
        },
        // There is no file yet: one is made.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!("{} 读不出来：{error}", path.display()));
        }
    }
    values.insert(key.to_owned(), value.clone());
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)
            .map_err(|error| format!("{} 建不出来：{error}", folder.display()))?;
    }
    fs::write(&path, the_text_of_the_values(&values))
        .map_err(|error| format!("{} 写不进去：{error}", path.display()))
}

/// The file of the settings of a folder, as it is written.
///
/// The settings are written the way VS Code writes them: four spaces for one
/// step of the indentation, and a new line at the end of the file.
fn the_text_of_the_values(values: &serde_json::Map<String, serde_json::Value>) -> String {
    let mut keys: Vec<&String> = values.keys().collect();
    keys.sort();
    let mut text = String::from("{\n");
    for (index, key) in keys.iter().enumerate() {
        let name = serde_json::to_string(key).unwrap_or_else(|_| "\"\"".to_owned());
        let value = serde_json::to_string(&values[*key]).unwrap_or_else(|_| "null".to_owned());
        text.push_str(&format!("    {name}: {value}"));
        if index + 1 < keys.len() {
            text.push(',');
        }
        text.push('\n');
    }
    text.push_str("}\n");
    text
}

/// The value of one setting of a layer, with its kind.
///
/// The values of the file of a folder are read as texts, and this puts the
/// kind back: `true` is a switch, `16` is a number, and the rest is a text.
pub fn the_value_with_its_kind(value: &str) -> serde_json::Value {
    match value.trim() {
        "true" => serde_json::Value::Bool(true),
        "false" => serde_json::Value::Bool(false),
        other => match other.parse::<f64>() {
            Ok(number) => serde_json::Value::from(number),
            Err(_) => serde_json::Value::from(other.to_owned()),
        },
    }
}

/// Which layer of the settings says something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// The settings of the person.
    #[default]
    User,
    /// The settings of the folder the editor is in.
    Folder,
    /// The settings of the workspace.
    Workspace,
}

impl Source {
    /// The name of the layer, for the person.
    pub fn title(self) -> &'static str {
        match self {
            Source::User => "用户",
            Source::Folder => "文件夹",
            Source::Workspace => "工作区",
        }
    }
}

/// The settings that are in force.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resolved {
    /// The size of the text that is in force.
    pub zoom: Zoom,
    /// Which layer says what the size is.
    pub source: Source,
    /// What could not be used, one line per mistake.
    pub errors: Vec<String>,
    /// The settings of the layers that the editor does not know.
    pub unknown: Vec<String>,
    /// The settings the folder has fixed.
    pub fixed_by_the_folder: Vec<&'static str>,
    /// The settings the workspace has fixed.
    pub fixed_by_the_workspace: Vec<&'static str>,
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
    /// Which line ending the layers say a file is written with.
    pub eol: Option<Eol>,
    /// Which encoding the layers say a file is written in.
    ///
    /// `None` means that no layer says: the editor works out from the file
    /// itself what it is written in.
    pub encoding: Option<Encoding>,
    /// Whether the layers say a line break is put at the end of the file.
    pub insert_final_newline: Option<bool>,
    /// Whether the layers say the empty lines at the end of the file are
    /// taken away.
    pub trim_final_newlines: Option<bool>,
}

impl Resolved {
    /// The settings the layers above the person have fixed.
    ///
    /// These are the settings the person cannot change here: the workspace
    /// wins over them, and the folder wins over the user, and saying so is
    /// better than letting the person change something that does not happen.
    pub fn fixed(&self) -> Vec<&'static str> {
        let mut fixed = self.fixed_by_the_workspace.clone();
        fixed.extend(self.fixed_by_the_folder.iter().copied());
        fixed
    }
}

/// Reads one switch of the layers, and names the ones that are broken.
///
/// The names of the variables are given to the macro, because a name that is
/// written inside a macro is a name of the macro, and not the name of the
/// code that uses it.
macro_rules! a_switch {
    ($resolved:ident, $layers:ident, $key:expr, $field:ident) => {{
        let found = the_value_of(&$layers, &mut $resolved.errors, |layer| layer.flag($key));
        if let Some((value, source)) = found {
            $resolved.$field = Some(value);
            remember(&mut $resolved, $key, source);
        }
    }};
}

/// Reads one text of the layers, and names the ones that are broken.
macro_rules! a_text {
    ($resolved:ident, $layers:ident, $key:expr, $field:ident) => {{
        let found = the_value_of(&$layers, &mut $resolved.errors, |layer| {
            Ok(layer.text($key).map(str::to_owned))
        });
        if let Some((value, source)) = found {
            $resolved.$field = Some(value);
            remember(&mut $resolved, $key, source);
        }
    }};
}

/// Works out the settings that are in force.
///
/// The workspace wins over the folder, and the folder wins over the user.
/// That is the order VS Code has.
///
/// A value that cannot be used is **named** and the layer below it is asked
/// instead: a broken setting must not take the editor down with it, and the
/// person has to know that what they wrote down is not in force.
///
/// A setting that no layer says is `None` here: the editor keeps the setting
/// of the person, and only the layer that says something changes what is in
/// force.
pub fn resolve(user: Zoom, folder: Option<&Settings>, workspace: Option<&Settings>) -> Resolved {
    let mut resolved = Resolved {
        zoom: user,
        source: Source::User,
        ..Resolved::default()
    };
    // The layers that can say something, the one that wins first.
    let layers: Vec<(&Settings, Source)> = [
        workspace.map(|settings| (settings, Source::Workspace)),
        folder.map(|settings| (settings, Source::Folder)),
    ]
    .into_iter()
    .flatten()
    .collect();

    for (layer, _) in &layers {
        for key in layer.unknown() {
            resolved.unknown.push((*key).to_owned());
        }
    }
    resolved.unknown.sort();
    resolved.unknown.dedup();

    // The size of the text.
    let size = the_value_of(&layers, &mut resolved.errors, |layer| layer.font_size());
    if let Some((size, source)) = size {
        resolved.zoom = size;
        resolved.source = source;
        remember(&mut resolved, FONT_SIZE, source);
    }

    // The switches.
    a_switch!(resolved, layers, FORMAT_ON_SAVE, format_on_save);
    a_switch!(resolved, layers, FORMAT_ON_TYPE, format_on_type);
    a_switch!(
        resolved,
        layers,
        TRIM_TRAILING_WHITESPACE,
        trim_trailing_whitespace
    );
    a_switch!(resolved, layers, INSERT_SPACES, insert_spaces);
    a_switch!(resolved, layers, DETECT_INDENTATION, detect_indentation);
    a_switch!(resolved, layers, INSERT_FINAL_NEWLINE, insert_final_newline);
    a_switch!(resolved, layers, TRIM_FINAL_NEWLINES, trim_final_newlines);

    // The texts.
    a_text!(resolved, layers, AUTO_SAVE, auto_save);
    a_text!(resolved, layers, COLOR_THEME, color_theme);

    // The text that says which ending a file is written with. It is read like
    // a text, and then it is turned into the ending it names: a value that is
    // not one of the names is named, and the layer below it is asked.
    let eol = the_value_of(&layers, &mut resolved.errors, |layer| layer.eol());
    if let Some((eol, source)) = eol {
        resolved.eol = Some(eol);
        remember(&mut resolved, EOL, source);
    }

    // The encoding is read the same way as the ending: a name the editor does
    // not know is named, and the layer below it is asked instead. A file that
    // is read with the wrong encoding is a file that cannot be read, so this
    // one is worth being careful with.
    let encoding = the_value_of(&layers, &mut resolved.errors, |layer| layer.encoding());
    if let Some((encoding, source)) = encoding {
        resolved.encoding = Some(encoding);
        remember(&mut resolved, ENCODING, source);
    }

    // The numbers.
    let delay = the_value_of(&layers, &mut resolved.errors, |layer| {
        match layer.number(AUTO_SAVE_DELAY) {
            Ok(Some(delay)) if delay >= 0.0 => Ok(Some(delay)),
            Ok(Some(delay)) => Err(format!(
                "{AUTO_SAVE_DELAY}（{delay}）不是一个可以等待的时间，没有用上"
            )),
            Ok(None) => Ok(None),
            Err(error) => Err(error),
        }
    });
    if let Some((delay, source)) = delay {
        resolved.auto_save_delay = Some(delay as u64);
        remember(&mut resolved, AUTO_SAVE_DELAY, source);
    }
    let size = the_value_of(&layers, &mut resolved.errors, |layer| {
        match layer.number(TAB_SIZE) {
            Ok(Some(size)) if size >= 1.0 => Ok(Some(size)),
            Ok(Some(size)) => Err(format!(
                "{TAB_SIZE}（{size}）不是一个可以用的步长，没有用上"
            )),
            Ok(None) => Ok(None),
            Err(error) => Err(error),
        }
    });
    if let Some((size, source)) = size {
        resolved.tab_size = Some(size as u32);
        remember(&mut resolved, TAB_SIZE, source);
    }
    resolved
}

/// The value of one setting in the layer that wins.
///
/// The layers are read in the order they are given, and the first one that
/// says something wins. A layer that says something that cannot be used is
/// **named**, and the layer below it is asked instead.
fn the_value_of<T>(
    layers: &[(&Settings, Source)],
    errors: &mut Vec<String>,
    read: impl Fn(&Settings) -> Result<Option<T>, String>,
) -> Option<(T, Source)> {
    for (layer, source) in layers {
        match read(layer) {
            Ok(Some(value)) => return Some((value, *source)),
            Ok(None) => {}
            Err(error) => errors.push(error),
        }
    }
    None
}

/// Remembers that a layer has fixed a setting.
fn remember(resolved: &mut Resolved, key: &'static str, source: Source) {
    match source {
        Source::Workspace => resolved.fixed_by_the_workspace.push(key),
        Source::Folder => resolved.fixed_by_the_folder.push(key),
        Source::User => {}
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
            (EOL, "\r\n"),
            (INSERT_FINAL_NEWLINE, "true"),
            (TRIM_FINAL_NEWLINES, "true"),
        ]);
        assert!(
            layer.unknown().is_empty(),
            "every one of them is known: {:?}",
            layer.unknown()
        );
    }

    #[test]
    fn the_line_ending_of_the_workspace_is_read() {
        let layer = settings(&[(EOL, "\r\n")]);
        assert_eq!(
            layer.eol().expect("the ending is read"),
            Some(Eol::Crlf),
            "the ending is written as the ending itself"
        );
        let layer = settings(&[(EOL, "auto")]);
        assert_eq!(layer.eol().expect("the ending is read"), Some(Eol::Auto));
    }

    #[test]
    fn a_line_ending_that_is_not_one_of_the_names_is_named() {
        let layer = settings(&[(EOL, "windows")]);
        let said = layer.eol().expect_err("it is not an ending the editor has");
        assert!(said.contains("files.eol"), "got {said}");
        assert!(said.contains("windows"), "got {said}");
    }

    #[test]
    fn a_layer_that_says_nothing_about_the_ending_leaves_it_alone() {
        let layer = settings(&[(FONT_SIZE, "16")]);
        assert_eq!(layer.eol().expect("the ending is read"), None);
    }

    #[test]
    fn the_ending_of_the_workspace_wins_over_the_one_of_the_folder() {
        let folder = settings(&[(EOL, "\n")]);
        let workspace = settings(&[(EOL, "\r\n")]);
        let resolved = resolve(Zoom::default(), Some(&folder), Some(&workspace));

        assert_eq!(resolved.eol, Some(Eol::Crlf));
        assert!(resolved.fixed_by_the_workspace.contains(&EOL));
    }

    #[test]
    fn the_end_of_the_file_is_read_from_the_layers() {
        let workspace = settings(&[
            (INSERT_FINAL_NEWLINE, "true"),
            (TRIM_FINAL_NEWLINES, "true"),
        ]);
        let resolved = resolve(Zoom::default(), None, Some(&workspace));

        assert_eq!(resolved.insert_final_newline, Some(true));
        assert_eq!(resolved.trim_final_newlines, Some(true));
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
        assert_eq!(
            layer.flag(FORMAT_ON_SAVE).expect("the switch is read"),
            None
        );
    }

    #[test]
    fn without_a_workspace_the_size_of_the_user_is_in_force() {
        let user = Zoom::of(120.0);
        let resolved = resolve(user, None, None);
        assert_eq!(resolved.zoom.percent, 120.0);
        assert_eq!(
            resolved.source,
            Source::User,
            "the user says what the size is"
        );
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
        let resolved = resolve(user, None, Some(&workspace));
        assert_eq!(
            resolved.zoom.percent,
            20.0 / 14.0 * 100.0,
            "the workspace says what the size is"
        );
        assert_eq!(resolved.source, Source::Workspace);
        assert!(resolved.errors.is_empty());
    }

    #[test]
    fn the_workspace_wins_over_the_folder() {
        let user = Zoom::of(120.0);
        let folder = settings(&[(FONT_SIZE, "18")]);
        let workspace = settings(&[(FONT_SIZE, "20")]);
        let resolved = resolve(user, Some(&folder), Some(&workspace));
        assert_eq!(
            resolved.zoom.percent,
            20.0 / 14.0 * 100.0,
            "the workspace wins over the folder"
        );
        assert_eq!(resolved.source, Source::Workspace);
    }

    #[test]
    fn the_folder_wins_over_the_user() {
        let user = Zoom::of(120.0);
        let folder = settings(&[(FONT_SIZE, "18")]);
        let resolved = resolve(user, Some(&folder), None);
        assert_eq!(resolved.zoom.percent, 18.0 / 14.0 * 100.0);
        assert_eq!(resolved.source, Source::Folder);
        assert!(resolved.errors.is_empty());
    }

    #[test]
    fn the_settings_of_the_folder_are_the_ones_that_are_in_force() {
        let folder = settings(&[
            (FORMAT_ON_SAVE, "true"),
            (TAB_SIZE, "8"),
            (COLOR_THEME, "Dark 2026"),
        ]);
        let resolved = resolve(Zoom::of(120.0), Some(&folder), None);
        assert_eq!(resolved.format_on_save, Some(true));
        assert_eq!(resolved.tab_size, Some(8));
        assert_eq!(resolved.color_theme, Some("Dark 2026".to_owned()));
        assert!(resolved.errors.is_empty(), "got {:?}", resolved.errors);
    }

    #[test]
    fn the_settings_the_folder_fixes_are_named() {
        let folder = settings(&[(FORMAT_ON_SAVE, "true"), (TAB_SIZE, "8")]);
        let resolved = resolve(Zoom::of(120.0), Some(&folder), None);
        assert_eq!(resolved.fixed_by_the_folder, vec![FORMAT_ON_SAVE, TAB_SIZE]);
        assert!(resolved.fixed_by_the_workspace.is_empty());
        assert!(resolved.fixed().contains(&FORMAT_ON_SAVE));
    }

    #[test]
    fn the_settings_the_workspace_fixes_are_named() {
        let workspace = settings(&[(FORMAT_ON_SAVE, "true")]);
        let resolved = resolve(Zoom::of(120.0), None, Some(&workspace));
        assert_eq!(resolved.fixed_by_the_workspace, vec![FORMAT_ON_SAVE]);
        assert!(resolved.fixed_by_the_folder.is_empty());
    }

    #[test]
    fn a_broken_setting_of_the_workspace_falls_back_to_the_folder() {
        let folder = settings(&[(FONT_SIZE, "18")]);
        let workspace = settings(&[(FONT_SIZE, "big")]);
        let resolved = resolve(Zoom::of(120.0), Some(&folder), Some(&workspace));
        assert_eq!(
            resolved.zoom.percent,
            18.0 / 14.0 * 100.0,
            "the folder says what the size is"
        );
        assert_eq!(resolved.source, Source::Folder);
        assert_eq!(resolved.errors.len(), 1);
        assert!(
            resolved.errors[0].contains("editor.fontSize"),
            "got {:?}",
            resolved.errors
        );
    }

    #[test]
    fn a_step_that_cannot_be_used_falls_back_to_the_layer_below() {
        let folder = settings(&[(TAB_SIZE, "4")]);
        let workspace = settings(&[(TAB_SIZE, "0")]);
        let resolved = resolve(Zoom::of(120.0), Some(&folder), Some(&workspace));
        assert_eq!(resolved.tab_size, Some(4));
        assert_eq!(resolved.errors.len(), 1);
        assert!(
            resolved.errors[0].contains("editor.tabSize"),
            "got {:?}",
            resolved.errors
        );
    }

    #[test]
    fn the_settings_the_editor_does_not_know_are_named_in_every_layer() {
        let folder = settings(&[("editor.wordWrap", "on")]);
        let workspace = settings(&[("files.guardLine", "utf8bom")]);
        let resolved = resolve(Zoom::of(120.0), Some(&folder), Some(&workspace));
        assert_eq!(
            resolved.unknown,
            vec!["editor.wordWrap".to_owned(), "files.guardLine".to_owned()]
        );
    }

    #[test]
    fn the_encoding_of_the_workspace_is_read() {
        let layer = settings(&[(ENCODING, "gbk")]);
        assert_eq!(
            layer.encoding().expect("the encoding is read"),
            Some(Encoding::Gbk)
        );
        // The name is the one VS Code uses, so a settings file written for
        // that editor works here too.
        let layer = settings(&[(ENCODING, "shiftjis")]);
        assert_eq!(
            layer.encoding().expect("the encoding is read"),
            Some(Encoding::ShiftJis)
        );
    }

    #[test]
    fn an_encoding_that_is_not_one_of_the_names_is_named() {
        let layer = settings(&[(ENCODING, "gb18030")]);
        let said = layer
            .encoding()
            .expect_err("it is not an encoding the editor has");
        assert!(said.contains("files.encoding"), "got {said}");
        assert!(said.contains("gb18030"), "got {said}");
    }

    #[test]
    fn an_encoding_of_auto_means_that_the_editor_looks_at_the_file() {
        let layer = settings(&[(ENCODING, "auto")]);
        assert_eq!(
            layer.encoding().expect("the encoding is read"),
            None,
            "auto is not an encoding but the absence of one"
        );
    }

    #[test]
    fn the_encoding_of_the_workspace_wins_over_the_one_of_the_folder() {
        let folder = settings(&[(ENCODING, "gbk")]);
        let workspace = settings(&[(ENCODING, "shift_jis")]);
        let resolved = resolve(Zoom::default(), Some(&folder), Some(&workspace));

        assert_eq!(resolved.encoding, Some(Encoding::ShiftJis));
        assert!(resolved.fixed_by_the_workspace.contains(&ENCODING));
    }

    #[test]
    fn a_workspace_that_says_nothing_about_the_size_leaves_the_users_size() {
        let user = Zoom::of(120.0);
        let workspace = settings(&[("editor.wordWrap", "on")]);
        let resolved = resolve(user, None, Some(&workspace));
        assert_eq!(resolved.zoom.percent, 120.0);
        assert_eq!(resolved.source, Source::User);
        assert_eq!(resolved.unknown, vec!["editor.wordWrap".to_owned()]);
    }

    #[test]
    fn a_broken_size_of_the_workspace_falls_back_to_the_size_of_the_user() {
        let user = Zoom::of(120.0);
        let workspace = settings(&[(FONT_SIZE, "big")]);
        let resolved = resolve(user, None, Some(&workspace));
        assert_eq!(
            resolved.zoom.percent, 120.0,
            "the size of the user is in force"
        );
        assert_eq!(resolved.source, Source::User);
        assert_eq!(resolved.errors.len(), 1);
        assert!(
            resolved.errors[0].contains("editor.fontSize"),
            "got {:?}",
            resolved.errors
        );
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

        let resolved = resolve(Zoom::of(120.0), None, Some(&workspace));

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

        let resolved = resolve(Zoom::of(120.0), None, Some(&workspace));

        assert_eq!(
            resolved.format_on_save, None,
            "the setting of the user is in force"
        );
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

        let resolved = resolve(Zoom::of(120.0), None, Some(&workspace));

        assert_eq!(resolved.auto_save_delay, None);
        assert_eq!(resolved.errors.len(), 1);
        assert!(
            resolved.errors[0].contains("files.autoSaveDelay"),
            "got {:?}",
            resolved.errors
        );
    }

    /// A folder of its own, for a test that needs one.
    fn a_folder(name: &str) -> PathBuf {
        crate::testing::scratch_dir(name)
    }

    #[test]
    fn the_settings_of_a_folder_are_read_from_the_file() {
        let root = a_folder("folder-read");
        fs::create_dir_all(root.join(FOLDER_DIR)).expect("the folder is made");
        fs::write(
            folder_file(&root),
            "{\n    \"editor.fontSize\": 16,\n    \"editor.formatOnSave\": true\n}\n",
        )
        .expect("the file is written");

        let (folder, errors) = read_the_folder(&root);

        assert!(errors.is_empty(), "got {:?}", errors);
        let folder = folder.expect("the folder says something");
        assert_eq!(folder.get(FONT_SIZE), Some("16"));
        assert_eq!(folder.get(FORMAT_ON_SAVE), Some("true"));
    }

    #[test]
    fn a_folder_without_a_file_of_settings_says_nothing() {
        let root = a_folder("folder-empty");

        let (folder, errors) = read_the_folder(&root);

        assert!(errors.is_empty(), "got {:?}", errors);
        assert!(folder.is_none(), "the folder says nothing");
    }

    #[test]
    fn a_file_of_settings_that_cannot_be_read_is_named() {
        let root = a_folder("folder-broken");
        fs::create_dir_all(root.join(FOLDER_DIR)).expect("the folder is made");
        fs::write(folder_file(&root), "{ not a file").expect("the file is written");

        let (folder, errors) = read_the_folder(&root);

        assert!(folder.is_none(), "nothing of the file is used");
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("settings.json"), "got {:?}", errors);
    }

    #[test]
    fn a_setting_written_into_the_file_of_a_folder_can_be_read_again() {
        let root = a_folder("folder-write");

        set_the_folder(&root, FONT_SIZE, &serde_json::Value::from(18))
            .expect("the setting is written");

        let (folder, errors) = read_the_folder(&root);
        assert!(errors.is_empty(), "got {:?}", errors);
        let folder = folder.expect("the folder says something");
        assert_eq!(folder.get(FONT_SIZE), Some("18"));
    }

    #[test]
    fn the_settings_the_editor_does_not_know_are_kept_in_the_file_of_a_folder() {
        let root = a_folder("folder-unknown");
        fs::create_dir_all(root.join(FOLDER_DIR)).expect("the folder is made");
        fs::write(
            folder_file(&root),
            "{\n    \"editor.wordWrap\": \"on\"\n}\n",
        )
        .expect("the file is written");

        set_the_folder(&root, FONT_SIZE, &serde_json::Value::from(18))
            .expect("the setting is written");

        let text = fs::read_to_string(folder_file(&root)).expect("the file is read");
        assert!(text.contains("editor.wordWrap"), "got {text}");
        assert!(text.contains("editor.fontSize"), "got {text}");
    }

    #[test]
    fn a_file_of_settings_that_is_not_an_object_is_not_written_over() {
        let root = a_folder("folder-not-an-object");
        fs::create_dir_all(root.join(FOLDER_DIR)).expect("the folder is made");
        fs::write(folder_file(&root), "[1, 2, 3]").expect("the file is written");

        let said = set_the_folder(&root, FONT_SIZE, &serde_json::Value::from(18))
            .expect_err("the file is not an object of settings");

        assert!(said.contains("settings.json"), "got {said}");
        let text = fs::read_to_string(folder_file(&root)).expect("the file is read");
        assert_eq!(text, "[1, 2, 3]", "the file is left alone");
    }
}
