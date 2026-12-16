// The git behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;
use mobius_workspace::git::{ChangeGroup, the_changes_of_the_group};
use std::time::SystemTime;

type LoadedGitPanel = (GitStatus, Option<String>, Option<GitPanel>);
const GIT_PANEL_LOADING: &str = "正在读取 Git 状态…";

pub(super) struct GitPanelLoad {
    context: (Option<PathBuf>, Option<PathBuf>),
    sidebar: Option<Section>,
    view: Option<GitView>,
    /// Whether the load keeps quiet about itself.
    ///
    /// A load that follows a save is not worth a word in the status bar:
    /// the person is told that the file was saved, and that is the news.
    quiet: bool,
    result: Receiver<std::result::Result<LoadedGitPanel, String>>,
}

impl NativeApplication {
    /// Records the baseline of a change the agent just proposed.
    ///
    /// The version of the buffer when the change arrives is what the change
    /// is compared against later. It has to be read when the change arrives,
    /// because a moment later the buffer may have moved on and the baseline
    /// would be wrong.
    pub(crate) fn note_new_diff(&mut self) {
        let open_paths = self.open_paths();

        // The baseline of a change is the buffer as it is when the change
        // arrives: that is the text the change is compared against when the
        // user approves it. It is recorded once per file, for every file the
        // change is about and that is open.
        if let Some(session) = self.agent_state.agent.as_mut() {
            let mut baselines: Vec<(String, u64, String)> = Vec::new();
            for proposal in session.panel().pending_diffs.iter() {
                if proposal.base_version.is_some() {
                    continue;
                }
                let Some(resolved) = paths::resolve_file(&proposal.path, &open_paths) else {
                    continue;
                };
                let Some(index) = self.panes.iter().position(|pane| {
                    pane.document
                        .as_ref()
                        .is_some_and(|document| document.display_path() == resolved)
                }) else {
                    continue;
                };
                let pane = &self.panes[index];
                baselines.push((
                    proposal.path.clone(),
                    pane.editor.version(),
                    pane.editor.text(),
                ));
            }
            for (path, version, text) in baselines {
                session.panel_mut().set_diff_base(&path, version, text);
            }
        }

        // The change waiting for the user is the one about the file that is
        // open.
        let Some(path) = self.open_proposal() else {
            return;
        };
        if self
            .panels_state
            .pending_diff
            .as_ref()
            .is_some_and(|pending| pending.path == path)
        {
            return;
        }
        // The patch is read from the tool call the change came with.
        let patch = self.patch_for(&path);
        let from_snapshot = self
            .agent_state
            .agent
            .as_ref()
            .and_then(|session| session.panel().diff_for(&path))
            .is_some_and(|proposal| proposal.from_snapshot);
        if patch.is_none() && !from_snapshot {
            return;
        }
        self.note_pending_diff(path, patch);
    }

    /// Picks the block the next keys act on.
    pub(crate) fn select_hunk(&mut self, index: usize) -> bool {
        let Some(path) = self.open_proposal() else {
            return false;
        };
        let Some(session) = self.agent_state.agent.as_mut() else {
            return false;
        };
        let Some(proposal) = session.panel().diff_for(&path) else {
            return false;
        };
        if index >= proposal.hunks.len() {
            return false;
        }
        self.panels_state.selected_hunk = index;
        true
    }

    /// Applies the approved blocks of the pending change to the buffer.
    ///
    /// The change is written as one transaction, so one undo takes the whole
    /// of it back. When the buffer moved on since the change was proposed,
    /// the two are merged; a merge that still disagrees is not written, and
    /// the conflicts are shown instead.
    pub(crate) fn apply_pending_diff(&mut self) {
        let Some(pending) = self.panels_state.pending_diff.take() else {
            return;
        };
        // A change is written into the file that is open. A change about
        // another file waits for that file to come to the front.
        let open = self.open_path();
        let open_paths = self.open_paths();
        if paths::resolve_file(&pending.path, &open_paths).as_deref() != open.as_deref() {
            self.panels_state.pending_diff = Some(pending);
            self.status = Some("这个改动不属于当前打开的文件".to_owned());
            return;
        }
        let Some(session) = self.agent_state.agent.as_mut() else {
            return;
        };
        let approved = session.panel().approved_hunks(&pending.path);
        if approved.is_empty() {
            return;
        }
        let Some(proposal) = session.panel().diff_for(&pending.path).cloned() else {
            return;
        };

        let Some(pane) = self.panes.get(front_tab(&self.groups)) else {
            return;
        };
        let current_text = pane.editor.text();
        let current_version = pane.editor.version();

        let outcome = diff_review::apply_proposal(
            &proposal,
            pending.patch.as_deref().unwrap_or_default(),
            &pending.base_text,
            pending.base_version,
            &current_text,
            current_version,
            &approved,
        );

        let message = match outcome {
            diff_review::ApplyOutcome::Applied {
                text,
                hunks,
                added,
                removed,
                ..
            } => {
                // The text is written as one transaction, so one undo takes
                // the whole change back.
                let pane = &mut self.panes[front_tab(&self.groups)];
                let length = pane.editor.buffer().len();
                let range = TextOffset(0)..length;
                if pane.editor.replace_ranges(vec![range], &text).is_err() {
                    return;
                }
                // The tab now says that it has changes that are not on disk.
                self.sync_dirty_flags();
                format!("已应用 {hunks} 个变更块（+{added} -{removed}）")
            }
            diff_review::ApplyOutcome::DoesNotFit {
                line,
                expected,
                found,
                ..
            } => {
                format!("第 {line} 行对不上：期望「{expected}」，实际「{found}」")
            }
            diff_review::ApplyOutcome::Conflict { merge } => {
                // The two disagree. The text is not written: the conflicts
                // are settled one at a time, and the merged text is written
                // once they all are.
                let count = diff_review::conflict_count(&merge);
                self.panels_state.conflicts = Some(PendingConflict {
                    path: pending.path.clone(),
                    merge,
                    selected: 0,
                    choices: Vec::new(),
                });
                format!("缓冲区已经变了，{count} 处冲突待处理")
            }
        };

        let session = self
            .agent_state
            .agent
            .as_mut()
            .expect("the session is there");
        session.panel_mut().record_applied(message.clone());
        self.status = Some(message);
    }

    /// Applies every approved Agent proposal as one workspace undo unit.
    pub(crate) fn apply_all_agent_diffs(&mut self) -> bool {
        let proposals = match self.agent_state.agent.as_ref() {
            Some(session) => session.panel().pending_diffs.clone(),
            None => return false,
        };
        let patches = self
            .agent_state
            .agent
            .as_ref()
            .unwrap()
            .panel()
            .patches
            .clone();
        let open_path = self.open_path().map(PathBuf::from);
        let root = the_roots_of_the_project(open_path.as_deref())
            .into_iter()
            .next();
        let Some(root) = root else {
            self.status = Some("没有工作区，无法应用多文件变更".to_owned());
            return false;
        };
        let mut plans = Vec::new();
        for proposal in proposals {
            let approved = self
                .agent_state
                .agent
                .as_ref()
                .unwrap()
                .panel()
                .approved_hunks(&proposal.path);
            if approved.is_empty() {
                continue;
            }
            let path = {
                let candidate = PathBuf::from(&proposal.path);
                if candidate.is_absolute() {
                    candidate
                } else {
                    root.join(candidate)
                }
            };
            let (current, current_version) =
                if let Some(index) = self.open_pane_for_search_path(&path) {
                    (
                        self.panes[index].editor.text(),
                        self.panes[index].editor.version(),
                    )
                } else {
                    match self.workspace.open(&path) {
                        Ok(document) => (document.saved_text().to_owned(), 0),
                        Err(error) => {
                            self.status = Some(error.to_string());
                            return false;
                        }
                    }
                };
            let base = proposal
                .base_text
                .clone()
                .unwrap_or_else(|| current.clone());
            let patch = patches
                .get(&proposal.path)
                .map(String::as_str)
                .unwrap_or_default();
            let outcome = diff_review::apply_proposal(
                &proposal,
                patch,
                &base,
                current_version,
                &current,
                proposal.base_version.unwrap_or(0),
                &approved,
            );
            match outcome {
                diff_review::ApplyOutcome::Applied { text, .. } => {
                    plans.push((path, current, text))
                }
                diff_review::ApplyOutcome::DoesNotFit { line, .. } => {
                    self.status = Some(format!("{} 第 {line} 行无法应用", proposal.path));
                    return false;
                }
                diff_review::ApplyOutcome::Conflict { .. } => {
                    self.status = Some(format!("{} 与当前内容冲突，请先处理冲突", proposal.path));
                    return false;
                }
            }
        }
        if plans.is_empty() {
            return false;
        }
        let mut entries = Vec::new();
        for (path, original, text) in plans {
            match self.apply_one_bulk_edit(
                &path,
                &original,
                vec![(TextOffset(0)..TextOffset(original.len()), text)],
            ) {
                Ok(Some(entry)) => entries.push(entry),
                Ok(None) => {}
                Err(error) => {
                    if !entries.is_empty() {
                        self.workspace_undo
                            .push(workspace_undo::UndoGroup::new(entries));
                        let rolled_back = self.undo_the_workspace_change();
                        self.status = Some(format!(
                            "多文件变更未完成：{error}；已应用部分{}",
                            if rolled_back {
                                "已回滚"
                            } else {
                                "回滚失败，请检查工作区"
                            }
                        ));
                    } else {
                        self.status = Some(format!("多文件变更未完成：{error}"));
                    }
                    return false;
                }
            }
        }
        let files = entries.len();
        let mark = self.the_mark_of_the_open_documents();
        self.workspace_undo
            .push(workspace_undo::UndoGroup::with_mark(entries, Some(mark)));
        self.sync_dirty_flags();
        let message = format!("已原子应用 {files} 个文件，Ctrl+Z 可整组撤销");
        if let Some(session) = self.agent_state.agent.as_mut() {
            session.panel_mut().record_applied(message.clone());
        }
        self.status = Some(message);
        true
    }

    /// Asks the agent to write the message of the commit.
    ///
    /// The staged changes are the ones that are committed, so they are the
    /// ones the message is about; when nothing is staged, the changes of the
    /// working tree are.
    pub(crate) fn ask_for_the_commit_message(&mut self) {
        let Some(diff) = self.the_diff_for_the_commit_message() else {
            self.refuse("没有可以提交的东西");
            return;
        };
        let question = ai_ask::about_the_commit_message(&diff);
        let asked = self.ask_the_agent_about(question);
        // The question waits for the agent when it is still starting up: the
        // answer comes either way, and it belongs in the box that asks for
        // the message.
        if asked || self.agent_state.starting_agent.is_some() {
            self.git_state.waiting_for_the_message = true;
        }
    }

    /// Puts the message that the agent wrote into the box that asks for it.
    ///
    /// The answer of the agent is not the message: there may be talk around
    /// it. The message that is found lands in the box, where the person can
    /// read it and change it before the commit is made.
    pub(crate) fn take_the_generated_message(&mut self) {
        if !self.git_state.waiting_for_the_message {
            return;
        }
        let Some(session) = self.agent_state.agent.as_ref() else {
            self.git_state.waiting_for_the_message = false;
            return;
        };
        if session.is_running() {
            // The agent is still working: the answer is not here yet.
            return;
        }
        let answer = session.panel().transcript.clone();
        self.git_state.waiting_for_the_message = false;
        if answer.trim().is_empty() {
            self.status = Some("agent 没有回答".to_owned());
            return;
        }
        self.put_the_message_into_the_box(&answer);
    }

    /// Puts the message of a commit into the box that asks for it.
    ///
    /// The message lands in a box that can be changed: the person reads it
    /// and writes it the way they want it. It is not made straight away.
    pub(crate) fn put_the_message_into_the_box(&mut self, answer: &str) -> bool {
        let message = ai_ask::the_message_of_the_commit(answer);
        if message.trim().is_empty() {
            self.status = Some("agent 没有写出提交说明".to_owned());
            return false;
        }
        let mut box_ = RenameBox::message("提交说明");
        box_.set_text(&message);
        self.git_state.commit_box = Some(box_);
        self.git_state.commit_box_is_an_amend = false;
        self.leave_the_commit_history();
        self.status = Some("写好了提交说明，可以改，改完回车提交".to_owned());
        true
    }

    /// The changes of the working tree, as one piece of text.
    pub(crate) fn the_diff_of_the_working_tree(&self) -> Option<String> {
        let root = self.the_root_of_the_repository()?;
        let status = git::status(&root).ok()?;
        let mut diff = String::new();
        for entry in &status.entries {
            if let Ok(text) = git::diff(&root, &entry.path, false) {
                diff.push_str(&text);
            }
        }
        (!diff.trim().is_empty()).then_some(diff)
    }

    /// The changes that the commit is about.
    ///
    /// The staged changes are the ones that are committed. When nothing is
    /// staged, the changes of the working tree are what the person is about
    /// to stage.
    pub(crate) fn the_diff_for_the_commit_message(&self) -> Option<String> {
        let root = self.the_root_of_the_repository()?;
        let status = git::status(&root).ok()?;
        let mut staged = String::new();
        let mut unstaged = String::new();
        for entry in &status.entries {
            let text = git::diff(&root, &entry.path, entry.staged).unwrap_or_default();
            if entry.staged {
                staged.push_str(&text);
            } else {
                unstaged.push_str(&text);
            }
        }
        if !staged.trim().is_empty() {
            return Some(staged);
        }
        (!unstaged.trim().is_empty()).then_some(unstaged)
    }

    /// Opens the panel that shows what git knows about the files.
    ///
    /// The file that is open decides which repository is meant: the root of
    /// the repository is the folder that holds the `.git` directory.
    pub(crate) fn open_git_panel(&mut self) {
        self.open_the_git_panel(GitView::Files);
    }

    /// Opens the panel of the changes on the page that is asked for.
    pub(crate) fn open_the_git_panel(&mut self, view: GitView) {
        // Only one thing at a time: the box that asks for a new name and the
        // find bar give up their place to the panel of the changes.
        self.panels_state.rename_box = None;
        if self.find.take().is_some() {
            self.restore_focus_from_control();
        }
        self.start_git_panel_load(Some(view), false);
    }

    fn start_git_panel_load(&mut self, view: Option<GitView>, quiet: bool) {
        let context = self.git_repository_context();
        if context == (None, None) {
            if !quiet {
                self.status = Some("这个文件不在任何工程里".to_owned());
            }
            return;
        }
        let sidebar = self.layout_state.sidebar.selected().cloned();
        if self.git_state.panel_load.as_ref().is_some_and(|load| {
            load.context == context && load.view == view && load.sidebar == sidebar
        }) {
            return;
        }
        let (send, result) = std::sync::mpsc::channel();
        let wake = self.background_wake();
        let (file, folder) = context.clone();
        match std::thread::Builder::new()
            .name("git-panel-load".to_owned())
            .spawn(move || {
                let load = || {
                    let root = file
                        .as_deref()
                        .and_then(git::repository_root)
                        .or_else(|| {
                            folder
                                .as_deref()
                                .and_then(git::repository_root_from_directory)
                        })
                        .ok_or_else(|| "这个文件不在 git 仓库里".to_owned())?;
                    let status = git::status(&root)?;
                    let branch = git::current_branch(&root)
                        .ok()
                        .filter(|name| !name.is_empty());
                    let panel = view
                        .map(|view| Self::read_git_panel(&root, view, 0, &status))
                        .transpose()?;
                    Ok((status, branch, panel))
                };
                let _ = send.send(load());
                if let Some(wake) = wake {
                    wake();
                }
            }) {
            Ok(_) => {
                self.git_state.panel_load = Some(GitPanelLoad {
                    context,
                    sidebar,
                    view,
                    quiet,
                    result,
                });
                if !quiet {
                    self.status = Some(GIT_PANEL_LOADING.to_owned());
                }
            }
            Err(error) => {
                if !quiet {
                    self.status = Some(format!("无法启动 Git 查询：{error}"));
                }
            }
        }
    }

    pub(crate) fn pump_git_panel_load(&mut self) -> bool {
        // The picture of the changes is old when a file was written after
        // git was asked about it: the side bar has to be read again.
        self.refresh_the_source_control_when_a_file_was_written();
        let Some(load) = self.git_state.panel_load.as_ref() else {
            return false;
        };
        let result = match load.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("Git 查询提前结束".to_owned()),
        };
        let load = self.git_state.panel_load.take().expect("pending Git load");
        if self.git_repository_context() != load.context
            || (!load.quiet && self.layout_state.sidebar.selected() != load.sidebar.as_ref())
        {
            return self.clear_git_loading_status();
        }
        match result {
            Ok((status, branch, panel)) => {
                let count = status.file_count();
                self.git_state.source_control = Some(status);
                self.git_state.current_branch = branch;
                if let Some(panel) = panel {
                    if self.a_modal_is_open() {
                        self.clear_git_loading_status();
                        return true;
                    }
                    self.take_the_keyboard_from_the_terminal();
                    self.git_state.git = Some(panel);
                    self.status = Some(format!("Git 面板已加载：{count} 个文件有改动"));
                } else if !load.quiet {
                    self.status = Some(format!("源代码管理已刷新：{count} 个文件有改动"));
                }
            }
            Err(error) => {
                if !load.quiet {
                    self.status = Some(format!("git 问不了：{error}"));
                }
            }
        }
        true
    }

    pub(crate) fn cancel_pending_git_overlay(&mut self) {
        if self
            .git_state
            .panel_load
            .as_ref()
            .is_some_and(|load| load.view.is_some())
        {
            self.git_state.panel_load = None;
            self.clear_git_loading_status();
        }
    }

    fn clear_git_loading_status(&mut self) -> bool {
        if self.status.as_deref() == Some(GIT_PANEL_LOADING) {
            self.status = None;
            return true;
        }
        false
    }

    /// Reads what git knows and puts it in the panel.
    pub(crate) fn load_git_panel(
        &mut self,
        root: &Path,
        view: GitView,
    ) -> Result<GitPanel, String> {
        self.load_the_git_panel(root, view, 0)
    }

    /// Reads the panel again, with a file picked and a page shown.
    ///
    /// The file is picked before the difference is read: the difference that
    /// is shown is the one of the file that is picked.
    pub(crate) fn load_the_git_panel(
        &mut self,
        root: &Path,
        view: GitView,
        file: usize,
    ) -> Result<GitPanel, String> {
        let status = git::status(root)?;
        // What git knows is kept, so that the badge on the activity bar can
        // say how many files changed without asking git again.
        let panel = Self::read_git_panel(root, view, file, &status);
        self.git_state.source_control = Some(status);
        panel
    }

    fn read_git_panel(
        root: &Path,
        view: GitView,
        file: usize,
        status: &GitStatus,
    ) -> Result<GitPanel, String> {
        let mut panel = GitPanel::new(root.to_path_buf(), status.entries.clone());
        panel.view = view;
        panel.selected = file.min(panel.entries.len().saturating_sub(1));
        if view == GitView::Branches {
            panel.load_branches()?;
        }
        if view == GitView::Hunks {
            // The pieces of the change are worked out here: they belong to
            // the file that is picked.
            panel.load_the_hunks();
        }
        // What was put away is read here too: the panel says that something
        // is waiting.
        panel.load_the_stashes();
        Self::load_git_diff(&mut panel)?;
        // The marks in the gutter are worked out here: git is asked about
        // every changed file once, and the answer is kept, because the marks
        // are drawn on every frame.
        panel.load_the_changed_lines();
        Ok(panel)
    }

    /// Refreshes the source-control side bar without covering the editor.
    pub(crate) fn refresh_source_control_sidebar(&mut self) {
        self.layout_state
            .sidebar
            .show(Section::Builtin(Activity::SourceControl));
        self.git_state.source_control = None;
        self.start_git_panel_load(None, false);
    }

    /// Reads what git knows again when a file was written since it was asked.
    ///
    /// The panel of the changes is a picture of what git knew a moment ago.
    /// After a file is written, git knows something new and the picture is
    /// old: the side bar would show a state of the repository that is not
    /// the state of the disk, and the person would commit the wrong thing.
    ///
    /// The check is cheap: the files that are open are only looked at, and
    /// the moment the status was read is remembered in the status itself.
    /// Git is not asked again and again: a file whose time lies in the
    /// future (a clock that is not the same everywhere) is left alone, and
    /// there is one reading per second at the most.
    fn refresh_the_source_control_when_a_file_was_written(&mut self) {
        if self.git_state.panel_load.is_some() {
            // A reading is already on its way: it will say what is true.
            return;
        }
        let Some(read_at) = self
            .git_state
            .source_control
            .as_ref()
            .and_then(|status| status.read_at)
        else {
            return;
        };
        let now = SystemTime::now();
        if now
            .duration_since(read_at)
            .is_ok_and(|since| since < Duration::from_secs(1))
        {
            // Git was asked a moment ago. It is not asked again right away.
            return;
        }
        if !self.a_file_was_written_after(read_at, now) {
            return;
        }
        self.start_git_panel_load(None, true);
    }

    /// Whether a file that is open was written after the given moment.
    ///
    /// The time of the file is only taken when it is there: a file that is
    /// gone has nothing to compare, and a time in the future is a clock
    /// that is not the same everywhere.
    fn a_file_was_written_after(&self, read_at: SystemTime, now: SystemTime) -> bool {
        self.panes.iter().any(|pane| {
            pane.document.as_ref().is_some_and(|document| {
                std::fs::metadata(document.path())
                    .and_then(|metadata| metadata.modified())
                    .is_ok_and(|modified| modified > read_at && modified <= now)
            })
        })
    }

    /// Stages every unstaged entry currently shown in the source-control side bar.
    pub(crate) fn stage_all_from_source_control_sidebar(&mut self) {
        let Some(root) = self.the_repository_of_the_open_file() else {
            self.status = Some("这个文件不在 git 仓库里".to_owned());
            return;
        };
        let paths: Vec<String> = self
            .git_state
            .source_control
            .as_ref()
            .map(|status| {
                the_changes_of_the_group(&status.entries, ChangeGroup::Unstaged)
                    .into_iter()
                    .map(|entry| entry.path.clone())
                    .collect()
            })
            .unwrap_or_default();
        for path in &paths {
            if let Err(error) = git::stage(&root, path) {
                self.status = Some(format!("{path} 暂存失败：{error}"));
                return;
            }
        }
        self.refresh_source_control_sidebar();
        self.status = Some(format!("已暂存 {} 个文件", paths.len()));
    }

    /// Stages one path selected in the source-control side bar.
    pub(crate) fn stage_one_from_source_control_sidebar(&mut self, path: &str) {
        let Some(root) = self.the_repository_of_the_open_file() else {
            self.status = Some("这个文件不在 git 仓库里".to_owned());
            return;
        };
        match git::stage(&root, path) {
            Ok(()) => {
                self.refresh_source_control_sidebar();
                self.status = Some(format!("已暂存 {path}"));
            }
            Err(error) => self.status = Some(format!("{path} 暂存失败：{error}")),
        }
    }

    /// Unstages one path selected in the source-control side bar.
    pub(crate) fn unstage_one_from_source_control_sidebar(&mut self, path: &str) {
        let Some(root) = self.the_repository_of_the_open_file() else {
            self.status = Some("这个文件不在 git 仓库里".to_owned());
            return;
        };
        match git::unstage(&root, path) {
            Ok(()) => {
                self.refresh_source_control_sidebar();
                self.status = Some(format!("已取消暂存 {path}"));
            }
            Err(error) => self.status = Some(format!("{path} 取消暂存失败：{error}")),
        }
    }

    /// Unstages every staged entry currently shown in the source-control side bar.
    pub(crate) fn unstage_all_from_source_control_sidebar(&mut self) {
        let Some(root) = self.the_repository_of_the_open_file() else {
            self.status = Some("这个文件不在 git 仓库里".to_owned());
            return;
        };
        let paths: Vec<String> = self
            .git_state
            .source_control
            .as_ref()
            .map(|status| {
                the_changes_of_the_group(&status.entries, ChangeGroup::Staged)
                    .into_iter()
                    .map(|entry| entry.path.clone())
                    .collect()
            })
            .unwrap_or_default();
        for path in &paths {
            if let Err(error) = git::unstage(&root, path) {
                self.status = Some(format!("{path} 取消暂存失败：{error}"));
                return;
            }
        }
        self.refresh_source_control_sidebar();
        self.status = Some(format!("已取消暂存 {} 个文件", paths.len()));
    }

    /// Opens the commit-message input while the source-control side bar stays visible.
    pub(crate) fn open_source_control_commit_input(&mut self) {
        self.git_state.commit_box = Some(RenameBox::message("提交说明"));
        self.leave_the_commit_history();
        self.status = Some("写提交说明，Enter 提交，Esc 取消，↑↓ 翻旧说明".to_owned());
    }

    /// Reads the diff of the file that is picked, or of the commit that is
    /// picked.
    fn load_git_diff(panel: &mut GitPanel) -> Result<(), String> {
        if panel.view() == GitView::Commits {
            let Some(commit) = panel.selected_commit() else {
                panel.diff.clear();
                panel.selected_changes = git::LineChanges { hunks: Vec::new() };
                return Ok(());
            };
            panel.diff = git::show(&panel.root, &commit.id)?;
            panel.selected_changes = git::changed_lines(&panel.diff);
            return Ok(());
        }
        if panel.view() == GitView::Branches {
            // The branch view says what is known about the branch or the
            // remote that is picked, and no difference.
            panel.diff.clear();
            panel.selected_changes = git::LineChanges { hunks: Vec::new() };
            return Ok(());
        }
        let Some(entry) = panel.selected_entry() else {
            panel.diff.clear();
            panel.selected_changes = git::LineChanges { hunks: Vec::new() };
            return Ok(());
        };
        panel.diff = git::diff(&panel.root, &entry.path, entry.staged)?;
        // The summary at the top of the diff says how many lines were added,
        // changed and taken away. It is read out of the same diff, so the
        // two cannot disagree.
        panel.selected_changes = git::changed_lines(&panel.diff);
        Ok(())
    }

    /// Remembers which branch the repository is on.
    ///
    /// Git is not asked every frame: the branch is read when the file
    /// changes and when the panel of the changes is opened.
    pub(crate) fn remember_the_branch(&mut self, root: &Path) {
        self.git_state.current_branch = git::current_branch(root)
            .ok()
            .filter(|name| !name.is_empty());
    }

    /// The remote that the session uses.
    ///
    /// The branch that is checked out follows a branch on a remote, and that
    /// remote is the one that is used; a branch that follows nothing uses the
    /// first remote of the repository.
    pub(crate) fn the_remote_of(&self, panel: &GitPanel) -> Option<String> {
        let current = panel.branch_items.iter().find_map(|item| match item {
            git::BranchItem::Branch(branch) if branch.current => Some(branch),
            _ => None,
        });
        if let Some(remote) = current.and_then(|branch| branch.remote_of()) {
            return Some(remote.to_owned());
        }
        panel.branch_items.iter().find_map(|item| match item {
            git::BranchItem::Remote(remote) => Some(remote.name.clone()),
            _ => None,
        })
    }

    /// The root of the repository the session is about.
    ///
    /// The panel of the changes knows the repository; without the panel, the
    /// file that is open decides which repository is meant.
    pub(crate) fn the_root_of_the_session(&self) -> Option<PathBuf> {
        self.git_state
            .git
            .as_ref()
            .map(|panel| panel.root.clone())
            .or_else(|| self.the_repository_of_the_open_file())
    }

    /// Handles the keys of the panel of the changes.
    ///
    /// Ctrl+Shift+G opens the panel. While the panel is open it takes every
    /// key: nothing may happen behind it that the user cannot see.
    pub(crate) fn handle_git_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        // The boxes take every key while they are open; the panel that is
        // not open yet is opened here.
        if let Some(taken) = self.route_the_git_key(key, text) {
            return taken;
        }
        // The panel is open: it takes every key.
        let Some(mut panel) = self.git_state.git.take() else {
            return false;
        };
        let Some(reread) = self.handle_the_keys_of_the_panel(key, &mut panel) else {
            // The panel goes away and is not put back.
            return true;
        };
        // The diff of the file that is picked is read again.
        if reread && let Err(error) = Self::load_git_diff(&mut panel) {
            self.status = Some(format!("差别读不了：{error}"));
        }
        self.git_state.git = Some(panel);
        true
    }

    /// Sends the key to the box that is open, or opens the panel.
    ///
    /// The answer is `None` when the panel of the changes is open: it
    /// takes the key itself.
    fn route_the_git_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> Option<bool> {
        // The box that asks git something takes every key while it is open.
        if self.git_state.git_box.is_some() {
            return Some(self.handle_git_box_key(key, text));
        }
        // The box that asks for the message of a commit takes every key
        // while it is open.
        if self.git_state.commit_box.is_some() {
            return Some(self.handle_commit_box_key(key, text));
        }
        // The panel is not open: Ctrl+Shift+G opens it.
        if self.git_state.git.is_none() {
            return Some(self.open_the_panel_with_the_key(key));
        }
        None
    }

    /// Opens the panel of the changes when the key that opens it is pressed.
    ///
    /// The answer says whether the panel was opened.
    fn open_the_panel_with_the_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        // A panel that takes every key does not open over another one.
        if self.a_modal_is_open() {
            return false;
        }
        if !(self.modifiers.control_key() && self.modifiers.shift_key()) {
            return false;
        }
        let Some(letter) = key_letter(key) else {
            return false;
        };
        if !letter.eq_ignore_ascii_case(&'g') {
            return false;
        }
        self.open_git_panel();
        true
    }

    /// Handles the keys while the panel of the changes is open.
    ///
    /// The answer is `None` when the panel was closed and is not put back;
    /// otherwise it says whether the diff of the file that is picked is
    /// read again.
    fn handle_the_keys_of_the_panel<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        panel: &mut GitPanel,
    ) -> Option<bool> {
        // Whether the diff of the file that is picked is read again.
        let mut reread = true;
        // The keys are in a block of their own: a key that does nothing
        // leaves the block instead of the function, so that the panel is
        // put back and does not close under the hand of the person.
        'keys: {
            match key {
                Key::Named(NamedKey::Escape) => {
                    if panel.view() != GitView::Files {
                        // The commits and the branches are pages of the panel:
                        // the escape key goes back to the files, and does not
                        // close the panel.
                        let were_the_pieces = panel.view() == GitView::Hunks;
                        panel.view = GitView::Files;
                        if !were_the_pieces {
                            panel.selected = 0;
                        }
                        self.status = Some("回到改过的文件".to_owned());
                    } else {
                        self.status = Some("关掉了改动面板".to_owned());
                        // The panel goes away and is not put back.
                        return None;
                    }
                }
                Key::Named(NamedKey::ArrowDown) => {
                    panel.select_next();
                }
                Key::Named(NamedKey::ArrowUp) => {
                    panel.select_previous();
                }
                Key::Named(NamedKey::Enter) => {
                    // In the branch view the enter key goes to the branch that
                    // is picked.
                    if panel.view() == GitView::Branches {
                        self.go_to_the_branch(panel);
                        reread = false;
                    } else if panel.view() == GitView::Files {
                        // On the page of the files the enter key opens the pieces
                        // of the change of the file that is picked: they are the
                        // things that can be staged one by one.
                        panel.load_the_hunks();
                        if panel.hunks.is_empty() {
                            self.status = Some("这个文件没有能分开的一处改动".to_owned());
                        } else {
                            let count = panel.hunks.len();
                            panel.hunk_selected = 0;
                            panel.view = GitView::Hunks;
                            self.status = Some(format!("{count} 处改动"));
                        }
                    }
                }
                Key::Character(character) if !self.modifiers.control_key() => {
                    let character = character.as_ref();
                    let letter = character
                        .chars()
                        .next()
                        .map(|letter| letter.to_ascii_lowercase());
                    // The page tells what the keys mean: the files are only
                    // touched on their own page.
                    let view = panel.view();
                    if self.handle_the_letter_of_the_panel(letter, view, panel, &mut reread) {
                        break 'keys;
                    }
                }
                _ => {}
            }
        }
        Some(reread)
    }

    /// Handles the letter keys of the panel of the changes.
    ///
    /// The page tells what the keys mean: the files are only touched on
    /// their own page.
    ///
    /// The answer says whether the keys left the block of the keys: a
    /// letter that does nothing leaves the block, not the function, so
    /// that the panel is put back and does not close under the hand of
    /// the person.
    fn handle_the_letter_of_the_panel(
        &mut self,
        letter: Option<char>,
        view: GitView,
        panel: &mut GitPanel,
        reread: &mut bool,
    ) -> bool {
        if self.handle_the_letter_of_the_staging(letter, view, panel, reread) {
            return true;
        }
        if self.handle_the_letter_of_the_stash(letter, view, panel, reread) {
            return true;
        }
        if self.handle_the_letter_of_the_branch(letter, view, panel, reread) {
            return true;
        }
        false
    }

    /// Handles the letters of the staging and of the commit.
    ///
    /// The answer says whether the letter left the block of the keys: a
    /// letter that is not one of these leaves the answer false, and the
    /// letters that come after are asked too.
    fn handle_the_letter_of_the_staging(
        &mut self,
        letter: Option<char>,
        view: GitView,
        panel: &mut GitPanel,
        reread: &mut bool,
    ) -> bool {
        match letter {
            Some('s') => {
                // The file is staged, and the panel says so at once:
                // staging is something a person has to see.
                if view == GitView::Hunks {
                    // On the page of the pieces it is one piece that
                    // goes into the staging area, not the whole file.
                    self.stage_the_picked_piece(panel);
                    *reread = false;
                    return true;
                }
                if view != GitView::Files {
                    return true;
                }
                let picked = panel.selected_entry().map(|entry| entry.path.clone());
                let Some(path) = picked else {
                    self.status = Some("没有文件可以暂存".to_owned());
                    return true;
                };
                let root = panel.root.clone();
                match git::stage(&root, &path) {
                    Ok(()) => match self.load_git_panel(&root, GitView::Files) {
                        Ok(fresh) => {
                            *panel = fresh;
                            *reread = false;
                            self.status = Some(format!("暂存了 {path}"));
                        }
                        Err(error) => {
                            self.status = Some(format!("暂存了 {path}，但改动读不了：{error}"));
                        }
                    },
                    Err(error) => {
                        self.status = Some(format!("暂存不了：{error}"));
                    }
                }
            }
            Some('c') => {
                if view != GitView::Files {
                    return true;
                }
                self.git_state.commit_box = Some(RenameBox::message("提交说明"));
                self.leave_the_commit_history();
                self.git_state.commit_box_is_an_amend = false;
                self.status = Some("写提交说明，回车确认，Esc 取消，↑↓ 翻旧说明".to_owned());
            }
            Some('a') => {
                // The message of the last commit is changed: the
                // commit is made again with the new message.
                if view != GitView::Files {
                    return true;
                }
                self.git_state.commit_box = Some(RenameBox::message("改提交说明"));
                self.leave_the_commit_history();
                self.git_state.commit_box_is_an_amend = true;
                self.status =
                    Some("写上一次提交的新说明，回车确认，Esc 取消，↑↓ 翻旧说明".to_owned());
            }
            _ => {}
        }
        false
    }

    /// Handles the letters of the stash and of the history.
    ///
    /// The answer says whether the letter left the block of the keys: a
    /// letter that is not one of these leaves the answer false, and the
    /// letters that come after are asked too.
    fn handle_the_letter_of_the_stash(
        &mut self,
        letter: Option<char>,
        view: GitView,
        panel: &mut GitPanel,
        reread: &mut bool,
    ) -> bool {
        match letter {
            Some('z') => {
                // The changes that are not committed are put away.
                if view != GitView::Files {
                    return true;
                }
                self.stash_the_changes(panel);
                *reread = false;
            }
            Some('x') => {
                // What was put away is taken back.
                if view != GitView::Files {
                    return true;
                }
                self.take_back_the_stash(panel);
                *reread = false;
            }
            Some('u') => {
                // On the branch page the key means something else:
                // the branch is updated from the remote.
                if view == GitView::Branches {
                    self.update_the_branch(panel);
                    *reread = false;
                    return true;
                }
                if view == GitView::Hunks {
                    // On the page of the pieces it is one piece that
                    // goes out of the staging area.
                    self.unstage_the_picked_piece(panel);
                    *reread = false;
                    return true;
                }
                // The file goes out of the staging area: the file
                // itself is not touched, only the index is.
                if view != GitView::Files {
                    return true;
                }
                let Some(entry) = panel.selected_entry() else {
                    self.status = Some("没有文件可以取消暂存".to_owned());
                    return true;
                };
                let path = entry.path.clone();
                let staged = entry.staged;
                if !staged {
                    self.status = Some(format!("{path} 没有暂存"));
                    return true;
                }
                let root = panel.root.clone();
                match git::unstage(&root, &path) {
                    Ok(()) => match self.load_git_panel(&root, GitView::Files) {
                        Ok(fresh) => {
                            *panel = fresh;
                            *reread = false;
                            self.status = Some(format!("取消暂存 {path}"));
                        }
                        Err(error) => {
                            self.status = Some(format!("取消暂存了 {path}，但改动读不了：{error}"));
                        }
                    },
                    Err(error) => {
                        self.status = Some(format!("取消暂存不了：{error}"));
                    }
                }
            }
            Some('l') => {
                // The commits of the repository: the panel becomes a
                // page of them.
                if view != GitView::Files {
                    return true;
                }
                let root = panel.root.clone();
                match git::commits(&root, 30) {
                    Ok(commits) => {
                        let count = commits.len();
                        panel.commits = commits;
                        panel.view = GitView::Commits;
                        panel.selected = 0;
                        self.status = Some(format!("{count} 个提交"));
                    }
                    Err(error) => {
                        self.status = Some(format!("提交记录读不了：{error}"));
                    }
                }
            }
            _ => {}
        }
        false
    }

    /// Handles the letters of the page of the branches.
    ///
    /// The answer says whether the letter left the block of the keys: a
    /// letter that is not one of these leaves the answer false.
    fn handle_the_letter_of_the_branch(
        &mut self,
        letter: Option<char>,
        view: GitView,
        panel: &mut GitPanel,
        reread: &mut bool,
    ) -> bool {
        match letter {
            Some('b') => {
                // The branches and the remotes: the panel becomes a
                // page of them, and back again.
                if view == GitView::Branches {
                    panel.view = GitView::Files;
                    panel.selected = 0;
                    self.status = Some("回到改过的文件".to_owned());
                } else {
                    match panel.load_branches() {
                        Ok(()) => {
                            panel.view = GitView::Branches;
                            panel.selected = 0;
                            self.status = Some("分支与远端".to_owned());
                        }
                        Err(error) => {
                            self.status = Some(format!("分支读不了：{error}"));
                        }
                    }
                }
            }
            Some('m') => {
                // The branch that is picked is merged into the branch
                // that is checked out.
                if view != GitView::Branches {
                    return true;
                }
                self.merge_the_picked_branch(panel);
                *reread = false;
            }
            Some('r') => {
                // The branch that is checked out is put on top of the
                // branch that is picked.
                if view != GitView::Branches {
                    return true;
                }
                self.rebase_onto_the_picked_branch(panel);
                *reread = false;
            }
            Some('d') => {
                // The three sides of the change between the two
                // branches: where they parted, what ours did and what
                // theirs did.
                if view != GitView::Branches {
                    return true;
                }
                self.show_the_three_ways(panel);
                *reread = false;
            }
            Some('k') => {
                // A merge or a rebase that did not finish is taken
                // back.
                if view != GitView::Branches {
                    return true;
                }
                self.take_back_the_merge(panel);
                *reread = false;
            }
            Some('n') => {
                // A new branch: the box asks for its name.
                if view != GitView::Branches {
                    return true;
                }
                self.git_state.git_box = Some(GitBox::new_branch());
                self.status = Some("写新分支的名字，回车确认，Esc 取消".to_owned());
            }
            Some('f') => {
                // What the remotes have is taken; nothing here
                // changes.
                if view != GitView::Branches {
                    return true;
                }
                self.fetch_the_remotes(panel);
                *reread = false;
            }
            Some('p') => {
                // Pushing cannot be undone from here, so it is asked
                // for first.
                if view != GitView::Branches {
                    return true;
                }
                self.ask_to_push(panel);
            }
            _ => {}
        }
        false
    }

    /// Puts the piece of the change that is picked into the staging area.
    ///
    /// The file on the disk is not touched: only the piece goes into the
    /// staging area. That is the whole point of the pieces.
    pub(crate) fn stage_the_picked_piece(&mut self, panel: &mut GitPanel) {
        let Some(item) = panel.selected_hunk().cloned() else {
            self.status = Some("没有可以暂存的一处".to_owned());
            return;
        };
        if item.staged {
            self.status = Some("这一处已经在暂存区里了".to_owned());
            return;
        }
        let Some(entry) = panel.selected_entry().cloned() else {
            self.status = Some("没有文件可以暂存".to_owned());
            return;
        };
        let root = panel.root.clone();
        let file = panel.selected;
        let picked = panel.hunk_selected();
        let result = if item.whole_file {
            // A file that git does not know yet is one change: the whole
            // file goes into the staging area.
            git::stage(&root, &entry.path)
        } else {
            git::stage_a_hunk(&root, &entry.path, item.index)
        };
        match result {
            Ok(()) => {
                self.put_the_panel_back(panel, &root, GitView::Hunks, file, picked);
                self.status = Some(format!("暂存了 {} 的一处", entry.path));
            }
            Err(error) => self.status = Some(format!("这一处暂存不了：{error}")),
        }
    }

    /// Takes the piece of the change that is picked out of the staging area.
    ///
    /// The file on the disk is not touched: only the staging area changes.
    pub(crate) fn unstage_the_picked_piece(&mut self, panel: &mut GitPanel) {
        let Some(item) = panel.selected_hunk().cloned() else {
            self.status = Some("没有可以取消暂存的一处".to_owned());
            return;
        };
        if !item.staged {
            self.status = Some("这一处不在暂存区里".to_owned());
            return;
        }
        let Some(entry) = panel.selected_entry().cloned() else {
            self.status = Some("没有文件可以取消暂存".to_owned());
            return;
        };
        let root = panel.root.clone();
        let file = panel.selected;
        let picked = panel.hunk_selected();
        let result = if item.whole_file {
            git::unstage(&root, &entry.path)
        } else {
            git::unstage_a_hunk(&root, &entry.path, item.index)
        };
        match result {
            Ok(()) => {
                self.put_the_panel_back(panel, &root, GitView::Hunks, file, picked);
                self.status = Some(format!("取消暂存了 {} 的一处", entry.path));
            }
            Err(error) => self.status = Some(format!("这一处取消暂存不了：{error}")),
        }
    }

    /// Puts the changes that are not committed away.
    ///
    /// The working copy goes back to what the last commit says, and the
    /// changes go into a place of their own.
    pub(crate) fn stash_the_changes(&mut self, panel: &mut GitPanel) {
        let root = panel.root.clone();
        let file = panel.selected;
        match git::stash(&root, Some("放起来的改动")) {
            Ok(said) => {
                let said = said.trim();
                if said.contains("No local changes to save") {
                    self.status = Some("没有改动可以放起来".to_owned());
                    return;
                }
                self.read_the_panel_again(panel, &root, GitView::Files, file);
                self.status = Some(format!("放起来了：{said}"));
            }
            Err(error) => self.status = Some(format!("放不起来：{error}")),
        }
    }

    /// Takes the changes that were put away back.
    pub(crate) fn take_back_the_stash(&mut self, panel: &mut GitPanel) {
        let root = panel.root.clone();
        let file = panel.selected;
        match git::stash_pop(&root) {
            Ok(_) => {
                self.read_the_panel_again(panel, &root, GitView::Files, file);
                self.status = Some("改动取回来了".to_owned());
            }
            Err(error) => self.status = Some(format!("取不回来：{error}")),
        }
    }

    /// Merges the branch that is picked into the branch that is checked out.
    ///
    /// A merge that cannot be done leaves the files that are in the way with
    /// the marks of the conflict in them; the panel shows them, and the merge
    /// can be taken back with [`take_back_the_merge`].
    pub(crate) fn merge_the_picked_branch(&mut self, panel: &mut GitPanel) {
        let Some(branch) = panel.selected_branch().cloned() else {
            self.status = Some("挑的是远端，不是分支".to_owned());
            return;
        };
        let root = panel.root.clone();
        match git::merge(&root, &branch.name) {
            Ok(_) => {
                if let Err(error) = panel.load_branches() {
                    self.status = Some(format!("合并了 {}，但分支读不了：{error}", branch.name));
                    return;
                }
                self.status = Some(format!("合并了 {}", branch.name));
            }
            Err(error) => {
                // The merge did not finish: the files that are in the way are
                // shown, with the marks of the conflict in them.
                self.read_the_panel_again(panel, &root, GitView::Files, 0);
                self.status = Some(format!("合并不了 {}：{error}", branch.name));
            }
        }
    }

    /// Puts the branch that is checked out on top of the branch that is
    /// picked.
    ///
    /// A rebase that cannot be done leaves the commits that are in the way
    /// alone; the rebase can be taken back with [`take_back_the_merge`].
    pub(crate) fn rebase_onto_the_picked_branch(&mut self, panel: &mut GitPanel) {
        let Some(branch) = panel.selected_branch().cloned() else {
            self.status = Some("挑的是远端，不是分支".to_owned());
            return;
        };
        let root = panel.root.clone();
        match git::rebase(&root, &branch.name) {
            Ok(_) => {
                if let Err(error) = panel.load_branches() {
                    self.status = Some(format!("变基了 {}，但分支读不了：{error}", branch.name));
                    return;
                }
                self.status = Some(format!("变基到了 {}", branch.name));
            }
            Err(error) => {
                self.read_the_panel_again(panel, &root, GitView::Files, 0);
                self.status = Some(format!("变基不了 {}：{error}", branch.name));
            }
        }
    }

    /// Shows the three sides of the change between the two branches.
    ///
    /// Where the two branches parted, what our branch did since and what
    /// their branch did since: the three are what a merge is made of.
    pub(crate) fn show_the_three_ways(&mut self, panel: &mut GitPanel) {
        let Some(branch) = panel.selected_branch().cloned() else {
            self.status = Some("挑的是远端，不是分支".to_owned());
            return;
        };
        match panel.compare_with(&branch.name) {
            Ok(()) => {
                let base = panel
                    .three_ways
                    .as_ref()
                    .map(|three| three.base.clone())
                    .unwrap_or_default();
                self.status = Some(format!("跟 {} 三方比，共同点是 {base}", branch.name));
            }
            Err(error) => self.status = Some(format!("比不了：{error}")),
        }
    }

    /// Takes back a merge or a rebase that did not finish.
    pub(crate) fn take_back_the_merge(&mut self, panel: &mut GitPanel) {
        let root = panel.root.clone();
        // A merge and a rebase are taken back the same way: the files that
        // are in the way go back to what they were.
        let taken_back =
            git::abort_the_merge(&root).is_ok() || git::abort_the_rebase(&root).is_ok();
        if !taken_back {
            self.status = Some("没有放弃得了的合并".to_owned());
            return;
        }
        self.read_the_panel_again(panel, &root, GitView::Files, 0);
        self.status = Some("合并放回来了".to_owned());
    }

    /// Goes to the branch that is picked.
    pub(crate) fn go_to_the_branch(&mut self, panel: &mut GitPanel) {
        let Some(branch) = panel.selected_branch().cloned() else {
            self.status = Some("挑的是远端，不是分支".to_owned());
            return;
        };
        if branch.current {
            self.status = Some(format!("已经在 {} 上了", branch.name));
            return;
        }
        let root = panel.root.clone();
        // A branch that is on a remote is not here yet: a local branch that
        // follows it is made, and the program goes to that one.
        let went = if branch.remote {
            git::switch_to_a_remote(&root, &branch.name)
                .map(|name| format!("{name}（跟着 {}）", branch.name))
        } else {
            git::switch_to(&root, &branch.name).map(|()| branch.name.clone())
        };
        match went {
            Ok(where_to) => {
                self.remember_the_branch(&root);
                if let Err(error) = panel.load_branches() {
                    self.status = Some(format!("切到 {where_to} 了，但分支读不了：{error}"));
                    return;
                }
                self.status = Some(format!("切到 {where_to} 了"));
            }
            Err(error) => self.status = Some(format!("切不到 {}：{error}", branch.name)),
        }
    }

    /// Makes a branch and goes to it.
    pub(crate) fn make_the_branch(&mut self, name: &str) {
        let Some(root) = self.the_root_of_the_session() else {
            self.status = Some("不知道在哪儿建分支".to_owned());
            return;
        };
        match git::create_branch(&root, name) {
            Ok(()) => {
                self.remember_the_branch(&root);
                if let Some(panel) = self.git_state.git.as_mut()
                    && let Err(error) = panel.load_branches()
                {
                    self.status = Some(format!("建了 {name}，但分支读不了：{error}"));
                    return;
                }
                self.status = Some(format!("建了 {name}，在上面了"));
            }
            Err(error) => self.status = Some(format!("建不了 {name}：{error}")),
        }
    }

    /// Takes what the remotes have, without changing anything here.
    pub(crate) fn fetch_the_remotes(&mut self, panel: &mut GitPanel) {
        let root = panel.root.clone();
        let remote = self.the_remote_of(panel);
        match git::fetch(&root, remote.as_deref()) {
            Ok(said) => {
                if let Err(error) = panel.load_branches() {
                    self.status = Some(format!("取回完了，但分支读不了：{error}"));
                    return;
                }
                let said = said.trim();
                self.status = Some(if said.is_empty() {
                    "取回完了".to_owned()
                } else {
                    format!("取回完了：{said}")
                });
            }
            Err(error) => self.status = Some(format!("取回不了：{error}")),
        }
    }

    /// Brings what the remote has into the branch that is checked out.
    pub(crate) fn update_the_branch(&mut self, panel: &mut GitPanel) {
        let root = panel.root.clone();
        let remote = self.the_remote_of(panel);
        let branch = panel.current_branch.clone();
        let branch = (!branch.is_empty()).then_some(branch);
        match git::pull(&root, remote.as_deref(), branch.as_deref()) {
            Ok(said) => {
                if let Err(error) = panel.load_branches() {
                    self.status = Some(format!("更新完了，但分支读不了：{error}"));
                    return;
                }
                let said = said.trim();
                self.status = Some(if said.is_empty() {
                    "更新完了".to_owned()
                } else {
                    format!("更新完了：{said}")
                });
            }
            Err(error) => self.status = Some(format!("更新不了：{error}")),
        }
    }

    /// Asks whether the branch may be pushed.
    ///
    /// A push cannot be taken back from here, so it is asked for first: the
    /// box says where the branch goes, and the push only happens when the
    /// answer is given.
    pub(crate) fn ask_to_push(&mut self, panel: &GitPanel) {
        let Some(remote) = self.the_remote_of(panel) else {
            self.status = Some("这个仓库没有远端，推不出去".to_owned());
            return;
        };
        let branch = panel.current_branch.clone();
        if branch.is_empty() {
            self.status = Some("还没有分支，推不出去".to_owned());
            return;
        }
        self.git_state.git_box = Some(GitBox::confirm_push(&remote, &branch));
        self.status = Some(format!("推到 {remote} 的 {branch}？回车确认，Esc 取消"));
    }

    /// Pushes the branch to the remote.
    pub(crate) fn push_the_branch(&mut self, remote: &str, branch: &str) {
        let Some(root) = self.the_root_of_the_session() else {
            self.status = Some("不知道往哪儿推".to_owned());
            return;
        };
        match git::push(&root, Some(remote), branch) {
            Ok(said) => {
                let said = said.trim();
                self.status = Some(if said.is_empty() {
                    format!("推到 {remote} 的 {branch} 了")
                } else {
                    format!("推到 {remote} 的 {branch} 了：{said}")
                });
            }
            Err(error) => self.status = Some(format!("推不出去：{error}")),
        }
    }

    /// Gives a key to the box that asks git something.
    ///
    /// The box is a thing of its own: a key that means nothing to it is
    /// swallowed, so that the editor behind it never sees it.
    pub(crate) fn handle_git_box_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut asking) = self.git_state.git_box.take() else {
            return false;
        };
        // Whether the box stays open.
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("算了".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::Enter) => {
                keep = false;
                match asking.asking.clone() {
                    GitAsking::NewBranch => {
                        let name = asking.input.text().trim().to_owned();
                        if name.is_empty() {
                            self.status = Some("分支要有名字".to_owned());
                        } else {
                            self.make_the_branch(&name);
                        }
                    }
                    GitAsking::Push { remote, branch } => {
                        self.push_the_branch(&remote, &branch);
                    }
                    GitAsking::CloneUrl => {
                        let url = asking.input.text().trim();
                        if git::is_clone_url(url) {
                            asking = GitBox {
                                asking: GitAsking::CloneDestination {
                                    url: url.to_owned(),
                                },
                                input: RenameBox::message(
                                    self.settings_state.translator.t("git.clone.destination"),
                                ),
                            };
                        } else {
                            self.status = Some(
                                self.settings_state
                                    .translator
                                    .t("git.clone.invalid_url")
                                    .to_owned(),
                            );
                        }
                        keep = true;
                    }
                    GitAsking::RemoteUrl => {
                        keep = !self.open_remote_repository(asking.input.text());
                    }
                    GitAsking::CloneDestination { url } => {
                        let path = Path::new(asking.input.text().trim());
                        if !path.is_absolute() || path.file_name().is_none() {
                            self.status = Some(
                                self.settings_state
                                    .translator
                                    .t("git.clone.invalid_destination")
                                    .to_owned(),
                            );
                            keep = true;
                        } else {
                            self.start_repository_clone(url, path.to_path_buf());
                        }
                    }
                }
            }
            Key::Named(NamedKey::Backspace) => asking.input.backspace(),
            Key::Named(NamedKey::Delete) => asking.input.delete(),
            Key::Named(NamedKey::ArrowLeft) => asking.input.left(),
            Key::Named(NamedKey::ArrowRight) => asking.input.right(),
            Key::Named(NamedKey::Home) => asking.input.home(),
            Key::Named(NamedKey::End) => asking.input.end(),
            #[cfg(windows)]
            Key::Character(character)
                if self.modifiers.control_key()
                    && character.as_ref().eq_ignore_ascii_case("v")
                    && matches!(
                        asking.asking,
                        GitAsking::RemoteUrl
                            | GitAsking::CloneUrl
                            | GitAsking::CloneDestination { .. }
                    ) =>
            {
                match read_windows_clipboard() {
                    Ok(text) => asking.input.type_text(text.trim()),
                    Err(error) => self.status = Some(error),
                }
            }
            Key::Character(character) if !self.modifiers.control_key() => {
                let character = character.as_ref();
                if let Some(typed) = text.filter(|typed| !typed.chars().any(char::is_control)) {
                    asking.input.type_text(typed);
                } else {
                    asking.input.type_text(character);
                }
            }
            _ => {}
        }
        if keep {
            self.git_state.git_box = Some(asking);
        }
        true
    }

    pub(crate) fn ask_repository_clone(&mut self) {
        if self.git_state.git_clone_result.is_some() {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("git.clone.running")
                    .to_owned(),
            );
            return;
        }
        self.take_the_keyboard_from_the_terminal();
        self.agent_state.agent_input_focused = false;
        self.git_state.git_box = Some(GitBox {
            asking: GitAsking::CloneUrl,
            input: RenameBox::message(self.settings_state.translator.t("git.clone.url")),
        });
    }

    pub(crate) fn start_repository_clone(&mut self, url: String, path: PathBuf) {
        let (send, receive) = std::sync::mpsc::channel();
        let wake = self.background_wake();
        match std::thread::Builder::new()
            .name("repository-clone".to_owned())
            .spawn(move || {
                let result = git::clone_repository(&url, &path).map(|()| path);
                let _ = send.send(result);
                if let Some(wake) = wake {
                    wake();
                }
            }) {
            Ok(_) => {
                self.git_state.git_clone_result = Some(receive);
                self.status = Some(
                    self.settings_state
                        .translator
                        .t("git.clone.running")
                        .to_owned(),
                );
            }
            Err(error) => {
                self.status = Some(format!(
                    "{} {error}",
                    self.settings_state.translator.t("git.clone.failed")
                ));
            }
        }
    }

    pub(crate) fn pump_repository_clone(&mut self) -> bool {
        let Some(receiver) = &self.git_state.git_clone_result else {
            return false;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(self
                .settings_state
                .translator
                .t("git.clone.disconnected")
                .to_owned()),
        };
        self.git_state.git_clone_result = None;
        match result {
            Ok(path) => {
                if self.session_state.open_workspace.is_some() {
                    self.status = Some(format!(
                        "{} {}",
                        self.settings_state.translator.t("git.clone.completed"),
                        path.display()
                    ));
                } else {
                    self.open_project_folder(&path);
                }
            }
            Err(error) => {
                self.status = Some(format!(
                    "{} {error}",
                    self.settings_state.translator.t("git.clone.failed")
                ));
            }
        }
        true
    }

    /// Asks whether the branch may be pushed, from the command.
    pub(crate) fn ask_to_push_from_the_command(&mut self) {
        let Some(root) = self.the_repository_of_the_open_file() else {
            self.status = Some("这个文件不在 git 仓库里".to_owned());
            return;
        };
        let Some(branch) = self
            .git_state
            .current_branch
            .clone()
            .filter(|name| !name.is_empty())
        else {
            self.status = Some("还没有分支，推不出去".to_owned());
            return;
        };
        let remotes = git::remotes(&root).unwrap_or_default();
        let Some(remote) = remotes.first().map(|remote| remote.name.clone()) else {
            self.status = Some("这个仓库没有远端，推不出去".to_owned());
            return;
        };
        self.git_state.git_box = Some(GitBox::confirm_push(&remote, &branch));
        self.status = Some(format!("推到 {remote} 的 {branch}？回车确认，Esc 取消"));
    }

    /// Takes what the remotes have, from the command.
    pub(crate) fn fetch_from_the_command(&mut self) {
        let Some(root) = self.the_repository_of_the_open_file() else {
            self.status = Some("这个文件不在 git 仓库里".to_owned());
            return;
        };
        match git::fetch(&root, None) {
            Ok(said) => {
                let said = said.trim();
                self.status = Some(if said.is_empty() {
                    "取回完了".to_owned()
                } else {
                    format!("取回完了：{said}")
                });
            }
            Err(error) => self.status = Some(format!("取回不了：{error}")),
        }
    }

    /// Brings what the remote has in, from the command.
    pub(crate) fn update_from_the_command(&mut self) {
        let Some(root) = self.the_repository_of_the_open_file() else {
            self.status = Some("这个文件不在 git 仓库里".to_owned());
            return;
        };
        let remote = git::remotes(&root)
            .ok()
            .and_then(|remotes| remotes.first().map(|remote| remote.name.clone()));
        let branch = self
            .git_state
            .current_branch
            .clone()
            .filter(|name| !name.is_empty());
        match git::pull(&root, remote.as_deref(), branch.as_deref()) {
            Ok(said) => {
                let said = said.trim();
                self.status = Some(if said.is_empty() {
                    "更新完了".to_owned()
                } else {
                    format!("更新完了：{said}")
                });
            }
            Err(error) => self.status = Some(format!("更新不了：{error}")),
        }
    }

    /// Gives a key to the box that asks for the message of a commit.
    ///
    /// The box is a thing of its own: a key that means nothing to it is
    /// swallowed, so that the editor behind it never sees it.
    pub(crate) fn handle_commit_box_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut commit) = self.git_state.commit_box.take() else {
            return false;
        };
        // Whether the box stays open.
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("取消了提交".to_owned());
                keep = false;
                self.leave_the_commit_history();
            }
            Key::Named(NamedKey::Enter) => {
                keep = false;
                self.leave_the_commit_history();
                self.commit_staged(commit.text());
            }
            Key::Named(NamedKey::Backspace) => {
                self.leave_the_commit_history();
                commit.backspace();
            }
            Key::Named(NamedKey::Delete) => {
                self.leave_the_commit_history();
                commit.delete();
            }
            Key::Named(NamedKey::ArrowLeft) => commit.left(),
            Key::Named(NamedKey::ArrowRight) => commit.right(),
            Key::Named(NamedKey::Home) => commit.home(),
            Key::Named(NamedKey::End) => commit.end(),
            // The up and down keys walk through the messages that were
            // written before, the way a shell walks through the commands
            // that were run.
            Key::Named(NamedKey::ArrowUp) => self.walk_the_commit_history(&mut commit, true),
            Key::Named(NamedKey::ArrowDown) => self.walk_the_commit_history(&mut commit, false),
            // The window system names the space bar instead of making it a
            // character: without this arm no message could have a word in it.
            Key::Named(NamedKey::Space) => {
                self.leave_the_commit_history();
                commit.type_text(" ");
            }
            Key::Character(character) if !self.modifiers.control_key() => {
                let character = character.as_ref();
                // The person is writing a message of their own now.
                self.leave_the_commit_history();
                if character.chars().any(char::is_control) {
                    // The key did not produce text of its own; the text of the
                    // event is what the user typed.
                    if let Some(typed) = text.filter(|typed| !typed.chars().any(char::is_control)) {
                        commit.type_text(typed);
                    }
                } else {
                    commit.type_text(character);
                }
            }
            _ => {}
        }
        if keep {
            self.git_state.commit_box = Some(commit);
        }
        true
    }

    /// Walks through the messages of the commits that were made.
    ///
    /// The up key goes to the older ones and the down key to the newer
    /// ones, the way a shell walks through the commands that were run. The
    /// text that was being written comes back when the walk leaves the
    /// history: a message of the history is not what the person wrote.
    pub(crate) fn walk_the_commit_history(&mut self, commit: &mut RenameBox, older: bool) {
        let Some(root) = self.the_root_of_the_session() else {
            self.status = Some("这个文件不在 git 仓库里".to_owned());
            return;
        };
        let messages = self
            .session_state
            .commit_messages
            .the_messages_of(&root)
            .to_vec();
        if messages.is_empty() {
            self.status = Some("这个仓库还没有写过提交说明".to_owned());
            return;
        }
        let current = self.git_state.commit_box_history;
        let next = if older {
            match current {
                // From the text that is being written to the newest message.
                None => Some(0),
                // From one message to the one before it.
                Some(index) if index + 1 < messages.len() => Some(index + 1),
                // The oldest message is the oldest one there is.
                Some(_) => return,
            }
        } else {
            match current {
                // The text that is being written is the newest thing there is.
                None => return,
                // From one message to the one after it.
                Some(index) if index > 0 => Some(index - 1),
                // From the newest message back to the text that was written.
                Some(_) => None,
            }
        };
        let text = match next {
            Some(index) => {
                if older && current.is_none() {
                    // The text that was being written is put aside: it comes
                    // back when the walk leaves the history.
                    self.git_state.commit_box_saved = Some(commit.text().to_owned());
                }
                self.git_state.commit_box_history = Some(index);
                messages[index].clone()
            }
            None => {
                self.git_state.commit_box_history = None;
                self.git_state.commit_box_saved.take().unwrap_or_default()
            }
        };
        commit.set_text(&text);
    }

    /// Forgets where in the history of the messages the box was.
    ///
    /// The person is writing a message of their own now: the messages that
    /// were written before are not what is in the box.
    pub(crate) fn leave_the_commit_history(&mut self) {
        self.git_state.commit_box_history = None;
        self.git_state.commit_box_saved = None;
    }

    /// Commits what is in the staging area.
    ///
    /// The message in the box may also be the new message of the last
    /// commit: then the commit is made again with that message, and what it
    /// changed stays the same.
    pub(crate) fn commit_staged(&mut self, message: &str) {
        let message = message.trim();
        if message.is_empty() {
            self.status = Some("提交说明不能是空的".to_owned());
            return;
        }
        let Some(root) = self.the_root_of_the_session() else {
            self.status = Some("这个文件不在 git 仓库里".to_owned());
            return;
        };
        let amending = self.git_state.commit_box_is_an_amend;
        let said = if amending {
            git::amend(&root, message)
        } else {
            git::commit(&root, message)
        };
        match said {
            Ok(said) => {
                // The message is remembered: the next commit of this
                // repository may want the same words.
                self.remember_the_commit_message(&root, message);
                if self.git_state.git.is_some() {
                    self.git_state.git = self.load_git_panel(&root, GitView::Files).ok();
                } else if let Ok(status) = git::status(&root) {
                    self.git_state.source_control = Some(status);
                }
                self.status = Some(if amending {
                    format!("改完了：{said}")
                } else {
                    format!("提交了：{said}")
                });
            }
            Err(error) => {
                self.status = Some(if amending {
                    format!("改不了：{error}")
                } else {
                    format!("提交没成：{error}")
                })
            }
        }
    }
}
