//! What an extension says about itself: `extension.json`.
//!
//! An extension is a folder with a file in it that names the extension and
//! says what it adds to the editor:
//!
//! ```json
//! {
//!   "name": "rust-tools",
//!   "displayName": "Rust Tools",
//!   "version": "1.2.0",
//!   "publisher": "codeweaver",
//!   "description": "A few commands for Rust projects",
//!   "engines": { "codeweaver": ">=0.10.0" },
//!   "main": "./main.js",
//!   "runtime": "process",
//!   "icon": "beaker",
//!   "activationEvents": ["onCommand:rust-tools.format"],
//!   "contributes": {
//!     "commands": [
//!       { "command": "rust-tools.format", "title": "格式化 Rust 工程" }
//!     ]
//!   }
//! }
//! ```
//!
//! The file is read **strictly**: a manifest that is missing a name, a
//! version or the engine it is written for is not an extension that half
//! works — it is a manifest that says what is wrong with it. The errors are
//! kept one per line so that the whole list can be shown to the person who
//! wrote it, instead of the first one only.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;

use crate::compat;

/// One command an extension adds to the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contribution {
    /// The id of the command: `publisher.name.something`.
    pub command: String,
    /// The name the person reads in the command palette.
    pub title: String,
}

/// One view an extension adds to the side bar.
///
/// A view is a piece of the side bar that belongs to the extension: the
/// extension puts its own rows in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewContribution {
    /// The id of the view: `publisher.name.something`.
    pub id: String,
    /// The name the person reads above it.
    pub name: String,
}

/// The name of the container the views go into.
///
/// The shape of the manifest is the one VS Code uses — a table of
/// "container → views" — but the editor has one side bar, so there is one
/// container. A view in a container that is not there is a mistake in the
/// manifest, and it is said out loud.
pub const SIDEBAR_CONTAINER: &str = "sidebar";

/// One entry an extension adds to a menu of the editor.
///
/// A menu entry is a **button**: it says which command it runs and which view
/// it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuContribution {
    /// The id of the command the entry runs.
    pub command: String,
    /// The id of the view whose title bar the entry is in.
    pub view: String,
}

/// The name of the menu the entries go into.
///
/// The shape of the manifest is the one VS Code uses — a table of
/// "menu → entries" — but the editor has one menu: the title bar of a view.
pub const VIEW_TITLE_MENU: &str = "view/title";

/// The icon of an extension.
///
/// It is either the name of a glyph of the editor's icon font, or a picture
/// file. The name of the file says which one it is: a `.png` is a picture and
/// a `.svg` is a picture, anything else is a glyph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Icon {
    /// The name of a glyph of the editor's icon font: `beaker`, `gear`.
    Glyph(String),
    /// A picture file, relative to the folder of the extension.
    File(String),
}

impl Icon {
    /// The name of the glyph, when the icon is a glyph.
    pub fn glyph(&self) -> Option<&str> {
        match self {
            Icon::Glyph(name) => Some(name),
            Icon::File(_) => None,
        }
    }

    /// The path of the picture, when the icon is a picture.
    pub fn file(&self) -> Option<&str> {
        match self {
            Icon::Glyph(_) => None,
            Icon::File(path) => Some(path),
        }
    }
}

/// Where the code of an extension runs.
///
/// The extension says it in its manifest:
///
/// ```json
/// { "name": "one", "runtime": "wasm", "main": "./one.wasm" }
/// ```
///
/// The field is **optional**, and the default is [`Runtime::Process`]: an
/// extension that does not say it is a program of its own, the way every
/// extension was before. A name that is neither `process` nor `wasm` is a
/// mistake in the manifest, and it is said out loud.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Runtime {
    /// A program of its own, in a process of its own.
    #[default]
    Process,
    /// A Wasm module, inside the editor's own process.
    Wasm,
}

impl Runtime {
    /// The name the manifest writes.
    pub fn name(self) -> &'static str {
        match self {
            Runtime::Process => "process",
            Runtime::Wasm => "wasm",
        }
    }

    /// Reads the name of the runtime out of the manifest.
    ///
    /// A name that is not a runtime of this editor is **refused with the
    /// reason**: a runtime nobody knows is a runtime nobody can run.
    pub fn parse(text: &str) -> Result<Runtime, String> {
        match text.trim() {
            "process" => Ok(Runtime::Process),
            "wasm" => Ok(Runtime::Wasm),
            other => Err(format!(
                "runtime 不是 process 也不是 wasm：{other}（现在只有 process 和 wasm）"
            )),
        }
    }
}

/// A theme an extension adds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeContribution {
    /// The id the settings file uses to name this theme.
    pub id: String,
    /// The name the person reads.
    pub label: String,
    /// The file the theme is in, relative to the folder of the extension.
    ///
    /// The file is a theme of the shape the editor already reads: the shape
    /// of the themes of VS Code.
    pub path: String,
}

/// A language an extension adds.
///
/// The languages the editor knows are the ones it was built with, but an
/// extension can bring a **language of its own**: a name, the files that are
/// in it, and the things that say what it is like.
///
/// The grammar of the language is the piece that is hard, and it is **not**
/// in the manifest: it is a Wasm module the extension brings in its folder,
/// and the editor reads it when the language is used for the first time. The
/// path of that module is what [`Self::grammar`] says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageContribution {
    /// The language the files are in: the name the extension gives it.
    pub id: String,
    /// The name the person reads. Without it, the id is the name.
    pub label: Option<String>,
    /// The extensions of the files, with the dot: `.rs`.
    pub extensions: Vec<String>,
    /// The token that starts a comment of a line, if the language has one.
    pub line_comment: Option<String>,
    /// The tokens that start and end a block of comments, if it has them.
    pub block_comment: Option<(String, String)>,
    /// The file of the grammar of the language, relative to the folder of the
    /// extension.
    ///
    /// It is a Wasm module: the file `mylang.wasm` holds the grammar of the
    /// language `mylang`. Without it the language is still known — the files
    /// are recognized and the comments are toggled — but the text is read as
    /// plain text, because there is no grammar to read it with.
    pub grammar: Option<String>,
    /// The files of the queries that say what to highlight, relative to the
    /// folder of the extension.
    ///
    /// They are tree-sitter queries: the same shape the queries of the
    /// editor's own languages are written in. Their captures are added to the
    /// ones of the language, so an extension colours more of the language
    /// without taking the colour of what is already there away.
    pub queries: Vec<String>,
}

/// A file of snippets an extension adds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetContribution {
    /// The language the snippets are for.
    pub language: String,
    /// The file the snippets are in, relative to the folder of the extension.
    pub path: String,
}

/// A grammar an extension adds: the queries that colour a language.
///
/// The file is a tree-sitter query: the same shape the queries of the
/// editor's own languages are written in. Its captures are added to the ones
/// of the language, so an extension can colour more of the language without
/// taking the colour of what is already there away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrammarContribution {
    /// The language the queries are for.
    pub language: String,
    /// The file the queries are in, relative to the folder of the extension.
    pub path: String,
}

/// One key an extension binds to one of its commands.
///
/// The shape is the one VS Code uses:
///
/// ```json
/// { "key": "ctrl+shift+p", "command": "publisher.name.something", "when": "editorTextFocus" }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeybindingContribution {
    /// The key, written the way a person writes it: `ctrl+shift+p`.
    pub key: String,
    /// The id of the command that the key runs.
    pub command: String,
    /// When the key does its command, when the extension says so.
    pub when: Option<String>,
}

/// One setting an extension adds.
///
/// The shape is the one VS Code uses: the name of the setting, the kind of
/// it, and what it is worth when nobody says otherwise.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingContribution {
    /// The name of the setting, the way VS Code names it:
    /// `publisher.name.something`.
    pub name: String,
    /// The kind of the setting: `boolean`, `string`, `number`, `array`,
    /// `object`. A kind the editor does not know is said out loud.
    pub kind: String,
    /// The value the setting has when nothing says otherwise.
    pub default: Option<Value>,
    /// What the setting does, in the words of the extension.
    pub description: Option<String>,
    /// The values the setting may take, when the extension says so.
    pub choices: Vec<Value>,
}

/// The settings an extension adds, in one group.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigurationContribution {
    /// The name of the group, for the person.
    pub title: Option<String>,
    /// The settings of the group.
    pub settings: Vec<SettingContribution>,
}

/// One debugger an extension adds.
///
/// The shape is the one VS Code uses: the kind of the debugger, the program
/// of the adapter, and the configurations the editor may offer to write.
#[derive(Clone, Debug, PartialEq)]
pub struct DebuggerContribution {
    /// The kind of the debugger: `node`, `python`. It is the `type` that a
    /// configuration in `launch.json` names.
    pub kind: String,
    /// The name the person reads.
    pub label: String,
    /// The program of the adapter, relative to the folder of the extension.
    pub program: Option<String>,
    /// The program the adapter runs in, when it is not one that runs itself.
    pub runtime: Option<String>,
    /// The arguments of the runtime.
    pub runtime_args: Vec<String>,
    /// The configurations the editor may offer to write in `launch.json`.
    pub initial_configurations: Vec<Value>,
    /// The file the configurations are in, when they are not written in the
    /// manifest itself.
    pub initial_configurations_file: Option<String>,
}

/// One kind of task an extension adds.
///
/// The shape is the one VS Code uses: the kind of the task, the properties a
/// task of that kind may have, and the ones it must have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskDefinitionContribution {
    /// The kind of the task: `npm`, `cargo`. It is the `type` that a task in
    /// `tasks.json` names.
    pub kind: String,
    /// The names of the properties a task of this kind may have.
    pub properties: Vec<String>,
    /// The names of the properties a task of this kind must have.
    pub required: Vec<String>,
}

/// A language server an extension brings.
///
/// The shape is the one VS Code uses: the languages the server is for, the
/// program that is the server, and the arguments it is started with.
///
/// The server is a **program of its own**: the editor starts it, talks to it
/// over the protocol of the language server, and stops it when it is done.
/// The program is in the folder of the extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageServerContribution {
    /// The id of the server: `publisher.name.something`.
    ///
    /// It is the name the person sees when the server is mentioned, and the
    /// name that says which server it is when there is more than one.
    pub id: String,
    /// The name the person reads.
    pub label: Option<String>,
    /// The languages the server is for.
    ///
    /// They are the names the languages are known by: `rust`, or the name an
    /// extension gives the language it brings.
    pub languages: Vec<String>,
    /// The program that is the server, relative to the folder of the extension.
    pub program: String,
    /// The arguments the server is started with.
    pub args: Vec<String>,
    /// The environment the server is started with.
    ///
    /// The environment of the editor is **not** given to it: the keys of the
    /// person are in there, and a language server is not the person.
    pub env: Vec<(String, String)>,
}

/// What an extension says about itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    /// The name of the extension inside its publisher: `rust-tools`.
    pub name: String,
    /// The name the person reads: `Rust Tools`.
    pub display_name: String,
    /// The version, as `major.minor.patch`.
    pub version: String,
    /// Who wrote it, when the file says.
    pub publisher: Option<String>,
    /// What it is for, when the file says.
    pub description: Option<String>,
    /// The program that runs it, when it has one.
    ///
    /// An extension without a program only contributes commands on paper; it
    /// is read, listed, and says that it cannot be started yet.
    pub main: Option<String>,
    /// Where the code of the extension runs.
    ///
    /// The default is [`Runtime::Process`]: an extension that does not say it
    /// is a program of its own, the way every extension was before.
    pub runtime: Runtime,
    /// The icon of the extension, when it has one.
    ///
    /// It is either the **name of a glyph of the editor's icon font** —
    /// `beaker`, `rocket`, `gear` — or a **picture file** (`.png`, `.svg`)
    /// in the folder of the extension. The editor draws that glyph where the
    /// extension is shown: a view of the extension gets it on the activity
    /// bar.
    ///
    /// A name that the icon font does not have is **not** an error: the
    /// extension is still an extension, and the editor says that it does not
    /// know the icon and draws the icon of the extensions instead. A picture
    /// that cannot be read is said out loud too.
    pub icon: Option<Icon>,
    /// The engine of the editor it is written for: `>=0.10.0`.
    pub engines: String,
    /// What makes the editor start it.
    pub activation: Vec<String>,
    /// The commands it adds.
    pub commands: Vec<Contribution>,
    /// The views it adds to the side bar.
    pub views: Vec<ViewContribution>,
    /// The entries it adds to the menus of the editor.
    pub menus: Vec<MenuContribution>,
    /// The permissions it says it needs.
    ///
    /// The list is **asked for**, not given: the editor gives an extension
    /// only what it really has, and a permission the editor does not have is
    /// said out loud and the manifest is not whole.
    pub permissions: Vec<String>,
    /// The themes it adds.
    pub themes: Vec<ThemeContribution>,
    /// The languages it adds.
    pub languages: Vec<LanguageContribution>,
    /// The files of snippets it adds.
    pub snippets: Vec<SnippetContribution>,
    /// The grammars it adds.
    pub grammars: Vec<GrammarContribution>,
    /// The keys it binds to its commands.
    pub keybindings: Vec<KeybindingContribution>,
    /// The settings it adds.
    pub configurations: Vec<ConfigurationContribution>,
    /// The debuggers it adds.
    pub debuggers: Vec<DebuggerContribution>,
    /// The language servers it brings.
    pub language_servers: Vec<LanguageServerContribution>,
    /// The kinds of task it adds.
    pub task_definitions: Vec<TaskDefinitionContribution>,
}

impl Manifest {
    /// The identity of the extension: `publisher.name`, or the name alone.
    pub fn id(&self) -> String {
        match &self.publisher {
            Some(publisher) => format!("{publisher}.{}", self.name),
            None => self.name.clone(),
        }
    }

    /// The line the extensions list shows: the name and the version.
    pub fn label(&self) -> String {
        format!("{} {}", self.display_name, self.version)
    }
}

/// What the file says, and what was wrong with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    /// The manifest, when the file was whole enough to read.
    pub manifest: Option<Manifest>,
    /// What could not be read, one line per mistake.
    pub errors: Vec<String>,
}

/// Reads a manifest from the text of a file.
pub fn parse(text: &str) -> Loaded {
    let mut errors = Vec::new();
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => {
            return Loaded {
                manifest: None,
                errors: vec![format!("extension.json 读不出来：{error}")],
            };
        }
    };
    let Some(object) = value.as_object() else {
        return Loaded {
            manifest: None,
            errors: vec!["extension.json 要是一个对象".to_owned()],
        };
    };

    let name = match text_of(object, "name").filter(|name| is_a_name(name)) {
        Some(name) => name,
        None => {
            errors.push(
                "extension.json 没有 name（或者名字里有大写、空格：只能用小写字母、数字、- _ .）"
                    .to_owned(),
            );
            String::new()
        }
    };

    let version = match text_of(object, "version").filter(|version| is_a_version(version)) {
        Some(version) => version,
        None => {
            errors.push(format!(
                "扩展 {name} 没有 version（或者不是「主.次.修订」这样的数字）"
            ));
            String::new()
        }
    };

    let engines = match object
        .get("engines")
        .and_then(Value::as_object)
        .and_then(|engines| engines.get("codeweaver"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|engine| !engine.is_empty())
    {
        Some(engines) => engines.to_owned(),
        None => {
            errors.push(format!(
                "扩展 {name} 没有写 engines.codeweaver：不知道它给哪个版本的编辑器写"
            ));
            String::new()
        }
    };

    let display_name = text_of(object, "displayName").unwrap_or_else(|| name.clone());
    let publisher = text_of(object, "publisher");
    let description = text_of(object, "description");

    // The icon of the extension: the name of a glyph of the editor's icon
    // font, or a picture file in the folder of the extension. The name of the
    // file says which one it is. The name of a glyph is **not checked here**
    // — this crate does not know the font — but a field that is not a name at
    // all is a mistake in the manifest, and it is said out loud.
    let icon = match object.get("icon") {
        None | Some(Value::Null) => None,
        Some(Value::String(icon)) => {
            let icon = icon.trim();
            if icon.is_empty() {
                None
            } else if is_a_picture(icon) {
                if Path::new(icon).is_absolute() {
                    errors.push(format!(
                        "扩展 {name} 的 icon 要在扩展的文件夹里，不是 {icon}"
                    ));
                    None
                } else {
                    Some(Icon::File(icon.to_owned()))
                }
            } else {
                Some(Icon::Glyph(icon.to_owned()))
            }
        }
        Some(_) => {
            errors.push(format!(
                "扩展 {name} 的 icon 不是图标的名字，也不是图片的路径"
            ));
            None
        }
    };

    // The permissions the extension says it needs. The list is **asked for**:
    // a name the editor has never heard of, or one the editor does not have
    // yet, is said out loud and the manifest is not whole.
    let mut permissions: Vec<String> = Vec::new();
    match object.get("permissions") {
        None | Some(Value::Null) => {}
        Some(Value::Array(names)) => {
            for (index, wanted) in names.iter().enumerate() {
                match wanted.as_str() {
                    Some(wanted) if !wanted.trim().is_empty() => {
                        let wanted = wanted.trim().to_owned();
                        if permissions.contains(&wanted) {
                            errors.push(format!("扩展 {name} 把权限 {wanted} 写了两遍"));
                            continue;
                        }
                        permissions.push(wanted);
                    }
                    _ => errors.push(format!(
                        "扩展 {name} 的第 {} 个 permissions 不是一个名字",
                        index + 1
                    )),
                }
            }
            if let Err(reason) = compat::check_permissions(&permissions) {
                errors.push(format!("扩展 {name} 要的权限编辑器不给：{reason}"));
            }
        }
        Some(_) => errors.push(format!("扩展 {name} 的 permissions 不是一个列表")),
    }

    // The extension says which editor it is written for, and the editor says
    // whether that is the one it is. An extension that asks for another
    // version is not installed and not run: a contract that is not checked is
    // a contract that is not a contract.
    if !engines.is_empty() {
        match compat::compatibility(&engines, compat::EDITOR_VERSION) {
            Ok(compat::Compatibility::Compatible) => {}
            Ok(compat::Compatibility::NotCompatible { reason }) => {
                errors.push(format!(
                    "扩展 {name} 要的是 {engines}，编辑器是 {}：{reason}",
                    compat::EDITOR_VERSION
                ));
            }
            Err(reason) => {
                errors.push(format!(
                    "扩展 {name} 的 engines.codeweaver 读不出来：{reason}"
                ));
            }
        }
    }

    let main = match object.get("main") {
        None | Some(Value::Null) => None,
        Some(Value::String(main)) if !main.trim().is_empty() => {
            if Path::new(main).is_absolute() {
                errors.push(format!(
                    "扩展 {name} 的 main 要是扩展文件夹里的相对路径，不是 {main}"
                ));
                None
            } else {
                Some(main.clone())
            }
        }
        Some(_) => {
            errors.push(format!("扩展 {name} 的 main 不是一个路径"));
            None
        }
    };

    // Where the code of the extension runs. The field is **optional**: an
    // extension that does not say it is a program of its own, the way it
    // always was. A name that is not a runtime of this editor is a mistake
    // in the manifest, and it is said out loud.
    let runtime = match object.get("runtime") {
        None | Some(Value::Null) => Runtime::Process,
        Some(Value::String(runtime)) => match Runtime::parse(runtime) {
            Ok(runtime) => runtime,
            Err(reason) => {
                errors.push(format!("扩展 {name} 的 runtime 不对：{reason}"));
                Runtime::Process
            }
        },
        Some(_) => {
            errors.push(format!("扩展 {name} 的 runtime 不是一个名字"));
            Runtime::Process
        }
    };

    let mut activation = Vec::new();
    match object.get("activationEvents") {
        None | Some(Value::Null) => {}
        Some(Value::Array(events)) => {
            for (index, event) in events.iter().enumerate() {
                match event.as_str() {
                    Some(event) if !event.trim().is_empty() => activation.push(event.to_owned()),
                    _ => errors.push(format!(
                        "扩展 {name} 的第 {} 个 activationEvents 不是一个字符串",
                        index + 1
                    )),
                }
            }
        }
        Some(_) => errors.push(format!("扩展 {name} 的 activationEvents 不是一个列表")),
    }

    let mut commands: Vec<Contribution> = Vec::new();
    let mut views: Vec<ViewContribution> = Vec::new();
    let mut menus: Vec<MenuContribution> = Vec::new();
    let mut themes: Vec<ThemeContribution> = Vec::new();
    let mut languages: Vec<LanguageContribution> = Vec::new();
    let mut snippets: Vec<SnippetContribution> = Vec::new();
    let mut grammars: Vec<GrammarContribution> = Vec::new();
    let mut keybindings: Vec<KeybindingContribution> = Vec::new();
    let mut configurations: Vec<ConfigurationContribution> = Vec::new();
    let mut debuggers: Vec<DebuggerContribution> = Vec::new();
    let mut language_servers: Vec<LanguageServerContribution> = Vec::new();
    let mut task_definitions: Vec<TaskDefinitionContribution> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut seen_views: BTreeSet<String> = BTreeSet::new();
    if let Some(contributes) = object.get("contributes") {
        match contributes.as_object() {
            None => errors.push(format!("扩展 {name} 的 contributes 不是一个对象")),
            Some(contributes) => {
                match contributes.get("commands") {
                    None | Some(Value::Null) => {}
                    Some(Value::Array(items)) => {
                        for (index, item) in items.iter().enumerate() {
                            let number = index + 1;
                            let Some(entry) = item.as_object() else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 条 contributes.commands 不是一个对象"
                                ));
                                continue;
                            };
                            let command = entry.get("command").and_then(Value::as_str);
                            let title = entry.get("title").and_then(Value::as_str);
                            match (command, title) {
                                (Some(command), Some(title))
                                    if !command.trim().is_empty() && !title.trim().is_empty() =>
                                {
                                    if !seen.insert(command.to_owned()) {
                                        errors
                                            .push(format!("扩展 {name} 把命令 {command} 写了两遍"));
                                        continue;
                                    }
                                    commands.push(Contribution {
                                        command: command.to_owned(),
                                        title: title.to_owned(),
                                    });
                                }
                                _ => errors.push(format!(
                                    "扩展 {name} 的第 {number} 条命令要有 command 和 title"
                                )),
                            }
                        }
                    }
                    Some(_) => {
                        errors.push(format!("扩展 {name} 的 contributes.commands 不是一个列表"))
                    }
                }
                match contributes.get("views") {
                    None | Some(Value::Null) => {}
                    Some(Value::Object(containers)) => {
                        for (container, list) in containers {
                            if container != SIDEBAR_CONTAINER {
                                errors.push(format!(
                                    "扩展 {name} 把视图放进了不认识的容器 {container}：现在只有 {SIDEBAR_CONTAINER}"
                                ));
                                continue;
                            }
                            let Some(items) = list.as_array() else {
                                errors.push(format!(
                                    "扩展 {name} 的容器 {container} 里的视图不是一个列表"
                                ));
                                continue;
                            };
                            for (index, item) in items.iter().enumerate() {
                                let number = index + 1;
                                let Some(entry) = item.as_object() else {
                                    errors.push(format!(
                                        "扩展 {name} 的第 {number} 个视图不是一个对象"
                                    ));
                                    continue;
                                };
                                let id = entry.get("id").and_then(Value::as_str);
                                let view_name = entry.get("name").and_then(Value::as_str);
                                match (id, view_name) {
                                    (Some(id), Some(view_name))
                                        if !id.trim().is_empty()
                                            && !view_name.trim().is_empty() =>
                                    {
                                        if !seen_views.insert(id.to_owned()) {
                                            errors
                                                .push(format!("扩展 {name} 把视图 {id} 写了两遍"));
                                            continue;
                                        }
                                        views.push(ViewContribution {
                                            id: id.to_owned(),
                                            name: view_name.to_owned(),
                                        });
                                    }
                                    _ => errors.push(format!(
                                        "扩展 {name} 的第 {number} 个视图要有 id 和 name"
                                    )),
                                }
                            }
                        }
                    }
                    Some(_) => {
                        errors.push(format!("扩展 {name} 的 contributes.views 不是一个对象"))
                    }
                }
                match contributes.get("menus") {
                    None | Some(Value::Null) => {}
                    Some(Value::Object(menus_of_the_extension)) => {
                        for (menu, list) in menus_of_the_extension {
                            if menu != VIEW_TITLE_MENU {
                                errors.push(format!(
                                    "扩展 {name} 把菜单项放进了不认识的菜单 {menu}：现在只有 {VIEW_TITLE_MENU}"
                                ));
                                continue;
                            }
                            let Some(items) = list.as_array() else {
                                errors.push(format!(
                                    "扩展 {name} 的菜单 {menu} 里的条目不是一个列表"
                                ));
                                continue;
                            };
                            for (index, item) in items.iter().enumerate() {
                                let number = index + 1;
                                let Some(entry) = item.as_object() else {
                                    errors.push(format!(
                                        "扩展 {name} 的第 {number} 个菜单项不是一个对象"
                                    ));
                                    continue;
                                };
                                let command = entry
                                    .get("command")
                                    .and_then(Value::as_str)
                                    .map(str::trim)
                                    .filter(|command| !command.is_empty());
                                let Some(command) = command else {
                                    errors.push(format!(
                                        "扩展 {name} 的第 {number} 个菜单项要有 command"
                                    ));
                                    continue;
                                };
                                let when = entry
                                    .get("when")
                                    .and_then(Value::as_str)
                                    .map(str::trim)
                                    .filter(|when| !when.is_empty());
                                let Some(when) = when else {
                                    errors.push(format!(
                                        "扩展 {name} 的第 {number} 个菜单项没有 when：菜单项得说清是哪个视图的"
                                    ));
                                    continue;
                                };
                                match view_of_the_when(when) {
                                    Some(view) => menus.push(MenuContribution {
                                        command: command.to_owned(),
                                        view,
                                    }),
                                    None => errors.push(format!(
                                        "扩展 {name} 的第 {number} 个菜单项的条件看不懂：{when}（现在只认「view == 视图 id」）"
                                    )),
                                }
                            }
                        }
                    }
                    Some(_) => {
                        errors.push(format!("扩展 {name} 的 contributes.menus 不是一个对象"))
                    }
                }
                match contributes.get("themes") {
                    None | Some(Value::Null) => {}
                    Some(Value::Array(items)) => {
                        for (index, item) in items.iter().enumerate() {
                            let number = index + 1;
                            let Some(entry) = item.as_object() else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 条 contributes.themes 不是一个对象"
                                ));
                                continue;
                            };
                            let id = entry.get("id").and_then(Value::as_str);
                            let label = entry.get("label").and_then(Value::as_str);
                            let path = entry.get("path").and_then(Value::as_str);
                            match (id, label, path) {
                                (Some(id), Some(label), Some(path))
                                    if !id.trim().is_empty()
                                        && !label.trim().is_empty()
                                        && !path.trim().is_empty() =>
                                {
                                    themes.push(ThemeContribution {
                                        id: id.trim().to_owned(),
                                        label: label.trim().to_owned(),
                                        path: path.trim().to_owned(),
                                    });
                                }
                                _ => errors.push(format!(
                                    "扩展 {name} 的第 {number} 条主题要有 id、label 和 path"
                                )),
                            }
                        }
                    }
                    Some(_) => {
                        errors.push(format!("扩展 {name} 的 contributes.themes 不是一个列表"))
                    }
                }
                match contributes.get("languages") {
                    None | Some(Value::Null) => {}
                    Some(Value::Array(items)) => {
                        for (index, item) in items.iter().enumerate() {
                            let number = index + 1;
                            let Some(entry) = item.as_object() else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 条 contributes.languages 不是一个对象"
                                ));
                                continue;
                            };
                            let id = entry.get("id").and_then(Value::as_str);
                            let extensions = entry.get("extensions").and_then(Value::as_array);
                            match (id, extensions) {
                                (Some(id), Some(extensions))
                                    if !id.trim().is_empty() && !extensions.is_empty() =>
                                {
                                    let mut list: Vec<String> = Vec::new();
                                    for extension in extensions {
                                        let Some(extension) = extension.as_str() else {
                                            errors.push(format!(
                                                "扩展 {name} 的第 {number} 条语言里有一个 extensions 不是字符串"
                                            ));
                                            continue;
                                        };
                                        let extension = extension.trim();
                                        if extension.is_empty() {
                                            continue;
                                        }
                                        let extension = if extension.starts_with('.') {
                                            extension.to_owned()
                                        } else {
                                            format!(".{extension}")
                                        };
                                        if !list.contains(&extension) {
                                            list.push(extension);
                                        }
                                    }
                                    if list.is_empty() {
                                        errors.push(format!(
                                            "扩展 {name} 的第 {number} 条语言没有 extensions"
                                        ));
                                        continue;
                                    }
                                    languages.push(LanguageContribution {
                                        id: id.trim().to_owned(),
                                        label: entry
                                            .get("label")
                                            .and_then(Value::as_str)
                                            .map(str::trim)
                                            .filter(|text| !text.is_empty())
                                            .map(str::to_owned),
                                        extensions: list,
                                        line_comment: entry
                                            .get("lineComment")
                                            .and_then(Value::as_str)
                                            .map(str::trim)
                                            .filter(|text| !text.is_empty())
                                            .map(str::to_owned),
                                        block_comment: read_a_block_comment(entry),
                                        grammar: entry
                                            .get("grammar")
                                            .and_then(Value::as_str)
                                            .map(str::trim)
                                            .filter(|text| !text.is_empty())
                                            .map(str::to_owned),
                                        queries: read_the_query_paths(entry),
                                    });
                                }
                                _ => errors.push(format!(
                                    "扩展 {name} 的第 {number} 条语言要有 id 和 extensions"
                                )),
                            }
                        }
                    }
                    Some(_) => {
                        errors.push(format!("扩展 {name} 的 contributes.languages 不是一个列表"))
                    }
                }
                match contributes.get("snippets") {
                    None | Some(Value::Null) => {}
                    Some(Value::Array(items)) => {
                        for (index, item) in items.iter().enumerate() {
                            let number = index + 1;
                            let Some(entry) = item.as_object() else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 条 contributes.snippets 不是一个对象"
                                ));
                                continue;
                            };
                            let language = entry.get("language").and_then(Value::as_str);
                            let path = entry.get("path").and_then(Value::as_str);
                            match (language, path) {
                                (Some(language), Some(path))
                                    if !language.trim().is_empty() && !path.trim().is_empty() =>
                                {
                                    snippets.push(SnippetContribution {
                                        language: language.trim().to_owned(),
                                        path: path.trim().to_owned(),
                                    });
                                }
                                _ => errors.push(format!(
                                    "扩展 {name} 的第 {number} 条片段要有 language 和 path"
                                )),
                            }
                        }
                    }
                    Some(_) => {
                        errors.push(format!("扩展 {name} 的 contributes.snippets 不是一个列表"))
                    }
                }
                match contributes.get("grammars") {
                    None | Some(Value::Null) => {}
                    Some(Value::Array(items)) => {
                        for (index, item) in items.iter().enumerate() {
                            let number = index + 1;
                            let Some(entry) = item.as_object() else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 条 contributes.grammars 不是一个对象"
                                ));
                                continue;
                            };
                            let language = entry.get("language").and_then(Value::as_str);
                            let path = entry.get("path").and_then(Value::as_str);
                            match (language, path) {
                                (Some(language), Some(path))
                                    if !language.trim().is_empty() && !path.trim().is_empty() =>
                                {
                                    grammars.push(GrammarContribution {
                                        language: language.trim().to_owned(),
                                        path: path.trim().to_owned(),
                                    });
                                }
                                _ => errors.push(format!(
                                    "扩展 {name} 的第 {number} 条语法要有 language 和 path"
                                )),
                            }
                        }
                    }
                    Some(_) => {
                        errors.push(format!("扩展 {name} 的 contributes.grammars 不是一个列表"))
                    }
                }
                match contributes.get("keybindings") {
                    None | Some(Value::Null) => {}
                    Some(Value::Array(items)) => {
                        for (index, item) in items.iter().enumerate() {
                            let number = index + 1;
                            let Some(entry) = item.as_object() else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 条 contributes.keybindings 不是一个对象"
                                ));
                                continue;
                            };
                            let key = entry.get("key").and_then(Value::as_str).map(str::trim);
                            let command = entry.get("command").and_then(Value::as_str).map(str::trim);
                            match (key, command) {
                                (Some(key), Some(command))
                                    if !key.is_empty() && !command.is_empty() =>
                                {
                                    // The condition of a key is read here, so
                                    // that a condition that cannot be read is
                                    // named while the key is still numbered.
                                    // The key itself is kept: a condition that
                                    // cannot be read must not take the key
                                    // with it.
                                    let when = entry
                                        .get("when")
                                        .and_then(Value::as_str)
                                        .map(str::trim)
                                        .filter(|when| !when.is_empty())
                                        .map(str::to_owned);
                                    keybindings.push(KeybindingContribution {
                                        key: key.to_owned(),
                                        command: command.to_owned(),
                                        when,
                                    });
                                }
                                _ => errors.push(format!(
                                    "扩展 {name} 的第 {number} 条键位要有 key 和 command"
                                )),
                            }
                        }
                    }
                    Some(_) => {
                        errors.push(format!(
                            "扩展 {name} 的 contributes.keybindings 不是一个列表"
                        ))
                    }
                }
                match contributes.get("configuration") {
                    None | Some(Value::Null) => {}
                    // VS Code writes a list of groups; one group on its own
                    // is read too, because some manifests write it that way.
                    Some(Value::Object(group)) => {
                        read_the_settings_of_the_group(
                            &name,
                            group,
                            &mut configurations,
                            &mut errors,
                        );
                    }
                    Some(Value::Array(groups)) => {
                        for (index, group) in groups.iter().enumerate() {
                            let number = index + 1;
                            let Some(group) = group.as_object() else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 组 contributes.configuration 不是一个对象"
                                ));
                                continue;
                            };
                            read_the_settings_of_the_group(
                                &name,
                                group,
                                &mut configurations,
                                &mut errors,
                            );
                        }
                    }
                    Some(_) => {
                        errors.push(format!(
                            "扩展 {name} 的 contributes.configuration 不是一个对象，也不是一个列表"
                        ))
                    }
                }
                match contributes.get("debuggers") {
                    None | Some(Value::Null) => {}
                    Some(Value::Array(items)) => {
                        for (index, item) in items.iter().enumerate() {
                            let number = index + 1;
                            let Some(entry) = item.as_object() else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 条 contributes.debuggers 不是一个对象"
                                ));
                                continue;
                            };
                            let kind = entry.get("type").and_then(Value::as_str).map(str::trim);
                            let Some(kind) = kind.filter(|kind| !kind.is_empty()) else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 个调试器要有 type"
                                ));
                                continue;
                            };
                            let label = entry
                                .get("label")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|label| !label.is_empty())
                                .map(str::to_owned)
                                .unwrap_or_else(|| kind.to_owned());
                            let program = entry
                                .get("program")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|program| !program.is_empty())
                                .map(str::to_owned);
                            let runtime = entry
                                .get("runtime")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|runtime| !runtime.is_empty())
                                .map(str::to_owned);
                            let runtime_args = entry
                                .get("runtimeArgs")
                                .and_then(Value::as_array)
                                .map(|items| {
                                    items
                                        .iter()
                                        .filter_map(Value::as_str)
                                        .map(str::trim)
                                        .filter(|argument| !argument.is_empty())
                                        .map(str::to_owned)
                                        .collect()
                                })
                                .unwrap_or_default();
                            // The configurations may be written in the
                            // manifest or in a file of their own: both are
                            // kept, and the editor says which one it has.
                            let initial_configurations = match entry.get("initialConfigurations")
                            {
                                Some(Value::Array(items)) => items.clone(),
                                _ => Vec::new(),
                            };
                            let initial_configurations_file = entry
                                .get("initialConfigurations")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|path| !path.is_empty())
                                .map(str::to_owned);
                            debuggers.push(DebuggerContribution {
                                kind: kind.to_owned(),
                                label,
                                program,
                                runtime,
                                runtime_args,
                                initial_configurations,
                                initial_configurations_file,
                            });
                        }
                    }
                    Some(_) => {
                        errors.push(format!("扩展 {name} 的 contributes.debuggers 不是一个列表"))
                    }
                }
                match contributes.get("languageServers") {
                    None | Some(Value::Null) => {}
                    Some(Value::Array(items)) => {
                        for (index, item) in items.iter().enumerate() {
                            let number = index + 1;
                            let Some(entry) = item.as_object() else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 条 contributes.languageServers 不是一个对象"
                                ));
                                continue;
                            };
                            let id = entry.get("id").and_then(Value::as_str).map(str::trim);
                            let Some(id) = id.filter(|id| !id.is_empty()) else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 个语言服务器要有 id"
                                ));
                                continue;
                            };
                            let program = entry
                                .get("program")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|program| !program.is_empty());
                            let Some(program) = program else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 个语言服务器 {id} 没有说它是哪个程序"
                                ));
                                continue;
                            };
                            let mut languages: Vec<String> = Vec::new();
                            match entry.get("languages") {
                                Some(Value::Array(items)) => {
                                    for language in items {
                                        let Some(language) = language.as_str() else {
                                            errors.push(format!(
                                                "扩展 {name} 的第 {number} 个语言服务器 {id} 的 languages 里有一个不是名字"
                                            ));
                                            continue;
                                        };
                                        let language = language.trim();
                                        if !language.is_empty() && !languages.contains(&language.to_owned()) {
                                            languages.push(language.to_owned());
                                        }
                                    }
                                }
                                Some(Value::String(language)) => {
                                    let language = language.trim();
                                    if !language.is_empty() {
                                        languages.push(language.to_owned());
                                    }
                                }
                                _ => {}
                            }
                            if languages.is_empty() {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 个语言服务器 {id} 没有说是哪些语言的"
                                ));
                                continue;
                            }
                            let args = entry
                                .get("args")
                                .and_then(Value::as_array)
                                .map(|items| {
                                    items
                                        .iter()
                                        .filter_map(Value::as_str)
                                        .map(str::trim)
                                        .filter(|argument| !argument.is_empty())
                                        .map(str::to_owned)
                                        .collect()
                                })
                                .unwrap_or_default();
                            let mut env: Vec<(String, String)> = Vec::new();
                            if let Some(Value::Object(values)) = entry.get("env") {
                                for (key, value) in values {
                                    let Some(value) = value.as_str() else {
                                        errors.push(format!(
                                            "扩展 {name} 的第 {number} 个语言服务器 {id} 的 env 里的 {key} 不是文本"
                                        ));
                                        continue;
                                    };
                                    env.push((key.clone(), value.to_owned()));
                                }
                            }
                            language_servers.push(LanguageServerContribution {
                                id: id.to_owned(),
                                label: entry
                                    .get("label")
                                    .and_then(Value::as_str)
                                    .map(str::trim)
                                    .filter(|label| !label.is_empty())
                                    .map(str::to_owned),
                                languages,
                                program: program.to_owned(),
                                args,
                                env,
                            });
                        }
                    }
                    Some(_) => {
                        errors.push(format!(
                            "扩展 {name} 的 contributes.languageServers 不是一个列表"
                        ))
                    }
                }
                match contributes.get("taskDefinitions") {
                    None | Some(Value::Null) => {}
                    Some(Value::Array(items)) => {
                        for (index, item) in items.iter().enumerate() {
                            let number = index + 1;
                            let Some(entry) = item.as_object() else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 条 contributes.taskDefinitions 不是一个对象"
                                ));
                                continue;
                            };
                            let kind = entry.get("type").and_then(Value::as_str).map(str::trim);
                            let Some(kind) = kind.filter(|kind| !kind.is_empty()) else {
                                errors.push(format!(
                                    "扩展 {name} 的第 {number} 个任务类型要有 type"
                                ));
                                continue;
                            };
                            let properties = entry
                                .get("properties")
                                .and_then(Value::as_object)
                                .map(|table| table.keys().cloned().collect())
                                .unwrap_or_default();
                            let required = entry
                                .get("required")
                                .and_then(Value::as_array)
                                .map(|items| {
                                    items
                                        .iter()
                                        .filter_map(Value::as_str)
                                        .map(str::trim)
                                        .filter(|name| !name.is_empty())
                                        .map(str::to_owned)
                                        .collect()
                                })
                                .unwrap_or_default();
                            task_definitions.push(TaskDefinitionContribution {
                                kind: kind.to_owned(),
                                properties,
                                required,
                            });
                        }
                    }
                    Some(_) => {
                        errors.push(format!(
                            "扩展 {name} 的 contributes.taskDefinitions 不是一个列表"
                        ))
                    }
                }
            }
        }
    }

    if !errors.is_empty() {
        return Loaded {
            manifest: None,
            errors,
        };
    }
    Loaded {
        manifest: Some(Manifest {
            name,
            display_name,
            version,
            publisher,
            description,
            main,
            runtime,
            icon,
            engines,
            activation,
            commands,
            views,
            menus,
            permissions,
            themes,
            languages,
            snippets,
            grammars,
            keybindings,
            configurations,
            debuggers,
            language_servers,
            task_definitions,
        }),
        errors,
    }
}

/// Reads the settings of one group of an extension.
///
/// The shape is the one VS Code uses: the group has a title and a table of
/// settings, and the names of the settings are the keys of that table.
///
/// A group without a table of settings is a group that brings nothing: it is
/// named, and the rest of the groups are still read.
fn read_the_settings_of_the_group(
    name: &str,
    group: &serde_json::Map<String, Value>,
    configurations: &mut Vec<ConfigurationContribution>,
    errors: &mut Vec<String>,
) {
    let title = group
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_owned);
    let Some(properties) = group.get("properties").and_then(Value::as_object) else {
        errors.push(format!("扩展 {name} 的一组设置没有 properties"));
        return;
    };
    let mut settings = Vec::new();
    for (setting_name, schema) in properties {
        let Some(schema) = schema.as_object() else {
            errors.push(format!("扩展 {name} 的设置 {setting_name} 不是一个对象"));
            continue;
        };
        // The kind of a setting that does not say it is a text: that is the
        // kind a person would read it as.
        let kind = schema
            .get("type")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|kind| !kind.is_empty())
            .unwrap_or("string")
            .to_owned();
        let default = schema.get("default").cloned();
        let description = schema
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|description| !description.is_empty())
            .map(str::to_owned);
        let choices = schema
            .get("enum")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        settings.push(SettingContribution {
            name: setting_name.clone(),
            kind,
            default,
            description,
            choices,
        });
    }
    configurations.push(ConfigurationContribution { title, settings });
}

/// Whether a name is the name of a picture file.
///
/// The name of the file says what it is: `.png` and `.svg` are pictures, and
/// anything else is the name of a glyph.
fn is_a_picture(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".png") || name.ends_with(".svg")
}

/// The view a `when` says, when it says one.
///
/// The editor understands **one** form of the condition: `view == <id>`. Any
/// other condition is **refused with the reason**: a menu item that hangs
/// nowhere is a menu item nobody can press. VS Code's condition language is
/// much larger — pretending to understand it would put a button in the wrong
/// place.
fn view_of_the_when(when: &str) -> Option<String> {
    let (left, right) = when.split_once("==")?;
    if left.trim() != "view" {
        return None;
    }
    let view = right.trim();
    if view.is_empty() {
        return None;
    }
    Some(view.to_owned())
}

/// Reads a manifest from a file.
pub fn read(path: &Path) -> Loaded {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            return Loaded {
                manifest: None,
                errors: vec![format!("{} 读不出来：{error}", path.display())],
            };
        }
    };
    let mut loaded = parse(&text);
    if !loaded.errors.is_empty() {
        let name = path.display().to_string();
        loaded.errors = loaded
            .errors
            .into_iter()
            .map(|error| format!("{name}：{error}"))
            .collect();
    }
    loaded
}

/// The text of one field, when it is a string that says something.
fn text_of(object: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// The two tokens that start and end a block of comments.
///
/// The shape is the one VS Code uses: `blockComment: ["/*", "*/"]`. A block
/// that is only started and not ended is a mistake in the manifest, and it is
/// said out loud rather than guessed at.
fn read_a_block_comment(entry: &serde_json::Map<String, Value>) -> Option<(String, String)> {
    let value = entry.get("blockComment")?;
    let items = value.as_array()?;
    if items.len() != 2 {
        return None;
    }
    let begin = items[0].as_str()?.trim();
    let end = items[1].as_str()?.trim();
    if begin.is_empty() || end.is_empty() {
        return None;
    }
    Some((begin.to_owned(), end.to_owned()))
}

/// The files of the queries of a language.
///
/// The shape is the one VS Code uses: `queries: ["highlights.scm"]` — one
/// name or a list of them. A file that is not a string is skipped, and the
/// rest are kept.
fn read_the_query_paths(entry: &serde_json::Map<String, Value>) -> Vec<String> {
    let Some(value) = entry.get("queries") else {
        return Vec::new();
    };
    let items: Vec<&Value> = match value {
        Value::Array(items) => items.iter().collect(),
        one => vec![one],
    };
    items
        .into_iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether the name is one an extension may have.
///
/// The name is used in the id of every command the extension adds, so it is
/// kept to what a command id can hold: small letters, digits, `-`, `_` and
/// `.` — the same shape VS Code asks for.
fn is_a_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || matches!(character, '-' | '_' | '.')
        })
}

/// Whether the version is written as `major.minor.patch`.
fn is_a_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty() && part.chars().all(|character| character.is_ascii_digit())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_manifest() -> &'static str {
        r#"{
            "name": "rust-tools",
            "displayName": "Rust Tools",
            "version": "1.2.0",
            "publisher": "codeweaver",
            "engines": { "codeweaver": ">=0.10.0" },
            "main": "./main.js",
            "activationEvents": ["onCommand:rust-tools.format"],
            "contributes": {
                "commands": [
                    { "command": "rust-tools.format", "title": "格式化 Rust 工程" }
                ]
            }
        }"#
    }

    #[test]
    fn a_manifest_is_read_into_what_the_extension_says() {
        let loaded = parse(a_manifest());
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(manifest.name, "rust-tools");
        assert_eq!(manifest.display_name, "Rust Tools");
        assert_eq!(manifest.version, "1.2.0");
        assert_eq!(manifest.id(), "codeweaver.rust-tools");
        assert_eq!(manifest.engines, ">=0.10.0");
        assert_eq!(manifest.main.as_deref(), Some("./main.js"));
        assert_eq!(manifest.activation, ["onCommand:rust-tools.format"]);
        assert_eq!(manifest.commands.len(), 1);
        assert_eq!(manifest.commands[0].title, "格式化 Rust 工程");
    }

    #[test]
    fn the_icon_of_an_extension_is_read() {
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "icon": "beaker"
            }"#,
        );
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(manifest.icon.as_ref().and_then(Icon::glyph), Some("beaker"));
    }

    #[test]
    fn a_manifest_without_an_icon_has_none() {
        let loaded = parse(a_manifest());
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(manifest.icon, None);
    }

    #[test]
    fn an_icon_that_is_not_a_name_is_refused() {
        // The name of a glyph is a name: a number is a mistake in the
        // manifest, and it is said out loud.
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "icon": 42
            }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(
            loaded.errors.iter().any(|error| error.contains("icon")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn the_permissions_the_extension_asks_for_are_read() {
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "permissions": ["workspace.read", "editor.write"]
            }"#,
        );
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(
            manifest.permissions,
            vec!["workspace.read".to_owned(), "editor.write".to_owned()]
        );
    }

    #[test]
    fn a_permission_the_editor_does_not_have_is_said_out_loud() {
        // The list is asked for: a name the editor has never heard of is a
        // mistake in the manifest, and it is said out loud.
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "permissions": ["filesystem.write"]
            }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(
            loaded
                .errors
                .iter()
                .any(|error| error.contains("filesystem.write")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn the_themes_the_extension_adds_are_read() {
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "contributes": {
                    "themes": [ { "id": "one-dark", "label": "One Dark", "path": "./themes/one-dark.json" } ]
                }
            }"#,
        );
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(manifest.themes.len(), 1);
        assert_eq!(manifest.themes[0].id, "one-dark");
        assert_eq!(manifest.themes[0].label, "One Dark");
        assert_eq!(manifest.themes[0].path, "./themes/one-dark.json");
    }

    #[test]
    fn the_languages_the_extension_adds_are_read() {
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "contributes": {
                    "languages": [ { "id": "rust", "extensions": [".rs", "rs"] } ]
                }
            }"#,
        );
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(manifest.languages.len(), 1);
        assert_eq!(manifest.languages[0].id, "rust");
        // The dot is put in when it is not there, and the same extension is
        // only kept once: the editor counts the extensions of the files with
        // the dot.
        assert_eq!(manifest.languages[0].extensions, vec![".rs".to_owned()]);
    }

    #[test]
    fn the_snippets_and_the_grammars_the_extension_adds_are_read() {
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "contributes": {
                    "snippets": [ { "language": "rust", "path": "./snippets/rust.json" } ],
                    "grammars": [ { "language": "rust", "path": "./grammars/rust.scm" } ]
                }
            }"#,
        );
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(manifest.snippets.len(), 1);
        assert_eq!(manifest.snippets[0].language, "rust");
        assert_eq!(manifest.snippets[0].path, "./snippets/rust.json");
        assert_eq!(manifest.grammars.len(), 1);
        assert_eq!(manifest.grammars[0].language, "rust");
        assert_eq!(manifest.grammars[0].path, "./grammars/rust.scm");
    }

    #[test]
    fn the_keys_the_extension_binds_are_read() {
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "contributes": {
                    "keybindings": [
                        { "key": "ctrl+shift+p", "command": "rust-tools.format" },
                        { "key": "f8", "command": "rust-tools.step", "when": "editorTextFocus" }
                    ]
                }
            }"#,
        );
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(manifest.keybindings.len(), 2);
        assert_eq!(manifest.keybindings[0].key, "ctrl+shift+p");
        assert_eq!(manifest.keybindings[0].command, "rust-tools.format");
        assert_eq!(manifest.keybindings[0].when, None);
        assert_eq!(manifest.keybindings[1].key, "f8");
        assert_eq!(
            manifest.keybindings[1].when.as_deref(),
            Some("editorTextFocus")
        );
    }

    #[test]
    fn the_settings_the_extension_adds_are_read() {
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "contributes": {
                    "configuration": {
                        "title": "Rust Tools",
                        "properties": {
                            "rust-tools.checkOnSave": {
                                "type": "boolean",
                                "default": true,
                                "description": "保存的时候检查"
                            },
                            "rust-tools.mode": {
                                "type": "string",
                                "default": "fast",
                                "enum": [ "fast", "slow" ]
                            }
                        }
                    }
                }
            }"#,
        );
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(manifest.configurations.len(), 1);
        let group = &manifest.configurations[0];
        assert_eq!(group.title.as_deref(), Some("Rust Tools"));
        assert_eq!(group.settings.len(), 2);
        assert_eq!(group.settings[0].name, "rust-tools.checkOnSave");
        assert_eq!(group.settings[0].kind, "boolean");
        assert_eq!(group.settings[0].default, Some(Value::Bool(true)));
        assert_eq!(
            group.settings[0].description.as_deref(),
            Some("保存的时候检查")
        );
        assert_eq!(group.settings[1].kind, "string");
        assert_eq!(group.settings[1].choices.len(), 2);
    }

    #[test]
    fn the_debuggers_the_extension_adds_are_read() {
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "contributes": {
                    "debuggers": [
                        {
                            "type": "rust-tools",
                            "label": "Rust Tools",
                            "program": "./adapter.js",
                            "runtime": "node",
                            "runtimeArgs": [ "--nolazy" ],
                            "initialConfigurations": [ { "name": "跑起来" } ]
                        }
                    ]
                }
            }"#,
        );
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(manifest.debuggers.len(), 1);
        let debugger = &manifest.debuggers[0];
        assert_eq!(debugger.kind, "rust-tools");
        assert_eq!(debugger.label, "Rust Tools");
        assert_eq!(debugger.program.as_deref(), Some("./adapter.js"));
        assert_eq!(debugger.runtime.as_deref(), Some("node"));
        assert_eq!(debugger.runtime_args, vec!["--nolazy".to_owned()]);
        assert_eq!(debugger.initial_configurations.len(), 1);
    }

    #[test]
    fn the_kinds_of_task_the_extension_adds_are_read() {
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "contributes": {
                    "taskDefinitions": [
                        {
                            "type": "rust-tools",
                            "properties": { "program": { "type": "string" } },
                            "required": [ "program" ]
                        }
                    ]
                }
            }"#,
        );
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(manifest.task_definitions.len(), 1);
        assert_eq!(manifest.task_definitions[0].kind, "rust-tools");
        assert_eq!(
            manifest.task_definitions[0].properties,
            vec!["program".to_owned()]
        );
        assert_eq!(
            manifest.task_definitions[0].required,
            vec!["program".to_owned()]
        );
    }

    #[test]
    fn a_contribution_that_is_written_wrong_is_named() {
        // A key without a command is a key that runs nothing: it is named,
        // and the manifest is not whole.
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "contributes": {
                    "keybindings": [ { "key": "ctrl+shift+p" } ]
                }
            }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(
            loaded.errors.iter().any(|error| error.contains("key 和 command")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn a_debugger_without_a_kind_is_named() {
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "contributes": {
                    "debuggers": [ { "label": "Rust Tools" } ]
                }
            }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(
            loaded.errors.iter().any(|error| error.contains("type")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn the_icon_of_an_extension_can_be_a_picture() {
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "icon": "./media/icon.png"
            }"#,
        );
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(
            manifest.icon.as_ref().and_then(Icon::file),
            Some("./media/icon.png")
        );
    }

    #[test]
    fn a_picture_outside_the_folder_of_the_extension_is_refused() {
        let loaded = parse(
            r#"{
                "name": "rust-tools",
                "version": "1.2.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "icon": "C:/icons/one.png"
            }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(
            loaded.errors.iter().any(|error| error.contains("icon")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn a_manifest_without_a_name_says_so() {
        let loaded = parse(r#"{ "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" } }"#);
        assert!(loaded.manifest.is_none());
        assert!(
            loaded.errors.iter().any(|error| error.contains("name")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn a_name_that_is_not_shaped_like_one_is_refused() {
        let loaded = parse(
            r#"{ "name": "Rust Tools", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" } }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(loaded.errors.iter().any(|error| error.contains("name")));
    }

    #[test]
    fn a_version_that_is_not_three_numbers_is_refused() {
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0", "engines": { "codeweaver": ">=0.10.0" } }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(loaded.errors.iter().any(|error| error.contains("version")));
    }

    #[test]
    fn a_manifest_without_an_engine_is_refused() {
        let loaded = parse(r#"{ "name": "one", "version": "1.0.0" }"#);
        assert!(loaded.manifest.is_none());
        assert!(
            loaded
                .errors
                .iter()
                .any(|error| error.contains("engines.codeweaver")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn a_main_that_is_not_inside_the_folder_is_refused() {
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" }, "main": "C:/somewhere/main.js" }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(loaded.errors.iter().any(|error| error.contains("相对路径")));
    }

    #[test]
    fn a_command_without_a_title_is_named_and_the_manifest_is_not_whole() {
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" },
                 "contributes": { "commands": [{ "command": "one.go" }] } }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(loaded.errors.iter().any(|error| error.contains("command")));
    }

    #[test]
    fn the_same_command_twice_is_named() {
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" },
                 "contributes": { "commands": [
                    { "command": "one.go", "title": "go" },
                    { "command": "one.go", "title": "go again" }
                 ] } }"#,
        );
        assert!(
            loaded.manifest.is_none(),
            "a manifest with a mistake is not used"
        );
        assert!(loaded.errors.iter().any(|error| error.contains("两遍")));
    }

    #[test]
    fn an_extension_without_a_program_is_read() {
        // An extension that only says what it contributes is a manifest, not
        // a program: it is read and listed, and the editor says it cannot be
        // started yet.
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" } }"#,
        );
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        assert!(loaded.manifest.expect("it is read").main.is_none());
    }

    #[test]
    fn a_file_that_is_not_json_says_so() {
        let loaded = parse("{ not json");
        assert!(loaded.manifest.is_none());
        assert!(loaded.errors[0].contains("读不出来"));
    }

    #[test]
    fn a_manifest_without_a_publisher_is_known_by_its_name() {
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" } }"#,
        );
        assert_eq!(loaded.manifest.expect("it is read").id(), "one");
    }

    /// A manifest with one view in the side bar.
    fn a_manifest_with_a_view() -> &'static str {
        r#"{
            "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" },
            "contributes": {
                "views": { "sidebar": [ { "id": "one.panel", "name": "我的面板" } ] }
            }
        }"#
    }

    #[test]
    fn a_view_is_read_out_of_the_manifest() {
        let loaded = parse(a_manifest_with_a_view());
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(manifest.views.len(), 1);
        assert_eq!(manifest.views[0].id, "one.panel");
        assert_eq!(manifest.views[0].name, "我的面板");
    }

    #[test]
    fn a_view_in_a_container_that_is_not_there_is_named() {
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" },
                 "contributes": {
                    "views": { "nowhere": [ { "id": "one.panel", "name": "我的面板" } ] }
                 } }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(
            loaded.errors.iter().any(|error| error.contains("nowhere")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn a_view_without_a_name_is_named() {
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" },
                 "contributes": {
                    "views": { "sidebar": [ { "id": "one.panel" } ] }
                 } }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(
            loaded
                .errors
                .iter()
                .any(|error| error.contains("id 和 name")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn the_same_view_twice_is_named() {
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" },
                 "contributes": {
                    "views": { "sidebar": [
                        { "id": "one.panel", "name": "一" },
                        { "id": "one.panel", "name": "二" }
                    ] }
                 } }"#,
        );
        assert!(
            loaded.manifest.is_none(),
            "a manifest with a mistake is not used"
        );
        assert!(
            loaded.errors.iter().any(|error| error.contains("两遍")),
            "got {:?}",
            loaded.errors
        );
    }

    /// A manifest with one entry in the menu of a view.
    fn a_manifest_with_a_menu_entry() -> &'static str {
        r#"{
            "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" },
            "contributes": {
                "menus": { "view/title": [
                    { "command": "one.go", "when": "view == one.panel" }
                ] }
            }
        }"#
    }

    #[test]
    fn a_menu_entry_is_read_out_of_the_manifest() {
        let loaded = parse(a_manifest_with_a_menu_entry());
        assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
        let manifest = loaded.manifest.expect("the manifest is whole");
        assert_eq!(manifest.menus.len(), 1);
        assert_eq!(manifest.menus[0].command, "one.go");
        assert_eq!(manifest.menus[0].view, "one.panel");
    }

    #[test]
    fn a_menu_that_is_not_there_is_named() {
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" },
                 "contributes": {
                    "menus": { "editor/context": [
                        { "command": "one.go", "when": "view == one.panel" }
                    ] }
                 } }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(
            loaded
                .errors
                .iter()
                .any(|error| error.contains("editor/context")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn a_menu_entry_without_a_command_is_named() {
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" },
                 "contributes": {
                    "menus": { "view/title": [ { "when": "view == one.panel" } ] }
                 } }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(
            loaded.errors.iter().any(|error| error.contains("command")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn a_menu_entry_without_a_condition_is_named() {
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" },
                 "contributes": {
                    "menus": { "view/title": [ { "command": "one.go" } ] }
                 } }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(
            loaded.errors.iter().any(|error| error.contains("when")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn a_condition_that_is_not_understood_is_quoted_back() {
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" },
                 "contributes": {
                    "menus": { "view/title": [
                        { "command": "one.go", "when": "editorLangId == rust" }
                    ] }
                 } }"#,
        );
        assert!(loaded.manifest.is_none());
        // The condition is quoted back: the person who wrote it has to see
        // what the editor could not understand.
        assert!(
            loaded
                .errors
                .iter()
                .any(|error| error.contains("editorLangId == rust")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn an_extension_that_asks_for_another_editor_is_refused() {
        // The contract is only a contract when it is checked: an extension
        // that asks for an editor that does not exist is not installed.
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": ">=99.0.0" } }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(
            loaded.errors.iter().any(|error| error.contains(">=99.0.0")),
            "got {:?}",
            loaded.errors
        );
    }

    #[test]
    fn an_extension_whose_constraint_cannot_be_read_is_refused() {
        let loaded = parse(
            r#"{ "name": "one", "version": "1.0.0", "engines": { "codeweaver": "not a version" } }"#,
        );
        assert!(loaded.manifest.is_none());
        assert!(
            loaded
                .errors
                .iter()
                .any(|error| error.contains("engines.codeweaver")),
            "got {:?}",
            loaded.errors
        );
    }
}
