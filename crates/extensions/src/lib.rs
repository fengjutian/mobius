//! The extensions of the editor: what they are, where they live, and which of
//! them are on.
//!
//! This crate is the **bookkeeping** of the extension ecosystem, not the
//! running of it: it reads `extension.json`, finds the folders that hold
//! extensions, and remembers which ones the person switched off and which
//! market each one came from. It also reads a **market** — a list of
//! extensions that may be installed — and installs from it. Starting an
//! extension's program is a later step, and it is not in this crate.
//!
//! The rules that are **frozen** — the version of the API, the version
//! ranges, the capabilities — are in [`compat`], and they are written down in
//! `docs/EXTENSION_API.md`.
//!
//! Nothing here knows about a window: the files and folders are handed in, so
//! that every rule can be read and tested without an editor.

mod compat;
mod discovery;
mod download;
mod install;
mod manifest;
pub mod net;
mod package;
mod registry;
mod store;
#[cfg(test)]
mod testing;

pub use compat::{
    API_VERSION, Comparator, Compatibility, Constraint, EDITOR_VERSION, Op, PERMISSIONS,
    Permission, Version, check_permissions, compatibility, implemented_permissions, is_compatible,
    parse_constraint, parse_version, permission, permission_of_method,
};
pub use discovery::{
    Discovery, FILE_NAME as MANIFEST_FILE_NAME, Installed, discover, project_folder, user_folder,
};
pub use download::install_from_url;
pub use install::{install, is_in, uninstall};
pub use manifest::{
    ConfigurationContribution, Contribution, DebuggerContribution, GrammarContribution, Icon,
    KeybindingContribution, LanguageContribution, LanguageServerContribution,
    Loaded as LoadedManifest, Manifest, MenuContribution, Runtime, SIDEBAR_CONTAINER,
    SettingContribution, SnippetContribution, TaskDefinitionContribution, ThemeContribution,
    VIEW_TITLE_MENU, ViewContribution, parse, read,
};
pub use package::{install_from_zip, unpack_into};
pub use registry::{
    Entry as RegistryEntry, Index as RegistryIndex, downgrade_from_registry, install_from_registry,
    load as load_registry, load_from_file as load_registry_from_file,
    load_from_url as load_registry_from_url, parse as parse_registry, upgrade_from_registry,
};
pub use store::{
    Loaded as LoadedStore, Store, forget_source, read as read_store, user_path,
    write as write_store,
};
