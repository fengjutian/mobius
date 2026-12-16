//! What the file tree does when the disk changes under it.
//!
//! The editor watches the files it has open ([`crate::watch`]) so that a save
//! does not write over somebody else's work. That is not enough for the tree
//! of files: a file that is made, renamed or thrown away by another program
//! never appears in the tree, and a file that is opened from the tree while
//! it is gone is a file that cannot be read.
//!
//! This watcher looks at the **directories the tree has read** and compares
//! their names with the names it saw the last time. It does not watch
//! directories that have not been opened: nobody is looking at them, and
//! reading a whole project again every two seconds is a cost with no answer.
//!
//! The watcher is polled, not pushed: the platform layer calls
//! [`DirectoryWatcher::look`] when it has time, the way it polls the files
//! that are open. The names are read from the disk, and the caller is told
//! which paths appeared, went away, or changed file metadata.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::tree::{FileForest, NodeKind};

/// Something the tree did not know about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeChange {
    /// A name that was not there the last time.
    Appeared(PathBuf),
    /// A name that was there the last time, and is not there now.
    Vanished(PathBuf),
    /// An existing file whose size or modification time changed.
    Modified(PathBuf),
}

type DirectoryEntries = BTreeMap<PathBuf, Option<(u64, SystemTime)>>;

/// The names of the directories the tree has read.
#[derive(Debug, Default)]
pub struct DirectoryWatcher {
    /// The names of every directory, by the directory.
    seen: BTreeMap<PathBuf, DirectoryEntries>,
    /// Whether the names were looked at once. The first look only learns the
    /// names: a tree that has just been opened has not changed.
    looked: bool,
}

impl DirectoryWatcher {
    /// A watcher that has not looked at anything yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets the names, so that the next look only learns them again.
    ///
    /// It is what a change of the project calls: a tree that was replaced
    /// (another folder was opened) has nothing in common with the one the
    /// names were taken from.
    pub fn forget(&mut self) {
        self.seen.clear();
        self.looked = false;
    }

    /// Looks at the directories of the tree, and says what changed.
    ///
    /// The first look learns the names and says nothing: a tree that was just
    /// read from the disk is what the disk has.
    pub fn look(&mut self, tree: &FileForest) -> Vec<TreeChange> {
        let mut changes = Vec::new();
        let mut seen = BTreeMap::new();
        for directory in the_directories_of(tree) {
            let Some(names) = the_names_in(&directory) else {
                // A directory that cannot be read is not a directory that
                // changed: it is a directory the editor cannot look into, and
                // saying so every two seconds would be noise.
                continue;
            };
            seen.insert(directory.clone(), names.clone());
            let Some(before) = self.seen.get(&directory) else {
                // This directory was not read the last time: there is nothing
                // to compare it with.
                continue;
            };
            for (name, stamp) in &names {
                match before.get(name) {
                    None => changes.push(TreeChange::Appeared(directory.join(name))),
                    Some(previous)
                        if stamp.is_some() && previous.is_some() && stamp != previous =>
                    {
                        changes.push(TreeChange::Modified(directory.join(name)));
                    }
                    _ => {}
                }
            }
            for name in before.keys() {
                if !names.contains_key(name) {
                    changes.push(TreeChange::Vanished(directory.join(name)));
                }
            }
        }
        self.seen = seen;
        if !self.looked {
            self.looked = true;
            return Vec::new();
        }
        changes
    }
}

/// The directories whose names are worth looking at.
///
/// The roots of the tree are always read, and a directory below them is read
/// when the tree has read it: a directory that was never opened has no names
/// to compare.
fn the_directories_of(tree: &FileForest) -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = tree.roots().into_iter().map(Path::to_path_buf).collect();
    for node in tree.nodes() {
        if node.kind != NodeKind::Directory || !node.expanded {
            continue;
        }
        if !directories.contains(&node.path) {
            directories.push(node.path.clone());
        }
    }
    directories
}

/// The names in a directory, sorted.
///
/// The names of the files that the tree never shows would be news about
/// nothing, so they are read all the same: the tree's ignore rules are the
/// tree's business, and a name that appears in a directory is a name that
/// changed the directory.
fn the_names_in(directory: &Path) -> Option<DirectoryEntries> {
    let entries = fs::read_dir(directory).ok()?;
    Some(
        entries
            .filter_map(Result::ok)
            .map(|entry| {
                let stamp = entry.metadata().ok().and_then(|metadata| {
                    if metadata.is_file() {
                        Some((metadata.len(), metadata.modified().ok()?))
                    } else {
                        None
                    }
                });
                (PathBuf::from(entry.file_name()), stamp)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-scratch")
            .join(name);
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).expect("the scratch directory can be made");
        directory
    }

    #[test]
    fn the_first_look_learns_the_names_and_says_nothing() {
        let root = scratch("dirwatch-first");
        fs::write(root.join("one.txt"), "one").unwrap();
        let tree = FileForest::single(root.clone());
        let mut watcher = DirectoryWatcher::new();

        assert_eq!(
            watcher.look(&tree),
            Vec::new(),
            "a tree that was just read is what the disk has"
        );
    }

    #[test]
    fn a_file_that_appears_is_said() {
        let root = scratch("dirwatch-appeared");
        let tree = FileForest::single(root.clone());
        let mut watcher = DirectoryWatcher::new();
        watcher.look(&tree);

        fs::write(root.join("new.txt"), "new").unwrap();
        let changes = watcher.look(&tree);

        assert_eq!(changes, vec![TreeChange::Appeared(root.join("new.txt"))]);
    }

    #[test]
    fn a_file_whose_content_changed_is_reported_once() {
        let root = scratch("dirwatch-modified");
        let file = root.join("one.txt");
        fs::write(&file, "one").unwrap();
        let tree = FileForest::single(root);
        let mut watcher = DirectoryWatcher::new();
        assert!(watcher.look(&tree).is_empty());

        fs::write(&file, "one two").unwrap();
        assert_eq!(watcher.look(&tree), vec![TreeChange::Modified(file)]);
        assert!(watcher.look(&tree).is_empty());
    }

    #[test]
    fn a_file_that_goes_away_is_said() {
        let root = scratch("dirwatch-vanished");
        let file = root.join("one.txt");
        fs::write(&file, "one").unwrap();
        let tree = FileForest::single(root.clone());
        let mut watcher = DirectoryWatcher::new();
        watcher.look(&tree);

        fs::remove_file(&file).unwrap();
        let changes = watcher.look(&tree);

        assert_eq!(changes, vec![TreeChange::Vanished(file)]);
    }

    #[test]
    fn a_directory_that_was_never_opened_is_not_read() {
        let root = scratch("dirwatch-closed");
        let inner = root.join("inner");
        fs::create_dir_all(&inner).unwrap();
        let tree = FileForest::single(root.clone());
        let mut watcher = DirectoryWatcher::new();
        watcher.look(&tree);

        // A file inside the folder that was never opened: the watcher is not
        // looking there, and nobody is looking at that folder either.
        fs::write(inner.join("hidden.txt"), "hidden").unwrap();

        assert_eq!(watcher.look(&tree), Vec::new());
    }

    #[test]
    fn a_change_that_is_said_once_is_not_said_again() {
        let root = scratch("dirwatch-once");
        let tree = FileForest::single(root.clone());
        let mut watcher = DirectoryWatcher::new();
        watcher.look(&tree);
        fs::write(root.join("new.txt"), "new").unwrap();

        assert_eq!(watcher.look(&tree).len(), 1);
        assert_eq!(
            watcher.look(&tree),
            Vec::new(),
            "the names are learned as they are found"
        );
    }

    #[test]
    fn a_folder_that_was_opened_is_watched() {
        let root = scratch("dirwatch-opened");
        let inner = root.join("inner");
        fs::create_dir_all(&inner).unwrap();
        let mut tree = FileForest::single(root.clone());
        tree.expand_paths(std::slice::from_ref(&inner));
        let mut watcher = DirectoryWatcher::new();
        watcher.look(&tree);

        fs::write(inner.join("new.txt"), "new").unwrap();

        assert_eq!(
            watcher.look(&tree),
            vec![TreeChange::Appeared(inner.join("new.txt"))]
        );
    }

    #[test]
    fn forgetting_the_names_makes_the_next_look_a_first_look() {
        let root = scratch("dirwatch-forget");
        let tree = FileForest::single(root.clone());
        let mut watcher = DirectoryWatcher::new();
        watcher.look(&tree);
        watcher.forget();
        fs::write(root.join("new.txt"), "new").unwrap();

        assert_eq!(watcher.look(&tree), Vec::new());
    }
}
