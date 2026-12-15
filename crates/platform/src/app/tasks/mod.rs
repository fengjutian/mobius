// The tasks behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// A framework-neutral callback for background task and terminal producers.
    pub(crate) fn background_wake(&self) -> Option<Arc<dyn Fn() + Send + Sync>> {
        self.event_proxy.clone().map(|event_proxy| {
            Arc::new(move || {
                let _ = event_proxy.send_event(AppEvent::BackgroundReady);
            }) as Arc<dyn Fn() + Send + Sync>
        })
    }
    /// The room that is kept at the bottom of the window for the output of a
    /// task.
    #[cfg(test)]
    pub(crate) fn task_panel_height(&self) -> f32 {
        if self.tasks_state.task_panel {
            TASK_PANEL_HEIGHT
        } else {
            0.0
        }
    }

    /// Handles the keys of the task.
    ///
    /// Esc closes the output panel; the task keeps running. Ctrl+Shift+B is
    /// the key of a command, and the command route builds the project.
    pub(crate) fn handle_task_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        if self.visible_bottom_tab().is_some() && matches!(key, Key::Named(NamedKey::Escape)) {
            self.hide_bottom_panel();
            self.tasks_state.task_panel = false;
            return true;
        }
        false
    }

    /// Starts the build task of the project the open file belongs to.
    ///
    /// The build task is the one the file of the tasks marks as the default
    /// one of the group of the builds. A project that has no such task falls
    /// back on the command that the manifest of the project says: a Rust
    /// project is built with cargo, a Node one with npm, a Go one with go.
    pub(crate) fn start_build_task(&mut self) {
        if self.a_task_is_running() {
            // One task at a time: two builds of the same project would fight
            // over the same files.
            self.status = Some("已经有任务在跑了".to_owned());
            return;
        }
        self.read_the_tasks_of_the_project();
        if let Some(definition) = self.the_default_task_of_the_group(true) {
            self.run_the_task(&definition);
            return;
        }
        // There is no task of the file: the command of the manifest is used.
        let Some(path) = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            self.status = Some("这个文件不属于任何工程，没有可以跑的命令".to_owned());
            return;
        };
        let root = lsp::workspace_root(&path);
        let Some((program, args)) = task::build_command(&root) else {
            self.status = Some(format!("{} 里没有可以跑的命令", root.display()));
            return;
        };
        let title = format!("{program} {}", args.join(" "));
        // The secrets of the person are given to the task.
        let environment = self.settings_state.secrets.environment();
        match Task::start_with_environment(&program, &args, &root, &environment) {
            Ok(mut task) => {
                if let Some(wake) = self.background_wake() {
                    task.set_wake(wake);
                }
                self.tasks_state.task = Some(task);
                self.tasks_state.task_output = TaskOutput::default();
                self.tasks_state.task_title = title.clone();
                self.tasks_state.task_panel = true;
                // The problems of a build of Rust are in what it says.
                let mut matchers = Vec::new();
                if let Ok(matcher) = problem_matcher::Matcher::named("$rustc", &root) {
                    matchers.push(matcher);
                }
                self.tasks_state.matchers = matchers;
                self.tasks_state.problems.clear();
                self.select_bottom_tab(BottomTab::Output);
                self.status = Some(format!("正在跑：{title}"));
            }
            Err(error) => {
                tracing::warn!("could not start the task: {error}");
                self.status = Some(format!("任务起不来：{error}"));
            }
        }
    }

    /// Whether a task is running right now.
    pub(crate) fn a_task_is_running(&self) -> bool {
        self.tasks_state
            .task
            .as_ref()
            .is_some_and(|task| task.is_running())
    }

    /// Reads the tasks of the project.
    ///
    /// The file is read again every time the person asks for the tasks: a
    /// task that was written into the file is one that can be run.
    pub(crate) fn read_the_tasks_of_the_project(&mut self) {
        let Some(root) = self.the_root_of_the_project() else {
            self.tasks_state.task_definitions = tasks_json::Tasks::default();
            return;
        };
        let (tasks, errors) = tasks_json::read(&root.join(".vscode").join(tasks_json::FILE_NAME));
        for error in errors {
            self.note(&error);
        }
        self.tasks_state.task_definitions = tasks;
    }

    /// The task of the group that is marked as the default one.
    ///
    /// The group of the builds and the group of the tests are the two groups
    /// VS Code has: a task of the group of the builds is the one the "run the
    /// build task" command runs.
    pub(crate) fn the_default_task_of_the_group(
        &self,
        build: bool,
    ) -> Option<tasks_json::TaskDefinition> {
        self.tasks_state
            .task_definitions
            .tasks
            .iter()
            .find(|task| {
                matches!(
                    (task.group, build),
                    (
                        Some(tasks_json::TaskGroup::Build { is_default: true }),
                        true
                    ) | (
                        Some(tasks_json::TaskGroup::Test { is_default: true }),
                        false
                    )
                )
            })
            .cloned()
    }

    /// Starts the task of the group that is asked for.
    ///
    /// The group of the builds and the group of the tests are the two groups
    /// VS Code has: the task of the group is the one that is marked as the
    /// default one.
    pub(crate) fn start_the_task_of_the_group(&mut self, build: bool) {
        if self.a_task_is_running() {
            self.status = Some("已经有任务在跑了".to_owned());
            return;
        }
        self.read_the_tasks_of_the_project();
        match self.the_default_task_of_the_group(build) {
            Some(definition) => self.run_the_task(&definition),
            None => {
                self.status = Some(
                    if build {
                        "这个工程没有可以跑的构建任务"
                    } else {
                        "这个工程没有可以跑的测试任务"
                    }
                    .to_owned(),
                );
            }
        }
    }

    /// Runs a task of the project.
    ///
    /// The tasks that this one depends on run first: they are put in the
    /// queue before it, and the queue is emptied one task at a time.
    pub(crate) fn run_the_task(&mut self, definition: &tasks_json::TaskDefinition) {
        let (dependencies, errors) = tasks_json::the_order_of_the_dependencies(
            &self.tasks_state.task_definitions.tasks,
            &definition.label,
        );
        for error in errors {
            self.note(&error);
        }
        self.tasks_state.queue.clear();
        for dependency in dependencies {
            self.tasks_state.queue.push_back(dependency);
        }
        self.tasks_state.queue.push_back(definition.clone());
        self.start_the_next_task();
    }

    /// Starts the task that is next in the queue.
    ///
    /// The queue holds the tasks that a task depends on and the task itself,
    /// in that order: the dependencies run first.
    pub(crate) fn start_the_next_task(&mut self) {
        let Some(definition) = self.tasks_state.queue.pop_front() else {
            return;
        };
        let Some(root) = self.the_root_of_the_project() else {
            self.status = Some("这个任务不知道在哪个工程里跑".to_owned());
            return;
        };
        let file = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf());
        let variables = tasks_json::Variables::of_the_project(&root, file.as_deref());
        let command = variables.substitute(&definition.command);
        let args: Vec<String> = definition
            .args
            .iter()
            .map(|argument| variables.substitute(argument))
            .collect();
        let folder = match definition.cwd.as_ref() {
            Some(cwd) => {
                let cwd = variables.substitute(cwd);
                let path = PathBuf::from(&cwd);
                if path.is_absolute() {
                    path
                } else {
                    root.join(path)
                }
            }
            None => root.clone(),
        };
        // A task of the kind "shell" is run by the shell of the machine: the
        // command is a line, and the shell is the one that reads it.
        let (program, arguments) = match definition.kind {
            tasks_json::TaskKind::Shell => {
                let (shell, shell_args) = task::shell_command();
                let mut arguments = shell_args;
                arguments.push("/c".to_owned());
                arguments.push(command.clone());
                arguments.extend(args.iter().cloned());
                (shell.to_owned(), arguments)
            }
            tasks_json::TaskKind::Process => {
                let mut arguments = vec![command.clone()];
                arguments.extend(args.iter().cloned());
                (command.clone(), arguments)
            }
            tasks_json::TaskKind::Other(kind) => {
                // A task of a kind that an extension brings is run by that
                // extension: the command of the file names the command of the
                // extension, and the fields of the task are handed to it.
                let kinds = extension_host::task_definitions_of(&self.extensions_state.extensions);
                let Some(definition_of_the_kind) =
                    kinds.definitions.iter().find(|one| one.kind == *kind)
                else {
                    self.status = Some(format!(
                        "任务「{}」是 {kind} 做的，没有扩展带来这种类型",
                        definition.label
                    ));
                    return;
                };
                // The fields the extension asks for have to be there: a task
                // without them cannot be run by the extension.
                let missing: Vec<&str> = definition_of_the_kind
                    .required
                    .iter()
                    .filter(|name| !definition.properties.contains_key(name.as_str()))
                    .map(|name| name.as_str())
                    .collect();
                if !missing.is_empty() {
                    self.status = Some(format!(
                        "任务「{}」少了扩展 {} 要的 {}",
                        definition.label,
                        definition_of_the_kind.extension,
                        missing.join("、")
                    ));
                    return;
                }
                if command.is_empty() {
                    self.status = Some(format!(
                        "任务「{}」是 {kind} 做的，扩展 {} 带来这种类型，但任务里没有说是哪个命令来跑",
                        definition.label, definition_of_the_kind.extension
                    ));
                    return;
                }
                let properties = serde_json::Value::Object(
                    definition
                        .properties
                        .iter()
                        .map(|(name, value)| (name.clone(), value.clone()))
                        .collect(),
                );
                self.run_an_extension_command_with(&command, properties);
                return;
            }
        };
        let title = if args.is_empty() {
            command.clone()
        } else {
            format!("{command} {}", args.join(" "))
        };
        let (matchers, errors) = the_matchers_of(&definition, &root);
        for error in errors {
            self.note(&error);
        }
        // The secrets of the person are given to the task: a build that needs
        // a token reads it from the environment instead of from a file that
        // git can see.
        let environment = self.settings_state.secrets.environment();
        match Task::start_with_environment(&program, &arguments, &folder, &environment) {
            Ok(mut task) => {
                if let Some(wake) = self.background_wake() {
                    task.set_wake(wake);
                }
                self.tasks_state.task = Some(task);
                self.tasks_state.task_output = TaskOutput::default();
                self.tasks_state.task_title = title.clone();
                self.tasks_state.matchers = matchers;
                if definition.presentation.clear {
                    self.tasks_state.problems.clear();
                }
                match definition.presentation.reveal {
                    tasks_json::Reveal::Always => {
                        self.tasks_state.task_panel = true;
                        self.select_bottom_tab(BottomTab::Output);
                    }
                    tasks_json::Reveal::Silent => {
                        self.tasks_state.task_panel = true;
                    }
                    tasks_json::Reveal::Never => {}
                }
                self.status = Some(format!("正在跑：{title}"));
            }
            Err(error) => {
                tracing::warn!("could not start the task: {error}");
                self.status = Some(format!("任务起不来：{error}"));
            }
        }
    }

    /// Opens the picker of the tasks of the project.
    pub(crate) fn open_the_task_picker(&mut self) {
        if self.a_task_is_running() {
            self.status = Some("已经有任务在跑了".to_owned());
            return;
        }
        self.read_the_tasks_of_the_project();
        // A task of a kind that an extension brings can be run: the
        // extension that brings it is the one that runs it.
        let kinds = extension_host::task_definitions_of(&self.extensions_state.extensions);
        let rows: Vec<task_picker::TaskRow> = self
            .tasks_state
            .task_definitions
            .tasks
            .iter()
            .filter(|task| !task.hidden)
            .map(|task| task_picker::TaskRow {
                label: task.label.clone(),
                detail: task.detail.clone().unwrap_or_else(|| task.command.clone()),
                runnable: match &task.kind {
                    tasks_json::TaskKind::Other(kind) => {
                        kinds.definitions.iter().any(|one| one.kind == *kind)
                    }
                    _ => true,
                },
            })
            .collect();
        if rows.is_empty() {
            self.status = Some("这个工程没有任务：写一个 .vscode/tasks.json".to_owned());
            return;
        }
        self.tasks_state.task_picker = Some(task_picker::TaskPicker::open(rows));
        self.status = Some("写几个字找任务，上下键挑，回车就跑，Esc 取消".to_owned());
    }

    /// Handles the keys of the picker of the tasks.
    ///
    /// The picker takes every key while it is open: a task that is typed
    /// into the document is not a task.
    pub(crate) fn handle_task_picker_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut picker) = self.tasks_state.task_picker.take() else {
            return false;
        };
        let outcome = picker.handle_key(key, text, self.modifiers.control_key());
        match outcome {
            task_picker::PickerCommand::None => {}
            task_picker::PickerCommand::Close => {
                self.status = Some("取消了".to_owned());
            }
            task_picker::PickerCommand::Run(number) => {
                let definition = self.tasks_state.task_definitions.tasks.get(number).cloned();
                match definition {
                    Some(definition) => self.run_the_task(&definition),
                    None => self.status = Some("这个任务不在了".to_owned()),
                }
            }
        }
        if !matches!(outcome, task_picker::PickerCommand::Close)
            && !matches!(outcome, task_picker::PickerCommand::Run(_))
        {
            self.tasks_state.task_picker = Some(picker);
        }
        true
    }

    /// Opens the picker of the terminal profiles.
    ///
    /// The person picks the shell the terminal starts with, and the name
    /// of it is written into the settings of the user: the way VS Code
    /// does it.
    pub(crate) fn open_the_profile_picker(&mut self) {
        let profiles = self.the_terminal_profiles();
        let current = profiles
            .the_default_one()
            .map(|profile| profile.name.clone());
        let rows: Vec<profile_picker::ProfileRow> = profiles
            .profiles
            .iter()
            .map(|profile| profile_picker::ProfileRow {
                label: profile.name.clone(),
                detail: profile.path.to_string_lossy().into_owned(),
                current: current.as_deref() == Some(profile.name.as_str()),
                detected: profile.detected,
            })
            .collect();
        if rows.is_empty() {
            self.status = Some("这台机器上没找到任何 shell".to_owned());
            return;
        }
        self.tasks_state.profile_picker =
            Some(profile_picker::ProfilePicker::open("默认终端", rows));
        self.status = Some("写几个字找 shell，上下键挑，回车就是它了，Esc 取消".to_owned());
    }

    /// Handles the keys of the picker of the profiles.
    ///
    /// The picker takes every key while it is open: a shell that is typed
    /// into the document is not a shell.
    pub(crate) fn handle_profile_picker_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut picker) = self.tasks_state.profile_picker.take() else {
            return false;
        };
        let outcome = picker.handle_key(key, text, self.modifiers.control_key());
        match outcome {
            profile_picker::PickerCommand::None => {}
            profile_picker::PickerCommand::Close => {
                self.status = Some("取消了".to_owned());
            }
            profile_picker::PickerCommand::Choose(number) => {
                let profiles = self.the_terminal_profiles();
                match profiles.profiles.get(number) {
                    Some(profile) => {
                        let name = profile.name.clone();
                        self.remember_the_default_profile(&name);
                    }
                    None => self.status = Some("这个 profile 不在了".to_owned()),
                }
            }
        }
        if !matches!(outcome, profile_picker::PickerCommand::Close)
            && !matches!(outcome, profile_picker::PickerCommand::Choose(_))
        {
            self.tasks_state.profile_picker = Some(picker);
        }
        true
    }

    /// Collects what the task has said.
    ///
    /// The task talks on a thread of its own, so what it has said is
    /// collected once per frame, the way the output of the agent is.
    pub(crate) fn pump_task(&mut self) -> bool {
        let terminal_changed = self.pump_terminal();
        let Some(task) = self.tasks_state.task.as_ref() else {
            return terminal_changed;
        };
        let output = task.output();
        if output == self.tasks_state.task_output {
            return terminal_changed;
        }
        let state = output.state.clone();
        let lines = output.lines.len();
        let read = self.tasks_state.task_output.lines.len();
        // The lines that are new are read by the matchers: the problems of
        // the task are in what it says.
        if lines > read {
            let fresh: Vec<String> = output.lines[read..].to_vec();
            self.read_the_problems_of(&fresh);
        }
        self.tasks_state.task_output = output;
        if !matches!(state, TaskState::Running) {
            // The task is done: what it says is said once.
            let mut said = TaskPanel::state_text(&state);
            let errors = self
                .tasks_state
                .problems
                .iter()
                .filter(|problem| problem.severity == problem_matcher::Severity::Error)
                .count();
            let warnings = self
                .tasks_state
                .problems
                .iter()
                .filter(|problem| problem.severity == problem_matcher::Severity::Warning)
                .count();
            if errors > 0 || warnings > 0 {
                said.push_str(&format!("（{errors} 个错误，{warnings} 个警告）"));
            }
            self.status = Some(said);
            if self.agent_state.conversations.active().is_some() {
                let success = matches!(state, TaskState::Finished(0)) && errors == 0;
                let summary = self
                    .tasks_state
                    .task_output
                    .lines
                    .iter()
                    .rev()
                    .take(20)
                    .cloned()
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n");
                let command = self.tasks_state.task_title.clone();
                self.record_agent_validation(&command, success, &summary);
            }
            // The task that was waiting for this one runs now.
            if !self.tasks_state.queue.is_empty() {
                self.start_the_next_task();
            }
        } else if lines > 0 {
            self.status = Some(format!("正在跑…（{lines} 行）"));
        }
        true
    }

    /// Reads the problems out of what the task said.
    ///
    /// The matchers of the task read the lines one after another: a problem
    /// may be spread over more than one line, and the matcher knows when it
    /// has all of it.
    pub(crate) fn read_the_problems_of(&mut self, lines: &[String]) {
        let mut found = Vec::new();
        for matcher in self.tasks_state.matchers.iter_mut() {
            for line in lines {
                if let Some(problem) = matcher.feed(line) {
                    found.push(problem);
                }
            }
        }
        self.tasks_state.problems.extend(found);
    }

    /// The terminal that is shown, when there is one.
    pub(crate) fn the_active_terminal(&self) -> Option<&TerminalSession> {
        self.tasks_state
            .terminals
            .get(self.tasks_state.active_terminal)
    }

    /// The terminal that is shown, when there is one.
    pub(crate) fn the_active_terminal_mut(&mut self) -> Option<&mut TerminalSession> {
        let at = self.tasks_state.active_terminal;
        self.tasks_state.terminals.get_mut(at)
    }

    pub(crate) fn pump_terminal(&mut self) -> bool {
        if self.tasks_state.terminals.is_empty() {
            return false;
        }
        // The row of the terminals says how many of them there are, and
        // which one is running.
        self.tasks_state.terminal_tabs = self
            .tasks_state
            .terminals
            .iter()
            .map(|session| task::TerminalTab {
                label: session.profile.clone(),
                number: session.number,
                running: matches!(session.output.state, TaskState::Running),
            })
            .collect();
        if self.visible_bottom_tab() == Some(BottomTab::Terminal)
            && let Some(window) = self.window.as_ref()
        {
            let size = self.window_size(window.scale_factor());
            let area = bottom_panel::content(self.window_layout(size).bottom_panel);
            let cell_width = self.renderer.as_mut().map_or(8.0, |renderer| {
                renderer
                    .measure_text("M", 13.0, TextFamily::Monospace)
                    .width
            });
            let pty_size = portable_pty::PtySize {
                rows: ((area.size.height - 44.0) / 18.0).clamp(1.0, 256.0) as u16,
                cols: ((area.size.width - 24.0) / cell_width.max(1.0)).clamp(1.0, 512.0) as u16,
                pixel_width: 0,
                pixel_height: 0,
            };
            if let Some(shell) = self.the_active_terminal()
                && let Err(error) = shell.terminal.resize(pty_size)
            {
                self.status = Some(format!("终端尺寸更新失败：{error}"));
            }
        }
        let Some(session) = self.the_active_terminal_mut() else {
            return false;
        };
        let output = session.terminal.output();
        let finished = !matches!(output.state, TaskState::Running);
        let cursor = if finished {
            None
        } else {
            session.terminal.cursor()
        };
        if output == session.output && cursor == session.cursor {
            return false;
        }
        session.cursor = cursor;
        session.output = output;
        // What the shell said about the commands that ran is kept: it is
        // what tells the editor where one command ends and the next one
        // begins.
        let shell = session.terminal.shell();
        session.shell = shell;
        // What the shell said is said out loud: the code the last command
        // finished with, and the folder the shell is in.
        self.tasks_state.terminal_note = match session.shell.last_exit_code {
            Some(code) => {
                let mut note = format!("上一条命令退出码 {code}");
                if let Some(folder) = session.shell.cwd.as_ref() {
                    note.push_str(&format!(" · 在 {folder}"));
                }
                note
            }
            None => String::new(),
        };
        if finished {
            // The shell is done: the terminal keeps its screen, the way
            // VS Code keeps it, and the keyboard goes back to the editor.
            self.tasks_state.terminal_has_focus = false;
        }
        true
    }

    /// The rows of the problems that a task found.
    ///
    /// The problems are grouped by the file they are in, the way the
    /// diagnostics of the language server are.
    pub(crate) fn the_rows_of_the_problems_of_the_tasks(&self) -> Vec<SideBarRow> {
        if self.tasks_state.problems.is_empty() {
            return Vec::new();
        }
        let mut by_file: BTreeMap<PathBuf, Vec<&problem_matcher::Problem>> = BTreeMap::new();
        for problem in &self.tasks_state.problems {
            // The filter of the panel narrows the problems of a task down as
            // well: a person who wants the one error in the output of the
            // task should not have to read through all of them.
            let path = problem.path.to_string_lossy().to_string();
            if !self
                .layout_state
                .problem_filter
                .lets_through(&path, &problem.message)
            {
                continue;
            }
            by_file
                .entry(problem.path.clone())
                .or_default()
                .push(problem);
        }
        let mut rows = Vec::new();
        for (path, problems) in by_file {
            let title = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("（不知道是哪个文件）")
                .to_owned();
            rows.push(sidebar::Row::text(title, problems.len().to_string()));
            for problem in problems {
                let mut detail = format!("第 {} 行", problem.line);
                detail.push_str(&format!(" · {}", problem.severity.text()));
                if let Some(code) = problem.code.as_ref() {
                    detail.push_str(&format!(" · {code}"));
                }
                detail.push_str(&format!(" · {}", problem.source));
                let mut row = sidebar::Row::text(problem.message.clone(), detail);
                row.depth = 1;
                row.action = SideBarAction::OpenFileAt {
                    path: path.clone(),
                    line: problem.line as usize,
                };
                rows.push(row);
            }
        }
        rows
    }

    /// Asks the agent what to do about the terminal.
    pub(crate) fn ask_about_the_terminal(&mut self) {
        let lines: Vec<String> = self
            .the_active_terminal()
            .map(|session| session.output.lines.clone())
            .unwrap_or_default();
        let output = ai_ask::the_tail(&lines, ai_ask::TERMINAL_LINES);
        if output.is_empty() && self.tasks_state.terminal_last_command.trim().is_empty() {
            self.refuse("终端里还没有东西");
            return;
        }
        let question = ai_ask::about_the_terminal(&self.tasks_state.terminal_last_command, &output);
        self.ask_the_agent_about(question);
    }

    /// Starts the terminal in the folder of the picked path.
    pub(crate) fn open_the_terminal_at_the_picked_path(&mut self) {
        let Some(path) = self.explorer_primary().map(Path::to_path_buf) else {
            self.status = Some("请先选择文件或文件夹".to_owned());
            return;
        };
        let folder = if path.is_dir() {
            path
        } else {
            match path.parent() {
                Some(parent) => parent.to_path_buf(),
                None => path,
            }
        };
        // The editor has one terminal: one that is running is put in the
        // folder that was asked for, the way VS Code opens the folder in a
        // terminal of its own.
        if !self.tasks_state.terminals.is_empty() {
            self.close_terminal();
        }
        if self.a_modal_is_open() {
            self.status = Some("有个面板开着，先把它关掉再开终端".to_owned());
            return;
        }
        self.select_bottom_tab(BottomTab::Terminal);
        self.start_the_terminal_at(&folder);
    }

    /// Opens the terminal, or gives it the keyboard back.
    ///
    /// The shell starts in the project folder. Escape returns focus to the editor.
    pub(crate) fn open_terminal(&mut self) {
        if !self.tasks_state.terminals.is_empty() {
            // The terminal is already there: it takes the keyboard back.
            self.select_bottom_tab(BottomTab::Terminal);
            self.status = Some("终端拿到了键盘：写命令回车就跑".to_owned());
            return;
        }
        // A panel that takes every key does not open over another one.
        if self.a_modal_is_open() {
            self.status = Some("有个面板开着，先把它关掉再开终端".to_owned());
            return;
        }
        self.select_bottom_tab(BottomTab::Terminal);
        let Some(root) = self.the_root_of_the_project() else {
            self.status = Some("请先打开一个项目，再启动终端".to_owned());
            return;
        };
        self.start_the_terminal_at(&root);
    }

    /// Starts another terminal.
    ///
    /// The terminal that is running stays where it is: a person who wants
    /// a second shell does not want the first one to go away.
    pub(crate) fn new_terminal(&mut self) {
        // A panel that takes every key does not open over another one.
        if self.a_modal_is_open() {
            self.status = Some("有个面板开着，先把它关掉再开终端".to_owned());
            return;
        }
        let Some(root) = self.the_root_of_the_project() else {
            self.status = Some("请先打开一个项目，再启动终端".to_owned());
            return;
        };
        self.select_bottom_tab(BottomTab::Terminal);
        self.start_the_terminal_at(&root);
    }

    /// Starts the terminal in a folder of its own.
    ///
    /// The folder is the one of the path that was picked in the Explorer, when
    /// the terminal is opened from there: a shell that starts at the root of
    /// the project makes the person walk to the place they meant.
    pub(crate) fn start_the_terminal_at(&mut self, root: &Path) {
        self.start_a_terminal_at(root, None);
    }

    /// Starts a terminal in a folder, with the profile the person picked.
    ///
    /// `wanted` is the name of the profile. When it is not there, the
    /// default profile is used, and the shell of the machine when there is
    /// no profile at all.
    pub(crate) fn start_a_terminal_at(&mut self, root: &Path, wanted: Option<&str>) {
        let profiles = self.the_terminal_profiles();
        let profile = wanted
            .and_then(|name| profiles.the_one_named(name).cloned())
            .or_else(|| profiles.the_default_one().cloned());
        let (program, mut args, name, extra) = match profile {
            Some(profile) => (
                profile.path.to_string_lossy().into_owned(),
                profile.args.clone(),
                profile.name.clone(),
                profile.env.clone(),
            ),
            None => {
                let (program, args) = task::shell_command();
                (program.to_owned(), args, "系统默认".to_owned(), Vec::new())
            }
        };
        // The shell is told what to say, so that the editor knows when a
        // command is done and how it went: the way VS Code does it.
        self.write_the_script_of_the_shell(&program, &mut args);
        // The secrets of the person are given to the shell: a build that needs
        // a token reads it from the environment instead of from a file that
        // git can see.
        let mut environment = self.settings_state.secrets.environment();
        environment.extend(extra);
        let number = self.tasks_state.terminals.len() + 1;
        match terminal::Terminal::start_with_environment(
            &program,
            &args,
            root,
            portable_pty::PtySize::default(),
            &environment,
        ) {
            Ok(mut terminal) => {
                if let Some(wake) = self.background_wake() {
                    terminal.set_wake(wake);
                }
                let session = TerminalSession {
                    terminal,
                    shell: shell_integration::ShellState::new(),
                    profile: name,
                    output: TaskOutput::default(),
                    cursor: None,
                    number,
                };
                self.tasks_state.terminals.push(session);
                self.tasks_state.active_terminal = self.tasks_state.terminals.len() - 1;
                self.select_bottom_tab(BottomTab::Terminal);
                self.status = Some("终端开着：写命令回车就跑，Esc 把键盘还给编辑器".to_owned());
            }
            Err(error) => {
                tracing::warn!("could not start the terminal: {error}");
                self.status = Some(format!("终端起不来：{error}"));
            }
        }
    }

    /// The shells the person can pick, and the one that is used by default.
    ///
    /// The profiles the person wrote come first, and the ones the editor
    /// found come after: the person is not asked about a shell they did
    /// not ask for.
    pub(crate) fn the_terminal_profiles(&self) -> terminal_profiles::TerminalProfiles {
        let platform = terminal_profiles::Platform::the_machine();
        let written = self
            .settings_state
            .user_settings
            .get(&platform.the_profiles_key());
        let default = self
            .settings_state
            .user_settings
            .text(&platform.the_default_key())
            .map(|name| name.to_owned());
        let mut profiles = terminal_profiles::parse(written, default.as_deref(), platform);
        let found = terminal_profiles::the_detected_ones(platform, the_program_is_there);
        profiles.profiles.extend(found);
        profiles.check_the_default();
        profiles
    }

    /// Writes the script that tells the editor what the shell is doing.
    ///
    /// The script is what VS Code writes into the shell when it starts
    /// it: the shell says when a command is done, and the editor knows
    /// where one command ends and the next one begins.
    pub(crate) fn write_the_script_of_the_shell(&self, program: &str, args: &mut Vec<String>) {
        let Some(shell) = shell_integration::ShellKind::of(program) else {
            return;
        };
        if !shell.takes_a_script() {
            return;
        }
        let path = std::env::temp_dir().join(format!(
            "codeweaver-shell-{}.{}",
            std::process::id(),
            shell.the_suffix()
        ));
        // When the script cannot be written the shell is started the
        // ordinary way: a shell that does not talk is better than no
        // shell at all.
        if std::fs::write(&path, shell.the_script()).is_err() {
            return;
        }
        args.extend(shell.the_arguments(&path));
    }

    /// Closes the terminal.
    ///
    /// The shell is stopped: a shell that nobody is watching is a shell that
    /// nobody can kill.
    pub(crate) fn close_terminal(&mut self) {
        let at = self.tasks_state.active_terminal;
        if at >= self.tasks_state.terminals.len() {
            self.status = Some("没有正在运行的终端".to_owned());
            return;
        }
        self.close_the_terminal_at(at);
        self.status = Some("终端会话已结束".to_owned());
    }

    /// Closes the terminal at that place in the list.
    pub(crate) fn close_the_terminal_at(&mut self, at: usize) {
        if at >= self.tasks_state.terminals.len() {
            return;
        }
        self.tasks_state.terminals.remove(at);
        if self.tasks_state.terminals.is_empty() {
            self.tasks_state.active_terminal = 0;
        } else if self.tasks_state.active_terminal >= self.tasks_state.terminals.len() {
            // The terminal that was closed was the last one: the one
            // before it takes its place.
            self.tasks_state.active_terminal = self.tasks_state.terminals.len() - 1;
        }
        self.tasks_state.terminal_has_focus = false;
    }

    /// Routes keystrokes to the focused terminal.
    pub(crate) fn handle_terminal_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let ctrl = self.modifiers.control_key();
        let shift = self.modifiers.shift_key();
        let alt = self.modifiers.alt_key();
        let letter = key_letter(key).map(|letter| letter.to_ascii_lowercase());
        if ctrl && shift && letter == Some('t') {
            self.open_terminal();
            return true;
        }
        if !self.tasks_state.terminal_has_focus {
            return false;
        }
        let Some(session) = self.the_active_terminal() else {
            return false;
        };
        if matches!(key, Key::Named(NamedKey::Escape)) && !shift {
            self.tasks_state.terminal_has_focus = false;
            return true;
        }

        let control;
        let application_cursor = session.terminal.application_cursor();
        let bytes = match key {
            Key::Character(_) if ctrl && !shift && !alt => {
                let Some(letter @ 'a'..='z') = letter else {
                    return false;
                };
                control = char::from(letter as u8 - b'a' + 1).to_string();
                control.as_str()
            }
            _ if ctrl || alt => {
                self.tasks_state.terminal_has_focus = false;
                return false;
            }
            Key::Named(NamedKey::Enter) => "\r",
            Key::Named(NamedKey::Escape) => "\x1b",
            Key::Named(NamedKey::Tab) if shift => "\x1b[Z",
            Key::Named(NamedKey::Tab) => "\t",
            Key::Named(NamedKey::Backspace) => "\x7f",
            Key::Named(NamedKey::Delete) => "\x1b[3~",
            Key::Named(NamedKey::Insert) => "\x1b[2~",
            Key::Named(NamedKey::PageUp) => "\x1b[5~",
            Key::Named(NamedKey::PageDown) => "\x1b[6~",
            Key::Named(NamedKey::ArrowUp) => {
                if application_cursor {
                    "\x1bOA"
                } else {
                    "\x1b[A"
                }
            }
            Key::Named(NamedKey::ArrowDown) => {
                if application_cursor {
                    "\x1bOB"
                } else {
                    "\x1b[B"
                }
            }
            Key::Named(NamedKey::ArrowRight) => {
                if application_cursor {
                    "\x1bOC"
                } else {
                    "\x1b[C"
                }
            }
            Key::Named(NamedKey::ArrowLeft) => {
                if application_cursor {
                    "\x1bOD"
                } else {
                    "\x1b[D"
                }
            }
            Key::Named(NamedKey::Home) => {
                if application_cursor {
                    "\x1bOH"
                } else {
                    "\x1b[H"
                }
            }
            Key::Named(NamedKey::End) => {
                if application_cursor {
                    "\x1bOF"
                } else {
                    "\x1b[F"
                }
            }
            Key::Named(NamedKey::Space) => " ",
            Key::Character(value) => text.unwrap_or_else(|| value.as_ref()),
            _ => return true,
        };
        self.write_terminal_input(bytes);
        true
    }

    pub(crate) fn write_terminal_input(&mut self, bytes: &str) {
        // The command that is being typed is written down: the question about
        // the terminal has to know what was run.
        if bytes == "\r" {
            let command = std::mem::take(&mut self.tasks_state.terminal_command);
            if !command.trim().is_empty() {
                self.tasks_state.terminal_last_command = command;
            }
        } else if bytes == "\x7f" {
            self.tasks_state.terminal_command.pop();
        } else {
            self.tasks_state.terminal_command.push_str(bytes);
        }
        if let Some(session) = self.the_active_terminal()
            && let Err(error) = session.terminal.write_input(bytes)
        {
            self.status = Some(error);
        }
    }
}
