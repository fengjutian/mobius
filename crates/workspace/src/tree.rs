//! The workspace file tree: the model behind the file panel.
//!
//! The tree is a snapshot of a directory tree on disk, read lazily: only the
//! directories that are open are read, and a directory is read again when it
//! is expanded or when [`FileTree::refresh`] is called. Opening a workspace
//! therefore does not walk it.
//!
//! Two separate rules decide what enters the tree:
//!
//! * The *ignored names* list. It holds directory names that never enter the
//!   tree, at any depth: `.git`, `git`, `target`, `node_modules`, `dist`,
//!   `.venv`, `__pycache__` and `codeweaver-data` by default.
//! * The *hidden entries* rule. Every entry whose name starts with a dot is
//!   hidden by default, files as well as directories.
//!
//! Both rules are expressed by one list, so that a caller can replace them
//! together through [`FileTree::with_ignored`]. A plain entry is a directory
//! name that is skipped at any depth; the special entry `.*` stands for "every
//! name that starts with a dot". The default list is the eight directory names
//! above plus `.*`, so a list without `.*` shows hidden entries.
//!
//! The tree does not watch the file system: it is a snapshot that the caller
//! refreshes when it wants to see new files. Changes to files that are open
//! are reported by [`crate::watch`], which is a separate model.

use std::{
    cmp::Ordering,
    collections::HashMap,
    io,
    path::{Path, PathBuf},
};

/// The directory names that never enter the tree by default.
const DEFAULT_IGNORED_NAMES: &[&str] = &[
    // The repository's own bookkeeping: its config, its logs and its objects
    // are not the project, and a search that walked them would offer to
    // rewrite them.
    ".git",
    "git",
    "target",
    "node_modules",
    "dist",
    ".venv",
    "__pycache__",
    "codeweaver-data",
];

/// The ignore entry that stands for "every name that starts with a dot".
const HIDDEN_MARKER: &str = ".*";

/// What a tree node is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    File,
    Directory,
}

/// A node of the file tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeNode {
    pub name: String,
    pub path: PathBuf,
    pub kind: NodeKind,
    /// The children of a directory; empty for a file. A directory that has not
    /// been expanded yet has no children.
    pub children: Vec<TreeNode>,
    /// Whether the directory is expanded. Always false for a file.
    pub expanded: bool,
    /// How deep the node is below the root; the root itself is 0.
    pub depth: usize,
}

/// The file tree of a workspace.
///
/// The tree starts with the root directory expanded, so the panel shows the
/// root's direct children right away. Everything below that is read from disk
/// when a directory is expanded.
#[derive(Clone, Debug)]
pub struct FileTree {
    worktree: crate::worktree::Worktree,
    /// The root node. It is always expanded and is never a row of the tree.
    root: TreeNode,
    /// The names that never enter the tree.
    ignored: Vec<String>,
    /// The rows of the tree, in the order they are drawn.
    visible: Vec<TreeNode>,
}

impl FileTree {
    /// A tree rooted at `root`, with the default ignore rules.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self::with_worktree(root.into(), Default::default())
    }

    fn with_worktree(root: PathBuf, worktree: crate::worktree::Worktree) -> Self {
        Self::build(root, default_ignored(), worktree)
    }

    /// A tree rooted at `root`, with `ignored` as its ignore rules.
    ///
    /// The list replaces the default one; it is not added to it. A plain entry
    /// is a directory name that is skipped at any depth, and the special entry
    /// `.*` hides every name that starts with a dot. The default list is the
    /// seven directory names plus `.*`, so a list without `.*` shows hidden
    /// entries.
    pub fn with_ignored(root: impl Into<PathBuf>, ignored: Vec<String>) -> Self {
        Self::build(root.into(), ignored, Default::default())
    }

    /// A tree that shows only the files whose name holds the needle.
    ///
    /// The tree is read from the disk, not from what is open: the person is
    /// looking for a file and does not know where it is. The folders that lead
    /// to the files that match are shown as well, because a file without the
    /// folder it is in cannot be opened.
    ///
    /// A folder whose own name holds the needle is shown with everything below
    /// it: that is the folder the person was looking for.
    pub fn filtered(root: impl Into<PathBuf>, needle: &str) -> Self {
        let root = root.into();
        let ignored = default_ignored();
        let worktree = crate::worktree::Worktree::default();
        let name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.to_string_lossy().into_owned());
        let mut node = TreeNode {
            name,
            path: root.clone(),
            kind: NodeKind::Directory,
            children: Vec::new(),
            expanded: true,
            depth: 0,
        };
        node.children = read_the_matches(&worktree, &root, 1, &ignored, needle);
        let mut tree = FileTree {
            worktree,
            root: node,
            ignored,
            visible: Vec::new(),
        };
        tree.rebuild();
        tree
    }

    /// Builds a tree whose root is expanded and already read.
    fn build(root: PathBuf, ignored: Vec<String>, worktree: crate::worktree::Worktree) -> Self {
        let name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.to_string_lossy().into_owned());
        let mut node = TreeNode {
            name,
            path: root.clone(),
            kind: NodeKind::Directory,
            children: Vec::new(),
            expanded: true,
            depth: 0,
        };
        // A root that cannot be read is not an error here: the tree starts
        // empty and fills in once the directory shows up.
        node.children = read_children(&worktree, &root, 1, &ignored).unwrap_or_default();

        let mut tree = FileTree {
            worktree,
            root: node,
            ignored,
            visible: Vec::new(),
        };
        tree.rebuild();
        tree
    }

    /// The root directory of the tree.
    pub fn root(&self) -> &Path {
        &self.root.path
    }

    /// The visible nodes, in the order they are drawn: a directory comes
    /// before its children, and the children of a directory that is not
    /// expanded are not in the list at all.
    ///
    /// The root itself is not in the list; the list holds the root's children
    /// and their descendants.
    pub fn nodes(&self) -> &[TreeNode] {
        &self.visible
    }

    /// Expands a collapsed directory or collapses an expanded one.
    /// Returns true when the tree changed.
    ///
    /// Expanding reads the directory from disk, so a directory that cannot be
    /// read is left alone and reported as "no change". The root is always
    /// expanded and cannot be collapsed; a file cannot be expanded at all.
    pub fn toggle(&mut self, path: &Path) -> bool {
        if same_path(&self.root.path, path) {
            return false;
        }

        let ignored = &self.ignored;
        let changed = match find_visible(&mut self.root, path, true) {
            None => false,
            Some(node) => {
                if node.kind != NodeKind::Directory {
                    false
                } else if node.expanded {
                    node.expanded = false;
                    true
                } else {
                    match read_children(&self.worktree, &node.path, node.depth + 1, ignored) {
                        Ok(children) => {
                            node.children = children;
                            node.expanded = true;
                            true
                        }
                        Err(_) => false,
                    }
                }
            }
        };

        if changed {
            self.rebuild();
        }
        changed
    }

    /// Whether the path is an expanded directory.
    pub fn is_expanded(&self, path: &Path) -> bool {
        if same_path(&self.root.path, path) {
            return true;
        }
        find_node(&self.root, path)
            .map(|node| node.expanded)
            .unwrap_or(false)
    }

    /// The directories that are open, below the root.
    ///
    /// The root is not in the list: it is always open, and saying it again
    /// would say nothing.
    ///
    /// The list is what the window remembers: a person who opens a folder,
    /// closes the window and comes back finds the folder open.
    pub fn expanded_paths(&self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        collect_expanded(&self.root, &mut paths);
        paths
    }

    /// Opens a directory, and the directories above it.
    ///
    /// The tree is read lazily, so a directory inside a directory that was
    /// never read is not in the tree yet: the ones above it are opened first.
    /// Returns true when the tree changed.
    pub fn expand(&mut self, path: &Path) -> bool {
        let Ok(relative) = path.strip_prefix(&self.root.path) else {
            return false;
        };
        let mut current = self.root.path.clone();
        let mut changed = false;
        for part in relative.components() {
            current = current.join(part);
            if self.is_expanded(&current) {
                continue;
            }
            // The directory above it is open by now, so it is a row of the
            // tree and it can be opened.
            if !self.toggle(&current) {
                break;
            }
            changed = true;
        }
        changed
    }

    /// Opens the directories that are named.
    pub fn expand_paths(&mut self, paths: &[PathBuf]) {
        for path in paths {
            self.expand(path);
        }
    }

    /// Re-reads the directories that are expanded, so files that appeared or
    /// disappeared show up. Returns an error when a directory cannot be read.
    ///
    /// Directories that are collapsed are left alone: their contents are read
    /// again when they are expanded.
    pub fn refresh(&mut self) -> io::Result<()> {
        let ignored = &self.ignored;
        let mut first_error = None;
        refresh_node(&self.worktree, &mut self.root, ignored, &mut first_error);
        self.rebuild();

        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    /// Collapses every directory below the root.
    pub fn collapse_all(&mut self) {
        collapse_children(&mut self.root);
        self.rebuild();
    }

    /// Whether the path is in the tree (used for hit testing and for deciding
    /// which row is highlighted).
    ///
    /// The tree knows the root, the rows it shows, and the nodes it read
    /// earlier and now hides because their directory is collapsed. A path
    /// inside a directory that was never read is not in the tree, because the
    /// tree never saw it.
    pub fn contains(&self, path: &Path) -> bool {
        find_node(&self.root, path).is_some()
    }

    /// Rebuilds the rows of the tree from the nodes.
    fn rebuild(&mut self) {
        self.visible.clear();
        collect_visible(&self.root, &mut self.visible);
    }
}

/// Several folders under one workspace.
///
/// A workspace file can name more than one folder. The file panel then shows
/// one row for each folder, and the files of that folder below it. A forest
/// of one folder shows the files of that folder directly, the way a project
/// of one folder is shown: there is no row for the folder itself.
#[derive(Clone, Debug)]
pub struct FileForest {
    /// One tree per folder, in the order the folders are named.
    trees: Vec<FileTree>,
    /// The name of each folder and whether it is open.
    ///
    /// A forest of one folder has no row for its folder, so it has no names
    /// here either.
    folders: Vec<FolderRow>,
    /// The rows of the forest, in the order they are drawn.
    visible: Vec<TreeNode>,
}

/// The row of a folder of a forest.
#[derive(Clone, Debug)]
struct FolderRow {
    /// The name the folder is shown with.
    name: String,
    /// Whether the folder is open. A folder that is closed shows no files.
    open: bool,
}

impl FileForest {
    /// A forest of one folder: the files of the folder are shown directly.
    pub fn single(root: impl Into<PathBuf>) -> Self {
        let tree = FileTree::new(root);
        let mut forest = FileForest {
            trees: vec![tree],
            folders: Vec::new(),
            visible: Vec::new(),
        };
        forest.rebuild();
        forest
    }

    /// A forest of several folders: each of them has a row of its own.
    ///
    /// The name of a folder is the one the workspace file gives it; the path is
    /// where the folder is on disk.
    pub fn many(folders: Vec<(String, PathBuf)>) -> Self {
        let worktree = crate::worktree::Worktree::default();
        let trees: Vec<FileTree> = folders
            .iter()
            .map(|(_, path)| FileTree::with_worktree(path.clone(), worktree.clone()))
            .collect();
        let rows = folders
            .iter()
            .map(|(name, _)| FolderRow {
                name: name.clone(),
                open: true,
            })
            .collect();
        let mut forest = FileForest {
            trees,
            folders: rows,
            visible: Vec::new(),
        };
        forest.rebuild();
        forest
    }

    /// A forest that shows only the files whose name holds the needle.
    ///
    /// Every root is read on its own, the way [`FileForest::many`] reads them:
    /// the names of the roots are the ones the workspace file gives. A forest
    /// of one folder has no row for its folder, the way [`FileForest::single`]
    /// has none.
    pub fn filtered(folders: Vec<(String, PathBuf)>, needle: &str) -> Self {
        let trees: Vec<FileTree> = folders
            .iter()
            .map(|(_, path)| FileTree::filtered(path.clone(), needle))
            .collect();
        let rows = if folders.len() == 1 {
            Vec::new()
        } else {
            folders
                .iter()
                .map(|(name, _)| FolderRow {
                    name: name.clone(),
                    open: true,
                })
                .collect()
        };
        let mut forest = FileForest {
            trees,
            folders: rows,
            visible: Vec::new(),
        };
        forest.rebuild();
        forest
    }

    /// The rows of the forest, in the order they are drawn.
    pub fn nodes(&self) -> &[TreeNode] {
        &self.visible
    }

    /// The folders of the forest, in the order they are named.
    pub fn worktree(&self) -> crate::worktree::Worktree {
        self.trees
            .first()
            .map(|tree| tree.worktree.clone())
            .unwrap_or_default()
    }

    pub fn roots(&self) -> Vec<&Path> {
        self.trees.iter().map(|tree| tree.root()).collect()
    }

    /// The roots of the forest, with the names they are shown with.
    ///
    /// The name of a folder of a forest is the one the workspace file gives
    /// it. A forest of one folder has no row for its folder, so its name is
    /// the name of the folder on disk.
    pub fn roots_with_their_names(&self) -> Vec<(String, PathBuf)> {
        if self.folders.is_empty() {
            return self
                .trees
                .iter()
                .map(|tree| {
                    let root = tree.root();
                    let name = root
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| root.to_string_lossy().into_owned());
                    (name, root.to_path_buf())
                })
                .collect();
        }
        self.trees
            .iter()
            .zip(self.folders.iter())
            .map(|(tree, folder)| (folder.name.clone(), tree.root().to_path_buf()))
            .collect()
    }

    /// Whether the path is one of the folders or a file inside one of them.
    pub fn contains(&self, path: &Path) -> bool {
        self.trees.iter().any(|tree| tree.contains(path))
    }

    /// Whether the path is inside one of the folders of the forest, read or
    /// not.
    ///
    /// [`FileForest::contains`] answers what the tree knows; this answers what
    /// the tree is about. The explorer uses it to tell a file that belongs to
    /// the folder it shows from a file somewhere else: the tree must not move
    /// to another folder because a file inside the one it shows was opened.
    pub fn covers(&self, path: &Path) -> bool {
        self.trees
            .iter()
            .any(|tree| same_path(tree.root(), path) || is_inside(tree.root(), path))
    }

    /// Opens a folder of the forest or closes it, and opens or closes a
    /// directory inside one of them. Returns true when the forest changed.
    ///
    /// The folder of a forest of one folder is not a row: it cannot be closed,
    /// because there would be nothing left to show.
    pub fn toggle(&mut self, path: &Path) -> bool {
        if let Some(index) = self.index_of_the_folder(path)
            && !self.folders.is_empty()
        {
            self.folders[index].open = !self.folders[index].open;
            self.rebuild();
            return true;
        }

        let Some(index) = self
            .trees
            .iter()
            .position(|tree| is_inside(tree.root(), path))
        else {
            return false;
        };
        let changed = self.trees[index].toggle(path);
        if changed {
            self.rebuild();
        }
        changed
    }

    /// Reads the folders that are open again, so that files that appeared or
    /// disappeared show up. Returns an error when a folder cannot be read.
    pub fn refresh(&mut self) -> io::Result<()> {
        let mut first_error = None;
        for tree in &mut self.trees {
            if let Err(error) = tree.refresh()
                && first_error.is_none()
            {
                first_error = Some(error);
            }
        }
        self.rebuild();
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    /// Collapses all folders and directories that can be collapsed.
    pub fn collapse_all(&mut self) {
        for tree in &mut self.trees {
            tree.collapse_all();
        }
        for folder in &mut self.folders {
            folder.open = false;
        }
        self.rebuild();
    }

    /// The directories that are open, in every folder of the forest.
    ///
    /// A folder of the forest is a row of its own: it is in the list when the
    /// row is open, so that the list says which folders were open too.
    pub fn expanded_paths(&self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        for (index, tree) in self.trees.iter().enumerate() {
            if !self.folders.is_empty() {
                if !self.folders[index].open {
                    continue;
                }
                paths.push(tree.root().to_path_buf());
            }
            paths.extend(tree.expanded_paths());
        }
        paths
    }

    /// Opens the directories that are named.
    ///
    /// A folder of the forest is open when its own path is in the list; a
    /// directory inside it is open when its path is in the list too. A folder
    /// that holds a directory that is open is open as well: the directories
    /// below it cannot be seen otherwise.
    pub fn expand_paths(&mut self, paths: &[PathBuf]) {
        for (index, tree) in self.trees.iter_mut().enumerate() {
            let inside: Vec<PathBuf> = paths
                .iter()
                .filter(|path| is_inside(tree.root(), path))
                .cloned()
                .collect();
            if !self.folders.is_empty() {
                let open =
                    !inside.is_empty() || paths.iter().any(|path| same_path(path, tree.root()));
                self.folders[index].open = open;
                if !open {
                    continue;
                }
            }
            tree.expand_paths(&inside);
        }
        self.rebuild();
    }

    /// The index of the folder that is that path.
    fn index_of_the_folder(&self, path: &Path) -> Option<usize> {
        self.trees
            .iter()
            .position(|tree| same_path(tree.root(), path))
    }

    /// Builds the rows of the forest from the trees.
    fn rebuild(&mut self) {
        self.visible.clear();
        if self.folders.is_empty() {
            // One folder: its files are shown directly, without a row for the
            // folder itself.
            if let Some(tree) = self.trees.first() {
                self.visible
                    .extend(tree.nodes().iter().cloned().map(|mut node| {
                        // The root row is hidden, so its children start at the
                        // left edge of the visible hierarchy.
                        node.depth = node.depth.saturating_sub(1);
                        node
                    }));
            }
            return;
        }
        for (index, tree) in self.trees.iter().enumerate() {
            let folder = &self.folders[index];
            if !folder.open {
                continue;
            }
            self.visible.push(TreeNode {
                name: folder.name.clone(),
                path: tree.root().to_path_buf(),
                kind: NodeKind::Directory,
                children: Vec::new(),
                expanded: true,
                depth: 0,
            });
            self.visible.extend(tree.nodes().iter().cloned());
        }
    }
}

/// The names that never enter the tree, by default.
///
/// The list is the eight directory names above plus the entry that stands for
/// every name that starts with a dot.
fn default_ignored() -> Vec<String> {
    let mut ignored: Vec<String> = DEFAULT_IGNORED_NAMES
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    ignored.push(HIDDEN_MARKER.to_owned());
    ignored
}

/// Reads the children of a directory, sorted and filtered.
fn read_children(
    worktree: &crate::worktree::Worktree,
    directory: &Path,
    depth: usize,
    ignored: &[String],
) -> io::Result<Vec<TreeNode>> {
    let mut children = Vec::new();
    for entry in worktree.entries(directory)?.iter() {
        let path = entry.path.clone();
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let is_directory = entry.kind.is_dir() || (entry.kind.is_symlink() && path.is_dir());
        if is_ignored(&name, is_directory, ignored) {
            continue;
        }
        children.push(TreeNode {
            name,
            path,
            kind: if is_directory {
                NodeKind::Directory
            } else {
                NodeKind::File
            },
            children: Vec::new(),
            expanded: false,
            depth,
        });
    }
    sort_children(&mut children);
    Ok(children)
}

/// Reads the whole subtree of a directory.
///
/// The directories are read as well, and they are open: the person asked for
/// everything below this folder, and a folder that is not read cannot be
/// opened.
fn read_the_subtree(
    worktree: &crate::worktree::Worktree,
    directory: &Path,
    depth: usize,
    ignored: &[String],
) -> Vec<TreeNode> {
    let mut children = read_children(worktree, directory, depth, ignored).unwrap_or_default();
    for child in &mut children {
        if child.kind != NodeKind::Directory {
            continue;
        }
        child.children = read_the_subtree(worktree, &child.path, depth + 1, ignored);
        child.expanded = true;
    }
    children
}

/// Reads the children of a directory that hold what the needle names.
///
/// A file is kept when its name holds the needle. A directory is kept when its
/// own name holds it — then everything below it is kept too — or when it holds
/// something that was kept: a file without the folder it is in cannot be
/// opened.
///
/// The needle is compared without regard to case, the way the name of a file
/// is looked for everywhere else.
fn read_the_matches(
    worktree: &crate::worktree::Worktree,
    directory: &Path,
    depth: usize,
    ignored: &[String],
    needle: &str,
) -> Vec<TreeNode> {
    let needle = needle.to_lowercase();
    let mut children = Vec::new();
    let Ok(entries) = worktree.entries(directory) else {
        return children;
    };
    for entry in entries.iter() {
        let path = entry.path.clone();
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let is_directory = entry.kind.is_dir() || (entry.kind.is_symlink() && path.is_dir());
        if is_ignored(&name, is_directory, ignored) {
            continue;
        }
        if is_directory {
            let whole = !needle.is_empty() && name.to_lowercase().contains(&needle);
            let inside = if whole {
                read_the_subtree(worktree, &path, depth + 1, ignored)
            } else {
                read_the_matches(worktree, &path, depth + 1, ignored, &needle)
            };
            if !whole && inside.is_empty() {
                continue;
            }
            children.push(TreeNode {
                name,
                path,
                kind: NodeKind::Directory,
                children: inside,
                expanded: true,
                depth,
            });
            continue;
        }
        if !needle.is_empty() && !name.to_lowercase().contains(&needle) {
            continue;
        }
        children.push(TreeNode {
            name,
            path,
            kind: NodeKind::File,
            children: Vec::new(),
            expanded: false,
            depth,
        });
    }
    sort_children(&mut children);
    children
}

/// The names of the directories that never enter the workspace by default.
///
/// The hidden entries are not among them: the file panel hides them, but a
/// search that missed the files of `.github` would miss a lot.
pub fn ignored_directories() -> Vec<String> {
    DEFAULT_IGNORED_NAMES
        .iter()
        .map(|name| (*name).to_owned())
        .collect()
}

/// Whether a directory of that name is kept out, by the given rules.
///
/// The names are compared without regard to case, so `Target` is skipped
/// like `target`.
pub fn is_ignored_directory(name: &str, ignored: &[String]) -> bool {
    let name = name.to_lowercase();
    ignored
        .iter()
        .filter(|entry| entry.as_str() != HIDDEN_MARKER)
        .any(|entry| entry.to_lowercase() == name)
}

/// Whether an entry is kept out of the tree.
fn is_ignored(name: &str, is_directory: bool, ignored: &[String]) -> bool {
    if is_directory && is_ignored_directory(name, ignored) {
        return true;
    }
    for entry in ignored {
        if entry == HIDDEN_MARKER && name.starts_with('.') {
            return true;
        }
    }
    false
}

/// Sorts directories before files, then by name.
fn sort_children(children: &mut [TreeNode]) {
    children.sort_by(|left, right| match (left.kind, right.kind) {
        (NodeKind::Directory, NodeKind::File) => Ordering::Less,
        (NodeKind::File, NodeKind::Directory) => Ordering::Greater,
        _ => compare_names(&left.name, &right.name),
    });
}

/// Compares names without regard to case, then by the name itself, so that
/// two entries that differ only in case keep a stable order.
fn compare_names(left: &str, right: &str) -> Ordering {
    left.to_lowercase()
        .cmp(&right.to_lowercase())
        .then_with(|| left.cmp(right))
}

/// Collects the rows of the tree: a node, then the children of a directory
/// that is expanded.
fn collect_visible(node: &TreeNode, out: &mut Vec<TreeNode>) {
    for child in &node.children {
        out.push(child.clone());
        if child.kind == NodeKind::Directory && child.expanded {
            collect_visible(child, out);
        }
    }
}

/// Collects the directories that are open, below a node.
fn collect_expanded(node: &TreeNode, out: &mut Vec<PathBuf>) {
    for child in &node.children {
        if child.kind != NodeKind::Directory || !child.expanded {
            continue;
        }
        out.push(child.path.clone());
        collect_expanded(child, out);
    }
}

/// Collapses every directory below a root while keeping its cached children.
fn collapse_children(node: &mut TreeNode) {
    for child in &mut node.children {
        if child.kind == NodeKind::Directory {
            child.expanded = false;
            collapse_children(child);
        }
    }
}

/// Finds a node anywhere in the tree.
fn find_node<'a>(node: &'a TreeNode, path: &Path) -> Option<&'a TreeNode> {
    if same_path(&node.path, path) {
        return Some(node);
    }
    for child in &node.children {
        if let Some(found) = find_node(child, path) {
            return Some(found);
        }
    }
    None
}

/// Finds a node that the tree currently shows.
///
/// `visible` says whether the node's ancestors are all expanded; a node
/// hidden behind a collapsed directory is not a row and cannot be toggled.
fn find_visible<'a>(
    node: &'a mut TreeNode,
    path: &Path,
    visible: bool,
) -> Option<&'a mut TreeNode> {
    if visible && same_path(&node.path, path) {
        return Some(node);
    }
    let children_visible = visible && node.expanded;
    for child in &mut node.children {
        if let Some(found) = find_visible(child, path, children_visible) {
            return Some(found);
        }
    }
    None
}

/// Re-reads a node and the expanded directories below it.
///
/// The state of the nodes that are still there is carried over: a directory
/// that was open stays open, and the directories below it keep their state as
/// well. The state is taken from the children that were there before the
/// read, **before** they are replaced: a read that replaced the children
/// first would forget that a directory below the node was open, and the tree
/// would close itself a moment after it was opened.
fn refresh_node(
    worktree: &crate::worktree::Worktree,
    node: &mut TreeNode,
    ignored: &[String],
    first_error: &mut Option<io::Error>,
) {
    match read_children(worktree, &node.path, node.depth + 1, ignored) {
        Ok(mut children) => {
            let mut expanded: HashMap<_, _> = std::mem::take(&mut node.children)
                .into_iter()
                .filter(|child| child.kind == NodeKind::Directory && child.expanded)
                .map(|child| (child.name, child.children))
                .collect();
            for child in &mut children {
                if child.kind != NodeKind::Directory {
                    continue;
                }
                if let Some(previous_children) = expanded.remove(&child.name) {
                    child.expanded = true;
                    child.children = previous_children;
                }
            }
            node.children = children;
        }
        Err(error) => {
            if first_error.is_none() {
                *first_error = Some(error);
            }
            return;
        }
    }

    for child in &mut node.children {
        if child.kind == NodeKind::Directory && child.expanded {
            refresh_node(worktree, child, ignored, first_error);
        }
    }
}

/// Whether two paths point at the same place.
///
/// Windows file names are not case sensitive, so a path that arrives with a
/// different case still names the same file.
fn same_path(left: &Path, right: &Path) -> bool {
    #[cfg(windows)]
    {
        left.to_string_lossy().replace('/', "\\").to_lowercase()
            == right.to_string_lossy().replace('/', "\\").to_lowercase()
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

/// Whether a path is inside a folder.
///
/// Windows file names are not case sensitive, so a path that arrives with a
/// different case is still inside the folder. The separator is part of the
/// test, so that `C:\a` is not the folder of `C:\ab`.
fn is_inside(folder: &Path, path: &Path) -> bool {
    #[cfg(windows)]
    {
        let mut folder = folder.to_string_lossy().replace('/', "\\").to_lowercase();
        if !folder.ends_with(std::path::MAIN_SEPARATOR) {
            folder.push(std::path::MAIN_SEPARATOR);
        }
        path.to_string_lossy()
            .replace('/', "\\")
            .to_lowercase()
            .starts_with(&folder)
    }
    #[cfg(not(windows))]
    {
        path.starts_with(folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A scratch directory inside the build output, empty and unique per test.
    fn scratch(name: &str) -> PathBuf {
        let directory = scratch_root().join(name);
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).expect("the scratch directory can be created");
        directory
    }

    /// Where the scratch files live: the build output, which is ignored by git.
    fn scratch_root() -> PathBuf {
        match std::env::var("CARGO_TARGET_TMPDIR") {
            Ok(directory) => PathBuf::from(directory),
            Err(_) => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/tmp"),
        }
    }

    /// Writes a file, creating the directories above it.
    fn write_file(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("the scratch directory can be created");
        }
        fs::write(path, text).expect("the scratch file can be written");
    }

    /// The names of the rows of the tree.
    fn names(tree: &FileTree) -> Vec<&str> {
        tree.nodes().iter().map(|node| node.name.as_str()).collect()
    }

    #[test]
    fn starts_with_the_root_expanded() {
        let root = scratch("tree-starts-expanded");
        write_file(&root.join("main.rs"), "fn main() {}\n");
        fs::create_dir_all(root.join("src")).unwrap();

        let tree = FileTree::new(&root);

        assert_eq!(tree.root(), root.as_path());
        assert_eq!(names(&tree), vec!["src", "main.rs"]);
        assert!(
            !tree.nodes().iter().any(|node| same_path(&node.path, &root)),
            "the root itself is not a row"
        );
        assert_eq!(tree.nodes()[0].depth, 1);
        assert_eq!(tree.nodes()[0].kind, NodeKind::Directory);
        assert_eq!(tree.nodes()[1].kind, NodeKind::File);
        assert!(tree.is_expanded(&root));
    }

    #[test]
    fn sorts_directories_before_files_and_names_case_insensitively() {
        let root = scratch("tree-sorts");
        write_file(&root.join("zebra.md"), "z\n");
        write_file(&root.join("Banana.md"), "b\n");
        fs::create_dir_all(root.join("Zoo")).unwrap();
        fs::create_dir_all(root.join("assets")).unwrap();

        let tree = FileTree::new(&root);

        // `Zoo` sorts after `assets`, even though `Z` comes before `a` when
        // the case is counted.
        assert_eq!(names(&tree), vec!["assets", "Zoo", "Banana.md", "zebra.md"]);
    }

    #[test]
    fn sorts_names_that_differ_only_in_case_by_the_name_itself() {
        // Two files that differ only in case cannot live side by side on
        // Windows, so the tie-break is checked on the comparison itself.
        assert_eq!(compare_names("Apple.md", "apple.md"), Ordering::Less);
        assert_eq!(compare_names("apple.md", "Apple.md"), Ordering::Greater);
        assert_eq!(compare_names("apple.md", "apple.md"), Ordering::Equal);
    }

    #[test]
    fn ignores_the_default_directories_at_any_depth() {
        let root = scratch("tree-ignores-directories");
        fs::create_dir_all(root.join("target")).unwrap();
        fs::create_dir_all(root.join("src").join("node_modules")).unwrap();
        fs::create_dir_all(root.join("src").join("sub").join("target")).unwrap();
        write_file(&root.join("src").join("main.rs"), "fn main() {}\n");

        let mut tree = FileTree::new(&root);

        assert_eq!(names(&tree), vec!["src"]);
        assert!(tree.toggle(&root.join("src")));
        assert_eq!(names(&tree), vec!["src", "sub", "main.rs"]);

        // The `target` directory below `sub` is ignored as well.
        assert!(tree.toggle(&root.join("src").join("sub")));
        assert_eq!(names(&tree), vec!["src", "sub", "main.rs"]);
    }

    #[test]
    fn hides_hidden_entries_by_default() {
        let root = scratch("tree-hides-hidden");
        write_file(&root.join(".hidden"), "x\n");
        fs::create_dir_all(root.join(".hidden-dir")).unwrap();
        write_file(&root.join("visible.txt"), "x\n");

        let tree = FileTree::new(&root);

        assert_eq!(names(&tree), vec!["visible.txt"]);
    }

    #[test]
    fn with_ignored_replaces_the_default_rules() {
        let root = scratch("tree-with-ignored");
        fs::create_dir_all(root.join("build")).unwrap();
        fs::create_dir_all(root.join("target")).unwrap();
        write_file(&root.join(".hidden"), "x\n");

        // The caller's list replaces the default one: `build` is skipped and
        // `target` is no longer skipped.
        let tree = FileTree::with_ignored(&root, vec!["build".to_owned()]);
        assert_eq!(names(&tree), vec!["target", ".hidden"]);

        // A list without the hidden marker shows the hidden entries.
        let tree = FileTree::with_ignored(&root, vec![HIDDEN_MARKER.to_owned()]);
        assert_eq!(names(&tree), vec!["build", "target"]);
    }

    #[test]
    fn toggling_a_file_does_nothing() {
        let root = scratch("tree-toggles-a-file");
        let file = root.join("main.rs");
        write_file(&file, "fn main() {}\n");

        let mut tree = FileTree::new(&root);

        assert!(!tree.toggle(&file));
        assert_eq!(names(&tree), vec!["main.rs"]);
        assert!(!tree.is_expanded(&file));
    }

    #[test]
    fn toggling_a_directory_reads_it_from_disk() {
        let root = scratch("tree-toggles-a-directory");
        let source = root.join("src");
        fs::create_dir_all(&source).unwrap();
        write_file(&source.join("main.rs"), "fn main() {}\n");

        let mut tree = FileTree::new(&root);
        assert_eq!(names(&tree), vec!["src"]);

        assert!(tree.toggle(&source));
        assert_eq!(names(&tree), vec!["src", "main.rs"]);
        assert_eq!(tree.nodes()[1].depth, 2);
        assert!(tree.is_expanded(&source));

        assert!(tree.toggle(&source));
        assert_eq!(names(&tree), vec!["src"]);
        assert!(!tree.is_expanded(&source));
    }

    #[test]
    fn collapsing_all_keeps_only_the_roots_children_visible() {
        let root = scratch("tree-collapse-all");
        let source = root.join("src");
        let nested = source.join("nested");
        fs::create_dir_all(&nested).unwrap();
        write_file(&nested.join("main.rs"), "fn main() {}\n");
        let mut tree = FileTree::new(&root);
        assert!(tree.toggle(&source));
        assert!(tree.toggle(&nested));

        tree.collapse_all();

        assert_eq!(names(&tree), vec!["src"]);
        assert!(!tree.is_expanded(&source));
        assert!(!tree.is_expanded(&nested));
    }

    #[test]
    fn toggling_a_directory_that_cannot_be_read_fails_without_panicking() {
        let root = scratch("tree-toggles-a-missing-directory");
        let source = root.join("src");
        fs::create_dir_all(&source).unwrap();

        let mut tree = FileTree::new(&root);

        // The directory is gone before it is ever opened.
        fs::remove_dir_all(&source).unwrap();

        assert!(!tree.toggle(&source));
        assert_eq!(names(&tree), vec!["src"]);
        assert!(!tree.is_expanded(&source));
    }

    #[test]
    fn refresh_only_reads_the_expanded_directories() {
        let root = scratch("tree-refresh");
        let source = root.join("src");
        fs::create_dir_all(&source).unwrap();
        write_file(&source.join("old.rs"), "old\n");

        let mut tree = FileTree::new(&root);
        assert!(tree.toggle(&source));
        assert_eq!(names(&tree), vec!["src", "old.rs"]);

        // A file that appears in an open directory shows up after a refresh.
        write_file(&source.join("new.rs"), "new\n");
        write_file(&root.join("top.rs"), "top\n");
        tree.refresh().unwrap();
        assert_eq!(names(&tree), vec!["src", "new.rs", "old.rs", "top.rs"]);

        // A file that appears in a closed directory stays out of the tree
        // until the directory is opened again.
        assert!(tree.toggle(&source));
        write_file(&source.join("later.rs"), "later\n");
        tree.refresh().unwrap();
        assert_eq!(names(&tree), vec!["src", "top.rs"]);

        assert!(tree.toggle(&source));
        assert_eq!(
            names(&tree),
            vec!["src", "later.rs", "new.rs", "old.rs", "top.rs"]
        );
    }

    #[test]
    fn refresh_keeps_a_nested_directory_open() {
        let root = scratch("tree-refresh-nested");
        let tools = root.join("tools");
        let fixtures = tools.join("fixtures");
        fs::create_dir_all(&fixtures).unwrap();
        write_file(&fixtures.join("alpha.txt"), "a\n");

        let mut tree = FileTree::new(&root);
        assert!(tree.toggle(&tools));
        assert!(tree.toggle(&fixtures));
        assert!(tree.is_expanded(&fixtures));

        tree.refresh().unwrap();

        assert!(tree.is_expanded(&tools), "the parent stays open");
        assert!(tree.is_expanded(&fixtures), "the child stays open");
        assert_eq!(names(&tree), vec!["tools", "fixtures", "alpha.txt"]);
    }

    #[test]
    fn refresh_reports_a_directory_that_cannot_be_read() {
        let root = scratch("tree-refresh-missing");
        write_file(&root.join("main.rs"), "fn main() {}\n");

        let mut tree = FileTree::new(&root);

        // The root itself is gone, so it cannot be read any more.
        fs::remove_dir_all(&root).unwrap();

        assert!(tree.refresh().is_err());
    }

    #[test]
    fn refresh_drops_the_entries_that_disappeared() {
        let root = scratch("tree-refresh-drops");
        let source = root.join("src");
        fs::create_dir_all(&source).unwrap();
        write_file(&source.join("old.rs"), "old\n");

        let mut tree = FileTree::new(&root);
        assert!(tree.toggle(&source));
        assert!(tree.contains(&source));

        fs::remove_dir_all(&source).unwrap();
        tree.refresh().unwrap();

        assert!(!tree.contains(&source));
        assert_eq!(names(&tree), Vec::<&str>::new());
    }

    #[test]
    fn contains_finds_the_paths_of_the_tree() {
        let root = scratch("tree-contains");
        let source = root.join("src");
        fs::create_dir_all(&source).unwrap();
        let file = source.join("main.rs");
        write_file(&file, "fn main() {}\n");
        let outside = scratch_root().join("not-in-the-tree.txt");

        let mut tree = FileTree::new(&root);

        assert!(tree.contains(&root));
        assert!(tree.contains(&source));
        // The file is inside a directory that was never opened, so the tree
        // does not know it yet.
        assert!(!tree.contains(&file));

        assert!(tree.toggle(&source));
        assert!(tree.contains(&file));
        assert!(!tree.contains(&outside));
    }

    /// The names of the rows of a forest.
    fn forest_names(forest: &FileForest) -> Vec<&str> {
        forest
            .nodes()
            .iter()
            .map(|node| node.name.as_str())
            .collect()
    }

    /// A folder with a file in it.
    fn folder_with_a_file(name: &str) -> PathBuf {
        let root = scratch(&format!("forest-{name}"));
        fs::create_dir_all(&root).unwrap();
        write_file(&root.join("main.rs"), "fn main() {}\n");
        root
    }

    #[test]
    fn a_forest_of_one_folder_shows_its_files_without_a_row_for_the_folder() {
        let root = folder_with_a_file("single");

        let forest = FileForest::single(&root);

        assert_eq!(forest_names(&forest), vec!["main.rs"]);
        assert!(
            !forest_names(&forest).contains(&root.file_name().unwrap().to_str().unwrap()),
            "the folder itself is not a row"
        );
    }

    #[test]
    fn a_forest_of_several_folders_has_a_row_for_each_of_them() {
        let first = folder_with_a_file("first");
        let second = folder_with_a_file("second");

        let forest = FileForest::many(vec![
            ("甲".to_owned(), first.clone()),
            ("乙".to_owned(), second.clone()),
        ]);

        assert_eq!(
            forest_names(&forest),
            vec!["甲", "main.rs", "乙", "main.rs"]
        );
        assert_eq!(forest.nodes()[0].depth, 0, "the folder is the first level");
        assert_eq!(forest.nodes()[1].depth, 1, "the files are below it");
    }

    #[test]
    fn a_folder_that_is_closed_shows_no_files() {
        let first = folder_with_a_file("closed");
        let second = folder_with_a_file("closed-other");

        let mut forest = FileForest::many(vec![
            ("甲".to_owned(), first.clone()),
            ("乙".to_owned(), second.clone()),
        ]);

        assert!(forest.toggle(&first));
        assert_eq!(forest_names(&forest), vec!["乙", "main.rs"]);

        // The folder can be opened again.
        assert!(forest.toggle(&first));
        assert_eq!(
            forest_names(&forest),
            vec!["甲", "main.rs", "乙", "main.rs"]
        );
    }

    #[test]
    fn the_folder_of_a_forest_of_one_cannot_be_closed() {
        let root = folder_with_a_file("only-one");

        let mut forest = FileForest::single(&root);

        assert!(!forest.toggle(&root));
        assert_eq!(forest_names(&forest), vec!["main.rs"]);
    }

    #[test]
    fn a_directory_inside_a_folder_is_opened_and_closed() {
        let root = folder_with_a_file("inside");
        let source = root.join("src");
        fs::create_dir_all(&source).unwrap();
        write_file(&source.join("lib.rs"), "pub fn f() {}\n");

        let mut forest = FileForest::many(vec![("甲".to_owned(), root.clone())]);

        assert_eq!(forest_names(&forest), vec!["甲", "src", "main.rs"]);
        assert!(forest.toggle(&source));
        assert_eq!(
            forest_names(&forest),
            vec!["甲", "src", "lib.rs", "main.rs"]
        );
        assert!(forest.toggle(&source));
        assert_eq!(forest_names(&forest), vec!["甲", "src", "main.rs"]);
    }

    #[test]
    fn the_roots_of_the_forest_are_the_folders() {
        let first = folder_with_a_file("roots-first");
        let second = folder_with_a_file("roots-second");

        let forest = FileForest::many(vec![
            ("甲".to_owned(), first.clone()),
            ("乙".to_owned(), second.clone()),
        ]);

        assert_eq!(forest.roots(), vec![first.as_path(), second.as_path()]);
        assert!(forest.contains(&first));
        assert!(!forest.contains(&root_that_is_not_in_the_forest()));
    }

    #[test]
    fn a_forest_covers_the_files_below_its_folders_even_before_it_reads_them() {
        let root = folder_with_a_file("covers");
        let deep = root.join("vendor").join("fuzzy");
        fs::create_dir_all(&deep).unwrap();
        let file = deep.join("charCode.ts");
        write_file(&file, "export {}\n");
        let outside = scratch("covers-outside");

        let forest = FileForest::single(&root);

        assert!(forest.covers(&root), "the folder itself is covered");
        assert!(
            forest.covers(&file),
            "a file the tree never read is covered"
        );
        // The tree does not know the file yet: the two questions are not the
        // same one.
        assert!(!forest.contains(&file));
        assert!(!forest.covers(&outside));
        assert!(!forest.covers(&outside.join("notes.txt")));
    }

    /// A folder that is not in any forest.
    fn root_that_is_not_in_the_forest() -> PathBuf {
        scratch("forest-outside")
    }

    #[test]
    fn a_forest_that_is_refreshed_reads_its_folders_again() {
        let root = folder_with_a_file("refresh");
        let mut forest = FileForest::many(vec![("甲".to_owned(), root.clone())]);

        write_file(&root.join("new.rs"), "new\n");
        forest.refresh().unwrap();

        assert_eq!(forest_names(&forest), vec!["甲", "main.rs", "new.rs"]);
    }

    /// A folder with a folder in it, and a file in that one.
    fn folder_with_a_folder_in_it(name: &str) -> (PathBuf, PathBuf) {
        let root = scratch(name);
        let inner = root.join("src");
        fs::create_dir_all(&inner).unwrap();
        write_file(&inner.join("main.rs"), "fn main() {}\n");
        (root, inner)
    }

    #[test]
    fn the_folders_that_are_open_are_remembered() {
        let (root, inner) = folder_with_a_folder_in_it("tree-open-folders");
        let mut tree = FileTree::new(&root);

        assert!(tree.expanded_paths().is_empty(), "nothing is open yet");
        tree.toggle(&inner);

        assert_eq!(tree.expanded_paths(), vec![inner.clone()]);
    }

    #[test]
    fn a_folder_that_was_open_is_open_again_from_its_path() {
        let (root, inner) = folder_with_a_folder_in_it("tree-open-again");
        let mut tree = FileTree::new(&root);

        assert!(tree.expand(&inner), "the folder is opened");
        assert!(tree.is_expanded(&inner), "the folder is open");
        assert_eq!(tree.expanded_paths(), vec![inner]);
    }

    #[test]
    fn a_folder_that_is_not_there_is_not_opened() {
        let root = scratch("tree-open-missing");
        let mut tree = FileTree::new(&root);

        assert!(
            !tree.expand(&root.join("nowhere")),
            "there is nothing there"
        );
        assert!(tree.expanded_paths().is_empty());
    }

    #[test]
    fn a_forest_remembers_the_folders_of_every_root() {
        let (first, inner) = folder_with_a_folder_in_it("forest-open-first");
        let second = scratch("forest-open-second");
        fs::create_dir_all(second.join("docs")).unwrap();
        let mut forest = FileForest::many(vec![
            ("甲".to_owned(), first.clone()),
            ("乙".to_owned(), second.clone()),
        ]);

        forest.expand_paths(&[inner.clone(), second.join("docs")]);

        let opened = forest.expanded_paths();
        assert!(
            opened.contains(&inner),
            "the folder of the first root is open"
        );
        assert!(
            opened.contains(&second.join("docs")),
            "the folder of the second root is open"
        );
    }

    #[test]
    fn a_forest_opens_the_folders_of_the_root_that_is_named() {
        let (first, _inner) = folder_with_a_folder_in_it("forest-open-one");
        let second = scratch("forest-open-other");
        let mut forest = FileForest::many(vec![
            ("甲".to_owned(), first.clone()),
            ("乙".to_owned(), second.clone()),
        ]);

        // Only the first root is named: the second one stays closed.
        forest.expand_paths(std::slice::from_ref(&first));

        assert!(forest.expanded_paths().contains(&first));
        assert!(
            !forest.expanded_paths().contains(&second),
            "the folder that was not named stays closed"
        );
    }

    #[test]
    fn the_files_that_match_the_needle_are_shown_with_the_folders_above_them() {
        let root = scratch("tree-filter-matches");
        write_file(&root.join("src/main.rs"), "fn main() {}\n");
        write_file(&root.join("src/notes.md"), "notes\n");
        write_file(&root.join("README.md"), "#\n");

        let tree = FileTree::filtered(&root, "main");

        // The folder that leads to the file is shown too: a file without the
        // folder it is in cannot be opened.
        assert_eq!(names(&tree), vec!["src", "main.rs"]);
    }

    #[test]
    fn a_folder_that_matches_the_needle_is_shown_with_everything_below_it() {
        let root = scratch("tree-filter-folder");
        write_file(&root.join("src/main.rs"), "fn main() {}\n");
        write_file(&root.join("src/lib.rs"), "pub fn f() {}\n");
        write_file(&root.join("README.md"), "#\n");

        let tree = FileTree::filtered(&root, "src");

        assert_eq!(names(&tree), vec!["src", "lib.rs", "main.rs"]);
    }

    #[test]
    fn a_forest_that_is_filtered_shows_the_files_of_every_root() {
        let first = scratch("forest-filter-first");
        write_file(&first.join("one.rs"), "fn one() {}\n");
        write_file(&first.join("one.md"), "#\n");
        let second = scratch("forest-filter-second");
        write_file(&second.join("two.rs"), "fn two() {}\n");

        let forest = FileForest::filtered(
            vec![("甲".to_owned(), first), ("乙".to_owned(), second)],
            "rs",
        );

        let names: Vec<&str> = forest
            .nodes()
            .iter()
            .map(|node| node.name.as_str())
            .collect();
        assert_eq!(names, vec!["甲", "one.rs", "乙", "two.rs"]);
    }
}
