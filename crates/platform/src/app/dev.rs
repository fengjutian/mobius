// The dev behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// Writes one line into the log of this run.
    ///
    /// Without the development mode there is no log, and the line goes
    /// nowhere: the editor does not write files behind the person's back.
    ///
    /// A line that goes through `tracing` reaches the same log (see
    /// [`logging`]); this is the editor's own channel for what it did, and it
    /// stays on purpose separate from the diagnostics of the libraries, so
    /// that a test can write a log of its own without a subscriber.
    pub(crate) fn note(&mut self, line: &str) {
        if let Some(log) = self.dev_state.dev_log.as_ref() {
            log.write(line);
        }
    }

    /// Writes the status into the log, when the status has changed.
    ///
    /// The status line is where the editor says what it did, so it is the
    /// one thing the log has to have. It is written once per change: the
    /// status is looked at on every frame, and a log that says the same
    /// thing sixty times a second says nothing.
    pub(crate) fn log_the_status_if_it_changed(&mut self) {
        if self.dev_state.dev_log.is_none() {
            return;
        }
        let Some(status) = self.status.clone() else {
            return;
        };
        if self.dev_state.logged_status.as_deref() == Some(status.as_str()) {
            return;
        }
        self.dev_state.logged_status = Some(status.clone());
        self.note(&status);
    }

    /// Whether the editor is in development mode.
    ///
    /// In development mode the editor writes what it says about itself into
    /// a file, so that a run nobody watched can still be read afterwards.
    pub fn is_development_mode(&self) -> bool {
        self.dev_state.dev
    }

    /// Opens the panel that shows what the editor is doing inside.
    ///
    /// The panel is a modal: it covers the window, the way the settings
    /// panel does, and it takes the keys while it is open.
    pub(crate) fn open_developer_panel(&mut self) {
        // Only one panel at a time: the panel that lists the commands and
        // the settings panel give up their place.
        self.search_state.palette = None;
        self.dev_state.developer = Some(DeveloperPanel::new());
        self.status = Some("开发者面板：↑↓ 翻页，Esc 关掉".to_owned());
    }

    /// Handles the keys of the developer panel.
    pub(crate) fn handle_developer_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        scale_factor: f64,
    ) -> bool {
        let Some(mut panel) = self.dev_state.developer.take() else {
            return false;
        };
        let lines = self.developer_lines();
        let visible = developer::visible_rows(self.window_size(scale_factor));
        match panel.handle_key(key, lines.len(), visible) {
            DeveloperCommand::None => {}
            DeveloperCommand::Close => {
                self.status = Some("关掉了开发者面板".to_owned());
                return true;
            }
        }
        self.dev_state.developer = Some(panel);
        true
    }

    /// The lines the developer panel shows.
    ///
    /// The panel says what the editor is made of: the commands and their
    /// keys, whether two of them want the same key, what the language server
    /// and the agent are doing, and what the log says.
    pub(crate) fn developer_lines(&self) -> Vec<DeveloperLine> {
        let mut lines = Vec::new();

        // The state of the buffer was on the status bar until the bar was
        // made to read like VS Code's: a version number and an undo flag are
        // what a developer reads, not what a person edits with.
        let pane = &self.panes[front_tab(&self.groups)];
        lines.push(DeveloperLine::section("编辑器内部"));
        lines.push(DeveloperLine::text(format!(
            "Buffer v{} · IME {} · Undo {} · Redo {} · 光标 {}",
            pane.editor.version(),
            if self.input.ime_enabled() {
                "ON"
            } else {
                "READY"
            },
            pane.editor.can_undo(),
            pane.editor.can_redo(),
            pane.editor.cursor_count(),
        )));
        lines.push(DeveloperLine::text(format!(
            "第 {}/{} 栏 · 分屏 {} 栏",
            self.groups.active() + 1,
            self.groups.len(),
            self.groups.len()
        )));

        lines.push(DeveloperLine::section("开发模式"));
        if self.dev_state.dev {
            lines.push(DeveloperLine::good("开着".to_owned()));
        } else {
            lines.push(DeveloperLine::warning(
                "没有以开发模式启动（加 --dev 再来）".to_owned(),
            ));
        }
        match self.dev_state.dev_log.as_ref() {
            Some(log) => {
                lines.push(DeveloperLine::text(format!(
                    "日志：{}",
                    log.path().display()
                )));
                if log.is_writing() {
                    lines.push(DeveloperLine::good("日志在写".to_owned()));
                } else {
                    lines.push(DeveloperLine::warning(
                        log.problem().unwrap_or_else(|| "日志没有在写".to_owned()),
                    ));
                }
            }
            None => lines.push(DeveloperLine::text("没有日志".to_owned())),
        }

        lines.push(DeveloperLine::section("语言服务器"));
        lines.push(match self.language_state.server.as_ref() {
            Some(_) => DeveloperLine::good("连着".to_owned()),
            None => DeveloperLine::text("没有连着".to_owned()),
        });

        lines.push(DeveloperLine::section("Agent"));
        lines.push(match self.agent_state.agent.as_ref() {
            Some(_) => DeveloperLine::good("在".to_owned()),
            None => match self.agent_state.agent_error.as_ref() {
                Some(error) => DeveloperLine::warning(format!("不可用：{error}")),
                None => DeveloperLine::text("没有连".to_owned()),
            },
        });

        lines.push(DeveloperLine::section(format!(
            "命令（{} 条）",
            self.commands.all().len()
        )));
        for command in self.commands.all() {
            let key = command
                .keybinding
                .as_ref()
                .map(|keybinding| keybinding.text())
                .unwrap_or_default();
            let when = match &command.when {
                When::Always => String::new(),
                When::HasFile => "要文件".to_owned(),
                When::HasNameAtCaret => "要名字".to_owned(),
                When::HasRepository => "要仓库".to_owned(),
                When::HasWorkspace => "要工作区".to_owned(),
                When::ExplorerFocus => "要资源管理器".to_owned(),
                When::EditorTextFocus => "编辑器文本有焦点".to_owned(),
                When::Clause(clause) => clause.text(),
            };
            lines.push(DeveloperLine::text(format!(
                "{:<28} {:<16} {:<12} {}",
                command.id, command.title, key, when
            )));
        }

        lines.push(DeveloperLine::section("键位冲突"));
        let conflicts = self.commands.conflicts();
        if conflicts.is_empty() {
            lines.push(DeveloperLine::good("没有两条命令要同一个键".to_owned()));
        } else {
            for conflict in conflicts {
                lines.push(DeveloperLine::warning(format!(
                    "{} 和 {} 都要 {}",
                    conflict.first,
                    conflict.second,
                    conflict.keybinding.text()
                )));
            }
        }

        lines.push(DeveloperLine::section("日志"));
        match self.dev_state.dev_log.as_ref() {
            Some(log) => {
                let tail = log.last(30);
                if tail.is_empty() {
                    lines.push(DeveloperLine::text("还没有话说".to_owned()));
                }
                for line in tail {
                    lines.push(DeveloperLine::text(line));
                }
            }
            None => lines.push(DeveloperLine::text("没有日志".to_owned())),
        }

        lines
    }

    /// Asks for the picture of the window.
    ///
    /// The picture is taken from the frame that is on the screen: the editor
    /// draws the frame into a texture of its own — the second target of the
    /// device — reads the pixels back and writes them as a PNG. The file goes
    /// to the folder of the data of the editor, because a picture of the
    /// window is not part of a project.
    pub(crate) fn ask_for_the_picture_of_the_window(&mut self) {
        let name = self
            .the_roots_to_search()
            .first()
            .and_then(|root| {
                root.file_name()
                    .map(|name| name.to_string_lossy().to_string())
            })
            .unwrap_or_default();
        let Some(path) = screenshot::the_path_of_the_next_picture(&name) else {
            self.note("这台机器没有地方放图片");
            return;
        };
        self.dev_state.export_picture = Some(path);
        // The picture is taken from the next frame: the frame that is on the
        // screen is the one that is wanted.
        self.ask_the_windows_to_be_drawn();
    }
}
