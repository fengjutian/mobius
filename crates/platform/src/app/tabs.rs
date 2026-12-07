// The tabs behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// The pane that is on screen.
    #[cfg(test)]
    pub(crate) fn pane_mut(&mut self) -> &mut EditorPane {
        &mut self.panes[front_tab(&self.groups)]
    }

    /// The view of the text on screen.
    pub fn view(&self) -> &EditorView {
        &self.panes[front_tab(&self.groups)].view
    }

    /// The view of the text on screen, for the callers that move it.
    pub fn view_mut(&mut self) -> &mut EditorView {
        &mut self.panes[front_tab(&self.groups)].view
    }

    /// The file that is open, if any.
    pub fn document(&self) -> Option<&Document> {
        self.panes[front_tab(&self.groups)].document.as_ref()
    }

    /// The file that is open, for the callers that change it.
    pub fn document_mut(&mut self) -> Option<&mut Document> {
        self.panes[front_tab(&self.groups)].document.as_mut()
    }

    /// Whether the file that is in front may be changed.
    ///
    /// A file that is too big for the editor to keep up with is opened
    /// read-only: it can be read and searched in, but not changed.
    pub(crate) fn the_front_file_is_read_only(&self) -> bool {
        self.panes[front_tab(&self.groups)].read_only
    }

    /// Opens a file as the text it is.
    ///
    /// The file of a workspace is not opened this way when it is opened as a
    /// workspace: the person who asks for the text of it wants to see the
    /// text, and not to open the workspace again.
    pub(crate) fn open_the_text_of_the_file(&mut self, path: &Path, preview: bool) -> bool {
        let before = self.tabs_state.tabs.len();
        let tab = self.tabs_state.tabs.open(path.to_path_buf(), shell::title_of(path));
        if self.pinned_paths.contains(path) {
            self.tabs_state.pinned_tabs.insert(tab);
        }
        // What kind of file was opened is written down when the person allows
        // it. **The name of the file is not**: the name says which project the
        // person works on, and that is not something the editor writes down
        // on its own.
        self.settings_state.telemetry.record(
            telemetry::Event::new("file.opened", telemetry::Kind::Usage).with(
                "kind",
                path.extension()
                    .and_then(|extension| extension.to_str())
                    .unwrap_or("none")
                    .to_owned(),
            ),
        );
        let index = self.tabs_state.tabs
            .index_of(tab)
            .expect("the tab was just opened, so it is in the list");
        if self.tabs_state.tabs.len() == before {
            if !preview {
                self.tabs_state.preview_tabs.remove(&tab);
            }
            // The file was already open.
            self.activate_tab(index);
            self.remember_the_file(path);
            return true;
        }

        let opened = match self.workspace.open(path) {
            Ok(document) => document,
            Err(error) => {
                self.status = Some(format!("打不开 {}：{error}", path.display()));
                self.tabs_state.tabs.close(tab);
                return false;
            }
        };
        let language = self.the_language_of(opened.path());
        // A file that is not written in UTF-8 says so: the person has to know
        // that the text they see is not the text the bytes spell out.
        let encoding = opened.encoding();
        let mut pane = EditorPane::opened(tab, opened, language);
        // The queries of the extensions are added to the ones of the
        // language: an extension colours more of the language.
        let queries = self.the_queries_of(language);
        pane.set_language_with_queries(language, &queries);
        // A file that is too big is opened read-only, and the language server
        // is not started for it: the server would walk the whole of it.
        let classification = self.settings_state.large_file_policy.classify_file(
            pane.editor.buffer().len().0 as u64,
            pane.editor.buffer().line_count(),
        );
        pane.read_only = self.settings_state.large_file_policy.is_read_only(&classification);
        if !self.settings_state.large_file_policy.allows_language_server(&classification) {
            self.status = Some(format!(
                "{} 太大，只读打开：语言服务器没有接管它",
                path.display()
            ));
        } else if encoding != codeweaver_workspace::Encoding::Utf8 {
            self.status = Some(format!(
                "{} 是用 {} 写的：保存时还是用这个编码",
                path.display(),
                encoding.name()
            ));
        }
        // The file is watched, so a change behind the editor's back is
        // noticed instead of being overwritten.
        if let Some(document) = pane.document.as_ref() {
            self.detector.watch(document.path(), document.fingerprint());
        }
        self.panes.push(pane);
        // The file is opened in the column that has the keyboard: a column
        // has its own tabs, and the tabs of one column are not the tabs of
        // the other.
        self.groups.add(index);
        let previous = if preview {
            self.groups.tabs_of(self.groups.active()).iter().copied()
                .find(|other| self.tabs_state.preview_tabs.contains(&self.panes[*other].tab))
        } else {
            None
        };
        // The path above the text is the path of the file that was just
        // opened.
        self.refresh_crumbs_of(index);
        // The file that is opened is drawn at the size the window has.
        self.apply_the_zoom();
        // The breakpoints of the file follow its text again: the anchors of
        // the closed file died with its buffer.
        self.track_the_breakpoints_of_the_pane(self.panes.len() - 1);
        self.show_tree_of(path);
        self.activate_tab(index);
        // The branch of the repository the file belongs to is read again:
        // the file may be in another repository than the one before it.
        if let Some(root) = git::repository_root(path) {
            self.remember_the_branch(&root);
        } else {
            self.git_state.current_branch = None;
        }
        if preview {
            self.tabs_state.preview_tabs.insert(tab);
            if let Some(previous) = previous {
                if !self.panes[previous].is_dirty() {
                    self.close_tab(previous);
                } else {
                    self.tabs_state.preview_tabs.remove(&self.panes[previous].tab);
                }
            }
        }
        // The file is one of the files that were opened lately: the quick
        // open puts it first the next time it is opened with nothing written.
        self.remember_the_file(path);
        self.save_session();
        true
    }

    /// Brings a tab to the front.
    pub(crate) fn activate_tab(&mut self, index: usize) {
        if index >= self.panes.len() {
            return;
        }
        let column = self.groups.column_of(index);
        if column == Some(self.groups.active())
            && self.groups.front() == Some(index)
            && self.tabs_state.tabs.active_index() == Some(index)
        {
            return;
        }
        // The tab belongs to a column: it comes to the front there, and that
        // column becomes the one that has the keyboard.
        self.groups.focus(index);
        self.tabs_state.tabs.activate_index(index);
        // The language server is told about the document that is now on
        // screen; it knows nothing about the ones that were closed.
        self.tell_server_about_the_new_document();
        // The change waiting for the user is the one about the file that is
        // now in front.
        self.note_new_diff();
        self.save_session();
    }

    /// Opens a column to the right of the active one.
    ///
    /// The new column shows a file of its own: a column has its own tabs,
    /// and the tabs of one column are not the tabs of the other. The column
    /// that opens becomes the one that has the keyboard.
    ///
    /// The new column takes the second half of the place the active column
    /// had: the active column keeps the first half and stays where it was.
    pub(crate) fn split_right(&mut self) {
        self.split_the_window(Axis::Side);
    }

    /// Opens a column **under** the active one.
    ///
    /// The column that opens has its own strip of tabs, its own line numbers
    /// and its own text: it is an editor of its own, under the other one.
    pub(crate) fn split_down(&mut self) {
        self.split_the_window(Axis::Stacked);
    }

    /// Moves the tab of the active column into the column next to it.
    ///
    /// The column the tab goes to is the one next to the active one: the one
    /// to the right, or the one to the left when there is none to the right.
    /// A window with one column has nowhere to put the tab, and says so.
    ///
    /// The tab goes to the end of the other column: the person who moves it
    /// wants to see it, and the tab that is in front is the one that was
    /// there before.
    pub(crate) fn move_the_tab_to_the_next_column(&mut self, to_the_right: bool) {
        let tab = front_tab(&self.groups);
        let Some(source) = self.groups.column_of(tab) else {
            return;
        };
        let count = self.groups.len();
        if count < 2 {
            self.status = Some("窗口只有一栏，标签页没有地方可去".to_owned());
            return;
        }
        let destination = if to_the_right {
            (source + 1) % count
        } else {
            (source + count - 1) % count
        };
        if self.groups.move_tab(tab, destination, None) {
            self.status = Some(format!("标签页移到了第 {} 栏", destination + 1));
            self.save_session();
        }
    }

    /// Divides the active column in two, and opens a file of its own in the
    /// new one.
    pub(crate) fn split_the_window(&mut self, axis: Axis) {
        self.layout_state.split_ratios.clear();
        let tab = self.tabs_state.tabs.open_scratch("untitled");
        let index = self.tabs_state.tabs.len() - 1;
        self.panes.push(EditorPane::scratch(tab, None));
        match axis {
            Axis::Side => self.groups.split(index),
            Axis::Stacked => self.groups.split_down(index),
        };
        // The path above the text is the path of the file that was just
        // opened.
        self.refresh_crumbs_of(index);
        // The file that is opened is drawn at the size the window has.
        self.apply_the_zoom();
        self.status = Some(match axis {
            Axis::Side => format!("窗口分成了 {} 栏", self.groups.len()),
            Axis::Stacked => format!("窗口上下分成了两块（{} 栏）", self.groups.len()),
        });
        self.save_session();
    }

    /// The shape of the window right now.
    ///
    /// A tab that shows a buffer with no name cannot be put back — there is
    /// no file to open — so it is left out, and the places in the columns are
    /// renumbered around it.
    pub fn session(&self) -> Session {
        let mut places: Vec<Option<usize>> = vec![None; self.panes.len()];
        let mut files = Vec::new();
        for (index, pane) in self.panes.iter().enumerate() {
            if let Some(document) = pane.document.as_ref() {
                places[index] = Some(files.len());
                // The place inside the file is part of the session: the
                // person comes back to the line they were reading, not to
                // the top of the file.
                files.push(session::OpenFile {
                    path: document.path().to_string_lossy().to_string(),
                    caret: Some(pane.editor.caret().0 as u64),
                    scroll: Some(pane.view.view.first_line as u64),
                });
            }
        }
        let mut columns = Vec::new();
        let mut kept: Vec<bool> = Vec::new();
        let mut active = 0;
        for column in 0..self.groups.len() {
            let tabs: Vec<usize> = self
                .groups
                .tabs_of(column)
                .iter()
                .filter_map(|tab| places.get(*tab).copied().flatten())
                .collect();
            if tabs.is_empty() {
                // A column that shows nothing is not put back. The shape
                // leaves it out too, and its brother takes its place.
                kept.push(false);
                continue;
            }
            kept.push(true);
            let front = self
                .groups
                .front_of(column)
                .and_then(|tab| places.get(tab).copied().flatten())
                .and_then(|file| tabs.iter().position(|tab| *tab == file))
                .unwrap_or(0);
            if column == self.groups.active() {
                active = columns.len();
            }
            columns.push(session::Column { tabs, front });
        }
        let shape = self.groups.shape().pruned(&kept);
        let workspace = self.session_state.open_workspace
            .as_ref()
            .map(|workspace| workspace.path.to_string_lossy().to_string());
        Session {
            workspace,
            files,
            columns,
            active,
            shape,
            // The folders that were open in the tree are part of the
            // session: the window is put back the way it was left.
            expanded: self
                .explorer_state
                .expanded_paths
                .iter()
                .map(|path| path.to_string_lossy().to_string())
                .collect(),
        }
    }

    /// Puts the window back the way a session says.
    ///
    /// The files that are there are opened in the order of the tab strip; the
    /// ones that are gone are skipped and named. Returns what could not be
    /// put back.
    pub fn resume(&mut self, session: &Session) -> Vec<String> {
        let mut notes = Vec::new();
        // The folders that were open are put back with the tree. The tree is
        // made when the workspace is opened, which happens below.
        self.explorer_state.expanded_paths = session
            .expanded
            .iter()
            .map(PathBuf::from)
            .collect();
        if let Some(path) = &session.workspace {
            let path = PathBuf::from(path);
            if path.is_file() {
                self.open_the_workspace(&path);
            } else {
                notes.push(format!("会话里的工作区 {} 不在了", path.display()));
            }
        }
        // The editor starts on an empty tab. A window that is being put back
        // does not need it: the files take its place.
        self.drop_the_empty_start();
        let mut places: Vec<Option<usize>> = Vec::new();
        // The files of a window that is put back are not files that were
        // opened now: they do not go to the front of the files that were
        // opened lately.
        self.session_state.restoring_window = true;
        for file in &session.files {
            let path = PathBuf::from(&file.path);
            if !path.is_file() {
                notes.push(format!("会话里的 {} 不在了", path.display()));
                places.push(None);
                continue;
            }
            let before = self.tabs_state.tabs.len();
            self.open_file(&path);
            if self.tabs_state.tabs.len() == before {
                // The file was already open before the session asked for it:
                // its place is the tab that is already there.
                let place = self.tabs_state.tabs
                    .tabs()
                    .iter()
                    .position(|tab| tab.path.as_deref() == Some(path.as_path()));
                places.push(place);
            } else {
                places.push(Some(self.tabs_state.tabs.len() - 1));
            }
            // The caret and the first line of the file are put back as soon
            // as the file is open: the lines are the same lines the text on
            // disk has, and the pane is the one the tab was just made for.
            if let Some(place) = places.last().copied().flatten() {
                self.restore_the_reading_place(place, file);
            }
        }
        self.session_state.restoring_window = false;
        if !session.columns.is_empty() {
            let mut columns = Vec::new();
            for column in &session.columns {
                let mut tabs = Vec::new();
                let mut front = 0;
                for (place, file) in column.tabs.iter().enumerate() {
                    let Some(Some(tab)) = places.get(*file).copied() else {
                        continue;
                    };
                    if place == column.front {
                        front = tabs.len();
                    }
                    tabs.push(tab);
                }
                if tabs.is_empty() {
                    continue;
                }
                columns.push((tabs, front));
            }
            if !columns.is_empty() {
                // The shape says which column was beside which, and which one
                // was under which. A session that says nothing about it is put
                // back as a row of columns.
                self.groups = match session.shape.clone() {
                    Some(shape) => Groups::from_shape(shape, &columns, session.active),
                    None => Groups::from_columns(&columns, session.active),
                };
            }
        }
        if self.panes.is_empty() {
            // A session with a workspace and no file still needs something to
            // type into.
            let tab = self.tabs_state.tabs.open_scratch("untitled");
            self.panes.push(EditorPane::scratch(tab, None));
            self.groups = Groups::new();
            self.groups.add(0);
        } else if let Some(front) = self.groups.front() {
            self.activate_tab(front);
        }
        self.save_session();
        notes
    }

    /// Drops the empty tab the editor starts on, when it is the only one.
    ///
    /// A window that is being put back does not need the tab it was born
    /// with: it would sit in front of every file of the session.
    pub(crate) fn drop_the_empty_start(&mut self) {
        if self.tabs_state.tabs.len() != 1 || self.panes.len() != 1 {
            return;
        }
        if self.panes[0].document.is_some() || self.panes[0].is_dirty() {
            return;
        }
        let tab = self.tabs_state.tabs.tabs()[0].id;
        self.panes.clear();
        self.tabs_state.tabs.close(tab);
        self.groups = Groups::new();
    }

    /// Ends the box of text, if there is one.
    ///
    /// The box is over when the keys that made it are let go: what is left is
    /// a plain selection on every line of the box.
    pub(crate) fn end_the_column_selection(&mut self) {
        self.panes[front_tab(&self.groups)].column = None;
    }

    /// Closes a tab.
    pub(crate) fn close_tab(&mut self, index: usize) {
        if index >= self.panes.len() {
            return;
        }
        let tab = self.tabs_state.tabs.tabs()[index].id;
        self.tabs_state.pinned_tabs.remove(&tab);
        let preview = self.tabs_state.preview_tabs.remove(&tab);
        if let Some(document) = self.panes[index].document.as_ref() {
            if !preview {
                self.tabs_state.closed_tabs.push(document.path().to_path_buf());
            }
            if self.tabs_state.closed_tabs.len() > 32 {
                self.tabs_state.closed_tabs.remove(0);
            }
            self.detector.forget(document.path());
        }
        self.panes.remove(index);
        self.tabs_state.tabs.close(tab);
        // The column the tab was in loses it. A column that has no tabs left
        // goes away with it, unless it is the only column there is.
        let columns = self.groups.len();
        self.groups.remove(index);
        if self.groups.len() != columns {
            self.layout_state.split_ratios.clear();
        }

        if self.panes.is_empty() {
            self.layout_state.split_ratios.clear();
            // The last tab was closed: an empty editor takes its place, so
            // there is always something to type into.
            let tab = self.tabs_state.tabs.open_scratch("untitled");
            self.panes.push(EditorPane::scratch(tab, None));
            self.groups = Groups::new();
            self.groups.add(0);
            self.save_session();
            return;
        }
        // The tab in front of the active column is the one that is on screen.
        if let Some(front) = self.groups.front() {
            self.tabs_state.tabs.activate_index(front);
        }
        self.save_session();
    }

    /// Closes the tab with the given id, wherever it is.
    pub(crate) fn close_tab_by_id(&mut self, tab: TabId) {
        if let Some(index) = self.tabs_state.tabs.index_of(tab) {
            self.close_tab(index);
        }
        // A tab that is closed is not watched any more: the editor that
        // waits a while before it saves has nothing to wait for.
        self.settings_state.auto_save_timer.forget(tab);
    }

    pub(crate) fn reopen_closed_tab(&mut self) {
        if let Some(path) = self.tabs_state.closed_tabs.pop() {
            if !self.open_file(&path) {
                self.tabs_state.closed_tabs.push(path);
            }
        } else {
            self.status = Some("没有可恢复的标签页".to_owned());
        }
    }

    pub(crate) fn save_all_tabs(&mut self) {
        self.sync_dirty_flags();
        let dirty: Vec<_> = self.tabs_state.tabs.tabs().iter().filter(|tab| tab.dirty).map(|tab| tab.id).collect();
        for tab in dirty {
            self.save_tab(tab);
            if self.tabs_state.tabs.index_of(tab).is_some_and(|index| self.panes[index].is_dirty()) {
                return;
            }
        }
        self.status = Some("所有文件已保存".to_owned());
    }

    pub(crate) fn close_tabs_in_bulk(&mut self, saved_only: bool) {
        self.sync_dirty_flags();
        let clean: Vec<_> = self.tabs_state.tabs.tabs().iter()
            .filter(|tab| !tab.dirty && (!saved_only || !self.tabs_state.pinned_tabs.contains(&tab.id)))
            .map(|tab| tab.id).collect();
        if !saved_only && let Some(index) = self.tabs_state.tabs.tabs().iter().position(|tab| tab.dirty) {
            self.tabs_state.closing_all_tabs = true;
            self.request_close(index);
            return;
        }
        self.tabs_state.closing_all_tabs = false;
        for tab in clean {
            self.close_tab_by_id(tab);
        }
    }

    /// The first tab whose changes are not on disk.
    pub(crate) fn the_first_dirty_tab(&self) -> Option<TabId> {
        self.tabs_state.tabs
            .tabs()
            .iter()
            .enumerate()
            .find(|(index, _)| {
                self.panes
                    .get(*index)
                    .is_some_and(|pane| pane.is_dirty())
            })
            .map(|(_, tab)| tab.id)
    }

    /// Brings the dirty flags of the tabs up to date.
    pub(crate) fn sync_dirty_flags(&mut self) {
        for index in 0..self.panes.len() {
            let Some(tab) = self.tabs_state.tabs.tabs().get(index) else {
                continue;
            };
            let id = tab.id;
            let dirty = self.panes[index].is_dirty();
            if dirty {
                self.tabs_state.preview_tabs.remove(&id);
            }
            if tab.dirty != dirty {
                self.tabs_state.tabs.mark_dirty(id, dirty);
            }
        }
        self.remember_what_the_editor_is_doing();
    }

    /// Saves the files that have changes in them, without being asked.
    ///
    /// The files are saved the way a file is saved by hand: a file that
    /// changed on disk behind the editor's back is not overwritten, and the
    /// person is asked about it instead.
    pub(crate) fn save_the_dirty_ones(&mut self, why: &str) -> bool {
        self.sync_dirty_flags();
        let dirty: Vec<_> = self.tabs_state.tabs
            .tabs()
            .iter()
            .filter(|tab| tab.dirty)
            .map(|tab| tab.id)
            .collect();
        let mut saved = 0;
        for tab in dirty {
            let Some(index) = self.tabs_state.tabs.index_of(tab) else {
                continue;
            };
            // A tab that has no file behind it has nothing to be written
            // to: it waits for the person to say where it goes.
            if self.panes[index].document.is_none() {
                continue;
            }
            self.save_tab(tab);
            if self.panes[index].is_dirty() {
                // The file was not written. Saying it again does not help:
                // the status bar has already said what went wrong.
                break;
            }
            saved += 1;
        }
        if saved > 0 {
            self.status = Some(format!("自动保存（{why}）：{saved} 个文件"));
        }
        saved > 0
    }

    /// The place of a file that is open, if it is open.
    pub(crate) fn index_of_the_file(&self, path: &Path) -> Option<usize> {
        self.tabs_state.tabs
            .tabs()
            .iter()
            .position(|tab| tab.path.as_ref().is_some_and(|open| open == path))
    }

    /// Opens a fresh, unnamed text document from the welcome page.
    pub(crate) fn open_new_file(&mut self) {
        let tab = self.tabs_state.tabs.open_scratch("untitled");
        let index = self.tabs_state.tabs.len() - 1;
        self.panes.push(EditorPane::scratch(tab, None));
        self.groups.add(index);
        self.activate_tab(index);
    }

    /// The place of the page of that kind, if it is open.
    pub(crate) fn page_tab(&self, kind: TabKind) -> Option<usize> {
        self.tabs_state.tabs.tabs().iter().position(|tab| tab.kind == kind)
    }

    /// The kind of page the tab in front is, when it is a page.
    pub(crate) fn page_in_front(&self) -> Option<TabKind> {
        let front = front_tab(&self.groups);
        self.tabs_state.tabs.tabs().get(front).map(|tab| tab.kind)
    }

    /// Brings the tab that was clicked to the front.
    ///
    /// The tab belongs to the column it was clicked in: a column has its own
    /// tabs, and the one that is clicked comes to the front of its own
    /// column. That column becomes the one that has the keyboard.
    pub(crate) fn press_tab_bar(&mut self, point: Point, column: usize, layout: &WindowLayout) {
        let Some(strip) = self.tab_strip(column, layout) else { return; };
        self.tabs_state.tab_drag = if strip.hit_close(point).is_none() {
            strip.hit(point).map(|tab| (tab, point))
        } else {
            None
        };
        self.activate_tab_at(point, &strip);
    }

    pub(crate) fn display_tabs(&self, column: usize) -> Vec<(Tab, bool)> {
        let mut tabs = tabs_of_a_column(&self.tabs_state.tabs, &self.groups, column);
        for (tab, _) in &mut tabs {
            if self.tabs_state.pinned_tabs.contains(&tab.id) {
                tab.title.insert_str(0, "固定 · ");
            } else if self.tabs_state.preview_tabs.contains(&tab.id) {
                tab.title.insert_str(0, "预览 · ");
            }
        }
        tabs
    }

    pub(crate) fn tab_strip(&mut self, column: usize, layout: &WindowLayout) -> Option<shell::TabStrip> {
        let place = layout.columns.get(column)?;
        let tabs = self.display_tabs(column);
        let renderer = self.renderer.as_mut()?;
        let mut measurer = RendererMeasurer::new(renderer, TextFamily::SansSerif);
        let active = front_of_a_column(&self.groups, column);
        Some(shell::TabStrip::layout(&tabs, active, place.tab_bar, &mut measurer))
    }

    pub(crate) fn finish_tab_drag(&mut self, scale_factor: f64) {
        let Some((tab, start)) = self.tabs_state.tab_drag.take() else { return; };
        let Some(point) = self.cursor else { return; };
        if (point.x - start.x).hypot(point.y - start.y) < 5.0 {
            return;
        }
        let layout = self.window_layout(self.window_size(scale_factor));
        let Some(column) = layout.columns.iter().position(|place| place.tab_bar.contains(point)) else { return; };
        let Some(strip) = self.tab_strip(column, &layout) else { return; };
        let before = strip.items.iter().find(|item| point.x < item.rect.origin.x + item.rect.size.width * 0.5)
            .and_then(|item| self.tabs_state.tabs.index_of(item.id));
        let columns = self.groups.len();
        if let Some(index) = self.tabs_state.tabs.index_of(tab)
            && self.groups.move_tab(index, column, before)
        {
            if self.groups.len() != columns {
                self.layout_state.split_ratios.clear();
            }
            self.tabs_state.preview_tabs.remove(&tab);
            self.activate_tab(index);
            self.save_session();
        }
    }

    /// Brings the tab under the point to the front.
    pub(crate) fn activate_tab_at(&mut self, point: Point, strip: &shell::TabStrip) {
        // The close button is checked first: a click on it says "close this
        // one", not "show me this one".
        if let Some(id) = strip.hit_close(point)
            && let Some(index) = self.tabs_state.tabs.index_of(id)
        {
            self.request_close(index);
            return;
        }
        if let Some(id) = strip.hit(point)
            && let Some(index) = self.tabs_state.tabs.index_of(id)
        {
            self.activate_tab(index);
        }
    }

    /// Jumps to the place of the path that was clicked.
    ///
    /// A folder of the path is a folder of files: the tree of files goes to
    /// that folder, so that the person can see what is in it. The file
    /// itself is the file that is open already, so it only says so.
    pub(crate) fn press_breadcrumbs(&mut self, point: Point, column: usize, layout: &WindowLayout) {
        let strip = {
            let Some(renderer) = self.renderer.as_mut() else {
                return;
            };
            let Some(place) = layout.columns.get(column) else {
                return;
            };
            let Some(tab) = self.groups.front_of(column) else {
                return;
            };
            let mut measurer = RendererMeasurer::new(renderer, TextFamily::SansSerif);
            breadcrumbs::strip(place.breadcrumbs, &self.panes[tab].crumbs, &mut measurer)
        };
        self.go_to_the_place_of_the_path(&strip, point);
    }

    /// The path of the file that is open, as the agent names it.
    pub(crate) fn open_path(&self) -> Option<String> {
        self.panes
            .get(front_tab(&self.groups))
            .and_then(|pane| pane.document.as_ref())
            .map(|document| document.display_path())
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
        let mut measurer = RendererMeasurer::new(renderer, TextFamily::Monospace);
        let pane = &mut self.panes[front_tab(&self.groups)];
        pane.view.layout(
            pane.editor.buffer(),
            body.size.width,
            body.size.height,
            &mut measurer,
        );
    }

    /// Tells the language server what the text looks like now.
    ///
    /// The server is told about every edit, so its answers are about the text
    /// that is on screen and not about the text as the file was opened.
    pub(crate) fn tell_server_about_the_change(&mut self) {
        let active = front_tab(&self.groups);
        self.tell_server_about_the_change_of(active);
    }

    /// The column a click is in, and which gets the keyboard.
    ///
    /// A click in a column is a click in that column: the keyboard goes
    /// there, because that is what the person means.
    pub(crate) fn column_of_the_click(&mut self, cursor: Point, layout: &WindowLayout) -> Option<usize> {
        let column = layout.column_at(cursor)?;
        self.groups.activate(column);
        Some(column)
    }

    /// Opens a context menu when the pointer is over an editor tab.
    pub(crate) fn press_tab_context_menu(&mut self, scale_factor: f64) -> bool {
        let Some(cursor) = self.cursor else { return false; };
        let size = self.window_size(scale_factor);
        let layout = self.window_layout(size);
        let Some(column) = layout.columns.iter().position(|place| place.tab_bar.contains(cursor)) else {
            self.tabs_state.tab_menu = None;
            return false;
        };
        let Some(strip) = self.tab_strip(column, &layout) else { return false; };
        let Some(tab) = strip.hit(cursor) else { return false; };
        self.tabs_state.tab_menu = Some(TabMenu::new(tab, column, cursor));
        self.explorer_state.explorer_menu = None;
        true
    }

    pub(crate) fn run_tab_menu_action(&mut self, menu: &TabMenu, action: TabMenuAction) {
        let Some(target) = self.tabs_state.tabs.index_of(menu.tab) else { return; };
        if action == TabMenuAction::TogglePinned {
            self.tabs_state.preview_tabs.remove(&menu.tab);
            if !self.tabs_state.pinned_tabs.remove(&menu.tab) {
                self.tabs_state.pinned_tabs.insert(menu.tab);
            }
            if let Some(path) = self.tabs_state.tabs.tab(menu.tab).and_then(|tab| tab.path.clone()) {
                if self.tabs_state.pinned_tabs.contains(&menu.tab) {
                    self.pinned_paths.insert(path);
                } else {
                    self.pinned_paths.remove(&path);
                }
            }
            self.save_session();
            return;
        }
        if action == TabMenuAction::KeepPreview {
            self.tabs_state.preview_tabs.remove(&menu.tab);
            return;
        }
        if action == TabMenuAction::Close {
            self.request_close(target);
            return;
        }
        let held = self.groups.tabs_of(menu.column);
        let Some(place) = held.iter().position(|index| *index == target) else { return; };
        let candidates: Vec<TabId> = held.iter().enumerate().filter_map(|(index, tab)| {
            let close = match action {
                TabMenuAction::CloseOthers => index != place,
                TabMenuAction::CloseRight => index > place,
                _ => false,
            };
            let id = self.tabs_state.tabs.tabs().get(*tab)?.id;
            (close && !self.tabs_state.pinned_tabs.contains(&id)).then_some(id)
        }).collect();
        self.sync_dirty_flags();
        if let Some(dirty) = candidates.iter().find(|id| self.tabs_state.tabs.tab(**id).is_some_and(|tab| tab.dirty)) {
            self.status = Some("有未保存的标签页，请先确认是否保存".to_owned());
            if let Some(index) = self.tabs_state.tabs.index_of(*dirty) { self.request_close(index); }
            return;
        }
        for tab in candidates { self.close_tab_by_id(tab); }
    }

    pub(crate) fn handle_tab_menu_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        let Some(mut menu) = self.tabs_state.tab_menu.take() else { return false; };
        match key {
            Key::Named(NamedKey::Escape) => {}
            Key::Named(NamedKey::ArrowDown) => { menu.select_next(); self.tabs_state.tab_menu = Some(menu); }
            Key::Named(NamedKey::ArrowUp) => { menu.select_previous(); self.tabs_state.tab_menu = Some(menu); }
            Key::Named(NamedKey::Enter) => {
                let action = menu.selected();
                self.run_tab_menu_action(&menu, action);
            }
            _ => self.tabs_state.tab_menu = Some(menu),
        }
        true
    }

    /// Scrolls the body by a number of lines.
    pub(crate) fn scroll_body(&mut self, lines: isize) {
        let total_lines = self.panes[front_tab(&self.groups)].editor.buffer().line_count();
        self.panes[front_tab(&self.groups)].view.scroll(lines, total_lines);
    }

    pub(crate) fn visible_bottom_tab(&self) -> Option<BottomTab> {
        if self.layout_state.bottom_hidden {
            return None;
        }
        self.layout_state.bottom_tab.or_else(|| {
            if self.debug_state.console.is_some() || (self.debug_state.debug.is_some() && !self.tasks_state.task_panel) {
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

    /// The status line: the open file, whether it changed, and the last
    /// message.
    ///
    /// Only the tests read it back: the window draws the status line instead
    /// of asking for the string.
    #[allow(dead_code)]
    pub(crate) fn status_line(&self) -> String {
        let mut status = match self.panes[front_tab(&self.groups)].document.as_ref() {
            Some(document) => {
                let dirty = if document.is_dirty(&self.panes[front_tab(&self.groups)].editor.text()) {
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
        if self.panes[front_tab(&self.groups)].errors > 0 || self.panes[front_tab(&self.groups)].warnings > 0 {
            status.push_str(&format!("  ·  ✕ {}  ⚠ {}", self.panes[front_tab(&self.groups)].errors, self.panes[front_tab(&self.groups)].warnings));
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
            columns.push(ColumnData {
                tab,
                tabs,
                active,
                breakpoints,
                kind,
            });
        }
        columns
    }

    /// The name of a language, for the status bar.
    pub(crate) fn language_of_the_open_file(&self) -> &'static str {
        let pane = &self.panes[front_tab(&self.groups)];
        let language = pane
            .document
            .as_ref()
            .and_then(|document| self.the_language_of(document.path()));
        language_label(language)
    }

    /// Whether the file that is on screen is one the project keeps out.
    pub(crate) fn the_front_file_is_kept_out(&self) -> bool {
        let front = front_tab(&self.groups);
        self.panes.get(front).is_some_and(|pane| pane.kept_out)
    }

    /// The root of the repository the editor is in.
    pub(crate) fn the_root_of_the_repository(&self) -> Option<std::path::PathBuf> {
        let front = front_tab(&self.groups);
        let path = self
            .panes
            .get(front)
            .and_then(|pane| pane.document.as_ref())
            .map(|document| document.path().to_path_buf())?;
        git::repository_root(&path)
    }

    /// The root of the repository of the file that is open.
    pub(crate) fn the_repository_of_the_open_file(&self) -> Option<PathBuf> {
        let path = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())?;
        git::repository_root(&path)
    }

    /// The address of the file that is on screen.
    pub(crate) fn uri_of_the_open_file(&self) -> Option<String> {        self.uri_of_a_pane(front_tab(&self.groups))
    }

    /// What the adapter is to be told when the program starts.
    ///
    /// The configurations of the project are read from
    /// `.vscode/launch.json`; the first one is used. A file that cannot be
    /// read is **said out loud** rather than silently replaced by the file
    /// that is open: a person who wrote a configuration wants to know that it
    /// did not take.
    pub(crate) fn the_launch_request(
        &self,
    ) -> Result<(codeweaver_dap::protocol::LaunchRequest, String, Vec<String>), String> {
        let pane = &self.panes[front_tab(&self.groups)];
        let Some(path) = pane
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            return Err("这个文件不属于任何工程，没有可以调试的程序".to_owned());
        };
        let Some(root) = self.the_root_of_the_project() else {
            return Err("找不到工程的根目录，读不到 launch.json".to_owned());
        };
        if let Some(loaded) = launch::load(&root) {
            if let Some(configuration) = loaded.configurations.first() {
                let request = configuration.request(&path, &root);
                return Ok((request, configuration.name.clone(), loaded.errors.clone()));
            }
            if !loaded.errors.is_empty() {
                return Err(loaded.errors.join("；"));
            }
            return Err(format!(
                "{} 里没有可以启动的配置",
                launch::path_in(&root).display()
            ));
        }
        // No launch.json: the file that is open, started in its own folder.
        let mut request = codeweaver_dap::protocol::LaunchRequest::new(debug::path_for_the_adapter(&path));
        if let Some(folder) = path.parent() {
            request.cwd = Some(debug::path_for_the_adapter(folder));
        }
        Ok((request, "当前文件".to_owned(), Vec::new()))
    }

    /// Starts one configuration of `launch.json`.
    pub(crate) fn start_the_configuration(&mut self, configuration: launch::Configuration) {
        let Some(root) = self.the_root_of_the_project() else {
            self.status = Some("还没有工程，读不到 launch.json".to_owned());
            return;
        };
        let Some(loaded) = launch::load(&root) else {
            self.status = Some(format!("{} 不在了", launch::path_in(&root).display()));
            return;
        };
        let Some(path) = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            self.status = Some("这个文件不属于任何工程，没有可以调试的程序".to_owned());
            return;
        };
        let request = configuration.request(&path, &root);
        let name = configuration.name.clone();
        self.begin_debugging(request, &name, loaded.errors);
    }

    /// Handles a click while a menu of the bar is open.
    ///
    /// A click on one of the things of the menu runs that thing, a click on
    /// another title opens that menu, and a click anywhere else closes the
    /// menu. The click is eaten either way: it did not belong to the
    /// document.
    pub(crate) fn press_app_menu(&mut self, cursor: Point, layout: &WindowLayout, viewport: Rect) {
        let Some(menu) = self.tabs_state.app_menu.as_ref() else {
            return;
        };
        let mut fallback = codeweaver_ui::MonospaceMeasurer::new(8.0);
        let mut shaped = self.renderer.as_mut()
            .map(|renderer| RendererMeasurer::new(renderer, TextFamily::SansSerif));
        let measurer: &mut dyn codeweaver_ui::TextMeasurer = match shaped.as_mut() {
            Some(shaped) => shaped,
            None => &mut fallback,
        };
        match menu_bar::hit(layout.menu_bar, menu, cursor, viewport, measurer) {
            menu_bar::Hit::Entry(index) => {
                let command = menu.items().get(index).and_then(|item| item.command);
                self.tabs_state.app_menu = None;
                if let Some(id) = command {
                    self.run_named_command(id);
                }
            }
            menu_bar::Hit::Separator => {}
            menu_bar::Hit::Outside => {
                match menu_bar::index_at(layout.menu_bar, cursor, measurer) {
                    Some(index) => self.open_app_menu(index),
                    None => self.tabs_state.app_menu = None,
                }
            }
        }
    }

    /// Opens the menu of the bar with that number.
    ///
    /// The menu holds the commands of the editor: what is written next to a
    /// thing is the key that runs it, and a thing that cannot be used now is
    /// written dim. Clicking the title of the menu that is open closes it.
    pub(crate) fn open_app_menu(&mut self, menu: usize) {
        if self.tabs_state.app_menu
            .as_ref()
            .is_some_and(|state| state.index() == menu)
        {
            self.tabs_state.app_menu = None;
            return;
        }
        // Only one thing at a time: the panel that lists the commands gives
        // up its place.
        self.search_state.palette = None;
        self.take_the_keyboard_from_the_terminal();
        let context = self.command_context();
        let state = MenuState::open(menu, &self.commands, &context);
        self.tabs_state.app_menu = Some(state);
    }

    /// Handles the keys of the menu of the bar that is open.
    ///
    /// While the menu is open it takes every key: what is typed then is not
    /// typed into the document.
    pub(crate) fn handle_app_menu_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        let Some(mut menu) = self.tabs_state.app_menu.take() else {
            return false;
        };
        match key {
            Key::Named(NamedKey::Escape) => {}
            Key::Named(NamedKey::ArrowDown) => {
                menu.select_next();
                self.tabs_state.app_menu = Some(menu);
            }
            Key::Named(NamedKey::ArrowUp) => {
                menu.select_previous();
                self.tabs_state.app_menu = Some(menu);
            }
            Key::Named(NamedKey::Enter) => {
                let command = menu.selected_command();
                self.tabs_state.app_menu = None;
                if let Some(id) = command {
                    self.run_named_command(id);
                }
            }
            _ => self.tabs_state.app_menu = Some(menu),
        }
        true
    }

    /// Wraps the text that is selected in a block of comments, or takes it
    /// out.
    pub(crate) fn toggle_the_block_comment(&mut self) {
        let pane = &self.panes[front_tab(&self.groups)];
        let Some(path) = pane.document.as_ref().map(|document| document.path()) else {
            self.status = Some("这个标签还没有文件".to_owned());
            return;
        };
        let Some(language) = self.the_language_of(path) else {
            self.status = Some("这个文件没有语言，编辑器不知道它的注释怎么写".to_owned());
            return;
        };
        let Some((start, end)) = language.block_comment() else {
            self.status = Some(format!("{} 没有块注释", language.name()));
            return;
        };
        let tab = front_tab(&self.groups);
        if let Err(error) = self.panes[tab].editor.toggle_block_comment(start, end) {
            self.status = Some(format!("注释没有成功：{error}"));
        }
    }

    /// The token that starts a comment of a line in the file in front.
    ///
    /// `None` when the editor does not know how the comments of that
    /// language are written: it says so instead of guessing.
    pub(crate) fn the_comment_token_of_the_front_file(&self) -> Option<&'static str> {
        let pane = &self.panes[front_tab(&self.groups)];
        let path = pane.document.as_ref()?.path();
        let language = self.the_language_of(path)?;
        let token = language.line_comment()?;
        if token.is_empty() {
            return None;
        }
        Some(token)
    }
}