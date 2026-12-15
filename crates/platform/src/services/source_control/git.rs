//! Git panel state, rendering, and workspace Git service integration.

use std::{
    collections::BTreeMap,
    ops::Range,
    path::{Path, PathBuf},
};

use crate::theme::Palette;
pub use mobius_workspace::git::*;

/// Whether the git of the machine can be started from this process.
///
/// The binary of the tests is built inside the workspace, and the workspace
/// carries a low integrity label: a low integrity process cannot start the
/// `git` of the machine, which runs at the ordinary level. The checks that
/// need git are then not run at all, and it has to be said out loud: a check
/// that did not run is not a check that passed.
///
/// The checks are run for real from a copy of the test binary outside the
/// workspace, the way the window checks run the editor.
#[cfg(test)]
pub(crate) fn git_is_blocked() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};

    static SAID: AtomicBool = AtomicBool::new(false);
    match run(&PathBuf::from("."), &["--version"]) {
        Ok(_) => false,
        Err(error) => {
            if !SAID.swap(true, Ordering::Relaxed) {
                eprintln!(
                    "BLOCKED: git cannot be started from here ({error}); the checks of git \
                     are not run at all. Run them from a copy of the test binary outside the \
                     workspace: tools\\git-unit-check.ps1"
                );
            }
            true
        }
    }
}

/// Which page of the panel of the changes is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GitView {
    /// The files that changed.
    #[default]
    Files,
    /// The commits of the repository.
    Commits,
    /// The branches and the remotes.
    Branches,
    /// The pieces of the change of the file that is picked.
    Hunks,
}

/// What the box of git is asking for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitAsking {
    RemoteUrl,
    CloneUrl,
    CloneDestination {
        url: String,
    },
    /// The name of the branch to make.
    NewBranch,
    /// The confirmation of a push: where it goes.
    Push {
        /// The remote it goes to.
        remote: String,
        /// The branch that goes there.
        branch: String,
    },
}

/// The box that asks git something.
///
/// Pushing is a thing that cannot be undone from here, so it is asked for
/// first: the box says where the branch goes, and the push only happens
/// when the answer is given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitBox {
    /// What is being asked.
    pub asking: GitAsking,
    /// The text that is being written.
    pub input: crate::rename::RenameBox,
}

impl GitBox {
    /// A box that asks for the name of a branch to make.
    pub fn new_branch() -> Self {
        GitBox {
            asking: GitAsking::NewBranch,
            input: crate::rename::RenameBox::message("新分支的名字"),
        }
    }

    /// A box that asks whether the branch may be pushed.
    pub fn confirm_push(remote: &str, branch: &str) -> Self {
        GitBox {
            asking: GitAsking::Push {
                remote: remote.to_owned(),
                branch: branch.to_owned(),
            },
            input: crate::rename::RenameBox::message(format!(
                "推到 {remote} 的 {branch}？回车确认"
            )),
        }
    }
}

/// What the panel of the changes shows.
///
/// The panel is a picture of what git knows: the files that changed, and the
/// diff of the one that is picked.
pub struct GitPanel {
    /// The root of the repository.
    pub root: PathBuf,
    /// The files that changed.
    pub entries: Vec<GitEntry>,
    /// Which file is picked, counted from the first one.
    pub selected: usize,
    /// The diff of the picked file.
    pub diff: String,
    /// The commits of the repository, the newest first.
    pub commits: Vec<GitCommit>,
    /// Which page of the panel is shown.
    pub view: GitView,
    /// The branches and the remotes, in the order they are shown.
    pub branch_items: Vec<BranchItem>,
    /// The branch the program is on, when there is one.
    pub current_branch: String,
    /// The lines that changed in each file, by the line they are on.
    ///
    /// The key of the outer map is the path of the file, and the key of the
    /// inner one is the number of the line. It is worked out when the panel
    /// is opened: git is asked about every changed file once, and the answer
    /// is kept, because git cannot be asked on every frame.
    pub line_changes: BTreeMap<String, BTreeMap<usize, LineChange>>,
    /// The change of the file that is picked, in the words of git.
    ///
    /// It is what the summary at the top of the diff says: how many lines
    /// were added, how many were changed and how many were taken away.
    pub selected_changes: LineChanges,
    /// The pieces of the change of the file that is picked.
    ///
    /// The pieces that are not in the staging area come first, then the ones
    /// that are in it: the two are two different changes, and the one that
    /// is worked on now is the one that is not in the staging area yet.
    pub hunks: Vec<HunkItem>,
    /// Which piece is picked, counted from the first.
    pub hunk_selected: usize,
    /// The three sides of the change between the branch that is checked out
    /// and the branch it is compared with.
    ///
    /// It is there when the two branches are compared: what our branch did
    /// and what their branch did are two different changes, and the commit
    /// they parted at is what both of them started from.
    pub three_ways: Option<ThreeWays>,
    /// The branch the three sides are the change between.
    pub compared_with: Option<String>,
    /// What was put away.
    ///
    /// The changes that are not committed can be put away and taken back
    /// later; what is put away is kept here, so that the panel can say that
    /// something is waiting.
    pub stashes: Vec<GitStash>,
}

/// One piece of a change, as the panel shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HunkItem {
    /// Whether the piece is in the staging area already.
    pub staged: bool,
    /// Which piece of its group it is, counted from the first.
    pub index: usize,
    /// The lines of the file as it is now that the piece is on.
    pub lines: Range<usize>,
    /// What the piece says, in one line.
    pub title: String,
    /// Whether the piece is the whole of a file that git does not know yet.
    ///
    /// A file that is not in git has no pieces: it is one change, the whole
    /// file, and it goes into the staging area in one go.
    pub whole_file: bool,
}

impl GitPanel {
    /// Makes a panel of the files that changed.
    pub fn new(root: PathBuf, entries: Vec<GitEntry>) -> Self {
        GitPanel {
            root,
            entries,
            selected: 0,
            diff: String::new(),
            commits: Vec::new(),
            view: GitView::Files,
            branch_items: Vec::new(),
            current_branch: String::new(),
            line_changes: BTreeMap::new(),
            selected_changes: LineChanges { hunks: Vec::new() },
            hunks: Vec::new(),
            hunk_selected: 0,
            three_ways: None,
            compared_with: None,
            stashes: Vec::new(),
        }
    }

    /// Reads what was put away.
    ///
    /// The panel says that something is waiting: the changes that are not
    /// committed can be put away, and then they are not on the disk any more.
    pub fn load_the_stashes(&mut self) {
        self.stashes = stashes(&self.root).unwrap_or_default();
    }

    /// Works out the three sides of the change between the branch that is
    /// checked out and another branch.
    ///
    /// What our branch did since the two parted and what their branch did
    /// are two separate changes, and the commit they parted at is what both
    /// of them started from.
    pub fn compare_with(&mut self, branch: &str) -> Result<(), String> {
        let ours = self.current_branch.clone();
        let ours = if ours.is_empty() {
            "HEAD".to_owned()
        } else {
            ours
        };
        self.three_ways = Some(the_three_ways(&self.root, &ours, branch)?);
        self.compared_with = Some(branch.to_owned());
        Ok(())
    }

    /// Works out the pieces of the change of the file that is picked.
    ///
    /// Git is asked twice: once for the change that is not in the staging area
    /// and once for the one that is in it. The two are told apart in the
    /// list, because they are two different things.
    pub fn load_the_hunks(&mut self) {
        let mut hunks = Vec::new();
        if let Some(entry) = self.entries.get(self.selected) {
            let path = entry.path.clone();
            let state = entry.state.clone();
            if state == "??" {
                // A file that git does not know yet has no pieces: it is one
                // change, the whole file.
                hunks.push(HunkItem {
                    staged: false,
                    index: 0,
                    lines: 0..0,
                    title: "整个文件是新的".to_owned(),
                    whole_file: true,
                });
            } else {
                for staged in [false, true] {
                    let Ok(patches) = the_patches_of_a_file(&self.root, &path, staged) else {
                        continue;
                    };
                    for (index, patch) in patches.iter().enumerate() {
                        hunks.push(HunkItem {
                            staged,
                            index,
                            lines: patch.lines.clone(),
                            title: patch.title.clone(),
                            whole_file: false,
                        });
                    }
                }
            }
        }
        self.hunks = hunks;
        self.hunk_selected = 0;
    }

    /// The piece of the change that is picked.
    pub fn selected_hunk(&self) -> Option<&HunkItem> {
        self.hunks.get(self.hunk_selected)
    }

    /// Which piece is picked, counted from the first.
    pub fn hunk_selected(&self) -> usize {
        self.hunk_selected
    }

    /// Works out which lines changed in every file the panel knows about.
    ///
    /// Git is asked once per file, and the answer is kept: the marks in the
    /// gutter are drawn on every frame, and git cannot be asked on every
    /// frame. A file that git cannot say anything about has no marks.
    pub fn load_the_changed_lines(&mut self) {
        let mut changes = BTreeMap::new();
        for entry in &self.entries {
            let Ok(lines) = changed_lines_of_file(&self.root, &entry.path) else {
                continue;
            };
            let marks = lines.marks();
            if !marks.is_empty() {
                changes.insert(entry.path.clone(), marks);
            }
        }
        self.line_changes = changes;
    }

    /// The marks of the lines that changed in a file.
    ///
    /// The path is the path of the file as git knows it: the path relative
    /// to the root of the repository.
    pub fn marks_of(&self, path: &str) -> Option<&BTreeMap<usize, LineChange>> {
        self.line_changes.get(path)
    }

    /// The marks of the lines that changed in the file at this path.
    ///
    /// The path is the path of the file as the editor knows it: an absolute
    /// one. The marks are kept under the path git knows, so the two are put
    /// together here.
    pub fn marks_of_the_file(&self, path: &Path) -> Option<&BTreeMap<usize, LineChange>> {
        let relative = path.strip_prefix(&self.root).ok()?;
        let relative = relative.to_string_lossy().replace('\\', "/");
        self.marks_of(&relative)
    }

    /// Reads the branches and the remotes of the repository.
    ///
    /// The branches come first and the remotes after them: the branches are
    /// what is worked on, and the remotes are where it goes.
    pub fn load_branches(&mut self) -> Result<(), String> {
        let branches = branches(&self.root)?;
        let remotes = remotes(&self.root)?;
        self.current_branch = current_branch(&self.root)?;
        let mut items: Vec<BranchItem> = branches.into_iter().map(BranchItem::Branch).collect();
        items.extend(remotes.into_iter().map(BranchItem::Remote));
        self.branch_items = items;
        Ok(())
    }

    /// Which page of the panel is shown.
    pub fn view(&self) -> GitView {
        self.view
    }

    /// The file that is picked.
    pub fn selected_entry(&self) -> Option<&GitEntry> {
        self.entries.get(self.selected)
    }

    /// The commit that is picked.
    pub fn selected_commit(&self) -> Option<&GitCommit> {
        self.commits.get(self.selected)
    }

    /// The branch that is picked.
    pub fn selected_branch(&self) -> Option<&Branch> {
        match self.branch_items.get(self.selected) {
            Some(BranchItem::Branch(branch)) => Some(branch),
            _ => None,
        }
    }

    /// The remote that is picked.
    pub fn selected_remote(&self) -> Option<&Remote> {
        match self.branch_items.get(self.selected) {
            Some(BranchItem::Remote(remote)) => Some(remote),
            _ => None,
        }
    }

    /// Which one is picked, counted from the first one.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The keys the panel takes, said at the bottom of it.
    pub fn hint(&self) -> &'static str {
        match self.view {
            GitView::Files => HINT,
            GitView::Commits => COMMIT_HINT,
            GitView::Branches => BRANCH_HINT,
            GitView::Hunks => HUNK_HINT,
        }
    }

    /// How many things there are to pick from.
    fn count(&self) -> usize {
        match self.view {
            GitView::Files => self.entries.len(),
            GitView::Commits => self.commits.len(),
            GitView::Branches => self.branch_items.len(),
            GitView::Hunks => self.hunks.len(),
        }
    }

    /// Picks the one after this one, going round to the first one.
    pub fn select_next(&mut self) {
        let count = self.count();
        if count == 0 {
            return;
        }
        if self.view == GitView::Hunks {
            // The pieces of the change are picked on their own, so that the
            // file they belong to stays picked.
            self.hunk_selected = (self.hunk_selected + 1) % count;
        } else {
            self.selected = (self.selected + 1) % count;
        }
    }

    /// Picks the one before this one, going round to the last one.
    pub fn select_previous(&mut self) {
        let count = self.count();
        if count == 0 {
            return;
        }
        if self.view == GitView::Hunks {
            self.hunk_selected = if self.hunk_selected == 0 {
                count - 1
            } else {
                self.hunk_selected - 1
            };
        } else {
            self.selected = if self.selected == 0 {
                count - 1
            } else {
                self.selected - 1
            };
        }
    }
}

/// The height of one row of the list of files.
const ROW_HEIGHT: f32 = 22.0;
/// The width of the list of files.
const LIST_WIDTH: f32 = 360.0;
/// The width of the column that says what happened to the file.
const LABEL_WIDTH: f32 = 92.0;
/// The width of the column that says whether a piece of a change is staged.
const HUNK_GROUP_WIDTH: f32 = 56.0;
/// The width of the column that says which lines a piece of a change is on.
const HUNK_LINES_WIDTH: f32 = 64.0;
/// The width of the column that says which commit it is.
const COMMIT_ID_WIDTH: f32 = 72.0;
/// The width of the column that says the name of the remote.
const REMOTE_NAME_WIDTH: f32 = 96.0;

/// The width of a run that is not to be wrapped.
///
/// The renderer draws the first line of a run and nothing else, so a run
/// whose text is longer than the box it stands in must not be wrapped: a
/// wrapped run shows only its first piece, and the piece can be a piece of
/// nothing -- "C:" of the path "C:\Users\runneradmin\...". The box of the
/// run cuts the text off where the box ends.
const NOT_WRAPPED: f32 = 8192.0;

/// Puts a piece of text in a column of the list.
///
/// The text is on one line, and the line is cut off at the end of the
/// column: what is longer than the column is not shown.
fn push_a_column(
    scene: &mut mobius_render::FrameScene,
    text: &str,
    column: mobius_render::Rect,
    viewport: mobius_render::Rect,
    color: mobius_render::Color,
) {
    use mobius_render::{Rect, TextFamily, TextStyle};
    scene.push_text(
        text,
        Rect::new(
            column.origin.x,
            column.origin.y,
            NOT_WRAPPED,
            column.size.height,
        ),
        TextStyle {
            clip: viewport.intersection(column).unwrap_or(column),
            color,
            font_size: 13.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );
}

/// The ground the panel of the changes stands on.
///
/// The ground is drawn on its own when something is drawn over the panel:
/// the text of the panel would lie on top of it.
pub fn draw_background(
    scene: &mut mobius_render::FrameScene,
    viewport: mobius_render::Rect,
    theme: &Palette,
) {
    scene.push_quad(viewport, theme.window.panel_background, viewport);
}

/// Draws the panel of the changes.
///
/// The panel covers the window: it is a thing the user works in for a
/// moment, and the text of the document is not what they are looking at
/// while it is open.
pub fn draw_panel(
    scene: &mut mobius_render::FrameScene,
    viewport: mobius_render::Rect,
    size: mobius_render::Size,
    panel: &GitPanel,
    measurer: &mut dyn mobius_ui::TextMeasurer,
    theme: &Palette,
) {
    use mobius_render::Rect;

    draw_background(scene, viewport, theme);

    // The list of the files that changed, or of the commits, or of the
    // branches.
    let list = Rect::new(16.0, 16.0, LIST_WIDTH, size.height - 60.0);
    draw_the_head_of_the_list(scene, viewport, list, panel, theme);

    let room = ((list.size.height - 30.0) / ROW_HEIGHT).floor().max(1.0) as usize;
    if panel.view() == GitView::Branches {
        draw_the_branches(scene, viewport, list, panel, room, theme);
    } else if panel.view() == GitView::Commits {
        draw_the_commits(scene, viewport, list, panel, room, theme);
    } else if panel.view() == GitView::Hunks {
        draw_the_hunks(scene, viewport, list, panel, room, theme);
    } else {
        draw_the_files(scene, viewport, list, panel, room, theme);
    }

    // The diff of the file that is picked, or what is known about the branch
    // or the remote that is picked.
    let diff = the_diff_of_the_panel(size);
    let details = the_details_of_the_view(panel);

    draw_the_title_of_the_diff(scene, viewport, diff, panel, theme);
    draw_the_counts_of_the_change(scene, viewport, diff, panel, measurer, theme);
    draw_the_lines_of_the_diff(scene, viewport, diff, panel, &details, theme);
    draw_the_hint(scene, viewport, size, panel, theme);

    let _ = measurer;
}

/// Draws the title of the list and what the list says when it is empty.
fn draw_the_head_of_the_list(
    scene: &mut mobius_render::FrameScene,
    viewport: mobius_render::Rect,
    list: mobius_render::Rect,
    panel: &GitPanel,
    theme: &Palette,
) {
    use mobius_render::{Rect, TextFamily, TextStyle};

    let (title, empty) = match panel.view() {
        GitView::Files => (
            // What was put away is said in the title: the changes that are
            // not on the disk any more are somewhere else, and the person
            // has to know that they are there.
            if panel.stashes.is_empty() {
                "改过的文件".to_owned()
            } else {
                format!("改过的文件 · 放着 {} 处", panel.stashes.len())
            },
            if panel.entries.is_empty() {
                Some("没有改动")
            } else {
                None
            },
        ),
        GitView::Commits => (
            "最近的提交".to_owned(),
            if panel.commits.is_empty() {
                Some("还没有提交")
            } else {
                None
            },
        ),
        GitView::Branches => (
            "分支与远端".to_owned(),
            if panel.branch_items.is_empty() {
                Some("没有分支")
            } else {
                None
            },
        ),
        GitView::Hunks => (
            "一处一处的改动".to_owned(),
            if panel.hunks.is_empty() {
                Some("这个文件没有改动")
            } else {
                None
            },
        ),
    };
    scene.push_text(
        title,
        Rect::new(list.origin.x, list.origin.y, list.size.width, 20.0),
        TextStyle {
            clip: viewport,
            color: theme.window.text_muted,
            font_size: 13.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );

    if let Some(empty) = empty {
        scene.push_text(
            empty.to_owned(),
            Rect::new(list.origin.x, list.origin.y + 26.0, list.size.width, 20.0),
            TextStyle {
                clip: viewport,
                color: theme.window.description_foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}

/// Draws the rows of the branches and of the remotes.
fn draw_the_branches(
    scene: &mut mobius_render::FrameScene,
    viewport: mobius_render::Rect,
    list: mobius_render::Rect,
    panel: &GitPanel,
    room: usize,
    theme: &Palette,
) {
    use mobius_render::Rect;

    // The branches, and then the remotes.
    let shown = panel.branch_items.len().min(room);
    let first = panel
        .selected()
        .saturating_sub(shown.saturating_sub(1))
        .min(panel.branch_items.len().saturating_sub(1));
    for (index, item) in panel
        .branch_items
        .iter()
        .enumerate()
        .skip(first)
        .take(shown)
    {
        let row = index - first;
        let y = list.origin.y + 26.0 + row as f32 * ROW_HEIGHT;
        if index == panel.selected() {
            scene.push_quad(
                Rect::new(list.origin.x - 4.0, y, list.size.width, ROW_HEIGHT),
                theme.window.list_active_selection_background,
                viewport,
            );
        }
        match item {
            BranchItem::Branch(branch) => {
                // The branch that is checked out is in a colour of its
                // own and has a mark in front of it: where the program
                // is, is something a person has to see.
                let (text, color) = if branch.current {
                    (format!("● {}", branch.name), theme.window.git_added)
                } else if branch.remote {
                    (branch.name.clone(), theme.window.description_foreground)
                } else {
                    (branch.name.clone(), theme.window.list_foreground)
                };
                push_a_column(
                    scene,
                    &text,
                    Rect::new(list.origin.x, y + 1.0, list.size.width, 20.0),
                    viewport,
                    color,
                );
            }
            BranchItem::Remote(remote) => {
                // The name of the remote, and where it is.
                push_a_column(
                    scene,
                    &remote.name,
                    Rect::new(list.origin.x, y + 1.0, REMOTE_NAME_WIDTH, 20.0),
                    viewport,
                    theme.window.git_modified,
                );
                push_a_column(
                    scene,
                    &remote.fetch_url,
                    Rect::new(
                        list.origin.x + REMOTE_NAME_WIDTH + 4.0,
                        y + 1.0,
                        (list.size.width - REMOTE_NAME_WIDTH - 8.0).max(1.0),
                        20.0,
                    ),
                    viewport,
                    theme.window.git_remote,
                );
            }
        }
    }
}

/// Draws the rows of the commits.
fn draw_the_commits(
    scene: &mut mobius_render::FrameScene,
    viewport: mobius_render::Rect,
    list: mobius_render::Rect,
    panel: &GitPanel,
    room: usize,
    theme: &Palette,
) {
    use mobius_render::Rect;

    // The commits, the newest first.
    let shown = panel.commits.len().min(room);
    let first = panel
        .selected()
        .saturating_sub(shown.saturating_sub(1))
        .min(panel.commits.len().saturating_sub(1));
    for (index, commit) in panel.commits.iter().enumerate().skip(first).take(shown) {
        let row = index - first;
        let y = list.origin.y + 26.0 + row as f32 * ROW_HEIGHT;
        if index == panel.selected() {
            scene.push_quad(
                Rect::new(list.origin.x - 4.0, y, list.size.width, ROW_HEIGHT),
                theme.window.list_active_selection_background,
                viewport,
            );
        }
        // The number that names the commit, in a colour of its own.
        push_a_column(
            scene,
            &commit.id,
            Rect::new(list.origin.x, y + 1.0, COMMIT_ID_WIDTH, 20.0),
            viewport,
            theme.window.git_added,
        );
        push_a_column(
            scene,
            &commit.message,
            Rect::new(
                list.origin.x + COMMIT_ID_WIDTH + 4.0,
                y + 1.0,
                (list.size.width - COMMIT_ID_WIDTH - 8.0).max(1.0),
                20.0,
            ),
            viewport,
            theme.window.list_foreground,
        );
    }
}

/// Draws the rows of the pieces of the change of the file that is picked.
fn draw_the_hunks(
    scene: &mut mobius_render::FrameScene,
    viewport: mobius_render::Rect,
    list: mobius_render::Rect,
    panel: &GitPanel,
    room: usize,
    theme: &Palette,
) {
    use mobius_render::Rect;

    // The pieces of the change of the file that is picked.
    let shown = panel.hunks.len().min(room);
    let first = panel
        .hunk_selected()
        .saturating_sub(shown.saturating_sub(1))
        .min(panel.hunks.len().saturating_sub(1));
    for (index, item) in panel.hunks.iter().enumerate().skip(first).take(shown) {
        let row = index - first;
        let y = list.origin.y + 26.0 + row as f32 * ROW_HEIGHT;
        if index == panel.hunk_selected() {
            scene.push_quad(
                Rect::new(list.origin.x - 4.0, y, list.size.width, ROW_HEIGHT),
                theme.window.list_active_selection_background,
                viewport,
            );
        }
        // Whether the piece is in the staging area is said in a colour of
        // its own: the two are two different things.
        let color = if item.staged {
            theme.window.git_added
        } else {
            theme.window.git_modified
        };
        push_a_column(
            scene,
            if item.staged {
                "已暂存"
            } else {
                "未暂存"
            },
            Rect::new(list.origin.x, y + 1.0, HUNK_GROUP_WIDTH, 20.0),
            viewport,
            color,
        );
        push_a_column(
            scene,
            &the_lines_of_the_piece(item),
            Rect::new(
                list.origin.x + HUNK_GROUP_WIDTH + 4.0,
                y + 1.0,
                HUNK_LINES_WIDTH,
                20.0,
            ),
            viewport,
            theme.window.description_foreground,
        );
        push_a_column(
            scene,
            &item.title,
            Rect::new(
                list.origin.x + HUNK_GROUP_WIDTH + HUNK_LINES_WIDTH + 8.0,
                y + 1.0,
                (list.size.width - HUNK_GROUP_WIDTH - HUNK_LINES_WIDTH - 12.0).max(1.0),
                20.0,
            ),
            viewport,
            theme.window.list_foreground,
        );
    }
}

/// Draws the rows of the files that changed.
fn draw_the_files(
    scene: &mut mobius_render::FrameScene,
    viewport: mobius_render::Rect,
    list: mobius_render::Rect,
    panel: &GitPanel,
    room: usize,
    theme: &Palette,
) {
    use mobius_render::Rect;

    let shown = panel.entries.len().min(room);
    let first = panel
        .selected()
        .saturating_sub(shown.saturating_sub(1))
        .min(panel.entries.len().saturating_sub(1));
    for (index, entry) in panel.entries.iter().enumerate().skip(first).take(shown) {
        let row = index - first;
        let y = list.origin.y + 26.0 + row as f32 * ROW_HEIGHT;
        if index == panel.selected() {
            scene.push_quad(
                Rect::new(list.origin.x - 4.0, y, list.size.width, ROW_HEIGHT),
                theme.window.list_active_selection_background,
                viewport,
            );
        }
        // The state of the file is in a colour of its own: a file that is
        // staged and a file that is not are two different things.
        let state_color = if entry.staged {
            theme.window.git_added
        } else {
            theme.window.git_modified
        };
        push_a_column(
            scene,
            &entry.label(),
            Rect::new(list.origin.x, y + 1.0, LABEL_WIDTH, 20.0),
            viewport,
            state_color,
        );
        push_a_column(
            scene,
            &entry.path,
            Rect::new(
                list.origin.x + LABEL_WIDTH + 4.0,
                y + 1.0,
                list.size.width - LABEL_WIDTH - 8.0,
                20.0,
            ),
            viewport,
            theme.window.list_foreground,
        );
    }
}

/// The place where the diff of the file that is picked is shown.
fn the_diff_of_the_panel(size: mobius_render::Size) -> mobius_render::Rect {
    use mobius_render::Rect;

    Rect::new(
        LIST_WIDTH + 32.0,
        16.0,
        (size.width - LIST_WIDTH - 48.0).max(1.0),
        size.height - 60.0,
    )
}

/// What is known about the branch or the remote that is picked.
fn the_details_of_the_view(panel: &GitPanel) -> Vec<String> {
    let details: Vec<String> = match panel.view() {
        GitView::Branches => {
            // The three sides of the change are shown when the two branches
            // are compared: they say more than the details of a branch do.
            if let Some(three) = &panel.three_ways {
                let mut lines = vec![format!("共同点：{}", three.base)];
                lines.push("我们这边：".to_owned());
                lines.extend(three.ours.lines().map(str::to_owned));
                lines.push("他们那边：".to_owned());
                lines.extend(three.theirs.lines().map(str::to_owned));
                lines
            } else {
                match (panel.selected_branch(), panel.selected_remote()) {
                    (Some(branch), _) => {
                        let mut lines = vec![format!("分支：{}", branch.name)];
                        lines.push(match branch.upstream.as_deref() {
                            Some(upstream) => format!("跟着：{upstream}"),
                            None => "没有跟着哪个分支".to_owned(),
                        });
                        lines.push(if branch.remote {
                            "在远端上".to_owned()
                        } else {
                            "在这个仓库里".to_owned()
                        });
                        lines
                    }
                    (_, Some(remote)) => vec![
                        format!("远端：{}", remote.name),
                        format!("取回：{}", remote.fetch_url),
                        format!("推送：{}", remote.address_to_write_to()),
                    ],
                    _ => Vec::new(),
                }
            }
        }
        _ => Vec::new(),
    };
    details
}

/// Draws the title of the diff.
fn draw_the_title_of_the_diff(
    scene: &mut mobius_render::FrameScene,
    viewport: mobius_render::Rect,
    diff: mobius_render::Rect,
    panel: &GitPanel,
    theme: &Palette,
) {
    use mobius_render::{Rect, TextFamily, TextStyle};

    scene.push_text(
        if panel.view() == GitView::Branches {
            if panel.three_ways.is_some() {
                "三方".to_owned()
            } else {
                "详情".to_owned()
            }
        } else {
            "差别".to_owned()
        },
        Rect::new(diff.origin.x, diff.origin.y, diff.size.width, 20.0),
        TextStyle {
            clip: viewport,
            color: theme.window.text_muted,
            font_size: 13.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );
}

/// Draws how much changed: how many lines were added, how many were
/// changed and how many were taken away.
fn draw_the_counts_of_the_change(
    scene: &mut mobius_render::FrameScene,
    viewport: mobius_render::Rect,
    diff: mobius_render::Rect,
    panel: &GitPanel,
    measurer: &mut dyn mobius_ui::TextMeasurer,
    theme: &Palette,
) {
    use mobius_render::{Rect, TextFamily, TextStyle};

    // How much changed: how many lines were added, how many were changed
    // and how many were taken away. The three numbers are in the colours of
    // the three kinds of change, so the eye finds them.
    let changes = &panel.selected_changes;
    if !changes.hunks.is_empty() {
        let added: usize = changes.added().iter().map(|range| range.len()).sum();
        let modified: usize = changes.modified().iter().map(|range| range.len()).sum();
        let deleted: usize = changes.deleted().iter().map(|range| range.len()).sum();
        let mut at = diff.origin.x + diff.size.width;
        for (count, color) in [
            (added, theme.window.git_added),
            (modified, theme.window.git_modified),
            (deleted, theme.window.git_deleted),
        ] {
            if count == 0 {
                continue;
            }
            let text = format!("+{count}");
            let width = measurer.measure(&text, 12.0).width;
            at -= width + 4.0;
            scene.push_text(
                text,
                Rect::new(at, diff.origin.y + 1.0, width + 2.0, 18.0),
                TextStyle {
                    clip: viewport,
                    color,
                    font_size: 12.0,
                    line_height: 18.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }
}

/// Draws the lines of the diff, or the lines of the details.
fn draw_the_lines_of_the_diff(
    scene: &mut mobius_render::FrameScene,
    viewport: mobius_render::Rect,
    diff: mobius_render::Rect,
    panel: &GitPanel,
    details: &[String],
    theme: &Palette,
) {
    use mobius_render::Rect;

    let lines: Vec<&str> = if details.is_empty() {
        panel.diff.lines().collect()
    } else {
        details.iter().map(String::as_str).collect()
    };
    let room = ((diff.size.height - 26.0) / ROW_HEIGHT).floor().max(1.0) as usize;
    let shown = lines.len().min(room);
    let first = lines.len() - shown;
    for (index, line) in lines.iter().skip(first).enumerate() {
        let y = diff.origin.y + 26.0 + index as f32 * ROW_HEIGHT;
        // A line that was taken out and a line that was put in are said in
        // a colour of their own.
        let color = if line.starts_with('+') && !line.starts_with("+++") {
            theme.window.git_untracked
        } else if line.starts_with('-') && !line.starts_with("---") {
            theme.window.git_deleted
        } else if line.starts_with('@') {
            theme.window.git_remote
        } else {
            theme.window.text_quiet
        };
        push_a_column(
            scene,
            line,
            Rect::new(diff.origin.x, y + 1.0, diff.size.width, 20.0),
            viewport,
            color,
        );
    }
}

/// Draws the keys the panel takes at the bottom of it.
fn draw_the_hint(
    scene: &mut mobius_render::FrameScene,
    viewport: mobius_render::Rect,
    size: mobius_render::Size,
    panel: &GitPanel,
    theme: &Palette,
) {
    use mobius_render::{Rect, TextFamily, TextStyle};

    // The keys the panel takes are said at the bottom of it.
    scene.push_text(
        panel.hint().to_owned(),
        Rect::new(16.0, size.height - 36.0, size.width - 32.0, 24.0),
        TextStyle {
            clip: viewport,
            color: theme.window.description_foreground,
            font_size: 13.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );
}

/// The keys the panel of the changes takes.
pub const HINT: &str = "↑↓ 挑文件 · Enter 一处一处 · S 暂存 · U 取消暂存 · C 提交 · A 改上次的提交 · Z 放起来 · X 取回来 · L 提交记录 · Esc 关掉";

/// The keys the panel takes when it is showing the commits.
pub const COMMIT_HINT: &str = "↑↓ 挑提交 · Esc 回到改过的文件";

/// The keys the panel takes when it is showing the branches and the remotes.
pub const BRANCH_HINT: &str = "↑↓ 挑分支 · Enter 切过去 · N 新建分支 · F 取回 · U 更新 · P 推送 · M 合并 · R 变基 · D 三方 · K 放弃 · B 回到改过的文件";

/// The keys the panel takes when it is showing the pieces of a change.
pub const HUNK_HINT: &str = "↑↓ 挑一处 · S 暂存这一处 · U 取消暂存这一处 · Esc 回到文件";

/// The lines of a piece of a change, in words.
fn the_lines_of_the_piece(item: &HunkItem) -> String {
    if item.whole_file {
        return "整个文件".to_owned();
    }
    let start = item.lines.start.max(1);
    if item.lines.len() <= 1 {
        return format!("第 {start} 行");
    }
    format!("第 {start}-{} 行", item.lines.end - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces_of_a_change_are_told_apart_from_the_ones_that_are_staged() {
        if git_is_blocked() {
            return;
        }
        let directory = crate::testing::scratch_dir("git-hunk-panel");
        run(&directory, &["init", "--quiet"]).unwrap();
        run(&directory, &["config", "user.email", "check@example.com"]).unwrap();
        run(&directory, &["config", "user.name", "check"]).unwrap();
        let file = directory.join("notes.txt");
        std::fs::write(&file, "one\ntwo\nthree\nfour\n").unwrap();
        run(&directory, &["add", "notes.txt"]).unwrap();
        run(&directory, &["commit", "-m", "initial"]).unwrap();
        std::fs::write(&file, "ONE\ntwo\nTHREE\nfour\n").unwrap();

        let the_status = status(&directory).expect("the status is read");
        let mut panel = GitPanel::new(directory.clone(), the_status.entries);
        panel.load_the_hunks();

        assert_eq!(panel.hunks.len(), 2, "the change has two pieces");
        assert!(!panel.hunks[0].staged, "the first piece is not staged");
        assert!(!panel.hunks[1].staged, "the second piece is not staged");
        assert_eq!(panel.hunks[0].lines, 1..2);
        assert_eq!(panel.hunks[1].lines, 3..4);
        assert_eq!(panel.hunks[0].title, "ONE");

        // One piece is staged: it moves to the group of the staged pieces.
        stage_a_hunk(&directory, "notes.txt", 0).expect("the first piece is staged");
        let the_status = status(&directory).expect("the status is read");
        let mut panel = GitPanel::new(directory.clone(), the_status.entries);
        panel.load_the_hunks();

        assert_eq!(panel.hunks.len(), 2, "there are still two pieces");
        assert!(
            !panel.hunks[0].staged,
            "the piece that is left is not staged"
        );
        assert!(panel.hunks[1].staged, "the piece that was staged is staged");
        assert_eq!(panel.hunks[0].title, "THREE");
        assert_eq!(panel.hunks[1].title, "ONE");

        let _ = std::fs::remove_dir_all(&directory);
    }

    /// The panel of the changes with nothing in it is drawn.
    ///
    /// A repository that has nothing changed is the normal case, not the
    /// strange one: the panel says that there is nothing, and it does not
    /// fall over while it says it.
    #[test]
    fn the_panel_with_nothing_in_it_is_drawn() {
        let mut scene = mobius_render::FrameScene::default();
        let size = mobius_render::Size::new(1200.0, 800.0);
        let viewport = mobius_render::Rect::new(0.0, 0.0, size.width, size.height);
        let theme = crate::theme::builtin::registry()
            .by_id_or_first("CodeWeaver Dark")
            .clone();
        let mut measurer = mobius_ui::MonospaceMeasurer::new(10.0);

        // The three pages of the panel: the files, the commits, the branches.
        for view in [GitView::Files, GitView::Commits, GitView::Branches] {
            let mut panel = GitPanel::new(PathBuf::from("C:/there-is-no-repository"), Vec::new());
            panel.view = view;
            draw_panel(
                &mut scene,
                viewport,
                size,
                &panel,
                &mut measurer,
                &theme.palette,
            );
        }
    }

    #[test]
    fn the_panel_picks_the_commits_when_it_is_showing_them() {
        let panel = GitPanel::new(
            PathBuf::from("C:\\project"),
            vec![GitEntry {
                path: "main.rs".to_owned(),
                state: "M".to_owned(),
                staged: false,
            }],
        );
        assert_eq!(panel.view(), GitView::Files);
        assert_eq!(panel.hint(), HINT);

        let mut panel = panel;
        panel.view = GitView::Commits;
        panel.commits = vec![
            GitCommit {
                id: "abc1234".to_owned(),
                message: "the first one".to_owned(),
            },
            GitCommit {
                id: "def5678".to_owned(),
                message: "the second one".to_owned(),
            },
        ];
        assert_eq!(panel.view(), GitView::Commits);
        assert_eq!(panel.hint(), COMMIT_HINT);
        assert_eq!(
            panel.selected_commit().map(|commit| commit.id.as_str()),
            Some("abc1234")
        );

        // The picking walks the commits, not the files.
        panel.select_next();
        assert_eq!(
            panel.selected_commit().map(|commit| commit.id.as_str()),
            Some("def5678")
        );
        panel.select_next();
        assert_eq!(
            panel.selected_commit().map(|commit| commit.id.as_str()),
            Some("abc1234")
        );
    }

    /// The address of a remote is longer than the column it stands in.
    ///
    /// The renderer draws the first line of a run and nothing else, so a run
    /// that is wrapped shows only its first piece: the address of a remote
    /// on Windows would be shown as "C:". The run is therefore wider than
    /// the column, and the column cuts it off.
    #[test]
    fn the_address_of_a_remote_is_one_line_and_is_cut_at_the_column() {
        let address = r"C:\Users\runneradmin\AppData\Local\CodeWeaver\check\git-branch-remote";
        let mut panel = GitPanel::new(PathBuf::from("C:/there-is-no-repository"), Vec::new());
        panel.view = GitView::Branches;
        panel.branch_items = vec![BranchItem::Remote(Remote {
            name: "origin".to_owned(),
            fetch_url: address.to_owned(),
            push_url: String::new(),
        })];

        let mut scene = mobius_render::FrameScene::default();
        let size = mobius_render::Size::new(1200.0, 800.0);
        let viewport = mobius_render::Rect::new(0.0, 0.0, size.width, size.height);
        let theme = crate::theme::builtin::registry()
            .by_id_or_first("CodeWeaver Dark")
            .clone();
        let mut measurer = mobius_ui::MonospaceMeasurer::new(10.0);
        draw_panel(
            &mut scene,
            viewport,
            size,
            &panel,
            &mut measurer,
            &theme.palette,
        );

        let run = scene
            .glyph_runs
            .iter()
            .find(|run| run.text == address)
            .expect("the address of the remote is drawn");
        assert!(
            run.bounds.size.width > run.clip.size.width,
            "the run is wider than the column that cuts it: {} against {}",
            run.bounds.size.width,
            run.clip.size.width
        );
        // The column cuts the address off: the text does not run into the
        // rest of the panel.
        let column_right = 16.0 + REMOTE_NAME_WIDTH + 4.0 + (LIST_WIDTH - REMOTE_NAME_WIDTH - 8.0);
        assert_eq!(run.clip.max_x(), column_right);
    }
}
