// The layout behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// Where the shape of the window is remembered.
    ///
    /// The entry point of the editor sets this; a test leaves it alone, and
    /// then nothing is read and nothing is written.
    pub fn set_session_path(&mut self, path: PathBuf) {
        if let Ok(data) = std::fs::read(path.with_file_name("workbench-layout.json"))
            && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&data)
        {
            self.layout_state.zen_mode = value["zen"].as_bool().unwrap_or(false);
            self.layout_state.centered_layout = value["centered"].as_bool().unwrap_or(false);
            self.layout_state.fullscreen = value["fullscreen"].as_bool().unwrap_or(false);
            self.layout_state.sidebar_width = value["sidebarWidth"]
                .as_f64()
                .unwrap_or(layout::SIDEBAR_WIDTH as f64)
                .clamp(96.0, 2000.0) as f32;
            self.layout_state.agent_width = value["agentWidth"].as_f64().map(|width| width.clamp(140.0, 2000.0) as f32);
            self.layout_state.split_ratios = value["splits"].as_array().into_iter().flatten().take(32)
                .map(|ratio| ratio.as_f64().map(|ratio| ratio.clamp(0.15, 0.85) as f32)).collect();
            self.pinned_paths = serde_json::from_value(value["pinned"].clone()).unwrap_or_default();
            if value["sidebarOpen"].as_bool() == Some(false) {
                self.layout_state.sidebar.hide();
            }
            self.agent_state.agent_panel_open = value["agentOpen"].as_bool().unwrap_or(false);
            for tab in self.tabs_state.tabs.tabs() {
                if tab.path.as_ref().is_some_and(|path| self.pinned_paths.contains(path)) {
                    self.tabs_state.pinned_tabs.insert(tab.id);
                }
            }
        }
        if let Ok(data) = std::fs::read(path.with_file_name("bottom-panel.json"))
            && let Some(preferences) = bottom_panel::Preferences::parse(&data)
        {
            self.layout_state.bottom_tab = Some(preferences.tab);
            self.layout_state.bottom_hidden = preferences.hidden;
            self.layout_state.bottom_height = preferences.height;
        }
        let recent = path.with_file_name("recent-projects.json");
        if let Ok(data) = std::fs::read(recent)
            && let Ok(paths) = serde_json::from_slice::<Vec<PathBuf>>(&data)
        {
            self.session_state.recent_projects = paths.into_iter().take(8).collect();
        }
        // The commands and the files that were used lately are read as well:
        // the panel of the commands and the quick open put them first.
        let (list, errors) = recent::read(&path.with_file_name(recent::FILE_NAME));
        for error in errors {
            self.note(&error);
        }
        self.session_state.recent = list;
        // The messages of the commits that were made are read as well: the
        // box that asks for one can offer them again.
        let (messages, errors) =
            commit_messages::read(&path.with_file_name(commit_messages::FILE_NAME));
        for error in errors {
            self.note(&error);
        }
        self.session_state.commit_messages = messages;
        self.session_state.session_path = Some(path);
    }

    /// Works out the pieces of the path of a file.
    ///
    /// The path is the one on the disk, shortened with the root of the
    /// project the file belongs to. The tree of files cannot say it: the tree
    /// is rooted at the folder of the file, so it does not know where that
    /// folder is in the project.
    ///
    /// The pieces belong to the file and not to the window: two columns show
    /// two files, and each of them has its own path above the text.
    pub(crate) fn refresh_crumbs_of(&mut self, index: usize) {
        let path = self
            .panes
            .get(index)
            .and_then(|pane| pane.document.as_ref())
            .map(|document| document.path().to_path_buf());
        let Some(path) = path else {
            if let Some(pane) = self.panes.get_mut(index) {
                pane.crumbs.clear();
            }
            return;
        };
        let root = lsp::workspace_root(&path);
        let crumbs = breadcrumbs::of(&path, Some(root.as_path()));
        if let Some(pane) = self.panes.get_mut(index) {
            pane.crumbs = crumbs;
        }
    }

    /// Shows the section of the activity that was clicked.
    ///
    /// Clicking the activity that is on screen hides the side bar, the way
    /// VS Code does it.
    ///
    /// A view of an extension is **asked for its extension**: a view that has
    /// nothing in it is a view whose extension was never loaded.
    pub(crate) fn press_activity_bar(&mut self, point: Point, layout: &WindowLayout) {
        let views = self.the_view_sections();
        let bar = activity_bar::ActivityBar::layout(
            layout.activity_bar,
            self.layout_state.sidebar.selected(),
            &self.badges(),
            &views,
        );
        let Some(section) = bar.hit(point) else {
            return;
        };
        if section == Section::Builtin(Activity::Agent) {
            self.focus_agent_input();
            return;
        }
        self.layout_state.sidebar.pick(section.clone());
        self.save_session();
        if self.layout_state.sidebar.selected() != Some(&Section::Builtin(Activity::Search)) {
            self.search_state.search = None;
        }
        if section == Section::Builtin(Activity::Search) && self.layout_state.sidebar.is_open() {
            self.open_search_panel(false);
        }
        if section == Section::Builtin(Activity::SourceControl) && self.layout_state.sidebar.is_open() {
            self.refresh_source_control_sidebar();
        }
        if let Section::View { id, .. } = section {
            self.load_the_extension_of_the_view(&id);
        }
    }

    pub(crate) fn drag_minimap(&mut self, y: f32, layout: &WindowLayout) {
        let Some(drag) = self.layout_state.minimap_drag else {
            return;
        };
        let Some(strip) = layout.columns.get(drag.column).and_then(|place| place.minimap) else {
            self.layout_state.minimap_drag = None;
            return;
        };
        if self.groups.front_of(drag.column) != Some(drag.tab) {
            self.layout_state.minimap_drag = None;
            return;
        }
        let pane = &mut self.panes[drag.tab];
        let map = pane.view.minimap(pane.editor.buffer());
        let delta = ((y - drag.start_y) / map.geometry(strip).line_height).round() as isize;
        let last = map.len().saturating_sub(1);
        pane.view.view.first_line = drag.first_line.saturating_add_signed(delta).min(last);
    }

    /// The size of the window, in logical pixels.
    pub(crate) fn window_size(&self, scale_factor: f64) -> Size {
        match self.renderer.as_ref() {
            Some(renderer) => renderer.logical_size(scale_factor),
            None => Size::new(0.0, 0.0),
        }
    }

    /// How many lines of the body fit on screen.
    pub(crate) fn visible_lines(&self, scale_factor: f64) -> usize {
        let layout = self.window_layout(self.window_size(scale_factor));
        // The lines that fit on screen are the ones of the column that has
        // the keyboard.
        let Some(column) = layout.column(self.groups.active()) else {
            return 1;
        };
        ((column.body.size.height / self.settings_state.zoom.line_height()).floor() as usize).max(1)
    }

    /// Handles the mouse moving while a drag is in progress.
    pub(crate) fn drag_body(&mut self, scale_factor: f64) {
        if self.layout_state.minimap_drag.is_some() && let Some(cursor) = self.cursor {
            let layout = self.window_layout(self.window_size(scale_factor));
            self.drag_minimap(cursor.y, &layout);
            return;
        }
        if let Some(edge) = self.layout_state.resizing_panel && let Some(cursor) = self.cursor {
            let size = self.window_size(scale_factor);
            match edge {
                PanelEdge::Split(index, axis) => {
                    if let Some((area, _)) = self.window_layout(size).split_bounds.get(index) {
                        let ratio = match axis {
                            Axis::Side => (cursor.x - area.origin.x) / area.size.width.max(1.0),
                            Axis::Stacked => (cursor.y - area.origin.y) / area.size.height.max(1.0),
                        };
                        self.layout_state.split_ratios.resize(self.layout_state.split_ratios.len().max(index + 1), None);
                        self.layout_state.split_ratios[index] = Some(ratio.clamp(0.15, 0.85));
                    }
                }
                PanelEdge::Agent => self.layout_state.agent_width = Some((size.width - cursor.x).max(140.0)),
                PanelEdge::Sidebar => self.layout_state.sidebar_width = (cursor.x - layout::ACTIVITY_BAR_WIDTH).max(96.0),
                PanelEdge::Bottom => {
                    self.layout_state.bottom_height = Some((size.height - layout::STATUS_BAR_HEIGHT - cursor.y).max(100.0));
                }
            }
            self.rebuild_layout(scale_factor);
            return;
        }
        if !self.panes[front_tab(&self.groups)].view.is_dragging() {
            return;
        }
        let Some(cursor) = self.cursor else {
            return;
        };
        let body = self
            .window_layout(self.window_size(scale_factor))
            .columns
            .get(self.groups.active())
            .map(|column| column.body)
            .unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
        let pane = &mut self.panes[front_tab(&self.groups)];
        pane.view.drag(
            &mut pane.editor,
            cursor.x - body.origin.x,
            cursor.y - body.origin.y,
        );
    }

    /// Handles the keys of the activity bar.
    ///
    /// The keyboard is on one thing at a time. When the person says so, the
    /// activity bar has it: the up and the down key walk through the
    /// sections, `Enter` picks one, and `Esc` gives the keyboard back to the
    /// document.
    ///
    /// The keys with a modifier belong to the editor: the shortcuts are the
    /// same wherever the keyboard is, and the activity bar gives the keyboard
    /// up when one of them is pressed.
    pub(crate) fn handle_activity_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        if !self.layout_state.activity_focus {
            return false;
        }
        if self.modifiers.control_key() || self.modifiers.alt_key() {
            self.layout_state.activity_focus = false;
            return false;
        }
        match key {
            Key::Named(NamedKey::Escape) => {
                self.layout_state.activity_focus = false;
                self.status = Some("键盘还给正文了".to_owned());
                true
            }
            Key::Named(NamedKey::ArrowUp) => {
                let sections = self.the_sections();
                let section = self.layout_state.sidebar.previous(&sections);
                self.layout_state.sidebar.show(section.clone());
                self.status = Some(format!("分区：{}", section.label()));
                true
            }
            Key::Named(NamedKey::ArrowDown) => {
                let sections = self.the_sections();
                let section = self.layout_state.sidebar.next(&sections);
                self.layout_state.sidebar.show(section.clone());
                self.status = Some(format!("分区：{}", section.label()));
                true
            }
            Key::Named(NamedKey::Enter) => {
                let section = self.layout_state.sidebar.section.clone();
                if section == Section::Builtin(Activity::Agent) {
                    self.layout_state.activity_focus = false;
                    self.focus_agent_input();
                    return true;
                }
                self.layout_state.sidebar.pick(section.clone());
                if let Section::View { id, .. } = &section {
                    self.load_the_extension_of_the_view(id);
                }
                self.status = Some(if self.layout_state.sidebar.is_open() {
                    format!("分区：{}", section.label())
                } else {
                    "侧边栏收起来了".to_owned()
                });
                true
            }
            _ => {
                // The activity bar has the keyboard: what is typed does not
                // go into the document.
                true
            }
        }
    }

    /// Gives the keyboard to the activity bar.
    pub(crate) fn focus_the_activity_bar(&mut self) {
        self.layout_state.activity_focus = true;
        self.layout_state.sidebar.show(Section::Builtin(Activity::Files));
        self.status = Some("活动栏：↑↓ 换分区，Enter 选中，Esc 回到正文".to_owned());
    }

    pub(crate) fn save_bottom_panel(&mut self) {
        let (Some(session), Some(tab)) = (&self.session_state.session_path, self.layout_state.bottom_tab) else { return; };
        let preferences = bottom_panel::Preferences { tab, hidden: self.layout_state.bottom_hidden, height: self.layout_state.bottom_height };
        if let Some(parent) = session.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
                .and_then(|()| std::fs::write(session.with_file_name("bottom-panel.json"), preferences.to_json()))
        {
            self.note(&format!("无法保存底部面板布局：{error}"));
        }
    }

    pub(crate) fn select_bottom_tab(&mut self, tab: BottomTab) {
        self.layout_state.bottom_tab = Some(tab);
        self.layout_state.bottom_hidden = false;
        self.agent_state.agent_input_focused = false;
        self.layout_state.activity_focus = false;
        self.tasks_state.terminal_has_focus = tab == BottomTab::Terminal && !self.tasks_state.terminals.is_empty();
        self.layout_state.console_has_focus = tab == BottomTab::DebugConsole && self.debug_state.console.is_some();
        self.save_bottom_panel();
    }

    pub(crate) fn hide_bottom_panel(&mut self) {
        self.layout_state.bottom_tab = self.visible_bottom_tab().or(self.layout_state.bottom_tab);
        self.layout_state.bottom_hidden = true;
        self.layout_state.console_has_focus = false;
        self.tasks_state.terminal_has_focus = false;
        self.save_bottom_panel();
    }

    pub(crate) fn toggle_bottom_panel(&mut self) {
        if self.visible_bottom_tab().is_some() {
            self.hide_bottom_panel();
        } else {
            self.select_bottom_tab(self.layout_state.bottom_tab.unwrap_or(BottomTab::Problems));
        }
    }

    /// Where the parts of the window are.
    ///
    /// The drawing and the clicking both go through here: a tab that is
    /// drawn in one place and clicked in another is a tab that cannot be
    /// clicked.
    pub(crate) fn window_layout(&self, size: Size) -> WindowLayout {
        let natural_height = if self.layout_state.zen_mode { 0.0 } else { self.bottom_panel_height() };
        let bottom = if natural_height > 0.0 {
            self.layout_state.bottom_height.unwrap_or(natural_height).min((size.height - layout::STATUS_BAR_HEIGHT - 80.0).max(0.0))
        } else {
            0.0
        };
        let mut layout = WindowLayout::custom(
            size,
            bottom,
            self.layout_state.sidebar.is_open() && !self.layout_state.zen_mode,
            self.groups.shape(),
            self.agent_state.agent_panel_open && !self.layout_state.zen_mode,
            self.layout_state.sidebar_width,
            self.layout_state.agent_width,
            &self.layout_state.split_ratios,
            self.layout_state.zen_mode,
            self.layout_state.centered_layout,
        );
        for (index, column) in layout.columns.iter_mut().enumerate() {
            let pane = self.groups.front_of(index).and_then(|tab| self.panes.get(tab));
            if pane.is_none_or(|pane| pane.editor.buffer().is_empty()) {
                column.hide_gutter();
            }
        }
        self.write_the_layout_out(&layout);
        layout
    }

    /// The title of the section of the side bar that is on screen.
    ///
    /// The section of the files is the resource manager, unless a workspace is
    /// open: then the title is the name of the workspace, so that the person
    /// sees which project the files belong to.
    pub(crate) fn sidebar_title(&self) -> String {
        match (self.session_state.open_workspace.as_ref(), &self.layout_state.sidebar.section) {
            (Some(workspace), Section::Builtin(Activity::Files)) => workspace.name.clone(),
            (_, Section::Builtin(Activity::Files)) => self.settings_state.translator.t("panel.activity.files").to_owned(),
            _ => self.layout_state.sidebar.section.label().to_owned(),
        }
    }

    pub(crate) fn bottom_problem_rows(&self, panel: Rect) -> Vec<SideBarRow> {
        let rows = self.diagnostic_rows();
        let visible = (panel.size.height / sidebar::ROW_HEIGHT).floor() as usize;
        let offset = self.layout_state.problem_scroll.min(rows.len().saturating_sub(visible.max(1)));
        sidebar::list_rows(panel, rows.into_iter().skip(offset).collect())
    }

    /// The keys of the filter of the problems panel.
    ///
    /// The filter takes the keyboard only while it is being written in: a
    /// filter that took the keys of the editor would make the editor
    /// unusable.
    pub(crate) fn handle_problem_filter_key<T: AsRef<str>>(&mut self, key: &Key<T>, text: Option<&str>) -> bool {
        if !self.layout_state.problem_filter.focused() {
            return false;
        }
        match key {
            Key::Named(NamedKey::Escape) => {
                self.layout_state.problem_filter.set_focused(false);
                self.status = Some("键盘已返回编辑器".to_owned());
            }
            Key::Named(NamedKey::Enter) => {
                self.layout_state.problem_filter.set_focused(false);
                self.status = Some("筛选已定，键盘已返回编辑器".to_owned());
            }
            Key::Named(NamedKey::Backspace) => self.layout_state.problem_filter.forget_the_last(),
            // The control key with the delete key throws the filter away: it
            // is the way to say "show me everything again".
            Key::Named(NamedKey::Delete) if self.modifiers.control_key() => {
                self.layout_state.problem_filter.clear()
            }
            _ if !self.modifiers.control_key()
                && let Some(text) = text
                && !text.chars().any(char::is_control) => {
                    for character in text.chars() {
                        self.layout_state.problem_filter.look_for(character);
                    }
                }
            _ => {}
        }
        // The list of problems is another one now.
        self.layout_state.problem_scroll = 0;
        true
    }

    /// Puts the state of one window in the place of the state of another.
    ///
    /// The application and the state of a window have the same fields: the
    /// state of the window in front is the state of the application, and the
    /// state of a window that is not in front is put aside in its own place.
    pub(crate) fn swap_the_window_state(&mut self, other: &mut WindowState) {
        std::mem::swap(&mut self.panes, &mut other.panes);
        std::mem::swap(&mut self.groups, &mut other.groups);
        std::mem::swap(&mut self.tabs_state.tabs, &mut other.tabs);
        std::mem::swap(&mut self.layout_state.split_ratios, &mut other.split_ratios);
        std::mem::swap(&mut self.layout_state.sidebar_width, &mut other.sidebar_width);
        std::mem::swap(&mut self.layout_state.agent_width, &mut other.agent_width);
        std::mem::swap(&mut self.layout_state.zen_mode, &mut other.zen_mode);
        std::mem::swap(&mut self.layout_state.centered_layout, &mut other.centered_layout);
        std::mem::swap(&mut self.layout_state.bottom_height, &mut other.bottom_height);
        std::mem::swap(&mut self.layout_state.bottom_tab, &mut other.bottom_tab);
        std::mem::swap(&mut self.layout_state.bottom_hidden, &mut other.bottom_hidden);
        std::mem::swap(&mut self.find, &mut other.find);
    }

    /// The row under the pointer, in the tree of the Explorer.
    ///
    /// It says which row it is and whether that row is a folder: a file that
    /// is dropped on a folder goes into it, and a file that is dropped on
    /// another file goes into the folder of that file.
    pub(crate) fn the_row_under_the_pointer(&self, content: Rect) -> Option<(PathBuf, bool)> {
        let point = self.cursor?;
        if !content.contains(point) || self.layout_state.sidebar.section != Section::Builtin(Activity::Files) {
            return None;
        }
        let rows = self.sidebar_rows(content);
        match sidebar::hit(&rows, point).map(|row| &row.action) {
            Some(SideBarAction::ToggleDirectory(folder)) => Some((folder.clone(), true)),
            Some(SideBarAction::OpenFile(file)) => Some((file.clone(), false)),
            _ => None,
        }
    }

    pub(crate) fn console_receives_input(&self) -> bool {
        self.visible_bottom_tab() == Some(BottomTab::DebugConsole)
            && (self.layout_state.console_has_focus || (self.layout_state.bottom_tab.is_none() && self.debug_state.console.is_some()))
    }

    /// Runs a command that is allowed to run.
    ///
    /// The condition of the command is not asked again here: a button of a
    /// message is an offer that the person took, and a command that is
    /// offered is run. The command itself still says so when it cannot do
    /// what it promises.
    pub(crate) fn run_the_command(&mut self, id: &str) -> bool {
        // The command that ran is written down when the person allows it.
        self.settings_state.telemetry.record(
            telemetry::Event::new("command.run", telemetry::Kind::Usage).with("command", id),
        );
        // The command is one of the commands that were used lately: the panel
        // puts it first the next time it is opened with nothing written.
        self.remember_the_command(id);
        match id {
            "workbench.commandPalette" => {
                // The command of the panel opens the panel again.
                self.open_palette();
            }
            "workbench.quickOpen" => self.open_quick_open(),
            "workbench.newWindow" => {
                // The window is made by the event loop: the command only
                // asks for one.
                self.new_window_is_wanted = true;
                self.status = Some("正在打开一个新窗口".to_owned());
            }
            "workbench.developerPanel" => self.open_developer_panel(),
            "view.activityBar" => self.focus_the_activity_bar(),
            "view.toggleSidebar" => {
                if self.layout_state.sidebar.is_open() {
                    self.layout_state.sidebar.hide();
                    self.status = Some("侧边栏收起来了".to_owned());
                } else {
                    self.layout_state.sidebar.show(self.layout_state.sidebar.section.clone());
                    self.status = Some("侧边栏打开了".to_owned());
                }
                self.save_session();
            }
            "workbench.settings" => self.open_settings(),
            "workbench.keybindings" => self.open_shortcuts(),
            "workbench.openSettingsJson" => self.open_the_settings_json_of_the_user(),
            "workbench.openWorkspaceSettingsJson" => self.open_the_settings_json_of_the_workspace(),
            "workbench.openFolderSettingsJson" => self.open_the_settings_json_of_the_folder(),
            "explorer.toggleFilter" => self.toggle_the_filter_of_the_tree(),
            "view.zoomIn" => {
                // The size of the user is the one that is changed: the size
                // that is on the screen may be the size of the workspace.
                self.set_zoom(self.settings_state.user_zoom.bigger());
                self.say_the_size();
            }
            "view.zoomOut" => {
                self.set_zoom(self.settings_state.user_zoom.smaller());
                self.say_the_size();
            }
            "view.zoomReset" => {
                self.set_zoom(self.settings_state.user_zoom.reset());
                self.say_the_size();
            }
            "view.splitRight" => self.split_right(),
            "view.splitDown" => self.split_down(),
            "workbench.moveTabLeft" => self.move_the_tab_to_the_next_column(false),
            "workbench.moveTabRight" => self.move_the_tab_to_the_next_column(true),
            "workbench.save" => {
                if let Some(tab) = self.tabs_state.tabs.active().map(|tab| tab.id) {
                    self.save_tab(tab);
                    self.sync_dirty_flags();
                }
            }
            "workbench.saveAs" => {
                if let Some(tab) = self.tabs_state.tabs.active().map(|tab| tab.id) {
                    self.open_the_save_as_box(tab);
                }
            }
            "workbench.closeTab" => self.request_close(front_tab(&self.groups)),
            "workspace.save" => self.save_the_workspace(),
            "workspace.openFolder" => self.open_the_folder_box(),
            "workbench.reopenClosedTab" => self.reopen_closed_tab(),
            "workbench.saveAll" => self.save_all_tabs(),
            "workbench.closeSaved" => self.close_tabs_in_bulk(true),
            "workbench.closeAll" => self.close_tabs_in_bulk(false),
            "workspace.addFolder" => self.open_the_add_folder_box(),
            "workspace.removeFolder" => self.open_the_remove_root_box(),
            "workspace.gotoSymbol" => self.open_symbol_panel(),
            "explorer.refresh" => self.refresh_explorer(),
            "explorer.collapseAll" => self.collapse_explorer(),
            "explorer.newFile" => self.open_explorer_edit("newFile"),
            "explorer.newFolder" => self.open_explorer_edit("newFolder"),
            "explorer.copy" => self.remember_explorer_clipboard(false),
            "explorer.cut" => self.remember_explorer_clipboard(true),
            "explorer.paste" => self.paste_explorer_clipboard(),
            "explorer.reveal" => self.reveal_current_file(),
            "explorer.copyPath" => self.copy_explorer_path(),
            "explorer.copyRelativePath" => self.copy_the_relative_path(),
            "explorer.revealInOs" => self.reveal_the_picked_path_in_the_file_manager(),
            "explorer.openInTerminal" => self.open_the_terminal_at_the_picked_path(),
            "explorer.undoDelete" => self.put_the_deleted_back(),
            "explorer.rename" => self.open_explorer_edit("rename"),
            "explorer.delete" => self.open_explorer_edit("delete"),
            "editor.format" => self.request_format(),
            "editor.copy" => self.copy_the_selection(),
            "editor.cut" => self.cut_the_selection(),
            "editor.paste" => self.paste_the_clipboard(),
            "editor.undo" => {
                // Undo is a command like any other: the menu of Edit, the
                // panel of the commands and the key all come to here.
                if let Err(error) = self.undo_the_last_change() {
                    self.status = Some(format!("撤销失败：{error}"));
                } else {
                    self.sync_dirty_flags();
                }
            }
            "editor.redo" => {
                if let Err(error) = self.redo_the_last_change() {
                    self.status = Some(format!("重做失败：{error}"));
                } else {
                    self.sync_dirty_flags();
                }
            }
            "editor.cursorUndo" => self.undo_the_cursor(),
            "editor.indent" => self.indent_the_lines(),
            "editor.outdent" => self.outdent_the_lines(),
            "editor.toggleComment" => self.toggle_the_comment(),
            "editor.toggleBlockComment" => self.toggle_the_block_comment(),
            "editor.moveLineUp" => self.move_the_lines(true),
            "editor.moveLineDown" => self.move_the_lines(false),
            "editor.copyLineUp" => self.copy_the_lines(true),
            "editor.copyLineDown" => self.copy_the_lines(false),
            "editor.joinLines" => self.join_the_lines(),
            "editor.sortLines" => self.sort_the_lines(),
            "editor.deleteLines" => self.delete_the_lines(),
            "editor.insertCursorAbove" => self.add_a_cursor_vertically(-1),
            "editor.insertCursorBelow" => self.add_a_cursor_vertically(1),
            "editor.expandSelection" => self.grow_the_selection(),
            "editor.shrinkSelection" => self.shrink_the_selection(),
            "editor.documentPreview" => {
                if self.language_state.document_preview.take().is_some() {
                    return true;
                }
                let pane = &self.panes[front_tab(&self.groups)];
                let path = pane.document.as_ref().map(|document| document.path());
                self.language_state.document_preview = path.and_then(|path| {
                    document_preview::Preview::open(path, || pane.editor.text())
                });
                if self.language_state.document_preview.is_none() {
                    self.note("文档预览支持 JSON、YAML 和 Markdown");
                }
            }
            "window.exportPicture" => self.ask_for_the_picture_of_the_window(),
            "editor.explainSelection" => self.ask_about_the_selection(),
            "git.reviewChanges" => self.ask_about_the_changes(),
            "git.generateCommitMessage" => self.ask_for_the_commit_message(),
            "debug.explainStop" => self.ask_about_the_debug_stop(),
            "terminal.suggestFix" => self.ask_about_the_terminal(),
            "editor.rename" => self.open_rename_box(),
            "editor.codeAction" => self.request_code_action(),
            "editor.gotoDefinition" => self.request_navigation(NavigationRequest::Definition),
            "editor.gotoTypeDefinition" => self.request_navigation(NavigationRequest::TypeDefinition),
            "editor.gotoImplementation" => self.request_navigation(NavigationRequest::Implementation),
            "editor.findReferences" => self.request_navigation(NavigationRequest::References),
            "editor.showOutline" => self.request_the_outline(),
            "editor.showHover" => self.request_hover(),
            "editor.signatureHelp" => self.request_signature_help(),
            "navigation.back" => self.navigate_back(),
            "navigation.forward" => self.navigate_forward(),
            "editor.find" => self.open_find(false),
            "editor.columnSelectDown" => {
                self.column_select(multicursor::Direction::Down);
            }
            "editor.columnSelectUp" => {
                self.column_select(multicursor::Direction::Up);
            }
            "editor.columnSelectRight" => {
                self.column_select(multicursor::Direction::Right);
            }
            "editor.columnSelectLeft" => {
                self.column_select(multicursor::Direction::Left);
            }
            "editor.addWordCursor" => {
                self.add_the_next_word();
            }
            "editor.foldAll" => self.fold_every_region(),
            "editor.unfoldAll" => self.open_every_region(),
            "editor.toggleFold" => self.toggle_the_region_at_the_caret(),
            "search.findInFiles" => self.open_search_panel(false),
            "search.replaceInFiles" => self.open_search_panel(true),
            "terminal.toggle" => self.open_terminal(),
            "terminal.close" => self.close_terminal(),
            "terminal.new" => self.new_terminal(),
            "terminal.selectProfile" => self.open_the_profile_picker(),
            "view.toggleBottomPanel" => self.toggle_bottom_panel(),
            "view.zenMode" => {
                self.layout_state.zen_mode = !self.layout_state.zen_mode;
                self.take_the_keyboard_from_the_terminal();
                self.agent_state.agent_input_focused = false;
                self.layout_state.activity_focus = false;
                self.save_session();
            }
            "view.centeredLayout" => {
                self.layout_state.centered_layout = !self.layout_state.centered_layout;
                self.save_session();
            }
            "view.fullscreen" => {
                self.layout_state.fullscreen = !self.layout_state.fullscreen;
                if let Some(window) = &self.window {
                    window.set_fullscreen(self.layout_state.fullscreen.then_some(Fullscreen::Borderless(None)));
                }
                self.save_session();
            }
            "view.problemsPanel" => self.select_bottom_tab(BottomTab::Problems),
            "view.outputPanel" => self.select_bottom_tab(BottomTab::Output),
            "notifications.showList" => self.open_the_list_of_the_messages(),
            "notifications.hideList" => self.close_the_list_of_the_messages(),
            "notifications.toggleList" => self.toggle_the_list_of_the_messages(),
            "notifications.clearAll" => {
                self.toasts.clear();
                self.status = Some("消息都清掉了".to_owned());
            }
            "notifications.toggleDoNotDisturbMode" => {
                self.toasts.do_not_disturb = !self.toasts.do_not_disturb;
                self.status = Some(self.the_said_of_the_quiet_mode());
            }
            "terminal.runCommand" => {
                self.panels_state.command_box = Some(CommandBox::new());
                self.status = Some("写命令，回车就跑，Esc 取消".to_owned());
            }
            "task.build" => self.start_build_task(),
            "task.run" => self.open_the_task_picker(),
            "task.test" => self.start_the_task_of_the_group(false),
            "git.showChanges" => self.open_git_panel(),
            "git.refreshSidebar" => self.refresh_source_control_sidebar(),
            "git.stageAllSidebar" => self.stage_all_from_source_control_sidebar(),
            "git.unstageAllSidebar" => self.unstage_all_from_source_control_sidebar(),
            "git.commitSidebar" => self.open_source_control_commit_input(),
            "git.showBranches" => self.open_the_git_panel(GitView::Branches),
            "git.fetch" => self.fetch_from_the_command(),
            "git.clone" => self.ask_repository_clone(),
            "git.pull" => self.update_from_the_command(),
            "git.push" => self.ask_to_push_from_the_command(),
            "extension.install" => self.open_the_install_extension_box(),
            "extension.uninstall" => self.open_the_uninstall_extension_box(),
            "extension.market" => {
                self.open_the_market_box();
            }
            "extension.reload" => {
                self.reload_the_extensions();
                let count = self.extensions_state.extensions.len();
                self.status = Some(format!("扩展重载了：{count} 个{}", self.extension_host_note()));
            }
            "debug.toggleBreakpoint" => self.toggle_breakpoint(),
            "debug.start" => self.start_debug_session(),
            "debug.stop" => self.stop_debug_session(),
            "debug.evaluate" => self.ask_for_an_expression(),
            "debug.console" => self.open_console(),
            "debug.pick" => self.open_launch_picker(),
            "debug.restart" => self.restart_the_debug_session(),
            "agent.startTurn" => self.focus_agent_input(),
            "agent.showHistory" => self.show_the_agent_history(),
            "view.agentPanel" => self.toggle_agent_panel(),
            other => {
                // A command of an extension is run by the host: it is not the
                // editor that does it.
                if self.run_an_extension_command(other) {
                    return true;
                }
                self.status = Some(format!("命令 {other} 还不知道怎么跑"));
                return false;
            }
        }
        true
    }
}