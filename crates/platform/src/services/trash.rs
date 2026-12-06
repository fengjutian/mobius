//! Puts a file into the trash of the machine.
//!
//! A file that is deleted by a mistake is a file that is gone for good when
//! it is only taken off the disk. The trash of the machine keeps it: the
//! person can put it back, and the editor says where it went.
//!
//! A machine that has no trash for the place the file is in — a network
//! drive, a memory card — has nothing to keep it in. The file is taken off
//! the disk then, and the person is told that it is gone for good.

use std::path::Path;

/// What happened to the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The file is in the trash of the machine and can be put back.
    IntoTheTrash,
    /// The file is off the disk for good: the machine has no trash for it.
    Gone,
}

/// Puts a file or a folder into the trash of the machine.
///
/// The file is taken off the disk either way: a machine that has no trash
/// for the place the file is in has nothing to keep it in.
pub fn into_the_trash(path: &Path) -> Result<Outcome, String> {
    #[cfg(windows)]
    {
        windows::into_the_trash(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(Outcome::Gone)
    }
}

/// Puts a file or a folder into the trash of the machine.
#[cfg(windows)]
mod windows {
    use super::Outcome;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Path};
    use windows::Win32::Foundation::{BOOL, HWND};
    use windows::Win32::UI::Shell::{
        FOF_ALLOWUNDO, FOF_NOERRORUI, FOF_NOCONFIRMATION, FOF_SILENT, SHFILEOPSTRUCTW,
        SHFileOperationW, SHQUERYRBINFO, SHQueryRecycleBinW,
    };
    use windows::core::PCWSTR;

    /// The function of the operation: three is "delete".
    const DELETE: u32 = 3;

    pub(super) fn into_the_trash(path: &Path) -> Result<Outcome, String> {
        // The trash of the machine is asked about first: a drive that has
        // none cannot keep the file, and the person has to know that.
        let has_a_trash = the_number_of_files_in_the_trash(path).is_some();
        // The shell takes a list of paths, and the list ends with two nulls:
        // one for the path and one for the list itself.
        let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
        from.push(0);
        from.push(0);
        let mut operation = SHFILEOPSTRUCTW {
            hwnd: HWND::default(),
            wFunc: DELETE,
            pFrom: PCWSTR(from.as_ptr()),
            pTo: PCWSTR::null(),
            // The undo flag is what puts the file into the trash instead of
            // taking it off the disk for good. The rest says that the shell
            // does not ask: the person has already said yes.
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16,
            fAnyOperationsAborted: BOOL(0),
            hNameMappings: std::ptr::null_mut(),
            lpszProgressTitle: PCWSTR::null(),
        };
        let code = unsafe { SHFileOperationW(&mut operation) };
        if code != 0 {
            return Err(format!("回收站没有收下这个文件（{code}）"));
        }
        if operation.fAnyOperationsAborted.as_bool() {
            return Err("删除被取消了".to_owned());
        }
        Ok(if has_a_trash {
            Outcome::IntoTheTrash
        } else {
            Outcome::Gone
        })
    }

    /// How many files are in the trash of the machine for the place the file
    /// is in.
    ///
    /// `None` means that the machine has no trash there.
    pub(super) fn the_number_of_files_in_the_trash(path: &Path) -> Option<i64> {
        let root = the_root_of(path)?;
        let mut wide: Vec<u16> = root.encode_utf16().collect();
        wide.push(0);
        let mut info = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            i64Size: 0,
            i64NumItems: 0,
        };
        unsafe { SHQueryRecycleBinW(PCWSTR(wide.as_ptr()), &mut info) }
            .ok()
            .map(|()| info.i64NumItems)
    }

    /// The root of the place the file is in: `C:\` for `C:\a\b.txt`.
    fn the_root_of(path: &Path) -> Option<String> {
        match path.components().next() {
            Some(Component::Prefix(prefix)) => {
                Some(format!("{}\\", prefix.as_os_str().to_string_lossy()))
            }
            _ => None,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_root_of_a_place_is_the_drive_it_is_on() {
            assert_eq!(the_root_of(Path::new(r"C:\a\b.txt")).as_deref(), Some(r"C:\"));
            assert_eq!(the_root_of(Path::new(r"D:\b.txt")).as_deref(), Some(r"D:\"));
        }

        #[test]
        fn a_path_without_a_place_has_no_root() {
            assert_eq!(the_root_of(Path::new("b.txt")), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn a_file_that_is_deleted_goes_into_the_trash_of_the_machine() {
        let path = crate::testing::scratch("trash-test.txt");
        std::fs::write(&path, "hello\n").expect("the file can be written");
        let before = windows::the_number_of_files_in_the_trash(&path);

        let outcome = into_the_trash(&path).expect("the file is deleted");
        assert!(!path.exists(), "the file is off the disk");
        match before {
            Some(before) => {
                assert_eq!(outcome, Outcome::IntoTheTrash);
                let after = windows::the_number_of_files_in_the_trash(&path)
                    .expect("the trash of the machine is there");
                assert!(after > before, "the file is in the trash of the machine");
            }
            None => assert_eq!(outcome, Outcome::Gone),
        }
    }

    #[test]
    #[cfg(not(windows))]
    fn a_machine_without_a_trash_takes_the_file_off_the_disk() {
        assert_eq!(into_the_trash(Path::new("this-file-is-not-here.txt")), Ok(Outcome::Gone));
    }
}
