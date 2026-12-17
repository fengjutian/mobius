pub mod extension_host {
    //! The extensions of the editor: their commands, and the host that runs them.
    //!
    //! An extension is a program of its own. The editor does not run it: it
    //! starts a **host** — a program of its own — and the host runs the
    //! extensions. The conversation is JSON-RPC, one message per line, and it
    //! lives in the crate `mobius-extension-host`; the session of that
    //! conversation lives there too.
    //!
    //! What is left here is the part that is about the editor: **which command
    //! belongs to which extension**, and **which of them can be run at all**.
    //!
    //! It knows nothing about a window. It says what the host said, and the
    //! window decides where that goes: a message for the person goes to the
    //! status bar, a line of the host's log goes to the developer panel. That
    //! split is what makes the rules of this file testable without a screen.
    //!
    //! The rules it holds:
    //!
    //! * **A command belongs to its extension.** The group of the command in the
    //!   palette is the name of the extension, not one of the editor's own.
    //! * **An extension that is switched off has no commands.** It is not given
    //!   to the host either.
    //! * **An extension without a program has commands, but they cannot run.**
    //!   They are listed, and pressing one says why, rather than doing nothing.
    //! * **The host is asked to load an extension before its command runs.** The
    //!   loading is the host's business — only it knows which file to load — so
    //!   the editor asks for it and waits for the answer.

    use std::collections::BTreeSet;
    use std::env;
    use std::path::{Path, PathBuf};

    use mobius_dap::AdapterConfig;
    use mobius_editor_core::Editor;
    use mobius_extension_host::protocol::ExtensionSpec;
    use mobius_extensions::Installed;
    use mobius_text::{Buffer, TextOffset};
    use serde_json::Value;

    use crate::extension_box::ExtensionItem;

    pub use mobius_extension_host::{
        Deactivation, Host, HostEvent, HostSession, LoadedExtension, Subject, WasmLimits,
    };

    /// The methods that make the editor **do** something, rather than answer.
    ///
    /// The ones that only ask are answered by [`answer_of`]; the ones that
    /// change something are done by the window, because they touch the text of
    /// the file that is open or the files on the disk.
    pub fn is_a_change(method: &str) -> bool {
        matches!(
            method,
            "editor/replaceSelection"
                | "editor/setSelection"
                | "workspace/writeFile"
                | "workspace/editFile"
                | "view/setItems"
        )
    }

    /// One change of the text of a file, as an extension says it.
    ///
    /// The places are counted the way the editor counts them: **the line and the
    /// column both start at one**, and the column counts **characters**, not
    /// bytes.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TextEdit {
        /// The line the change starts at, counted from one.
        pub start_line: usize,
        /// The column the change starts at, counted from one.
        pub start_column: usize,
        /// The line the change ends at, counted from one.
        pub end_line: usize,
        /// The column the change ends at, counted from one.
        pub end_column: usize,
        /// The text that goes there.
        pub text: String,
    }

    /// Reads the changes of a file out of what the host asked for.
    ///
    /// A host that asks for something that is not a change is **refused with the
    /// reason**: a host that waits for ever is a host the person has to restart.
    pub fn edits_from(params: &Value) -> Result<Vec<TextEdit>, String> {
        let Some(items) = params.get("edits").and_then(Value::as_array) else {
            return Err("要改一个文件，得说清改哪儿：edits 不是一个列表".to_owned());
        };
        let mut edits = Vec::with_capacity(items.len());
        for (index, item) in items.iter().enumerate() {
            let number = index + 1;
            let line = |key: &str| -> Result<usize, String> {
                item.get(key)
                    .and_then(Value::as_u64)
                    .map(|value| value as usize)
                    .ok_or_else(|| format!("第 {number} 处改动没有 {key}"))
            };
            let text = item
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("第 {number} 处改动没有 text"));
            let start_line = line("startLine")?;
            let start_column = line("startColumn")?;
            let end_line = line("endLine")?;
            let end_column = line("endColumn")?;
            edits.push(TextEdit {
                start_line,
                start_column,
                end_line,
                end_column,
                text: text?.to_owned(),
            });
        }
        Ok(edits)
    }

    /// The changes as ranges of the text of the file.
    ///
    /// The places are turned into offsets **against the text as it is now**: a
    /// change that points outside the file is **refused with the reason**, the
    /// same way `offset_of` refuses a line that is not there.
    pub fn edits_of(
        buffer: &Buffer,
        edits: &[TextEdit],
    ) -> Result<Vec<(std::ops::Range<TextOffset>, String)>, String> {
        let mut changes = Vec::with_capacity(edits.len());
        for (index, edit) in edits.iter().enumerate() {
            let number = index + 1;
            let start = offset_of(buffer, edit.start_line, edit.start_column)
                .map_err(|reason| format!("第 {number} 处改动的起点：{reason}"))?;
            let end = offset_of(buffer, edit.end_line, edit.end_column)
                .map_err(|reason| format!("第 {number} 处改动的终点：{reason}"))?;
            if end < start {
                return Err(format!("第 {number} 处改动的终点在起点之前"));
            }
            changes.push((start..end, edit.text.clone()));
        }
        Ok(changes)
    }

    /// The place of a caret, in the way a person says it: the line and the
    /// column, both counted from one.
    ///
    /// The column counts **characters**, not bytes: a line of Chinese has one
    /// column per character, and the person who reads it does not know about
    /// bytes.
    pub fn offset_of(buffer: &Buffer, line: usize, column: usize) -> Result<TextOffset, String> {
        let lines = buffer.line_count();
        if line == 0 {
            return Err("行号从 1 起算".to_owned());
        }
        if line > lines {
            return Err(format!("这个文件只有 {lines} 行，没有第 {line} 行"));
        }
        let range = buffer.line_range(line - 1);
        let text = buffer.line_text(line - 1);
        let characters = text.chars().count();
        if column == 0 {
            return Err("列号从 1 起算".to_owned());
        }
        if column > characters + 1 {
            return Err(format!(
                "第 {line} 行只有 {characters} 个字，没有第 {column} 列"
            ));
        }
        // The column is a place between the characters: the first column is
        // before the first character, the last one is after the last.
        let bytes: usize = text.chars().take(column - 1).map(char::len_utf8).sum();
        Ok(TextOffset(range.start.0 + bytes))
    }

    /// Replaces the selection of the file that is open with `text`.
    ///
    /// The change is **one transaction**: the user undoes the whole thing with
    /// one undo. There is no selection? Then the text goes in at the caret.
    pub fn replace_selection(editor: &mut Editor, text: &str) -> Result<(), String> {
        editor
            .insert(text)
            .map_err(|error| format!("文本写不进去：{error}"))
    }

    /// Moves the caret to the line and the column.
    pub fn set_selection(editor: &mut Editor, line: usize, column: usize) -> Result<(), String> {
        let offset = offset_of(editor.buffer(), line, column)?;
        editor.select_range(offset, offset);
        Ok(())
    }

    /// What the editor can answer when the host asks.
    ///
    /// The host asks the editor for the things the editor knows and the host
    /// cannot: the roots of the workspace, the text of a file, the file that is
    /// open now. This is what the editor has to answer with, and nothing else.
    pub struct Answers<'a> {
        /// The roots of the workspace.
        pub roots: &'a [PathBuf],
        /// Reads a file: its text, or why it cannot be read.
        pub read: &'a dyn Fn(&Path) -> Result<String, String>,
        /// The file that is open now, with its text, when there is one.
        pub active: Option<(&'a Path, &'a str)>,
    }

    /// The answer of the editor to a question of the host.
    ///
    /// A question that cannot be answered is **refused with the reason**: a host
    /// that waits for ever is a host the person has to restart. A file that
    /// cannot be read is **not** an empty file — the extension has to be able to
    /// tell the two apart.
    pub fn answer_of(answers: &Answers<'_>, method: &str, params: &Value) -> Result<Value, String> {
        match method {
            "workspace/workspaceFolders" => {
                let folders: Vec<String> = answers
                    .roots
                    .iter()
                    .map(|root| root.display().to_string())
                    .collect();
                Ok(serde_json::json!({ "folders": folders }))
            }
            "workspace/readFile" => {
                let path = params
                    .get("path")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let text = (answers.read)(Path::new(path))?;
                Ok(serde_json::json!({ "path": path, "text": text }))
            }
            "editor/activeFile" => match answers.active {
                Some((path, text)) => Ok(serde_json::json!({
                    "path": path.display().to_string(),
                    "text": text,
                })),
                None => Ok(Value::Null),
            },
            other => Err(format!("编辑器没有这个方法：{other}")),
        }
    }

    /// One command an extension adds to the editor.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ExtensionCommand {
        /// The id of the command: `publisher.name.something`.
        pub id: String,
        /// The name the person reads in the command palette.
        pub title: String,
        /// The name of the extension it belongs to: the group in the palette.
        pub extension: String,
        /// The id of the extension it belongs to.
        pub extension_id: String,
        /// Whether the extension has a program that can run the command.
        pub runnable: bool,
    }

    /// The commands of the extensions that are switched on.
    ///
    /// An extension that is off has no commands at all: it is not in the list, so
    /// its commands are not in the command table either. An extension without a
    /// program **is** in the list, marked as one that cannot run — a command that
    /// is not there cannot be pressed and explained either.
    pub fn commands_of(extensions: &[Installed]) -> Vec<ExtensionCommand> {
        let mut commands = Vec::new();
        for installed in extensions.iter().filter(|one| one.enabled) {
            let extension_id = installed.manifest.id();
            let runnable = installed.manifest.main.is_some();
            for contribution in &installed.manifest.commands {
                commands.push(ExtensionCommand {
                    id: contribution.command.clone(),
                    title: contribution.title.clone(),
                    extension: installed.manifest.display_name.clone(),
                    extension_id: extension_id.clone(),
                    runnable,
                });
            }
        }
        commands
    }

    /// One view an extension adds to the side bar.
    ///
    /// A view is a piece of the side bar that belongs to the extension: the
    /// extension puts its own rows in it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ExtensionView {
        /// The id of the view: `publisher.name.something`.
        pub id: String,
        /// The name the person reads above it.
        pub name: String,
        /// The id of the extension it belongs to.
        pub extension_id: String,
        /// The name of the extension it belongs to.
        pub extension: String,
        /// The icon of the extension, when it has one.
        ///
        /// It is the name of a glyph of the editor's icon font. The view is
        /// drawn with it on the activity bar, so that a person can tell whose
        /// view they are looking at.
        pub icon: Option<String>,
        /// The picture of the extension, when it has one.
        ///
        /// It is a picture file (`.png`, `.svg`) in the folder of the extension:
        /// the editor draws it on the activity bar in the place of the glyph.
        pub picture: Option<PathBuf>,
    }

    /// The views the extensions add, and what was refused.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Views {
        /// The views, in the order they are shown.
        pub views: Vec<ExtensionView>,
        /// What was refused, one line per mistake.
        pub refusals: Vec<String>,
    }

    /// The views the extensions that are switched on add to the side bar.
    ///
    /// Three rules, and every one of them is said out loud:
    ///
    /// * **An extension that is off has no view.** It is not in the list, so the
    ///   side bar does not show it.
    /// * **An extension without a program has no view.** Nothing could put rows
    ///   in it, and a view that is always empty is worse than no view at all.
    /// * **A view id belongs to one extension.** The one that comes first wins,
    ///   and the other one is told why it did not get one.
    pub fn views_of(extensions: &[Installed]) -> Views {
        let mut views = Views::default();
        let mut taken: BTreeSet<String> = BTreeSet::new();
        for installed in extensions.iter().filter(|one| one.enabled) {
            let extension_id = installed.manifest.id();
            let extension = installed.manifest.display_name.clone();
            if installed.manifest.main.is_none() {
                for view in &installed.manifest.views {
                    views.refusals.push(format!(
                        "扩展 {extension} 的视图 {} 没有程序，放不出东西来",
                        view.id
                    ));
                }
                continue;
            }
            // The icon of the extension is either the name of a glyph of the icon
            // font, or a picture file in the folder of the extension. A name that
            // the font does not have is **said out loud**, and the view is drawn
            // with the icon of the extensions instead: a view without an icon is
            // better than a view with the wrong one. A picture that is not in the
            // folder of the extension is not the extension's own picture, and it
            // is refused the same way.
            let (icon, picture) = match installed.manifest.icon.as_ref() {
                Some(mobius_extensions::Icon::Glyph(name)) => {
                    if crate::icons::codepoint_of_name(name).is_none() {
                        views.refusals.push(format!(
                            "扩展 {extension} 的图标 {name} 图标字体里没有：它的视图画的是扩展的图标"
                        ));
                        (None, None)
                    } else {
                        (Some(name.clone()), None)
                    }
                }
                Some(mobius_extensions::Icon::File(path)) => {
                    match crate::extension_contrib::inside_the_folder(&installed.folder, path) {
                        Some(picture) => (None, Some(picture)),
                        None => {
                            views.refusals.push(format!(
                                "扩展 {extension} 的图标 {path} 不在扩展的文件夹里：它的视图画的是扩展的图标"
                            ));
                            (None, None)
                        }
                    }
                }
                None => (None, None),
            };
            for view in &installed.manifest.views {
                if !taken.insert(view.id.clone()) {
                    views.refusals.push(format!(
                        "扩展 {extension} 的视图 {} 跟别人的重了，没装上",
                        view.id
                    ));
                    continue;
                }
                views.views.push(ExtensionView {
                    id: view.id.clone(),
                    name: view.name.clone(),
                    extension_id: extension_id.clone(),
                    extension: extension.clone(),
                    icon: icon.clone(),
                    picture: picture.clone(),
                });
            }
        }
        views
    }

    /// One key an extension binds to one of its commands.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ExtensionKeybinding {
        /// The key, written the way a person writes it: `ctrl+shift+p`.
        pub key: String,
        /// The id of the command that the key runs.
        pub command: String,
        /// When the key does its command, when the extension says so.
        pub when: Option<String>,
        /// The name of the extension it belongs to.
        pub extension: String,
    }

    /// The keys the extensions bind to their commands.
    ///
    /// An extension that is switched off has no keys: it is not in the list, so
    /// its keys are not in the command table either.
    pub fn keybindings_of(extensions: &[Installed]) -> Vec<ExtensionKeybinding> {
        let mut keybindings = Vec::new();
        for installed in extensions.iter().filter(|one| one.enabled) {
            let extension = installed.manifest.display_name.clone();
            for binding in &installed.manifest.keybindings {
                keybindings.push(ExtensionKeybinding {
                    key: binding.key.clone(),
                    command: binding.command.clone(),
                    when: binding.when.clone(),
                    extension: extension.clone(),
                });
            }
        }
        keybindings
    }

    /// One setting an extension brings.
    #[derive(Clone, Debug, PartialEq)]
    pub struct ExtensionSetting {
        /// The name of the setting, the way VS Code names it.
        pub name: String,
        /// The kind of the setting: `boolean`, `string`, `number`, `array`,
        /// `object`.
        pub kind: String,
        /// The value the setting has when nothing says otherwise.
        pub default: Option<Value>,
        /// What the setting does, in the words of the extension.
        pub description: Option<String>,
        /// The values the setting may take, when the extension says so.
        pub choices: Vec<Value>,
        /// The name of the extension it belongs to.
        pub extension: String,
    }

    /// The settings the extensions bring, and what was refused.
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct Settings {
        /// The settings, in the order they are shown.
        pub settings: Vec<ExtensionSetting>,
        /// What was refused, one line per mistake.
        pub refusals: Vec<String>,
    }

    /// The settings the extensions that are switched on bring.
    ///
    /// A name of a setting belongs to **one** extension: the one that comes first
    /// wins, and the other one is told why it did not get one. Two extensions
    /// that write one name would fight over the value of one setting, and the
    /// person would not know whose value is in force.
    pub fn settings_of(extensions: &[Installed]) -> Settings {
        let mut settings = Settings::default();
        let mut taken: BTreeSet<String> = BTreeSet::new();
        for installed in extensions.iter().filter(|one| one.enabled) {
            let extension = installed.manifest.display_name.clone();
            for group in &installed.manifest.configurations {
                for setting in &group.settings {
                    if !taken.insert(setting.name.clone()) {
                        settings.refusals.push(format!(
                            "扩展 {extension} 的设置 {} 跟别人的重了，没装上",
                            setting.name
                        ));
                        continue;
                    }
                    settings.settings.push(ExtensionSetting {
                        name: setting.name.clone(),
                        kind: setting.kind.clone(),
                        default: setting.default.clone(),
                        description: setting.description.clone(),
                        choices: setting.choices.clone(),
                        extension: extension.clone(),
                    });
                }
            }
        }
        settings
    }

    /// One debugger an extension brings.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ExtensionDebugger {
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
        /// The folder of the extension: the program of the adapter is in it.
        pub folder: PathBuf,
        /// The name of the extension it belongs to.
        pub extension: String,
    }

    impl ExtensionDebugger {
        /// The adapter of the debugger: the program to run, and its arguments.
        ///
        /// The program of the adapter is in the folder of the extension. When the
        /// extension says that the adapter runs in another program (node, for
        /// instance), that program is the one that is started and the adapter is
        /// its first argument — the way VS Code starts it too.
        pub fn the_adapter(&self) -> AdapterConfig {
            let program = self.the_program_of_the_adapter();
            match self.runtime.as_deref() {
                Some(runtime) => {
                    let mut args = self.runtime_args.clone();
                    args.push(program.to_string_lossy().to_string());
                    AdapterConfig::new(runtime.to_owned(), args)
                }
                None => AdapterConfig::new(
                    program.to_string_lossy().to_string(),
                    self.runtime_args.clone(),
                ),
            }
        }

        /// The program of the adapter, in the folder of the extension.
        ///
        /// The path is as the extension writes it: `./adapter.js` is the adapter
        /// of the extension, and it is in its folder.
        fn the_program_of_the_adapter(&self) -> PathBuf {
            let Some(program) = self.program.as_deref() else {
                return self.folder.clone();
            };
            self.folder.join(program.trim_start_matches("./"))
        }
    }

    /// The debuggers the extensions bring, and what was refused.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Debuggers {
        /// The debuggers, in the order they are shown.
        pub debuggers: Vec<ExtensionDebugger>,
        /// What was refused, one line per mistake.
        pub refusals: Vec<String>,
    }

    /// The debuggers the extensions that are switched on bring.
    ///
    /// Two rules, and both are said out loud:
    ///
    /// * **A debugger without a program is not one.** There is nothing to start:
    ///   the adapter of the extension is a file in its folder.
    /// * **A kind of debugger belongs to one extension.** The one that comes
    ///   first wins: a configuration in `launch.json` names the kind, and only
    ///   one adapter may answer to that name.
    pub fn debuggers_of(extensions: &[Installed]) -> Debuggers {
        let mut debuggers = Debuggers::default();
        let mut taken: BTreeSet<String> = BTreeSet::new();
        for installed in extensions.iter().filter(|one| one.enabled) {
            let extension = installed.manifest.display_name.clone();
            for debugger in &installed.manifest.debuggers {
                if debugger.program.is_none() {
                    debuggers.refusals.push(format!(
                        "扩展 {extension} 的调试器 {} 没有程序，启动不了",
                        debugger.kind
                    ));
                    continue;
                }
                if !taken.insert(debugger.kind.clone()) {
                    debuggers.refusals.push(format!(
                        "扩展 {extension} 的调试器 {} 跟别人的重了，没装上",
                        debugger.kind
                    ));
                    continue;
                }
                debuggers.debuggers.push(ExtensionDebugger {
                    kind: debugger.kind.clone(),
                    label: debugger.label.clone(),
                    program: debugger.program.clone(),
                    runtime: debugger.runtime.clone(),
                    runtime_args: debugger.runtime_args.clone(),
                    folder: installed.folder.clone(),
                    extension: extension.clone(),
                });
            }
        }
        debuggers
    }

    /// One kind of task an extension brings.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ExtensionTaskDefinition {
        /// The kind of the task: `npm`, `cargo`. It is the `type` that a task in
        /// `tasks.json` names.
        pub kind: String,
        /// The names of the properties a task of this kind may have.
        pub properties: Vec<String>,
        /// The names of the properties a task of this kind must have.
        pub required: Vec<String>,
        /// The name of the extension it belongs to.
        pub extension: String,
    }

    /// The kinds of task the extensions bring, and what was refused.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct TaskDefinitions {
        /// The kinds of task, in the order they are shown.
        pub definitions: Vec<ExtensionTaskDefinition>,
        /// What was refused, one line per mistake.
        pub refusals: Vec<String>,
    }

    /// The kinds of task the extensions that are switched on bring.
    ///
    /// A kind of task belongs to one extension: the one that comes first wins,
    /// and the other one is told why it did not get one. A task in `tasks.json`
    /// names the kind, and only one extension may answer to that name.
    pub fn task_definitions_of(extensions: &[Installed]) -> TaskDefinitions {
        let mut definitions = TaskDefinitions::default();
        let mut taken: BTreeSet<String> = BTreeSet::new();
        for installed in extensions.iter().filter(|one| one.enabled) {
            let extension = installed.manifest.display_name.clone();
            for definition in &installed.manifest.task_definitions {
                if !taken.insert(definition.kind.clone()) {
                    definitions.refusals.push(format!(
                        "扩展 {extension} 的任务类型 {} 跟别人的重了，没装上",
                        definition.kind
                    ));
                    continue;
                }
                definitions.definitions.push(ExtensionTaskDefinition {
                    kind: definition.kind.clone(),
                    properties: definition.properties.clone(),
                    required: definition.required.clone(),
                    extension: extension.clone(),
                });
            }
        }
        definitions
    }

    /// One button an extension puts in the title bar of a view.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct MenuButton {
        /// The id of the view whose title bar the button is in.
        pub view: String,
        /// The text of the button: the title of the command it runs.
        pub title: String,
        /// The command the button runs.
        pub command: String,
        /// The id of the extension it belongs to.
        pub extension_id: String,
    }

    /// The buttons the extensions add, and what was refused.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct MenuButtons {
        /// The buttons, in the order they are shown.
        pub buttons: Vec<MenuButton>,
        /// What was refused, one line per mistake.
        pub refusals: Vec<String>,
    }

    /// The buttons the extensions put in the title bars of their views.
    ///
    /// Three rules, and every one of them is said out loud:
    ///
    /// * **An extension that is off has no buttons.** It is not in the list, so
    ///   its buttons are not in the title bar.
    /// * **A command that is not the extension's own is refused.** A button that
    ///   runs somebody else's command is a button the person cannot account for.
    /// * **A view that is not the extension's own is refused.** An extension does
    ///   not put buttons on somebody else's view.
    pub fn menu_buttons_of(extensions: &[Installed]) -> MenuButtons {
        let mut buttons = MenuButtons::default();
        for installed in extensions.iter().filter(|one| one.enabled) {
            let extension_id = installed.manifest.id();
            let extension = installed.manifest.display_name.clone();
            for entry in &installed.manifest.menus {
                let Some(command) = installed
                    .manifest
                    .commands
                    .iter()
                    .find(|command| command.command == entry.command)
                else {
                    buttons.refusals.push(format!(
                        "扩展 {extension} 的菜单项要跑命令 {}，那不是它的命令",
                        entry.command
                    ));
                    continue;
                };
                if !installed
                    .manifest
                    .views
                    .iter()
                    .any(|view| view.id == entry.view)
                {
                    buttons.refusals.push(format!(
                        "扩展 {extension} 的菜单项要挂在视图 {} 上，那不是它的视图",
                        entry.view
                    ));
                    continue;
                }
                buttons.buttons.push(MenuButton {
                    view: entry.view.clone(),
                    title: command.title.clone(),
                    command: entry.command.clone(),
                    extension_id: extension_id.clone(),
                });
            }
        }
        buttons
    }

    /// One row of a view.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ViewItem {
        /// What the row says.
        pub title: String,
        /// What is written on the right of it.
        pub detail: String,
        /// The command that runs when the row is clicked.
        pub command: Option<String>,
    }

    /// Reads the view the host wants to fill out of what it asked for.
    pub fn view_id_from(params: &Value) -> Result<String, String> {
        let view = params
            .get("view")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|view| !view.is_empty())
            .ok_or_else(|| "要往视图里放东西，得说清是哪个视图：view 不是它的 id".to_owned())?;
        Ok(view.to_owned())
    }

    /// Reads the rows of a view out of what the host asked for.
    ///
    /// A host that asks for something that is not a row is **refused with the
    /// reason**: a host that waits for ever is a host the person has to restart.
    pub fn view_items_from(params: &Value) -> Result<Vec<ViewItem>, String> {
        let Some(items) = params.get("items").and_then(Value::as_array) else {
            return Err("要往视图里放东西，得说清放什么：items 不是一个列表".to_owned());
        };
        let mut rows = Vec::with_capacity(items.len());
        for (index, item) in items.iter().enumerate() {
            let number = index + 1;
            let Some(entry) = item.as_object() else {
                return Err(format!("第 {number} 行不是一个东西"));
            };
            let Some(title) = entry
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|title| !title.is_empty())
            else {
                return Err(format!("第 {number} 行没有 title"));
            };
            let detail = entry
                .get("detail")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let command = entry
                .get("command")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|command| !command.is_empty())
                .map(str::to_owned);
            rows.push(ViewItem {
                title: title.to_owned(),
                detail,
                command,
            });
        }
        Ok(rows)
    }

    /// The extensions the host is told about.
    ///
    /// An extension that is off is not told about, and neither is one without a
    /// program: there is nothing for the host to load.
    pub fn specs_of(extensions: &[Installed]) -> Vec<ExtensionSpec> {
        extensions
            .iter()
            .filter(|installed| installed.enabled)
            .filter_map(|installed| {
                let main = installed.manifest.main.clone()?;
                Some(ExtensionSpec {
                    id: installed.manifest.id(),
                    folder: installed.folder.display().to_string(),
                    main,
                    activation: installed.manifest.activation.clone(),
                    permissions: installed.manifest.permissions.clone(),
                })
            })
            .collect()
    }

    /// The extension a command belongs to, in the shape the host wants.
    pub fn loaded_of(extensions: &[Installed], extension_id: &str) -> Option<LoadedExtension> {
        let installed = extensions
            .iter()
            .find(|one| one.manifest.id() == extension_id)?;
        let main = installed.manifest.main.clone()?;
        Some(LoadedExtension {
            id: installed.manifest.id(),
            folder: installed.folder.display().to_string(),
            main,
        })
    }

    /// Installs the extension in `source` into the extensions folder.
    ///
    /// `source` is either a **folder** with an extension in it, or a **zip
    /// package** that holds one: what is given decides what it is, and a path
    /// that is neither is said so.
    ///
    /// The extensions that are installed already are known: an extension whose
    /// **id** is the same is not installed a second time — the id is what an
    /// extension is, and the folder it lives in may be written in any way.
    pub fn install_into(
        source: &Path,
        folder: &Path,
        known: &[Installed],
    ) -> Result<Installed, String> {
        if source.is_dir() {
            return mobius_extensions::install(source, folder, known);
        }
        if source.is_file() {
            return mobius_extensions::install_from_zip(source, folder, known);
        }
        Err(format!(
            "{} 不是一个文件夹，也不是一个 zip 包：装不了",
            source.display()
        ))
    }

    /// Takes an extension away.
    ///
    /// Only an extension that is in the extensions folder of the user may go: an
    /// extension of the project is the person's own source, and deleting it would
    /// be a surprise.
    pub fn remove_from(installed: &Installed, user_folder: &Path) -> Result<(), String> {
        mobius_extensions::uninstall(installed, user_folder)
    }

    /// The extensions that are installed, as the box that asks which one goes
    /// shows them.
    ///
    /// Whether one of them may be taken away is decided **here**: only an
    /// extension that is in the extensions folder of the user may go. The one of
    /// the project is the person's own source — it stays, and the box says so.
    pub fn removable_of(
        extensions: &[Installed],
        user_folder: Option<&Path>,
    ) -> Vec<ExtensionItem> {
        extensions
            .iter()
            .map(|installed| ExtensionItem {
                id: installed.manifest.id(),
                name: installed.manifest.display_name.clone(),
                version: installed.manifest.version.clone(),
                folder: installed.folder.clone(),
                removable: user_folder
                    .is_some_and(|folder| mobius_extensions::is_in(&installed.folder, folder)),
            })
            .collect()
    }

    /// The program of the host, and its arguments.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct HostProgram {
        /// The program that is started.
        pub program: String,
        /// The arguments it is started with.
        pub args: Vec<String>,
    }

    impl HostProgram {
        /// Reads the host program from the environment.
        ///
        /// `CODEWEAVER_EXTENSION_HOST` names the program and
        /// `CODEWEAVER_EXTENSION_HOST_ARGS` holds its arguments, separated by
        /// spaces. Without the first one there is no host: the editor says so
        /// when a command is pressed.
        pub fn from_env() -> Option<Self> {
            let program = env::var("CODEWEAVER_EXTENSION_HOST").ok()?;
            let args = env::var("CODEWEAVER_EXTENSION_HOST_ARGS")
                .unwrap_or_default()
                .split_whitespace()
                .map(str::to_owned)
                .collect();
            Some(HostProgram { program, args })
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use mobius_extensions::{Contribution, Manifest, MenuContribution, ViewContribution};
        use std::path::PathBuf;

        /// An extension as the discovery found it.
        fn an_extension(name: &str, with_main: bool, enabled: bool) -> Installed {
            an_extension_with_views(name, with_main, enabled, Vec::new())
        }

        /// An extension that says what it brings, written as a manifest.
        ///
        /// The manifest is read the way the editor reads one: the test says what
        /// the extension brings, and the editor's own types are made of it.
        fn an_extension_that_says(name: &str, contributes: &str) -> Installed {
            let text = format!(
                r#"{{
                    "name": "{name}",
                    "displayName": "Extension {name}",
                    "version": "1.0.0",
                    "publisher": "codeweaver",
                    "engines": {{ "codeweaver": ">=0.10.0" }},
                    "main": "./main.js",
                    "contributes": {contributes}
                }}"#
            );
            let loaded = mobius_extensions::parse(&text);
            assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
            Installed {
                folder: PathBuf::from(format!("C:/ext/{name}")),
                manifest: loaded.manifest.expect("the manifest is whole"),
                enabled: true,
            }
        }

        /// An extension that adds views to the side bar.
        fn an_extension_with_views(
            name: &str,
            with_main: bool,
            enabled: bool,
            views: Vec<(&str, &str)>,
        ) -> Installed {
            an_extension_with_menus(name, with_main, enabled, views, Vec::new())
        }

        /// An extension that adds views and menu entries to the editor.
        fn an_extension_with_menus(
            name: &str,
            with_main: bool,
            enabled: bool,
            views: Vec<(&str, &str)>,
            menus: Vec<(&str, &str)>,
        ) -> Installed {
            an_extension_with_menus_and_icon(name, with_main, enabled, views, menus, None)
        }

        /// An extension that brings an icon of its own.
        fn an_extension_with_menus_and_icon(
            name: &str,
            with_main: bool,
            enabled: bool,
            views: Vec<(&str, &str)>,
            menus: Vec<(&str, &str)>,
            icon: Option<&str>,
        ) -> Installed {
            Installed {
                folder: PathBuf::from(format!("C:/ext/{name}")),
                manifest: Manifest {
                    name: name.to_owned(),
                    display_name: format!("Extension {name}"),
                    version: "1.0.0".to_owned(),
                    publisher: Some("codeweaver".to_owned()),
                    description: None,
                    main: with_main.then(|| "./main.js".to_owned()),
                    runtime: mobius_extensions::Runtime::Process,
                    icon: icon.map(|icon| mobius_extensions::Icon::Glyph(icon.to_owned())),
                    engines: ">=0.10.0".to_owned(),
                    activation: vec![format!("onCommand:{name}.go")],
                    commands: vec![Contribution {
                        command: format!("{name}.go"),
                        title: format!("Run {name}"),
                    }],
                    views: views
                        .into_iter()
                        .map(|(id, name)| ViewContribution {
                            id: id.to_owned(),
                            name: name.to_owned(),
                        })
                        .collect(),
                    menus: menus
                        .into_iter()
                        .map(|(command, view)| MenuContribution {
                            command: command.to_owned(),
                            view: view.to_owned(),
                        })
                        .collect(),
                    permissions: Vec::new(),
                    themes: Vec::new(),
                    languages: Vec::new(),
                    snippets: Vec::new(),
                    grammars: Vec::new(),
                    language_servers: Vec::new(),
                    keybindings: Vec::new(),
                    configurations: Vec::new(),
                    debuggers: Vec::new(),
                    task_definitions: Vec::new(),
                },
                enabled,
            }
        }

        #[test]
        fn the_keys_the_extensions_bind_are_the_keys_of_their_commands() {
            let extensions = vec![an_extension_that_says(
                "one",
                r#"{ "keybindings": [ { "key": "ctrl+alt+b", "command": "one.go" } ] }"#,
            )];
            let keybindings = keybindings_of(&extensions);
            assert_eq!(keybindings.len(), 1);
            assert_eq!(keybindings[0].key, "ctrl+alt+b");
            assert_eq!(keybindings[0].command, "one.go");
            assert_eq!(keybindings[0].extension, "Extension one");
        }

        #[test]
        fn an_extension_that_is_off_binds_no_key() {
            let mut extension = an_extension_that_says(
                "one",
                r#"{ "keybindings": [ { "key": "ctrl+alt+b", "command": "one.go" } ] }"#,
            );
            extension.enabled = false;
            assert!(keybindings_of(&[extension]).is_empty());
        }

        #[test]
        fn the_settings_the_extensions_bring_are_the_settings_of_the_editor() {
            let extensions = vec![an_extension_that_says(
                "one",
                r#"{ "configuration": { "properties": {
                    "one.check": { "type": "boolean", "default": true }
                } } }"#,
            )];
            let settings = settings_of(&extensions);
            assert!(settings.refusals.is_empty(), "got {:?}", settings.refusals);
            assert_eq!(settings.settings.len(), 1);
            assert_eq!(settings.settings[0].name, "one.check");
            assert_eq!(settings.settings[0].kind, "boolean");
            assert_eq!(settings.settings[0].default, Some(Value::Bool(true)));
        }

        #[test]
        fn a_setting_that_two_extensions_bring_is_the_one_that_comes_first() {
            let extensions = vec![
                an_extension_that_says(
                    "one",
                    r#"{ "configuration": { "properties": {
                        "shared.check": { "type": "boolean" }
                    } } }"#,
                ),
                an_extension_that_says(
                    "two",
                    r#"{ "configuration": { "properties": {
                        "shared.check": { "type": "boolean" }
                    } } }"#,
                ),
            ];
            let settings = settings_of(&extensions);
            assert_eq!(settings.settings.len(), 1);
            assert_eq!(settings.settings[0].extension, "Extension one");
            assert!(
                settings
                    .refusals
                    .iter()
                    .any(|refusal| refusal.contains("shared.check")),
                "got {:?}",
                settings.refusals
            );
        }

        #[test]
        fn the_debuggers_the_extensions_bring_are_the_adapters_of_the_editor() {
            let extensions = vec![an_extension_that_says(
                "one",
                r#"{ "debuggers": [ {
                    "type": "one",
                    "label": "One",
                    "program": "./adapter.js",
                    "runtime": "node"
                } ] }"#,
            )];
            let debuggers = debuggers_of(&extensions);
            assert!(
                debuggers.refusals.is_empty(),
                "got {:?}",
                debuggers.refusals
            );
            assert_eq!(debuggers.debuggers.len(), 1);
            assert_eq!(debuggers.debuggers[0].kind, "one");
            // The adapter is the program of the extension, run by the program the
            // extension says it runs in.
            let adapter = debuggers.debuggers[0].the_adapter();
            assert_eq!(adapter.program, "node");
            assert_eq!(adapter.args.len(), 1);
            assert!(
                adapter.args[0].ends_with("adapter.js"),
                "the adapter is the first argument of the program it runs in: {:?}",
                adapter.args
            );
        }

        #[test]
        fn a_debugger_without_a_program_is_not_one() {
            let extensions = vec![an_extension_that_says(
                "one",
                r#"{ "debuggers": [ { "type": "one", "label": "One" } ] }"#,
            )];
            let debuggers = debuggers_of(&extensions);
            assert!(debuggers.debuggers.is_empty());
            assert!(
                debuggers
                    .refusals
                    .iter()
                    .any(|refusal| refusal.contains("没有程序")),
                "got {:?}",
                debuggers.refusals
            );
        }

        #[test]
        fn the_kinds_of_task_the_extensions_bring_are_the_kinds_of_the_editor() {
            let extensions = vec![an_extension_that_says(
                "one",
                r#"{ "taskDefinitions": [ {
                    "type": "one",
                    "properties": { "program": { "type": "string" } },
                    "required": [ "program" ]
                } ] }"#,
            )];
            let definitions = task_definitions_of(&extensions);
            assert!(
                definitions.refusals.is_empty(),
                "got {:?}",
                definitions.refusals
            );
            assert_eq!(definitions.definitions.len(), 1);
            assert_eq!(definitions.definitions[0].kind, "one");
            assert_eq!(
                definitions.definitions[0].required,
                vec!["program".to_owned()]
            );
        }
        #[test]
        fn the_commands_of_an_extension_are_the_commands_of_the_editor() {
            let commands = commands_of(&[an_extension("one", true, true)]);
            assert_eq!(commands.len(), 1);
            assert_eq!(commands[0].id, "one.go");
            assert_eq!(commands[0].title, "Run one");
        }

        #[test]
        fn the_group_of_the_command_is_the_name_of_the_extension() {
            let commands = commands_of(&[an_extension("one", true, true)]);
            assert_eq!(commands[0].extension, "Extension one");
            assert_eq!(commands[0].extension_id, "codeweaver.one");
        }

        #[test]
        fn an_extension_that_is_switched_off_has_no_commands() {
            let commands = commands_of(&[an_extension("one", true, false)]);
            assert!(commands.is_empty(), "got {commands:?}");
        }

        #[test]
        fn an_extension_without_a_program_has_commands_that_cannot_run() {
            let commands = commands_of(&[an_extension("one", false, true)]);
            assert_eq!(commands.len(), 1);
            assert!(!commands[0].runnable, "there is no program to run it");
        }

        #[test]
        fn the_commands_of_several_extensions_keep_their_own_group() {
            let commands = commands_of(&[
                an_extension("one", true, true),
                an_extension("two", true, true),
            ]);
            assert_eq!(commands.len(), 2);
            assert_eq!(commands[0].extension, "Extension one");
            assert_eq!(commands[1].extension, "Extension two");
        }

        #[test]
        fn an_extension_without_a_program_is_not_given_to_the_host() {
            let specs = specs_of(&[an_extension("one", false, true)]);
            assert!(specs.is_empty(), "got {specs:?}");
        }

        #[test]
        fn an_extension_that_is_switched_off_is_not_given_to_the_host() {
            let specs = specs_of(&[an_extension("one", true, false)]);
            assert!(specs.is_empty(), "got {specs:?}");
        }

        #[test]
        fn the_host_is_told_where_the_program_of_an_extension_is() {
            let specs = specs_of(&[an_extension("one", true, true)]);
            assert_eq!(specs.len(), 1);
            assert_eq!(specs[0].id, "codeweaver.one");
            assert_eq!(specs[0].folder, "C:/ext/one");
            assert_eq!(specs[0].main, "./main.js");
            assert_eq!(specs[0].activation, ["onCommand:one.go"]);
        }

        #[test]
        fn the_extension_a_command_belongs_to_is_named_with_its_folder() {
            let extensions = [an_extension("one", true, true)];
            let loaded = loaded_of(&extensions, "codeweaver.one").expect("the extension is there");
            assert_eq!(loaded.id, "codeweaver.one");
            assert_eq!(loaded.folder, "C:/ext/one");
            assert_eq!(loaded.main, "./main.js");
        }

        #[test]
        fn an_extension_without_a_program_has_nothing_to_load() {
            let extensions = [an_extension("one", false, true)];
            assert!(loaded_of(&extensions, "codeweaver.one").is_none());
        }

        #[test]
        fn an_extension_that_is_not_there_has_nothing_to_load() {
            assert!(loaded_of(&[], "codeweaver.one").is_none());
        }

        /// The answers the editor has when the host asks.
        fn answers<'a>(
            roots: &'a [PathBuf],
            read: &'a dyn Fn(&Path) -> Result<String, String>,
            active: Option<(&'a Path, &'a str)>,
        ) -> Answers<'a> {
            Answers {
                roots,
                read,
                active,
            }
        }

        /// A file that is there, and a reader that knows it.
        fn a_reader() -> impl Fn(&Path) -> Result<String, String> {
            |path: &Path| {
                if path.ends_with("notes.txt") {
                    Ok("the notes of the check\n".to_owned())
                } else {
                    Err(format!("读不了 {}：没有这个文件", path.display()))
                }
            }
        }

        #[test]
        fn the_roots_of_the_workspace_are_named_to_the_host() {
            let roots = vec![PathBuf::from("C:/work/one"), PathBuf::from("C:/work/two")];
            let read = a_reader();
            let answer = answer_of(
                &answers(&roots, &read, None),
                "workspace/workspaceFolders",
                &serde_json::json!({}),
            )
            .expect("the editor knows the roots");
            let folders = answer["folders"].as_array().expect("the folders are there");
            assert_eq!(folders.len(), 2);
            assert_eq!(folders[0], "C:/work/one");
            assert_eq!(folders[1], "C:/work/two");
        }

        #[test]
        fn a_file_of_the_workspace_is_read_for_the_host() {
            let roots: Vec<PathBuf> = Vec::new();
            let read = a_reader();
            let answer = answer_of(
                &answers(&roots, &read, None),
                "workspace/readFile",
                &serde_json::json!({ "path": "C:/work/notes.txt" }),
            )
            .expect("the file is read");
            assert_eq!(answer["path"], "C:/work/notes.txt");
            assert_eq!(answer["text"], "the notes of the check\n");
        }

        #[test]
        fn a_file_that_cannot_be_read_is_refused_and_not_made_empty() {
            let roots: Vec<PathBuf> = Vec::new();
            let read = a_reader();
            let said = answer_of(
                &answers(&roots, &read, None),
                "workspace/readFile",
                &serde_json::json!({ "path": "C:/work/nowhere.txt" }),
            )
            .expect_err("the file cannot be read");
            assert!(said.contains("读不了"), "got {said}");
        }

        #[test]
        fn the_file_that_is_open_now_is_named_to_the_host() {
            let roots: Vec<PathBuf> = Vec::new();
            let read = a_reader();
            let path = Path::new("C:/work/notes.txt");
            let answer = answer_of(
                &answers(&roots, &read, Some((path, "what is on the screen"))),
                "editor/activeFile",
                &serde_json::json!({}),
            )
            .expect("the editor knows the file");
            assert_eq!(answer["path"], "C:/work/notes.txt");
            assert_eq!(answer["text"], "what is on the screen");
        }

        #[test]
        fn no_file_is_open_and_the_host_is_told_so() {
            let roots: Vec<PathBuf> = Vec::new();
            let read = a_reader();
            let answer = answer_of(
                &answers(&roots, &read, None),
                "editor/activeFile",
                &serde_json::json!({}),
            )
            .expect("the editor answers");
            assert!(
                answer.is_null(),
                "there is no file: it is null, not an empty text: {answer}"
            );
        }

        #[test]
        fn a_method_the_editor_does_not_have_is_refused() {
            let roots: Vec<PathBuf> = Vec::new();
            let read = a_reader();
            let said = answer_of(
                &answers(&roots, &read, None),
                "workspace/writeFile",
                &serde_json::json!({}),
            )
            .expect_err("the editor has no such method");
            assert!(said.contains("没有这个方法"), "got {said}");
        }

        /// An editor with a text in it.
        fn an_editor(text: &str) -> Editor {
            Editor::new(text)
        }

        #[test]
        fn the_methods_that_change_something_are_told_apart_from_the_ones_that_ask() {
            assert!(is_a_change("editor/replaceSelection"));
            assert!(is_a_change("editor/setSelection"));
            assert!(is_a_change("workspace/writeFile"));
            assert!(is_a_change("workspace/editFile"));
            assert!(is_a_change("view/setItems"));
            assert!(!is_a_change("workspace/readFile"));
            assert!(!is_a_change("editor/activeFile"));
            assert!(!is_a_change("workspace/workspaceFolders"));
        }

        #[test]
        fn a_line_and_a_column_are_a_place_in_the_text() {
            let editor = an_editor("first\nsecond\nthird\n");
            let offset = offset_of(editor.buffer(), 2, 1).expect("the place is there");
            assert_eq!(offset.0, 6, "the start of the second line");
            let offset = offset_of(editor.buffer(), 2, 4).expect("the place is there");
            assert_eq!(offset.0, 9, "after 'sec'");
        }

        #[test]
        fn a_column_counts_characters_and_not_bytes() {
            // A line of Chinese: every character is three bytes, and the column
            // is the character, not the byte.
            let editor = an_editor("中文中文\n");
            let offset = offset_of(editor.buffer(), 1, 3).expect("the place is there");
            assert_eq!(offset.0, 6, "the third character is at six bytes");
        }

        #[test]
        fn the_last_column_of_a_line_is_after_its_last_character() {
            let editor = an_editor("abc\n");
            let offset = offset_of(editor.buffer(), 1, 4).expect("the place is there");
            assert_eq!(offset.0, 3, "after the last character");
        }

        #[test]
        fn a_line_that_is_not_there_is_named() {
            // A file that ends with a newline has an empty last line, and the
            // editor counts it: the line numbers on the left do the same.
            let editor = an_editor("one\ntwo\n");
            let said = offset_of(editor.buffer(), 9, 1).expect_err("there is no ninth line");
            assert!(said.contains("第 9 行"), "got {said}");
            assert!(said.contains("3 行"), "got {said}");
        }

        #[test]
        fn a_column_that_is_not_there_is_named() {
            let editor = an_editor("abc\n");
            let said = offset_of(editor.buffer(), 1, 9).expect_err("there is no ninth column");
            assert!(said.contains("第 9 列"), "got {said}");
        }

        #[test]
        fn a_line_or_a_column_of_zero_is_refused() {
            let editor = an_editor("abc\n");
            assert!(
                offset_of(editor.buffer(), 0, 1).is_err(),
                "the lines start at one"
            );
            assert!(
                offset_of(editor.buffer(), 1, 0).is_err(),
                "the columns start at one"
            );
        }

        #[test]
        fn the_selection_is_replaced_and_one_undo_takes_it_back() {
            let mut editor = an_editor("hello world\n");
            editor.select_range(TextOffset(0), TextOffset(5));
            replace_selection(&mut editor, "goodbye").expect("the text is replaced");
            assert_eq!(editor.text(), "goodbye world\n");

            // One undo takes the whole change back: it is one transaction.
            editor.undo().expect("the undo works");
            assert_eq!(editor.text(), "hello world\n");
        }

        #[test]
        fn the_text_goes_in_at_the_caret_when_there_is_no_selection() {
            let mut editor = an_editor("hello\n");
            editor.select_range(TextOffset(5), TextOffset(5));
            replace_selection(&mut editor, " world").expect("the text is put in");
            assert_eq!(editor.text(), "hello world\n");
        }

        #[test]
        fn the_caret_is_moved_to_the_line_and_the_column() {
            let mut editor = an_editor("first\nsecond\nthird\n");
            set_selection(&mut editor, 3, 2).expect("the caret moves");
            // The third line starts at thirteen: "first\n" is six bytes and
            // "second\n" is seven.
            assert_eq!(
                editor.caret().0,
                14,
                "the second character of the third line"
            );
        }

        #[test]
        fn the_caret_is_not_moved_when_the_place_is_not_there() {
            let mut editor = an_editor("first\nsecond\n");
            assert!(
                set_selection(&mut editor, 9, 1).is_err(),
                "there is no ninth line"
            );
            assert_eq!(editor.caret().0, 0, "the caret stayed where it was");
        }

        /// A change of the text of a file, as an extension says it.
        fn a_change(
            start_line: usize,
            start_column: usize,
            end_line: usize,
            end_column: usize,
        ) -> TextEdit {
            TextEdit {
                start_line,
                start_column,
                end_line,
                end_column,
                text: "goodbye".to_owned(),
            }
        }

        #[test]
        fn the_changes_are_read_out_of_what_the_host_asked() {
            let edits = edits_from(&serde_json::json!({
                "edits": [
                    { "startLine": 1, "startColumn": 1, "endLine": 1, "endColumn": 6, "text": "goodbye" }
                ]
            }))
            .expect("the change is read");
            assert_eq!(edits.len(), 1);
            assert_eq!(edits[0].start_line, 1);
            assert_eq!(edits[0].start_column, 1);
            assert_eq!(edits[0].end_line, 1);
            assert_eq!(edits[0].end_column, 6);
            assert_eq!(edits[0].text, "goodbye");
        }

        #[test]
        fn something_that_is_not_a_change_is_refused_with_the_reason() {
            let said = edits_from(&serde_json::json!({ "edits": "no" }))
                .expect_err("it is not a list of changes");
            assert!(said.contains("edits"), "got {said}");

            let said = edits_from(&serde_json::json!({ "edits": [ { "startLine": 1 } ] }))
                .expect_err("the change does not say where it starts");
            assert!(said.contains("第 1 处"), "got {said}");
            assert!(said.contains("startColumn"), "got {said}");
        }

        #[test]
        fn a_place_is_turned_into_a_range_of_the_text() {
            let editor = an_editor("hello world\n");
            let changes = edits_of(editor.buffer(), &[a_change(1, 1, 1, 6)])
                .expect("the change fits in the file");
            assert_eq!(changes.len(), 1);
            assert_eq!(changes[0].0, TextOffset(0)..TextOffset(5));
            assert_eq!(changes[0].1, "goodbye");
        }

        #[test]
        fn the_column_of_a_place_counts_characters_and_not_bytes() {
            let editor = an_editor("中文中文\n");
            let changes = edits_of(editor.buffer(), &[a_change(1, 3, 1, 4)])
                .expect("the change fits in the file");
            // The third character is at six bytes: every character of a Chinese
            // line is three bytes.
            assert_eq!(changes[0].0, TextOffset(6)..TextOffset(9));
        }

        #[test]
        fn a_place_that_is_outside_the_file_is_named() {
            let editor = an_editor("hello\n");
            let said = edits_of(editor.buffer(), &[a_change(9, 1, 9, 2)])
                .expect_err("there is no ninth line");
            assert!(said.contains("第 9 行"), "got {said}");
            assert!(said.contains("第 1 处"), "got {said}");
        }

        #[test]
        fn a_place_of_zero_is_refused() {
            let editor = an_editor("hello\n");
            let said = edits_of(editor.buffer(), &[a_change(0, 1, 0, 2)])
                .expect_err("the lines start at one");
            assert!(said.contains("从 1 起算"), "got {said}");
        }

        #[test]
        fn a_change_that_ends_before_it_starts_is_refused() {
            let editor = an_editor("hello\n");
            let said = edits_of(editor.buffer(), &[a_change(1, 4, 1, 2)])
                .expect_err("the end is before the start");
            assert!(said.contains("终点在起点之前"), "got {said}");
        }

        #[test]
        fn the_view_of_an_extension_is_a_section_of_the_side_bar() {
            let views = views_of(&[an_extension_with_views(
                "one",
                true,
                true,
                vec![("one.panel", "我的面板")],
            )]);
            assert_eq!(views.views.len(), 1);
            assert_eq!(views.views[0].id, "one.panel");
            assert_eq!(views.views[0].name, "我的面板");
            assert_eq!(views.views[0].extension_id, "codeweaver.one");
            assert_eq!(views.views[0].extension, "Extension one");
            assert!(views.refusals.is_empty(), "got {:?}", views.refusals);
        }

        #[test]
        fn the_view_of_an_extension_brings_the_icon_of_the_extension() {
            let views = views_of(&[an_extension_with_menus_and_icon(
                "one",
                true,
                true,
                vec![("one.panel", "我的面板")],
                Vec::new(),
                Some("beaker"),
            )]);
            assert_eq!(views.views.len(), 1);
            assert_eq!(views.views[0].icon.as_deref(), Some("beaker"));
            assert!(views.refusals.is_empty(), "got {:?}", views.refusals);
        }

        #[test]
        fn an_icon_that_the_font_does_not_have_is_said_out_loud() {
            // The view is still there — it is drawn with the icon of the
            // extensions — but the person is told that the icon they asked for
            // is not one the editor has.
            let views = views_of(&[an_extension_with_menus_and_icon(
                "one",
                true,
                true,
                vec![("one.panel", "我的面板")],
                Vec::new(),
                Some("not-an-icon-at-all"),
            )]);
            assert_eq!(views.views.len(), 1);
            assert_eq!(views.views[0].icon, None);
            assert!(
                views
                    .refusals
                    .iter()
                    .any(|refusal| refusal.contains("not-an-icon-at-all")),
                "got {:?}",
                views.refusals
            );
        }

        #[test]
        fn an_extension_that_is_switched_off_has_no_view() {
            let views = views_of(&[an_extension_with_views(
                "one",
                true,
                false,
                vec![("one.panel", "我的面板")],
            )]);
            assert!(views.views.is_empty());
        }

        #[test]
        fn an_extension_without_a_program_has_no_view_and_says_so() {
            let views = views_of(&[an_extension_with_views(
                "one",
                false,
                true,
                vec![("one.panel", "我的面板")],
            )]);
            assert!(views.views.is_empty());
            assert!(
                views
                    .refusals
                    .iter()
                    .any(|refusal| refusal.contains("one.panel")),
                "got {:?}",
                views.refusals
            );
        }

        #[test]
        fn the_first_view_with_an_id_wins_and_the_other_one_is_told() {
            let views = views_of(&[
                an_extension_with_views("one", true, true, vec![("same.panel", "第一个")]),
                an_extension_with_views("two", true, true, vec![("same.panel", "第二个")]),
            ]);
            assert_eq!(views.views.len(), 1);
            assert_eq!(views.views[0].name, "第一个");
            assert!(
                views
                    .refusals
                    .iter()
                    .any(|refusal| refusal.contains("same.panel")),
                "got {:?}",
                views.refusals
            );
        }

        #[test]
        fn the_rows_of_a_view_are_read_out_of_what_the_host_asked() {
            let params = serde_json::json!({
                "view": "one.panel",
                "items": [
                    { "title": "第一条", "detail": "说明", "command": "one.go" },
                    { "title": "第二条" }
                ]
            });
            assert_eq!(
                view_id_from(&params).expect("the view is named"),
                "one.panel"
            );
            let rows = view_items_from(&params).expect("the rows are read");
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].title, "第一条");
            assert_eq!(rows[0].detail, "说明");
            assert_eq!(rows[0].command.as_deref(), Some("one.go"));
            assert_eq!(rows[1].title, "第二条");
            assert_eq!(rows[1].detail, "");
            assert_eq!(rows[1].command, None);
        }

        #[test]
        fn a_row_without_a_title_is_refused_with_the_reason() {
            let params =
                serde_json::json!({ "view": "one.panel", "items": [{ "detail": "说明" }] });
            let said = view_items_from(&params).expect_err("a row without a title is refused");
            assert!(said.contains("第 1 行"), "got {said}");
            assert!(said.contains("title"), "got {said}");
        }

        #[test]
        fn a_view_without_an_id_is_refused_with_the_reason() {
            let params = serde_json::json!({ "items": [] });
            let said = view_id_from(&params).expect_err("a view without an id is refused");
            assert!(said.contains("view"), "got {said}");
        }

        #[test]
        fn rows_that_are_not_rows_are_refused_with_the_reason() {
            let params = serde_json::json!({ "view": "one.panel", "items": "not a list" });
            let said = view_items_from(&params).expect_err("a list that is not a list is refused");
            assert!(said.contains("items"), "got {said}");
        }

        #[test]
        fn the_button_of_a_menu_entry_runs_the_command_and_says_its_title() {
            let buttons = menu_buttons_of(&[an_extension_with_menus(
                "one",
                true,
                true,
                vec![("one.panel", "我的面板")],
                vec![("one.go", "one.panel")],
            )]);
            assert_eq!(buttons.buttons.len(), 1);
            assert_eq!(buttons.buttons[0].view, "one.panel");
            assert_eq!(buttons.buttons[0].command, "one.go");
            // The button says the title of the command: one place says it.
            assert_eq!(buttons.buttons[0].title, "Run one");
            assert!(buttons.refusals.is_empty(), "got {:?}", buttons.refusals);
        }

        #[test]
        fn an_extension_that_is_switched_off_has_no_button() {
            let buttons = menu_buttons_of(&[an_extension_with_menus(
                "one",
                true,
                false,
                vec![("one.panel", "我的面板")],
                vec![("one.go", "one.panel")],
            )]);
            assert!(buttons.buttons.is_empty());
        }

        #[test]
        fn a_menu_entry_that_runs_a_command_of_another_one_is_refused() {
            let buttons = menu_buttons_of(&[an_extension_with_menus(
                "one",
                true,
                true,
                vec![("one.panel", "我的面板")],
                vec![("two.go", "one.panel")],
            )]);
            assert!(buttons.buttons.is_empty());
            assert!(
                buttons
                    .refusals
                    .iter()
                    .any(|refusal| refusal.contains("two.go")),
                "got {:?}",
                buttons.refusals
            );
        }

        #[test]
        fn a_menu_entry_on_the_view_of_another_one_is_refused() {
            let buttons = menu_buttons_of(&[an_extension_with_menus(
                "one",
                true,
                true,
                vec![("one.panel", "我的面板")],
                vec![("one.go", "two.panel")],
            )]);
            assert!(buttons.buttons.is_empty());
            assert!(
                buttons
                    .refusals
                    .iter()
                    .any(|refusal| refusal.contains("two.panel")),
                "got {:?}",
                buttons.refusals
            );
        }
    }
}

pub(crate) mod extension_contrib {
    //! What the extensions add to the editor.
    //!
    //! An extension can add a theme, a language, a file of snippets and a
    //! grammar. This module reads those out of the extensions that are on, and
    //! says what could not be read: a contribution that cannot be used is said
    //! out loud, not dropped in silence.
    //!
    //! The paths in a manifest are **relative to the folder of the extension**.
    //! The extension cannot point at a file outside of it: a manifest that says
    //! `../../etc/passwd` is refused, because the file an extension brings is
    //! the one that is in its own folder.
    //!
    //! Two of the four are **not** what they look like:
    //!
    //! * A **language** an extension adds may be a language the editor was not
    //!   built with. Such a language comes with a grammar of its own: a Wasm
    //!   module in the folder of the extension, which the editor reads the first
    //!   time the language is used. The name of it has to be its own — the
    //!   languages the editor was built with are not taken away by an extension.
    //! * A **grammar** an extension adds is not a grammar either: it is a file of
    //!   tree-sitter **queries**. The captures in it are added to the ones of the
    //!   language, so an extension colours more of the language without taking
    //!   the colour of what is already there away.

    use std::path::{Path, PathBuf};

    use mobius_extensions::Installed;
    use mobius_lsp::protocol::CompletionItem;
    use mobius_syntax::LanguageId;

    use crate::theme::{self, Kind};

    /// The themes the extensions add.
    #[derive(Clone, Debug, PartialEq)]
    pub struct ThemeOf {
        /// The id the settings file uses to name this theme.
        pub id: String,
        /// The name the person reads.
        pub label: String,
        /// The theme itself.
        pub theme: theme::Theme,
    }

    /// A language an extension adds.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct LanguageOf {
        /// The language the files are in, as the extension writes it.
        pub id: String,
        /// The name the person reads.
        ///
        /// Without a name in the manifest it is the id.
        pub label: String,
        /// The language the editor knows, when it knows it.
        ///
        /// An extension may say which files are in a language the editor was
        /// built with. A language the editor does not know has none here: it is
        /// a language of its own.
        pub language: Option<LanguageId>,
        /// The extensions of the files, with the dot.
        pub extensions: Vec<String>,
        /// The token that starts a comment of a line, if the language has one.
        pub line_comment: Option<String>,
        /// The tokens that start and end a block of comments, if it has them.
        pub block_comment: Option<(String, String)>,
        /// The queries that say what to highlight.
        ///
        /// They are read out of the files the extension named. They are the
        /// queries of the language **itself** — not the ones that are added to a
        /// language of the editor.
        pub queries: Vec<String>,
        /// The file of the grammar of the language.
        ///
        /// It is a Wasm module, and it is **not** read here: reading it is
        /// slow, so the editor reads it the first time the language is used.
        pub grammar: Option<PathBuf>,
        /// The extension that added it.
        pub extension: String,
    }

    /// A language server an extension brings.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct LanguageServerOf {
        /// The id of the server: `publisher.name.something`.
        pub id: String,
        /// The name the person reads.
        pub label: String,
        /// The languages the server is for.
        ///
        /// They are the names the languages are known by: `rust`, or the name an
        /// extension gives the language it brings.
        pub languages: Vec<String>,
        /// The program that is the server.
        ///
        /// It is in the folder of the extension: the editor does not run a
        /// program of the machine because an extension said so.
        pub program: PathBuf,
        /// The arguments the server is started with.
        pub args: Vec<String>,
        /// The environment the server is started with.
        ///
        /// These are the variables the extension declared, and only them: the
        /// environment of the editor is not handed over as a whole.
        pub env: Vec<(String, String)>,
        /// The extension that brought it.
        pub extension: String,
    }

    /// One snippet an extension adds.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SnippetOf {
        /// The language the snippet is for.
        pub language: String,
        /// The name the person reads.
        pub name: String,
        /// The words that bring the snippet out.
        pub prefixes: Vec<String>,
        /// The text of the snippet.
        pub body: String,
        /// What the snippet is for, when the file says.
        pub description: Option<String>,
        /// The extension that added it.
        pub extension: String,
    }

    /// A grammar an extension adds: the queries that colour a language.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct GrammarOf {
        /// The language the queries are for.
        pub language: String,
        /// The file the queries are in.
        pub path: PathBuf,
        /// The queries themselves.
        pub source: String,
        /// The extension that added it.
        pub extension: String,
    }

    /// Everything the extensions add.
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct Contributions {
        /// The themes.
        pub themes: Vec<ThemeOf>,
        /// The languages.
        pub languages: Vec<LanguageOf>,
        /// The snippets.
        pub snippets: Vec<SnippetOf>,
        /// The grammars.
        pub grammars: Vec<GrammarOf>,
        /// The language servers.
        pub servers: Vec<LanguageServerOf>,
        /// What could not be read, one line per mistake.
        pub refusals: Vec<String>,
    }

    impl Contributions {
        /// Reads what the extensions that are on add.
        ///
        /// An extension that is off adds nothing: it is not in the list of the
        /// extensions, so there is nothing to read.
        pub fn of(extensions: &[Installed]) -> Contributions {
            let mut contributions = Contributions::default();
            for installed in extensions {
                if !installed.enabled {
                    continue;
                }
                let id = installed.manifest.id();
                let folder = installed.folder.clone();
                for theme in &installed.manifest.themes {
                    match read_theme(&id, theme, &folder) {
                        Ok(theme) => contributions.themes.push(theme),
                        Err(reason) => contributions.refusals.push(reason),
                    }
                }
                for language in &installed.manifest.languages {
                    match read_language(&id, language, &folder) {
                        Ok(language) => contributions.languages.push(language),
                        Err(reason) => contributions.refusals.push(reason),
                    }
                }
                for snippet in &installed.manifest.snippets {
                    let Some(path) = inside_the_folder(&folder, &snippet.path) else {
                        contributions.refusals.push(format!(
                            "扩展 {id} 的片段 {} 不在扩展的文件夹里",
                            snippet.path
                        ));
                        continue;
                    };
                    match read_snippets(&id, &snippet.language, &path) {
                        Ok(snippets) => contributions.snippets.extend(snippets),
                        Err(reason) => contributions.refusals.push(reason),
                    }
                }
                for grammar in &installed.manifest.grammars {
                    let Some(path) = inside_the_folder(&folder, &grammar.path) else {
                        contributions.refusals.push(format!(
                            "扩展 {id} 的语法 {} 不在扩展的文件夹里",
                            grammar.path
                        ));
                        continue;
                    };
                    match read_grammar(&id, &grammar.language, &path) {
                        Ok(grammar) => contributions.grammars.push(grammar),
                        Err(reason) => contributions.refusals.push(reason),
                    }
                }
                for server in &installed.manifest.language_servers {
                    match read_language_server(&id, server, &folder) {
                        Ok(server) => contributions.servers.push(server),
                        Err(reason) => contributions.refusals.push(reason),
                    }
                }
            }
            contributions
        }

        /// The language of a file, when an extension says which language it is.
        ///
        /// The extension that says so is the one that had the word: the first
        /// one wins, and the others are left alone. A file the editor knows by
        /// itself is not changed: an extension adds files, it does not take the
        /// files of the editor away.
        pub fn language_of(&self, path: &Path) -> Option<LanguageId> {
            let extension = path.extension()?.to_str()?;
            let extension = format!(".{extension}");
            let found = self
                .languages
                .iter()
                .find(|language| language.extensions.contains(&extension))?;
            found.language.clone()
        }

        /// The language server of a language, when an extension brings one.
        ///
        /// The name of the language is the one it is known by: `rust`, or the
        /// name an extension gives the language it brings. The extension that
        /// says so is the one that had the word: the first one wins.
        pub fn server_for(&self, language: &str) -> Option<&LanguageServerOf> {
            let wanted = language.trim();
            self.servers.iter().find(|server| {
                server
                    .languages
                    .iter()
                    .any(|name| name.trim().eq_ignore_ascii_case(wanted))
            })
        }

        /// The queries an extension adds to a language.
        ///
        /// The queries of the extensions are **added** to the ones of the
        /// language: an extension colours more of the language, and does not take
        /// the colour of what is already there away.
        pub fn queries_of(&self, language: &str) -> Vec<String> {
            self.grammars
                .iter()
                .filter(|grammar| same_language(&grammar.language, language))
                .map(|grammar| grammar.source.clone())
                .collect()
        }

        /// The snippets of a language, as the items of a completion list.
        ///
        /// A snippet is a text with places in it that the person fills in, and
        /// the list says so: the item is a **snippet** (`insertTextFormat` is
        /// two), the text that goes in is the body of the snippet, and the words
        /// that bring it out are what the list is filtered by.
        pub fn items_of(&self, language: &str) -> Vec<CompletionItem> {
            let mut items = Vec::new();
            for snippet in self
                .snippets
                .iter()
                .filter(|snippet| same_language(&snippet.language, language))
            {
                for prefix in &snippet.prefixes {
                    items.push(CompletionItem {
                        label: prefix.clone(),
                        detail: Some(snippet.name.clone()),
                        documentation: snippet.description.clone().map(serde_json::Value::String),
                        kind: Some(15),
                        insert_text: Some(snippet.body.clone()),
                        insert_text_format: Some(2),
                        text_edit: None,
                        sort_text: None,
                        filter_text: Some(prefix.clone()),
                        commit_characters: None,
                        preselect: None,
                        additional_text_edits: None,
                    });
                }
            }
            items
        }
    }

    /// Whether two names are the name of one language.
    ///
    /// The name an extension writes and the name the editor knows may be written
    /// differently: `Rust` and `rust` are one language, and so are `c++` and
    /// `cpp`.
    fn same_language(one: &str, other: &str) -> bool {
        match (
            mobius_syntax::registry::language_of(one),
            mobius_syntax::registry::language_of(other),
        ) {
            (Some(one), Some(other)) => one == other,
            _ => one.trim().eq_ignore_ascii_case(other.trim()),
        }
    }

    /// Reads the theme of an extension.
    fn read_theme(
        extension: &str,
        contribution: &mobius_extensions::ThemeContribution,
        folder: &Path,
    ) -> Result<ThemeOf, String> {
        let Some(path) = inside_the_folder(folder, &contribution.path) else {
            return Err(format!(
                "扩展 {extension} 的主题 {} 不在扩展的文件夹里",
                contribution.path
            ));
        };
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("扩展 {extension} 的主题读不出来：{error}"))?;
        let theme = theme::parse::parse(
            &contribution.id,
            &contribution.label,
            Kind::of_name(&contribution.label),
            &text,
            &|name| {
                let path = inside_the_folder(folder, name)?;
                std::fs::read_to_string(path).ok()
            },
        );
        Ok(ThemeOf {
            id: contribution.id.clone(),
            label: contribution.label.clone(),
            theme,
        })
    }

    /// Reads the language an extension adds.
    ///
    /// The language may be one the editor was built with — an extension may say
    /// which files are in Rust — or one it was not: such a language brings a
    /// grammar of its own, a Wasm module in the folder of the extension.
    ///
    /// The file of the grammar and the files of the queries have to be **in the
    /// folder of the extension**: a manifest that points somewhere else is
    /// refused, and the reason is said.
    fn read_language(
        extension: &str,
        contribution: &mobius_extensions::LanguageContribution,
        folder: &Path,
    ) -> Result<LanguageOf, String> {
        let extensions: Vec<String> = contribution
            .extensions
            .iter()
            .map(|extension| {
                let extension = extension.trim();
                if extension.is_empty() || extension.starts_with('.') {
                    extension.to_owned()
                } else {
                    format!(".{extension}")
                }
            })
            .filter(|extension| extension.len() > 1)
            .collect();
        if extensions.is_empty() {
            return Err(format!(
                "扩展 {extension} 要注册的语言 {} 没有说哪些文件是它的",
                contribution.id
            ));
        }
        // The grammar of the language is a Wasm module in the folder of the
        // extension. It is **not** read here: reading it is slow, and the
        // editor reads it the first time the language is used.
        let grammar = match contribution.grammar.as_deref() {
            Some(relative) => match inside_the_folder(folder, relative) {
                Some(path) => Some(path),
                None => {
                    return Err(format!(
                        "扩展 {extension} 的语言 {} 的语法 {relative} 不在扩展的文件夹里",
                        contribution.id
                    ));
                }
            },
            None => None,
        };
        // The queries of the language are read now: they are small, and the
        // highlighter needs them when the language is set.
        let mut queries = Vec::new();
        for relative in &contribution.queries {
            let Some(path) = inside_the_folder(folder, relative) else {
                return Err(format!(
                    "扩展 {extension} 的语言 {} 的查询 {relative} 不在扩展的文件夹里",
                    contribution.id
                ));
            };
            let source = std::fs::read_to_string(&path).map_err(|error| {
                format!(
                    "扩展 {extension} 的语言 {} 的查询 {relative} 读不出来：{error}",
                    contribution.id
                )
            })?;
            if source.trim().is_empty() {
                return Err(format!(
                    "扩展 {extension} 的语言 {} 的查询 {relative} 是空的",
                    contribution.id
                ));
            }
            queries.push(source);
        }
        let label = contribution
            .label
            .clone()
            .filter(|label| !label.trim().is_empty())
            .unwrap_or_else(|| contribution.id.clone());
        Ok(LanguageOf {
            id: contribution.id.clone(),
            label,
            // A language the editor knows is the one the extension is naming.
            // One it does not know is a language of its own, and the registry
            // is where it is put.
            language: mobius_syntax::registry::language_of(&contribution.id),
            extensions,
            line_comment: contribution.line_comment.clone(),
            block_comment: contribution.block_comment.clone(),
            queries,
            grammar,
            extension: extension.to_owned(),
        })
    }

    /// Reads the language server an extension brings.
    ///
    /// The program of the server is **in the folder of the extension**: the
    /// editor does not run a program of the machine because an extension said
    /// so, and a manifest that points somewhere else is refused.
    fn read_language_server(
        extension: &str,
        contribution: &mobius_extensions::LanguageServerContribution,
        folder: &Path,
    ) -> Result<LanguageServerOf, String> {
        let Some(program) = inside_the_folder(folder, &contribution.program) else {
            return Err(format!(
                "扩展 {extension} 的语言服务器 {} 的程序 {} 不在扩展的文件夹里",
                contribution.id, contribution.program
            ));
        };
        let languages: Vec<String> = contribution
            .languages
            .iter()
            .map(|language| language.trim().to_owned())
            .filter(|language| !language.is_empty())
            .collect();
        if languages.is_empty() {
            return Err(format!(
                "扩展 {extension} 的语言服务器 {} 没有说是哪些语言的",
                contribution.id
            ));
        }
        let label = contribution
            .label
            .clone()
            .filter(|label| !label.trim().is_empty())
            .unwrap_or_else(|| contribution.id.clone());
        Ok(LanguageServerOf {
            id: contribution.id.clone(),
            label,
            languages,
            program,
            args: contribution.args.clone(),
            env: contribution.env.clone(),
            extension: extension.to_owned(),
        })
    }

    /// Reads the snippets of an extension.
    ///
    /// The file is a file of snippets of the shape VS Code uses: a table of
    /// **name → snippet**. A snippet says the words that bring it out (`prefix`),
    /// the text of it (`body`), and what it is for (`description`).
    fn read_snippets(
        extension: &str,
        language: &str,
        path: &Path,
    ) -> Result<Vec<SnippetOf>, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("扩展 {extension} 的片段读不出来：{error}"))?;
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| format!("扩展 {extension} 的片段不是 JSON：{error}"))?;
        let Some(table) = value.as_object() else {
            return Err(format!("扩展 {extension} 的片段不是一个表"));
        };
        let mut snippets = Vec::new();
        for (name, entry) in table {
            let Some(entry) = entry.as_object() else {
                return Err(format!("扩展 {extension} 的片段 {name} 不是一个东西"));
            };
            let prefixes = prefixes_of(entry.get("prefix"));
            if prefixes.is_empty() {
                return Err(format!("扩展 {extension} 的片段 {name} 没有说前缀"));
            }
            let Some(body) = body_of(entry.get("body")) else {
                return Err(format!("扩展 {extension} 的片段 {name} 没有正文"));
            };
            let description = entry
                .get("description")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            snippets.push(SnippetOf {
                language: language.to_owned(),
                name: name.clone(),
                prefixes,
                body,
                description,
                extension: extension.to_owned(),
            });
        }
        Ok(snippets)
    }

    /// The words that bring a snippet out.
    fn prefixes_of(value: Option<&serde_json::Value>) -> Vec<String> {
        match value {
            Some(serde_json::Value::String(prefix)) => {
                let prefix = prefix.trim();
                if prefix.is_empty() {
                    Vec::new()
                } else {
                    vec![prefix.to_owned()]
                }
            }
            Some(serde_json::Value::Array(prefixes)) => prefixes
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|prefix| !prefix.is_empty())
                .map(str::to_owned)
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The text of a snippet.
    ///
    /// The body is either one text or a list of lines: a snippet of more than
    /// one line is written as a list, and the lines are put back together.
    fn body_of(value: Option<&serde_json::Value>) -> Option<String> {
        match value {
            Some(serde_json::Value::String(body)) => Some(body.clone()),
            Some(serde_json::Value::Array(lines)) => {
                let lines: Vec<String> = lines
                    .iter()
                    .map(|line| match line {
                        serde_json::Value::String(line) => line.clone(),
                        other => other.to_string(),
                    })
                    .collect();
                Some(lines.join("\n"))
            }
            _ => None,
        }
    }

    /// Reads the grammar an extension adds.
    fn read_grammar(extension: &str, language: &str, path: &Path) -> Result<GrammarOf, String> {
        let source = std::fs::read_to_string(path)
            .map_err(|error| format!("扩展 {extension} 的语法读不出来：{error}"))?;
        if source.trim().is_empty() {
            return Err(format!("扩展 {extension} 的语法是空的"));
        }
        Ok(GrammarOf {
            language: language.to_owned(),
            path: path.to_path_buf(),
            source,
            extension: extension.to_owned(),
        })
    }

    /// The path of a file of an extension, when it is inside the folder of it.
    ///
    /// A path that climbs out of the folder is refused: the file an extension
    /// brings is the one that is in its own folder, and a manifest that points
    /// somewhere else is pointing at something that is not its own.
    pub fn inside_the_folder(folder: &Path, relative: &str) -> Option<PathBuf> {
        let path = Path::new(relative);
        if path.is_absolute() {
            return None;
        }
        let mut out = folder.to_path_buf();
        for part in path.components() {
            match part {
                std::path::Component::Normal(part) => out.push(part),
                std::path::Component::CurDir => {}
                // A path that climbs out of the folder of the extension is not a
                // file of the extension.
                _ => return None,
            }
        }
        Some(out)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use mobius_extensions::{Manifest, parse};

        /// An extension as the discovery found it.
        fn installed(folder: &Path, manifest: &str) -> Installed {
            let loaded = parse(manifest);
            let manifest: Manifest = loaded.manifest.expect("the manifest is whole");
            Installed {
                folder: folder.to_path_buf(),
                manifest,
                enabled: true,
            }
        }

        fn a_manifest(extra: &str) -> String {
            format!(
                r#"{{
                    "name": "one",
                    "version": "1.0.0",
                    "engines": {{ "codeweaver": ">=0.10.0" }},
                    {extra}
                }}"#
            )
        }

        #[test]
        fn a_language_says_which_files_are_in_it() {
            let folder = Path::new("C:/ext/one");
            let installed = installed(
                folder,
                &a_manifest(
                    r#""contributes": { "languages": [ { "id": "rust", "extensions": [".rs"] } ] }"#,
                ),
            );
            let contributions = Contributions::of(&[installed]);
            assert_eq!(contributions.languages.len(), 1);
            assert_eq!(
                contributions.language_of(Path::new("a/b.rs")),
                Some(mobius_syntax::registry::language_of("rust").expect("rust is there"))
            );
            assert_eq!(contributions.language_of(Path::new("a/b.py")), None);
        }

        #[test]
        fn an_extension_that_is_off_adds_nothing() {
            let folder = Path::new("C:/ext/one");
            let mut installed = installed(
                folder,
                &a_manifest(
                    r#""contributes": { "languages": [ { "id": "rust", "extensions": [".rs"] } ] }"#,
                ),
            );
            installed.enabled = false;
            let contributions = Contributions::of(&[installed]);
            assert!(contributions.languages.is_empty());
        }

        #[test]
        fn a_language_the_editor_does_not_know_is_taken_in() {
            let folder = Path::new("C:/ext/one");
            let installed = installed(
                folder,
                &a_manifest(
                    r#""contributes": { "languages": [ { "id": "brainfuck", "extensions": [".bf"] } ] }"#,
                ),
            );
            let contributions = Contributions::of(&[installed]);
            assert_eq!(contributions.languages.len(), 1, "the language is taken in");
            let language = &contributions.languages[0];
            assert_eq!(language.id, "brainfuck");
            assert_eq!(language.extensions, vec![".bf".to_owned()]);
            assert!(
                language.language.is_none(),
                "the editor does not know this language"
            );
            assert!(
                contributions.refusals.is_empty(),
                "got {:?}",
                contributions.refusals
            );
        }

        #[test]
        fn the_grammar_of_a_language_outside_the_folder_of_the_extension_is_refused() {
            let folder = Path::new("C:/ext/one");
            let installed = installed(
                folder,
                &a_manifest(
                    r#""contributes": { "languages": [ { "id": "mylang", "extensions": [".ml"],
                        "grammar": "../../secret.wasm" } ] }"#,
                ),
            );
            let contributions = Contributions::of(&[installed]);
            assert!(contributions.languages.is_empty());
            assert!(
                contributions
                    .refusals
                    .iter()
                    .any(|refusal| refusal.contains("文件夹")),
                "got {:?}",
                contributions.refusals
            );
        }

        #[test]
        fn the_queries_of_a_language_outside_the_folder_of_the_extension_are_refused() {
            let folder = Path::new("C:/ext/one");
            let installed = installed(
                folder,
                &a_manifest(
                    r#""contributes": { "languages": [ { "id": "mylang", "extensions": [".ml"],
                        "queries": ["../secret.scm"] } ] }"#,
                ),
            );
            let contributions = Contributions::of(&[installed]);
            assert!(contributions.languages.is_empty());
            assert!(
                contributions
                    .refusals
                    .iter()
                    .any(|refusal| refusal.contains("文件夹")),
                "got {:?}",
                contributions.refusals
            );
        }

        #[test]
        fn the_language_server_of_an_extension_is_read() {
            let folder = crate::testing::scratch_dir("language-server-of-an-extension");
            let installed = installed(
                &folder,
                &a_manifest(
                    r#""contributes": { "languageServers": [ { "id": "one.server", "label": "One",
                        "languages": [ "mylang" ], "program": "server.exe", "args": [ "--stdio" ],
                        "env": { "ONE_TOKEN": "abc" } } ] }"#,
                ),
            );
            let contributions = Contributions::of(&[installed]);
            assert_eq!(
                contributions.servers.len(),
                1,
                "got {:?}",
                contributions.servers
            );
            let server = &contributions.servers[0];
            assert_eq!(server.id, "one.server");
            assert_eq!(server.languages, vec!["mylang".to_owned()]);
            assert_eq!(server.args, vec!["--stdio".to_owned()]);
            assert_eq!(
                server.env,
                vec![("ONE_TOKEN".to_owned(), "abc".to_owned())],
                "the server is given the variables it declared"
            );
            assert!(
                server.program.ends_with("server.exe"),
                "the program is in the folder of the extension: {:?}",
                server.program
            );
            assert!(
                contributions.server_for("mylang").is_some(),
                "the server is found by the name of the language"
            );
            assert!(contributions.server_for("rust").is_none());
        }

        #[test]
        fn the_program_of_a_language_server_outside_the_folder_is_refused() {
            let folder = Path::new("C:/ext/one");
            let installed = installed(
                folder,
                &a_manifest(
                    r#""contributes": { "languageServers": [ { "id": "one.server",
                        "languages": [ "mylang" ], "program": "../../evil.exe" } ] }"#,
                ),
            );
            let contributions = Contributions::of(&[installed]);
            assert!(contributions.servers.is_empty());
            assert!(
                contributions
                    .refusals
                    .iter()
                    .any(|refusal| refusal.contains("文件夹")),
                "got {:?}",
                contributions.refusals
            );
        }

        #[test]
        fn the_extensions_of_a_language_may_be_written_with_or_without_the_dot() {
            let folder = Path::new("C:/ext/one");
            let installed = installed(
                folder,
                &a_manifest(
                    r#""contributes": { "languages": [ { "id": "rust", "extensions": ["rs"] } ] }"#,
                ),
            );
            let contributions = Contributions::of(&[installed]);
            assert_eq!(
                contributions.language_of(Path::new("a/b.rs")),
                Some(mobius_syntax::registry::language_of("rust").expect("rust is there"))
            );
        }

        #[test]
        fn the_snippets_of_an_extension_become_items_of_a_list() {
            let folder = crate::testing::scratch_dir("snippets-of-an-extension");
            let file = folder.join("rust.json");
            std::fs::write(
                &file,
                r#"{
                    "打印": {
                        "prefix": ["dbg", "dbgp"],
                        "body": ["dbg!($1);", "$2"],
                        "description": "打印一个值"
                    }
                }"#,
            )
            .expect("the file is written");
            let installed = installed(
                &folder,
                &a_manifest(
                    r#""contributes": { "snippets": [ { "language": "rust", "path": "rust.json" } ] }"#,
                ),
            );
            let contributions = Contributions::of(&[installed]);
            assert_eq!(contributions.snippets.len(), 1);
            let items = contributions.items_of("rust");
            assert_eq!(items.len(), 2, "one item for every prefix");
            assert_eq!(items[0].label, "dbg");
            assert_eq!(items[0].insert_text.as_deref(), Some("dbg!($1);\n$2"));
            assert_eq!(items[0].insert_text_format, Some(2));
            assert!(contributions.items_of("python").is_empty());
        }

        #[test]
        fn the_queries_of_an_extension_are_added_to_the_language() {
            let folder = crate::testing::scratch_dir("queries-of-an-extension");
            let file = folder.join("extra.scm");
            std::fs::write(&file, "(identifier) @function").expect("the file is written");
            let installed = installed(
                &folder,
                &a_manifest(
                    r#""contributes": { "grammars": [ { "language": "rust", "path": "extra.scm" } ] }"#,
                ),
            );
            let contributions = Contributions::of(&[installed]);
            assert_eq!(contributions.grammars.len(), 1);
            assert_eq!(contributions.queries_of("rust").len(), 1);
            assert!(contributions.queries_of("python").is_empty());
        }

        #[test]
        fn a_file_outside_the_folder_of_the_extension_is_refused() {
            let folder = Path::new("C:/ext/one");
            let installed = installed(
                folder,
                &a_manifest(
                    r#""contributes": { "snippets": [ { "language": "rust", "path": "../../secret.json" } ] }"#,
                ),
            );
            let contributions = Contributions::of(&[installed]);
            assert!(contributions.snippets.is_empty());
            assert!(
                contributions
                    .refusals
                    .iter()
                    .any(|refusal| refusal.contains("文件夹")),
                "got {:?}",
                contributions.refusals
            );
        }

        #[test]
        fn a_path_inside_the_folder_is_kept() {
            let folder = Path::new("C:/ext/one");
            let path = inside_the_folder(folder, "./snippets/rust.json");
            assert_eq!(path, Some(PathBuf::from("C:/ext/one/snippets/rust.json")));
        }

        #[test]
        fn a_path_that_climbs_out_is_refused() {
            let folder = Path::new("C:/ext/one");
            assert_eq!(inside_the_folder(folder, "../other/file.json"), None);
            assert_eq!(inside_the_folder(folder, "C:/other/file.json"), None);
        }
    }
}

pub(crate) mod extension_icons {
    //! The pictures the extensions bring.
    //!
    //! An extension may bring an icon of its own: a **PNG** or an **SVG** in
    //! the folder of the extension. The editor draws it in the place where the
    //! glyph of the icon font would be, so that a person can tell whose view
    //! they are looking at.
    //!
    //! The two kinds are not the same:
    //!
    //! * A **PNG** is a picture with colours of its own. The editor draws it as
    //!   it is.
    //! * An **SVG** is a **mask**: it says a shape, and the editor gives it the
    //!   colour of the bar it is drawn on. A black icon that is invisible in a
    //!   dark theme is not an icon.

    use std::path::Path;

    /// One picture, in the pixels the GPU wants.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Picture {
        /// The width of the picture, in pixels.
        pub width: u32,
        /// The height of the picture, in pixels.
        pub height: u32,
        /// The pixels: four bytes each, red, green, blue and alpha.
        pub rgba: Vec<u8>,
        /// Whether the picture is a **mask**.
        ///
        /// The colours of a mask do not matter, only its shape does: the editor
        /// gives it the colour of the bar it is drawn on.
        pub mask: bool,
    }

    impl Picture {
        /// The picture in the colour of the bar it is drawn on.
        ///
        /// A picture that is not a mask keeps the colours it came with.
        pub fn in_the_colour_of(&self, red: u8, green: u8, blue: u8) -> Vec<u8> {
            if !self.mask {
                return self.rgba.clone();
            }
            let mut rgba = self.rgba.clone();
            for pixel in rgba.chunks_exact_mut(4) {
                pixel[0] = red;
                pixel[1] = green;
                pixel[2] = blue;
            }
            rgba
        }
    }

    /// Reads a picture of an extension and makes it the size the bar wants.
    ///
    /// The name of the file says what it is: a `.png` is a picture and a `.svg`
    /// is a mask. A picture that cannot be read is **said out loud**: an
    /// extension with a broken icon still is an extension, and the icon of the
    /// extensions is drawn in its place.
    pub fn read_a_picture(path: &Path, size: u32) -> Result<Picture, String> {
        let size = size.max(1);
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if name.ends_with(".svg") {
            read_an_svg(path, size)
        } else {
            read_a_png(path, size)
        }
    }

    /// Reads a PNG and makes it the size the bar wants.
    fn read_a_png(path: &Path, size: u32) -> Result<Picture, String> {
        let reader = image::ImageReader::open(path)
            .map_err(|error| format!("图标 {} 打不开：{error}", path.display()))?
            .with_guessed_format()
            .map_err(|error| format!("图标 {} 的格式认不出来：{error}", path.display()))?;
        let picture = reader
            .decode()
            .map_err(|error| format!("图标 {} 读不出来：{error}", path.display()))?;
        let picture = picture.resize_exact(size, size, image::imageops::FilterType::Triangle);
        Ok(Picture {
            width: size,
            height: size,
            rgba: picture.to_rgba8().into_raw(),
            mask: false,
        })
    }

    /// Reads an SVG and draws it at the size the bar wants.
    fn read_an_svg(path: &Path, size: u32) -> Result<Picture, String> {
        let data = std::fs::read(path)
            .map_err(|error| format!("图标 {} 读不出来：{error}", path.display()))?;
        let tree = usvg::Tree::from_data(&data, &usvg::Options::default())
            .map_err(|error| format!("图标 {} 不是能画的 SVG：{error}", path.display()))?;
        let mut pixmap = tiny_skia::Pixmap::new(size, size)
            .ok_or_else(|| format!("图标 {} 画不出来：画布建不起来", path.display()))?;
        let drawn = tree.size();
        let longest = drawn.width().max(drawn.height()).max(1.0);
        let scale = size as f32 / longest;
        let transform = tiny_skia::Transform::from_scale(scale, scale);
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        // The pixels of the canvas are **premultiplied**: the colour of a pixel
        // that is half covered is half the colour it really has. The shader of
        // the pictures wants the colours as they are, so they are divided back.
        let mut rgba = Vec::with_capacity(size as usize * size as usize * 4);
        for pixel in pixmap.pixels() {
            let color = pixel.demultiply();
            rgba.push(color.red());
            rgba.push(color.green());
            rgba.push(color.blue());
            rgba.push(color.alpha());
        }
        Ok(Picture {
            width: size,
            height: size,
            rgba,
            mask: true,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn a_scratch(name: &str) -> std::path::PathBuf {
            let folder = crate::testing::scratch_dir(&format!("extension-icons-{name}"));
            folder.join(name)
        }

        #[test]
        fn a_png_is_read_and_made_the_size_the_bar_wants() {
            let path = a_scratch("one.png");
            let picture = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
            picture.save(&path).expect("the picture is written");
            let read = read_a_picture(&path, 16).expect("the picture is read");
            assert_eq!(read.width, 16);
            assert_eq!(read.height, 16);
            assert_eq!(read.rgba.len(), 16 * 16 * 4);
            assert!(!read.mask, "a png keeps its own colours");
            assert_eq!(read.rgba[0], 10);
            assert_eq!(read.rgba[3], 255);
        }

        #[test]
        fn an_svg_is_drawn_as_a_mask() {
            let path = a_scratch("one.svg");
            std::fs::write(
                &path,
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#000000"/></svg>"##,
            )
            .expect("the file is written");
            let read = read_a_picture(&path, 20).expect("the picture is drawn");
            assert_eq!(read.width, 20);
            assert!(read.mask, "an svg is a mask");
            // The shape is there: the alpha of the middle is not zero.
            let middle = ((10 * 20) + 10) * 4;
            assert_eq!(read.rgba[middle + 3], 255, "the middle is covered");
            // The mask takes the colour of the bar it is drawn on.
            let colored = read.in_the_colour_of(1, 2, 3);
            assert_eq!(&colored[0..3], &[1, 2, 3]);
            assert_eq!(colored[3], 255);
        }

        #[test]
        fn a_picture_that_is_not_there_says_so() {
            let said = read_a_picture(Path::new("C:/this-picture-is-not-there-at-all.png"), 16)
                .expect_err("there is no picture");
            assert!(said.contains("打不开"), "got {said}");
        }
    }
}

pub(crate) mod extension_net {
    //! The network, for the extensions that ask for it.
    //!
    //! The request goes on a thread of its own: the window must not wait for the
    //! network, and an extension that asks for a slow address must not freeze
    //! the editor. The answer comes back through a channel, and the window
    //! collects it the same way it collects what the language server says.

    use std::sync::mpsc::{Receiver, Sender, channel};

    /// What the network said, and which question it answers.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Answered {
        /// The extension that asked.
        pub extension: String,
        /// The number of the question the answer belongs to.
        pub id: u64,
        /// What was said: the answer, or why there is none.
        pub answer: Result<serde_json::Value, String>,
    }

    /// The place the answers of the network come to.
    pub struct Answers {
        sender: Sender<Answered>,
        receiver: Receiver<Answered>,
    }

    impl Default for Answers {
        fn default() -> Self {
            Answers::new()
        }
    }

    impl Answers {
        /// A place where nothing has come in yet.
        pub fn new() -> Answers {
            let (sender, receiver) = channel();
            Answers { sender, receiver }
        }

        /// The handle the thread of the request sends the answer through.
        pub fn sender(&self) -> &Sender<Answered> {
            &self.sender
        }

        /// Takes the answers that came in, without waiting.
        pub fn drain(&self) -> Vec<Answered> {
            self.receiver.try_iter().collect()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn an_answer_that_came_in_is_taken_out() {
            let answers = Answers::new();
            answers
                .sender()
                .send(Answered {
                    extension: "one".to_owned(),
                    id: 7,
                    answer: Ok(serde_json::json!({ "status": 200 })),
                })
                .expect("the answer is sent");
            let taken = answers.drain();
            assert_eq!(taken.len(), 1);
            assert_eq!(taken[0].extension, "one");
            assert_eq!(taken[0].id, 7);
            assert!(answers.drain().is_empty(), "it is taken only once");
        }
    }
}

pub(crate) mod extension_process {
    //! The processes the extensions start.
    //!
    //! An extension that asks for a process does not start one itself: it asks
    //! the **editor** to start it, and the editor holds the handle. A process is
    //! something a person has to be able to see and to stop, and the editor is
    //! the one that knows which extension it belongs to.
    //!
    //! The rules are short:
    //!
    //! * **The program has to be named.** A process without a command is not a
    //!   process.
    //! * **The folder it runs in has to be there.** A process that is started in
    //!   a folder that does not exist would fail later, in a way nobody could
    //!   account for.
    //! * **The editor keeps the handle.** The process belongs to the extension
    //!   that asked for it, and the editor stops it when the extension goes.

    use std::path::Path;
    use std::process::{Child, Command, Stdio};

    /// One process an extension started.
    #[derive(Debug)]
    pub struct Spawned {
        /// The extension that asked for it.
        pub extension: String,
        /// What was run.
        pub command: String,
        /// The process itself.
        pub child: Child,
    }

    impl Spawned {
        /// The number of the process, as the system names it.
        pub fn pid(&self) -> u32 {
            self.child.id()
        }

        /// Whether the process is still running.
        ///
        /// A process that has ended is **taken back**: the editor does not leave
        /// the shell of a process that is gone behind.
        pub fn is_running(&mut self) -> bool {
            matches!(self.child.try_wait(), Ok(None))
        }
    }

    /// Starts a process for an extension.
    ///
    /// The process does not take the terminal of the editor: its output goes
    /// nowhere, and the person is not shown a window that pops up over the
    /// editor. What the person gets is the number of the process, and the
    /// process itself is the editor's to hold.
    pub fn spawn(
        extension: &str,
        command: &str,
        args: &[String],
        cwd: Option<&str>,
    ) -> Result<Spawned, String> {
        let command = command.trim();
        if command.is_empty() {
            return Err("要起一个进程，得说清是什么：command 不是命令".to_owned());
        }
        let mut process = Command::new(command);
        process
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(cwd) = cwd {
            let folder = Path::new(cwd);
            if !folder.is_dir() {
                return Err(format!(
                    "扩展 {extension} 要在 {cwd} 里起进程，那里不是一个文件夹"
                ));
            }
            process.current_dir(folder);
        }
        let child = process
            .spawn()
            .map_err(|error| format!("扩展 {extension} 起不来进程 {command}：{error}"))?;
        Ok(Spawned {
            extension: extension.to_owned(),
            command: command.to_owned(),
            child,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_process_without_a_command_is_refused() {
            let said = spawn("one", "  ", &[], None).expect_err("there is no command");
            assert!(said.contains("command"), "got {said}");
        }

        #[test]
        fn a_process_in_a_folder_that_is_not_there_is_refused() {
            let said = spawn(
                "one",
                "cmd",
                &[],
                Some("C:/this-folder-is-not-there-at-all"),
            )
            .expect_err("the folder is not there");
            assert!(said.contains("不是一个文件夹"), "got {said}");
        }

        #[test]
        fn a_process_is_started_and_the_editor_holds_it() {
            let mut spawned = spawn("one", "cmd", &["/c".to_owned(), "exit".to_owned()], None)
                .expect("the process starts");
            assert!(spawned.pid() > 0);
            assert_eq!(spawned.extension, "one");
            // The editor holds the handle: the process is asked whether it is
            // still there.
            let _ = spawned.is_running();
        }
    }
}
