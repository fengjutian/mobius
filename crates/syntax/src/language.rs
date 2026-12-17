//! The language of a file: which language a file is in.
//!
//! A file is put in a language by its extension, and by nothing else: the
//! name of the file may say more than its extension does, but only when the
//! extension says nothing (`Cargo.toml` is TOML, and `package.json` is JSON).
//!
//! The languages themselves are **not** written down here: they are the ones
//! the editor is built with, and they live in the [registry](crate::registry).
//! This module only asks the registry which language a file is in.

use std::path::Path;

use crate::registry::LanguageId;

/// The language of a file, by its name.
///
/// The languages of the editor come first: an extension adds files, it does
/// not take the files of the editor away. The registry holds both, in that
/// order.
pub fn language_of_path(path: &Path) -> Option<LanguageId> {
    let extension = path.extension()?.to_str()?;
    crate::registry::language_of_the_extension(extension)
}

/// The language of a file, by the name of the language.
///
/// The name may be written the way the person writes it, and the language
/// may be known by another name: `c++` is `cpp`, `ts` is `typescript`.
pub fn language_of_name(name: &str) -> Option<LanguageId> {
    crate::registry::language_of(name)
}
