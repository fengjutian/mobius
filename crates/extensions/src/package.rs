//! Opening a package and taking the extension out of it.
//!
//! An extension that is published is a **zip file**: the person who wants to
//! install it has `my-tool.zip` and nothing else. This module opens that
//! file, finds the extension in it, and unpacks it into the folder of the
//! extension.
//!
//! A package is **input from the outside**: it was not written by the person
//! who uses the editor, and it may say anything it likes. Two rules are
//! therefore not negotiable:
//!
//! * **Nothing is written outside the folder of the extension.** An entry
//!   whose name says `../` is refused, and the whole package is refused with
//!   it. That is what a "zip slip" is.
//! * **The name of the folder is checked as well.** The id of the extension
//!   comes out of the manifest, and the manifest is inside the package, so
//!   the id is not trusted either: it has to be a name that can be a folder.
//!
//! The manifest is read **before** anything is written, and a package that
//! breaks half way through leaves **nothing behind**: the folder that was
//! being written is taken away again, so the extensions folder never holds a
//! half an extension.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use zip::ZipArchive;

use crate::discovery::{FILE_NAME, Installed};
use crate::install;
use crate::manifest;

/// The extension in the package at `package`, installed into `folder`.
///
/// The extensions that are installed already are known: an extension whose
/// **id** is the same is not installed a second time — the id is what an
/// extension is, and the folder it lives in may be written in any way.
pub fn install_from_zip(
    package: &Path,
    folder: &Path,
    known: &[Installed],
) -> Result<Installed, String> {
    let (mut archive, manifest, prefix) = the_extension_in(package)?;
    let id = manifest.id();
    install::check_not_installed(&id, folder, known)?;

    let target = folder.join(&id);
    if let Err(said) = unpack(&mut archive, &prefix, &target) {
        // A package that breaks half way through leaves nothing behind: half
        // an extension in the folder of the user is worse than no extension.
        let _ = std::fs::remove_dir_all(&target);
        return Err(said);
    }
    Ok(Installed {
        folder: target,
        manifest,
        enabled: true,
    })
}

/// The extension in the package at `package`, taken out into `target`.
///
/// This is the **other half** of the installing: the extension is not put
/// where the extensions of the user live, but where the caller says. It is
/// what an upgrade needs: the new version is taken out beside the old one,
/// and the old one is only taken away when the new one is there.
///
/// The manifest of the package is read before anything is written, and a
/// package that breaks half way through leaves **nothing behind** in
/// `target`.
pub fn unpack_into(package: &Path, target: &Path) -> Result<manifest::Manifest, String> {
    let (mut archive, manifest, prefix) = the_extension_in(package)?;
    if let Err(said) = unpack(&mut archive, &prefix, target) {
        let _ = std::fs::remove_dir_all(target);
        return Err(said);
    }
    Ok(manifest)
}

/// The extension that is in the package, and the archive it is in.
///
/// The manifest is read and checked **before** anything is written: an
/// extension whose manifest cannot be read is not taken out of the package,
/// and the reason it could not be read is what is said.
fn the_extension_in(
    package: &Path,
) -> Result<(ZipArchive<File>, manifest::Manifest, String), String> {
    let file =
        File::open(package).map_err(|error| format!("{} 打不开：{error}", package.display()))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|error| format!("{} 不是能读的 zip 包：{error}", package.display()))?;

    let (index, prefix) = where_the_manifest_is(&mut archive)?;
    let text = read_the_manifest(&mut archive, index)?;
    // The reasons are the ones the manifest gave: they say which field is
    // wrong, and a person who wrote the manifest is the one who can fix it.
    let loaded = manifest::parse(&text);
    let Some(manifest) = loaded.manifest else {
        return Err(loaded.errors.join("；"));
    };

    // The id is the name of the folder that is going to be written, and it
    // comes out of a file that somebody else wrote: it is checked before it
    // is used.
    let id = manifest.id();
    install::check_the_id(&id)?;
    Ok((archive, manifest, prefix))
}

/// Where the manifest of the package is, and what has to be taken with it.
///
/// Two shapes are known: the manifest at the root of the package, or the
/// manifest in a folder at the root of the package (the way an extension is
/// usually published). A manifest that is deeper, or a package with two
/// manifests, is refused: the package says more than one thing about what it
/// is, and a person has to look at it.
fn where_the_manifest_is(archive: &mut ZipArchive<File>) -> Result<(usize, String), String> {
    let mut found: Vec<(usize, String)> = Vec::new();
    let mut buried: Vec<String> = Vec::new();
    for index in 0..archive.len() {
        let (name, is_dir) = {
            let entry = archive
                .by_index(index)
                .map_err(|error| format!("包里的第 {index} 个条目读不出来：{error}"))?;
            (
                entry
                    .name()
                    .map_err(|error| format!("包里的第 {index} 个条目读不出来：{error}"))?
                    .into_owned(),
                entry.is_dir(),
            )
        };
        if is_dir {
            continue;
        }
        let path = the_path_of(&name)?;
        let Some(prefix) = the_prefix_of_the_manifest(&path) else {
            // The name of the manifest is right, but it sits deeper than the
            // shapes this editor knows: that is worth saying, because the
            // package does hold an extension.
            if path.ends_with(FILE_NAME) {
                buried.push(path);
            }
            continue;
        };
        found.push((index, prefix));
    }
    match found.len() {
        0 if !buried.is_empty() => Err(format!(
            "包里的 {FILE_NAME} 藏得太深（{}）：清单要在包的根，或者根下的一个文件夹里",
            buried.join("、")
        )),
        0 => Err(format!("包里没有 {FILE_NAME}：这不是一个扩展的包")),
        1 => Ok(found.remove(0)),
        _ => {
            let names: Vec<&str> = found.iter().map(|(_, prefix)| prefix.as_str()).collect();
            Err(format!(
                "包里有不止一个 {FILE_NAME}（{}）：说不清该装哪一个",
                names.join("、")
            ))
        }
    }
}

/// The part of the path that has to be taken with the manifest, if this entry
/// is the manifest.
///
/// The manifest is at the root of the package, or in one folder at the root of
/// the package. Anything deeper is not a shape this editor knows.
fn the_prefix_of_the_manifest(path: &str) -> Option<String> {
    if path == FILE_NAME {
        return Some(String::new());
    }
    let mut parts = path.split('/');
    let folder = parts.next()?;
    let rest = parts.next()?;
    if parts.next().is_some() {
        // Deeper than one folder: not a shape this editor knows.
        return None;
    }
    if rest != FILE_NAME {
        return None;
    }
    Some(format!("{folder}/"))
}

/// The manifest of the package, as text.
fn read_the_manifest(archive: &mut ZipArchive<File>, index: usize) -> Result<String, String> {
    let mut entry = archive
        .by_index(index)
        .map_err(|error| format!("包里的清单读不出来：{error}"))?;
    let mut text = String::new();
    entry
        .read_to_string(&mut text)
        .map_err(|error| format!("包里的清单读不出来：{error}"))?;
    Ok(text)
}

/// The path of an entry, with the separators the same on every system.
///
/// A package is read on Windows, and Windows does not take `\` for a
/// separator inside a name: `a\b` is one file with a funny name on Windows and
/// two on Linux. The separators are therefore made the same first, so that
/// the check below is the same everywhere.
fn the_path_of(name: &str) -> Result<String, String> {
    let path = name.replace('\\', "/");
    let path = path.trim_end_matches('/');
    for part in path.split('/') {
        if part == ".." {
            // The entry wants to be written outside of the folder of the
            // extension: the whole package is refused, and the entry is
            // named so that the person can see which one it was.
            return Err(format!(
                "包里的条目 {name} 想写到扩展目录外面去：整个包不装"
            ));
        }
        if part.is_empty() {
            return Err(format!("包里的条目 {name} 的路径不对：整个包不装"));
        }
    }
    Ok(path.to_owned())
}

/// Takes the package apart into `target`.
///
/// Only what is under `prefix` is taken: the package may hold things that are
/// not the extension (a readme of the publisher, the resource forks of a
/// mac), and those are not installed.
fn unpack(archive: &mut ZipArchive<File>, prefix: &str, target: &Path) -> Result<(), String> {
    std::fs::create_dir_all(target)
        .map_err(|error| format!("{} 建不出来：{error}", target.display()))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("包里的第 {index} 个条目读不出来：{error}"))?;
        let name = entry
            .name()
            .map_err(|error| format!("包里的第 {index} 个条目读不出来：{error}"))?
            .into_owned();
        let is_dir = entry.is_dir();
        let is_link = entry.is_symlink();
        if is_link {
            // A link inside a package points somewhere else: it is not taken,
            // because what it points at is not in the package.
            continue;
        }
        let path = the_path_of(&name)?;
        let Some(relative) = path.strip_prefix(prefix) else {
            continue;
        };
        if relative.is_empty() {
            continue;
        }
        let destination = target.join(relative);
        if is_dir {
            std::fs::create_dir_all(&destination)
                .map_err(|error| format!("{} 建不出来：{error}", destination.display()))?;
            continue;
        }
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("{} 建不出来：{error}", parent.display()))?;
        }
        let mut file = File::create(&destination)
            .map_err(|error| format!("{} 建不出来：{error}", destination.display()))?;
        std::io::copy(&mut entry, &mut file)
            .map_err(|error| format!("{} 写不出来：{error}", destination.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::scratch_dir;
    use std::path::PathBuf;

    /// A manifest that says the extension is called `my-tool`.
    fn a_manifest() -> &'static str {
        r#"{ "name": "my-tool", "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" }, "main": "./main.js" }"#
    }

    /// A manifest that says who published the extension.
    fn a_manifest_of(publisher: &str) -> String {
        format!(
            r#"{{ "name": "my-tool", "publisher": "{publisher}", "version": "1.0.0", "engines": {{ "codeweaver": ">=0.10.0" }} }}"#
        )
    }

    /// A package with the given entries in it.
    fn a_package(name: &str, entries: &[(&str, &str)]) -> PathBuf {
        let directory = scratch_dir(name);
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (entry, content) in entries {
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            writer
                .start_file(*entry, options)
                .expect("the entry starts");
            std::io::Write::write_all(&mut writer, content.as_bytes())
                .expect("the entry is written");
        }
        let bytes = writer
            .finish()
            .expect("the package is finished")
            .into_inner();
        let path = directory.join("my-tool.zip");
        std::fs::write(&path, bytes).expect("the package is written");
        path
    }

    #[test]
    fn a_package_with_the_manifest_at_its_root_is_installed() {
        let package = a_package(
            "extensions-package-root",
            &[
                ("extension.json", a_manifest()),
                ("main.js", "export function activate() {}\n"),
            ],
        );
        let folder = scratch_dir("extensions-package-root-target");

        let installed = install_from_zip(&package, &folder, &[]).expect("it is installed");
        assert_eq!(installed.manifest.id(), "my-tool");
        assert!(
            installed.folder.join(FILE_NAME).is_file(),
            "the manifest came along"
        );
        assert!(
            installed.folder.join("main.js").is_file(),
            "the program came along"
        );
    }

    #[test]
    fn a_package_with_the_manifest_in_a_folder_is_installed() {
        // This is the way an extension is usually published: everything is in
        // one folder, and the folder is not part of the extension.
        let package = a_package(
            "extensions-package-in-a-folder",
            &[
                ("my-tool/extension.json", a_manifest()),
                ("my-tool/main.js", "export function activate() {}\n"),
                ("my-tool/lib/helper.js", "export const helper = 1;\n"),
            ],
        );
        let folder = scratch_dir("extensions-package-in-a-folder-target");

        let installed = install_from_zip(&package, &folder, &[]).expect("it is installed");
        assert_eq!(installed.manifest.id(), "my-tool");
        assert!(
            installed.folder.join(FILE_NAME).is_file(),
            "the manifest came along"
        );
        assert!(
            installed.folder.join("main.js").is_file(),
            "the program came along"
        );
        assert!(
            installed.folder.join("lib").join("helper.js").is_file(),
            "the folders inside the package came along"
        );
    }

    #[test]
    fn a_file_that_is_not_a_package_is_not_installed() {
        let directory = scratch_dir("extensions-package-not-a-package");
        let package = directory.join("my-tool.zip");
        std::fs::write(&package, "this is not a zip file").expect("the file is written");
        let folder = scratch_dir("extensions-package-not-a-package-target");

        let said = install_from_zip(&package, &folder, &[]).expect_err("it is not a package");
        assert!(said.contains("zip"), "got {said}");
        assert!(!folder.join("my-tool").exists(), "nothing was written");
    }

    #[test]
    fn a_package_without_a_manifest_is_not_installed() {
        let package = a_package(
            "extensions-package-without-a-manifest",
            &[("readme.md", "there is no extension in here\n")],
        );
        let folder = scratch_dir("extensions-package-without-a-manifest-target");

        let said = install_from_zip(&package, &folder, &[]).expect_err("it is not an extension");
        assert!(said.contains(FILE_NAME), "got {said}");
        assert!(!folder.join("my-tool").exists(), "nothing was written");
    }

    #[test]
    fn a_package_with_a_broken_manifest_says_which_field_is_wrong() {
        let package = a_package(
            "extensions-package-broken",
            &[("extension.json", r#"{ "version": "1.0.0" }"#)],
        );
        let folder = scratch_dir("extensions-package-broken-target");

        let said = install_from_zip(&package, &folder, &[]).expect_err("the manifest is not whole");
        assert!(said.contains("name"), "got {said}");
        assert!(!folder.join("my-tool").exists(), "nothing was written");
    }

    #[test]
    fn a_package_whose_manifest_is_too_deep_says_where_it_is() {
        let package = a_package(
            "extensions-package-deep-manifest",
            &[("my-tool/lib/extension.json", a_manifest())],
        );
        let folder = scratch_dir("extensions-package-deep-manifest-target");

        let said = install_from_zip(&package, &folder, &[]).expect_err("it is too deep");
        assert!(said.contains("藏得太深"), "got {said}");
        assert!(!folder.join("my-tool").exists(), "nothing was written");
    }

    #[test]
    fn a_package_with_two_manifests_is_not_installed() {
        let package = a_package(
            "extensions-package-two-manifests",
            &[
                ("extension.json", a_manifest()),
                ("other/extension.json", a_manifest()),
            ],
        );
        let folder = scratch_dir("extensions-package-two-manifests-target");

        let said = install_from_zip(&package, &folder, &[]).expect_err("it says two things");
        assert!(said.contains("不止一个"), "got {said}");
        assert!(!folder.join("my-tool").exists(), "nothing was written");
    }

    #[test]
    fn an_extension_that_is_already_installed_is_not_installed_again() {
        let package = a_package(
            "extensions-package-twice",
            &[("extension.json", a_manifest())],
        );
        let folder = scratch_dir("extensions-package-twice-target");

        install_from_zip(&package, &folder, &[]).expect("the first one is installed");
        let said = install_from_zip(&package, &folder, &[]).expect_err("it is already there");
        assert!(said.contains("已经装过"), "got {said}");
    }

    #[test]
    fn a_package_whose_entries_run_outside_is_refused() {
        // The package wants to write a file outside of the folder of the
        // extension: the whole package is refused.
        let package = a_package(
            "extensions-package-running-outside",
            &[
                ("extension.json", a_manifest()),
                ("../evil.txt", "this file does not belong here\n"),
            ],
        );
        let folder = scratch_dir("extensions-package-running-outside-target");

        let said = install_from_zip(&package, &folder, &[]).expect_err("it runs outside");
        assert!(said.contains("evil.txt"), "got {said}");
        assert!(!folder.join("my-tool").exists(), "nothing was written");
        assert!(
            !folder
                .parent()
                .expect("the folder has a parent")
                .join("evil.txt")
                .exists(),
            "nothing was written outside either"
        );
    }

    #[test]
    fn an_id_that_is_not_a_folder_name_is_refused() {
        // The publisher of the manifest is not checked by the manifest, so the
        // id can say something that is not a folder name.
        let package = a_package(
            "extensions-package-bad-id",
            &[("extension.json", &a_manifest_of("../evil"))],
        );
        let folder = scratch_dir("extensions-package-bad-id-target");

        let said = install_from_zip(&package, &folder, &[]).expect_err("the id is not a name");
        assert!(said.contains("斜杠"), "got {said}");
        assert!(!folder.join("my-tool").exists(), "nothing was written");
    }

    #[test]
    fn a_package_that_breaks_half_way_leaves_no_half_extension() {
        // The package says that `a` is a file and that `a/b.txt` is inside it:
        // one of the two cannot be written, and the folder that was being
        // written is taken away again.
        let package = a_package(
            "extensions-package-breaking",
            &[
                ("extension.json", a_manifest()),
                ("a", "a file\n"),
                ("a/b.txt", "a file inside a file\n"),
            ],
        );
        let folder = scratch_dir("extensions-package-breaking-target");

        let said = install_from_zip(&package, &folder, &[]).expect_err("it breaks");
        assert!(!said.is_empty(), "the reason is said");
        assert!(
            !folder.join("my-tool").exists(),
            "half an extension is not left behind"
        );
    }
}
