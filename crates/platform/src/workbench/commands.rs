//! The commands of the editor.
//!
//! A command is one thing the editor can do. It has a name for the person
//! (`title`), a name for the code (`id`), the key that runs it (`keybinding`)
//! and the condition that says when it can be used (`when`).
//!
//! The registry knows nothing about the editor itself: it says which command
//! is which, and whether it can be used right now. That keeps it testable
//! without a window, and it keeps the keys in one place instead of in twenty
//! branches that each know one feature.

use crate::when::{Clause, ContextKeys, ContextValue, parse_clause};

/// A key with the modifiers that go with it.
///
/// It is written the way a person writes it: `ctrl+shift+p`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keybinding {
    /// Whether the control key is part of it.
    pub ctrl: bool,
    /// Whether the alt key is part of it.
    pub alt: bool,
    /// Whether the shift key is part of it.
    pub shift: bool,
    /// Whether the command key is part of it.
    pub cmd: bool,
    /// The key itself: a letter, a digit, or the name of a key (`f9`).
    pub key: String,
}

impl Keybinding {
    /// Reads a keybinding from the way it is written: `ctrl+shift+p`.
    ///
    /// A keybinding that cannot be read is **said to be wrong**: which part
    /// of it is not a key is named, so that the person can fix it.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut binding = Keybinding {
            ctrl: false,
            alt: false,
            shift: false,
            cmd: false,
            key: String::new(),
        };
        let parts: Vec<String> = text
            .split('+')
            .map(|part| part.trim().to_lowercase())
            .collect();
        if parts.is_empty() {
            return Err(format!("键位是空的：{text}"));
        }
        for (index, part) in parts.iter().enumerate() {
            let is_the_key = index + 1 == parts.len();
            if !is_the_key {
                match part.as_str() {
                    "ctrl" | "control" => binding.ctrl = true,
                    "alt" | "option" => binding.alt = true,
                    "shift" => binding.shift = true,
                    "cmd" | "command" | "meta" | "win" | "super" => binding.cmd = true,
                    other => return Err(format!("键位 {text} 里的 {other} 不是修饰键")),
                }
                continue;
            }
            if part.is_empty() {
                return Err(format!("键位 {text} 里没有键"));
            }
            binding.key = part.clone();
        }
        Ok(binding)
    }

    /// The keybinding as a person reads it: `Ctrl+Shift+P`.
    pub fn text(&self) -> String {
        let mut text = String::new();
        if self.ctrl {
            text.push_str("Ctrl+");
        }
        if self.alt {
            text.push_str("Alt+");
        }
        if self.shift {
            text.push_str("Shift+");
        }
        if self.cmd {
            text.push_str("Cmd+");
        }
        text.push_str(&the_name_of_the_key(&self.key));
        text
    }

    /// Whether this keybinding is the key that was pressed.
    pub fn matches(&self, pressed: &PressedKey) -> bool {
        if self.ctrl != pressed.ctrl
            || self.alt != pressed.alt
            || self.shift != pressed.shift
            || self.cmd != pressed.cmd
        {
            return false;
        }
        if let Some(letter) = pressed.letter {
            // A letter is only the key of a binding that names one letter.
            // `f2` is the F2 key: the letter `f` is not it, and a binding
            // that names one letter must be that letter and no more.
            let mut named = self.key.chars();
            let first = named.next();
            if named.next().is_some() {
                return false;
            }
            let Some(key) = first else {
                return false;
            };
            if key.eq_ignore_ascii_case(&letter) {
                return true;
            }
            // Shift turns some keys into other characters: the backslash into
            // the pipe, the comma into the smaller-than sign. A binding that
            // names the key is still that key when the keyboard gives the
            // character that shift makes of it — otherwise `ctrl+shift+\` can
            // never be pressed on a keyboard that says `|`.
            if !key.is_ascii_alphanumeric() && !letter.is_ascii_alphanumeric() {
                return the_key_of(letter).eq_ignore_ascii_case(&key);
            }
            false
        } else {
            match pressed.name.as_deref() {
                Some(name) => self.key == name,
                None => false,
            }
        }
    }
}

/// The name of a key, the way a person reads it.
///
/// A letter is written in capitals (`P`), a key that has a name is written
/// the way VS Code writes it (`PageDown`, `ArrowLeft`). Writing every name in
/// capitals would say `Ctrl+PAGEDOWN`, which reads like a shout.
fn the_name_of_the_key(key: &str) -> String {
    match key {
        "pagedown" => "PageDown".to_owned(),
        "pageup" => "PageUp".to_owned(),
        "arrowleft" => "ArrowLeft".to_owned(),
        "arrowright" => "ArrowRight".to_owned(),
        "arrowup" => "ArrowUp".to_owned(),
        "arrowdown" => "ArrowDown".to_owned(),
        "backspace" => "Backspace".to_owned(),
        "escape" => "Escape".to_owned(),
        "delete" => "Delete".to_owned(),
        "space" => "Space".to_owned(),
        "tab" => "Tab".to_owned(),
        "home" => "Home".to_owned(),
        "end" => "End".to_owned(),
        other if other.chars().count() == 1 => other.to_uppercase(),
        other => {
            // A key that has a name but is not one of the ones above: the
            // first letter is capitalized and the rest is left as it is.
            let mut characters = other.chars();
            match characters.next() {
                Some(first) => first.to_uppercase().chain(characters).collect(),
                None => String::new(),
            }
        }
    }
}

/// The key a character is on, when the character is one that shift makes.
///
/// The keyboard of the United States says one thing without shift and another
/// with it: the backslash is a pipe with shift. A shortcut that names the
/// key (`ctrl+shift+\`) has to be found when the keyboard gives the character
/// that shift makes of it (`|`).
fn the_key_of(character: char) -> char {
    match character {
        '!' => '1',
        '@' => '2',
        '#' => '3',
        '$' => '4',
        '%' => '5',
        '^' => '6',
        '&' => '7',
        '*' => '8',
        '(' => '9',
        ')' => '0',
        '_' => '-',
        '+' => '=',
        '{' => '[',
        '}' => ']',
        '|' => '\\',
        ':' => ';',
        '"' => '\'',
        '<' => ',',
        '>' => '.',
        '?' => '/',
        '~' => '`',
        _ => character,
    }
}

/// The key that was pressed, and the modifiers that were held with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PressedKey {
    /// The letter that was pressed, when it was a letter or a digit.
    pub letter: Option<char>,
    /// The name of the key that was pressed, when it had one (`f9`).
    pub name: Option<String>,
    /// Whether the control key was held.
    pub ctrl: bool,
    /// Whether the alt key was held.
    pub alt: bool,
    /// Whether the shift key was held.
    pub shift: bool,
    /// Whether the command key was held.
    pub cmd: bool,
}

/// When a command can be used.
///
/// The five coarse conditions are what the editor has always had. A
/// [`Clause`] is the same thing written out in words: it says what has to
/// be true right now, in the language of context keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum When {
    /// It can always be used.
    Always,
    /// A file is open.
    HasFile,
    /// There is a name at the caret, to rename it.
    HasNameAtCaret,
    /// The file belongs to a repository, so the changes of it can be shown.
    HasRepository,
    /// A workspace is open, so its folders can be changed.
    HasWorkspace,
    /// The keyboard is on the tree of the Explorer.
    ///
    /// The keys of the tree are the keys of the text otherwise: F2 renames
    /// the file that is picked while the tree has the keys, and the name at
    /// the caret while the text has them. A command with this condition does
    /// not take a key at all while the tree does not have it.
    ExplorerFocus,
    /// The keyboard is on the text of the editor.
    ///
    /// A key that says "the whole text" — Ctrl+A — means the text of the
    /// document while the document has the keyboard. While the tree of the
    /// Explorer has it, the same key says "every file of the tree", the way
    /// VS Code says it.
    EditorTextFocus,
    /// A condition written out in words.
    Clause(Clause),
}

/// What the commands may ask about.
///
/// The editor tells the registry what is true right now; the registry says
/// which commands that lets it run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// Whether a file is open.
    pub has_file: bool,
    /// Whether there is a name at the caret.
    pub has_name_at_caret: bool,
    /// Whether the open file belongs to a repository.
    pub has_repository: bool,
    /// Whether a workspace is open.
    pub has_workspace: bool,
}

impl When {
    /// Whether the command can be used with what is true right now.
    ///
    /// A clause is **not** judged here: the context keys are not in this
    /// answer, so a clause cannot be read one way or the other. It is let
    /// through, so that a command with a clause is not made unusable by a
    /// caller that has no keys to give.
    /// [`When::allows_with`] is the full answer.
    pub fn allows(&self, context: &Context) -> bool {
        match self {
            When::Always => true,
            When::HasFile => context.has_file,
            When::HasNameAtCaret => context.has_name_at_caret,
            When::HasRepository => context.has_repository,
            When::HasWorkspace => context.has_workspace,
            // The tree is not asked about here: this answer has no keys.
            When::ExplorerFocus => true,
            // The text is not asked about here either.
            When::EditorTextFocus => true,
            When::Clause(_) => true,
        }
    }

    /// Whether the command can be used, with the context keys as well.
    ///
    /// This is the full answer: the coarse conditions are read from the
    /// context, and a clause is read from the keys.
    pub fn allows_with(&self, context: &Context, keys: &ContextKeys) -> bool {
        match self {
            When::Always => true,
            When::HasFile => context.has_file,
            When::HasNameAtCaret => context.has_name_at_caret,
            When::HasRepository => context.has_repository,
            When::HasWorkspace => context.has_workspace,
            When::ExplorerFocus => keys
                .get("explorerFocus")
                .is_some_and(|value| matches!(value, ContextValue::Bool(true))),
            When::EditorTextFocus => keys
                .get("editorTextFocus")
                .is_some_and(|value| matches!(value, ContextValue::Bool(true))),
            When::Clause(clause) => clause.allows(keys),
        }
    }
}

/// A command of the editor.
#[derive(Clone, Debug)]
pub struct Command {
    /// The name of the command, for the code: `editor.format`.
    pub id: String,
    /// The name of the command, for the person: 「格式化文档」.
    pub title: String,
    /// The group the command belongs to, for the person: 「编辑」.
    pub category: String,
    /// The key that runs it, when it has one.
    pub keybinding: Option<Keybinding>,
    /// When it can be used.
    pub when: When,
}

impl Command {
    /// A command with the given name and id.
    pub fn new(id: &str, title: &str, category: &str) -> Self {
        Command {
            id: id.to_owned(),
            title: title.to_owned(),
            category: category.to_owned(),
            keybinding: None,
            when: When::Always,
        }
    }

    /// The command with the key that runs it.
    pub fn with_key(mut self, keybinding: &str) -> Result<Self, String> {
        self.keybinding = Some(Keybinding::parse(keybinding)?);
        Ok(self)
    }

    /// The command that can only be used when something is true.
    pub fn when(mut self, when: When) -> Self {
        self.when = when;
        self
    }

    /// The command that can only be used when a written condition holds.
    ///
    /// The condition is written the way VS Code writes it:
    /// `editorTextFocus && !editorReadonly`. A condition that cannot be read
    /// is **said to be wrong**, so that the person can fix it.
    ///
    /// Only the registry's tests ask for it today: the commands of the editor
    /// are given their conditions where they are written.
    #[allow(dead_code)]
    pub fn when_clause(mut self, text: &str) -> Result<Self, String> {
        self.when = When::Clause(parse_clause(text)?);
        Ok(self)
    }

    /// The key of the command the way a person reads it, when it has one.
    pub fn key_text(&self) -> Option<String> {
        self.keybinding.as_ref().map(Keybinding::text)
    }
}

/// Two commands that want the same key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The key both of them want.
    pub keybinding: Keybinding,
    /// The command that was registered first.
    pub first: String,
    /// The command that came later.
    pub second: String,
}

/// The commands of the editor.
///
/// The commands are kept in the order of their ids: the list a person reads
/// is the same wherever it is shown, and the tests do not depend on the order
/// the commands were added in.
#[derive(Clone, Debug, Default)]
pub struct CommandRegistry {
    commands: Vec<Command>,
}

impl CommandRegistry {
    /// A registry without any command in it.
    pub fn new() -> Self {
        Self {
            commands: Vec::new(),
        }
    }

    /// Adds a command.
    ///
    /// A command whose id is already there is **refused**: two commands with
    /// one name are two commands, and only one of them can be the one that
    /// the code asks for.
    pub fn register(&mut self, command: Command) -> Result<(), String> {
        if self
            .commands
            .iter()
            .any(|existing| existing.id == command.id)
        {
            return Err(format!("命令 {} 已经有一个了", command.id));
        }
        let place = self
            .commands
            .iter()
            .position(|existing| existing.id > command.id)
            .unwrap_or(self.commands.len());
        self.commands.insert(place, command);
        Ok(())
    }

    /// Takes a command out.
    ///
    /// A command that is not there is not a mistake: the caller asked for a
    /// command to be gone, and it is gone. The command table is read by the
    /// panel, so a command that is taken out is a command the person cannot
    /// find any more — which is what switching an extension off has to do.
    pub fn unregister(&mut self, id: &str) -> bool {
        let Some(place) = self.commands.iter().position(|command| command.id == id) else {
            return false;
        };
        self.commands.remove(place);
        true
    }

    /// All the commands, in the order of their ids.
    pub fn all(&self) -> &[Command] {
        &self.commands
    }

    /// The command with that id.
    pub fn get(&self, id: &str) -> Option<&Command> {
        self.commands.iter().find(|command| command.id == id)
    }

    /// The command that the key runs, if there is one.
    /// The first command whose key is the one that was pressed.
    ///
    /// The window reads every command that matches instead of only the first
    /// one: the tree of the Explorer and the text share keys, and which one
    /// has it is said by their conditions. This is the shortcut for the
    /// callers that know there is only one.
    #[cfg(test)]
    pub fn by_key<'a>(&'a self, pressed: &'a PressedKey) -> Option<&'a Command> {
        self.matching(pressed).next()
    }

    /// Every command whose key is the one that was pressed, in the order they
    /// were registered.
    ///
    /// A key can mean more than one thing: F2 renames a name in the text and
    /// a file in the tree, and which one it is depends on the part of the
    /// window that has the keyboard. The caller reads the conditions of the
    /// commands and picks the one that is in force.
    pub fn matching<'a>(
        &'a self,
        pressed: &'a PressedKey,
    ) -> impl Iterator<Item = &'a Command> + 'a {
        self.commands.iter().filter(move |command| {
            command
                .keybinding
                .as_ref()
                .is_some_and(|keybinding| keybinding.matches(pressed))
        })
    }

    /// Gives a command another key.
    ///
    /// A command that is not there is **refused**: the person asked for a
    /// command by its name, and a name that is not there is a mistake that
    /// has to be said out loud rather than swallowed.
    pub fn rebind(&mut self, id: &str, keybinding: Keybinding) -> Result<(), String> {
        match self.commands.iter_mut().find(|command| command.id == id) {
            Some(command) => {
                command.keybinding = Some(keybinding);
                Ok(())
            }
            None => Err(format!("没有叫 {id} 的命令")),
        }
    }

    /// The commands that want the same key.
    ///
    /// Two commands with one key is a mistake that is said out loud: the
    /// person has to know which one of them the key really runs.
    pub fn conflicts(&self) -> Vec<Conflict> {
        let mut conflicts = Vec::new();
        for (index, command) in self.commands.iter().enumerate() {
            let Some(keybinding) = command.keybinding.as_ref() else {
                continue;
            };
            for other in self.commands.iter().skip(index + 1) {
                let Some(other_key) = other.keybinding.as_ref() else {
                    continue;
                };
                if keybinding != other_key {
                    continue;
                }
                // A key of the tree and a key of the text are the same key
                // and no conflict: the part of the window that has the
                // keyboard says which command it is. Two commands of the same
                // part are a conflict, and so are two commands without a
                // condition.
                let tree_and_text = matches!(command.when, When::ExplorerFocus)
                    != matches!(other.when, When::ExplorerFocus);
                if !tree_and_text {
                    conflicts.push(Conflict {
                        keybinding: keybinding.clone(),
                        first: command.id.clone(),
                        second: other.id.clone(),
                    });
                }
            }
        }
        conflicts
    }

    /// Whether the command can be used right now.
    pub fn is_enabled(&self, id: &str, context: &Context) -> bool {
        self.get(id)
            .is_some_and(|command| command.when.allows(context))
    }

    /// Whether the command can be used right now, with the context keys too.
    ///
    /// This is the full answer: a command whose condition is written in
    /// words is judged by the keys.
    pub fn is_enabled_with(&self, id: &str, context: &Context, keys: &ContextKeys) -> bool {
        self.get(id)
            .is_some_and(|command| command.when.allows_with(context, keys))
    }

    /// Gives a command a condition written in words.
    ///
    /// A command that is not there is **refused**: the person asked for a
    /// command by its name, and a name that is not there is a mistake that
    /// has to be said out loud rather than swallowed.
    pub fn set_when(&mut self, id: &str, clause: Clause) -> Result<(), String> {
        match self.commands.iter_mut().find(|command| command.id == id) {
            Some(command) => {
                command.when = When::Clause(clause);
                Ok(())
            }
            None => Err(format!("没有叫 {id} 的命令")),
        }
    }
}

/// The commands the editor has.
///
/// This is the one place where they are written down: the key each of them
/// has, the name it is shown with, and when it can be used. The panel of the
/// commands, the state line and the keys all read it from here.
/// What a key means for the history of the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum History {
    /// The last change is taken back.
    Undo,
    /// The last change is made again.
    Redo,
}

/// The history that a key means, if it means one.
///
/// Ctrl+Z takes the change back and Ctrl+Y makes it again. **Ctrl+Shift+Z is
/// the second key of redo**: the hands of some people know it better than the
/// first one, and a key that means redo must never take the change back.
pub fn the_history_of_the_key(ctrl: bool, shift: bool, letter: char) -> Option<History> {
    if !ctrl {
        return None;
    }
    match (letter.to_ascii_lowercase(), shift) {
        ('z', false) => Some(History::Undo),
        ('z', true) => Some(History::Redo),
        ('y', false) => Some(History::Redo),
        _ => None,
    }
}

/// The commands the editor has.
///
/// This is the one place where they are written down: the key each of them
/// has, the name it is shown with, and when it can be used. The panel of the
/// commands, the state line and the keys all read it from here.
pub fn default_registry() -> CommandRegistry {
    let mut registry = CommandRegistry::new();
    let mut commands: Vec<Command> = Vec::new();
    commands.extend(the_commands_of_the_workbench());
    commands.extend(the_commands_of_the_settings());
    commands.extend(the_commands_of_the_files());
    commands.extend(the_commands_of_the_explorer());
    commands.extend(the_commands_of_the_text());
    commands.extend(the_commands_of_the_editing());
    commands.extend(the_commands_of_the_panels());
    commands.extend(the_commands_of_the_terminal());
    commands.extend(the_commands_of_the_repository());
    commands.extend(the_commands_of_the_agent());
    for command in commands {
        registry
            .register(command)
            .expect("no two commands have one id");
    }
    registry
}

/// The commands of the workbench and of the view.
fn the_commands_of_the_workbench() -> Vec<Command> {
    vec![
        command(
            "workbench.commandPalette",
            "命令面板",
            "视图",
            "ctrl+shift+p",
            When::Always,
        ),
        command(
            "workbench.quickOpen",
            "快速打开文件",
            "文件",
            "ctrl+p",
            When::Always,
        ),
        command(
            "workbench.newWindow",
            "新建窗口",
            "视图",
            "ctrl+shift+n",
            When::Always,
        ),
        command(
            "workbench.developerPanel",
            "开发者面板",
            "视图",
            "ctrl+shift+d",
            When::Always,
        ),
        // The accessible view has no key of its own, the way VS Code gives it
        // none: it is reached from the command panel.
        plain_command(
            "workbench.showAccessibilityView",
            "可访问性视图",
            "视图",
            When::Always,
        ),
        command(
            "view.activityBar",
            "活动栏",
            "视图",
            "ctrl+shift+e",
            When::Always,
        ),
        command(
            "view.toggleSidebar",
            "收起或展开侧边栏",
            "视图",
            "ctrl+b",
            When::Always,
        ),
        command("view.zoomIn", "放大", "视图", "ctrl+=", When::Always),
        command("view.zoomOut", "缩小", "视图", "ctrl+-", When::Always),
        // The zoom is reset by the number pad in VS Code (Ctrl+Numpad0), and
        // this editor cannot say a key of the number pad. The reset is still
        // one command away in the panel of the commands, and Ctrl+0 goes to
        // the side bar, the way VS Code has it.
        plain_command("view.zoomReset", "重置缩放", "视图", When::Always),
        // The keyboard goes into the side bar: the tree of the files takes the
        // arrows from then on, the way it does in VS Code.
        command(
            "view.focusSidebar",
            "把键盘交给侧栏",
            "视图",
            "ctrl+0",
            When::Always,
        ),
        // The keyboard goes to the first column of the window. VS Code gives
        // this key to the same thing (`workbench.action.focusFirstEditorGroup`).
        command(
            "view.focusFirstGroup",
            "把键盘交给第一栏",
            "视图",
            "ctrl+1",
            When::Always,
        ),
        command(
            "view.splitRight",
            "向右分屏",
            "视图",
            "ctrl+\\",
            When::Always,
        ),
        command(
            "view.splitDown",
            "向下分屏",
            "视图",
            "ctrl+shift+\\",
            When::Always,
        ),
        // The two commands that move a tab into the column next to it. The
        // keys are the ones of the arrow, with the control key: the keys of
        // the arrows alone are the ones of the navigation.
        command(
            "workbench.moveTabLeft",
            "把标签页移到左边的栏",
            "视图",
            "ctrl+alt+arrowleft",
            When::Always,
        ),
        command(
            "workbench.moveTabRight",
            "把标签页移到右边的栏",
            "视图",
            "ctrl+alt+arrowright",
            When::Always,
        ),
        command(
            "workbench.settings",
            "打开设置",
            "文件",
            "ctrl+,",
            When::Always,
        ),
        command(
            "workbench.keybindings",
            "键盘快捷方式",
            "文件",
            "ctrl+k",
            When::Always,
        ),
    ]
}

/// The commands that open the settings as they are written down, and the
/// /// one that filters the files of the tree.
fn the_commands_of_the_settings() -> Vec<Command> {
    vec![
        // The three commands that open the settings as they are written down.
        // They have no key: VS Code opens them from the panel of the commands,
        // and a key of their own would be a key two editors do not agree
        // about.
        plain_command(
            "workbench.openSettingsJson",
            "打开设置(JSON)",
            "文件",
            When::Always,
        ),
        // The box that filters the files of the tree is opened from the
        // panel of the commands: VS Code gives it no key either, and the
        // person who wants it wants to type a name right away.
        plain_command("explorer.toggleFilter", "筛选文件", "视图", When::Always),
        plain_command(
            "workbench.openWorkspaceSettingsJson",
            "打开工作区设置(JSON)",
            "文件",
            When::Always,
        ),
        plain_command(
            "workbench.openFolderSettingsJson",
            "打开文件夹设置(JSON)",
            "文件",
            When::Always,
        ),
    ]
}

/// The commands that save the file, that close the tab and that work with
/// /// the workspace.
fn the_commands_of_the_files() -> Vec<Command> {
    vec![
        // Saving is always there: a document that has no file behind it yet
        // asks where it goes when it is saved, the way VS Code asks it.
        command("workbench.save", "保存文件", "文件", "ctrl+s", When::Always),
        // The key of "save as" is the one VS Code gives it. The key of the
        // workspace is taken away from it for that: VS Code gives that one
        // to "save as" as well, and a chord is not something this editor
        // can read yet.
        command(
            "workbench.saveAs",
            "另存为…",
            "文件",
            "ctrl+shift+s",
            When::Always,
        ),
        command(
            "workbench.closeTab",
            "关闭标签页",
            "文件",
            "ctrl+w",
            When::Always,
        ),
        // A new, nameless text document. VS Code gives it Ctrl+N, and the
        // document it opens has no file behind it yet: it is written to a
        // file when it is saved.
        command(
            "workbench.newFile",
            "新建文件",
            "文件",
            "ctrl+n",
            When::Always,
        ),
        // The two keys that walk from one tab to the next. They are the keys
        // VS Code gives them: the hand that wants the next file presses them
        // without looking.
        command(
            "workbench.nextTab",
            "下一个标签页",
            "文件",
            "ctrl+pagedown",
            When::Always,
        ),
        command(
            "workbench.previousTab",
            "上一个标签页",
            "文件",
            "ctrl+pageup",
            When::Always,
        ),
        // The two keys that go back to the file that was in front before this
        // one. VS Code asks for the previous one with Ctrl+Tab and for the
        // one that was used longest ago with Ctrl+Shift+Tab.
        command(
            "workbench.switchToRecentEditor",
            "切到上一个用过的文件",
            "文件",
            "ctrl+tab",
            When::Always,
        ),
        command(
            "workbench.switchToLeastRecentEditor",
            "切到最久没用过的文件",
            "文件",
            "ctrl+shift+tab",
            When::Always,
        ),
        command(
            "workspace.save",
            "保存工作区",
            "文件",
            "ctrl+alt+shift+z",
            When::Always,
        ),
        command(
            "workspace.openFolder",
            "打开文件夹",
            "文件",
            "alt+o",
            When::Always,
        ),
        command(
            "workbench.reopenClosedTab",
            "恢复关闭的标签页",
            "文件",
            "ctrl+shift+t",
            When::Always,
        ),
        command(
            "workbench.saveAll",
            "保存全部",
            "文件",
            "alt+shift+s",
            When::Always,
        ),
        command(
            "workbench.closeSaved",
            "关闭已保存的标签页",
            "文件",
            "alt+shift+w",
            When::Always,
        ),
        command(
            "workbench.closeAll",
            "关闭所有标签页",
            "文件",
            "ctrl+alt+shift+w",
            When::Always,
        ),
        // The folder goes into the workspace with Ctrl+Alt+Shift+A: the key that
        // VS Code gives to the block comment is Ctrl+Shift+A, and VS Code's
        // key comes first.
        command(
            "workspace.addFolder",
            "把文件夹加进工作区",
            "文件",
            "ctrl+alt+shift+a",
            When::HasWorkspace,
        ),
        // Removing a folder from the workspace has no key of its own any
        // more: VS Code gives Ctrl+Shift+R to the refactoring of the code,
        // and the hand that reaches for it wants the refactoring. Taking a
        // folder out of the workspace is a rare thing to do, and it is one
        // keystroke away in the panel of the commands.
        plain_command(
            "workspace.removeFolder",
            "把文件夹拿出工作区",
            "文件",
            When::HasWorkspace,
        ),
        command(
            "explorer.refresh",
            "刷新资源管理器",
            "文件",
            "ctrl+alt+shift+e",
            When::Always,
        ),
        command(
            "explorer.collapseAll",
            "折叠资源管理器中的文件夹",
            "文件",
            "ctrl+alt+shift+c",
            When::Always,
        ),
        command(
            "explorer.newFile",
            "资源管理器：新建文件",
            "文件",
            "ctrl+alt+shift+n",
            When::Always,
        ),
        command(
            "explorer.newFolder",
            "资源管理器：新建文件夹",
            "文件",
            "ctrl+alt+shift+f",
            When::Always,
        ),
        // The list of the files that were opened lately. VS Code opens it
        // with Ctrl+R (`workbench.action.openRecent`).
        command(
            "file.openRecent",
            "打开最近…",
            "文件",
            "ctrl+r",
            When::Always,
        ),
        // The encodings a file can be read with: VS Code reaches that list
        // from the menu too, and gives it no key.
        plain_command(
            "file.reopenWithEncoding",
            "以其他编码重新打开…",
            "文件",
            When::HasFile,
        ),
    ]
}

/// The commands of the tree of the files.
fn the_commands_of_the_explorer() -> Vec<Command> {
    vec![
        // The keys of the Explorer are the keys of the text while the text has
        // them, and the keys of the tree while the tree does: F2 renames the
        // name at the caret, and the file that is picked in the tree.
        command(
            "explorer.rename",
            "资源管理器：重命名",
            "文件",
            "f2",
            When::ExplorerFocus,
        ),
        command(
            "explorer.delete",
            "资源管理器：删除",
            "文件",
            "delete",
            When::ExplorerFocus,
        ),
        command(
            "explorer.copy",
            "资源管理器：复制",
            "文件",
            "ctrl+c",
            When::ExplorerFocus,
        ),
        command(
            "explorer.cut",
            "资源管理器：剪切",
            "文件",
            "ctrl+x",
            When::ExplorerFocus,
        ),
        command(
            "explorer.paste",
            "资源管理器：粘贴",
            "文件",
            "ctrl+v",
            When::ExplorerFocus,
        ),
        command(
            "explorer.undoDelete",
            "资源管理器：撤销删除",
            "文件",
            "ctrl+z",
            When::ExplorerFocus,
        ),
        // Ctrl+A says "everything" in VS Code, and in the tree of the files
        // that is every file of it. While the text has the keyboard, the
        // same key says the whole text (the command `editor.selectAll`).
        command(
            "explorer.selectAll",
            "资源管理器：全选",
            "文件",
            "ctrl+a",
            When::ExplorerFocus,
        ),
        command(
            "explorer.copyPath",
            "资源管理器：复制路径",
            "文件",
            "ctrl+alt+shift+p",
            When::Always,
        ),
        command(
            "explorer.copyRelativePath",
            "资源管理器：复制相对路径",
            "文件",
            "ctrl+alt+shift+u",
            When::ExplorerFocus,
        ),
        command(
            "explorer.revealInOs",
            "资源管理器：在文件管理器中显示",
            "文件",
            "ctrl+alt+shift+o",
            When::ExplorerFocus,
        ),
        command(
            "explorer.openInTerminal",
            "资源管理器：在终端中打开",
            "文件",
            "ctrl+alt+shift+t",
            When::ExplorerFocus,
        ),
        command(
            "explorer.reveal",
            "资源管理器：定位当前文件",
            "文件",
            "alt+shift+e",
            When::HasFile,
        ),
        command(
            "editor.format",
            "格式化文档",
            "编辑",
            "alt+shift+f",
            When::HasFile,
        ),
    ]
}

/// The commands of the clipboard, of the undo and of the way the caret
/// /// moves.
fn the_commands_of_the_text() -> Vec<Command> {
    vec![
        // The three commands of the clipboard. The keys are the ones that
        // every program on the machine already uses, so the hands know them.
        command("editor.copy", "复制", "编辑", "ctrl+c", When::Always),
        command("editor.cut", "剪切", "编辑", "ctrl+x", When::Always),
        command("editor.paste", "粘贴", "编辑", "ctrl+v", When::Always),
        // The command that inserts a snippet. VS Code has it under the same
        // name (`editor.action.insertSnippet`) and gives it no key: it is run
        // from the panel of the commands.
        plain_command(
            "editor.action.insertSnippet",
            "插入片段…",
            "编辑",
            When::HasFile,
        ),
        // Undo and redo are commands of their own, so that the panel of the
        // commands, the menu of Edit and the page of the keys all show them
        // like every other command. Ctrl+Shift+Z is the second key of redo:
        // a command has one key here, so that key is read where the keys are
        // read.
        command("editor.undo", "撤销", "编辑", "ctrl+z", When::Always),
        command("editor.redo", "重做", "编辑", "ctrl+y", When::Always),
        // The undo of the caret alone: the text is not touched, the caret
        // goes back to the place it was before the last move.
        command(
            "editor.cursorUndo",
            "回到上次的光标位置",
            "编辑",
            "ctrl+u",
            When::Always,
        ),
        command(
            "editor.documentPreview",
            "切换源码与预览",
            "视图",
            "ctrl+shift+v",
            When::HasFile,
        ),
        command(
            "window.exportPicture",
            "把窗口存成图片",
            "文件",
            "ctrl+alt+shift+s",
            When::Always,
        ),
        command(
            "editor.rename",
            "重命名",
            "编辑",
            "f2",
            When::HasNameAtCaret,
        ),
        command(
            "editor.codeAction",
            "代码操作",
            "编辑",
            "alt+enter",
            When::HasFile,
        ),
        command(
            "editor.gotoDefinition",
            "转到定义",
            "导航",
            "f12",
            When::HasFile,
        ),
        command(
            "editor.gotoTypeDefinition",
            "转到类型定义",
            "导航",
            "ctrl+f12",
            When::HasFile,
        ),
        command(
            "editor.gotoImplementation",
            "转到实现",
            "导航",
            "ctrl+shift+f12",
            When::HasFile,
        ),
        command(
            "editor.findReferences",
            "查找所有引用",
            "导航",
            "shift+f12",
            When::HasFile,
        ),
        // The two keys that walk from one problem to the next. F8 is the
        // key VS Code gives to this, and the single stepping of the
        // debugger is F10 there: the two of them cannot both have F8, and
        // the hand that presses F8 while the code does not run wants to
        // see the next problem.
        command(
            "editor.nextProblem",
            "跳到下一个问题",
            "导航",
            "f8",
            When::HasFile,
        ),
        command(
            "editor.previousProblem",
            "跳到上一个问题",
            "导航",
            "shift+f8",
            When::HasFile,
        ),
        // The symbols of the file in front. VS Code opens that list with
        // Ctrl+Shift+O (`editor.action.quickOutline`).
        command(
            "editor.showOutline",
            "显示文档大纲",
            "导航",
            "ctrl+shift+o",
            When::HasFile,
        ),
        command(
            "editor.showHover",
            "显示悬浮提示",
            "导航",
            "ctrl+alt+shift+h",
            When::HasFile,
        ),
        command(
            "editor.signatureHelp",
            "显示签名提示",
            "导航",
            "ctrl+shift+space",
            When::HasFile,
        ),
        command(
            "navigation.back",
            "返回上一个位置",
            "导航",
            "alt+arrowleft",
            When::Always,
        ),
        command(
            "navigation.forward",
            "前进到下一个位置",
            "导航",
            "alt+arrowright",
            When::Always,
        ),
        command(
            "editor.find",
            "在文件中查找",
            "编辑",
            "ctrl+f",
            When::Always,
        ),
        command(
            "editor.columnSelectDown",
            "列选择向下",
            "编辑",
            "ctrl+shift+alt+arrowdown",
            When::Always,
        ),
        command(
            "editor.columnSelectUp",
            "列选择向上",
            "编辑",
            "ctrl+shift+alt+arrowup",
            When::Always,
        ),
        command(
            "editor.columnSelectRight",
            "列选择向右",
            "编辑",
            "ctrl+shift+alt+arrowright",
            When::Always,
        ),
        command(
            "editor.columnSelectLeft",
            "列选择向左",
            "编辑",
            "ctrl+shift+alt+arrowleft",
            When::Always,
        ),
        command(
            "editor.addWordCursor",
            "在下一个同样的词上加光标",
            "编辑",
            "ctrl+d",
            When::Always,
        ),
        // The key that changes every place the word appears at once. VS
        // Code gives this key to the same thing: the word under the caret
        // is picked everywhere it is, and the change that is typed then
        // reaches all of those places at once.
        command(
            "editor.changeAll",
            "把当前词的所有出现处都改掉",
            "编辑",
            "ctrl+f2",
            When::Always,
        ),
        // The two keys that take a word away. The hand that has written a
        // word and found a mistake in it wants the word gone without the
        // arrow keys in between: the control key with the backspace takes
        // the word on the left of the caret, the control key with the
        // delete takes the one on the right.
        command(
            "editor.deleteWordLeft",
            "删掉左边的词",
            "编辑",
            "ctrl+backspace",
            When::Always,
        ),
        command(
            "editor.deleteWordRight",
            "删掉右边的词",
            "编辑",
            "ctrl+delete",
            When::Always,
        ),
        // The two keys that open a line. They are the keys VS Code gives
        // them, and they are the ones the hands reach for when a line is
        // wanted in the middle of a block.
        command(
            "editor.insertLineBelow",
            "在下面插入一行",
            "编辑",
            "ctrl+enter",
            When::Always,
        ),
        command(
            "editor.insertLineAbove",
            "在上面插入一行",
            "编辑",
            "ctrl+shift+enter",
            When::Always,
        ),
        // The ends of the lines get a caret each, so that a change can be
        // made at all of them at once. The key is the one VS Code gives to
        // the same thing (`editor.action.insertCursorAtEndOfEachLineSelected`):
        // Shift with Alt and the letter I.
        command(
            "editor.insertCursorAtEndOfEachLine",
            "在每行的末尾加光标",
            "编辑",
            "shift+alt+i",
            When::Always,
        ),
        // To the line the person names. The quick open is what takes the
        // number: it is the same box that `:` opens, and it is already
        // there.
        command("editor.gotoLine", "转到行", "编辑", "ctrl+g", When::Always),
        // Ctrl+A is the key of VS Code for the whole text. It says the text
        // of the document while the document has the keyboard; while the
        // tree of the Explorer has it, the same key says "every file of the
        // tree", the way VS Code says it.
        command(
            "editor.selectAll",
            "全选",
            "编辑",
            "ctrl+a",
            When::EditorTextFocus,
        ),
        // The whole line, with its line break. VS Code gives this key to
        // the same thing (`expandLineSelection`).
        command(
            "editor.selectLine",
            "选中整行",
            "编辑",
            "ctrl+l",
            When::EditorTextFocus,
        ),
        // The two keys of the code actions. VS Code keeps them apart: the
        // quick fix is the small thing that puts the line under the caret
        // right, and the refactoring is the bigger thing that changes the
        // code around it. One key for both of them means a list in which
        // the thing wanted has to be looked for.
        command(
            "editor.quickFix",
            "快速修复…",
            "编辑",
            "ctrl+.",
            When::HasFile,
        ),
        command(
            "editor.refactor",
            "重构…",
            "编辑",
            "ctrl+shift+r",
            When::HasFile,
        ),
        plain_command("editor.openWith", "打开方式…", "编辑", When::Always),
    ]
}

/// The commands of the indentation, of the lines, of the selection and of
/// /// the folds.
fn the_commands_of_the_editing() -> Vec<Command> {
    vec![
        // The keys of the indentation and of the comments. The tab key puts
        // one step of the indentation in, and the shift+tab key takes it
        // away again — those two are read where the keys of the text are
        // read, because the list of completions and the places of a snippet
        // take the tab key first. The control key with the bracket moves the
        // indentation of the lines, and the control key with the slash key
        // turns the comments of the lines on and off.
        command("editor.indent", "增加缩进", "编辑", "ctrl+]", When::Always),
        command("editor.outdent", "减少缩进", "编辑", "ctrl+[", When::Always),
        command(
            "editor.toggleComment",
            "切换行注释",
            "编辑",
            "ctrl+/",
            When::HasFile,
        ),
        // The block comment is the other one of the two: VS Code gives it
        // Ctrl+Shift+A on Windows and Linux, and Shift+Alt+A on the Mac.
        command(
            "editor.toggleBlockComment",
            "切换块注释",
            "编辑",
            "ctrl+shift+a",
            When::HasFile,
        ),
        // The keys of the lines. Alt+the arrow moves the line, which is what
        // the hand of everybody expects; the control key with it adds a caret
        // above or below.
        command(
            "editor.moveLineUp",
            "把行往上移",
            "编辑",
            "alt+arrowup",
            When::Always,
        ),
        command(
            "editor.moveLineDown",
            "把行往下移",
            "编辑",
            "alt+arrowdown",
            When::Always,
        ),
        command(
            "editor.copyLineUp",
            "把行往上复制",
            "编辑",
            "shift+alt+arrowup",
            When::Always,
        ),
        command(
            "editor.copyLineDown",
            "把行往下复制",
            "编辑",
            "shift+alt+arrowdown",
            When::Always,
        ),
        command(
            "editor.joinLines",
            "把行合并成一行",
            "编辑",
            "ctrl+shift+j",
            When::Always,
        ),
        // The sorting of the lines has no key of its own any more: VS Code
        // gives Ctrl+Shift+L to the command that puts a caret at the end of
        // every line, and the two of them cannot both have the key. The
        // sorting is still one keystroke away, in the panel of the commands.
        plain_command("editor.sortLines", "把行排序", "编辑", When::Always),
        command(
            "editor.deleteLines",
            "把行删掉",
            "编辑",
            "ctrl+shift+k",
            When::Always,
        ),
        command(
            "editor.insertCursorAbove",
            "在上面加一个光标",
            "编辑",
            "ctrl+alt+arrowup",
            When::Always,
        ),
        command(
            "editor.insertCursorBelow",
            "在下面加一个光标",
            "编辑",
            "ctrl+alt+arrowdown",
            When::Always,
        ),
        // The selection that grows and shrinks. The keys are the ones VS Code
        // gives them: the shift key with the alt key and the arrow.
        command(
            "editor.expandSelection",
            "扩展选区",
            "编辑",
            "shift+alt+arrowright",
            When::Always,
        ),
        command(
            "editor.shrinkSelection",
            "收缩选区",
            "编辑",
            "shift+alt+arrowleft",
            When::Always,
        ),
        // The three commands of the folds. The first two have the keys that
        // sit next to each other on the keyboard, so that the pair is found
        // by the hand and not by the head. The third one is the key of the
        // region at the caret: it is the key VS Code gives to the fold of
        // one region, and here it folds the region or opens it again.
        command(
            "editor.foldAll",
            "折叠全部",
            "编辑",
            "ctrl+alt+[",
            When::HasFile,
        ),
        command(
            "editor.unfoldAll",
            "展开全部",
            "编辑",
            "ctrl+alt+]",
            When::HasFile,
        ),
        command(
            "editor.toggleFold",
            "折叠或展开光标所在的区域",
            "编辑",
            "ctrl+shift+[",
            When::HasFile,
        ),
    ]
}

/// The commands that find something and the ones that open a panel of the
/// /// window.
fn the_commands_of_the_panels() -> Vec<Command> {
    vec![
        command(
            "search.findInFiles",
            "在工程中搜索",
            "搜索",
            "ctrl+shift+f",
            When::Always,
        ),
        command(
            "search.replaceInFiles",
            "在工程中替换",
            "搜索",
            "ctrl+shift+h",
            When::Always,
        ),
        // The three things the title of the search panel offers. They were
        // commands that nobody could name: the buttons of the panel ran
        // them, but they were not in this table, so they were nowhere in the
        // panel of the commands and no key could be bound to them. VS Code
        // gives them no key either, and it does show them.
        plain_command("search.refresh", "刷新搜索结果", "搜索", When::Always),
        plain_command("search.clearResults", "清除搜索结果", "搜索", When::Always),
        plain_command("search.collapseAll", "折叠所有结果", "搜索", When::Always),
        // The symbols of the whole project. VS Code opens that list with Ctrl+T
        // (`workbench.action.showAllSymbols`).
        command(
            "workspace.gotoSymbol",
            "在工作区里找符号",
            "搜索",
            "ctrl+t",
            When::Always,
        ),
        // The terminal is opened with the key VS Code opens it with: the
        // key under the escape, which is the one the hand falls on when
        // the command line is wanted.
        command(
            "terminal.toggle",
            "打开终端",
            "终端",
            "ctrl+`",
            When::Always,
        ),
        command(
            "terminal.close",
            "结束终端会话",
            "终端",
            "alt+shift+x",
            When::Always,
        ),
        command(
            "view.toggleBottomPanel",
            "显示或隐藏底部面板",
            "视图",
            "ctrl+j",
            When::Always,
        ),
        command(
            "view.zenMode",
            "切换禅模式",
            "视图",
            "alt+shift+z",
            When::Always,
        ),
        command(
            "view.centeredLayout",
            "切换居中布局",
            "视图",
            "alt+shift+c",
            When::Always,
        ),
        command(
            "view.fullscreen",
            "切换全屏",
            "视图",
            "alt+f11",
            When::Always,
        ),
        // The two panels of the bottom take the keys VS Code gives them:
        // the problems are Ctrl+Shift+M and the output is Ctrl+Shift+U.
        command(
            "view.problemsPanel",
            "底部面板：问题",
            "视图",
            "ctrl+shift+m",
            When::Always,
        ),
        command(
            "view.outputPanel",
            "底部面板：输出",
            "视图",
            "ctrl+shift+u",
            When::Always,
        ),
    ]
}

/// The commands of the messages, of the terminal and of the tasks.
fn the_commands_of_the_terminal() -> Vec<Command> {
    vec![
        // The commands of the messages. Their ids are the ones of VS Code, so
        // that a key that is written for VS Code finds the same thing here.
        plain_command("notifications.showList", "显示通知", "通知", When::Always),
        plain_command("notifications.hideList", "隐藏通知", "通知", When::Always),
        plain_command(
            "notifications.toggleList",
            "显示或隐藏通知",
            "通知",
            When::Always,
        ),
        plain_command(
            "notifications.clearAll",
            "清除所有通知",
            "通知",
            When::Always,
        ),
        plain_command(
            "notifications.toggleDoNotDisturbMode",
            "切换不打扰模式",
            "通知",
            When::Always,
        ),
        // The box of the command line has no key of its own any more: VS Code
        // gives Ctrl+Shift+U to the panel of the output, and the box is still
        // one keystroke away, in the panel of the commands.
        plain_command("terminal.runCommand", "运行命令…", "终端", When::Always),
        command(
            "task.build",
            "运行构建任务",
            "终端",
            "ctrl+shift+b",
            When::HasFile,
        ),
        plain_command("task.run", "运行任务…", "终端", When::HasFile),
        plain_command("task.test", "运行测试任务", "终端", When::HasFile),
        // The two commands of the terminal that have no key of their own,
        // the way they have none in VS Code either.
        plain_command("terminal.new", "新建终端", "终端", When::Always),
        plain_command(
            "terminal.selectProfile",
            "选择默认终端…",
            "终端",
            When::Always,
        ),
    ]
}

/// The commands of the repository and of the debugger.
fn the_commands_of_the_repository() -> Vec<Command> {
    vec![
        command(
            "git.showChanges",
            "显示源代码管理更改",
            "源代码管理",
            "ctrl+shift+g",
            When::HasRepository,
        ),
        command(
            "git.refreshSidebar",
            "刷新源代码管理侧栏",
            "源代码管理",
            "ctrl+alt+g",
            When::HasRepository,
        ),
        command(
            "git.stageAllSidebar",
            "全部暂存",
            "源代码管理",
            "ctrl+alt+s",
            When::HasRepository,
        ),
        command(
            "git.unstageAllSidebar",
            "全部取消暂存",
            "源代码管理",
            "ctrl+alt+z",
            When::HasRepository,
        ),
        command(
            "git.commitSidebar",
            "提交暂存的更改",
            "源代码管理",
            "ctrl+alt+o",
            When::HasRepository,
        ),
        // The four keys are the same letters the branch view uses inside the
        // panel (B for the branches, F to fetch, U to update, P to push), so
        // that the panel and the command table are said in one voice.
        command(
            "git.showBranches",
            "显示分支与远端",
            "源代码管理",
            "ctrl+alt+b",
            When::HasRepository,
        ),
        command(
            "git.fetch",
            "从远端取回",
            "源代码管理",
            "ctrl+alt+f",
            When::HasRepository,
        ),
        command(
            "git.clone",
            "克隆仓库",
            "源代码管理",
            "ctrl+alt+shift+9",
            When::Always,
        ),
        plain_command("git.openRemote", "打开远程仓库", "源代码管理", When::Always),
        plain_command(
            "git.closeRemote",
            "关闭远程仓库",
            "源代码管理",
            When::Always,
        ),
        command(
            "git.pull",
            "从远端更新",
            "源代码管理",
            "ctrl+alt+u",
            When::HasRepository,
        ),
        command(
            "git.push",
            "推到远端",
            "源代码管理",
            "ctrl+alt+p",
            When::HasRepository,
        ),
        command(
            "debug.toggleBreakpoint",
            "切换断点",
            "调试",
            "f9",
            When::HasFile,
        ),
        // F5 is the key of the debugger in VS Code, and it means two things:
        // it starts the program when nothing is running, and it lets the
        // program run on when it is standing at a breakpoint. The command
        // that is bound to the key does both, the way VS Code does it.
        command("debug.start", "开始调试或继续", "调试", "f5", When::Always),
        // The continuing on its own has no key of its own: the key of F5
        // already says it, and a command has one key here.
        plain_command("debug.continue", "继续调试", "调试", When::Always),
        // The three steps of the program. The step that goes over the call
        // is F8, the step that goes into it is F11, and the step that comes
        // back out of it is Shift+F11.
        command("debug.stepOver", "单步跳过", "调试", "f10", When::Always),
        command("debug.stepInto", "单步调试", "调试", "f11", When::Always),
        command(
            "debug.stepOut",
            "单步跳出",
            "调试",
            "shift+f11",
            When::Always,
        ),
        command("debug.stop", "结束调试", "调试", "shift+f5", When::Always),
        command(
            "debug.evaluate",
            "调试表达式求值",
            "调试",
            "ctrl+shift+i",
            When::Always,
        ),
        command(
            "debug.console",
            "调试控制台",
            "调试",
            "ctrl+alt+c",
            When::Always,
        ),
        command(
            "debug.pick",
            "挑一个调试配置",
            "调试",
            "ctrl+alt+l",
            When::Always,
        ),
        command(
            "debug.restart",
            "重新启动调试",
            "调试",
            "ctrl+shift+f5",
            When::Always,
        ),
        command(
            "agent.startTurn",
            "聚焦 AI 对话输入框",
            "AI",
            "ctrl+m",
            When::Always,
        ),
        command(
            "agent.showHistory",
            "查看 Agent 执行历史",
            "AI",
            "ctrl+alt+y",
            When::Always,
        ),
        command(
            "agent.showConversations",
            "查看 AI 对话",
            "AI",
            "ctrl+alt+h",
            When::Always,
        ),
        command(
            "agent.newConversation",
            "新建 AI 对话",
            "AI",
            "ctrl+alt+shift+x",
            When::Always,
        ),
        command(
            "agent.nextConversation",
            "切换到下一个 AI 对话",
            "AI",
            "ctrl+alt+shift+l",
            When::Always,
        ),
        command(
            "agent.renameConversation",
            "用输入框内容重命名 AI 对话",
            "AI",
            "ctrl+alt+shift+r",
            When::Always,
        ),
        command(
            "agent.deleteConversation",
            "删除当前 AI 对话",
            "AI",
            "ctrl+alt+shift+d",
            When::Always,
        ),
        command(
            "agent.cycleMode",
            "切换 Ask / Plan / Agent 模式",
            "AI",
            "ctrl+alt+shift+8",
            When::Always,
        ),
        command(
            "agent.regenerate",
            "重新生成最后回答",
            "AI",
            "ctrl+alt+shift+g",
            When::Always,
        ),
        command(
            "agent.copyAnswer",
            "复制最后回答",
            "AI",
            "ctrl+alt+shift+y",
            When::Always,
        ),
        // The panel of the agent has no key of its own in VS Code, because
        // VS Code has no panel of the agent: the key that the problems
        // panel took is given to the problems panel, and the agent goes
        // to the key that VS Code gives to nothing.
        command(
            "view.agentPanel",
            "显示或收起 Agent 面板",
            "视图",
            "ctrl+shift+y",
            When::Always,
        ),
    ]
}

/// The commands of the agent and of the extensions.
fn the_commands_of_the_agent() -> Vec<Command> {
    vec![
        // The five questions the editor asks the agent about the place. They
        // are one action with five kinds of material.
        //
        // The keys of these five are the ones that are free everywhere: the
        // plain Ctrl+Alt+<letter> are nearly all taken (K and J settle a
        // conflict, A and N and Q and 0 decide about a proposed change, C
        // walks the context in and out, X cuts in the explorer), so the ones
        // that need a letter of their own take Shift as well.
        command(
            "editor.explainSelection",
            "解释选中的代码",
            "AI",
            "ctrl+alt+d",
            When::HasFile,
        ),
        command(
            "git.reviewChanges",
            "审查工作区的改动",
            "AI",
            "ctrl+alt+w",
            When::HasRepository,
        ),
        command(
            "git.generateCommitMessage",
            "写提交信息",
            "AI",
            "ctrl+alt+shift+m",
            When::HasRepository,
        ),
        command(
            "debug.explainStop",
            "归因这次停住",
            "AI",
            "ctrl+alt+i",
            When::Always,
        ),
        command(
            "terminal.suggestFix",
            "终端失败怎么办",
            "AI",
            "ctrl+alt+shift+t",
            When::Always,
        ),
        // The four commands of the extensions: browse the markets, install
        // one, take one away, and read the folders of the extensions again.
        command(
            "extension.market",
            "浏览扩展市场…",
            "扩展",
            "ctrl+alt+m",
            When::Always,
        ),
        command(
            "extension.install",
            "安装扩展…",
            "扩展",
            "ctrl+alt+e",
            When::Always,
        ),
        command(
            "extension.uninstall",
            "卸载扩展…",
            "扩展",
            "ctrl+alt+x",
            When::Always,
        ),
        command(
            "extension.reload",
            "重新加载扩展",
            "扩展",
            "ctrl+alt+r",
            When::Always,
        ),
    ]
}

/// A command with its key and its condition.
fn command(id: &str, title: &str, category: &str, keybinding: &str, when: When) -> Command {
    Command::new(id, title, category)
        .with_key(keybinding)
        .expect("the key of a command is written right")
        .when(when)
}

/// A command without a key.
///
/// Some commands are run from the panel of the commands and from nowhere
/// else: the settings that are written down as they are, for one. VS Code
/// gives them no key either.
fn plain_command(id: &str, title: &str, category: &str, when: When) -> Command {
    Command::new(id, title, category).when(when)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_with_a_key_of_the_layout_is_found_when_the_keyboard_says_the_shifted_character() {
        let mut registry = CommandRegistry::new();
        registry
            .register(
                Command::new("view.splitDown", "向下分屏", "视图")
                    .with_key("ctrl+shift+\\")
                    .expect("the key is read"),
            )
            .expect("the command is added");

        // The keyboard says the pipe: shift makes it out of the backslash,
        // and the binding names the key itself.
        let pressed = PressedKey {
            letter: Some('|'),
            ctrl: true,
            shift: true,
            ..PressedKey::default()
        };
        assert_eq!(
            registry.by_key(&pressed).map(|command| command.id.as_str()),
            Some("view.splitDown"),
            "the shortcut is found"
        );
    }

    #[test]
    fn a_keybinding_is_read_from_the_way_it_is_written() {
        let binding = Keybinding::parse("ctrl+shift+p").expect("the key is read");
        assert!(binding.ctrl);
        assert!(binding.shift);
        assert!(!binding.alt);
        assert_eq!(binding.key, "p");
    }

    #[test]
    fn a_keybinding_is_written_the_way_a_person_reads_it() {
        let binding = Keybinding::parse("alt+shift+f").expect("the key is read");
        assert_eq!(binding.text(), "Alt+Shift+F");
    }

    #[test]
    fn a_keybinding_that_cannot_be_read_says_which_part_is_wrong() {
        let said = Keybinding::parse("ctrl+strange+p").expect_err("it is not a key");
        assert!(said.contains("strange"), "got {said}");
        let said = Keybinding::parse("ctrl+").expect_err("there is no key");
        assert!(said.contains("没有键"), "got {said}");
    }

    #[test]
    fn a_keybinding_is_the_key_that_was_pressed() {
        let binding = Keybinding::parse("ctrl+shift+f9").expect("the key is read");
        let pressed = PressedKey {
            name: Some("f9".to_owned()),
            ctrl: true,
            shift: true,
            ..PressedKey::default()
        };
        assert!(binding.matches(&pressed));
    }

    #[test]
    fn a_keybinding_is_not_the_key_that_was_pressed_when_the_modifiers_differ() {
        let binding = Keybinding::parse("ctrl+shift+f9").expect("the key is read");
        let pressed = PressedKey {
            name: Some("f9".to_owned()),
            ctrl: true,
            ..PressedKey::default()
        };
        assert!(!binding.matches(&pressed), "the shift key was not held");
    }

    #[test]
    fn a_binding_that_names_a_key_is_not_the_letter_of_that_key() {
        // `f2` is the F2 key. The letter `f` is another key, and a binding
        // that names one letter must not match the first letter of another.
        let binding = Keybinding::parse("f2").expect("the key is read");
        let pressed = PressedKey {
            letter: Some('f'),
            ..PressedKey::default()
        };
        assert!(!binding.matches(&pressed), "F2 is not the letter F");

        let pressed = PressedKey {
            name: Some("f2".to_owned()),
            ..PressedKey::default()
        };
        assert!(binding.matches(&pressed), "F2 is F2");
    }

    #[test]
    fn a_command_whose_id_is_already_there_is_refused() {
        let mut registry = CommandRegistry::new();
        registry
            .register(Command::new("editor.format", "格式化文档", "编辑"))
            .expect("the command is added");
        let said = registry
            .register(Command::new("editor.format", "格式化", "编辑"))
            .expect_err("the id is taken");
        assert!(said.contains("editor.format"), "got {said}");
    }

    #[test]
    fn the_commands_are_kept_in_the_order_of_their_ids() {
        let mut registry = CommandRegistry::new();
        registry
            .register(Command::new("terminal.open", "打开终端", "终端"))
            .expect("the command is added");
        registry
            .register(Command::new("editor.format", "格式化文档", "编辑"))
            .expect("the command is added");
        let ids: Vec<&str> = registry
            .all()
            .iter()
            .map(|command| command.id.as_str())
            .collect();
        assert_eq!(ids, vec!["editor.format", "terminal.open"]);
    }

    #[test]
    fn the_command_a_key_runs_is_found() {
        let mut registry = CommandRegistry::new();
        registry
            .register(
                Command::new("editor.format", "格式化文档", "编辑")
                    .with_key("alt+shift+f")
                    .expect("the key is read"),
            )
            .expect("the command is added");
        let pressed = PressedKey {
            letter: Some('F'),
            alt: true,
            shift: true,
            ..PressedKey::default()
        };
        assert_eq!(
            registry.by_key(&pressed).map(|command| command.id.as_str()),
            Some("editor.format")
        );
    }

    #[test]
    fn two_commands_that_want_one_key_are_said_out_loud() {
        let mut registry = CommandRegistry::new();
        registry
            .register(
                Command::new("editor.format", "格式化文档", "编辑")
                    .with_key("alt+shift+f")
                    .expect("the key is read"),
            )
            .expect("the command is added");
        registry
            .register(
                Command::new("editor.rename", "重命名", "编辑")
                    .with_key("alt+shift+f")
                    .expect("the key is read"),
            )
            .expect("the command is added");

        let conflicts = registry.conflicts();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].first, "editor.format");
        assert_eq!(conflicts[0].second, "editor.rename");
        assert_eq!(conflicts[0].keybinding.text(), "Alt+Shift+F");
    }

    #[test]
    fn a_command_that_needs_something_it_does_not_have_cannot_be_used() {
        let mut registry = CommandRegistry::new();
        registry
            .register(Command::new("editor.rename", "重命名", "编辑").when(When::HasNameAtCaret))
            .expect("the command is added");

        let empty = Context::default();
        assert!(!registry.is_enabled("editor.rename", &empty));

        let with_a_name = Context {
            has_name_at_caret: true,
            ..Context::default()
        };
        assert!(registry.is_enabled("editor.rename", &with_a_name));
    }

    #[test]
    fn a_command_with_a_clause_is_judged_by_the_context_keys() {
        let mut registry = CommandRegistry::new();
        registry
            .register(
                Command::new("editor.rename", "重命名", "编辑")
                    .when_clause("editorTextFocus && !editorReadonly")
                    .expect("the condition is read"),
            )
            .expect("the command is added");

        let mut keys = ContextKeys::new();
        keys.set_bool("editorTextFocus", true);
        keys.set_bool("editorReadonly", false);
        assert!(
            registry.is_enabled_with("editor.rename", &Context::default(), &keys),
            "the editor has the focus and is not read only"
        );

        keys.set_bool("editorReadonly", true);
        assert!(
            !registry.is_enabled_with("editor.rename", &Context::default(), &keys),
            "the editor is read only"
        );
    }

    #[test]
    fn a_clause_that_cannot_be_read_is_refused() {
        let said = Command::new("editor.rename", "重命名", "编辑")
            .when_clause("editorTextFocus &&")
            .expect_err("the condition is not read");
        assert!(said.contains("&&"), "got {said}");
    }

    #[test]
    fn a_command_of_a_name_that_is_not_there_cannot_be_given_a_clause() {
        let mut registry = CommandRegistry::new();
        let said = registry
            .set_when(
                "editor.formt",
                parse_clause("editorTextFocus").expect("the condition is read"),
            )
            .expect_err("the command is not there");
        assert!(said.contains("editor.formt"), "got {said}");
    }

    #[test]
    fn a_command_can_be_given_a_clause_after_the_fact() {
        let mut registry = CommandRegistry::new();
        registry
            .register(Command::new("editor.rename", "重命名", "编辑"))
            .expect("the command is added");
        registry
            .set_when(
                "editor.rename",
                parse_clause("editorTextFocus").expect("the condition is read"),
            )
            .expect("the condition is given");

        let mut keys = ContextKeys::new();
        keys.set_bool("editorTextFocus", true);
        assert!(
            registry.is_enabled_with("editor.rename", &Context::default(), &keys),
            "the editor has the focus"
        );
        keys.set_bool("editorTextFocus", false);
        assert!(
            !registry.is_enabled_with("editor.rename", &Context::default(), &keys),
            "the editor does not have the focus"
        );
    }

    #[test]
    fn the_commands_of_the_editor_do_not_want_the_same_key() {
        let conflicts = default_registry().conflicts();
        assert!(
            conflicts.is_empty(),
            "two commands want one key: {conflicts:?}"
        );
    }

    #[test]
    fn every_command_of_the_editor_has_a_key() {
        let registry = default_registry();
        // The three commands that open the settings as they are written down
        // are run from the panel of the commands: VS Code gives them no key
        // either, and a key of their own would be a key two editors do not
        // agree about.
        //
        // The two commands of the tasks are the same: "run the task" and
        // "run the test task" open a list of what there is, and VS Code gives
        // them no key either.
        //
        // The five commands of the messages are the same: VS Code opens the
        // list of the messages with the bell in the bar at the bottom, and
        // gives the commands of it no key either.
        let without_a_key = [
            "workbench.openSettingsJson",
            "workbench.openWorkspaceSettingsJson",
            "workbench.openFolderSettingsJson",
            "explorer.toggleFilter",
            "task.run",
            "task.test",
            "terminal.new",
            "terminal.selectProfile",
            "notifications.showList",
            "notifications.hideList",
            "notifications.toggleList",
            "notifications.clearAll",
            "notifications.toggleDoNotDisturbMode",
            // The view that says what the window is in words has no key, the
            // way VS Code gives its own accessible view none: it is reached
            // from the command panel.
            "workbench.showAccessibilityView",
            // The three commands of the editor that VS Code reaches from the
            // menu of the right button of the editor: the sorting of the
            // lines lost its key to the carets at the ends of the lines,
            // and the two others never had one.
            "editor.sortLines",
            "editor.openWith",
            // The box of the command line lost its key to the panel of the
            // output, the way VS Code gives the same key to the output.
            "terminal.runCommand",
            // The continuing of the debugger is the F5 key, and the F5 key
            // already says it: the command is only there for the panel of
            // the commands.
            "debug.continue",
            // The list of the encodings has no key, the way it has none in
            // VS Code either.
            "file.reopenWithEncoding",
            // Taking a folder out of the workspace has no key either: the
            // key it had is the one VS Code gives to the refactoring.
            "workspace.removeFolder",
            // The Explorer and command palette expose the remote repository actions.
            "git.openRemote",
            "git.closeRemote",
            // The zoom is reset from the panel of the commands: VS Code does
            // it with the number pad, and this editor cannot say that key.
            "view.zoomReset",
            // The three things the title of the search panel offers have no
            // key either, the way they have none in VS Code: they are one
            // click away in the panel, and the key of a search is for the
            // search itself.
            "search.refresh",
            "search.clearResults",
            "search.collapseAll",
            // The command that inserts a snippet opens the list of the
            // snippets of the language: it is one click away in the panel of
            // the commands, and VS Code gives it no key either.
            "editor.action.insertSnippet",
        ];
        assert!(
            registry.all().iter().all(|command| {
                command.keybinding.is_some() || without_a_key.contains(&command.id.as_str())
            }),
            "a command without a key cannot be pressed"
        );
    }

    #[test]
    fn the_settings_that_are_written_down_can_be_opened_as_they_are() {
        let registry = default_registry();
        for id in [
            "workbench.openSettingsJson",
            "workbench.openWorkspaceSettingsJson",
            "workbench.openFolderSettingsJson",
        ] {
            let command = registry.get(id).expect("the command is in the table");
            assert_eq!(command.key_text(), None, "{id} has no key");
        }
    }

    #[test]
    fn ctrl_shift_z_is_the_second_key_of_redo_and_not_of_undo() {
        assert_eq!(
            the_history_of_the_key(true, false, 'z'),
            Some(History::Undo)
        );
        assert_eq!(the_history_of_the_key(true, true, 'z'), Some(History::Redo));
        assert_eq!(
            the_history_of_the_key(true, false, 'y'),
            Some(History::Redo)
        );
        // Without the control key the letter is just a letter.
        assert_eq!(the_history_of_the_key(false, false, 'z'), None);
        // And a letter that is neither of the two is not the history.
        assert_eq!(the_history_of_the_key(true, false, 'x'), None);
    }

    #[test]
    fn the_save_as_command_has_the_key_of_vs_code() {
        let registry = default_registry();
        let save_as = registry
            .get("workbench.saveAs")
            .expect("save as is a command");
        assert_eq!(save_as.key_text().as_deref(), Some("Ctrl+Shift+S"));
    }

    #[test]
    fn the_commands_of_the_history_are_in_the_table() {
        let registry = default_registry();
        let undo = registry.get("editor.undo").expect("the undo is a command");
        assert_eq!(undo.key_text().as_deref(), Some("Ctrl+Z"));
        let redo = registry.get("editor.redo").expect("the redo is a command");
        assert_eq!(redo.key_text().as_deref(), Some("Ctrl+Y"));
    }

    #[test]
    fn the_undo_of_the_caret_has_the_key_of_vs_code() {
        let registry = default_registry();
        let cursor_undo = registry
            .get("editor.cursorUndo")
            .expect("the undo of the caret is a command");
        assert_eq!(cursor_undo.key_text().as_deref(), Some("Ctrl+U"));
    }
}
