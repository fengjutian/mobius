// The tabs behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// Keeps ui-kit's reusable tab semantics aligned with the document-owning
    /// workbench strip. The latter deliberately remains responsible for panes.
    pub(crate) fn sync_shared_tab_state(&mut self) {
        let previous = std::mem::take(&mut self.tabs_state.tab_state);
        let mut state = mobius_ui::tab_state::TabState::default();
        for tab in self.tabs_state.tabs.tabs() {
            let mut shared = mobius_ui::tab_state::Tab::new(tab.id);
            shared.pinned = previous.is_pinned(&tab.id);
            shared.preview = previous.is_preview(&tab.id);
            shared.dirty = tab.dirty;
            state.open(shared, false);
        }
        for id in previous.mru().iter().rev() {
            state.activate(id);
        }
        if let Some(active) = self.tabs_state.tabs.active().map(|tab| tab.id) {
            state.activate(&active);
        }
        self.tabs_state.tab_state = state;
    }

    /// The pane that is on screen.
    #[cfg(test)]
    pub(crate) fn pane_mut(&mut self) -> &mut EditorPane {
        &mut self.panes[front_tab(&self.groups)]
    }

    /// Says that the file that is open mixes two line endings.
    ///
    /// A file like that is written back as it came: turning it into a file of
    /// one ending would change lines nobody touched. The person is told
    /// rather than left to find out after a save.
    pub(crate) fn say_the_file_mixes_its_endings(&mut self) {
        let said = "这个文件里两种行尾都有：保存时按原来的写法写回去";
        self.status = Some(match self.status.take() {
            Some(existing) if !existing.is_empty() => format!("{existing}；{said}"),
            _ => said.to_owned(),
        });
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

    /// Opens a file as the text it is.
    ///
    /// The file of a workspace is not opened this way when it is opened as a
    /// workspace: the person who asks for the text of it wants to see the
    /// text, and not to open the workspace again.
    pub(crate) fn open_the_text_of_the_file(&mut self, path: &Path, preview: bool) -> bool {
        let workspace = self.workspace.clone();
        self.open_loaded_text(path, preview, None, || {
            workspace.open(path).map(|document| (document, None))
        })
    }

    pub(crate) fn open_loaded_text(
        &mut self,
        path: &Path,
        preview: bool,
        background_branch: Option<Option<String>>,
        load: impl FnOnce() -> LoadedText,
    ) -> bool {
        let started = std::time::Instant::now();
        // A preview is of the file it was made from: opening a file shows
        // the text of that file, not the page of another one.
        self.language_state.document_preview = None;
        let before = self.tabs_state.tabs.len();
        let tab = self
            .tabs_state
            .tabs
            .open(path.to_path_buf(), shell::title_of(path));
        self.sync_shared_tab_state();
        if self.pinned_paths.contains(path) {
            self.tabs_state.tab_state.set_pinned(&tab, true);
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
        let index = self
            .tabs_state
            .tabs
            .index_of(tab)
            .expect("the tab was just opened, so it is in the list");
        if self.tabs_state.tabs.len() == before {
            if !preview {
                self.tabs_state.tab_state.make_permanent(&tab);
            }
            // The file was already open.
            self.activate_tab(index);
            self.remember_the_file(path);
            tracing::debug!(target: "mobius_perf", elapsed_us = started.elapsed().as_micros() as u64, "existing tab activated");
            return true;
        }

        let read_started = std::time::Instant::now();
        let (opened, editor) = match load() {
            Ok(document) => document,
            Err(error) => {
                let message = self.settings_state.translator.t_with(
                    "tabs.open_failed",
                    &[
                        ("path", &path.display().to_string()),
                        ("error", &error.to_string()),
                    ],
                );
                self.refuse(&message);
                self.tabs_state.tabs.close(tab);
                return false;
            }
        };
        let read_us = read_started.elapsed().as_micros() as u64;
        let pane_started = std::time::Instant::now();
        let language = self.the_language_id_of(opened.path());
        // A file that is not written in UTF-8 says so: the person has to know
        // that the text they see is not the text the bytes spell out. A file
        // that mixes two line endings says so too: the editor keeps it as it
        // is, and the person has to know that the lines are not all the same.
        let encoding = opened.encoding();
        let mixed_endings = opened.mixed_endings();
        let editor = editor.unwrap_or_else(|| Editor::new(opened.saved_text()));
        let mut pane = EditorPane::with_document(tab, opened, editor, language.clone());
        // The queries of the extensions are added to the ones of the
        // language: an extension colours more of the language.
        let queries = self.the_queries_of(language.as_ref());
        pane.set_the_language_with_queries(language.clone(), &queries);
        // The grammar of a language an extension brought is a Wasm module,
        // and reading it is slow: it is loaded in the background, and the
        // file opens without it.
        self.make_sure_the_grammar_is_loading(&language);
        // A file that is too big is opened read-only, and the language server
        // is not started for it: the server would walk the whole of it.
        let classification = self.settings_state.large_file_policy.classify_file(
            pane.editor.buffer().len().0 as u64,
            pane.editor.buffer().line_count(),
        );
        pane.read_only = self
            .settings_state
            .large_file_policy
            .is_read_only(&classification);
        if !self
            .settings_state
            .large_file_policy
            .allows_language_server(&classification)
        {
            self.status = Some(format!(
                "{} 太大，只读打开：语言服务器没有接管它",
                path.display()
            ));
        } else if encoding != mobius_workspace::Encoding::Utf8 {
            self.status = Some(format!(
                "{} 是用 {} 写的：保存时还是用这个编码",
                path.display(),
                encoding.name()
            ));
        } else if mixed_endings {
            self.say_the_file_mixes_its_endings();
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
            self.groups
                .tabs_of(self.groups.active())
                .iter()
                .copied()
                .find(|other| {
                    self.tabs_state
                        .tab_state
                        .is_preview(&self.panes[*other].tab)
                })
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
        let pane_us = pane_started.elapsed().as_micros() as u64;
        let activation_started = std::time::Instant::now();
        self.show_tree_of(path);
        // The final save below includes the preview tab changes as well.
        self.activate_tab_without_saving(index);
        // The branch of the repository the file belongs to is read again:
        // the file may be in another repository than the one before it.
        if let Some(branch) = background_branch {
            self.git_state.current_branch = branch;
        } else if let Some(root) = git::repository_root(path) {
            self.remember_the_branch(&root);
        } else {
            self.git_state.current_branch = None;
        }
        if preview {
            self.tabs_state.tab_state.set_preview(&tab, true);
            if let Some(previous) = previous {
                if !self.panes[previous].is_dirty() {
                    self.close_tab_without_saving(previous);
                } else {
                    self.tabs_state
                        .tab_state
                        .make_permanent(&self.panes[previous].tab);
                }
            }
        }
        self.sync_shared_tab_state();
        // The file is one of the files that were opened lately: the quick
        // open puts it first the next time it is opened with nothing written.
        let activation_us = activation_started.elapsed().as_micros() as u64;
        let persistence_started = std::time::Instant::now();
        self.remember_the_file(path);
        self.save_session();
        tracing::debug!(
            target: "mobius_perf",
            read_us,
            pane_us,
            activation_us,
            persistence_us = persistence_started.elapsed().as_micros() as u64,
            total_us = started.elapsed().as_micros() as u64,
            preview,
            "document opened"
        );
        true
    }

    /// Brings a tab to the front.
    pub(crate) fn activate_tab(&mut self, index: usize) {
        if self.activate_tab_without_saving(index) {
            self.save_session();
        }
    }

    fn activate_tab_without_saving(&mut self, index: usize) -> bool {
        if index >= self.panes.len() {
            return false;
        }
        self.sync_shared_tab_state();
        // The tab is the one that is being used now, whether it came to the
        // front or it was in front already: the list of the files that were
        // used has to say so in both cases.
        self.remember_the_tab_that_was_used(index);
        let column = self.groups.column_of(index);
        if column == Some(self.groups.active())
            && self.groups.front() == Some(index)
            && self.tabs_state.tabs.active_index() == Some(index)
        {
            return false;
        }
        // The tab belongs to a column: it comes to the front there, and that
        // column becomes the one that has the keyboard.
        // A preview is of one file — the file it was made from. Moving to
        // another file gives the text back, so that the preview never shows
        // what another tab has.
        self.language_state.document_preview = None;
        self.groups.focus(index);
        self.tabs_state.tabs.activate_index(index);
        // The language server is told about the document that is now on
        // screen; it knows nothing about the ones that were closed.
        self.tell_server_about_the_new_document();
        // The change waiting for the user is the one about the file that is
        // now in front.
        self.note_new_diff();
        true
    }

    /// 记住刚刚用的是哪一个标签页。
    ///
    /// Ctrl+Tab 要回到**上一个用过的**文件去，所以这份名单得说清楚「刚才在
    /// 哪个文件里」。最新的在最前面。
    pub(crate) fn remember_the_tab_that_was_used(&mut self, index: usize) {
        let Some(id) = self.tabs_state.tabs.tabs().get(index).map(|tab| tab.id) else {
            return;
        };
        self.tabs_state.tab_state.activate(&id);
    }

    /// 走到下一个标签页去。
    ///
    /// VS Code 的 Ctrl+PageDown 是这么走的：先在**这一栏**里往后走，走到这
    /// 一栏的末尾就到旁边那一栏的第一个标签页；旁边也没有了就停下来——它不
    /// 绕回开头。
    pub(crate) fn go_to_the_next_tab(&mut self) {
        self.walk_the_tabs(true);
    }

    /// 走到上一个标签页去。
    ///
    /// 与下一个对称：先在这一栏里往前走，走到这一栏的开头就到旁边那一栏的
    /// 最后一个标签页；旁边也没有了就停下来。
    pub(crate) fn go_to_the_previous_tab(&mut self) {
        self.walk_the_tabs(false);
    }

    /// 在标签页之间走一步。
    fn walk_the_tabs(&mut self, forwards: bool) {
        let column = self.groups.active();
        let tabs: Vec<usize> = self.groups.tabs_of(column).to_vec();
        // 这一栏里的下一个（或上一个）。
        if let Some(front) = self.groups.front()
            && let Some(place) = tabs.iter().position(|tab| *tab == front)
        {
            let wanted = if forwards {
                place + 1
            } else {
                place.saturating_sub(1)
            };
            if let Some(tab) = tabs.get(wanted).copied()
                && tab != front
            {
                self.activate_tab(tab);
                return;
            }
        }
        // 这一栏到头了：到旁边那一栏去。旁边的顺序是人读出来的顺序：从左到
        // 右，一栏里从上到下。
        let others: Vec<usize> = (0..self.groups.len())
            .filter(|other| *other != column)
            .filter(|other| !self.groups.tabs_of(*other).is_empty())
            .collect();
        let wanted = if forwards {
            others.iter().copied().find(|other| *other > column)
        } else {
            others.iter().copied().rev().find(|other| *other < column)
        };
        let Some(other) = wanted else {
            self.status = Some(if forwards {
                self.settings_state.translator.t("tabs.no_next").to_owned()
            } else {
                self.settings_state
                    .translator
                    .t("tabs.no_previous")
                    .to_owned()
            });
            return;
        };
        let first = self.groups.tabs_of(other).first().copied();
        let last = self.groups.tabs_of(other).last().copied();
        let tab = if forwards { first } else { last };
        if let Some(tab) = tab {
            self.activate_tab(tab);
        }
    }

    /// 回到上一个用过的文件去。
    ///
    /// VS Code 的 Ctrl+Tab 是这个意思：走到**刚刚还在的那个文件**。它说的
    /// 「上一个」是**用过**的上一个，不是标签栏里挨着的上一个。
    pub(crate) fn switch_to_the_editor_used_before(&mut self) {
        self.switch_to_a_tab_of_the_list(false);
    }

    /// 走到最久没用过的那个文件去。
    ///
    /// VS Code 的 Ctrl+Shift+Tab 是这个意思：走到名单的最后那一个。
    pub(crate) fn switch_to_the_editor_used_longest_ago(&mut self) {
        self.switch_to_a_tab_of_the_list(true);
    }

    /// 从「最近用过的」那份名单里挑一个标签页。
    fn switch_to_a_tab_of_the_list(&mut self, the_oldest: bool) {
        let column = self.groups.active();
        let current = self.tabs_state.tabs.active().map(|tab| tab.id);
        // 名单只在这一栏里算：VS Code 的那个键说的是「这一栏里的」。
        let list: Vec<TabId> = self
            .tabs_state
            .tab_state
            .mru()
            .iter()
            .copied()
            .filter(|id| {
                self.tabs_state
                    .tabs
                    .index_of(*id)
                    .and_then(|index| self.groups.column_of(index))
                    == Some(column)
            })
            .collect();
        let wanted = if the_oldest {
            list.iter().rev().find(|id| Some(**id) != current).copied()
        } else {
            // 名单的第一个是当前这个（它刚被用过），所以要看挨着它的下一个。
            match list.iter().position(|id| Some(*id) == current) {
                Some(place) => list.get(place + 1).copied(),
                None => list.first().copied(),
            }
        };
        let Some(wanted) = wanted else {
            self.status = Some(if the_oldest {
                "没有更久没用过的文件了".to_owned()
            } else {
                "没有上一个用过的文件了".to_owned()
            });
            return;
        };
        let Some(index) = self.tabs_state.tabs.index_of(wanted) else {
            return;
        };
        self.activate_tab(index);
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
            self.status = Some(
                self.settings_state
                    .translator
                    .t("tabs.single_group")
                    .to_owned(),
            );
            return;
        }
        let destination = if to_the_right {
            (source + 1) % count
        } else {
            (source + count - 1) % count
        };
        if self.groups.move_tab(tab, destination, None) {
            self.status = Some(
                self.settings_state
                    .translator
                    .t_with("tabs.moved", &[("group", &(destination + 1).to_string())]),
            );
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
            Axis::Side => self.settings_state.translator.t_with(
                "tabs.split_side",
                &[("count", &self.groups.len().to_string())],
            ),
            Axis::Stacked => self.settings_state.translator.t_with(
                "tabs.split_stacked",
                &[("count", &self.groups.len().to_string())],
            ),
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
            } else if let Some(image) = self.tabs_state.images.get(&pane.tab) {
                places[index] = Some(files.len());
                files.push(session::OpenFile {
                    path: image.path.to_string_lossy().to_string(),
                    caret: None,
                    scroll: None,
                });
            } else if let Some(video) = self.tabs_state.videos.get(&pane.tab) {
                places[index] = Some(files.len());
                files.push(session::OpenFile {
                    path: video.path.to_string_lossy().to_string(),
                    caret: None,
                    scroll: None,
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
        let workspace = self
            .session_state
            .open_workspace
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
        self.explorer_state.expanded_paths = session.expanded.iter().map(PathBuf::from).collect();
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
                let place = self
                    .tabs_state
                    .tabs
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
        if self.close_tab_without_saving(index) {
            self.save_session();
        }
    }

    fn close_tab_without_saving(&mut self, index: usize) -> bool {
        if index >= self.panes.len() {
            return false;
        }
        let tab = self.tabs_state.tabs.tabs()[index].id;
        let preview = self.tabs_state.tab_state.is_preview(&tab);
        self.tabs_state.tab_state.close_force(&[tab]);
        if let Some(image) = self.tabs_state.images.remove(&tab) {
            if !preview {
                self.tabs_state.closed_tabs.push(image.path);
            }
            if let (Some(renderer), Some(texture)) = (self.renderer.as_mut(), image.texture) {
                renderer.textures_mut().remove(texture);
            }
        }
        if let Some(video) = self.tabs_state.videos.remove(&tab) {
            if !preview {
                self.tabs_state.closed_tabs.push(video.path);
            }
            if let (Some(renderer), Some(texture)) = (self.renderer.as_mut(), video.texture) {
                renderer.textures_mut().remove(texture);
            }
        }
        if let Some(document) = self.panes[index].document.as_ref() {
            if !preview {
                self.tabs_state
                    .closed_tabs
                    .push(document.path().to_path_buf());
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
            self.sync_shared_tab_state();
            return true;
        }
        // The tab in front of the active column is the one that is on screen.
        if let Some(front) = self.groups.front() {
            self.tabs_state.tabs.activate_index(front);
        }
        self.sync_shared_tab_state();
        true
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
            self.status = Some(
                self.settings_state
                    .translator
                    .t("tabs.no_restore")
                    .to_owned(),
            );
        }
    }

    pub(crate) fn save_all_tabs(&mut self) {
        self.sync_dirty_flags();
        let dirty: Vec<_> = self
            .tabs_state
            .tabs
            .tabs()
            .iter()
            .filter(|tab| tab.dirty)
            .map(|tab| tab.id)
            .collect();
        for tab in dirty {
            self.save_tab(tab);
            if self
                .tabs_state
                .tabs
                .index_of(tab)
                .is_some_and(|index| self.panes[index].is_dirty())
            {
                return;
            }
        }
        self.status = Some(
            self.settings_state
                .translator
                .t("status.all_saved")
                .to_owned(),
        );
    }

    pub(crate) fn close_tabs_in_bulk(&mut self, saved_only: bool) {
        self.sync_dirty_flags();
        let clean: Vec<_> = self
            .tabs_state
            .tabs
            .tabs()
            .iter()
            .filter(|tab| {
                !tab.dirty && (!saved_only || !self.tabs_state.tab_state.is_pinned(&tab.id))
            })
            .map(|tab| tab.id)
            .collect();
        if !saved_only
            && let Some(index) = self.tabs_state.tabs.tabs().iter().position(|tab| tab.dirty)
        {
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
        self.tabs_state
            .tabs
            .tabs()
            .iter()
            .enumerate()
            .find(|(index, _)| self.panes.get(*index).is_some_and(|pane| pane.is_dirty()))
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
                self.tabs_state.tab_state.make_permanent(&id);
            }
            if tab.dirty != dirty {
                self.tabs_state.tabs.mark_dirty(id, dirty);
            }
        }
        self.sync_shared_tab_state();
        self.remember_what_the_editor_is_doing();
    }

    /// Saves the files that have changes in them, without being asked.
    ///
    /// The files are saved the way a file is saved by hand: a file that
    /// changed on disk behind the editor's back is not overwritten, and the
    /// person is asked about it instead.
    pub(crate) fn save_the_dirty_ones(&mut self, reason_key: &str) -> bool {
        self.sync_dirty_flags();
        let dirty: Vec<_> = self
            .tabs_state
            .tabs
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
            let translator = &self.settings_state.translator;
            self.status = Some(translator.t_with(
                "status.autosaved",
                &[
                    ("reason", translator.t(reason_key)),
                    ("count", &saved.to_string()),
                ],
            ));
        }
        saved > 0
    }

    /// The place of a file that is open, if it is open.
    pub(crate) fn index_of_the_file(&self, path: &Path) -> Option<usize> {
        self.tabs_state
            .tabs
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

    /// The tab has no file behind it yet: it is a document that has not
    /// been written anywhere.
    ///
    /// Such a document is asked where it goes when it is saved.
    pub(crate) fn the_tab_is_an_untitled_document(&self, tab: TabId) -> bool {
        let Some(index) = self.tabs_state.tabs.index_of(tab) else {
            return false;
        };
        self.tabs_state
            .tabs
            .tabs()
            .get(index)
            .is_some_and(|entry| entry.kind == TabKind::Scratch)
    }

    /// 把键盘交给第一栏。
    ///
    /// VS Code 的 Ctrl+1 走这条路（`workbench.action.focusFirstEditorGroup`）：
    /// 窗口分成几栏的时候，键盘回到最左边的那一栏。
    pub(crate) fn focus_the_first_column(&mut self) {
        let Some(front) = self.groups.front_of(0) else {
            self.status = Some("第一栏里没有文件".to_owned());
            return;
        };
        self.activate_tab(front);
    }

    /// The place of the page of that kind, if it is open.
    pub(crate) fn page_tab(&self, kind: TabKind) -> Option<usize> {
        self.tabs_state
            .tabs
            .tabs()
            .iter()
            .position(|tab| tab.kind == kind)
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
        let Some(strip) = self.tab_strip(column, layout) else {
            return;
        };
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
            if self.tabs_state.tab_state.is_pinned(&tab.id) {
                tab.title
                    .insert_str(0, self.settings_state.translator.t("tabs.pinned_prefix"));
            } else if self.tabs_state.tab_state.is_preview(&tab.id) {
                tab.title
                    .insert_str(0, self.settings_state.translator.t("tabs.preview_prefix"));
            }
        }
        tabs
    }

    pub(crate) fn tab_strip(
        &mut self,
        column: usize,
        layout: &WindowLayout,
    ) -> Option<shell::TabStrip> {
        let place = layout.columns.get(column)?;
        let tabs = self.display_tabs(column);
        let renderer = self.renderer.as_mut()?;
        let mut measurer = RendererMeasurer::new(renderer, TextFamily::SansSerif);
        let active = front_of_a_column(&self.groups, column);
        Some(shell::TabStrip::layout(
            &tabs,
            active,
            place.tab_bar,
            &mut measurer,
        ))
    }

    pub(crate) fn finish_tab_drag(&mut self, scale_factor: f64) {
        let Some((tab, start)) = self.tabs_state.tab_drag.take() else {
            return;
        };
        let Some(point) = self.cursor else {
            return;
        };
        if (point.x - start.x).hypot(point.y - start.y) < 5.0 {
            return;
        }
        let layout = self.window_layout(self.window_size(scale_factor));
        let Some(column) = layout
            .columns
            .iter()
            .position(|place| place.tab_bar.contains(point))
        else {
            return;
        };
        let Some(strip) = self.tab_strip(column, &layout) else {
            return;
        };
        let before = strip
            .insertion_before(point.x)
            .and_then(|tab| self.tabs_state.tabs.index_of(tab));
        let columns = self.groups.len();
        if let Some(index) = self.tabs_state.tabs.index_of(tab)
            && self.groups.move_tab(index, column, before)
        {
            if self.groups.len() != columns {
                self.layout_state.split_ratios.clear();
            }
            self.tabs_state.tab_state.make_permanent(&tab);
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
    pub(crate) fn column_of_the_click(
        &mut self,
        cursor: Point,
        layout: &WindowLayout,
    ) -> Option<usize> {
        let column = layout.column_at(cursor)?;
        self.groups.activate(column);
        Some(column)
    }

    /// Opens a context menu when the pointer is over an editor tab.
    pub(crate) fn press_tab_context_menu(&mut self, scale_factor: f64) -> bool {
        let Some(cursor) = self.cursor else {
            return false;
        };
        let size = self.window_size(scale_factor);
        let layout = self.window_layout(size);
        let Some(column) = layout
            .columns
            .iter()
            .position(|place| place.tab_bar.contains(cursor))
        else {
            self.tabs_state.tab_menu = None;
            return false;
        };
        let Some(strip) = self.tab_strip(column, &layout) else {
            return false;
        };
        let Some(tab) = strip.hit(cursor) else {
            return false;
        };
        self.tabs_state.tab_menu = Some(TabMenu::new(tab, column, cursor));
        self.explorer_state.explorer_menu = None;
        true
    }

    pub(crate) fn run_tab_menu_action(&mut self, menu: &TabMenu, command: String) {
        let Some(target) = self.tabs_state.tabs.index_of(menu.tab) else {
            return;
        };
        if command == "workbench.action.togglePinnedEditor" {
            self.tabs_state.tab_state.make_permanent(&menu.tab);
            let pinned = !self.tabs_state.tab_state.is_pinned(&menu.tab);
            self.tabs_state.tab_state.set_pinned(&menu.tab, pinned);
            if let Some(path) = self
                .tabs_state
                .tabs
                .tab(menu.tab)
                .and_then(|tab| tab.path.clone())
            {
                if self.tabs_state.tab_state.is_pinned(&menu.tab) {
                    self.pinned_paths.insert(path);
                } else {
                    self.pinned_paths.remove(&path);
                }
            }
            self.sync_shared_tab_state();
            self.save_session();
            return;
        }
        if command == "workbench.action.keepEditor" {
            self.tabs_state.tab_state.make_permanent(&menu.tab);
            self.sync_shared_tab_state();
            return;
        }
        if command == "workbench.action.closeActiveEditor" {
            self.request_close(target);
            return;
        }
        let held = self.groups.tabs_of(menu.column);
        let Some(place) = held.iter().position(|index| *index == target) else {
            return;
        };
        let candidates: Vec<TabId> = held
            .iter()
            .enumerate()
            .filter_map(|(index, tab)| {
                let close = match command.as_str() {
                    "workbench.action.closeOtherEditors" => index != place,
                    "workbench.action.closeEditorsToTheRight" => index > place,
                    _ => false,
                };
                let id = self.tabs_state.tabs.tabs().get(*tab)?.id;
                (close && !self.tabs_state.tab_state.is_pinned(&id)).then_some(id)
            })
            .collect();
        self.sync_dirty_flags();
        if let Some(dirty) = candidates
            .iter()
            .find(|id| self.tabs_state.tabs.tab(**id).is_some_and(|tab| tab.dirty))
        {
            self.status = Some(self.settings_state.translator.t("tabs.unsaved").to_owned());
            if let Some(index) = self.tabs_state.tabs.index_of(*dirty) {
                self.request_close(index);
            }
            return;
        }
        for tab in candidates {
            self.close_tab_by_id(tab);
        }
    }

    pub(crate) fn handle_tab_menu_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        let Some(mut menu) = self.tabs_state.tab_menu.take() else {
            return false;
        };
        match key {
            Key::Named(NamedKey::Escape) => {}
            Key::Named(NamedKey::ArrowDown) => {
                menu.select_next();
                self.tabs_state.tab_menu = Some(menu);
            }
            Key::Named(NamedKey::ArrowUp) => {
                menu.select_previous();
                self.tabs_state.tab_menu = Some(menu);
            }
            Key::Named(NamedKey::Enter) => {
                let action = menu.selected();
                self.run_tab_menu_action(&menu, action);
            }
            _ => self.tabs_state.tab_menu = Some(menu),
        }
        true
    }

    /// The name of a language, for the status bar.
    ///
    /// It is the name of a language of the editor, or the name an extension
    /// gave the language it brought.
    pub(crate) fn language_of_the_open_file(&self) -> String {
        let plain_text = || {
            self.settings_state
                .translator
                .t("status.plain_text")
                .to_owned()
        };
        let pane = &self.panes[front_tab(&self.groups)];
        let Some(path) = pane.document.as_ref().map(|document| document.path()) else {
            return plain_text();
        };
        match self.the_language_id_of(path) {
            Some(language) => self.the_label_of_the_language(&language),
            None => plain_text(),
        }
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

    /// Resolves the current file first and falls back to a single project folder.
    pub(crate) fn the_repository_of_the_open_file(&self) -> Option<PathBuf> {
        let (file, folder) = self.git_repository_context();
        file.as_deref().and_then(git::repository_root).or_else(|| {
            folder
                .as_deref()
                .and_then(git::repository_root_from_directory)
        })
    }

    pub(crate) fn git_repository_context(&self) -> (Option<PathBuf>, Option<PathBuf>) {
        let file = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf());
        let folder = match self.session_state.project_roots.as_slice() {
            [folder] => Some(folder.clone()),
            _ => None,
        };
        (file, folder)
    }

    /// The address of the file that is on screen.
    pub(crate) fn uri_of_the_open_file(&self) -> Option<String> {
        self.uri_of_a_pane(front_tab(&self.groups))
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
        let mut fallback = mobius_ui::MonospaceMeasurer::new(8.0);
        let mut shaped = self
            .renderer
            .as_mut()
            .map(|renderer| RendererMeasurer::new(renderer, TextFamily::SansSerif));
        let measurer: &mut dyn mobius_ui::TextMeasurer = match shaped.as_mut() {
            Some(shaped) => shaped,
            None => &mut fallback,
        };
        match menu_bar::hit(layout.menu_bar, menu, cursor, viewport, measurer) {
            menu_bar::Hit::Entry(index) => {
                let command = menu.items().get(index).and_then(|item| item.command);
                self.tabs_state.app_menu = None;
                if let Some(id) = command {
                    self.dispatch_action(
                        app_action::Action::command(id),
                        app_action::DispatchContext::new(app_action::DispatchSource::Menu),
                    );
                }
            }
            menu_bar::Hit::Separator => {}
            menu_bar::Hit::Outside => match menu_bar::index_at(layout.menu_bar, cursor, measurer) {
                Some(index) => self.open_app_menu(index),
                None => self.tabs_state.app_menu = None,
            },
        }
    }

    /// Opens the menu of the bar with that number.
    ///
    /// The menu holds the commands of the editor: what is written next to a
    /// thing is the key that runs it, and a thing that cannot be used now is
    /// written dim. Clicking the title of the menu that is open closes it.
    pub(crate) fn open_app_menu(&mut self, menu: usize) {
        if self
            .tabs_state
            .app_menu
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
        let state = MenuState::open(
            menu,
            &self.commands,
            &context,
            &self.settings_state.translator,
        );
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
                    self.dispatch_action(
                        app_action::Action::command(id),
                        app_action::DispatchContext::new(app_action::DispatchSource::Menu),
                    );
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
            self.status = Some(
                self.settings_state
                    .translator
                    .t("status.dirty_tab")
                    .to_owned(),
            );
            return;
        };
        let Some(language) = self.the_language_id_of(path) else {
            self.status = Some("这个文件没有语言，编辑器不知道它的注释怎么写".to_owned());
            return;
        };
        let Some((start, end)) =
            registry::info_of(&language).and_then(|info| info.block_comment.clone())
        else {
            self.status = Some(format!(
                "{} 没有块注释",
                self.the_label_of_the_language(&language)
            ));
            return;
        };
        let tab = front_tab(&self.groups);
        if let Err(error) = self.panes[tab].editor.toggle_block_comment(&start, &end) {
            self.status = Some(format!("注释没有成功：{error}"));
        }
    }

    /// The token that starts a comment of a line in the file in front.
    ///
    /// `None` when the editor does not know how the comments of that
    /// language are written: it says so instead of guessing.
    pub(crate) fn the_comment_token_of_the_front_file(&self) -> Option<String> {
        let pane = &self.panes[front_tab(&self.groups)];
        let path = pane.document.as_ref()?.path();
        let language = self.the_language_id_of(path)?;
        let token = registry::info_of(&language)?.line_comment.clone()?;
        if token.is_empty() {
            return None;
        }
        Some(token.to_string())
    }
}
