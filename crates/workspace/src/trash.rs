//! Puts a file into the trash of the machine.
//!
//! A file that is deleted by a mistake is a file that is gone for good when
//! it is only taken off the disk. The trash of the machine keeps it: the
//! person can put it back, and the editor says where it went.
//!
//! A machine that has no trash for the place the file is in — a network
//! drive, a memory card — has nothing to keep it in. The file is taken off
//! the disk then, and the person is told that it is gone for good.
//!
//! This is here and not in the window for the same reason [`crate::files`]
//! is: deleting is the last way this editor takes a file off the disk, and a
//! view that reached the shell itself would be a second place where a file can
//! go missing. What the window keeps is the bookkeeping of what it deleted,
//! which is how the deletion is undone.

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

/// Puts a file that is in the trash back where it was.
///
/// The trash of Windows keeps a pair of files for everything it holds: the
/// `$R...` file is the file itself, and the `$I...` file beside it says where
/// the file came from. The pair whose `$I` names the path is the one that goes
/// back: the `$R` file returns to the path, and the `$I` file is thrown away,
/// because the trash has nothing to keep any more.
pub fn put_back(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::put_back(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("这个平台没有可以还原的回收站".to_owned())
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
        FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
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

    /// Puts a file that is in the trash of the machine back where it was.
    pub(super) fn put_back(path: &Path) -> Result<(), String> {
        let Some(root) = the_root_of(path) else {
            return Err("这个路径没有所在的盘".to_owned());
        };
        let bin = Path::new(&root).join("$Recycle.Bin");
        let wanted = path.to_string_lossy().to_lowercase();
        let folders = std::fs::read_dir(&bin).map_err(|error| format!("回收站读不了：{error}"))?;
        for folder in folders.flatten() {
            let Ok(items) = std::fs::read_dir(folder.path()) else {
                continue;
            };
            for item in items.flatten() {
                let name = item.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                if !name.starts_with("$I") {
                    continue;
                }
                let Ok(bytes) = std::fs::read(item.path()) else {
                    continue;
                };
                let Some(original) = the_original_path(&bytes) else {
                    continue;
                };
                if original.to_lowercase() != wanted {
                    continue;
                }
                let carried = item.path().with_file_name(format!("$R{}", &name[2..]));
                if !carried.exists() {
                    return Err("回收站里的文件不见了".to_owned());
                }
                if path.exists() {
                    return Err(format!("{} 又在那儿了", path.display()));
                }
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::rename(&carried, path).map_err(|error| format!("放不回去：{error}"))?;
                let _ = std::fs::remove_file(item.path());
                return Ok(());
            }
        }
        Err("回收站里没有这个文件".to_owned())
    }

    /// The path a `$I` file of the trash says its file came from.
    ///
    /// The file starts with the shape of the record, the size of the file that
    /// was deleted and the time it was deleted - three numbers of eight bytes.
    /// The first shape writes the path after them, ended by a zero; the second
    /// one writes its length first, counted in characters.
    fn the_original_path(bytes: &[u8]) -> Option<String> {
        if bytes.len() < 28 {
            return None;
        }
        let version = i64::from_le_bytes(bytes[0..8].try_into().ok()?);
        let text: &[u8] = if version == 2 {
            let length = i32::from_le_bytes(bytes[24..28].try_into().ok()?);
            if length <= 0 {
                return None;
            }
            let end = 28 + length as usize * 2;
            bytes.get(28..end)?
        } else {
            let rest = bytes.get(24..)?;
            // The path is written two bytes to a character: a zero that is the
            // second byte of a character is not the end of it.
            let end = (0..rest.len().saturating_sub(1))
                .step_by(2)
                .find(|&index| rest[index] == 0 && rest[index + 1] == 0)?;
            &rest[..end]
        };
        let units: Vec<u16> = text
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16(&units)
            .ok()
            .map(|path| path.trim_end_matches('\0').to_owned())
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
        fn the_record_of_the_trash_says_where_the_file_came_from() {
            let path = "C:\\work\\notes.txt";
            let units: Vec<u16> = path.encode_utf16().collect();

            // The second shape of the record writes the length of the path
            // first, counted in characters.
            let mut bytes = Vec::new();
            bytes.extend_from_slice(&2i64.to_le_bytes());
            bytes.extend_from_slice(&12i64.to_le_bytes());
            bytes.extend_from_slice(&0i64.to_le_bytes());
            bytes.extend_from_slice(&(units.len() as i32).to_le_bytes());
            for unit in &units {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }
            assert_eq!(the_original_path(&bytes).as_deref(), Some(path));

            // The first shape writes the path after the numbers, ended by a
            // zero.
            let mut bytes = Vec::new();
            bytes.extend_from_slice(&1i64.to_le_bytes());
            bytes.extend_from_slice(&12i64.to_le_bytes());
            bytes.extend_from_slice(&0i64.to_le_bytes());
            for unit in &units {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }
            bytes.extend_from_slice(&[0, 0]);
            assert_eq!(the_original_path(&bytes).as_deref(), Some(path));

            // A record that is cut short says nothing.
            assert_eq!(the_original_path(&bytes[..16]), None);
        }

        #[test]
        fn the_root_of_a_place_is_the_drive_it_is_on() {
            assert_eq!(
                the_root_of(Path::new(r"C:\a\b.txt")).as_deref(),
                Some(r"C:\")
            );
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
        let path = crate::testing::scratch_dir("trash-test").join("trash-test.txt");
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
    #[cfg(windows)]
    fn a_file_that_is_in_the_trash_can_be_put_back() {
        let path = crate::testing::scratch_dir("trash-put-back").join("trash-put-back.txt");
        std::fs::write(&path, "hello\n").expect("the file can be written");
        let outcome = into_the_trash(&path);
        assert!(!path.exists());
        if outcome != Ok(Outcome::IntoTheTrash) {
            eprintln!("skipping the put back: this machine has no trash for the file");
            return;
        }
        put_back(&path).expect("the file comes back from the trash");
        assert!(path.exists(), "the file is back where it was");
        assert_eq!(
            std::fs::read_to_string(&path).expect("the file is readable"),
            "hello\n"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    #[cfg(not(windows))]
    fn a_machine_without_a_trash_takes_the_file_off_the_disk() {
        assert_eq!(
            into_the_trash(Path::new("this-file-is-not-here.txt")),
            Ok(Outcome::Gone)
        );
    }
}
