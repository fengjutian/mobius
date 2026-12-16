//! The files and folders the editor makes, moves and copies.
//!
//! The workspace is the one place that touches the disk: a view asks for a
//! file to be made or moved and is told what happened, and it never opens a
//! folder itself. The rule is the same one that makes [`Workspace::open`] and
//! [`Workspace::save`] the way a document is read and written, and it is what
//! keeps an outside change, a read-only folder, or a name that is already
//! taken from being discovered at a place that cannot say so.
//!
//! What is **not** here is the policy of the window: whether the target is in
//! the project, whether a document that is about to move has unsaved changes,
//! and what the person is told. Those belong to whoever asked.
//!
//! [`Workspace::open`]: crate::Workspace::open
//! [`Workspace::save`]: crate::Workspace::save

use std::path::{Path, PathBuf};

/// What went wrong while a file or a folder was made, moved or copied.
#[derive(Debug, thiserror::Error)]
pub enum FsError {
    #[error("{path} is already there")]
    AlreadyExists { path: PathBuf },
    #[error("{path} is a link, and a link is not copied")]
    Link { path: PathBuf },
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// Makes a file that is empty.
///
/// The file is made only when nothing is there: the answer to a name that is
/// taken is an error and not a shorter file, because the file that is there
/// may be the one somebody is working on.
pub fn create_file(path: &Path) -> Result<(), FsError> {
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(_) => Ok(()),
        Err(error) => Err(the_error_of(error, path)),
    }
}

/// Makes a folder.
///
/// The folders above it are not made: a name that is written into a place
/// that is gone says so instead of leaving a tree nobody asked for.
pub fn create_dir(path: &Path) -> Result<(), FsError> {
    match std::fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(error) => Err(the_error_of(error, path)),
    }
}

/// Moves a file or a whole folder to a new name.
///
/// A name that is taken is an error, in the same way it is for
/// [`create_file`]: the move would otherwise write over the file of somebody
/// else on the systems where the rename says yes to that.
pub fn rename(from: &Path, to: &Path) -> Result<(), FsError> {
    if to.symlink_metadata().is_ok() {
        return Err(FsError::AlreadyExists {
            path: to.to_path_buf(),
        });
    }
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(error) => Err(the_error_of(error, to)),
    }
}

/// Copies a file or a whole folder.
///
/// A copy that stops halfway takes what it made with it: half a folder is
/// worse than no folder, because the next attempt finds the names taken.
/// A link is not followed: a link that is copied as a link would point at a
/// file that the copy was supposed to be independent of.
pub fn copy(from: &Path, to: &Path) -> Result<(), FsError> {
    let mut made = Vec::new();
    let result = copy_the_tree(from, to, &mut made);
    if result.is_err() {
        for (path, directory) in made.into_iter().rev() {
            if directory {
                let _ = std::fs::remove_dir(&path);
            } else {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    result
}

fn copy_the_tree(from: &Path, to: &Path, made: &mut Vec<(PathBuf, bool)>) -> Result<(), FsError> {
    let metadata = from.symlink_metadata()?;
    if is_a_link(&metadata) {
        return Err(FsError::Link {
            path: from.to_path_buf(),
        });
    }
    if metadata.is_dir() {
        match std::fs::create_dir(to) {
            Ok(()) => made.push((to.to_path_buf(), true)),
            Err(error) => return Err(the_error_of(error, to)),
        }
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_the_tree(&entry.path(), &to.join(entry.file_name()), made)?;
        }
    } else {
        let mut input = std::fs::File::open(from)?;
        let mut output = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(to)
        {
            Ok(output) => output,
            Err(error) => return Err(the_error_of(error, to)),
        };
        made.push((to.to_path_buf(), false));
        std::io::copy(&mut input, &mut output)?;
    }
    Ok(())
}

/// Whether the entry is a link, by its own metadata.
///
/// On Windows a link may also be a junction, which says so in the attributes
/// and not in the kind of the file.
fn is_a_link(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.is_symlink()
}

/// The error of the disk, with the name that is taken read out of it.
///
/// "It is there" is the one answer a caller has to be able to tell apart from
/// the rest: it is not a failure of the disk, it is a name that has to be
/// asked for again.
fn the_error_of(error: std::io::Error, path: &Path) -> FsError {
    if error.kind() == std::io::ErrorKind::AlreadyExists {
        return FsError::AlreadyExists {
            path: path.to_path_buf(),
        };
    }
    FsError::Io(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        crate::testing::scratch_dir(name)
    }

    #[test]
    fn a_file_is_made_and_not_written_over() {
        let folder = scratch("fs-create-file");
        let path = folder.join("note.txt");
        create_file(&path).expect("the file is made");
        assert!(path.is_file());

        let again = create_file(&path).expect_err("the file is not made twice");
        assert!(
            matches!(&again, FsError::AlreadyExists { path: taken } if *taken == path),
            "the answer names the file that is there: {again}"
        );
    }

    #[test]
    fn a_folder_is_made_without_making_its_parents() {
        let folder = scratch("fs-create-dir");
        create_dir(&folder.join("src")).expect("the folder is made");
        assert!(folder.join("src").is_dir());

        let missing = create_dir(&folder.join("gone").join("deeper"));
        assert!(missing.is_err(), "a missing parent is said out loud");
    }

    #[test]
    fn a_rename_moves_the_file_and_refuses_a_taken_name() {
        let folder = scratch("fs-rename");
        let from = folder.join("one.txt");
        let to = folder.join("two.txt");
        std::fs::write(&from, "one").unwrap();
        std::fs::write(&to, "two").unwrap();

        let taken = rename(&from, &to).expect_err("the name is taken");
        assert!(matches!(taken, FsError::AlreadyExists { .. }));
        assert_eq!(
            std::fs::read_to_string(&to).unwrap(),
            "two",
            "the file that was there kept its text"
        );
        assert!(
            from.is_file(),
            "the file that was to move stayed where it was"
        );

        create_dir(&folder.join("nested")).expect("the folder is made");
        let moved = rename(&from, &folder.join("nested").join("two.txt"));
        moved.expect("the file moves into the folder");
        assert!(!from.exists());
    }

    #[test]
    fn a_copy_takes_the_folder_with_it() {
        let folder = scratch("fs-copy");
        let source = folder.join("source");
        std::fs::create_dir_all(source.join("deeper")).unwrap();
        std::fs::write(source.join("one.txt"), "one").unwrap();
        std::fs::write(source.join("deeper").join("two.txt"), "two").unwrap();

        let target = folder.join("target");
        copy(&source, &target).expect("the folder is copied");

        assert_eq!(
            std::fs::read_to_string(target.join("one.txt")).unwrap(),
            "one"
        );
        assert_eq!(
            std::fs::read_to_string(target.join("deeper").join("two.txt")).unwrap(),
            "two"
        );
        assert!(source.is_dir(), "the folder that was copied is still there");
    }

    #[test]
    fn a_copy_refuses_a_name_that_is_taken() {
        let folder = scratch("fs-copy-failure");
        let source = folder.join("source");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("one.txt"), "one").unwrap();

        // The name of the copy is taken, so nothing is written: the file that
        // is there is somebody's, and a copy of a folder is not the place to
        // find that out halfway.
        let target = folder.join("target");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("two.txt"), "mine").unwrap();

        copy(&source, &target).expect_err("the name is taken");
        assert!(
            !target.join("one.txt").exists(),
            "nothing was written into the taken folder"
        );
        assert_eq!(
            std::fs::read_to_string(target.join("two.txt")).unwrap(),
            "mine",
            "the file that was there kept its text"
        );
    }
}
