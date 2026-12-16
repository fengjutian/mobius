// The chrome behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;
use mobius_workspace::git::{ChangeGroup, the_changes_of_the_group};

impl NativeApplication {
    /// The area the messages float over: everything above the status bar.
    pub(crate) fn the_area_of_the_messages(&self, size: Size) -> Rect {
        let layout = self.window_layout(size);
        Rect::new(0.0, 0.0, size.width, layout.status_bar.origin.y.max(0.0))
    }

    /// The buttons of the title bar of the side bar.
    ///
    /// They are the buttons the extension put in the title bar of the view
    /// that is on screen. The sections of the editor have none: an extension
    /// does not put buttons on them yet.
    pub(crate) fn the_actions_of_the_title_bar(&self) -> Vec<sidebar::TitleAction> {
        let translator = &self.settings_state.translator;
        match &self.layout_state.sidebar.section {
            Section::Builtin(Activity::Files) if self.explorer_state.tree.is_none() => Vec::new(),
            Section::Builtin(Activity::Files) => vec![
                sidebar::TitleAction {
                    title: "新文件".to_owned(),
                    command: "explorer.newFile".to_owned(),
                },
                sidebar::TitleAction {
                    title: "新文件夹".to_owned(),
                    command: "explorer.newFolder".to_owned(),
                },
                sidebar::TitleAction {
                    title: "刷新".to_owned(),
                    command: "explorer.refresh".to_owned(),
                },
                sidebar::TitleAction {
                    title: "全部折叠".to_owned(),
                    command: "explorer.collapseAll".to_owned(),
                },
                sidebar::TitleAction {
                    title: "重命名".to_owned(),
                    command: "explorer.rename".to_owned(),
                },
                sidebar::TitleAction {
                    title: "删除".to_owned(),
                    command: "explorer.delete".to_owned(),
                },
            ],
            Section::Builtin(Activity::Search) => vec![
                sidebar::TitleAction {
                    title: translator.t("panel.sidebar.refresh_search").to_owned(),
                    command: "search.refresh".to_owned(),
                },
                sidebar::TitleAction {
                    title: translator.t("panel.sidebar.clear_search").to_owned(),
                    command: "search.clearResults".to_owned(),
                },
                sidebar::TitleAction {
                    title: translator.t("panel.sidebar.collapse_search").to_owned(),
                    command: "search.collapseAll".to_owned(),
                },
            ],
            Section::Builtin(Activity::SourceControl)
                if self.git_state.source_control.is_none() =>
            {
                Vec::new()
            }
            Section::Builtin(Activity::SourceControl) => vec![
                sidebar::TitleAction {
                    title: "刷新".to_owned(),
                    command: "git.refreshSidebar".to_owned(),
                },
                sidebar::TitleAction {
                    title: "+全部".to_owned(),
                    command: "git.stageAllSidebar".to_owned(),
                },
                sidebar::TitleAction {
                    title: "-全部".to_owned(),
                    command: "git.unstageAllSidebar".to_owned(),
                },
                sidebar::TitleAction {
                    title: "提交".to_owned(),
                    command: "git.commitSidebar".to_owned(),
                },
            ],
            Section::Builtin(Activity::Debug) if self.debug_state.debug.is_none() => Vec::new(),
            Section::Builtin(Activity::Debug) => vec![
                sidebar::TitleAction {
                    title: translator.t("panel.sidebar.start").to_owned(),
                    command: "debug.start".to_owned(),
                },
                sidebar::TitleAction {
                    title: translator.t("panel.sidebar.stop").to_owned(),
                    command: "debug.stop".to_owned(),
                },
                sidebar::TitleAction {
                    title: translator.t("panel.sidebar.console").to_owned(),
                    command: "debug.console".to_owned(),
                },
                sidebar::TitleAction {
                    title: translator.t("panel.sidebar.restart").to_owned(),
                    command: "debug.restart".to_owned(),
                },
            ],
            Section::Builtin(Activity::Extensions) => vec![
                sidebar::TitleAction {
                    title: translator.t("panel.sidebar.market").to_owned(),
                    command: "extension.market".to_owned(),
                },
                sidebar::TitleAction {
                    title: translator.t("panel.sidebar.install").to_owned(),
                    command: "extension.install".to_owned(),
                },
                sidebar::TitleAction {
                    title: translator.t("panel.sidebar.reload").to_owned(),
                    command: "extension.reload".to_owned(),
                },
            ],
            Section::View { id, .. } => self
                .extensions_state
                .extension_menu_buttons
                .iter()
                .filter(|button| &button.view == id)
                .map(|button| sidebar::TitleAction {
                    title: button.title.clone(),
                    command: button.command.clone(),
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The sections of the side bar: the editor's own, and the views the
    /// extensions added.
    pub(crate) fn the_sections(&self) -> Vec<Section> {
        let mut sections = Activity::sections();
        sections.extend(self.the_view_sections());
        sections
    }

    /// The status line: the open file, whether it changed, and the last
    /// message.
    ///
    /// Only the tests read it back: the window draws the status line instead
    /// of asking for the string.
    #[allow(dead_code)]
    pub(crate) fn status_line(&self) -> String {
        let mut status = match self.panes[front_tab(&self.groups)].document.as_ref() {
            Some(document) => {
                let dirty = if document.is_dirty(&self.panes[front_tab(&self.groups)].editor.text())
                {
                    " ●"
                } else {
                    ""
                };
                format!("{}{dirty}", document.display_path())
            }
            None => "untitled".to_owned(),
        };
        // What the language server found wrong is counted, so that the user
        // knows there is something to look at.
        if self.panes[front_tab(&self.groups)].errors > 0
            || self.panes[front_tab(&self.groups)].warnings > 0
        {
            status.push_str(&format!(
                "  ·  ✕ {}  ⚠ {}",
                self.panes[front_tab(&self.groups)].errors,
                self.panes[front_tab(&self.groups)].warnings
            ));
        }
        // A file that is too big is not coloured, and the user is told why:
        // a document that quietly loses its colours looks broken.
        if self.panes[front_tab(&self.groups)].degraded {
            let policy = self.panes[front_tab(&self.groups)].policy;
            status.push_str(&format!(
                "  ·  降级模式：文件超过 {} 字节或 {} 行，不做语法高亮",
                policy.max_bytes, policy.max_lines
            ));
        }
        // The regions that are folded are counted: text that is not on the
        // screen has to be said out loud, or the file looks shorter than it
        // is.
        let folds = &self.panes[front_tab(&self.groups)].folds;
        if !folds.is_empty() {
            status.push_str(&format!("  ·  折叠 {} 处", folds.len()));
        }
        if let Some(message) = self.status.as_ref() {
            status.push_str(&format!("  ·  {message}"));
        }
        status
    }

    /// The numbers that are drawn on the activities.
    ///
    /// The numbers come from the real things: the hits of the search, the
    /// files git knows about, the breakpoints.
    pub(crate) fn badges(&self) -> Badges {
        Badges {
            search: self.search_state.search_hits.len(),
            source_control: self
                .git_state
                .source_control
                .as_ref()
                .map(|status| status.file_count())
                .unwrap_or(0),
            debug: self
                .debug_state
                .breakpoints
                .all()
                .iter()
                .map(|(_, lines)| lines.len())
                .sum(),
            problems: self
                .language_state
                .diagnostics
                .values()
                .map(Vec::len)
                .sum::<usize>()
                + self.tasks_state.problems.len(),
        }
    }

    /// The title of the window: the file that is on screen, and the editor.
    ///
    /// The window system shows it on the title bar and in the task bar, so a
    /// file that is open is recognisable without looking at the window.
    pub(crate) fn window_title(&self) -> String {
        let pane = &self.panes[front_tab(&self.groups)];
        let name = match pane.document.as_ref() {
            Some(document) => document
                .path()
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "untitled".to_owned()),
            None => "untitled".to_owned(),
        };
        let marker = if pane.is_dirty() { "● " } else { "" };
        match self.session_state.open_workspace.as_ref() {
            Some(workspace) => format!("{marker}{name} — {} — {WINDOW_TITLE}", workspace.name),
            None => format!("{marker}{name} — {WINDOW_TITLE}"),
        }
    }

    /// What the status bar at the bottom of the window says.
    ///
    /// The left says what is open and what is wrong with it, the middle says
    /// what the editor is doing inside, and the right says where the caret
    /// is.
    pub(crate) fn status_bar_text(&self) -> StatusBar {
        let pane = &self.panes[front_tab(&self.groups)];
        let (line, column) = self.caret_position();
        let translator = &self.settings_state.translator;

        // The left says where the program is and what is wrong with the file:
        // the same things VS Code puts there. The path of the file is not
        // repeated here — it is on the tab, in the breadcrumbs and in the
        // window title, and a path that long pushes everything else out.
        let mut left = String::new();
        if let Some(name) = self.git_state.current_branch.as_deref() {
            left.push_str(&translator.t_with("status.git_branch", &[("name", name)]));
        }
        if let Some(workspace) = self.session_state.open_workspace.as_ref() {
            if !left.is_empty() {
                left.push_str("  ");
            }
            left.push_str(&translator.t_with(
                "status.workspace",
                &[
                    ("name", &workspace.name),
                    ("count", &workspace.roots.len().to_string()),
                ],
            ));
        }
        if pane.degraded {
            if !left.is_empty() {
                left.push_str("  ");
            }
            left.push_str(translator.t("status.large_file"));
        }

        // The middle says the last thing the editor did. The state of the
        // buffer (version, input method, undo) is what the developer panel is
        // for: a person reading a status bar is not reading a debug screen.
        let middle = self.status.clone().unwrap_or_else(|| {
            if pane.document.is_none() {
                translator.t("status.no_file").to_owned()
            } else {
                String::new()
            }
        });

        // The right says where the caret is, what the file is, how it is
        // written and how big the text is — in that order, the way VS Code
        // reads.
        let mut right = translator.t_with(
            "status.cursor_position",
            &[("line", &line.to_string()), ("column", &column.to_string())],
        );
        right.push_str("  ");
        right.push_str(&self.language_of_the_open_file());
        // The encoding of the file is said out loud: a file that is not
        // UTF-8 is a file whose text is not what the bytes spell out, and
        // the person has to know which rule the editor read it with — and
        // which rule it will write it back with.
        let encoding = pane
            .document
            .as_ref()
            .map(|document| document.encoding().name())
            .unwrap_or("UTF-8");
        right.push_str(&format!("  {encoding}"));
        if self.settings_state.settings_in_force.source != workspace_settings::Source::User {
            let scope = match self.settings_state.settings_in_force.source {
                workspace_settings::Source::User => "settings.scope.user",
                workspace_settings::Source::Folder => "settings.scope.folder",
                workspace_settings::Source::Workspace => "settings.scope.workspace",
            };
            right.push_str("  ");
            right.push_str(&translator.t_with(
                "status.scoped_zoom",
                &[
                    ("zoom", &self.settings_state.zoom.label()),
                    ("scope", translator.t(scope)),
                ],
            ));
        } else {
            right.push_str(&format!("  {}", self.settings_state.zoom.label()));
        }
        if self.groups.len() > 1 {
            right.push_str(&format!(
                "  第 {}/{} 栏",
                self.groups.active() + 1,
                self.groups.len()
            ));
        }
        // A window that is divided downwards says so: the number alone does
        // not say that the columns are not all in one row.
        if self.groups.has_stacked() {
            right.push_str("  上下分栏");
        }
        StatusBar {
            left,
            problems: (pane.errors > 0 || pane.warnings > 0)
                .then_some((pane.errors, pane.warnings)),
            middle,
            right,
            // The bell of the messages stands at the far right of the bar:
            // it has a dot on it while there is something that has not been
            // read, and a line through it while the messages are quiet.
            bell: Some(status_bar::Bell {
                unread: self.toasts.the_unread(),
                do_not_disturb: self.toasts.do_not_disturb(),
            }),
        }
    }

    /// The rows of the section of the side bar that is on screen.
    ///
    /// Every section shows what belongs to it. A section that has nothing to
    /// show says why: an empty panel is a panel that looks broken.
    /// The rows of the section of the side bar that is on screen.
    ///
    /// Every section shows what belongs to it. A section that has nothing to
    /// show says why: an empty panel is a panel that looks broken.
    pub(crate) fn sidebar_rows(&self, panel: Rect) -> Vec<SideBarRow> {
        match &self.layout_state.sidebar.section {
            Section::Builtin(Activity::Files) => self.rows_of_the_files(panel),
            Section::Builtin(Activity::Search) => self.rows_of_the_search(panel),
            Section::Builtin(Activity::SourceControl) => self.rows_of_the_changes(panel),
            Section::Builtin(Activity::Debug) => self.rows_of_the_debugger(panel),
            Section::Builtin(Activity::Extensions) => self.rows_of_the_extensions(panel),
            Section::Builtin(Activity::Problems) => self.problem_rows(panel),
            Section::Builtin(Activity::Agent) => sidebar::list_rows(
                panel,
                vec![sidebar::Row::text(
                    "AI 对话显示在窗口右侧",
                    "按 Enter 聚焦输入框",
                )],
            ),
            Section::View { id, name, .. } => self.rows_of_a_view(id, name, panel),
        }
    }

    /// The rows of the tree of the files.
    ///
    /// The tree is empty until a folder is opened: then it says how to open
    /// one, and what was opened before.
    pub(crate) fn rows_of_the_files(&self, panel: Rect) -> Vec<SideBarRow> {
        if let Some(rows) = self.remote_rows(panel) {
            return rows;
        }
        // The box that filters the files stands at the top of the
        // tree, and the rows of the tree are under it.
        let panel = if self.explorer_state.explorer_filter.is_some() {
            Rect::new(
                panel.origin.x,
                panel.origin.y + sidebar::FILTER_HEIGHT,
                panel.size.width,
                (panel.size.height - sidebar::FILTER_HEIGHT).max(1.0),
            )
        } else {
            panel
        };
        // The filter says what is shown: the tree it made is drawn
        // instead of the tree of the panel.
        let tree = self
            .explorer_state
            .filtered_tree
            .as_ref()
            .or(self.explorer_state.tree.as_ref());
        match tree {
            Some(tree) => {
                let list = mobius_ui::list::ListViewport::new(
                    tree.nodes().len(),
                    panel.size.height,
                    sidebar::ROW_HEIGHT,
                );
                let mut rows = sidebar::tree_rows(
                    &tree.nodes()[list.visible(self.explorer_state.explorer_scroll)],
                    panel,
                    &self.explorer_state.badges,
                );
                for row in &mut rows {
                    if let SideBarAction::OpenFile(path) | SideBarAction::ToggleDirectory(path) =
                        &row.action
                        && self
                            .explorer_state
                            .explorer_tree_state
                            .selected()
                            .iter()
                            .any(|picked| picked == path)
                    {
                        row.selected = true;
                    }
                }
                // The name of a new file or folder is typed in the tree,
                // where the entry will stand, the way VS Code asks for it.
                self.rows_with_the_name_being_typed(rows, panel)
            }
            None => {
                let mut open = sidebar::Row::text(
                    self.settings_state
                        .translator
                        .t("panel.explorer.open_folder"),
                    "",
                );
                open.action = SideBarAction::RunCommand("workspace.openFolder".to_owned());
                let mut clone =
                    sidebar::Row::text(self.settings_state.translator.t("command.git.clone"), "");
                clone.action = SideBarAction::RunCommand("git.clone".to_owned());
                let translator = &self.settings_state.translator;
                let mut remote = sidebar::Row::text(translator.t("command.git.openRemote"), "");
                remote.action = SideBarAction::RunCommand("git.openRemote".to_owned());
                let mut rows = vec![
                    (
                        sidebar::Row::text(translator.t("panel.explorer.no_folder"), ""),
                        24.0,
                        12.0,
                    ),
                    (
                        sidebar::Row::text(translator.t("panel.explorer.open_prompt"), ""),
                        38.0,
                        4.0,
                    ),
                    (open, 28.0, 12.0),
                    (
                        sidebar::Row::text(translator.t("panel.explorer.clone_prompt"), ""),
                        38.0,
                        4.0,
                    ),
                    (clone, 28.0, 12.0),
                    (remote, 28.0, 12.0),
                ];
                if !self.session_state.recent_projects.is_empty() {
                    rows.push((
                        sidebar::Row::text(translator.t("panel.explorer.recent"), ""),
                        24.0,
                        4.0,
                    ));
                }
                for path in &self.session_state.recent_projects {
                    let mut row = sidebar::Row::text(path.display().to_string(), "");
                    row.action = SideBarAction::OpenFolder(path.clone());
                    rows.push((row, sidebar::ROW_HEIGHT, 0.0));
                }
                sidebar::empty_state_rows(panel, rows)
            }
        }
    }

    /// The rows of the places that were found in the files.
    ///
    /// The files that were found are groups: a group is a file, and the rows
    /// under it are the places in it.
    pub(crate) fn rows_of_the_search(&self, panel: Rect) -> Vec<SideBarRow> {
        let translator = &self.settings_state.translator;
        // The boxes of the search stand at the top of the side bar:
        // the places that were found are the rows under them.
        let panel = match self.search_state.search.as_ref() {
            Some(search) => {
                let used = search::sidebar_boxes_height(search);
                Rect::new(
                    panel.origin.x,
                    panel.origin.y + used,
                    panel.size.width,
                    (panel.size.height - used).max(1.0),
                )
            }
            None => panel,
        };
        let mut rows = Vec::new();
        if let Some(search) = self
            .search_state
            .search
            .as_ref()
            .filter(|search| !search.needle().is_empty())
        {
            rows.push(sidebar::Row {
                title: format!("搜索：{}", search.needle()),
                detail: search.status().to_owned(),
                depth: 0,
                directory: false,
                expanded: false,
                action: SideBarAction::None,
                selected: false,
                rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            });
        }
        if self.search_state.search_hits.is_empty() && self.the_roots_to_search().is_empty() {
            let mut row = sidebar::Row::text(translator.t("panel.sidebar.open_search"), "");
            row.action = SideBarAction::RunCommand("workspace.openFolder".to_owned());
            return sidebar::list_rows(search::sidebar_input_column(panel), vec![row]);
        }
        if self.search_state.search.is_none() && self.search_state.search_hits.is_empty() {
            return sidebar::list_rows(
                panel,
                vec![sidebar::Row {
                    title: translator.t("panel.sidebar.search_project").to_owned(),
                    detail: translator.t("panel.sidebar.search_hint").to_owned(),
                    depth: 0,
                    directory: false,
                    expanded: false,
                    action: SideBarAction::RunCommand("search.findInFiles".to_owned()),
                    selected: false,
                    rect: Rect::new(0.0, 0.0, 0.0, 0.0),
                }],
            );
        }
        let mut groups = std::collections::BTreeMap::<&Path, Vec<_>>::new();
        for hit in &self.search_state.search_hits {
            groups.entry(&hit.path).or_default().push(hit);
        }
        for (path, hits) in groups {
            let collapsed = self.search_state.collapsed_search_files.contains(path);
            let mut header = sidebar::Row::text(
                path.file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("?"),
                hits.len().to_string(),
            );
            header.directory = true;
            header.expanded = !collapsed;
            header.action = SideBarAction::ToggleSearchGroup(path.to_path_buf());
            rows.push(header);
            if collapsed {
                continue;
            }
            rows.extend(hits.into_iter().map(|hit| sidebar::Row {
                title: hit.text.trim().to_owned(),
                detail: where_the_place_is(hit),
                depth: 1,
                directory: false,
                expanded: false,
                action: SideBarAction::OpenFileAt {
                    path: hit.path.clone(),
                    line: hit.line,
                },
                selected: false,
                rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            }));
        }
        sidebar::list_rows(panel, rows)
    }

    /// The rows of the changes of the repository.
    ///
    /// The changes that are staged and the ones that are not are two groups,
    /// and every change may be staged or taken back on its own.
    pub(crate) fn rows_of_the_changes(&self, panel: Rect) -> Vec<SideBarRow> {
        let translator = &self.settings_state.translator;
        let command = |label, id: &str| {
            let mut row = sidebar::Row::text(translator.t(label), "");
            row.action = SideBarAction::RunCommand(id.to_owned());
            row
        };
        match self.git_state.source_control.as_ref() {
            Some(status) if status.entries.is_empty() => sidebar::list_rows(
                panel,
                vec![sidebar::Row::text(translator.t("panel.git.no_changes"), "")],
            ),
            Some(status) => {
                let root = self.the_repository_of_the_open_file();
                let mut rows = Vec::new();
                for (group, title) in [
                    (ChangeGroup::Staged, "暂存的更改"),
                    (ChangeGroup::Unstaged, "更改"),
                    (ChangeGroup::Conflicts, "冲突"),
                ] {
                    let entries = the_changes_of_the_group(&status.entries, group);
                    if entries.is_empty() {
                        continue;
                    }
                    rows.push(sidebar::Row::text(title, entries.len().to_string()));
                    for entry in entries {
                        rows.push(sidebar::Row {
                            title: entry.path.clone(),
                            detail: entry.label(),
                            depth: 1,
                            directory: false,
                            expanded: false,
                            action: if entry.state == "D" {
                                SideBarAction::None
                            } else {
                                root.as_ref()
                                    .map(|root| SideBarAction::OpenFile(root.join(&entry.path)))
                                    .unwrap_or(SideBarAction::None)
                            },
                            selected: false,
                            rect: Rect::new(0.0, 0.0, 0.0, 0.0),
                        });
                        // What can be done with the change: the half that is
                        // staged can be taken back, the half that is not can
                        // be staged, and a conflict is settled by putting it
                        // into the staging area.
                        let action = match group {
                            ChangeGroup::Staged => {
                                SideBarAction::UnstageGitPath(entry.path.clone())
                            }
                            ChangeGroup::Unstaged => {
                                SideBarAction::StageGitPath(entry.path.clone())
                            }
                            ChangeGroup::Conflicts => {
                                SideBarAction::StageGitPath(entry.path.clone())
                            }
                        };
                        let what = match group {
                            ChangeGroup::Staged => "取消暂存",
                            ChangeGroup::Unstaged => "暂存",
                            ChangeGroup::Conflicts => "标记为已解决",
                        };
                        rows.push(sidebar::Row {
                            title: what.to_owned(),
                            detail: entry.path.clone(),
                            depth: 2,
                            directory: false,
                            expanded: false,
                            action,
                            selected: false,
                            rect: Rect::new(0.0, 0.0, 0.0, 0.0),
                        });
                    }
                }
                sidebar::list_rows(panel, rows)
            }
            None if self.git_state.panel_load.is_some() => sidebar::list_rows(
                panel,
                vec![sidebar::Row::text(translator.t("panel.git.loading"), "")],
            ),
            None if self.the_repository_of_the_open_file().is_some() => {
                sidebar::list_rows(panel, vec![command("panel.git.load", "git.refreshSidebar")])
            }
            None => sidebar::empty_state_rows(
                panel,
                [
                    (
                        sidebar::Row::text(translator.t("panel.git.empty_description"), ""),
                        if panel.size.width < 245.0 { 72.0 } else { 54.0 },
                        10.0,
                    ),
                    (
                        command("command.workspace.openFolder", "workspace.openFolder"),
                        26.0,
                        10.0,
                    ),
                    (command("command.git.clone", "git.clone"), 26.0, 0.0),
                ],
            ),
        }
    }

    /// The rows of the debugger.
    ///
    /// The session of the program, the variables of the place it stopped in,
    /// the stack of the calls and the breakpoints are all rows of the panel.
    pub(crate) fn rows_of_the_debugger(&self, panel: Rect) -> Vec<SideBarRow> {
        let translator = &self.settings_state.translator;
        let mut rows = Vec::new();
        if let Some(debug) = self.debug_state.debug.as_ref() {
            rows.push(sidebar::Row {
                title: debug.state.text().to_owned(),
                detail: "F5".to_owned(),
                depth: 0,
                directory: false,
                expanded: false,
                action: SideBarAction::RunCommand("debug.start".to_owned()),
                selected: false,
                rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            });
            if !debug.variables.is_empty() {
                rows.push(sidebar::Row::text(
                    "变量",
                    debug.variables.len().to_string(),
                ));
                rows.extend(debug.variables.iter().map(|variable| sidebar::Row {
                    title: variable.name.clone(),
                    detail: match variable.type_.as_deref() {
                        Some(type_) if !type_.is_empty() => format!("{type_} = {}", variable.value),
                        _ => variable.value.clone(),
                    },
                    depth: 1,
                    directory: false,
                    expanded: false,
                    action: SideBarAction::None,
                    selected: false,
                    rect: Rect::new(0.0, 0.0, 0.0, 0.0),
                }));
            }
            if !debug.frames.is_empty() {
                rows.push(sidebar::Row::text("调用栈", debug.frames.len().to_string()));
                rows.extend(
                    debug
                        .frames
                        .iter()
                        .enumerate()
                        .map(|(index, frame)| sidebar::Row {
                            title: frame.name.clone(),
                            detail: if index == debug.selected_frame {
                                format!("● {}", frame.line())
                            } else {
                                frame.line()
                            },
                            depth: 1,
                            directory: false,
                            expanded: false,
                            action: SideBarAction::SelectDebugFrame(index),
                            selected: false,
                            rect: Rect::new(0.0, 0.0, 0.0, 0.0),
                        }),
                );
            }
            // The exceptions the program is to stop on: the
            // adapter says which ones it can catch, and the person
            // picks the ones to pick.
            if !debug.exception_breaks.filters.is_empty() {
                rows.push(sidebar::Row::text(
                    "异常断点",
                    debug.exception_breaks.on.len().to_string(),
                ));
                for filter in &debug.exception_breaks.filters {
                    let on = debug.exception_breaks.is_on(&filter.filter);
                    rows.push(sidebar::Row {
                        title: format!("{} {}", if on { "☑" } else { "☐" }, filter.label),
                        detail: filter.filter.clone(),
                        depth: 1,
                        directory: false,
                        expanded: false,
                        action: SideBarAction::ToggleExceptionBreak(filter.filter.clone()),
                        selected: false,
                        rect: Rect::new(0.0, 0.0, 0.0, 0.0),
                    });
                }
            }
            // The functions the program is to stop in.
            rows.push(sidebar::Row {
                title: "函数断点".to_owned(),
                detail: format!("{} · 点这里加", debug.function_breaks.len()),
                depth: 0,
                directory: false,
                expanded: false,
                action: SideBarAction::AddFunctionBreakpoint,
                selected: false,
                rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            });
            for function in &debug.function_breaks {
                rows.push(sidebar::Row {
                    title: function.name.clone(),
                    detail: "点一下拿掉".to_owned(),
                    depth: 1,
                    directory: false,
                    expanded: false,
                    action: SideBarAction::ForgetFunctionBreakpoint(function.name.clone()),
                    selected: false,
                    rect: Rect::new(0.0, 0.0, 0.0, 0.0),
                });
            }
            // The expressions that are watched: their worth is
            // asked for every time the program stops.
            rows.push(sidebar::Row {
                title: "监视".to_owned(),
                detail: format!("{} · 点这里加", debug.watches.len()),
                depth: 0,
                directory: false,
                expanded: false,
                action: SideBarAction::AddWatchExpression,
                selected: false,
                rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            });
            for expression in &debug.watches {
                rows.push(sidebar::Row {
                    title: expression.clone(),
                    detail: debug
                        .watch_values
                        .get(expression)
                        .cloned()
                        .unwrap_or_else(|| "点一下拿掉".to_owned()),
                    depth: 1,
                    directory: false,
                    expanded: false,
                    action: SideBarAction::ForgetWatchExpression(expression.clone()),
                    selected: false,
                    rect: Rect::new(0.0, 0.0, 0.0, 0.0),
                });
            }
        }
        rows.extend(self.rows_of_the_breakpoints());
        if rows.is_empty() {
            let mut run = sidebar::Row::text(translator.t("panel.activity.debug"), "");
            run.action = SideBarAction::RunCommand("debug.start".to_owned());
            return sidebar::empty_state_rows(
                panel,
                [
                    (
                        sidebar::Row::text(translator.t("panel.sidebar.debug_run"), ""),
                        24.0,
                        10.0,
                    ),
                    (
                        sidebar::Row::text(translator.t("panel.sidebar.debug_intro"), ""),
                        38.0,
                        8.0,
                    ),
                    (run, 26.0, 12.0),
                    (
                        sidebar::Row::text(translator.t("panel.sidebar.debug_setup"), ""),
                        72.0,
                        0.0,
                    ),
                ],
            );
        }
        if self.debug_state.debug.is_none() {
            // A breakpoint belongs to the person and not to the session that is
            // running: the list above is there before the program starts, so
            // the way to start it has to be there too.
            let mut run = sidebar::Row::text(translator.t("panel.sidebar.debug_run"), "F5");
            run.action = SideBarAction::RunCommand("debug.start".to_owned());
            rows.push(run);
        }
        sidebar::list_rows(panel, rows)
    }

    /// The breakpoints of the file that is in front.
    ///
    /// A breakpoint is the person's, not the session's: the rows are here
    /// before a program runs, the way VS Code lists them, so that a breakpoint
    /// that was set yesterday can be read and taken away today.
    fn rows_of_the_breakpoints(&self) -> Vec<SideBarRow> {
        let mut rows = Vec::new();
        let Some(uri) = self.uri_of_the_open_file() else {
            return rows;
        };
        let lines = self.debug_state.breakpoints.lines_of(&uri);
        if !lines.is_empty() {
            rows.push(sidebar::Row::text("断点", lines.len().to_string()));
        }
        for line in lines {
            // What is said about the breakpoint: the condition it
            // has, how many times the program has stopped at it,
            // and which time it stops there.
            let mut detail = Vec::new();
            if self
                .debug_state
                .breakpoints
                .condition_of(&uri, line)
                .is_some()
            {
                detail.push("有条件".to_owned());
            }
            if let Some(hit_condition) = self.debug_state.breakpoints.hit_condition_of(&uri, line) {
                detail.push(format!("第 {hit_condition} 次才停"));
            }
            // A breakpoint with a message is a log point: the
            // program does not stop there, the message is
            // written down.
            if let Some(message) = self.debug_state.breakpoints.log_message_of(&uri, line) {
                detail.push(format!("记「{message}」"));
            }
            if let Some(count) = self.debug_state.breakpoints.hit_count_of(&uri, line) {
                detail.push(format!("命中 {count} 次"));
            }
            rows.push(sidebar::Row {
                title: format!("第 {line} 行"),
                detail: detail.join(" · "),
                depth: 0,
                directory: false,
                expanded: false,
                action: SideBarAction::ToggleBreakpoint(line),
                selected: false,
                rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            });
        }
        rows
    }

    /// The rows of the extensions.
    ///
    /// The market is the first row: it is how an extension is found, and it
    /// is there even when nothing is installed yet.
    pub(crate) fn rows_of_the_extensions(&self, panel: Rect) -> Vec<SideBarRow> {
        // The market is how an extension is found, so it is the first
        // row: it is there even when nothing is installed yet.
        let translator = &self.settings_state.translator;
        let mut market = sidebar::Row::text(translator.t("command.extension.market"), "");
        market.action = SideBarAction::RunCommand("extension.market".to_owned());
        if self.extensions_state.extensions.is_empty() {
            let detail = match self.extensions_state.extension_errors.first() {
                Some(error) => error.clone(),
                None => translator
                    .t("panel.sidebar.extension_folder")
                    .replace("{path}", &self.extension_folder_hint()),
            };
            let mut install = sidebar::Row::text(translator.t("command.extension.install"), "");
            install.action = SideBarAction::RunCommand("extension.install".to_owned());
            return sidebar::list_rows(
                panel,
                vec![market, install, sidebar::Row::text(detail, "")],
            );
        }
        let mut rows: Vec<sidebar::Row> = self
            .extensions_state
            .extensions
            .iter()
            .map(|installed| {
                // An extension that brings views says so: the person
                // has to be able to find the view of the extension.
                let views = self
                    .extensions_state
                    .extension_views
                    .iter()
                    .filter(|view| view.extension_id == installed.manifest.id())
                    .count();
                let state = if installed.enabled {
                    "开着"
                } else {
                    "停用"
                };
                let detail = if views > 0 {
                    format!("{} · {state} · {views} 个视图", installed.manifest.version)
                } else {
                    format!("{} · {state}", installed.manifest.version)
                };
                sidebar::Row {
                    title: installed.manifest.display_name.clone(),
                    detail,
                    depth: 0,
                    directory: false,
                    expanded: false,
                    action: SideBarAction::ToggleExtension(installed.manifest.id()),
                    selected: false,
                    rect: Rect::new(0.0, 0.0, 0.0, 0.0),
                }
            })
            .collect();
        rows.insert(0, market);
        sidebar::list_rows(panel, rows)
    }

    pub(crate) fn problem_rows(&self, panel: Rect) -> Vec<SideBarRow> {
        sidebar::list_rows(panel, self.diagnostic_rows())
    }

    pub(crate) fn document_preview_area(&self, size: Size) -> Option<Rect> {
        self.language_state.document_preview.as_ref()?;
        self.window_layout(size)
            .column(self.groups.active())
            .map(preview_area)
    }

    /// Where the switch between the source and the preview of the document is.
    ///
    /// The switch is drawn only when there is something to switch to: a file
    /// the preview can show, or a preview that is open. A column without one
    /// has no switch, and its row is the path and nothing else.
    pub(crate) fn document_toggle_area(&self, size: Size) -> Option<Rect> {
        let layout = self.window_layout(size);
        self.document_toggle_area_in(layout.column(self.groups.active())?)
    }

    /// The same switch, in a column whose place is worked out already.
    pub(crate) fn document_toggle_area_in(&self, place: &ColumnLayout) -> Option<Rect> {
        let open = self.language_state.document_preview.is_some();
        let previewable = self
            .panes
            .get(front_tab(&self.groups))
            .and_then(|pane| pane.document.as_ref())
            .is_some_and(|document| document_preview::supports(document.path()));
        (open || previewable).then(|| document_preview::toggle_rect(place.breadcrumbs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mobius_workspace::git::parse_status;
    use std::time::SystemTime;

    /// The rows of the panel of the changes, for a status that git said.
    fn the_rows_of(status: &str) -> Vec<SideBarRow> {
        let mut app = NativeApplication::new(None).expect("the application starts");
        app.git_state.source_control = Some(GitStatus {
            entries: parse_status(status),
            read_at: None,
        });
        app.rows_of_the_changes(Rect::new(0.0, 0.0, 220.0, 600.0))
    }

    /// A file that is changed in the staging area and in the working tree
    /// stands in both groups of the panel.
    ///
    /// The two halves are two different changes: the one that is staged can
    /// be taken back, the one that is not can be staged. If the file is
    /// only in one of the groups, the other half cannot be reached at all,
    /// and the person commits something they did not look at.
    #[test]
    fn a_file_that_is_changed_twice_is_in_both_groups() {
        let rows = the_rows_of("MM notes.txt\n");
        let titles: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();

        assert!(
            titles.contains(&"暂存的更改"),
            "the group of the changes that are staged is there: {titles:?}"
        );
        assert!(
            titles.contains(&"更改"),
            "the group of the changes that are not staged is there: {titles:?}"
        );
        assert_eq!(
            titles.iter().filter(|title| **title == "notes.txt").count(),
            2,
            "the file is in both groups: {titles:?}"
        );
        assert!(
            rows.iter()
                .any(|row| row.action == SideBarAction::UnstageGitPath("notes.txt".to_owned())),
            "the half that is staged can be taken back: {rows:?}"
        );
        assert!(
            rows.iter()
                .any(|row| row.action == SideBarAction::StageGitPath("notes.txt".to_owned())),
            "the half that is not staged can be staged: {rows:?}"
        );
    }

    /// A file that is in conflict is in a group of its own.
    ///
    /// It is not a change that is staged, and it is not a change that is
    /// waiting: it is a file that git cannot decide about, and the person
    /// has to be told so.
    #[test]
    fn a_file_that_is_in_conflict_is_in_a_group_of_its_own() {
        let rows = the_rows_of("UU notes.txt\n");
        let titles: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();

        assert!(
            titles.contains(&"冲突"),
            "the group of the conflicts is there: {titles:?}"
        );
        assert!(
            !titles.contains(&"暂存的更改"),
            "a conflict is not a change that is staged: {titles:?}"
        );
        assert!(
            !titles.contains(&"更改"),
            "a conflict is not a change that is waiting: {titles:?}"
        );
        assert!(
            rows.iter()
                .any(|row| row.detail == "冲突" && row.title == "notes.txt"),
            "the file says that it is in conflict: {rows:?}"
        );
    }

    /// A file that is changed only in the working tree is in one group.
    ///
    /// This is the ordinary case, and it must not change: the file is in
    /// the group of the changes that are not staged, and it is there once.
    #[test]
    fn a_file_that_is_changed_only_in_the_working_tree_is_in_one_group() {
        let rows = the_rows_of(" M notes.txt\n");
        let titles: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();

        assert!(
            titles.contains(&"更改"),
            "the group of the changes that are not staged is there: {titles:?}"
        );
        assert!(
            !titles.contains(&"暂存的更改"),
            "the change is not staged: {titles:?}"
        );
        assert_eq!(
            titles.iter().filter(|title| **title == "notes.txt").count(),
            1,
            "the file is in the group once: {titles:?}"
        );
    }

    /// The source control is read again after a file is saved.
    ///
    /// The picture of the changes is a picture of what git knew a moment
    /// ago. After a file is written, git knows something new, and the side
    /// bar that still shows the old picture sends the person off to commit
    /// something they did not look at.
    #[test]
    fn the_source_control_is_read_again_after_a_file_is_saved() {
        if crate::services::git::git_is_blocked() {
            return;
        }
        let directory = crate::testing::scratch_dir("git-sidebar-after-save");
        let file = directory.join("notes.txt");
        std::fs::write(&file, "the first line\n").expect("the file is written");
        git::run(&directory, &["init", "--quiet"]).expect("the repository is made");
        git::run(&directory, &["config", "user.email", "check@example.com"])
            .expect("the email is set");
        git::run(&directory, &["config", "user.name", "check"]).expect("the name is set");
        git::run(&directory, &["add", "notes.txt"]).expect("the file is added");
        git::run(&directory, &["commit", "-m", "the first one"]).expect("the commit is made");

        let mut app = NativeApplication::new(Some(file)).expect("the application starts");
        // The side bar knows what git knows now.
        let mut status = git::status(&directory).expect("the status is read");
        // Git is not asked again right away, so the moment the status was
        // read is put a little further back.
        status.read_at = Some(SystemTime::now() - Duration::from_secs(2));
        app.git_state.source_control = Some(status);

        // The file is changed and written.
        app.editor_mut()
            .insert("edited ")
            .expect("the text is changed");
        let tab = app.tabs_state.tabs.active().expect("a tab is open").id;
        app.save_tab(tab);

        // The side bar is read again: the picture of the changes was old.
        app.pump_git_panel_load();
        assert!(
            app.git_state.panel_load.is_some(),
            "the source control is read again after a file is saved"
        );
    }
}
