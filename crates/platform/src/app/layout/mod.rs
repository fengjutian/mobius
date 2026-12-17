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
                .clamp(
                    layout::SIDEBAR_MIN_WIDTH as f64,
                    layout::SIDEBAR_MAX_WIDTH as f64,
                ) as f32;
            self.layout_state.agent_width = value["agentWidth"]
                .as_f64()
                .map(|width| width.clamp(140.0, 2000.0) as f32);
            self.layout_state.split_ratios = value["splits"]
                .as_array()
                .into_iter()
                .flatten()
                .take(32)
                .map(|ratio| ratio.as_f64().map(|ratio| ratio.clamp(0.15, 0.85) as f32))
                .collect();
            self.pinned_paths = serde_json::from_value(value["pinned"].clone()).unwrap_or_default();
            if value["sidebarOpen"].as_bool() == Some(false) {
                self.layout_state.sidebar.hide();
            }
            self.agent_state.agent_panel_open = value["agentOpen"].as_bool().unwrap_or(false);
            for tab in self.tabs_state.tabs.tabs() {
                if tab
                    .path
                    .as_ref()
                    .is_some_and(|path| self.pinned_paths.contains(path))
                {
                    self.tabs_state.tab_state.set_pinned(&tab.id, true);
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
        let mut crumbs = breadcrumbs::of(&path, Some(root.as_path()));
        // The symbols of the file come after its path: the row says not only
        // which file is open but where in it the person is. A server that
        // says nothing about the symbols leaves the row as the path.
        if let Some(pane) = self.panes.get(index) {
            let line = pane.editor.buffer().line_of_offset(pane.editor.caret().0);
            crumbs.extend(breadcrumbs::symbols(&path, &pane.symbols, line));
        }
        if let Some(pane) = self.panes.get_mut(index) {
            pane.crumbs = crumbs;
            pane.crumb_line = Some(pane.editor.buffer().line_of_offset(pane.editor.caret().0));
        }
    }

    /// Works the symbols of the row above the text out again when the caret
    /// moved to another line.
    ///
    /// The path of the file does not change while it is open; the symbols the
    /// caret is inside of change with every line. Returns whether the row
    /// changed.
    pub(crate) fn pump_the_crumbs(&mut self) -> bool {
        let index = front_tab(&self.groups);
        let Some(pane) = self.panes.get(index) else {
            return false;
        };
        if pane.document.is_none() || pane.symbols.is_empty() {
            return false;
        }
        let line = pane.editor.buffer().line_of_offset(pane.editor.caret().0);
        if pane.crumb_line == Some(line) {
            return false;
        }
        let had_symbols = pane.crumbs.iter().any(|crumb| crumb.line.is_some());
        self.refresh_crumbs_of(index);
        let has_symbols = self.panes[index]
            .crumbs
            .iter()
            .any(|crumb| crumb.line.is_some());
        had_symbols || has_symbols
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
            self.layout_state.activity_focus = false;
            if !self.agent_state.agent_panel_open {
                self.take_the_keyboard_from_the_terminal();
            }
            self.toggle_agent_panel();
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
        if section == Section::Builtin(Activity::SourceControl)
            && self.layout_state.sidebar.is_open()
        {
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
        let Some(place) = layout.columns.get(drag.column) else {
            self.layout_state.minimap_drag = None;
            return;
        };
        let Some(strip) = place.minimap else {
            self.layout_state.minimap_drag = None;
            return;
        };
        if self.groups.front_of(drag.column) != Some(drag.tab) {
            self.layout_state.minimap_drag = None;
            return;
        }
        let pane = &mut self.panes[drag.tab];
        let visible =
            ((place.body.size.height / pane.view.zoom().line_height()).floor() as usize).max(1);
        let map = pane.view.minimap(pane.editor.buffer());
        let delta = (y - drag.start_y) / map.geometry(strip).line_height;
        let last = map.len().saturating_sub(visible) as f32;
        let line = (drag.start_line + delta).clamp(0.0, last);
        if let Some(drag) = self.layout_state.minimap_drag.as_mut() {
            drag.target_line = line;
        }
        // The viewport follows the pointer at once. Easing the movement over
        // frames meant the content jumped to another part of the file on
        // every frame, and a compressed map made each step many screens: the
        // person saw the text flash past instead of a document following the
        // pointer.
        Self::set_minimap_view_line(pane, line);
    }

    /// Settles a minimap drag that is no longer moving.
    ///
    /// The viewport is already where the pointer asked for it: a drag moves
    /// the view directly. This only forgets the drag when the button was
    /// released.
    pub(crate) fn animate_minimap_drag(&mut self) -> bool {
        let Some(drag) = self.layout_state.minimap_drag else {
            return false;
        };
        if self.groups.front_of(drag.column) != Some(drag.tab) {
            self.layout_state.minimap_drag = None;
            return false;
        }
        let pane = &mut self.panes[drag.tab];
        Self::set_minimap_view_line(pane, drag.target_line);
        if !drag.following {
            self.layout_state.minimap_drag = None;
        }
        false
    }

    fn set_minimap_view_line(pane: &mut EditorPane, line: f32) {
        let first_line = line.floor() as usize;
        pane.view.view.first_line = first_line;
        pane.view.view.scroll_y = (line - first_line as f32) * pane.view.zoom().line_height();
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

    /// Rebuilds the layout of the text on screen.
    ///
    /// The layout is only rebuilt when something it depends on changed, so
    /// a mouse move does not pay for measuring the text again.
    pub(crate) fn rebuild_layout(&mut self, scale_factor: f64) {
        let size = self.window_size(scale_factor);
        let layout = self.window_layout(size);
        // The layout of the text is the one of the column that has the
        // keyboard.
        let Some(place) = layout.column(self.groups.active()).copied() else {
            return;
        };
        let body = place.body;
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let mut measurer =
            RendererMeasurer::with_scale(renderer, TextFamily::Monospace, scale_factor as f32);
        let pane = &mut self.panes[front_tab(&self.groups)];
        pane.view.layout(
            pane.editor.buffer(),
            body.size.width,
            body.size.height,
            &mut measurer,
        );
    }

    /// Handles the mouse moving while a drag is in progress.
    pub(crate) fn drag_body(&mut self, scale_factor: f64) {
        // The box of text that is being pulled: the corner that moves follows
        // the pointer, and every line of the box takes the same columns.
        if self.drag_a_column_box(self.window_size(scale_factor)) {
            return;
        }
        if self
            .layout_state
            .minimap_drag
            .is_some_and(|drag| drag.following)
            && let Some(cursor) = self.cursor
        {
            let layout = self.window_layout(self.window_size(scale_factor));
            self.drag_minimap(cursor.y, &layout);
            return;
        }
        if let Some(edge) = self.layout_state.resizing_panel
            && let Some(cursor) = self.cursor
        {
            let size = self.window_size(scale_factor);
            let layout_now = self.window_layout(size);
            match edge {
                PanelEdge::Split(index, axis) => {
                    if let Some((area, _)) = layout_now.split_bounds.get(index) {
                        let ratio = mobius_ui::split_pane::SplitAxis::from(axis).drag_fraction(
                            [
                                area.origin.x,
                                area.origin.y,
                                area.size.width,
                                area.size.height,
                            ],
                            [cursor.x, cursor.y],
                            0.15..=0.85,
                        );
                        self.layout_state
                            .split_ratios
                            .resize(self.layout_state.split_ratios.len().max(index + 1), None);
                        self.layout_state.split_ratios[index] = Some(ratio);
                    }
                }
                PanelEdge::Agent => {
                    let maximum = (size.width * 0.45).max(140.0);
                    self.layout_state.agent_width =
                        Some((size.width - cursor.x).clamp(140.0, maximum));
                }
                PanelEdge::Sidebar => {
                    let activity_width = layout_now.activity_bar.size.width;
                    self.layout_state.sidebar_width = layout::sidebar_width_for_window(
                        cursor.x - layout_now.sidebar.origin.x,
                        size.width,
                        activity_width,
                        layout_now.agent_panel.size.width,
                    )
                    .max(layout::SIDEBAR_MIN_WIDTH);
                }
                PanelEdge::Bottom => {
                    let maximum = (size.height - layout::STATUS_BAR_HEIGHT - 80.0).max(100.0);
                    self.layout_state.bottom_height = Some(
                        (size.height - layout::STATUS_BAR_HEIGHT - cursor.y).clamp(100.0, maximum),
                    );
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
        self.layout_state
            .sidebar
            .show(Section::Builtin(Activity::Files));
        self.status = Some("活动栏：↑↓ 换分区，Enter 选中，Esc 回到正文".to_owned());
    }

    /// Gives the keyboard to the side bar.
    ///
    /// VS Code 的 Ctrl+0 是这个意思：键盘走进侧栏，树从那时起认方向键。侧栏
    /// 先得开着，而且得是文件那一栏——人按这个键是为了在文件之间走。
    pub(crate) fn focus_the_sidebar(&mut self) {
        self.layout_state.activity_focus = false;
        self.layout_state
            .sidebar
            .show(Section::Builtin(Activity::Files));
        self.explorer_state.explorer_focus = true;
        self.status = Some("侧栏：↑↓ 走文件，Enter 打开，Esc 回到正文".to_owned());
    }

    pub(crate) fn visible_bottom_tab(&self) -> Option<BottomTab> {
        if self.layout_state.bottom_hidden {
            return None;
        }
        self.layout_state.bottom_tab.or_else(|| {
            if self.debug_state.console.is_some()
                || (self.debug_state.debug.is_some() && !self.tasks_state.task_panel)
            {
                Some(BottomTab::DebugConsole)
            } else if !self.tasks_state.terminals.is_empty() {
                Some(BottomTab::Terminal)
            } else if self.tasks_state.task_panel {
                Some(BottomTab::Output)
            } else {
                None
            }
        })
    }

    pub(crate) fn save_bottom_panel(&mut self) {
        let (Some(session), Some(tab)) = (
            &self.session_state.session_path,
            self.layout_state.bottom_tab,
        ) else {
            return;
        };
        let preferences = bottom_panel::Preferences {
            tab,
            hidden: self.layout_state.bottom_hidden,
            height: self.layout_state.bottom_height,
        };
        if let Some(parent) = session.parent()
            && let Err(error) = std::fs::create_dir_all(parent).and_then(|()| {
                std::fs::write(
                    session.with_file_name("bottom-panel.json"),
                    preferences.to_json(),
                )
            })
        {
            self.note(&format!("无法保存底部面板布局：{error}"));
        }
    }

    pub(crate) fn select_bottom_tab(&mut self, tab: BottomTab) {
        self.layout_state.bottom_tab = Some(tab);
        self.layout_state.bottom_hidden = false;
        self.agent_state.agent_input_focused = false;
        self.layout_state.activity_focus = false;
        self.tasks_state.terminal_has_focus =
            tab == BottomTab::Terminal && !self.tasks_state.terminals.is_empty();
        self.layout_state.console_has_focus =
            tab == BottomTab::DebugConsole && self.debug_state.console.is_some();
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

    /// The columns of the window, and what each of them shows.
    ///
    /// A column has its own tabs: the tabs of one column are not the tabs of
    /// the other, and the tab in front of it is the file the column shows.
    pub(crate) fn columns_of_the_window(&self) -> Vec<ColumnData> {
        let mut columns = Vec::new();
        for index in 0..self.groups.len() {
            // Every column of the window is in this list, even one that shows
            // nothing: the columns are numbered the way the layout numbers
            // them, and the two have to line up.
            let tab = self.groups.front_of(index);
            let tabs = self.display_tabs(index);
            let active = tab
                .and_then(|tab| {
                    self.groups
                        .tabs_of(index)
                        .iter()
                        .position(|place| *place == tab)
                })
                .unwrap_or(0);
            // The breakpoints in the margin are the ones of the file that
            // this column shows: a column shows another file, and the
            // breakpoints of that file belong in it.
            let breakpoints = tab
                .and_then(|tab| self.uri_of_a_pane(tab))
                .map(|uri| self.breakpoint_marks_of(&uri))
                .unwrap_or_default();
            let kind = tab
                .and_then(|tab| self.tabs_state.tabs.tabs().get(tab))
                .map(|tab| tab.kind)
                .unwrap_or(TabKind::File);
            let image = tab
                .and_then(|place| self.panes.get(place))
                .and_then(|pane| self.tabs_state.images.get(&pane.tab))
                .and_then(|image| {
                    image
                        .texture
                        .map(|texture| (texture, image.width, image.height))
                });
            let video = tab
                .and_then(|place| self.panes.get(place))
                .and_then(|pane| self.tabs_state.videos.get(&pane.tab))
                .map(|video| VideoData {
                    texture: video
                        .texture
                        .map(|texture| (texture, video.width, video.height)),
                    duration: video.player.info().duration,
                    position: video.player.position(),
                    playing: video.player.playing(),
                    error: video.player.error().map(str::to_owned),
                });
            columns.push(ColumnData {
                tab,
                tabs,
                active,
                breakpoints,
                kind,
                image,
                video,
            });
        }
        columns
    }

    /// Where the parts of the window are.
    ///
    /// The drawing and the clicking both go through here: a tab that is
    /// drawn in one place and clicked in another is a tab that cannot be
    /// clicked.
    pub(crate) fn window_layout(&self, size: Size) -> WindowLayout {
        let natural_height = if self.layout_state.zen_mode {
            0.0
        } else {
            self.bottom_panel_height()
        };
        let bottom = if natural_height > 0.0 {
            self.layout_state
                .bottom_height
                .unwrap_or(natural_height)
                .min((size.height - layout::STATUS_BAR_HEIGHT - 80.0).max(0.0))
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
            let pane = self
                .groups
                .front_of(index)
                .and_then(|tab| self.panes.get(tab));
            if pane.is_none_or(|pane| pane.editor.buffer().is_empty()) {
                column.hide_gutter();
            }
            let policy = &self.settings_state.large_file_policy;
            if policy.disable_heavy_features
                && pane.is_some_and(|pane| {
                    let buffer = pane.editor.buffer();
                    policy
                        .classify_file(buffer.len().0 as u64, buffer.line_count())
                        .is_large()
                })
            {
                column.hide_minimap();
            }
        }
        self.write_the_layout_out(&layout);
        layout
    }

    /// The numbers the checks under `tools/` read, in JSON.
    ///
    /// They are the places of the parts of the window and the sizes of the
    /// things in it. A number that is written down twice — once in the editor
    /// and once in a check — is a number that goes wrong.
    pub(crate) fn the_numbers_of_the_layout(&self, layout: &WindowLayout) -> serde_json::Value {
        let mut numbers = layout.as_json();
        // The numbers that are not about the place of the parts of the window,
        // but about how big the things in it are. They are written down once
        // here as well, for the same reason: a number that is written down
        // twice goes wrong.
        if let Some(object) = numbers.as_object_mut() {
            object.insert(
                "sidebarTitleHeight".to_owned(),
                serde_json::Value::from(sidebar::TITLE_HEIGHT),
            );
            object.insert(
                "sidebarRowHeight".to_owned(),
                serde_json::Value::from(sidebar::ROW_HEIGHT),
            );
            object.insert(
                "lineHeight".to_owned(),
                serde_json::Value::from(self.settings_state.zoom.line_height()),
            );
            // The height of one activity on the bar of activities: the check
            // clicks on the second one, and it has to know where the second
            // one is.
            object.insert(
                "activityItemHeight".to_owned(),
                serde_json::Value::from(activity_bar::ITEM_HEIGHT),
            );
            // The space on the left of the path: the check clicks on the
            // first piece of the path, and it has to know where it starts.
            object.insert(
                "breadcrumbsPadding".to_owned(),
                serde_json::Value::from(breadcrumbs::PADDING),
            );
            // The shape of the window in words: the window checks can read
            // what the editor would tell a screen reader, and a check of the
            // accessibility does not have to know how the tree is made.
            let tree = self.accessibility_tree_for_layout(layout);
            object.insert(
                "accessibility".to_owned(),
                serde_json::json!({
                    "parts": tree.count(),
                    "text": tree.to_text(),
                }),
            );
        }
        numbers
    }

    /// The title of the section of the side bar that is on screen.
    ///
    /// The section of the files is the resource manager, unless a workspace is
    /// open: then the title is the name of the workspace, so that the person
    /// sees which project the files belong to.
    pub(crate) fn sidebar_title(&self) -> String {
        match (
            self.session_state.open_workspace.as_ref(),
            &self.layout_state.sidebar.section,
        ) {
            (Some(workspace), Section::Builtin(Activity::Files)) => workspace.name.clone(),
            (_, Section::Builtin(activity)) => {
                let key = match activity {
                    Activity::Files => "panel.activity.files",
                    Activity::Search => "panel.activity.search",
                    Activity::SourceControl => "panel.activity.source_control",
                    Activity::Debug => "panel.activity.debug",
                    Activity::Extensions => "panel.activity.extensions",
                    Activity::Problems => "panel.activity.problems",
                    Activity::Agent => "panel.activity.agent",
                };
                self.settings_state.translator.t(key).to_owned()
            }
            (_, section) => section.label().to_owned(),
        }
    }

    pub(crate) fn bottom_problem_rows(&self, panel: Rect) -> Vec<SideBarRow> {
        let rows = self.diagnostic_rows();
        let visible = (panel.size.height / sidebar::ROW_HEIGHT).floor() as usize;
        let offset = self
            .layout_state
            .problem_scroll
            .min(rows.len().saturating_sub(visible.max(1)));
        sidebar::list_rows(panel, rows.into_iter().skip(offset).collect())
    }

    /// The keys of the filter of the problems panel.
    ///
    /// The filter takes the keyboard only while it is being written in: a
    /// filter that took the keys of the editor would make the editor
    /// unusable.
    pub(crate) fn handle_problem_filter_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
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
                && !text.chars().any(char::is_control) =>
            {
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
        std::mem::swap(&mut self.ui, &mut other.ui);
        std::mem::swap(&mut self.panes, &mut other.panes);
        std::mem::swap(&mut self.groups, &mut other.groups);
        std::mem::swap(&mut self.tabs_state.tabs, &mut other.tabs);
        std::mem::swap(&mut self.layout_state.split_ratios, &mut other.split_ratios);
        std::mem::swap(
            &mut self.layout_state.sidebar_width,
            &mut other.sidebar_width,
        );
        std::mem::swap(&mut self.layout_state.agent_width, &mut other.agent_width);
        std::mem::swap(&mut self.layout_state.zen_mode, &mut other.zen_mode);
        std::mem::swap(
            &mut self.layout_state.centered_layout,
            &mut other.centered_layout,
        );
        std::mem::swap(
            &mut self.layout_state.bottom_height,
            &mut other.bottom_height,
        );
        std::mem::swap(&mut self.layout_state.bottom_tab, &mut other.bottom_tab);
        std::mem::swap(
            &mut self.layout_state.bottom_hidden,
            &mut other.bottom_hidden,
        );
        std::mem::swap(&mut self.find, &mut other.find);
    }

    /// The row under the pointer, in the tree of the Explorer.
    ///
    /// It says which row it is and whether that row is a folder: a file that
    /// is dropped on a folder goes into it, and a file that is dropped on
    /// another file goes into the folder of that file.
    pub(crate) fn the_row_under_the_pointer(&self, content: Rect) -> Option<(PathBuf, bool)> {
        let point = self.cursor?;
        if !content.contains(point)
            || self.layout_state.sidebar.section != Section::Builtin(Activity::Files)
        {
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
            && (self.layout_state.console_has_focus
                || (self.layout_state.bottom_tab.is_none() && self.debug_state.console.is_some()))
    }
}
