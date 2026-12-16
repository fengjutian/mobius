// The explorer behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// Makes the file tree show the directory of a file.
    ///
    /// The tree follows the file that was opened **when the file is outside
    /// it**: a tree of the folder of the file in front of the user is the tree
    /// they are working in. A file inside a folder the tree already shows
    /// leaves the tree alone: the folders the person opened to reach the file
    /// are the folders they are working in, and a tree that jumped to the
    /// folder of the file would take them away. A workspace that is open holds
    /// the tree instead, as does a folder that was opened by hand.
    pub(crate) fn show_tree_of(&mut self, path: &Path) {
        if self.session_state.open_workspace.is_some()
            || self.explorer_state.folder_opened_explicitly
        {
            return;
        }
        let Some(root) = path.parent() else {
            return;
        };
        if self
            .explorer_state
            .tree
            .as_ref()
            .is_some_and(|tree| tree.covers(path))
        {
            return;
        }
        self.explorer_state.tree = Some(FileForest::single(root.to_path_buf()));
        self.open_the_folders_that_were_open();
    }

    pub(crate) fn open_the_folder_box(&mut self) {
        if self.session_state.open_workspace.is_some() {
            self.status = Some("当前已打开工作区，请使用「把文件夹加进工作区」".to_owned());
            return;
        }
        if self.window.is_none() {
            // There is no window to put the dialog on, so the folder is
            // asked for by hand. This is also what keeps the tests from
            // opening a dialog on the desk of the person at the
            // computer.
            self.ask_for_a_folder_by_hand();
            return;
        }
        if self.explorer_state.folder_picker.is_some() {
            self.status = Some("文件夹选择器已经打开了".to_owned());
            return;
        }
        // The dialog of Windows waits on the thread that opened it. When that
        // thread is the thread of the window, the window stops answering
        // while the person looks for a folder, and Windows says the window
        // does not answer. So the dialog runs on a thread of its own, and
        // the window hears the answer the next time it wakes up.
        self.explorer_state.folder_picker = Some(folder_picker::Pending::start(
            self.window_handle(),
            self.background_wake(),
        ));
        self.status = Some("选一个文件夹…".to_owned());
    }

    /// Collects what the dialog that asks for a folder answered.
    ///
    /// The dialog runs on a thread of its own, so the window has to wake up
    /// to hear what the person said.
    pub(crate) fn pump_folder_picker(&mut self) -> bool {
        let Some(picker) = self.explorer_state.folder_picker.as_ref() else {
            return false;
        };
        let Some(answer) = picker.poll() else {
            return false;
        };
        self.explorer_state.folder_picker = None;
        match answer {
            folder_picker::Answer::Picked(path) => {
                self.open_project_folder(&path);
            }
            folder_picker::Answer::Cancelled => {
                self.status = Some("没有选文件夹".to_owned());
            }
            folder_picker::Answer::Failed(error) => {
                self.note(&format!("文件夹选择器启动失败：{error}"));
                self.ask_for_a_folder_by_hand();
            }
        }
        true
    }

    /// Does what was clicked in the side bar.
    ///
    /// The buttons of the title bar are checked **first**: a click on a button
    /// is not a click on a row.
    pub(crate) fn press_side_bar(&mut self, point: Point, sidebar: Rect, content: Rect) {
        if self.layout_state.sidebar.section == Section::Builtin(Activity::Files)
            && let Some(row) = sidebar::hit(&self.sidebar_rows(content), point)
            && let SideBarAction::OpenFile(path) | SideBarAction::ToggleDirectory(path) =
                &row.action
        {
            self.explorer_state.explorer_drag = Some((path.clone(), point));
        }
        let actions = self.the_actions_of_the_title_bar();
        let title = self.sidebar_title();
        let buttons = {
            let Some(renderer) = self.renderer.as_mut() else {
                return;
            };
            let mut measurer = RendererMeasurer::new(renderer, TextFamily::SansSerif);
            sidebar::title_buttons(sidebar, &title, &actions, &mut measurer)
        };
        self.press_the_side_bar(point, content, &buttons);
    }

    /// Does what was clicked in the side bar, with the buttons of the title
    /// bar already worked out.
    pub(crate) fn press_the_side_bar(
        &mut self,
        point: Point,
        content: Rect,
        buttons: &[sidebar::TitleButton],
    ) {
        if let Some(button) = sidebar::hit_button(buttons, point) {
            if button.command == sidebar::MORE_COMMAND {
                let context = self.command_context();
                let keys = self.command_context_keys(&context);
                let actions = self
                    .the_actions_of_the_title_bar()
                    .into_iter()
                    .filter(|action| {
                        !buttons
                            .iter()
                            .any(|button| button.command == action.command)
                    })
                    .map(|action| {
                        let requires_selection = matches!(
                            action.command.as_str(),
                            "explorer.rename" | "explorer.delete"
                        );
                        let enabled = (!requires_selection
                            || !self.explorer_state.explorer_selection.is_empty())
                            && self
                                .commands
                                .is_enabled_with(&action.command, &context, &keys);
                        ExplorerMenuAction::Command {
                            id: action.command,
                            title: action.title,
                            enabled,
                        }
                    })
                    .collect();
                self.take_the_keyboard_from_the_terminal();
                self.agent_state.agent_input_focused = false;
                self.explorer_state.explorer_menu =
                    Some(ExplorerMenu::overflow(button.rect, actions));
                return;
            }
            let command = button.command.clone();
            self.run_the_command_of_the_side_bar(&command);
            return;
        }
        if self.layout_state.sidebar.section == Section::Builtin(Activity::Search)
            && let Some(search) = self.search_state.search.as_mut()
            && search.press_sidebar_field(content, point)
        {
            return;
        }
        let rows = self.sidebar_rows(content);
        let Some(row) = sidebar::hit(&rows, point) else {
            if content.contains(point)
                && self.layout_state.sidebar.section == Section::Builtin(Activity::Files)
            {
                self.explorer_state.explorer_selection.clear();
                self.explorer_state.explorer_anchor = None;
            }
            return;
        };
        // The tree takes the keyboard where it is clicked, the way the panel
        // of VS Code does: the arrows walk the rows from then on.
        let mut opens_the_row = true;
        if matches!(
            self.layout_state.sidebar.section,
            Section::Builtin(Activity::Files)
        ) {
            self.explorer_state.explorer_focus = self.remote_row_count().is_none();
            match &row.action {
                SideBarAction::OpenFile(path) | SideBarAction::ToggleDirectory(path) => {
                    let path = path.clone();
                    if self.modifiers.shift_key() {
                        self.explorer_pick_until(&path);
                        opens_the_row = false;
                    } else if self.modifiers.control_key() {
                        self.explorer_pick_more(&path);
                        opens_the_row = false;
                    } else {
                        self.explorer_pick(&path);
                    }
                }
                _ => {}
            }
        }
        // A directory of the tree is opened and closed. A click that picked a
        // row with a modifier only picked it: the entry is not opened then.
        if opens_the_row {
            match &row.action {
                SideBarAction::None => {}
                SideBarAction::OpenFile(path) => {
                    self.open_from_explorer(path, self.modifiers.alt_key());
                }
                SideBarAction::OpenFolder(path) => {
                    self.open_project_folder(path);
                }
                SideBarAction::OpenRemoteEntry(path) => self.open_remote_entry(path),
                SideBarAction::ToggleSearchGroup(path) => {
                    if !self.search_state.collapsed_search_files.remove(path) {
                        self.search_state
                            .collapsed_search_files
                            .insert(path.clone());
                    }
                }
                SideBarAction::OpenFileAt { path, line } => {
                    self.jump_to_place(
                        NavigationPlace {
                            path: path.clone(),
                            line: *line,
                        },
                        true,
                    );
                }
                SideBarAction::SelectDebugFrame(index) => {
                    let changed = self
                        .debug_state
                        .debug
                        .as_mut()
                        .is_some_and(|debug| debug.select_frame(*index));
                    if changed {
                        self.status = Some(format!("已切换到第 {} 个调用栈帧", index + 1));
                    }
                    self.jump_to_the_frame(*index);
                }
                SideBarAction::ToggleBreakpoint(line) => self.toggle_breakpoint_at(*line),
                SideBarAction::ToggleExceptionBreak(filter) => {
                    let filter = filter.clone();
                    self.toggle_the_exception(&filter);
                }
                SideBarAction::AddFunctionBreakpoint => self.ask_for_a_function(),
                SideBarAction::ForgetFunctionBreakpoint(name) => {
                    let name = name.clone();
                    self.forget_the_function(&name);
                }
                SideBarAction::AddWatchExpression => self.ask_for_a_watch(),
                SideBarAction::ForgetWatchExpression(expression) => {
                    let expression = expression.clone();
                    self.forget_the_watch(&expression);
                }
                SideBarAction::StageGitPath(path) => {
                    self.stage_one_from_source_control_sidebar(path)
                }
                SideBarAction::UnstageGitPath(path) => {
                    self.unstage_one_from_source_control_sidebar(path)
                }
                SideBarAction::ToggleDirectory(path) => {
                    self.toggle_explorer_directory(path);
                }
                // The row a name is being typed into is the row the keys go to:
                // a click on it does nothing else.
                SideBarAction::Editing(_) => {}
                SideBarAction::ToggleExtension(id) => {
                    let id = id.clone();
                    self.toggle_extension(&id);
                }
                SideBarAction::RunCommand(id) => {
                    let id = id.clone();
                    self.run_the_command_of_the_side_bar(&id);
                }
                SideBarAction::NoCommand => {
                    // A row that has no command says so: a row that is pressed and
                    // nothing happens is the one thing that must not be.
                    self.status = Some("这一行没有命令".to_owned());
                }
            }
        }
    }

    /// Opens or closes a directory without letting the second press of a
    /// double click immediately reverse the first press.
    pub(crate) fn toggle_explorer_directory(&mut self, path: &Path) {
        // The filter says what is shown: the tree of the panel is not what is
        // on the screen, and opening a folder in it would change nothing the
        // person can see.
        if self.explorer_state.filtered_tree.is_some() {
            return;
        }
        let now = Instant::now();
        let repeated = self
            .explorer_state
            .last_explorer_directory_click
            .as_ref()
            .is_some_and(|(previous, at)| {
                previous == path && now.duration_since(*at) < Duration::from_millis(500)
            });
        self.explorer_state.last_explorer_directory_click = Some((path.to_path_buf(), now));
        if repeated {
            return;
        }
        if let Some(tree) = self.explorer_state.tree.as_mut() {
            tree.toggle(path);
        }
        self.the_tree_changed();
    }

    /// The tree changed: the open folders are remembered and the session is
    /// written.
    ///
    /// A person who closes the window and comes back finds the folders open
    /// the way they were left. That is what VS Code does.
    pub(crate) fn the_tree_changed(&mut self) {
        self.remember_the_open_folders();
        self.save_session();
    }

    /// Opens or closes the box that filters the files of the tree.
    ///
    /// The box is the way VS Code lets a person look for a file whose name
    /// they remember, without walking the tree by hand.
    pub(crate) fn toggle_the_filter_of_the_tree(&mut self) {
        if self.explorer_state.explorer_filter.is_some() {
            self.close_the_filter_of_the_tree();
            self.status = Some("筛选框关掉了".to_owned());
            return;
        }
        self.explorer_state.explorer_filter = Some(RenameBox::message("筛选"));
        self.explorer_state.filtered_tree = None;
        self.explorer_state.filtered_needle = String::new();
        // The box has the keyboard: what is written in it is a name, not a
        // command of the editor.
        self.explorer_state.explorer_focus = false;
        self.status = Some("写下文件名的一部分，树里就只剩这些文件".to_owned());
    }

    /// Closes the box that filters the files, and shows the tree as it was.
    pub(crate) fn close_the_filter_of_the_tree(&mut self) {
        self.explorer_state.explorer_filter = None;
        self.explorer_state.filtered_tree = None;
        self.explorer_state.filtered_needle = String::new();
    }

    /// Opens the box that filters the files, with a letter already in it.
    ///
    /// This is what VS Code does: a letter typed in the tree looks for a file,
    /// and the box that filters the files is where the letter goes.
    pub(crate) fn open_the_filter_of_the_tree_with(&mut self, letter: &str) {
        if self.explorer_state.explorer_filter.is_none() {
            self.toggle_the_filter_of_the_tree();
        }
        let Some(mut box_) = self.explorer_state.explorer_filter.take() else {
            return;
        };
        box_.type_text(letter);
        self.explorer_state.explorer_filter = Some(box_);
        self.read_the_tree_of_the_filter();
    }

    /// The keys of the box that filters the files.
    ///
    /// The box takes every key while it is open: the name that is written in
    /// it is not a command of the editor.
    pub(crate) fn handle_the_filter_of_the_tree<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut box_) = self.explorer_state.explorer_filter.take() else {
            return false;
        };
        match key {
            Key::Named(NamedKey::Escape) => {
                self.close_the_filter_of_the_tree();
                self.status = Some("筛选框关掉了".to_owned());
            }
            _ => {
                box_.handle_key(key, text, self.modifiers.control_key());
                self.explorer_state.explorer_filter = Some(box_);
                self.read_the_tree_of_the_filter();
            }
        }
        true
    }

    /// Reads the tree that the filter asks for.
    ///
    /// The tree is read from the disk, not from what is open: the person is
    /// looking for a file and does not know where it is, so the folders that
    /// are closed are read as well. The tree of the panel is left alone: it is
    /// what is shown when the filter is closed.
    pub(crate) fn read_the_tree_of_the_filter(&mut self) {
        let Some(box_) = self.explorer_state.explorer_filter.as_ref() else {
            return;
        };
        let needle = box_.text().trim().to_owned();
        if needle.is_empty() {
            self.explorer_state.filtered_tree = None;
            self.explorer_state.filtered_needle = String::new();
            return;
        }
        if self.explorer_state.filtered_needle == needle {
            return;
        }
        let roots = self
            .explorer_state
            .tree
            .as_ref()
            .map(|tree| tree.roots_with_their_names())
            .unwrap_or_default();
        self.explorer_state.filtered_tree = Some(FileForest::filtered(roots, &needle));
        self.explorer_state.filtered_needle = needle;
    }

    /// Reads the open folders out of the tree.
    ///
    /// The tree is the one that knows: the folders that are open are the ones
    /// it shows.
    pub(crate) fn remember_the_open_folders(&mut self) {
        let Some(tree) = self.explorer_state.tree.as_ref() else {
            return;
        };
        self.explorer_state.expanded_paths = tree.expanded_paths();
    }

    /// Opens the folders that were open when the window was closed.
    ///
    /// The tree is read lazily, so the folders are opened one layer at a
    /// time: a folder inside a folder that was never read is not in the tree
    /// yet.
    pub(crate) fn open_the_folders_that_were_open(&mut self) {
        let paths = self.explorer_state.expanded_paths.clone();
        if paths.is_empty() {
            return;
        }
        let Some(tree) = self.explorer_state.tree.as_mut() else {
            return;
        };
        tree.expand_paths(&paths);
        // What the tree could open is what is remembered: a folder that is
        // not there any more is not remembered either.
        self.explorer_state.expanded_paths = tree.expanded_paths();
    }

    /// Runs the command of a row or of a button of the side bar.
    ///
    /// The command of the side bar is the command of the editor: it may belong
    /// to an extension, and then the host runs it.
    pub(crate) fn run_the_command_of_the_side_bar(&mut self, id: &str) {
        if self.commands.get(id).is_none() {
            self.status = Some(format!("没有这条命令：{id}"));
            self.note(&format!("没有这条命令：{id}"));
            return;
        }
        self.dispatch_action(
            app_action::Action::command(id),
            app_action::DispatchContext::new(app_action::DispatchSource::Sidebar),
        );
    }

    /// Does what the piece of the path under the point says.
    pub(crate) fn go_to_the_place_of_the_path(&mut self, strip: &breadcrumbs::Strip, point: Point) {
        let Some(crumb) = breadcrumbs::hit(strip, point) else {
            return;
        };
        // A symbol of the file stands for a line of it: clicking it goes
        // there, the way the outline does.
        if let Some(line) = crumb.line {
            if self.index_of_the_file(&crumb.path).is_none() {
                self.open_file(&crumb.path);
            }
            self.go_to_line(line);
            self.status = Some(format!("{}（第 {line} 行）", crumb.label));
            return;
        }
        if crumb.file {
            self.status = Some(format!("已经在这个文件里：{}", crumb.path.display()));
            return;
        }
        // A folder of the path is a folder of files, and the side bar shows
        // it. A folder the tree already holds is shown **where it is**: the
        // tree keeps its root, so the folders above the folder stay rows. A
        // tree that moved onto the folder would take the person's place away:
        // the level they came from would be gone.
        self.layout_state
            .sidebar
            .show(Section::Builtin(Activity::Files));
        if self.show_the_row_of(&crumb.path) {
            self.status = Some(format!("文件树里现在看的是 {}", crumb.path.display()));
            return;
        }
        // The folder is not in the tree, so the tree goes there. The workspace
        // that was open lets go of the tree: the tree is that folder now, not
        // the folders of the workspace.
        self.explorer_state.tree = Some(FileForest::single(crumb.path.clone()));
        // The project is now that folder: the backups of the work that is not
        // saved follow the project.
        self.session_state.project_roots = vec![crumb.path.clone()];
        self.open_the_folders_that_were_open();
        self.session_state.open_workspace = None;
        // The workspace lets go of the settings as well: the size of the text
        // is the size of the user again.
        self.apply_the_settings_of_the_workspace();
        self.status = Some(format!("文件树现在看的是 {}", crumb.path.display()));
    }

    /// Opens the folders above `path` in the tree and scrolls its row into
    /// sight, without moving the tree onto the path.
    ///
    /// The tree is left where it is: the folders a person opened to get to a
    /// place are part of that place. The scroll moves as little as it takes,
    /// so the folders above the row stay in sight.
    ///
    /// Returns false when the tree does not hold the path.
    pub(crate) fn show_the_row_of(&mut self, path: &Path) -> bool {
        if !self
            .explorer_state
            .tree
            .as_ref()
            .is_some_and(|tree| tree.covers(path))
        {
            return false;
        }
        let scale_factor = self
            .window
            .as_ref()
            .map(|window| window.scale_factor())
            .unwrap_or(1.0);
        let content = self
            .window_layout(self.window_size(scale_factor))
            .sidebar_content();
        let Some(tree) = self.explorer_state.tree.as_mut() else {
            return false;
        };
        let mut folders: Vec<PathBuf> = path.ancestors().skip(1).map(Path::to_path_buf).collect();
        folders.reverse();
        for folder in folders {
            if tree
                .nodes()
                .iter()
                .any(|node| node.path == folder && !node.expanded)
            {
                tree.toggle(&folder);
            }
        }
        if tree
            .nodes()
            .iter()
            .any(|node| node.path == path && !node.expanded)
        {
            tree.toggle(path);
        }
        let Some(index) = tree.nodes().iter().position(|node| node.path == path) else {
            return false;
        };
        let list = mobius_ui::list::ListViewport::new(
            tree.nodes().len(),
            content.size.height,
            sidebar::ROW_HEIGHT,
        );
        self.explorer_state.explorer_scroll =
            list.reveal(self.explorer_state.explorer_scroll, index);
        // The folders that were opened to show the file are open now, and
        // the next window finds them open too.
        self.the_tree_changed();
        self.explorer_pick(path);
        true
    }

    /// Opens the context menu of the Explorer row under the pointer.
    pub(crate) fn press_explorer_context_menu(&mut self, scale_factor: f64) {
        let Some(cursor) = self.cursor else {
            return;
        };
        let size = self.window_size(scale_factor);
        let layout = self.window_layout(size);
        if !matches!(
            self.layout_state.sidebar.section,
            Section::Builtin(Activity::Files)
        ) || !layout.sidebar_content().contains(cursor)
        {
            self.explorer_state.explorer_menu = None;
            return;
        }
        let rows = self.sidebar_rows(layout.sidebar_content());
        let Some(row) = sidebar::hit(&rows, cursor) else {
            self.explorer_state.explorer_menu = None;
            return;
        };
        let path = match &row.action {
            SideBarAction::OpenFile(path) | SideBarAction::ToggleDirectory(path) => path.clone(),
            _ => return,
        };
        self.explorer_pick(&path);
        self.explorer_state.explorer_focus = true;
        self.explorer_state.explorer_menu = Some(ExplorerMenu::new(path, cursor));
    }

    pub(crate) fn run_explorer_menu_action(
        &mut self,
        menu: &ExplorerMenu,
        action: ExplorerMenuAction,
    ) {
        if let ExplorerMenuAction::Command { id, enabled, .. } = &action {
            if *enabled {
                self.run_the_command_of_the_side_bar(id);
            }
            return;
        }
        self.explorer_pick(&menu.path);
        let command = match action {
            ExplorerMenuAction::Copy => return self.remember_explorer_clipboard(false),
            ExplorerMenuAction::Cut => return self.remember_explorer_clipboard(true),
            ExplorerMenuAction::Paste => return self.paste_explorer_clipboard(),
            ExplorerMenuAction::CopyPath => return self.copy_explorer_path(),
            ExplorerMenuAction::CopyRelativePath => return self.copy_the_relative_path(),
            ExplorerMenuAction::RevealInOs => {
                return self.reveal_the_picked_path_in_the_file_manager();
            }
            ExplorerMenuAction::OpenInTerminal => {
                return self.open_the_terminal_at_the_picked_path();
            }
            ExplorerMenuAction::Preview => {
                self.open_file_with_preview(&menu.path, true);
                return;
            }
            ExplorerMenuAction::NewFile => "newFile",
            ExplorerMenuAction::NewFolder => "newFolder",
            ExplorerMenuAction::Rename => "rename",
            ExplorerMenuAction::Delete => "delete",
            ExplorerMenuAction::Command { .. } => unreachable!(),
        };
        if matches!(
            action,
            ExplorerMenuAction::NewFile | ExplorerMenuAction::NewFolder
        ) {
            let directory = menu.target_directory().to_path_buf();
            self.explorer_pick(&directory);
        }
        self.open_explorer_edit(command);
    }

    pub(crate) fn handle_explorer_menu_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        let Some(mut menu) = self.explorer_state.explorer_menu.take() else {
            return false;
        };
        match key {
            Key::Named(NamedKey::Escape) => {}
            Key::Named(NamedKey::ArrowDown) => {
                menu.select_next();
                self.explorer_state.explorer_menu = Some(menu);
            }
            Key::Named(NamedKey::ArrowUp) => {
                menu.select_previous();
                self.explorer_state.explorer_menu = Some(menu);
            }
            Key::Named(NamedKey::Enter) => {
                if let Some(action) = menu.selected() {
                    self.run_explorer_menu_action(&menu, action);
                } else {
                    self.explorer_state.explorer_menu = Some(menu);
                }
            }
            _ => self.explorer_state.explorer_menu = Some(menu),
        }
        true
    }

    /// Puts the row whose name is being typed into the rows of the tree.
    ///
    /// VS Code asks for the name of a new file or folder **in the tree**: the
    /// row stands where the entry will stand, the rows under it move down,
    /// and the mark in front of the name is the mark of the file the name
    /// would make. A name that is being changed takes the row of the entry it
    /// belongs to.
    pub(crate) fn rows_with_the_name_being_typed(
        &self,
        rows: Vec<SideBarRow>,
        panel: Rect,
    ) -> Vec<SideBarRow> {
        let Some((edit, box_)) = self.explorer_state.explorer_edit.as_ref() else {
            return rows;
        };
        let mut rows = rows;
        match edit {
            ExplorerEdit::NewFile(parent) | ExplorerEdit::NewFolder(parent) => {
                let directory = matches!(edit, ExplorerEdit::NewFolder(_));
                // The entry goes inside a directory that is selected, beside
                // a file that is selected, and at the top of the tree when
                // nothing is selected — the places VS Code puts it in.
                let (index, depth) = match self.explorer_primary() {
                    Some(selected) if selected.is_dir() => rows
                        .iter()
                        .position(|row| {
                            matches!(&row.action, SideBarAction::ToggleDirectory(path) if path == selected)
                        })
                        .map(|index| (index + 1, rows[index].depth + 1))
                        .unwrap_or((0, 0)),
                    Some(selected) => rows
                        .iter()
                        .position(|row| {
                            matches!(
                                &row.action,
                                SideBarAction::OpenFile(path) | SideBarAction::ToggleDirectory(path)
                                    if path == selected
                            )
                        })
                        .map(|index| (index + 1, rows[index].depth))
                        .unwrap_or((0, 0)),
                    None => (0, 0),
                };
                let name = box_.text().trim().to_owned();
                rows.insert(
                    index.min(rows.len()),
                    SideBarRow {
                        title: box_.text().to_owned(),
                        detail: String::new(),
                        depth,
                        directory,
                        expanded: false,
                        // The mark follows the name: a file that is being
                        // named is marked as that kind of file.
                        action: SideBarAction::Editing(parent.join(name)),
                        selected: false,
                        rect: Rect::new(0.0, 0.0, 0.0, 0.0),
                    },
                );
            }
            ExplorerEdit::Rename(path) => {
                if let Some(row) = rows.iter_mut().find(|row| {
                    matches!(
                        &row.action,
                        SideBarAction::OpenFile(open) | SideBarAction::ToggleDirectory(open)
                            if open == path
                    )
                }) {
                    row.title = box_.text().to_owned();
                    row.action = SideBarAction::Editing(path.clone());
                }
            }
            // A deletion is not a name that is typed into the tree.
            ExplorerEdit::Delete(_) => {}
        }
        sidebar::list_rows(panel, rows)
    }

    /// Re-reads the expanded folders shown by the Explorer.
    pub(crate) fn refresh_explorer(&mut self) {
        let Some(tree) = self.explorer_state.tree.as_mut() else {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("explorer.nothing_to_refresh")
                    .to_owned(),
            );
            return;
        };
        match tree.refresh() {
            Ok(()) => {
                self.status = Some(
                    self.settings_state
                        .translator
                        .t("explorer.refreshed")
                        .to_owned(),
                )
            }
            Err(error) => {
                self.status = Some(
                    self.settings_state
                        .translator
                        .t_with("explorer.refresh_failed", &[("error", &error.to_string())]),
                )
            }
        }
    }

    /// Collapses every folder shown by the Explorer.
    pub(crate) fn collapse_explorer(&mut self) {
        let Some(tree) = self.explorer_state.tree.as_mut() else {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("explorer.nothing_to_collapse")
                    .to_owned(),
            );
            return;
        };
        tree.collapse_all();
        self.status = Some(
            self.settings_state
                .translator
                .t("explorer.collapsed")
                .to_owned(),
        );
    }

    /// The path the Explorer is standing on, when it has to pick one.
    ///
    /// It is the last path that was picked: the one a name is typed for, and
    /// the one the tree walks from.
    pub(crate) fn explorer_primary(&self) -> Option<&Path> {
        self.explorer_state
            .explorer_selection
            .last()
            .map(PathBuf::as_path)
    }

    /// Picks one path and lets the rest go.
    pub(crate) fn explorer_pick(&mut self, path: &Path) {
        self.explorer_state.explorer_selection = vec![path.to_path_buf()];
        self.explorer_state.explorer_anchor = Some(path.to_path_buf());
        self.sync_explorer_tree_state();
        self.explorer_state
            .explorer_tree_state
            .set_cursor(Some(&path.to_path_buf()));
    }

    /// Mirrors the business-owned forest into ui-kit's stable identity model.
    fn sync_explorer_tree_state(&mut self) {
        let tree = self
            .explorer_state
            .filtered_tree
            .as_ref()
            .or(self.explorer_state.tree.as_ref());
        let nodes = tree
            .map(|tree| {
                tree.nodes()
                    .iter()
                    .map(|node| {
                        mobius_ui::tree_state::TreeNode::leaf(
                            node.path.clone(),
                            None,
                            node.path
                                .file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or_default(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.explorer_state.explorer_tree_state.set_nodes(nodes);
        self.explorer_state
            .explorer_tree_state
            .set_filter(self.explorer_state.filtered_needle.clone());
    }

    /// 把树上看得见的行都选中。
    ///
    /// Ctrl+A 在树有键盘的时候走这条路：VS Code 的 Ctrl+A 在资源管理器里
    /// 说的也是这件事。筛选框里筛出来的树算数，筛之前的树不算。
    pub(crate) fn select_every_row_of_the_tree(&mut self) {
        let tree = self
            .explorer_state
            .filtered_tree
            .as_ref()
            .or(self.explorer_state.tree.as_ref());
        let Some(tree) = tree else {
            self.explorer_state.explorer_selection.clear();
            self.explorer_state.explorer_anchor = None;
            return;
        };
        self.explorer_state.explorer_selection =
            tree.nodes().iter().map(|node| node.path.clone()).collect();
        self.explorer_state.explorer_anchor =
            self.explorer_state.explorer_selection.first().cloned();
        self.status = Some(format!(
            "选中了 {} 个",
            self.explorer_state.explorer_selection.len()
        ));
    }

    /// Adds a path to the pick, or takes it away when it was already picked.
    pub(crate) fn explorer_pick_more(&mut self, path: &Path) {
        if let Some(index) = self
            .explorer_state
            .explorer_selection
            .iter()
            .position(|picked| picked == path)
        {
            self.explorer_state.explorer_selection.remove(index);
        } else {
            self.explorer_state
                .explorer_selection
                .push(path.to_path_buf());
        }
        self.explorer_state.explorer_anchor = Some(path.to_path_buf());
    }

    /// Picks every path between the anchor and this one, the way a Shift+click
    /// does in VS Code.
    pub(crate) fn explorer_pick_until(&mut self, path: &Path) {
        let rows = self.visible_explorer_rows();
        let paths: Vec<PathBuf> = rows
            .iter()
            .filter_map(|row| match &row.action {
                SideBarAction::OpenFile(path) | SideBarAction::ToggleDirectory(path) => {
                    Some(path.clone())
                }
                _ => None,
            })
            .collect();
        let anchor = self
            .explorer_state
            .explorer_anchor
            .clone()
            .or_else(|| self.explorer_primary().map(Path::to_path_buf));
        let Some(anchor) = anchor else {
            self.explorer_pick(path);
            return;
        };
        let (Some(from), Some(to)) = (
            paths.iter().position(|picked| picked == &anchor),
            paths.iter().position(|picked| picked == path),
        ) else {
            self.explorer_pick(path);
            return;
        };
        let (from, to) = if from <= to { (from, to) } else { (to, from) };
        self.explorer_state.explorer_selection = paths[from..=to].to_vec();
    }

    /// Handles the keys of the tree of the Explorer.
    ///
    /// The tree has the keyboard when one of its rows is clicked: the arrows
    /// walk the rows, Enter opens them, Backspace goes to the folder above and
    /// Esc gives the keyboard back to the text — the keys VS Code gives the
    /// Explorer.
    pub(crate) fn handle_explorer_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        if !self.explorer_state.explorer_focus || self.a_modal_is_open() {
            return false;
        }
        if self.modifiers.control_key() || self.modifiers.alt_key() {
            return false;
        }
        match key {
            Key::Named(NamedKey::Escape) => {
                self.explorer_state.explorer_focus = false;
                self.status = Some("键盘已返回编辑器".to_owned());
            }
            Key::Named(NamedKey::ArrowDown) => self.move_in_the_explorer(1),
            Key::Named(NamedKey::ArrowUp) => self.move_in_the_explorer(-1),
            Key::Named(NamedKey::Home) => self.move_in_the_explorer(isize::MIN),
            Key::Named(NamedKey::End) => self.move_in_the_explorer(isize::MAX),
            Key::Named(NamedKey::Enter) => self.open_the_picked_row(),
            Key::Named(NamedKey::ArrowRight) => self.open_the_picked_folder(true),
            Key::Named(NamedKey::ArrowLeft) => self.open_the_picked_folder(false),
            Key::Named(NamedKey::Backspace) => self.go_to_the_folder_above(),
            // A letter typed while the tree has the keys is not a letter of the
            // document behind it: the tree takes it, and puts it in the box
            // that filters the files, the way VS Code does.
            Key::Character(character) => self.open_the_filter_of_the_tree_with(character.as_ref()),
            _ => return false,
        }
        true
    }

    /// Walks the rows of the tree, and keeps the row that is picked on screen.
    pub(crate) fn move_in_the_explorer(&mut self, step: isize) {
        self.sync_explorer_tree_state();
        let current = self.explorer_primary().map(Path::to_path_buf);
        self.explorer_state
            .explorer_tree_state
            .set_cursor(current.as_ref());
        let direction = if step == isize::MIN {
            mobius_ui::action::Direction::Start
        } else if step == isize::MAX {
            mobius_ui::action::Direction::End
        } else if step < 0 {
            mobius_ui::action::Direction::Up
        } else {
            mobius_ui::action::Direction::Down
        };
        let paths = self.explorer_state.explorer_tree_state.visible_ids();
        if paths.is_empty() {
            return;
        }
        let Some(path) = self
            .explorer_state
            .explorer_tree_state
            .move_cursor(direction, 10)
        else {
            return;
        };
        let next = paths
            .iter()
            .position(|candidate| candidate == &path)
            .unwrap_or(0);
        self.explorer_pick(&path);
        self.reveal_the_explorer_row(next, paths.len());
    }

    /// Scrolls the tree so that the row is on screen.
    pub(crate) fn reveal_the_explorer_row(&mut self, index: usize, rows: usize) {
        let scale_factor = self
            .window
            .as_ref()
            .map(|window| window.scale_factor())
            .unwrap_or(1.0);
        let content = self
            .window_layout(self.window_size(scale_factor))
            .sidebar_content();
        let list =
            mobius_ui::list::ListViewport::new(rows, content.size.height, sidebar::ROW_HEIGHT);
        self.explorer_state.explorer_scroll =
            list.reveal(self.explorer_state.explorer_scroll, index);
    }

    /// Opens the row that is picked: a file in the editor, a folder in place.
    pub(crate) fn open_the_picked_row(&mut self) {
        let Some(path) = self.explorer_primary().map(Path::to_path_buf) else {
            return;
        };
        if path.is_dir() {
            self.toggle_explorer_directory(&path);
        } else {
            self.open_file_with_preview(&path, false);
        }
    }

    /// Opens a folder with the right arrow, and closes it with the left one.
    ///
    /// A folder that is already open moves to the row of its first child with
    /// the right arrow, and a folder that is closed moves to the row of the
    /// folder it is in with the left one — the way VS Code walks a tree.
    pub(crate) fn open_the_picked_folder(&mut self, opening: bool) {
        let Some(path) = self.explorer_primary().map(Path::to_path_buf) else {
            return;
        };
        if path.is_dir() {
            let open = self.explorer_state.tree.as_ref().is_some_and(|tree| {
                tree.nodes()
                    .iter()
                    .any(|node| node.path == path && node.expanded)
            });
            if opening == open {
                self.move_in_the_explorer(if opening { 1 } else { -1 });
            } else {
                self.toggle_explorer_directory(&path);
            }
            return;
        }
        // A file has no children: the right arrow does nothing, the left one
        // goes to the folder it is in.
        if !opening {
            self.go_to_the_folder_above();
        }
    }

    /// Picks the folder the picked path is in.
    pub(crate) fn go_to_the_folder_above(&mut self) {
        let Some(path) = self.explorer_primary().map(Path::to_path_buf) else {
            return;
        };
        let Some(parent) = path.parent().map(Path::to_path_buf) else {
            return;
        };
        let rows: Vec<PathBuf> = self
            .explorer_state
            .tree
            .as_ref()
            .map(|tree| tree.nodes().iter().map(|node| node.path.clone()).collect())
            .unwrap_or_default();
        let Some(index) = rows.iter().position(|row| row == &parent) else {
            return;
        };
        self.explorer_pick(&parent);
        self.reveal_the_explorer_row(index, rows.len());
    }

    /// The rows of the Explorer as they are drawn right now.
    pub(crate) fn visible_explorer_rows(&self) -> Vec<SideBarRow> {
        let scale_factor = self
            .window
            .as_ref()
            .map(|window| window.scale_factor())
            .unwrap_or(1.0);
        let content = self
            .window_layout(self.window_size(scale_factor))
            .sidebar_content();
        self.sidebar_rows(content)
    }

    pub(crate) fn explorer_target_directory(&self) -> Option<PathBuf> {
        if let Some(path) = self.explorer_primary() {
            if path.is_dir() {
                return Some(path.to_path_buf());
            }
            return path.parent().map(Path::to_path_buf);
        }
        self.explorer_state
            .tree
            .as_ref()?
            .roots()
            .first()
            .map(|path| path.to_path_buf())
    }

    pub(crate) fn poll_explorer_tree(&mut self) -> bool {
        // The directories are looked at whatever is on screen: a file that
        // another program makes is a file the tree does not have, and a panel
        // that is not on screen does not make that less true.
        let directories_changed = self.poll_the_directories();
        if self
            .explorer_state
            .explorer_refresh_at
            .is_some_and(|time| time.elapsed() < Duration::from_secs(1))
            || !self.layout_state.sidebar.is_open()
            || self.layout_state.sidebar.section != Section::Builtin(Activity::Files)
        {
            return directories_changed;
        }
        // Git is asked about the project now and then, so that the letters
        // next to the files stay true. Git is asked on a thread of its own:
        // the window does not wait for the answer of a program of the
        // machine.
        if self
            .explorer_state
            .badges_asked_at
            .is_none_or(|time| time.elapsed() >= Duration::from_secs(5))
        {
            self.ask_git_about_the_badges();
        }
        let badges_changed = self.take_the_badges();
        let Some(tree) = self.explorer_state.tree.as_mut() else {
            return badges_changed;
        };
        self.explorer_state.explorer_refresh_at = Some(Instant::now());
        let before = tree.nodes().to_vec();
        let _ = tree.refresh();
        self.explorer_state
            .explorer_selection
            .retain(|path| path.exists());
        let anchor = self.explorer_state.explorer_anchor.take();
        self.explorer_state.explorer_anchor = anchor.filter(|path| path.exists());
        before != tree.nodes() || badges_changed
    }

    /// Looks at the directories the tree has read, and says what changed.
    ///
    /// It is what makes a file that another program made show up in the tree
    /// without the person closing and opening the panel: the names of the
    /// directories are compared with the names they had a moment ago, and a
    /// name that appeared or went away is said in the state line and read
    /// into the tree.
    ///
    /// Returns whether the tree changed.
    pub(crate) fn poll_the_directories(&mut self) -> bool {
        if self
            .explorer_state
            .directory_watch_at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
        {
            return false;
        }
        let Some(tree) = self.explorer_state.tree.as_ref() else {
            return false;
        };
        self.explorer_state.directory_watch_at = Some(Instant::now());
        let changes = self.explorer_state.directory_watch.look(tree);
        if changes.is_empty() {
            return false;
        }
        if let Some(search) = self.search_state.search.as_mut() {
            search.refresh_after_tree_change(&changes);
        }
        if changes
            .iter()
            .all(|change| matches!(change, mobius_workspace::dirwatch::TreeChange::Modified(_)))
        {
            return false;
        }
        // The tree is read again with the names that are there now: the rows
        // of a folder that was read are read again, and a row whose file is
        // gone goes with it.
        if let Some(tree) = self.explorer_state.tree.as_mut() {
            let _ = tree.refresh();
        }
        self.explorer_state
            .explorer_selection
            .retain(|path| path.exists());
        self.explorer_state.explorer_anchor = self
            .explorer_state
            .explorer_anchor
            .take()
            .filter(|path| path.exists());
        self.status = Some(the_words_of(&changes));
        true
    }

    /// Asks git, on a thread of its own, what changed in the project.
    ///
    /// The letters are put on the files when the answer comes. A question
    /// that is being answered is not asked again.
    pub(crate) fn ask_git_about_the_badges(&mut self) {
        if self.explorer_state.badges_result.is_some() {
            // Git is still working on the last question.
            return;
        }
        let Some(root) = self.the_repository_of_the_tree() else {
            return;
        };
        let (sender, receiver) = std::sync::mpsc::channel();
        let wake = self.background_wake();
        std::thread::spawn(move || {
            let said = match git::status(&root) {
                Ok(status) => Ok(git::badges(&root, &status)),
                Err(error) => Err(error),
            };
            let _ = sender.send(said);
            if let Some(wake) = wake {
                wake();
            }
        });
        self.explorer_state.badges_result = Some(receiver);
        self.explorer_state.badges_asked_at = Some(Instant::now());
    }

    /// Takes the answer of git, when it comes.
    ///
    /// Returns whether the letters changed: the tree is drawn again when they
    /// do.
    pub(crate) fn take_the_badges(&mut self) -> bool {
        let Some(receiver) = self.explorer_state.badges_result.as_ref() else {
            return false;
        };
        let answer = match receiver.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                self.explorer_state.badges_result = None;
                return false;
            }
        };
        self.explorer_state.badges_result = None;
        match answer {
            Ok(badges) => {
                if badges == self.explorer_state.badges {
                    return false;
                }
                self.explorer_state.badges = badges;
                true
            }
            // Git could not answer: the letters stay as they were. The
            // person is told when they ask git themselves.
            Err(_) => false,
        }
    }

    /// The repository the tree of files is in.
    ///
    /// It is the repository of the first folder of the tree: the tree is
    /// about that folder, and the letters are about that repository.
    pub(crate) fn the_repository_of_the_tree(&self) -> Option<PathBuf> {
        let root = self
            .explorer_state
            .tree
            .as_ref()
            .and_then(|tree| tree.roots().first().copied())?;
        git::repository_root(root)
    }

    pub(crate) fn reveal_current_file(&mut self) {
        let Some(path) = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            self.status = Some("当前标签页没有文件".to_owned());
            return;
        };
        if !self.show_the_row_of(&path) {
            self.status = Some("当前文件不在可见的项目树中".to_owned());
            return;
        }
        self.layout_state
            .sidebar
            .show(Section::Builtin(Activity::Files));
        self.status = Some(
            self.settings_state
                .translator
                .t_with("explorer.reveal", &[("path", &path.display().to_string())]),
        );
    }

    pub(crate) fn remember_explorer_clipboard(&mut self, cut: bool) {
        if let Some(path) = self.explorer_primary().map(Path::to_path_buf) {
            let key = if cut { "explorer.cut" } else { "explorer.copy" };
            self.status = Some(
                self.settings_state
                    .translator
                    .t_with(key, &[("path", &path.display().to_string())]),
            );
            self.explorer_state.explorer_clipboard = Some((path, cut));
        } else {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("explorer.select_item")
                    .to_owned(),
            );
        }
    }

    pub(crate) fn paste_explorer_clipboard(&mut self) {
        let Some((source, cut)) = self.explorer_state.explorer_clipboard.clone() else {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("explorer.clipboard_empty")
                    .to_owned(),
            );
            return;
        };
        let Some(folder) = self.explorer_target_directory() else {
            return;
        };
        if self.transfer_explorer_entry(&source, &folder, cut) && cut {
            self.explorer_state.explorer_clipboard = None;
        }
    }

    pub(crate) fn copy_explorer_path(&mut self) {
        let Some(path) = self.explorer_primary() else {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("explorer.select_item")
                    .to_owned(),
            );
            return;
        };
        let text = path.to_string_lossy().into_owned();
        #[cfg(windows)]
        let result = write_windows_clipboard(&text);
        #[cfg(not(windows))]
        let result: Result<(), String> = Err("当前平台没有剪贴板后端".to_owned());
        self.status = Some(match result {
            Ok(()) => self
                .settings_state
                .translator
                .t_with("explorer.copy_path", &[("text", &text)]),
            Err(error) => self
                .settings_state
                .translator
                .t_with("explorer.copy_path_failed", &[("error", &error)]),
        });
    }

    /// Copies the picked path as the project sees it: internal/store.go.
    ///
    /// The path that is copied is the one a person would type in the code, so
    /// the root of the project is taken off it. A path that is not in the
    /// project is copied as it is.
    pub(crate) fn copy_the_relative_path(&mut self) {
        let Some(path) = self.explorer_primary().map(Path::to_path_buf) else {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("explorer.select_item")
                    .to_owned(),
            );
            return;
        };
        let root = self.explorer_state.tree.as_ref().and_then(|tree| {
            tree.roots()
                .into_iter()
                .find(|root| path.starts_with(root))
                .map(Path::to_path_buf)
        });
        let text = match root.as_ref().and_then(|root| path.strip_prefix(root).ok()) {
            Some(relative) => relative.to_string_lossy().into_owned(),
            None => path.to_string_lossy().into_owned(),
        };
        #[cfg(windows)]
        let result = write_windows_clipboard(&text);
        #[cfg(not(windows))]
        let result: Result<(), String> = Err("当前平台没有剪贴板后端".to_owned());
        self.status = Some(match result {
            Ok(()) => self
                .settings_state
                .translator
                .t_with("explorer.copy_relative", &[("text", &text)]),
            Err(error) => self
                .settings_state
                .translator
                .t_with("explorer.copy_path_failed", &[("error", &error)]),
        });
    }

    /// Shows the picked path in the file manager of the machine.
    pub(crate) fn reveal_the_picked_path_in_the_file_manager(&mut self) {
        let Some(path) = self.explorer_primary().map(Path::to_path_buf) else {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("explorer.select_item")
                    .to_owned(),
            );
            return;
        };
        self.status = Some(match reveal_in_the_file_manager(&path) {
            Ok(()) => self.settings_state.translator.t_with(
                "explorer.show_in_manager",
                &[("path", &path.display().to_string())],
            ),
            Err(error) => self.settings_state.translator.t_with(
                "explorer.open_manager_failed",
                &[("error", &error.to_string())],
            ),
        });
    }

    /// Puts the file that was deleted last back where it was.
    ///
    /// The file is not kept by the editor: it is kept by the trash of the
    /// machine, and this asks the trash for it. A machine that had no trash
    /// for the place of the file has kept nothing, and that is said.
    pub(crate) fn put_the_deleted_back(&mut self) {
        let Some(entry) = self.explorer_state.explorer_deleted.pop() else {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("explorer.no_deletion")
                    .to_owned(),
            );
            return;
        };
        // The trash is asked for the file whether or not the machine said it
        // had one: a machine whose trash cannot be read still keeps the file,
        // and a file that comes back is a file that comes back.
        match trash::put_back(&entry.path) {
            Ok(()) => {
                if let Some(tree) = self.explorer_state.tree.as_mut() {
                    let _ = tree.refresh();
                }
                self.explorer_pick(&entry.path);
                self.status = Some(self.settings_state.translator.t_with(
                    "explorer.restore",
                    &[("path", &entry.path.display().to_string())],
                ));
            }
            Err(error) => {
                let said = if entry.in_the_trash {
                    self.settings_state.translator.t_with(
                        "explorer.restore_failed",
                        &[
                            ("path", &entry.path.display().to_string()),
                            ("error", &error.to_string()),
                        ],
                    )
                } else {
                    format!("{} 删除时没有进回收站：{error}", entry.path.display())
                };
                self.status = Some(said);
                self.explorer_state.explorer_deleted.push(entry);
            }
        }
    }

    pub(crate) fn transfer_explorer_entry(
        &mut self,
        source: &Path,
        folder: &Path,
        moving: bool,
    ) -> bool {
        let result = (|| -> Result<PathBuf, String> {
            let translator = &self.settings_state.translator;
            let tree = self
                .explorer_state
                .tree
                .as_ref()
                .ok_or_else(|| translator.t("explorer.no_project").to_owned())?;
            let roots = tree.roots();
            let source_real = source.canonicalize().map_err(|error| error.to_string())?;
            let folder_real = folder.canonicalize().map_err(|error| error.to_string())?;
            if !roots
                .iter()
                .filter_map(|root| root.canonicalize().ok())
                .any(|root| source_real.starts_with(&root) && folder_real.starts_with(root))
            {
                return Err(translator.t("explorer.same_root_required").to_owned());
            }
            if roots.contains(&source) || folder_real.starts_with(&source_real) {
                return Err(translator.t("explorer.invalid_destination").to_owned());
            }
            let target = folder.join(
                source
                    .file_name()
                    .ok_or_else(|| translator.t("explorer.missing_source_name").to_owned())?,
            );
            if target.symlink_metadata().is_ok() {
                return Err(translator.t_with(
                    "explorer.target_exists",
                    &[("path", &target.display().to_string())],
                ));
            }
            if moving {
                let affected: Vec<_> = self
                    .panes
                    .iter()
                    .filter_map(|pane| {
                        let document = pane.document.as_ref()?;
                        let relative = document.path().strip_prefix(source).ok()?;
                        let path = if relative.as_os_str().is_empty() {
                            target.clone()
                        } else {
                            target.join(relative)
                        };
                        Some((pane.tab, path, pane.is_dirty()))
                    })
                    .collect();
                if affected.iter().any(|(_, _, dirty)| *dirty) {
                    return Err(translator.t("explorer.unsaved_move").to_owned());
                }
                files::rename(source, &target).map_err(|error| {
                    self.the_words_of_a_file_error("explorer.operation_failed", &error)
                })?;
                let relocated_pins: Vec<_> = self
                    .pinned_paths
                    .iter()
                    .filter_map(|path| {
                        let relative = path.strip_prefix(source).ok()?;
                        let relocated = if relative.as_os_str().is_empty() {
                            target.clone()
                        } else {
                            target.join(relative)
                        };
                        Some((path.clone(), relocated))
                    })
                    .collect();
                for (old, new) in relocated_pins {
                    self.pinned_paths.remove(&old);
                    self.pinned_paths.insert(new);
                }
                for (tab, path, _) in affected {
                    self.close_tab_by_id(tab);
                    self.open_file(&path);
                }
            } else {
                files::copy(source, &target).map_err(|error| {
                    self.the_words_of_a_file_error("explorer.operation_failed", &error)
                })?;
            }
            Ok(target)
        })();
        match result {
            Ok(target) => {
                if let Some(tree) = self.explorer_state.tree.as_mut() {
                    let _ = tree.refresh();
                }
                self.explorer_pick(&target);
                let key = if moving {
                    "explorer.moved"
                } else {
                    "explorer.copied"
                };
                self.status = Some(
                    self.settings_state
                        .translator
                        .t_with(key, &[("path", &target.display().to_string())]),
                );
                self.save_session();
                true
            }
            Err(error) => {
                // The closure says what happened in the words of the window, so
                // the words are the message: wrapping them again would put
                // "operation failed" in front of a sentence that already says
                // which operation failed.
                self.status = Some(error);
                false
            }
        }
    }

    /// What to say when the disk would not make or move what was asked for.
    ///
    /// The workspace says what went wrong; the window says it in the language
    /// the person reads. A name that is taken has a sentence of its own,
    /// because it is the one answer that can be tried again with another name.
    fn the_words_of_a_file_error(&self, fallback: &str, error: &files::FsError) -> String {
        let translator = &self.settings_state.translator;
        match error {
            files::FsError::AlreadyExists { path } => translator.t_with(
                "explorer.target_exists",
                &[("path", &path.display().to_string())],
            ),
            // The link is refused before anything is written, so the sentence
            // is the one the editor has always used for it.
            files::FsError::Link { .. } => "不复制符号链接".to_owned(),
            files::FsError::Io(_) => translator.t_with(fallback, &[("error", &error.to_string())]),
        }
    }

    pub(crate) fn finish_explorer_drag(&mut self, content: Rect) {
        let Some((source, start)) = self.explorer_state.explorer_drag.take() else {
            return;
        };
        let Some(point) = self.cursor else {
            return;
        };
        if (point.x - start.x).hypot(point.y - start.y) < 6.0 {
            self.explorer_state.explorer_drag_state.cancel();
            return;
        }
        if !content.contains(point)
            || self.layout_state.sidebar.section != Section::Builtin(Activity::Files)
        {
            self.explorer_state.explorer_drop_target = None;
            self.explorer_state.explorer_drag_state.cancel();
            return;
        }
        let destination = self
            .the_row_under_the_pointer(content)
            .and_then(|(path, is_folder)| {
                if is_folder {
                    Some(path)
                } else {
                    path.parent().map(Path::to_path_buf)
                }
            })
            .or_else(|| {
                self.explorer_state
                    .tree
                    .as_ref()
                    .and_then(|tree| tree.roots().first().map(|root| root.to_path_buf()))
            });
        if let Some(folder) = destination {
            // A file that is dragged with the copy key held is copied, not
            // moved: that is what VS Code does, and it is the way a file is
            // put in two places at once.
            let copying = if cfg!(target_os = "macos") {
                self.modifiers.alt_key()
            } else {
                self.modifiers.control_key()
            };
            let effect = if copying {
                mobius_ui::drag_drop::DropEffect::Copy
            } else {
                mobius_ui::drag_drop::DropEffect::Move
            };
            let source_container = source.parent().unwrap_or(&source).to_path_buf();
            if !self.explorer_state.explorer_drag_state.is_dragging() {
                self.explorer_state
                    .explorer_drag_state
                    .start(source.clone(), source_container);
            }
            self.explorer_state.explorer_drag_state.enter(
                mobius_ui::drag_drop::DropTarget {
                    id: folder.clone(),
                    container: folder.clone(),
                    allowed: vec![
                        mobius_ui::drag_drop::DropEffect::Move,
                        mobius_ui::drag_drop::DropEffect::Copy,
                    ],
                },
                effect,
                0,
            );
            if let Some(request) = self.explorer_state.explorer_drag_state.request_drop() {
                let moved = self.transfer_explorer_entry(
                    &request.payload,
                    &request.target.container,
                    request.effect == mobius_ui::drag_drop::DropEffect::Move,
                );
                self.explorer_state.explorer_drag_state.finish_drop(
                    request.token,
                    moved
                        .then_some(())
                        .ok_or_else(|| "explorer drop failed".to_owned()),
                );
            }
        } else {
            self.explorer_state.explorer_drag_state.cancel();
        }
        self.explorer_state.explorer_drop_target = None;
    }

    /// Remembers the row a file that is being dragged would land in.
    ///
    /// The row is drawn in the color of a place where a file may be put, so
    /// that the person sees where the file goes before letting go of it.
    ///
    /// A press that has not moved is a click, not a drag: nothing is being
    /// dragged yet, and there is no place where a file would land.
    pub(crate) fn remember_the_drop_target(&mut self, content: Rect) {
        let Some((_, start)) = self.explorer_state.explorer_drag.as_ref() else {
            self.explorer_state.explorer_drop_target = None;
            return;
        };
        let Some(point) = self.cursor else {
            self.explorer_state.explorer_drop_target = None;
            return;
        };
        if (point.x - start.x).hypot(point.y - start.y) < 6.0 {
            self.explorer_state.explorer_drop_target = None;
            return;
        }
        let source = self
            .explorer_state
            .explorer_drag
            .as_ref()
            .unwrap()
            .0
            .clone();
        if !self.explorer_state.explorer_drag_state.is_dragging() {
            let source_container = source.parent().unwrap_or(&source).to_path_buf();
            self.explorer_state
                .explorer_drag_state
                .start(source, source_container);
        }
        self.explorer_state.explorer_drop_target = self
            .the_row_under_the_pointer(content)
            .map(|(path, _)| path);
        if let Some(target) = self.explorer_state.explorer_drop_target.clone() {
            self.explorer_state.explorer_drag_state.enter(
                mobius_ui::drag_drop::DropTarget {
                    id: target.clone(),
                    container: target,
                    allowed: vec![
                        mobius_ui::drag_drop::DropEffect::Move,
                        mobius_ui::drag_drop::DropEffect::Copy,
                    ],
                },
                mobius_ui::drag_drop::DropEffect::Move,
                0,
            );
        } else {
            self.explorer_state.explorer_drag_state.leave();
        }
    }

    pub(crate) fn open_explorer_edit(&mut self, kind: &str) {
        let edit = match kind {
            "newFile" => self.explorer_target_directory().map(ExplorerEdit::NewFile),
            "newFolder" => self
                .explorer_target_directory()
                .map(ExplorerEdit::NewFolder),
            "rename" => self
                .explorer_primary()
                .map(Path::to_path_buf)
                .map(ExplorerEdit::Rename),
            "delete" => self
                .explorer_state
                .explorer_selection
                .first()
                .cloned()
                .map(ExplorerEdit::Delete),
            _ => None,
        };
        let Some(edit) = edit else {
            self.status = Some("请先在资源管理器中选择目标".to_owned());
            return;
        };
        // The name is typed where the entry will stand: the place is shown
        // before the box takes the keys, and the folder the entry goes into is
        // opened so that the row has somewhere to be. This is what VS Code
        // does with the name of a new file or folder.
        match &edit {
            ExplorerEdit::NewFile(directory) | ExplorerEdit::NewFolder(directory) => {
                self.show_the_row_of(directory);
            }
            ExplorerEdit::Rename(path) => {
                self.show_the_row_of(path);
            }
            ExplorerEdit::Delete(_) => {}
        }
        let translator = &self.settings_state.translator;
        let (prompt_key, status) = match &edit {
            ExplorerEdit::NewFile(_) => (
                "explorer.file_name",
                translator.t("explorer.new_file_hint").to_owned(),
            ),
            ExplorerEdit::NewFolder(_) => (
                "explorer.folder_name",
                translator.t("explorer.new_folder_hint").to_owned(),
            ),
            ExplorerEdit::Rename(_) => (
                "explorer.new_name",
                translator.t("explorer.rename_hint").to_owned(),
            ),
            ExplorerEdit::Delete(path) => (
                "explorer.delete_prompt",
                translator.t_with(
                    "explorer.confirm_delete",
                    &[("path", &path.display().to_string())],
                ),
            ),
        };
        let mut box_ = RenameBox::message(translator.t(prompt_key));
        if let ExplorerEdit::Rename(path) = &edit
            && let Some(name) = path.file_name().and_then(|name| name.to_str())
        {
            box_.set_text(name);
        }
        self.status = Some(status);
        self.explorer_state.explorer_edit = Some((edit, box_));
    }

    pub(crate) fn finish_explorer_edit(
        &mut self,
        edit: ExplorerEdit,
        text: &str,
    ) -> Result<Option<PathBuf>, String> {
        let trimmed = text.trim();
        // A deletion takes every path that is picked: VS Code deletes the
        // whole selection, and the question is asked once.
        let deleting: Vec<PathBuf> = match &edit {
            ExplorerEdit::Delete(path) => {
                if self.explorer_state.explorer_selection.contains(path)
                    && self.explorer_state.explorer_selection.len() > 1
                {
                    self.explorer_state.explorer_selection.clone()
                } else {
                    vec![path.clone()]
                }
            }
            _ => Vec::new(),
        };
        let affected = match &edit {
            ExplorerEdit::Rename(path) => Some(path.clone()),
            _ => None,
        };
        for path in deleting.iter().chain(affected.iter()) {
            if self
                .explorer_state
                .tree
                .as_ref()
                .is_some_and(|tree| tree.roots().contains(&path.as_path()))
            {
                return Err("不能对项目根目录执行此操作".to_owned());
            }
            if self.panes.iter().any(|pane| {
                pane.document.as_ref().is_some_and(|document| {
                    (document.path() == path || document.path().starts_with(path))
                        && pane.is_dirty()
                })
            }) {
                return Err("目标中有未保存的文件，请先保存再操作".to_owned());
            }
        }
        let reopen = match &edit {
            ExplorerEdit::Rename(path) if path.is_file() => self.panes.iter().any(|pane| {
                pane.document
                    .as_ref()
                    .is_some_and(|document| document.path() == path)
            }),
            _ => false,
        };
        let new_file = matches!(edit, ExplorerEdit::NewFile(_));
        let changed = match edit {
            ExplorerEdit::NewFile(parent) => {
                validate_explorer_name(trimmed)?;
                let path = parent.join(trimmed);
                files::create_file(&path).map_err(|error| {
                    self.the_words_of_a_file_error("explorer.create_file_failed", &error)
                })?;
                Some(path)
            }
            ExplorerEdit::NewFolder(parent) => {
                validate_explorer_name(trimmed)?;
                let path = parent.join(trimmed);
                files::create_dir(&path).map_err(|error| {
                    self.the_words_of_a_file_error("explorer.create_folder_failed", &error)
                })?;
                Some(path)
            }
            ExplorerEdit::Rename(path) => {
                validate_explorer_name(trimmed)?;
                let target = path.parent().ok_or("找不到目标所在文件夹")?.join(trimmed);
                files::rename(&path, &target).map_err(|error| {
                    self.the_words_of_a_file_error("explorer.rename_failed", &error)
                })?;
                Some(target)
            }
            ExplorerEdit::Delete(_) => {
                // Every file goes into the trash of the machine: a file that is
                // deleted by a mistake can be put back. The editor remembers
                // what it deleted, so that Ctrl+Z can put it back.
                let mut said = Vec::new();
                let mut failed = Vec::new();
                for path in &deleting {
                    match trash::into_the_trash(path) {
                        Ok(trash::Outcome::IntoTheTrash) => {
                            self.explorer_state.explorer_deleted.push(DeletedEntry {
                                path: path.clone(),
                                in_the_trash: true,
                            });
                            said.push(self.settings_state.translator.t_with(
                                "explorer.trashed",
                                &[("path", &path.display().to_string())],
                            ));
                        }
                        Ok(trash::Outcome::Gone) => {
                            self.explorer_state.explorer_deleted.push(DeletedEntry {
                                path: path.clone(),
                                in_the_trash: false,
                            });
                            said.push(self.settings_state.translator.t_with(
                                "explorer.permanently_deleted",
                                &[("path", &path.display().to_string())],
                            ));
                        }
                        Err(error) => failed.push(self.settings_state.translator.t_with(
                            "explorer.delete_failed",
                            &[
                                ("path", &path.display().to_string()),
                                ("error", &error.to_string()),
                            ],
                        )),
                    }
                }
                let all_deleted = failed.is_empty();
                said.extend(failed);
                let text = said.join("\n");
                self.status = Some(text.clone());
                // The file that went into the trash can come back: the message
                // says so, and the button on it is the way back.
                if !text.is_empty() {
                    if all_deleted {
                        self.toasts.say_with_buttons(
                            &text,
                            toast::Severity::Info,
                            vec![toast::ToastButton::new(
                                self.settings_state.translator.t("command.editor.undo"),
                                "explorer.undoDelete",
                            )],
                        );
                    } else {
                        self.announce(&text, toast::Severity::Warning);
                    }
                }
                None
            }
        };
        for path in deleting.iter().chain(affected.iter()) {
            let mut indices: Vec<usize> = self
                .panes
                .iter()
                .enumerate()
                .filter_map(|(index, pane)| {
                    pane.document.as_ref().and_then(|document| {
                        (document.path() == path || document.path().starts_with(path))
                            .then_some(index)
                    })
                })
                .collect();
            indices.sort_unstable_by(|a, b| b.cmp(a));
            for index in indices {
                self.close_tab(index);
            }
        }
        if reopen && let Some(path) = changed.as_ref() {
            self.open_file(path);
        }
        if let Some(tree) = self.explorer_state.tree.as_mut() {
            let _ = tree.refresh();
        }
        // A file that was just made is the file the person wants to write in:
        // VS Code opens it, and so does the editor.
        if new_file && let Some(path) = changed.as_ref() {
            self.open_file(path);
        }
        self.explorer_state.explorer_selection = changed.clone().into_iter().collect();
        self.explorer_state.explorer_anchor = changed.clone();
        Ok(changed)
    }

    pub(crate) fn handle_explorer_edit_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some((edit, mut box_)) = self.explorer_state.explorer_edit.take() else {
            return false;
        };
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some(
                    self.settings_state
                        .translator
                        .t("explorer.canceled")
                        .to_owned(),
                )
            }
            Key::Named(NamedKey::Enter) => {
                match self.finish_explorer_edit(edit.clone(), box_.text()) {
                    Ok(path) => {
                        if let Some(path) = path {
                            self.status = Some(self.settings_state.translator.t_with(
                                "explorer.created_or_renamed",
                                &[("path", &path.display().to_string())],
                            ));
                        }
                    }
                    Err(error) => {
                        self.status = Some(error);
                        self.explorer_state.explorer_edit = Some((edit, box_));
                    }
                }
            }
            _ => {
                box_.handle_key(key, text, self.modifiers.control_key());
                self.explorer_state.explorer_edit = Some((edit, box_));
            }
        }
        true
    }

    /// The folders the search looks in.
    ///
    /// A workspace that is open names the folders of the project, and the
    /// search looks in every one of them. A project without a workspace has
    /// one folder: the one the open file belongs to.
    pub(crate) fn the_roots_to_search(&self) -> Vec<PathBuf> {
        if let Some(workspace) = self.session_state.open_workspace.as_ref() {
            let roots: Vec<PathBuf> = workspace
                .roots
                .iter()
                .map(|root| root.path.clone())
                .collect();
            if !roots.is_empty() {
                return roots;
            }
        }
        if self.explorer_state.folder_opened_explicitly
            && let Some(tree) = &self.explorer_state.tree
        {
            return tree.roots().into_iter().map(Path::to_path_buf).collect();
        }
        let Some(path) = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            return self
                .explorer_state
                .tree
                .as_ref()
                .map_or_else(Vec::new, |tree| {
                    tree.roots().into_iter().map(Path::to_path_buf).collect()
                });
        };
        vec![lsp::workspace_root(&path)]
    }
}

/// What the state line says about what the tree found.
///
/// One change is said by its name; several are counted, because a line that
/// lists thirty files is a line nobody reads.
fn the_words_of(changes: &[mobius_workspace::dirwatch::TreeChange]) -> String {
    use mobius_workspace::dirwatch::TreeChange;
    let mut appeared = Vec::new();
    let mut vanished = Vec::new();
    for change in changes {
        match change {
            TreeChange::Appeared(path) => appeared.push(path),
            TreeChange::Vanished(path) => vanished.push(path),
            TreeChange::Modified(_) => {}
        }
    }
    let name_of = |path: &std::path::Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string())
    };
    match (appeared.len(), vanished.len()) {
        (1, 0) => format!("文件树：{} 出现了", name_of(appeared[0])),
        (0, 1) => format!("文件树：{} 不在了", name_of(vanished[0])),
        (0, 0) => "文件树变了".to_owned(),
        (many, 0) => format!("文件树：多了 {many} 个"),
        (0, many) => format!("文件树：少了 {many} 个"),
        (appeared, vanished) => {
            format!("文件树：多了 {appeared} 个，少了 {vanished} 个")
        }
    }
}
