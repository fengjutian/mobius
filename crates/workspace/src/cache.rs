//! Where the cache of a project is kept.
//!
//! The cache of a project is what the editor worked out about it once and
//! does not want to work out again: the index of the meaning, the index of
//! the symbols. It is the **editor's** cache and not the project's: it must
//! not end up in the project, which may be read-only or watched by git.
//!
//! Every project has a cache of its own. That is not tidiness, it is what
//! makes the cache worth keeping: with one cache for all the projects,
//! opening another project throws the one that was there away, and the next
//! run of the first project starts from nothing again.
//!
//! The shape is the one VS Code uses: the caches of a workspace live in
//! `workspaceStorage/<hash of the workspace>/`, one folder per workspace.
//! The name here is the hash of the roots of the project, so a project has
//! one name for as long as it is at the same place on the disk.

use std::path::{Path, PathBuf};

/// The folder the caches of the projects are kept in.
const THE_FOLDER: &str = "workspaces";

/// The folder the cache of a project is kept in.
///
/// It is `workspaces/<name>` next to the file of the settings of the person.
/// A project without roots has no cache of its own: there is nothing to tell
/// one project from another.
pub fn the_folder_of(settings_path: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    if roots.is_empty() {
        return None;
    }
    Some(
        settings_path
            .with_file_name(THE_FOLDER)
            .join(the_name_of(roots)),
    )
}

/// The name of the folder the cache of a project is kept in.
///
/// It is the hash of the roots of the project: FNV-1a, the same on every
/// machine and in every run, so the cache written yesterday is still found
/// today. Two projects whose names are the same are told apart by the index
/// itself, which holds the roots it was made of: the editor throws that
/// index away and makes it again.
pub fn the_name_of(roots: &[PathBuf]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for root in roots {
        for byte in the_bytes_of(root) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        // The end of a root: a project with the same folder twice is not the
        // same project as one with it once.
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The bytes a root is hashed by.
///
/// The path is the real one, so that the same folder reached by two ways (a
/// symbolic link, a short path) has one name. The separator is the one of
/// every system, so that the name of a project does not depend on the system
/// it was made on.
fn the_bytes_of(root: &Path) -> Vec<u8> {
    let real = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    real.to_string_lossy().replace('\\', "/").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_of_a_project_is_in_a_folder_of_its_own() {
        let settings = PathBuf::from("C:\\settings\\settings.json");
        let roots = vec![PathBuf::from("C:\\project")];

        let folder = the_folder_of(&settings, &roots).expect("the project has a cache");

        assert_eq!(
            folder.parent().unwrap(),
            Path::new("C:\\settings\\workspaces"),
            "the caches are kept next to the settings of the person"
        );
        assert_eq!(
            folder.file_name().unwrap().to_str().unwrap(),
            the_name_of(&roots)
        );
    }

    #[test]
    fn a_project_without_roots_has_no_cache() {
        let settings = PathBuf::from("C:\\settings\\settings.json");

        assert!(
            the_folder_of(&settings, &[]).is_none(),
            "there is nothing to tell one project from another"
        );
    }

    #[test]
    fn two_projects_have_two_names() {
        let one = vec![PathBuf::from("C:\\one")];
        let other = vec![PathBuf::from("C:\\two")];

        assert_ne!(the_name_of(&one), the_name_of(&other));
    }

    #[test]
    fn the_name_of_a_project_is_the_same_every_time() {
        let roots = vec![PathBuf::from("C:\\project")];

        assert_eq!(the_name_of(&roots), the_name_of(&roots));
    }

    #[test]
    fn the_order_of_the_roots_is_part_of_the_name() {
        let one = vec![PathBuf::from("C:\\a"), PathBuf::from("C:\\b")];
        let other = vec![PathBuf::from("C:\\b"), PathBuf::from("C:\\a")];

        assert_ne!(the_name_of(&one), the_name_of(&other));
    }

    #[test]
    fn the_name_of_a_project_is_sixteen_digits() {
        let roots = vec![PathBuf::from("C:\\project")];

        let name = the_name_of(&roots);

        assert_eq!(name.len(), 16, "got {name}");
        assert!(
            name.chars().all(|digit| digit.is_ascii_hexdigit()),
            "got {name}"
        );
    }
}
