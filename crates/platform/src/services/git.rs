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
};

use crate::theme::Palette;

/// One file that git knows has changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitEntry {
    /// The path of the file, relative to the root of the repository.
    pub path: String,
    /// What happened to the file: `M` (changed), `A` (added), `??` (not
    /// under version control), `D` (removed)...
    pub state: String,
    /// Whether the change is in the staging area.
    pub staged: bool,
}

impl GitEntry {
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
            "U" => "冲突",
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
    let mut directory = path.parent().map(Path::to_path_buf).unwrap_or_default();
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
    let output = run(root, &["status", "--porcelain"])?;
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
        let state = if staged_state == '?' {
            "??".to_owned()
        } else if staged_state == ' ' {
            worktree_state.to_string()
        } else {
            staged_state.to_string()
        };
        entries.push(GitEntry {
            path: path.to_owned(),
            state,
            staged: staged_state != ' ' && staged_state != '?',
        });
    }
    Ok(GitStatus { entries })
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
        "U" => "!",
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
    run(
        root,
        &["add".to_owned(), "--".to_owned(), path.to_owned()],
    )
    .map(|_| ())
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
        &[
            "merge-base".to_owned(),
            ours.to_owned(),
            theirs.to_owned(),
        ],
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
        &["rev-parse".to_owned(), "--abbrev-ref".to_owned(), "HEAD".to_owned()],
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
    match run(root, &["switch".to_owned(), "-c".to_owned(), name.to_owned()]) {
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
pub(crate) fn run(root: &Path, args: &[impl AsRef<str>]) -> Result<String, String> {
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
        return rest.split_once('/').is_some_and(|(host, path)| !host.is_empty() && !path.is_empty());
    }
    url.strip_prefix("git@").and_then(|rest| rest.split_once(':'))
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
        .args(["-c", "protocol.allow=never", "-c", "protocol.https.allow=always",
            "-c", "protocol.ssh.allow=always", "clone", "--", url])
        .arg(destination)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("Could not start Git: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(stderr.lines().rev().find(|line| !line.trim().is_empty())
            .map(str::to_owned).unwrap_or_else(|| format!("Git exited with {}", output.status)))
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
    CloneUrl,
    CloneDestination { url: String },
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
            input: crate::rename::RenameBox::message(format!("推到 {remote} 的 {branch}？回车确认")),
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
    scene: &mut codeweaver_render::FrameScene,
    text: &str,
    column: codeweaver_render::Rect,
    viewport: codeweaver_render::Rect,
    color: codeweaver_render::Color,
) {
    use codeweaver_render::{Rect, TextFamily, TextStyle};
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
    scene: &mut codeweaver_render::FrameScene,
    viewport: codeweaver_render::Rect,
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
    scene: &mut codeweaver_render::FrameScene,
    viewport: codeweaver_render::Rect,
    size: codeweaver_render::Size,
    panel: &GitPanel,
    measurer: &mut dyn codeweaver_ui::TextMeasurer,
    theme: &Palette,
) {
    use codeweaver_render::Rect;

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
    scene: &mut codeweaver_render::FrameScene,
    viewport: codeweaver_render::Rect,
    list: codeweaver_render::Rect,
    panel: &GitPanel,
    theme: &Palette,
) {
    use codeweaver_render::{Rect, TextFamily, TextStyle};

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
    scene: &mut codeweaver_render::FrameScene,
    viewport: codeweaver_render::Rect,
    list: codeweaver_render::Rect,
    panel: &GitPanel,
    room: usize,
    theme: &Palette,
) {
    use codeweaver_render::Rect;

    // The branches, and then the remotes.
    let shown = panel.branch_items.len().min(room);
    let first = panel
        .selected()
        .saturating_sub(shown.saturating_sub(1))
        .min(panel.branch_items.len().saturating_sub(1));
    for (index, item) in panel.branch_items.iter().enumerate().skip(first).take(shown) {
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
    scene: &mut codeweaver_render::FrameScene,
    viewport: codeweaver_render::Rect,
    list: codeweaver_render::Rect,
    panel: &GitPanel,
    room: usize,
    theme: &Palette,
) {
    use codeweaver_render::Rect;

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
    scene: &mut codeweaver_render::FrameScene,
    viewport: codeweaver_render::Rect,
    list: codeweaver_render::Rect,
    panel: &GitPanel,
    room: usize,
    theme: &Palette,
) {
    use codeweaver_render::Rect;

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
            if item.staged { "已暂存" } else { "未暂存" },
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
    scene: &mut codeweaver_render::FrameScene,
    viewport: codeweaver_render::Rect,
    list: codeweaver_render::Rect,
    panel: &GitPanel,
    room: usize,
    theme: &Palette,
) {
    use codeweaver_render::Rect;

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
fn the_diff_of_the_panel(size: codeweaver_render::Size) -> codeweaver_render::Rect {
    use codeweaver_render::Rect;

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
    scene: &mut codeweaver_render::FrameScene,
    viewport: codeweaver_render::Rect,
    diff: codeweaver_render::Rect,
    panel: &GitPanel,
    theme: &Palette,
) {
    use codeweaver_render::{Rect, TextFamily, TextStyle};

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
    scene: &mut codeweaver_render::FrameScene,
    viewport: codeweaver_render::Rect,
    diff: codeweaver_render::Rect,
    panel: &GitPanel,
    measurer: &mut dyn codeweaver_ui::TextMeasurer,
    theme: &Palette,
) {
    use codeweaver_render::{Rect, TextFamily, TextStyle};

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
    scene: &mut codeweaver_render::FrameScene,
    viewport: codeweaver_render::Rect,
    diff: codeweaver_render::Rect,
    panel: &GitPanel,
    details: &[String],
    theme: &Palette,
) {
    use codeweaver_render::Rect;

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
    scene: &mut codeweaver_render::FrameScene,
    viewport: codeweaver_render::Rect,
    size: codeweaver_render::Size,
    panel: &GitPanel,
    theme: &Palette,
) {
    use codeweaver_render::{Rect, TextFamily, TextStyle};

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
        run(&directory, &["config", "user.email", "check@example.com"])
            .expect("the email is set");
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

    /// The panel of the changes with nothing in it is drawn.
    ///
    /// A repository that has nothing changed is the normal case, not the
    /// strange one: the panel says that there is nothing, and it does not
    /// fall over while it says it.
    #[test]
    fn the_panel_with_nothing_in_it_is_drawn() {
        let mut scene = codeweaver_render::FrameScene::default();
        let size = codeweaver_render::Size::new(1200.0, 800.0);
        let viewport = codeweaver_render::Rect::new(0.0, 0.0, size.width, size.height);
        let theme = crate::theme::builtin::registry()
            .by_id_or_first("CodeWeaver Dark")
            .clone();
        let mut measurer = codeweaver_ui::MonospaceMeasurer::new(10.0);

        // The three pages of the panel: the files, the commits, the branches.
        for view in [GitView::Files, GitView::Commits, GitView::Branches] {
            let mut panel = GitPanel::new(PathBuf::from("C:/there-is-no-repository"), Vec::new());
            panel.view = view;
            draw_panel(&mut scene, viewport, size, &panel, &mut measurer, &theme.palette);
        }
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
                patch.patch.starts_with("diff --git a/notes.txt b/notes.txt\n"),
                "got {}",
                patch.patch
            );
            assert!(patch.patch.contains("--- a/notes.txt\n"), "got {}", patch.patch);
            assert!(patch.patch.contains("+++ b/notes.txt\n"), "got {}", patch.patch);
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
            patches[1].patch.contains("@@ -3 +3 @@ two\n-three\n+THREE\n"),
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
        assert!(put_away[0].message.contains("wip"), "got {}", put_away[0].message);

        // The changes come back.
        stash_pop(&directory).expect("the changes are taken back");
        let text = the_text_of(&directory, "notes.txt");
        assert_eq!(text, "the first line\nthe second line\n");

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn what_was_put_away_is_read_out_of_what_git_said() {
        let put_away = parse_stashes(
            "stash@{0}: On master: wip one\nstash@{1}: On master: wip two\n",
        );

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

        assert!(!three.base.is_empty(), "the two branches have a commit in common");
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
    fn the_pieces_of_a_change_are_told_apart_from_the_ones_that_are_staged() {
        let Some(directory) = repository_with_two_changes("git-hunk-panel") else {
            return;
        };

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
        assert!(!panel.hunks[0].staged, "the piece that is left is not staged");
        assert!(panel.hunks[1].staged, "the piece that was staged is staged");
        assert_eq!(panel.hunks[0].title, "THREE");
        assert_eq!(panel.hunks[1].title, "ONE");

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
        assert_eq!(panel.selected_commit().map(|commit| commit.id.as_str()), Some("abc1234"));

        // The picking walks the commits, not the files.
        panel.select_next();
        assert_eq!(panel.selected_commit().map(|commit| commit.id.as_str()), Some("def5678"));
        panel.select_next();
        assert_eq!(panel.selected_commit().map(|commit| commit.id.as_str()), Some("abc1234"));
    }

    #[test]
    fn the_branches_are_read_out_of_what_git_said() {
        let said = " |refs/heads/feature/one||a6c78ab\n\
                    *|refs/heads/main|origin/main|41356b7\n\
                     |refs/remotes/origin/HEAD||41356b7\n\
                     |refs/remotes/origin/main||41356b7\n";
        let branches = parse_branches(said);
        assert_eq!(branches.len(), 3, "the pointer of the remote is not a branch");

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
        assert_eq!(remotes.len(), 2, "the two lines of one remote are one remote");

        assert_eq!(remotes[0].name, "origin");
        assert_eq!(remotes[0].fetch_url, "https://github.com/x/y.git");
        assert_eq!(remotes[0].push_url, "https://github.com/x/y.git");
        assert_eq!(remotes[0].address_to_write_to(), "https://github.com/x/y.git");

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
        let current = branches.iter().find(|branch| branch.current).expect("one is current");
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
        assert_eq!(current_branch(&directory).expect("the branch is known"), "feature");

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
        run(&other, &["config", "user.email", "check@example.com"])
            .expect("the email is set");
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

        let mut scene = codeweaver_render::FrameScene::default();
        let size = codeweaver_render::Size::new(1200.0, 800.0);
        let viewport = codeweaver_render::Rect::new(0.0, 0.0, size.width, size.height);
        let theme = crate::theme::builtin::registry()
            .by_id_or_first("CodeWeaver Dark")
            .clone();
        let mut measurer = codeweaver_ui::MonospaceMeasurer::new(10.0);
        draw_panel(&mut scene, viewport, size, &panel, &mut measurer, &theme.palette);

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

    #[test]
    fn the_letters_next_to_the_files_that_changed() {
        let root = Path::new("work");
        let status = GitStatus {
            entries: vec![
                GitEntry {
                    path: Path::new("src").join("main.rs").to_string_lossy().into_owned(),
                    state: "M".to_owned(),
                    staged: false,
                },
                GitEntry {
                    path: "notes.md".to_owned(),
                    state: "??".to_owned(),
                    staged: false,
                },
            ],
        };

        let badges = badges(root, &status);

        assert_eq!(
            badges.get(&root.join("src").join("main.rs")).map(String::as_str),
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
        };

        let badges = badges(root, &status);

        assert_eq!(
            badges.get(root).map(String::as_str),
            Some("D"),
            "the deletion is more important than the new file"
        );
    }
}
