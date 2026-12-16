//! What git knows about the files of the project.
//!
//! The editor asks the `git` of the machine: a library would be more
//! controllable, but it would have to deal with the credentials of the
//! machine itself, and the command line does that already.
//!
//! The root of the repository is the folder that holds the `.git` directory:
//! the file that is open decides which repository is meant.

use std::{
    collections::BTreeMap,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

/// The state of a file that is in conflict.
///
/// Git writes `U` for a file that both sides changed and that git cannot
/// decide about. The letter is the one VS Code gives it, and the panel
/// shows the file in a group of its own.
pub const CONFLICT: &str = "U";

/// One file that git knows has changed.
///
/// A file that is changed in the staging area and in the working tree is
/// two entries: one for the change that is staged and one for the change
/// that is not. Git writes both of them in one line (`MM`), but they are
/// two different changes, and the person has to see both of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitEntry {
    /// The path of the file, relative to the root of the repository.
    pub path: String,
    /// What happened to the file: `M` (changed), `A` (added), `??` (not
    /// under version control), `D` (removed)...
    ///
    /// A file that is in conflict has `U`: git cannot say which of the two
    /// sides is the right one.
    pub state: String,
    /// Whether the change is in the staging area.
    ///
    /// A file that is in conflict is never staged: a conflict is not a
    /// change that is ready to be committed.
    pub staged: bool,
}

impl GitEntry {
    /// Whether the file is in conflict.
    ///
    /// Git cannot say which of the two sides is the right one, so the file
    /// is in a group of its own and it is not a change that is staged.
    pub fn is_conflict(&self) -> bool {
        self.state == CONFLICT
    }

    /// What happened to the file, in words.
    ///
    /// The letters of git are for git: the panel says what happened in the
    /// language of the person who reads it.
    pub fn label(&self) -> String {
        let word = match self.state.as_str() {
            "??" => "未纳入",
            "A" => "新增",
            "D" => "删除",
            "R" => "改名",
            "C" => "复制",
            CONFLICT => "冲突",
            "M" => "改了",
            other => other,
        };
        if self.staged {
            format!("已暂存·{word}")
        } else {
            word.to_owned()
        }
    }
}

/// The files of the project that git knows have changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitStatus {
    /// The files, in the order git gave them.
    pub entries: Vec<GitEntry>,
    /// The moment the status was read.
    ///
    /// A file that was written after this moment is a file that git has
    /// not been asked about: the picture of the changes is old. It is
    /// `None` when git was never asked.
    pub read_at: Option<SystemTime>,
}

impl GitStatus {
    /// How many files changed.
    ///
    /// A file that is changed in the staging area and in the working tree
    /// is one file, even though it is two changes.
    pub fn file_count(&self) -> usize {
        let mut paths: Vec<&str> = self
            .entries
            .iter()
            .map(|entry| entry.path.as_str())
            .collect();
        paths.sort_unstable();
        paths.dedup();
        paths.len()
    }
}

/// The groups the changes of a repository are told apart into.
///
/// The changes that are in the staging area, the changes that are not and
/// the files that are in conflict are three groups. A file that is changed
/// in the staging area and in the working tree stands in two of them: the
/// two halves are two different changes, and both of them are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeGroup {
    /// The changes that are in the staging area.
    Staged,
    /// The changes that are not in the staging area.
    Unstaged,
    /// The files that are in conflict.
    Conflicts,
}

/// The group a change is told apart into.
pub fn the_group_of(entry: &GitEntry) -> ChangeGroup {
    if entry.is_conflict() {
        ChangeGroup::Conflicts
    } else if entry.staged {
        ChangeGroup::Staged
    } else {
        ChangeGroup::Unstaged
    }
}

/// The changes of one group, in the order git gave them.
pub fn the_changes_of_the_group(entries: &[GitEntry], group: ChangeGroup) -> Vec<&GitEntry> {
    entries
        .iter()
        .filter(|entry| the_group_of(entry) == group)
        .collect()
}

/// One branch of the repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    /// The name of the branch.
    ///
    /// A local branch is named by itself (`main`); a branch on a remote
    /// carries the name of its remote in front (`origin/main`).
    pub name: String,
    /// Whether the program is on this branch right now.
    pub current: bool,
    /// Whether the branch is on a remote rather than here.
    pub remote: bool,
    /// The branch on the remote that this one follows, when it follows one.
    ///
    /// Git writes it as `origin/main`: the name of the remote is the part
    /// in front of the slash.
    pub upstream: Option<String>,
}

impl Branch {
    /// The remote that this branch follows, when it follows one.
    pub fn remote_of(&self) -> Option<&str> {
        remote_of(self.upstream.as_deref()?)
    }
}

/// One remote of the repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    /// The name of the remote.
    pub name: String,
    /// The address it is read from.
    pub fetch_url: String,
    /// The address it is written to.
    ///
    /// It is the same as the address it is read from unless the remote says
    /// otherwise.
    pub push_url: String,
}

impl Remote {
    /// The address the branch is written to.
    ///
    /// A remote that has no address of its own for writing is written to the
    /// address it is read from.
    pub fn address_to_write_to(&self) -> &str {
        if self.push_url.is_empty() {
            &self.fetch_url
        } else {
            &self.push_url
        }
    }
}

/// The remote that a branch follows.
///
/// The upstream of a branch is written as `origin/main`: the name of the
/// remote is the part in front of the slash.
pub fn remote_of(upstream: &str) -> Option<&str> {
    upstream.split_once('/').map(|(remote, _)| remote)
}

/// One thing in the list of the branches and the remotes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchItem {
    /// A branch of the repository.
    Branch(Branch),
    /// A remote of the repository.
    Remote(Remote),
}

/// Reads the branches out of what git said.
///
/// The reading is a pure calculation: git is not asked anything, and the
/// words of git are turned into branches. That way the rules of the reading
/// can be checked without a repository and without git.
pub fn parse_branches(output: &str) -> Vec<Branch> {
    let mut branches = Vec::new();
    for line in output.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        // Every line is the mark of the current branch, the whole name of
        // the reference, and the branch it follows.
        let mut parts = line.split('|');
        let mark = parts.next().unwrap_or_default().trim();
        let reference = parts.next().unwrap_or_default().trim();
        let upstream = parts.next().unwrap_or_default().trim();
        let current = mark == "*";
        if let Some(name) = reference.strip_prefix("refs/heads/") {
            branches.push(Branch {
                name: name.to_owned(),
                current,
                remote: false,
                upstream: if upstream.is_empty() {
                    None
                } else {
                    Some(upstream.to_owned())
                },
            });
        } else if let Some(name) = reference.strip_prefix("refs/remotes/") {
            // The pointer of the remote is not a branch: `origin/HEAD` is
            // the branch the remote was on, and it moves under the feet of
            // the person who reads it.
            if name.ends_with("/HEAD") {
                continue;
            }
            branches.push(Branch {
                name: name.to_owned(),
                current,
                remote: true,
                upstream: None,
            });
        }
    }
    branches
}

/// Reads the remotes out of what git said.
///
/// Git writes one line for reading and one line for writing, and the two
/// are the same address unless the remote says otherwise.
pub fn parse_remotes(output: &str) -> Vec<Remote> {
    let mut remotes: Vec<Remote> = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((name, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let rest = rest.trim();
        let (address, kind) = match rest.strip_suffix("(fetch)") {
            Some(address) => (address.trim(), "fetch"),
            None => match rest.strip_suffix("(push)") {
                Some(address) => (address.trim(), "push"),
                None => (rest, ""),
            },
        };
        if name.is_empty() {
            continue;
        }
        let index = match remotes.iter().position(|remote| remote.name == name) {
            Some(index) => index,
            None => {
                remotes.push(Remote {
                    name: name.to_owned(),
                    fetch_url: String::new(),
                    push_url: String::new(),
                });
                remotes.len() - 1
            }
        };
        match kind {
            "fetch" => remotes[index].fetch_url = address.to_owned(),
            "push" => remotes[index].push_url = address.to_owned(),
            _ => {}
        }
    }
    remotes
}

/// The root of the repository the given path belongs to.
///
/// The root is the folder that holds the `.git` directory. A file that
/// belongs to no repository has no root.
pub fn repository_root(path: &Path) -> Option<PathBuf> {
    repository_root_from_directory(path.parent()?)
}

pub fn repository_root_from_directory(path: &Path) -> Option<PathBuf> {
    let mut directory = path.to_path_buf();
    loop {
        if directory.join(".git").exists() {
            return Some(directory);
        }
        if !directory.pop() {
            return None;
        }
    }
}

/// Reads what git knows about the files of the repository.
pub fn status(root: &Path) -> Result<GitStatus, String> {
    // The moment the status is read is remembered: a file that is written
    // after it is a file that git has not been asked about yet.
    let read_at = SystemTime::now();
    let output = run(root, &["status", "--porcelain"])?;
    Ok(GitStatus {
        entries: parse_status(&output),
        read_at: Some(read_at),
    })
}

/// Reads the files that changed out of what git said.
///
/// The reading is a pure calculation: git is not asked anything, and the
/// words of git are turned into the files that changed. That way the rules
/// of the reading can be checked without a repository and without git.
///
/// Git writes two letters for every file: the first one says what happened
/// in the staging area, the second one says what happened in the working
/// tree. A file that is changed in both places is two changes, and it is
/// two entries here: the person has to see the half that is staged and the
/// half that is not.
pub fn parse_status(output: &str) -> Vec<GitEntry> {
    let mut entries = Vec::new();
    for line in output.lines() {
        // Every line is two letters of state and the path of the file.
        if line.len() < 4 {
            continue;
        }
        let mut characters = line.chars();
        let staged_state = characters.next().unwrap_or(' ');
        let worktree_state = characters.next().unwrap_or(' ');
        let path = line[3..].trim();
        // A file that was renamed is given as "old -> new".
        let path = match path.split_once(" -> ") {
            Some((_, new)) => new.trim(),
            None => path,
        };
        // A file that git does not know yet is not a change: it is a file
        // that is not under version control.
        if staged_state == '?' {
            entries.push(GitEntry {
                path: path.to_owned(),
                state: "??".to_owned(),
                staged: false,
            });
            continue;
        }
        // A file that both sides changed is in conflict: git cannot say
        // which side is the right one, and the file is not a change that is
        // ready to be committed.
        if is_unmerged(staged_state, worktree_state) {
            entries.push(GitEntry {
                path: path.to_owned(),
                state: CONFLICT.to_owned(),
                staged: false,
            });
            continue;
        }
        // The change that is in the staging area and the change that is not
        // are two changes of the same file: the file stands in the panel
        // twice, once in each group.
        if staged_state != ' ' {
            entries.push(GitEntry {
                path: path.to_owned(),
                state: staged_state.to_string(),
                staged: true,
            });
        }
        if worktree_state != ' ' {
            entries.push(GitEntry {
                path: path.to_owned(),
                state: worktree_state.to_string(),
                staged: false,
            });
        }
    }
    entries
}

/// Whether the two letters of a file say that the file is in conflict.
///
/// Git writes `U` when the two sides changed the same file, and `AA` or
/// `DD` when the two sides added the file or deleted it. All of them are
/// the same thing to the person: git cannot say which side is right.
fn is_unmerged(staged_state: char, worktree_state: char) -> bool {
    staged_state == 'U'
        || worktree_state == 'U'
        || (staged_state == 'A' && worktree_state == 'A')
        || (staged_state == 'D' && worktree_state == 'D')
}

/// The letters that git writes next to the files that changed.
///
/// A file that changed gets the letter of its change; a directory gets the
/// letter of the changes under it, the most important one first. That is
/// what VS Code writes next to the files of the tree.
///
/// The paths are the ones on disk, because the tree knows its files by their
/// path.
pub fn badges(root: &Path, status: &GitStatus) -> BTreeMap<PathBuf, String> {
    let mut badges: BTreeMap<PathBuf, String> = BTreeMap::new();
    for entry in &status.entries {
        let letter = letter_of(&entry.state);
        if letter.is_empty() {
            continue;
        }
        let path = root.join(&entry.path);
        put(&mut badges, &path, letter);
        // The folders above the file carry the letter too: a folder that
        // holds a changed file is changed.
        let mut folder = path.parent();
        while let Some(directory) = folder {
            if !directory.starts_with(root) {
                break;
            }
            put(&mut badges, directory, letter);
            folder = directory.parent();
        }
    }
    badges
}

/// The letter that is written next to a file.
///
/// The letters are the ones git uses: `M` (changed), `A` (added), `D`
/// (deleted), `R` (renamed), `C` (copied). A file that is not under version
/// control gets `U`, the letter VS Code gives it. A file that is in conflict
/// gets `!`: VS Code draws a filled circle there, and a circle is not a
/// letter.
fn letter_of(state: &str) -> &'static str {
    match state {
        "M" => "M",
        "A" => "A",
        "D" => "D",
        "R" => "R",
        "C" => "C",
        "??" => "U",
        CONFLICT => "!",
        _ => "",
    }
}

/// How important a letter is: the most important one is the one that is shown.
fn importance(letter: &str) -> u8 {
    match letter {
        "!" => 6,
        "D" => 5,
        "M" => 4,
        "A" => 3,
        "U" => 2,
        _ => 1,
    }
}

/// Puts a letter on a path, keeping the most important one.
fn put(badges: &mut BTreeMap<PathBuf, String>, path: &Path, letter: &str) {
    match badges.get(path) {
        Some(kept) if importance(kept) >= importance(letter) => {}
        _ => {
            badges.insert(path.to_path_buf(), letter.to_owned());
        }
    }
}

/// The diff of one file.
///
/// The diff of the staging area is asked for when the file is staged: what
/// is staged and what is not are two different diffs.
pub fn diff(root: &Path, path: &str, staged: bool) -> Result<String, String> {
    let mut args = vec!["diff".to_owned()];
    if staged {
        args.push("--cached".to_owned());
    }
    args.push("--".to_owned());
    args.push(path.to_owned());
    run(root, &args)
}

/// What happened to one line of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineChange {
    /// The line is new: it was not in the file before.
    Added,
    /// The line took the place of another line.
    Modified,
    /// The line is gone: it was in the file and is not there any more.
    Deleted,
}

/// One piece of a change: the lines that were taken away, and the lines that
/// took their place.
///
/// The lines are counted from one. A side that is empty says where the
/// change was made: the lines that were taken away are the ones that start
/// after the line the range ends at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    /// The lines of the file as it was.
    pub old: Range<usize>,
    /// The lines of the file as it is now.
    pub new: Range<usize>,
}

/// The lines of a file that a change touched.
///
/// The change is kept as the pieces git gave it: every piece says which
/// lines were taken away and which lines took their place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineChanges {
    /// The pieces of the change, in the order git gave them.
    pub hunks: Vec<Hunk>,
}

impl LineChanges {
    /// The lines that are new: the lines of the file as it is now that were
    /// not there before.
    pub fn added(&self) -> Vec<Range<usize>> {
        let mut lines = Vec::new();
        for hunk in &self.hunks {
            if hunk.old.is_empty() {
                lines.push(hunk.new.clone());
            } else if hunk.new.len() > hunk.old.len() {
                // The lines that are more than the lines that were taken
                // away are new: the rest took the place of the old ones.
                let start = hunk.new.start + hunk.old.len();
                lines.push(start..hunk.new.end);
            }
        }
        lines
    }

    /// The lines that took the place of other lines.
    pub fn modified(&self) -> Vec<Range<usize>> {
        let mut lines = Vec::new();
        for hunk in &self.hunks {
            if hunk.old.is_empty() || hunk.new.is_empty() {
                continue;
            }
            let count = hunk.old.len().min(hunk.new.len());
            lines.push(hunk.new.start..hunk.new.start + count);
        }
        lines
    }

    /// The lines that are gone: the lines of the file as it was that are not
    /// there any more.
    pub fn deleted(&self) -> Vec<Range<usize>> {
        let mut lines = Vec::new();
        for hunk in &self.hunks {
            if !hunk.old.is_empty() {
                lines.push(hunk.old.clone());
            }
        }
        lines
    }

    /// The marks of the lines of the file as it is now, by the number of the
    /// line.
    ///
    /// A line that was taken away has no line of its own in the file as it
    /// is now: its mark is put on the line above the place where the lines
    /// were taken away, because that is the line where the change was made.
    pub fn marks(&self) -> BTreeMap<usize, LineChange> {
        let mut marks = BTreeMap::new();
        for hunk in &self.hunks {
            if hunk.old.is_empty() {
                for line in hunk.new.clone() {
                    marks.insert(line, LineChange::Added);
                }
            } else if hunk.new.is_empty() {
                marks.insert(hunk.new.start.max(1), LineChange::Deleted);
            } else {
                let count = hunk.old.len().min(hunk.new.len());
                for line in hunk.new.start..hunk.new.start + count {
                    marks.insert(line, LineChange::Modified);
                }
                for line in hunk.new.start + count..hunk.new.end {
                    marks.insert(line, LineChange::Added);
                }
            }
        }
        marks
    }
}

/// Reads the changed lines out of a unified diff.
///
/// The diff is the one that `git diff --unified=0` gives: every piece of it
/// says which lines were taken away and which lines took their place, and
/// nothing else is of use here.
///
/// The reading is a pure calculation: git is not asked anything, and the
/// words of git are turned into lines. That way the rules of the reading can
/// be checked without a repository and without git.
pub fn changed_lines(unified_diff: &str) -> LineChanges {
    let mut hunks = Vec::new();
    for line in unified_diff.lines() {
        let Some(header) = line.strip_prefix("@@ ") else {
            continue;
        };
        let Some((old, new)) = parse_hunk_header(header) else {
            continue;
        };
        hunks.push(Hunk { old, new });
    }
    LineChanges { hunks }
}

/// Reads the header of one piece of a change.
///
/// Git writes it as `@@ -1,2 +3,4 @@`, and the count is left out when it is
/// one: `@@ -1 +3 @@`. The words after the second `@@` are the name of the
/// place the change was made in, and are of no use here.
fn parse_hunk_header(header: &str) -> Option<(Range<usize>, Range<usize>)> {
    let (old, new) = header.split_once(" +")?;
    let old = parse_hunk_side(old.strip_prefix('-')?)?;
    let (new, _) = new.split_once(" @@")?;
    let new = parse_hunk_side(new)?;
    Some((old, new))
}

/// Reads one side of the header of a piece of a change.
fn parse_hunk_side(side: &str) -> Option<Range<usize>> {
    let (start, count) = match side.split_once(',') {
        Some((start, count)) => (start, count),
        // A side without a count is one line.
        None => (side, "1"),
    };
    let start: usize = start.trim().parse().ok()?;
    let count: usize = count.trim().parse().ok()?;
    Some(start..start + count)
}

/// The lines of a file that git knows have changed, compared to HEAD.
///
/// The comparison is with the commit the repository is on, so that the
/// lines of the file that is on the disk and the lines that are in the
/// commit are told apart. The whole change is asked for at once, and the
/// pieces of it are told apart here.
pub fn changed_lines_of_file(root: &Path, path: &str) -> Result<LineChanges, String> {
    let output = run(root, &["diff", "--unified=0", "HEAD", "--", path])?;
    Ok(changed_lines(&output))
}

/// One piece of a change: the lines it is on and the patch that says it.
///
/// The patch is what git is given to put this one piece into the staging
/// area, or to take it out of it. It carries the header of the file it
/// belongs to, because git has to know which file the piece is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HunkPatch {
    /// The lines of the file as it is now that the piece is on.
    pub lines: Range<usize>,
    /// The patch of the piece.
    pub patch: String,
    /// The line that says what the piece is about.
    pub title: String,
}

/// Splits a diff into the pieces of it, each one a patch git can be given.
///
/// Every piece keeps the header of the file it belongs to: `git apply` has to
/// know which file a piece is about, and the header is what says it.
///
/// The reading is a pure calculation: git is not asked anything, and the
/// words of git are turned into patches. That way the rules of the reading
/// can be checked without a repository and without git.
pub fn the_patches_of(diff: &str) -> Vec<HunkPatch> {
    let mut header: Vec<&str> = Vec::new();
    let mut patches: Vec<HunkPatch> = Vec::new();
    let mut piece: Option<(Range<usize>, Vec<&str>)> = None;
    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            // Another file begins: the piece that was being read belongs to
            // the file before it, and it is put away with the header of that
            // file.
            if let Some((lines, body)) = piece.take() {
                patches.push(the_patch_of(&header, &body, lines));
            }
            header.clear();
            header.push(line);
            continue;
        }
        if line.starts_with("@@ ") {
            if let Some((lines, body)) = piece.take() {
                patches.push(the_patch_of(&header, &body, lines));
            }
            let lines = parse_hunk_header(line.strip_prefix("@@ ").unwrap_or(""))
                .map(|(_, new)| new)
                .unwrap_or(0..0);
            piece = Some((lines, vec![line]));
            continue;
        }
        match &mut piece {
            Some((_, body)) => body.push(line),
            None => header.push(line),
        }
    }
    if let Some((lines, body)) = piece.take() {
        patches.push(the_patch_of(&header, &body, lines));
    }
    patches
}

/// Puts one piece of a change together into a patch git can be given.
fn the_patch_of(header: &[&str], body: &[&str], lines: Range<usize>) -> HunkPatch {
    let mut patch = String::new();
    for line in header.iter().chain(body.iter()) {
        patch.push_str(line);
        patch.push('\n');
    }
    HunkPatch {
        lines,
        title: the_title_of(body),
        patch,
    }
}

/// The line that says what a piece of a change is about.
///
/// It is the line that was put in: that is how the piece looks now. The line
/// that was taken away is the fallback, for a piece that only takes lines
/// away.
fn the_title_of(body: &[&str]) -> String {
    let mut removed = None;
    for line in body.iter().skip(1) {
        if let Some(text) = line.strip_prefix('+') {
            let text = text.trim();
            if !text.is_empty() {
                return text.to_owned();
            }
        } else if let Some(text) = line.strip_prefix('-') {
            let text = text.trim();
            if !text.is_empty() && removed.is_none() {
                removed = Some(text.to_owned());
            }
        }
    }
    removed.unwrap_or_default()
}

/// The pieces of the change of a file, as patches git can be given.
///
/// The change that is asked for is the one that is not in the staging area,
/// or the one that is in it: they are two different changes.
pub fn the_patches_of_a_file(
    root: &Path,
    path: &str,
    staged: bool,
) -> Result<Vec<HunkPatch>, String> {
    let mut args = vec!["diff".to_owned(), "--unified=0".to_owned()];
    if staged {
        args.push("--cached".to_owned());
    }
    args.push("--".to_owned());
    args.push(path.to_owned());
    let output = run(root, &args)?;
    Ok(the_patches_of(&output))
}

/// Puts one piece of a change into the staging area.
///
/// The piece is given to git as a patch of its own: the file on the disk is
/// not touched, only the piece goes into the staging area.
pub fn stage_a_hunk(root: &Path, path: &str, hunk: usize) -> Result<(), String> {
    let patches = the_patches_of_a_file(root, path, false)?;
    let patch = patches.get(hunk).ok_or("没有这一处改动")?;
    apply_the_patch(root, &["apply", "--cached", "--unidiff-zero"], &patch.patch)
}

/// Takes one piece of a change out of the staging area.
///
/// The file on the disk is not touched: only the staging area changes.
pub fn unstage_a_hunk(root: &Path, path: &str, hunk: usize) -> Result<(), String> {
    let patches = the_patches_of_a_file(root, path, true)?;
    let patch = patches.get(hunk).ok_or("没有这一处改动")?;
    apply_the_patch(
        root,
        &["apply", "--cached", "--reverse", "--unidiff-zero"],
        &patch.patch,
    )
}

/// Gives a patch to git and waits for what it says.
///
/// The patch goes in through the input of git: that is the way git takes a
/// patch that is not a file.
fn apply_the_patch(root: &Path, args: &[&str], patch: &str) -> Result<(), String> {
    let mut child = Command::new("git")
        .args(args)
        .current_dir(root)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("git 起不来：{error}"))?;
    {
        let Some(stdin) = child.stdin.as_mut() else {
            return Err("git 没有接上输入".to_owned());
        };
        stdin
            .write_all(patch.as_bytes())
            .map_err(|error| format!("补丁写不进去：{error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("git 跑不完：{error}"))?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let out = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let said = if said.is_empty() { out } else { said };
        return Err(if said.is_empty() {
            format!("git 失败了（退出码 {:?}）", output.status.code())
        } else {
            said
        });
    }
    Ok(())
}

/// One commit of the repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitCommit {
    /// The number that names the commit.
    pub id: String,
    /// The message of the commit.
    pub message: String,
}

/// Puts the changes of one file into the staging area.
pub fn stage(root: &Path, path: &str) -> Result<(), String> {
    run(root, &["add".to_owned(), "--".to_owned(), path.to_owned()]).map(|_| ())
}

/// Takes the changes of one file out of the staging area.
///
/// The file itself is not touched: only the index is, so the file goes back
/// to being a change that is not staged.
///
/// `git restore` needs git 2.23; the older way of saying the same thing is
/// the reset, and it is tried when the restore is refused.
pub fn unstage(root: &Path, path: &str) -> Result<(), String> {
    let restored = run(
        root,
        &[
            "restore".to_owned(),
            "--staged".to_owned(),
            "--".to_owned(),
            path.to_owned(),
        ],
    );
    match restored {
        Ok(_) => Ok(()),
        Err(_) => run(
            root,
            &[
                "reset".to_owned(),
                "-q".to_owned(),
                "HEAD".to_owned(),
                "--".to_owned(),
                path.to_owned(),
            ],
        )
        .map(|_| ()),
    }
}

/// The commits of the repository, the newest first.
///
/// The number that names the commit and the message of it are what is
/// wanted; the rest of what git says is not shown.
pub fn commits(root: &Path, count: usize) -> Result<Vec<GitCommit>, String> {
    let output = run(
        root,
        &[
            "log".to_owned(),
            "--format=%h %s".to_owned(),
            format!("-n {count}"),
        ],
    )?;
    let mut commits = Vec::new();
    for line in output.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        // The number of the commit and its message are separated by a space.
        let (id, message) = match line.split_once(' ') {
            Some((id, message)) => (id.to_owned(), message.to_owned()),
            None => (line.to_owned(), String::new()),
        };
        commits.push(GitCommit { id, message });
    }
    Ok(commits)
}

/// What one commit changed.
pub fn show(root: &Path, id: &str) -> Result<String, String> {
    run(root, &["show".to_owned(), id.to_owned()])
}

/// Commits what is in the staging area.
///
/// What git says about the commit is returned: the number of files that
/// changed, or why there was nothing to commit.
pub fn commit(root: &Path, message: &str) -> Result<String, String> {
    run(
        root,
        &["commit".to_owned(), "-m".to_owned(), message.to_owned()],
    )
}

/// Changes the message of the last commit.
///
/// The commit is made again with the new message: what it changed stays the
/// same, only what it says about it is different.
pub fn amend(root: &Path, message: &str) -> Result<String, String> {
    run(
        root,
        &[
            "commit".to_owned(),
            "--amend".to_owned(),
            "-m".to_owned(),
            message.to_owned(),
        ],
    )
}

/// Puts the changes that are not committed away.
///
/// The changes go into a place of their own and the working copy goes back to
/// what the last commit says. The name of the place is given, so that it can
/// be found again later.
pub fn stash(root: &Path, message: Option<&str>) -> Result<String, String> {
    match message {
        Some(message) => run(
            root,
            &[
                "stash".to_owned(),
                "push".to_owned(),
                "-m".to_owned(),
                message.to_owned(),
            ],
        ),
        None => run(root, &["stash".to_owned(), "push".to_owned()]),
    }
}

/// Takes the changes that were put away back.
pub fn stash_pop(root: &Path) -> Result<String, String> {
    run(root, &["stash".to_owned(), "pop".to_owned()])
}

/// What was put away.
pub fn stashes(root: &Path) -> Result<Vec<GitStash>, String> {
    let output = run(root, &["stash".to_owned(), "list".to_owned()])?;
    Ok(parse_stashes(&output))
}

/// One thing that was put away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitStash {
    /// The name of it: `stash@{0}` is the newest one.
    pub reference: String,
    /// What it says.
    pub message: String,
}

/// Reads what was put away out of what git said.
///
/// Git writes one line for each thing: the name of it, then what it says
/// about it.
pub fn parse_stashes(output: &str) -> Vec<GitStash> {
    let mut stashes = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        let Some((reference, message)) = line.split_once(": ") else {
            continue;
        };
        stashes.push(GitStash {
            reference: reference.to_owned(),
            message: message.to_owned(),
        });
    }
    stashes
}

/// Merges a branch into the branch that is checked out.
///
/// A merge that cannot be done is said so: the files that are in the way are
/// left with the marks of the conflict in them, and the merge can be taken
/// back with [`abort_the_merge`].
pub fn merge(root: &Path, branch: &str) -> Result<String, String> {
    run(
        root,
        &[
            "merge".to_owned(),
            "--no-edit".to_owned(),
            branch.to_owned(),
        ],
    )
}

/// Takes back a merge that did not finish.
pub fn abort_the_merge(root: &Path) -> Result<String, String> {
    run(root, &["merge".to_owned(), "--abort".to_owned()])
}

/// Puts the branch that is checked out on top of another branch.
///
/// The commits of the branch that is checked out are taken off and put on top
/// of the other branch, one by one. A rebase that cannot be done is said so,
/// and it can be taken back with [`abort_the_rebase`].
pub fn rebase(root: &Path, onto: &str) -> Result<String, String> {
    run(root, &["rebase".to_owned(), onto.to_owned()])
}

/// Takes back a rebase that did not finish.
pub fn abort_the_rebase(root: &Path) -> Result<String, String> {
    run(root, &["rebase".to_owned(), "--abort".to_owned()])
}

/// The commit that two branches have in common.
///
/// It is the point where they parted: what each of them did since is on top
/// of it.
pub fn merge_base(root: &Path, ours: &str, theirs: &str) -> Result<String, String> {
    let said = run(
        root,
        &["merge-base".to_owned(), ours.to_owned(), theirs.to_owned()],
    )?;
    Ok(said.trim().to_owned())
}

/// The three sides of the change between two branches.
///
/// The three are told apart: what our branch did and what theirs did are two
/// different changes, and the commit they parted at is what both of them
/// started from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreeWays {
    /// The commit the two branches have in common.
    pub base: String,
    /// What our branch changed since that commit.
    pub ours: String,
    /// What their branch changed since that commit.
    pub theirs: String,
}

/// The three sides of the change between two branches.
///
/// What our branch did since the two parted and what their branch did are
/// two separate diffs, and the commit they parted at is what both of them
/// started from.
pub fn the_three_ways(root: &Path, ours: &str, theirs: &str) -> Result<ThreeWays, String> {
    let base = merge_base(root, ours, theirs)?;
    let our_changes = run(root, &["diff".to_owned(), base.clone(), ours.to_owned()])?;
    let their_changes = run(root, &["diff".to_owned(), base.clone(), theirs.to_owned()])?;
    Ok(ThreeWays {
        base,
        ours: our_changes,
        theirs: their_changes,
    })
}

/// The branches of the repository: the ones that are here and the ones that
/// are on the remotes.
pub fn branches(root: &Path) -> Result<Vec<Branch>, String> {
    let output = run(
        root,
        &[
            "branch".to_owned(),
            "-a".to_owned(),
            "--format=%(HEAD)|%(refname)|%(upstream:short)".to_owned(),
        ],
    )?;
    Ok(parse_branches(&output))
}

/// The remotes of the repository.
pub fn remotes(root: &Path) -> Result<Vec<Remote>, String> {
    let output = run(root, &["remote".to_owned(), "-v".to_owned()])?;
    Ok(parse_remotes(&output))
}

/// The branch the program is on.
///
/// There is no branch yet in a repository that has no commit; that is said
/// by an empty name, and not by an error.
pub fn current_branch(root: &Path) -> Result<String, String> {
    let output = run(
        root,
        &[
            "rev-parse".to_owned(),
            "--abbrev-ref".to_owned(),
            "HEAD".to_owned(),
        ],
    )?;
    let name = output.trim();
    Ok(if name == "HEAD" {
        String::new()
    } else {
        name.to_owned()
    })
}

/// Goes to another branch.
///
/// `git switch` needs git 2.23; the older way of saying the same thing is
/// the checkout, and it is tried when the switch is refused.
pub fn switch_to(root: &Path, name: &str) -> Result<(), String> {
    match run(root, &["switch".to_owned(), name.to_owned()]) {
        Ok(_) => Ok(()),
        Err(_) => run(root, &["checkout".to_owned(), name.to_owned()]).map(|_| ()),
    }
}

/// Goes to a branch that is on a remote.
///
/// A branch that is on a remote is not here yet: a local branch that follows
/// it is made, and the program goes to that one. The other way round — asking
/// git to switch to the branch on the remote — leaves the repository in a
/// detached head, and the program would be nowhere in particular.
pub fn switch_to_a_remote(root: &Path, remote_branch: &str) -> Result<String, String> {
    // The local branch is named after the branch on the remote: the remote's
    // "origin/main" is the local "main", and the remote's "origin/feature/x"
    // is the local "feature/x".
    let name = match remote_branch.split_once('/') {
        Some((_, branch)) => branch,
        None => remote_branch,
    };
    // A local branch of that name may already be there: then it is enough to
    // go to it.
    if branches(root)?
        .iter()
        .any(|branch| !branch.remote && branch.name == name)
    {
        switch_to(root, name)?;
        return Ok(name.to_owned());
    }
    // Otherwise it is made, and it follows the branch on the remote.
    match run(
        root,
        &[
            "switch".to_owned(),
            "--track".to_owned(),
            remote_branch.to_owned(),
        ],
    ) {
        Ok(_) => Ok(name.to_owned()),
        Err(_) => {
            // The older git has no switch; the checkout is the way of saying
            // the same thing there.
            run(
                root,
                &[
                    "checkout".to_owned(),
                    "-b".to_owned(),
                    name.to_owned(),
                    remote_branch.to_owned(),
                ],
            )?;
            Ok(name.to_owned())
        }
    }
}

/// Makes a branch and goes to it.
///
/// The older git has no switch, and the checkout is the way of saying the
/// same thing there.
pub fn create_branch(root: &Path, name: &str) -> Result<(), String> {
    match run(
        root,
        &["switch".to_owned(), "-c".to_owned(), name.to_owned()],
    ) {
        Ok(_) => Ok(()),
        Err(_) => run(
            root,
            &["checkout".to_owned(), "-b".to_owned(), name.to_owned()],
        )
        .map(|_| ()),
    }
}

/// Takes what the remotes have, without changing anything here.
///
/// Without a remote, every remote is taken from.
pub fn fetch(root: &Path, remote: Option<&str>) -> Result<String, String> {
    match remote {
        Some(name) => run(root, &["fetch".to_owned(), name.to_owned()]),
        None => run(root, &["fetch".to_owned(), "--all".to_owned()]),
    }
}

/// Brings what the remote has into the branch that is checked out.
///
/// Only a fast-forward is done: a merge would open a window of its own to
/// write the message in, and the editor has no such window. When the
/// branches have gone apart, git says so and nothing is changed.
///
/// The remote and the branch are named when they are known. A branch that
/// does not follow a remote yet has no upstream, and plain `git pull` would
/// only say that it does not know what to merge; naming them says what is
/// meant and lets the change come in.
pub fn pull(root: &Path, remote: Option<&str>, branch: Option<&str>) -> Result<String, String> {
    let mut args = vec!["pull".to_owned(), "--ff-only".to_owned()];
    if let Some(name) = remote {
        args.push(name.to_owned());
    }
    if let Some(name) = branch {
        args.push(name.to_owned());
    }
    run(root, &args)
}

/// Sends what is here to the remote.
///
/// The branch is named so that it goes where the person wants it to go, and
/// not to whatever the remote thinks the branch is called.
pub fn push(root: &Path, remote: Option<&str>, branch: &str) -> Result<String, String> {
    match remote {
        Some(name) => run(
            root,
            &["push".to_owned(), name.to_owned(), branch.to_owned()],
        ),
        None => run(root, &["push".to_owned()]),
    }
}

/// Runs a git command in the repository and returns what it said.
pub fn run(root: &Path, args: &[impl AsRef<str>]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args.iter().map(|argument| argument.as_ref()))
        .current_dir(root)
        // Git is given nothing to read: a remote that asks for a password
        // would wait for an answer that never comes, and the editor would
        // hang with the window open. Without the answer, git says that it
        // could not ask, and the panel says that back.
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("git 起不来：{error}"))?;
    if !output.status.success() {
        // Git says why it failed in either of the two streams: `git commit`
        // writes "nothing to commit" to the output, and other commands write
        // their complaint to the error. The person has to be told which one
        // it was, so both are read.
        let said = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let out = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let said = if said.is_empty() { out } else { said };
        return Err(if said.is_empty() {
            format!("git 失败了（退出码 {:?}）", output.status.code())
        } else {
            said
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

pub fn is_clone_url(url: &str) -> bool {
    if url.chars().any(char::is_whitespace) {
        return false;
    }
    if let Some(rest) = url.strip_prefix("https://") {
        return rest.split_once('/').is_some_and(|(host, path)| {
            !host.is_empty() && !host.contains('@') && !path.is_empty()
        });
    }
    if let Some(rest) = url.strip_prefix("ssh://") {
        return rest
            .split_once('/')
            .is_some_and(|(host, path)| !host.is_empty() && !path.is_empty());
    }
    url.strip_prefix("git@")
        .and_then(|rest| rest.split_once(':'))
        .is_some_and(|(host, path)| !host.is_empty() && !host.contains('/') && !path.is_empty())
}

pub fn clone_repository(url: &str, destination: &Path) -> Result<(), String> {
    if !is_clone_url(url) {
        return Err("A Git HTTPS or SSH URL is required.".to_owned());
    }
    match destination.symlink_metadata() {
        Ok(_) => return Err("The destination already exists. Choose a new folder.".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.to_string()),
    }
    if !destination.parent().is_some_and(Path::is_dir) {
        return Err("The destination's parent folder does not exist.".to_owned());
    }
    let output = Command::new("git")
        .args([
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "protocol.ssh.allow=always",
            "clone",
            "--",
            url,
        ])
        .arg(destination)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("Could not start Git: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(stderr
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Git exited with {}", output.status)))
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::scratch_dir;

    /// A repository of its own, with a name to commit under.
    ///
    /// Nothing comes back when git cannot be started here: the checks that
    /// need it are not run at all.
    fn repository(name: &str) -> Option<PathBuf> {
        let directory = scratch_dir(name);
        if git_is_blocked() {
            return None;
        }
        run(&directory, &["init", "--quiet"]).expect("the repository is made");
        run(&directory, &["config", "user.email", "check@example.com"]).expect("the email is set");
        run(&directory, &["config", "user.name", "check"]).expect("the name is set");
        Some(directory)
    }

    /// A repository of its own, with one commit in it.
    fn repository_with_a_commit(name: &str) -> Option<PathBuf> {
        let directory = repository(name)?;
        write(&directory, "notes.txt", "the first line\n");
        run(&directory, &["add", "notes.txt"]).expect("the file is added");
        run(&directory, &["commit", "-m", "the first one"]).expect("the commit is made");
        Some(directory)
    }

    /// A remote of its own: a bare repository is one that has nothing in it
    /// but the history, and it is what a remote is.
    ///
    /// The remote is a folder on this machine: the checks push to it and
    /// pull from it without asking anything of the network.
    fn remote_repository(name: &str) -> Option<PathBuf> {
        let directory = scratch_dir(name);
        if git_is_blocked() {
            return None;
        }
        run(&directory, &["init", "--quiet", "--bare"]).expect("the remote is made");
        Some(directory)
    }

    /// Writes a file into the repository.
    fn write(directory: &Path, name: &str, text: &str) {
        std::fs::write(directory.join(name), text).expect("the file is written");
    }

    #[test]
    fn the_root_of_a_repository_is_the_folder_with_the_git_directory() {
        let Some(directory) = repository("git-root") else {
            return;
        };
        write(&directory, "main.rs", "fn main() {}\n");

        let root = repository_root(&directory.join("main.rs")).expect("there is a repository");
        assert_eq!(root, directory);

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_changed_file_is_in_the_status() {
        let Some(directory) = repository("git-status") else {
            return;
        };
        write(&directory, "main.rs", "fn main() {}\n");
        run(&directory, &["add", "main.rs"]).expect("the file is added");
        run(&directory, &["commit", "-m", "the first one"]).expect("the commit is made");

        // Nothing changed yet.
        let before = status(&directory).expect("the status is read");
        assert!(before.entries.is_empty());

        write(&directory, "main.rs", "fn main() { let x = 1; }\n");
        let after = status(&directory).expect("the status is read");
        assert_eq!(after.entries.len(), 1);
        assert_eq!(after.entries[0].path, "main.rs");
        assert_eq!(after.entries[0].state, "M");
        assert!(!after.entries[0].staged, "the change is not staged yet");

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_staged_file_is_staged_in_the_status() {
        let Some(directory) = repository("git-stage") else {
            return;
        };
        write(&directory, "main.rs", "fn main() {}\n");
        run(&directory, &["add", "main.rs"]).expect("the file is added");
        run(&directory, &["commit", "-m", "the first one"]).expect("the commit is made");

        write(&directory, "main.rs", "fn main() { let x = 1; }\n");
        stage(&directory, "main.rs").expect("the file is staged");

        let status = status(&directory).expect("the status is read");
        assert_eq!(status.entries.len(), 1);
        assert!(status.entries[0].staged, "the change is staged");

        let _ = std::fs::remove_dir_all(&directory);
    }

    /// A file that is changed in the staging area and in the working tree
    /// is two changes, and both of them are seen.
    ///
    /// Git writes both of them in one line (`MM`), but the half that is
    /// staged and the half that is not are two different changes: the
    /// person has to be able to stage the one and leave the other alone.
    #[test]
    fn a_file_that_is_changed_twice_is_two_changes() {
        let entries = parse_status("MM notes.txt\n");

        assert_eq!(entries.len(), 2, "the file is two changes: {entries:?}");
        assert_eq!(entries[0].path, "notes.txt");
        assert_eq!(entries[0].state, "M");
        assert!(entries[0].staged, "the first half is staged");
        assert_eq!(entries[1].path, "notes.txt");
        assert_eq!(entries[1].state, "M");
        assert!(!entries[1].staged, "the second half is not staged");
    }

    /// A file that is in conflict is not a change that is staged.
    ///
    /// Git cannot say which of the two sides is the right one, so the file
    /// is in a group of its own and it is never in the group of the
    /// changes that are staged.
    #[test]
    fn a_file_that_is_in_conflict_is_not_staged() {
        for line in ["UU notes.txt", "AA notes.txt", "DD notes.txt"] {
            let entries = parse_status(&format!("{line}\n"));

            assert_eq!(entries.len(), 1, "the file is one change: {line}");
            assert_eq!(entries[0].path, "notes.txt");
            assert_eq!(
                entries[0].state, CONFLICT,
                "the file is in conflict: {line}"
            );
            assert!(!entries[0].staged, "a conflict is not staged: {line}");
            assert!(entries[0].is_conflict(), "the file is in conflict: {line}");
            assert_eq!(
                the_group_of(&entries[0]),
                ChangeGroup::Conflicts,
                "the file is in the group of the conflicts: {line}"
            );
        }
    }

    /// A file that is changed only in the working tree is one change.
    ///
    /// This is the ordinary case, and it must not change: a file that is
    /// not staged is in the group of the changes that are not staged, and
    /// it is there once.
    #[test]
    fn a_file_that_is_changed_only_in_the_working_tree_is_one_change() {
        let entries = parse_status(" M notes.txt\n");

        assert_eq!(entries.len(), 1, "the file is one change: {entries:?}");
        assert_eq!(entries[0].path, "notes.txt");
        assert_eq!(entries[0].state, "M");
        assert!(!entries[0].staged, "the change is not staged");
        assert_eq!(
            the_group_of(&entries[0]),
            ChangeGroup::Unstaged,
            "the change is in the group of the changes that are not staged"
        );
    }

    /// The changes of a file that is changed twice are in two groups.
    ///
    /// The panel shows the two halves of the file apart: the half that is
    /// staged can be taken back, the half that is not can be staged.
    #[test]
    fn the_two_halves_of_a_file_are_in_two_groups() {
        let entries = parse_status("MM notes.txt\n");

        let staged = the_changes_of_the_group(&entries, ChangeGroup::Staged);
        let unstaged = the_changes_of_the_group(&entries, ChangeGroup::Unstaged);
        let conflicts = the_changes_of_the_group(&entries, ChangeGroup::Conflicts);

        assert_eq!(staged.len(), 1, "the staged half is there");
        assert_eq!(unstaged.len(), 1, "the half that is not staged is there");
        assert!(conflicts.is_empty(), "the file is not in conflict");
        assert_eq!(staged[0].path, "notes.txt");
        assert_eq!(unstaged[0].path, "notes.txt");
    }

    /// A file that is not under version control is not a change of its own.
    ///
    /// It is a file that git does not know yet, and it is in the group of
    /// the changes that are not staged.
    #[test]
    fn a_file_that_git_does_not_know_yet_is_not_staged() {
        let entries = parse_status("?? new.txt\n");

        assert_eq!(entries.len(), 1, "the file is one change: {entries:?}");
        assert_eq!(entries[0].state, "??");
        assert!(!entries[0].staged, "the file is not staged");
        assert_eq!(
            the_group_of(&entries[0]),
            ChangeGroup::Unstaged,
            "the file is in the group of the changes that are not staged"
        );
    }

    /// A file that is only staged is one change, in the group of the
    /// changes that are staged.
    #[test]
    fn a_file_that_is_only_staged_is_one_change() {
        let entries = parse_status("M  notes.txt\n");

        assert_eq!(entries.len(), 1, "the file is one change: {entries:?}");
        assert_eq!(entries[0].state, "M");
        assert!(entries[0].staged, "the change is staged");
        assert_eq!(
            the_group_of(&entries[0]),
            ChangeGroup::Staged,
            "the change is in the group of the changes that are staged"
        );
    }

    #[test]
    fn the_diff_of_a_file_says_what_changed() {
        let Some(directory) = repository("git-diff") else {
            return;
        };
        write(&directory, "main.rs", "fn main() {}\n");
        run(&directory, &["add", "main.rs"]).expect("the file is added");
        run(&directory, &["commit", "-m", "the first one"]).expect("the commit is made");

        write(&directory, "main.rs", "fn main() { let x = 1; }\n");
        let working = diff(&directory, "main.rs", false).expect("the diff is read");
        assert!(working.contains("let x = 1;"), "got {working}");

        // The diff of the staging area is empty until the file is staged.
        let staged = diff(&directory, "main.rs", true).expect("the diff is read");
        assert!(staged.trim().is_empty(), "got {staged}");

        let _ = std::fs::remove_dir_all(&directory);
    }

    /// A diff with two pieces of change, as git writes it.
    const A_DIFF_WITH_TWO_PIECES: &str = "\
diff --git a/notes.txt b/notes.txt
index f384549..67ca403 100644
--- a/notes.txt
+++ b/notes.txt
@@ -1 +1 @@
-one
+ONE
@@ -3 +3 @@ two
-three
+THREE
";

    /// A repository with a file that has two changes in it.
    ///
    /// The changes are in two places of the file, so that git makes two pieces
    /// of them: a change that is next to another one is a single change.
    fn repository_with_two_changes(name: &str) -> Option<PathBuf> {
        let directory = repository_with_a_commit(name)?;
        write(&directory, "notes.txt", "one\ntwo\nthree\nfour\n");
        run(&directory, &["add", "notes.txt"]).expect("the file is added");
        run(&directory, &["commit", "-m", "the second one"]).expect("the commit is made");
        write(&directory, "notes.txt", "ONE\ntwo\nTHREE\nfour\n");
        Some(directory)
    }

    #[test]
    fn a_diff_is_split_into_the_pieces_of_it() {
        let patches = the_patches_of(A_DIFF_WITH_TWO_PIECES);

        assert_eq!(patches.len(), 2, "the diff has two pieces");
        // Every piece keeps the header of the file: git has to know which
        // file the piece is about.
        for patch in &patches {
            assert!(
                patch
                    .patch
                    .starts_with("diff --git a/notes.txt b/notes.txt\n"),
                "got {}",
                patch.patch
            );
            assert!(
                patch.patch.contains("--- a/notes.txt\n"),
                "got {}",
                patch.patch
            );
            assert!(
                patch.patch.contains("+++ b/notes.txt\n"),
                "got {}",
                patch.patch
            );
        }
        // The first piece is the change of the first line.
        assert_eq!(patches[0].lines, 1..2);
        assert!(
            patches[0].patch.contains("@@ -1 +1 @@\n-one\n+ONE\n"),
            "got {}",
            patches[0].patch
        );
        assert!(
            !patches[0].patch.contains("THREE"),
            "the second piece is not in the first one: got {}",
            patches[0].patch
        );
        // The second piece is the change of the third line.
        assert_eq!(patches[1].lines, 3..4);
        assert!(
            patches[1]
                .patch
                .contains("@@ -3 +3 @@ two\n-three\n+THREE\n"),
            "got {}",
            patches[1].patch
        );
        assert!(
            !patches[1].patch.contains("+ONE"),
            "the first piece is not in the second one: got {}",
            patches[1].patch
        );
        // The title says what the piece is about.
        assert_eq!(patches[0].title, "ONE");
        assert_eq!(patches[1].title, "THREE");
    }

    /// A repository with two branches that went their own ways.
    ///
    /// The two branches changed the same line in different ways, so that a
    /// merge of the two cannot be done.
    fn repository_with_two_branches(name: &str) -> Option<PathBuf> {
        let directory = repository_with_a_commit(name)?;
        write(&directory, "notes.txt", "one\ntwo\n");
        run(&directory, &["add", "notes.txt"]).expect("the file is added");
        run(&directory, &["commit", "-m", "the second one"]).expect("the commit is made");
        let main = current_branch(&directory).expect("the branch is known");
        // The other branch is made first: the two branches part here.
        run(&directory, &["branch", "other"]).expect("the branch is made");
        // The branch that is checked out changes the first line.
        write(&directory, "notes.txt", "OURS\ntwo\n");
        run(&directory, &["commit", "-am", "ours"]).expect("the commit is made");
        // The other branch changes the same line in another way.
        run(&directory, &["checkout", "other"]).expect("the branch is gone to");
        write(&directory, "notes.txt", "THEIRS\ntwo\n");
        run(&directory, &["commit", "-am", "theirs"]).expect("the commit is made");
        run(&directory, &["checkout", &main]).expect("the branch is gone back to");
        Some(directory)
    }

    /// The text of a file, with the ends of its lines made the same.
    ///
    /// Git writes the lines of a file the way the machine wants them: on
    /// Windows they end with a carriage return. The checks are about what the
    /// file says, not about how the ends of its lines are written.
    fn the_text_of(directory: &Path, name: &str) -> String {
        let text = std::fs::read_to_string(directory.join(name)).expect("the file is read");
        text.replace("\r\n", "\n")
    }

    #[test]
    fn the_message_of_the_last_commit_can_be_changed() {
        let Some(directory) = repository_with_a_commit("git-amend") else {
            return;
        };

        amend(&directory, "the better message").expect("the commit is made again");

        let commits = commits(&directory, 1).expect("the commits are read");
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].message, "the better message");

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_changes_that_are_not_committed_can_be_put_away_and_taken_back() {
        let Some(directory) = repository_with_a_commit("git-stash") else {
            return;
        };
        write(&directory, "notes.txt", "the first line\nthe second line\n");

        stash(&directory, Some("wip")).expect("the changes are put away");

        // The working copy is back to what the commit says.
        let text = the_text_of(&directory, "notes.txt");
        assert_eq!(text, "the first line\n");

        // What was put away is known.
        let put_away = stashes(&directory).expect("what was put away is read");
        assert_eq!(put_away.len(), 1);
        assert_eq!(put_away[0].reference, "stash@{0}");
        assert!(
            put_away[0].message.contains("wip"),
            "got {}",
            put_away[0].message
        );

        // The changes come back.
        stash_pop(&directory).expect("the changes are taken back");
        let text = the_text_of(&directory, "notes.txt");
        assert_eq!(text, "the first line\nthe second line\n");

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn what_was_put_away_is_read_out_of_what_git_said() {
        let put_away =
            parse_stashes("stash@{0}: On master: wip one\nstash@{1}: On master: wip two\n");

        assert_eq!(put_away.len(), 2);
        assert_eq!(put_away[0].reference, "stash@{0}");
        assert_eq!(put_away[0].message, "On master: wip one");
        assert_eq!(put_away[1].reference, "stash@{1}");
        assert_eq!(put_away[1].message, "On master: wip two");
    }

    #[test]
    fn a_branch_can_be_merged_into_the_branch_that_is_checked_out() {
        let Some(directory) = repository_with_two_branches("git-merge") else {
            return;
        };

        // The two branches changed the same line: the merge cannot be done.
        let said = merge(&directory, "other");
        assert!(said.is_err(), "the merge is refused: {said:?}");

        // The merge can be taken back.
        abort_the_merge(&directory).expect("the merge is taken back");
        let text = the_text_of(&directory, "notes.txt");
        assert_eq!(text, "OURS\ntwo\n");

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_branch_that_is_checked_out_can_be_put_on_top_of_another_one() {
        let Some(directory) = repository_with_two_branches("git-rebase") else {
            return;
        };

        let said = rebase(&directory, "other");
        assert!(said.is_err(), "the rebase is refused: {said:?}");

        abort_the_rebase(&directory).expect("the rebase is taken back");
        let text = the_text_of(&directory, "notes.txt");
        assert_eq!(text, "OURS\ntwo\n");

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_three_sides_of_a_change_between_two_branches_are_told_apart() {
        let Some(directory) = repository_with_two_branches("git-three-ways") else {
            return;
        };
        let main = current_branch(&directory).expect("the branch is known");

        let three = the_three_ways(&directory, &main, "other").expect("the three sides are read");

        assert!(
            !three.base.is_empty(),
            "the two branches have a commit in common"
        );
        assert!(three.ours.contains("OURS"), "got {}", three.ours);
        assert!(!three.ours.contains("THEIRS"), "got {}", three.ours);
        assert!(three.theirs.contains("THEIRS"), "got {}", three.theirs);
        assert!(!three.theirs.contains("OURS"), "got {}", three.theirs);

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn one_piece_of_a_change_can_be_staged_on_its_own() {
        let Some(directory) = repository_with_two_changes("git-hunk-stage") else {
            return;
        };

        stage_a_hunk(&directory, "notes.txt", 0).expect("the first piece is staged");

        // The staging area has the first change and not the second one.
        let staged = diff(&directory, "notes.txt", true).expect("the diff is read");
        assert!(staged.contains("ONE"), "got {staged}");
        assert!(!staged.contains("THREE"), "got {staged}");

        // The file on the disk is not touched at all.
        let text = std::fs::read_to_string(directory.join("notes.txt")).expect("the file is read");
        assert_eq!(text, "ONE\ntwo\nTHREE\nfour\n");

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn one_piece_of_a_staged_change_can_be_left_out_of_the_staging_area() {
        let Some(directory) = repository_with_two_changes("git-hunk-unstage") else {
            return;
        };
        stage(&directory, "notes.txt").expect("the file is staged");

        unstage_a_hunk(&directory, "notes.txt", 0).expect("the first piece is left out");

        let staged = diff(&directory, "notes.txt", true).expect("the diff is read");
        assert!(!staged.contains("ONE"), "got {staged}");
        assert!(staged.contains("THREE"), "got {staged}");

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_commit_takes_the_changes_out_of_the_status() {
        let Some(directory) = repository("git-commit") else {
            return;
        };
        write(&directory, "main.rs", "fn main() {}\n");
        run(&directory, &["add", "main.rs"]).expect("the file is added");
        run(&directory, &["commit", "-m", "the first one"]).expect("the commit is made");

        write(&directory, "main.rs", "fn main() { let x = 1; }\n");
        stage(&directory, "main.rs").expect("the file is staged");
        let said = commit(&directory, "the second one").expect("the commit is made");
        assert!(!said.is_empty(), "git says what it did");

        let status = status(&directory).expect("the status is read");
        assert!(status.entries.is_empty(), "got {:?}", status.entries);

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_commit_with_nothing_staged_says_so() {
        let Some(directory) = repository("git-nothing-to-commit") else {
            return;
        };
        let said = commit(&directory, "nothing to commit").expect_err("there is nothing to commit");
        assert!(
            said.contains("nothing to commit") || said.contains("没有"),
            "got {said}"
        );

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_staged_file_can_be_taken_out_of_the_staging_area() {
        let Some(directory) = repository("git-unstage") else {
            return;
        };
        write(&directory, "main.rs", "fn main() {}\n");
        run(&directory, &["add", "main.rs"]).expect("the file is added");
        run(&directory, &["commit", "-m", "the first one"]).expect("the commit is made");

        write(&directory, "main.rs", "fn main() { let x = 1; }\n");
        stage(&directory, "main.rs").expect("the file is staged");
        assert!(status(&directory).expect("the status is read").entries[0].staged);

        unstage(&directory, "main.rs").expect("the file is taken out of the staging area");

        let status = status(&directory).expect("the status is read");
        assert_eq!(status.entries.len(), 1, "the file is still there");
        assert!(
            !status.entries[0].staged,
            "the change is not staged any more"
        );

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_commits_of_the_repository_are_known() {
        let Some(directory) = repository("git-log") else {
            return;
        };
        write(&directory, "main.rs", "fn main() {}\n");
        run(&directory, &["add", "main.rs"]).expect("the file is added");
        run(&directory, &["commit", "-m", "the first one"]).expect("the commit is made");

        let commits = commits(&directory, 10).expect("the commits are read");
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].message, "the first one");
        assert!(!commits[0].id.is_empty(), "the commit has a number");

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn what_a_commit_changed_is_known() {
        let Some(directory) = repository("git-show") else {
            return;
        };
        write(&directory, "main.rs", "fn main() {}\n");
        run(&directory, &["add", "main.rs"]).expect("the file is added");
        run(&directory, &["commit", "-m", "the first one"]).expect("the commit is made");

        write(&directory, "main.rs", "fn main() { let x = 1; }\n");
        run(&directory, &["add", "main.rs"]).expect("the file is added");
        run(&directory, &["commit", "-m", "the second one"]).expect("the commit is made");

        let commits = commits(&directory, 10).expect("the commits are read");
        let newest = commits.first().expect("there is a commit");
        assert_eq!(newest.message, "the second one", "the newest is first");

        let shown = show(&directory, &newest.id).expect("the commit is shown");
        assert!(shown.contains("let x = 1;"), "got {shown}");

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_branches_are_read_out_of_what_git_said() {
        let said = " |refs/heads/feature/one||a6c78ab\n\
                    *|refs/heads/main|origin/main|41356b7\n\
                     |refs/remotes/origin/HEAD||41356b7\n\
                     |refs/remotes/origin/main||41356b7\n";
        let branches = parse_branches(said);
        assert_eq!(
            branches.len(),
            3,
            "the pointer of the remote is not a branch"
        );

        assert_eq!(branches[0].name, "feature/one");
        assert!(!branches[0].current, "the program is not on it");
        assert!(!branches[0].remote, "it is here");
        assert_eq!(branches[0].upstream, None);

        assert_eq!(branches[1].name, "main");
        assert!(branches[1].current, "the program is on it");
        assert_eq!(branches[1].upstream.as_deref(), Some("origin/main"));
        assert_eq!(branches[1].remote_of(), Some("origin"));

        assert_eq!(branches[2].name, "origin/main");
        assert!(branches[2].remote, "it is on the remote");
        assert!(!branches[2].current);
    }

    #[test]
    fn nothing_that_git_said_is_no_branch() {
        assert!(parse_branches("").is_empty());
        assert!(parse_branches("\n\n").is_empty());
        // A reference that is neither here nor on a remote is not a branch.
        assert!(parse_branches(" |refs/tags/v1||a6c78ab\n").is_empty());
    }

    #[test]
    fn the_remotes_are_read_out_of_what_git_said() {
        let said = "origin\thttps://github.com/x/y.git (fetch)\n\
                    origin\thttps://github.com/x/y.git (push)\n\
                    other\tC:\\work\\other.git (fetch)\n\
                    other\tC:\\work\\other.git (push)\n";
        let remotes = parse_remotes(said);
        assert_eq!(
            remotes.len(),
            2,
            "the two lines of one remote are one remote"
        );

        assert_eq!(remotes[0].name, "origin");
        assert_eq!(remotes[0].fetch_url, "https://github.com/x/y.git");
        assert_eq!(remotes[0].push_url, "https://github.com/x/y.git");
        assert_eq!(
            remotes[0].address_to_write_to(),
            "https://github.com/x/y.git"
        );

        assert_eq!(remotes[1].name, "other");
        assert_eq!(remotes[1].fetch_url, "C:\\work\\other.git");
    }

    #[test]
    fn a_remote_that_has_no_address_of_its_own_is_written_to_the_one_it_is_read_from() {
        let remotes = parse_remotes("origin\thttps://github.com/x/y.git (fetch)\n");
        assert_eq!(remotes.len(), 1);
        assert_eq!(remotes[0].push_url, "");
        assert_eq!(
            remotes[0].address_to_write_to(),
            "https://github.com/x/y.git"
        );
    }

    #[test]
    fn the_branches_of_the_repository_are_known() {
        let Some(directory) = repository_with_a_commit("git-branches") else {
            return;
        };
        run(&directory, &["branch", "feature"]).expect("the branch is made");

        let branches = branches(&directory).expect("the branches are read");
        assert_eq!(branches.len(), 2, "got {branches:?}");
        let current = branches
            .iter()
            .find(|branch| branch.current)
            .expect("one is current");
        assert!(!current.name.is_empty(), "the current branch has a name");
        assert!(
            branches.iter().any(|branch| branch.name == "feature"),
            "the other branch is there: {branches:?}"
        );

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn another_branch_can_be_went_to() {
        let Some(directory) = repository_with_a_commit("git-switch") else {
            return;
        };
        run(&directory, &["branch", "feature"]).expect("the branch is made");

        switch_to(&directory, "feature").expect("the branch is gone to");
        assert_eq!(
            current_branch(&directory).expect("the branch is known"),
            "feature"
        );

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_branch_on_a_remote_is_gone_to_by_a_local_branch_that_follows_it() {
        let Some(directory) = repository_with_a_commit("git-remote-branch") else {
            return;
        };
        let Some(remote) = remote_repository("git-remote-branch-remote") else {
            return;
        };
        let address = remote.to_string_lossy().to_string();
        run(&directory, &["remote", "add", "origin", &address]).expect("the remote is added");
        // The remote has a branch that is not here: it is called "main",
        // while the branch here is called something else.
        run(&directory, &["push", "origin", "HEAD:refs/heads/main"]).expect("the branch is pushed");
        fetch(&directory, Some("origin")).expect("the remote is read");

        // The branch on the remote is not here yet: a local branch that
        // follows it is made, and the program goes to that one.
        let name = switch_to_a_remote(&directory, "origin/main").expect("the branch is gone to");
        assert_eq!(name, "main", "the local branch is named after the remote's");
        assert_eq!(
            current_branch(&directory).expect("the branch is known"),
            "main",
            "the program is on the local branch"
        );
        let said = run(&directory, &["branch", "-vv"]).expect("the branches are read");
        assert!(
            said.contains("origin/main"),
            "the local branch follows the branch on the remote: {said}"
        );

        // The second time the local branch is there already: it is enough to
        // go to it.
        let name = switch_to_a_remote(&directory, "origin/main").expect("the branch is gone to");
        assert_eq!(name, "main", "the same branch");

        let _ = std::fs::remove_dir_all(&directory);
        let _ = std::fs::remove_dir_all(&remote);
    }

    #[test]
    fn a_branch_can_be_made_and_gone_to() {
        let Some(directory) = repository_with_a_commit("git-create-branch") else {
            return;
        };

        create_branch(&directory, "made-here").expect("the branch is made");
        assert_eq!(
            current_branch(&directory).expect("the branch is known"),
            "made-here"
        );
        let branches = branches(&directory).expect("the branches are read");
        assert!(
            branches.iter().any(|branch| branch.name == "made-here"),
            "the branch is there: {branches:?}"
        );

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_remotes_of_the_repository_are_known() {
        let Some(directory) = repository_with_a_commit("git-remotes") else {
            return;
        };
        let Some(remote) = remote_repository("git-remotes-remote") else {
            return;
        };
        let address = remote.to_string_lossy().to_string();
        run(&directory, &["remote", "add", "origin", &address]).expect("the remote is added");

        let remotes = remotes(&directory).expect("the remotes are read");
        assert_eq!(remotes.len(), 1, "got {remotes:?}");
        assert_eq!(remotes[0].name, "origin");
        assert_eq!(remotes[0].fetch_url, address);
        assert_eq!(remotes[0].push_url, address);

        let _ = std::fs::remove_dir_all(&directory);
        let _ = std::fs::remove_dir_all(&remote);
    }

    #[test]
    fn what_is_here_can_be_pushed_to_the_remote() {
        let Some(directory) = repository_with_a_commit("git-push") else {
            return;
        };
        let Some(remote) = remote_repository("git-push-remote") else {
            return;
        };
        let address = remote.to_string_lossy().to_string();
        run(&directory, &["remote", "add", "origin", &address]).expect("the remote is added");

        let branch = current_branch(&directory).expect("the branch is known");
        push(&directory, Some("origin"), &branch).expect("the branch is pushed");

        // The remote has the commit now: it is read back from the remote.
        let said = run(&remote, &["log", "--format=%s"]).expect("the remote is read");
        assert!(said.contains("the first one"), "got {said}");

        let _ = std::fs::remove_dir_all(&directory);
        let _ = std::fs::remove_dir_all(&remote);
    }

    #[test]
    fn what_the_remote_has_can_be_brought_in() {
        let Some(directory) = repository_with_a_commit("git-pull") else {
            return;
        };
        let Some(remote) = remote_repository("git-pull-remote") else {
            return;
        };
        let address = remote.to_string_lossy().to_string();
        run(&directory, &["remote", "add", "origin", &address]).expect("the remote is added");
        let branch = current_branch(&directory).expect("the branch is known");
        push(&directory, Some("origin"), &branch).expect("the branch is pushed");

        // Another clone of the same remote gets a commit that is not here.
        // It is a clone and not a new repository: two repositories that were
        // made apart have no history in common, and nothing can be brought
        // in from one to the other.
        let other = scratch_dir("git-pull-other");
        let address_for_the_clone = address.replace('\\', "/");
        run(
            &scratch_dir("git-pull-clone"),
            &[
                "clone".to_owned(),
                "--quiet".to_owned(),
                address_for_the_clone,
                other.to_string_lossy().to_string(),
            ],
        )
        .expect("the repository is cloned");
        run(&other, &["config", "user.email", "check@example.com"]).expect("the email is set");
        run(&other, &["config", "user.name", "check"]).expect("the name is set");
        write(&other, "notes.txt", "the second line\n");
        run(&other, &["add", "notes.txt"]).expect("the file is added");
        run(&other, &["commit", "-m", "the second one"]).expect("the commit is made");
        push(&other, Some("origin"), &branch).expect("the commit is pushed");

        // The change is brought in here. The branch follows no remote yet, so
        // the remote and the branch are named: a plain pull would only say
        // that it does not know what to merge.
        pull(&directory, Some("origin"), Some(&branch)).expect("the remote is brought in");
        let text = std::fs::read_to_string(directory.join("notes.txt")).expect("the file is read");
        assert!(text.contains("the second line"), "got {text}");

        let _ = std::fs::remove_dir_all(&directory);
        let _ = std::fs::remove_dir_all(&remote);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn the_letters_next_to_the_files_that_changed() {
        let root = Path::new("work");
        let status = GitStatus {
            entries: vec![
                GitEntry {
                    path: Path::new("src")
                        .join("main.rs")
                        .to_string_lossy()
                        .into_owned(),
                    state: "M".to_owned(),
                    staged: false,
                },
                GitEntry {
                    path: "notes.md".to_owned(),
                    state: "??".to_owned(),
                    staged: false,
                },
            ],
            read_at: None,
        };

        let badges = badges(root, &status);

        assert_eq!(
            badges
                .get(&root.join("src").join("main.rs"))
                .map(String::as_str),
            Some("M"),
            "the file that changed has the letter of the change"
        );
        assert_eq!(
            badges.get(&root.join("src")).map(String::as_str),
            Some("M"),
            "the folder that holds it has the letter too"
        );
        assert_eq!(
            badges.get(&root.join("notes.md")).map(String::as_str),
            Some("U"),
            "a file that is not under version control has U, the letter VS Code gives it"
        );
    }

    #[test]
    fn the_most_important_change_of_a_folder_is_the_one_that_is_shown() {
        let root = Path::new("work");
        let status = GitStatus {
            entries: vec![
                GitEntry {
                    path: "new.md".to_owned(),
                    state: "??".to_owned(),
                    staged: false,
                },
                GitEntry {
                    path: "gone.rs".to_owned(),
                    state: "D".to_owned(),
                    staged: false,
                },
            ],
            read_at: None,
        };

        let badges = badges(root, &status);

        assert_eq!(
            badges.get(root).map(String::as_str),
            Some("D"),
            "the deletion is more important than the new file"
        );
    }
}
