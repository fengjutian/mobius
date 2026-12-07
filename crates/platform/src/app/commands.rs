// The commands behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// The commands of the editor, as the page of the keys shows them.
    pub(crate) fn command_rows(&self) -> Vec<shortcuts::Row> {
        self.commands
            .all()
            .iter()
            .map(|command| shortcuts::Row {
                command: command.id.clone(),
                title: command.title.clone(),
                category: command.category.clone(),
                key: command.key_text().unwrap_or_default(),
            })
            .collect()
    }

    /// The command whose key was pressed, if there is one.
    ///
    /// The key route does not know the commands one by one: it asks the
    /// registry which command wants this key.
    pub(crate) fn command_of_the_key<T: AsRef<str>>(&self, key: &Key<T>) -> Option<String> {
        let pressed = commands::PressedKey {
            letter: key_letter(key),
            name: key_name(key),
            ctrl: self.modifiers.control_key(),
            alt: self.modifiers.alt_key(),
            shift: self.modifiers.shift_key(),
            cmd: false,
        };
        let context = self.command_context();
        let keys = self.command_context_keys(&context);
        // The key can mean more than one thing: F2 renames a name in the text
        // and a file in the tree, and Ctrl+C copies the selection of the text
        // and the files of the tree. The command that asks for the tree is
        // taken first while the tree has the keyboard; while it does not, that
        // command lets the key go, and the command that is always there has it.
        let mut fallback = None;
        for command in self.commands.matching(&pressed) {
            if matches!(command.when, commands::When::ExplorerFocus) {
                if self.commands.is_enabled_with(&command.id, &context, &keys) {
                    return Some(command.id.clone());
                }
            } else if fallback.is_none() {
                fallback = Some(command.id.clone());
            }
        }
        fallback
    }

    /// Runs the command whose key was pressed.
    pub(crate) fn run_the_command_of_the_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        // A panel that is open takes every key: the key does not belong to
        // the editor then.
        if self.a_modal_is_open() {
            return false;
        }
        let Some(id) = self.command_of_the_key(key) else {
            return false;
        };
        self.run_named_command(&id)
    }

    /// Runs the command with that id.
    ///
    /// The panel of the commands and the keys both come here: a command is
    /// run the same way either way.
    pub(crate) fn run_named_command(&mut self, id: &str) -> bool {
        let context = self.command_context();
        let keys = self.command_context_keys(&context);
        if !self.commands.is_enabled_with(id, &context, &keys) {
            self.status = Some(match self.commands.get(id).map(|command| command.when.clone()) {
                Some(When::HasFile) => "没有打开的文件，这条命令用不了".to_owned(),
                Some(When::HasNameAtCaret) => "光标处没有名字，这条命令用不了".to_owned(),
                Some(When::HasRepository) => "这个文件不在仓库里，这条命令用不了".to_owned(),
                Some(When::HasWorkspace) => "还没有工作区，先打开一个工作区文件".to_owned(),
                Some(When::ExplorerFocus) => "先把键盘交给资源管理器".to_owned(),
                Some(When::Clause(clause)) => {
                    format!("条件「{}」现在不成立，这条命令用不了", clause.text())
                }
                _ => format!("命令 {id} 现在用不了"),
            });
            return false;
        }
        self.run_the_command(id)
    }

    /// Handles the keys of the box that asks for a command.
    ///
    /// The box is opened by the command route (Ctrl+Shift+U). While it is
    /// open it takes every key: a command that is typed into the document is
    /// not a command.
    pub(crate) fn handle_command_key<T: AsRef<str>>(&mut self, key: &Key<T>, text: Option<&str>) -> bool {
        let Some(mut box_) = self.panels_state.command_box.take() else {
            // The box is not open: the command route opens it.
            return false;
        };

        // Whether the box stays open.
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("取消了命令".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::Enter) => {
                keep = false;
                self.run_command(box_.text());
            }
            Key::Named(NamedKey::ArrowUp) => {
                if let Some(previous) = box_.previous(&self.search_state.command_history) {
                    box_.set_text(&previous);
                }
            }
            Key::Named(NamedKey::ArrowDown) => {
                if let Some(next) = box_.next(&self.search_state.command_history) {
                    box_.set_text(&next);
                }
            }
            _ => {
                box_.handle_key(key, text, self.modifiers.control_key());
            }
        }
        if keep {
            self.panels_state.command_box = Some(box_);
        }
        true
    }

    /// Runs the command that was written.
    ///
    /// The command runs in the folder of the project the open file belongs
    /// to, and its output goes into the panel of the task.
    pub(crate) fn run_command(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            self.status = Some("命令不能是空的".to_owned());
            return;
        }
        let (program, args) = match task::split_command(line) {
            Ok(parts) => parts,
            Err(error) => {
                self.status = Some(format!("命令写错了：{error}"));
                return;
            }
        };
        // The command joins the history, whether it worked or not: what was
        // typed is what is worth repeating.
        self.search_state.command_history.push(line.to_owned());
        if self.search_state.command_history.len() > 50 {
            self.search_state.command_history.remove(0);
        }
        let Some(path) = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            self.status = Some("这个文件不属于任何工程，不知道在哪儿跑这个命令".to_owned());
            return;
        };
        if let Some(task) = self.tasks_state.task.as_ref()
            && task.is_running()
        {
            self.status = Some("已经有任务在跑了".to_owned());
            return;
        }

        let root = lsp::workspace_root(&path);
        let title = format!("{program} {}", args.join(" "));
        // The secrets of the person are given to the task: a build that needs
        // a token reads it from the environment instead of from a file that
        // git can see.
        let environment = self.settings_state.secrets.environment();
        match Task::start_with_environment(&program, &args, &root, &environment) {
            Ok(task) => {
                self.tasks_state.task = Some(task);
                self.tasks_state.task_output = TaskOutput::default();
                self.tasks_state.task_title = title.clone();
                self.tasks_state.task_panel = true;
                self.select_bottom_tab(BottomTab::Output);
                self.status = Some(format!("正在跑：{title}"));
            }
            Err(error) => {
                tracing::warn!("could not start the task: {error}");
                self.status = Some(format!("命令起不来：{error}"));
            }
        }
    }
}