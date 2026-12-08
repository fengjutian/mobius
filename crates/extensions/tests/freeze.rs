//! The frozen face of the extension API.
//!
//! These checks hold the contract of `docs/EXTENSION_API.md` in place: they
//! say what the version of the API is, what a manifest has to say, what a
//! version constraint means, and which permissions exist — with the values
//! written out, so that a change of any of them breaks a check instead of
//! quietly changing what an extension may do.

use codeweaver_extensions::{
    API_VERSION, EDITOR_VERSION, MANIFEST_FILE_NAME, PERMISSIONS, SIDEBAR_CONTAINER,
    VIEW_TITLE_MENU, check_permissions, compatibility, implemented_permissions, is_compatible,
    parse_constraint, parse_version,
};

/// The manifest of an extension that says everything it has to say.
fn a_manifest() -> &'static str {
    r#"{
        "name": "rust-tools",
        "displayName": "Rust Tools",
        "version": "1.2.0",
        "publisher": "codeweaver",
        "description": "A few commands for Rust projects",
        "engines": { "codeweaver": ">=0.10.0" },
        "main": "./main.js",
        "activationEvents": ["onCommand:rust-tools.format"],
        "contributes": {
            "commands": [
                { "command": "rust-tools.format", "title": "格式化 Rust 工程" }
            ],
            "views": { "sidebar": [ { "id": "rust-tools.panel", "name": "我的面板" } ] },
            "menus": { "view/title": [ { "command": "rust-tools.format", "when": "view == rust-tools.panel" } ] }
        }
    }"#
}

#[test]
fn the_version_of_the_api_is_the_one_that_is_written_down() {
    // The contract version only moves when the contract moves, and that is a
    // breaking change: this check is the thing that has to be changed with it.
    assert_eq!(API_VERSION, "0.4.0");
}

#[test]
fn the_editor_says_which_version_it_is() {
    let version = parse_version(EDITOR_VERSION).expect("the editor has a version");
    assert_eq!(version.to_string(), EDITOR_VERSION);
    // Every extension in this repository asks for `>=0.10.0`: an editor that
    // does not satisfy it would refuse the extensions of its own repository.
    assert_eq!(
        is_compatible(">=0.10.0", EDITOR_VERSION),
        Ok(true),
        "the editor has to satisfy the extensions of its own repository"
    );
}

#[test]
fn the_names_of_the_manifest_and_of_the_containers_are_frozen() {
    assert_eq!(MANIFEST_FILE_NAME, "extension.json");
    assert_eq!(SIDEBAR_CONTAINER, "sidebar");
    assert_eq!(VIEW_TITLE_MENU, "view/title");
}

#[test]
fn a_manifest_that_says_everything_is_read() {
    let loaded = codeweaver_extensions::parse(a_manifest());
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    let manifest = loaded.manifest.expect("the manifest is whole");
    assert_eq!(manifest.name, "rust-tools");
    assert_eq!(manifest.display_name, "Rust Tools");
    assert_eq!(manifest.version, "1.2.0");
    assert_eq!(manifest.publisher.as_deref(), Some("codeweaver"));
    assert_eq!(
        manifest.description.as_deref(),
        Some("A few commands for Rust projects")
    );
    assert_eq!(manifest.engines, ">=0.10.0");
    assert_eq!(manifest.main.as_deref(), Some("./main.js"));
    assert_eq!(manifest.activation, ["onCommand:rust-tools.format"]);
    assert_eq!(manifest.commands.len(), 1);
    assert_eq!(manifest.commands[0].command, "rust-tools.format");
    assert_eq!(manifest.commands[0].title, "格式化 Rust 工程");
    assert_eq!(manifest.views.len(), 1);
    assert_eq!(manifest.views[0].id, "rust-tools.panel");
    assert_eq!(manifest.menus.len(), 1);
    assert_eq!(manifest.menus[0].view, "rust-tools.panel");
    assert_eq!(manifest.id(), "codeweaver.rust-tools");
}

#[test]
fn a_manifest_without_a_name_says_exactly_what_is_wrong() {
    let loaded = codeweaver_extensions::parse(
        r#"{ "version": "1.0.0", "engines": { "codeweaver": ">=0.10.0" } }"#,
    );
    assert_eq!(loaded.manifest, None);
    assert_eq!(
        loaded.errors,
        vec![
            "extension.json 没有 name（或者名字里有大写、空格：只能用小写字母、数字、- _ .）"
                .to_owned()
        ]
    );
}

#[test]
fn a_manifest_without_a_version_says_exactly_what_is_wrong() {
    let loaded = codeweaver_extensions::parse(
        r#"{ "name": "one", "engines": { "codeweaver": ">=0.10.0" } }"#,
    );
    assert_eq!(loaded.manifest, None);
    assert_eq!(
        loaded.errors,
        vec!["扩展 one 没有 version（或者不是「主.次.修订」这样的数字）".to_owned()]
    );
}

#[test]
fn a_manifest_without_an_engine_says_exactly_what_is_wrong() {
    let loaded = codeweaver_extensions::parse(r#"{ "name": "one", "version": "1.0.0" }"#);
    assert_eq!(loaded.manifest, None);
    assert_eq!(
        loaded.errors,
        vec!["扩展 one 没有写 engines.codeweaver：不知道它给哪个版本的编辑器写".to_owned()]
    );
}

#[test]
fn a_manifest_that_says_nothing_says_all_three_things() {
    let loaded = codeweaver_extensions::parse("{}");
    assert_eq!(loaded.manifest, None);
    assert_eq!(loaded.errors.len(), 3, "got {:?}", loaded.errors);
    assert!(loaded.errors[0].contains("name"), "got {:?}", loaded.errors);
    assert!(
        loaded.errors[1].contains("version"),
        "got {:?}",
        loaded.errors
    );
    assert!(
        loaded.errors[2].contains("engines.codeweaver"),
        "got {:?}",
        loaded.errors
    );
}

#[test]
fn a_field_that_is_not_known_is_ignored() {
    // The rule of unknown fields: they are **ignored**, not refused. An
    // extension that is written for a later version of the editor still runs
    // on this one, as long as it says what this editor needs.
    let loaded = codeweaver_extensions::parse(
        r#"{
            "name": "one",
            "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "somethingNew": { "a": 1 },
            "iconPath": "./icon.png",
            "contributes": {
                "commands": [ { "command": "one.go", "title": "go" } ],
                "walkthroughs": [ { "id": "one" } ]
            }
        }"#,
    );
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    let manifest = loaded.manifest.expect("the manifest is whole");
    // The known parts are read as they always are...
    assert_eq!(manifest.commands.len(), 1);
    assert_eq!(manifest.commands[0].command, "one.go");
    // ...and the unknown ones are nowhere to be seen.
    assert!(manifest.views.is_empty());
    assert!(manifest.menus.is_empty());
    assert_eq!(manifest.main, None);
}

#[test]
fn a_contribution_that_is_known_but_broken_says_what_is_wrong() {
    // A field the editor knows is not ignored: it is read, and a piece of it
    // that does not have what it needs is said out loud.
    let loaded = codeweaver_extensions::parse(
        r#"{
            "name": "one",
            "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "contributes": {
                "themes": [ { "id": "one-dark" } ]
            }
        }"#,
    );
    assert_eq!(loaded.manifest, None);
    assert_eq!(
        loaded.errors,
        vec!["扩展 one 的第 1 条主题要有 id、label 和 path".to_owned()]
    );
}

#[test]
fn the_icon_of_an_extension_is_the_name_of_a_glyph() {
    // The icon is a **name**, not a picture: the editor draws the glyphs of
    // its own icon font, and the name says which one.
    let loaded = codeweaver_extensions::parse(
        r#"{
            "name": "one",
            "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "icon": "beaker"
        }"#,
    );
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    let manifest = loaded.manifest.expect("the manifest is whole");
    assert_eq!(
        manifest
            .icon
            .as_ref()
            .and_then(codeweaver_extensions::Icon::glyph),
        Some("beaker")
    );
}

#[test]
fn the_icon_of_an_extension_can_be_a_picture() {
    // A picture says so by its name: `.png` and `.svg` are pictures, and the
    // path is inside the folder of the extension.
    let loaded = codeweaver_extensions::parse(
        r#"{
            "name": "one",
            "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "icon": "./media/icon.svg"
        }"#,
    );
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    let manifest = loaded.manifest.expect("the manifest is whole");
    assert_eq!(
        manifest
            .icon
            .as_ref()
            .and_then(codeweaver_extensions::Icon::file),
        Some("./media/icon.svg")
    );
}

#[test]
fn an_icon_that_is_not_a_name_says_exactly_what_is_wrong() {
    let loaded = codeweaver_extensions::parse(
        r#"{
            "name": "one",
            "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "icon": 42
        }"#,
    );
    assert_eq!(loaded.manifest, None);
    assert_eq!(
        loaded.errors,
        vec!["扩展 one 的 icon 不是图标的名字，也不是图片的路径".to_owned()]
    );
}

#[test]
fn an_extension_that_does_not_say_where_it_runs_is_a_program_of_its_own() {
    // The field is **optional**: an extension that says nothing about it is
    // a program of its own, the way every extension was before.
    let loaded = codeweaver_extensions::parse(
        r#"{
            "name": "one",
            "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "main": "./main.js"
        }"#,
    );
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    let manifest = loaded.manifest.expect("the manifest is whole");
    assert_eq!(manifest.runtime, codeweaver_extensions::Runtime::Process);
    assert_eq!(manifest.runtime.name(), "process");
}

#[test]
fn an_extension_may_say_that_it_is_a_wasm_module() {
    let loaded = codeweaver_extensions::parse(
        r#"{
            "name": "one",
            "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "runtime": "wasm",
            "main": "./one.wasm"
        }"#,
    );
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    let manifest = loaded.manifest.expect("the manifest is whole");
    assert_eq!(manifest.runtime, codeweaver_extensions::Runtime::Wasm);
    assert_eq!(manifest.runtime.name(), "wasm");
}

#[test]
fn a_runtime_that_is_not_known_says_exactly_what_is_wrong() {
    let loaded = codeweaver_extensions::parse(
        r#"{
            "name": "one",
            "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "runtime": "electron"
        }"#,
    );
    assert_eq!(loaded.manifest, None);
    assert_eq!(loaded.errors.len(), 1, "got {:?}", loaded.errors);
    assert!(
        loaded.errors[0].contains("electron"),
        "got {:?}",
        loaded.errors
    );
    assert!(
        loaded.errors[0].contains("process") && loaded.errors[0].contains("wasm"),
        "got {:?}",
        loaded.errors
    );
}

#[test]
fn a_runtime_that_is_not_a_name_says_exactly_what_is_wrong() {
    let loaded = codeweaver_extensions::parse(
        r#"{
            "name": "one",
            "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "runtime": 42
        }"#,
    );
    assert_eq!(loaded.manifest, None);
    assert_eq!(
        loaded.errors,
        vec!["扩展 one 的 runtime 不是一个名字".to_owned()]
    );
}

#[test]
fn a_version_is_three_numbers_and_nothing_else() {
    assert_eq!(
        parse_version("1.2.3").expect("it is a version").to_string(),
        "1.2.3"
    );
    assert_eq!(
        parse_version("0.12.0")
            .expect("it is a version")
            .to_string(),
        "0.12.0"
    );
    // Two numbers are not a version.
    assert!(parse_version("1.2").is_err());
    // Four numbers are not a version either.
    assert!(parse_version("1.2.3.4").is_err());
    // A pre-release part is not a version here.
    assert!(parse_version("1.2.3-rc1").is_err());
    // Words are not numbers.
    assert!(parse_version("one.two.three").is_err());
    assert!(parse_version("").is_err());
}

#[test]
fn a_constraint_that_holds_is_held() {
    assert_eq!(is_compatible(">=0.10.0", "0.12.0"), Ok(true));
    assert_eq!(is_compatible(">=0.12.0", "0.12.0"), Ok(true));
    assert_eq!(is_compatible(">0.10.0", "0.12.0"), Ok(true));
    assert_eq!(is_compatible("<=0.12.0", "0.12.0"), Ok(true));
    assert_eq!(is_compatible("<0.13.0", "0.12.0"), Ok(true));
    assert_eq!(is_compatible("=0.12.0", "0.12.0"), Ok(true));
    // A version without a symbol in front of it means "exactly this one".
    assert_eq!(is_compatible("0.12.0", "0.12.0"), Ok(true));
    // Two comparisons have to hold together.
    assert_eq!(is_compatible(">=0.10.0 <0.13.0", "0.12.0"), Ok(true));
    assert_eq!(is_compatible(">=0.10.0,<0.13.0", "0.12.0"), Ok(true));
    assert_eq!(is_compatible(">=0.10.0 >=0.12.0", "0.12.0"), Ok(true));
}

#[test]
fn a_constraint_that_does_not_hold_is_not_held() {
    // The editor is older than the extension wants.
    assert_eq!(is_compatible(">=0.13.0", "0.12.0"), Ok(false));
    // The editor is newer than the extension wants.
    assert_eq!(is_compatible("<0.12.0", "0.12.0"), Ok(false));
    assert_eq!(is_compatible("<=0.11.0", "0.12.0"), Ok(false));
    // Only one of the two has to fail.
    assert_eq!(is_compatible(">=0.10.0 <0.13.0", "0.13.0"), Ok(false));
    // A version that is not the one asked for.
    assert_eq!(is_compatible("=0.11.0", "0.12.0"), Ok(false));
    assert_eq!(is_compatible("0.11.0", "0.12.0"), Ok(false));
}

#[test]
fn a_caret_holds_the_same_main_number() {
    assert_eq!(is_compatible("^1.0.0", "1.0.0"), Ok(true));
    assert_eq!(is_compatible("^1.0.0", "1.9.9"), Ok(true));
    assert_eq!(is_compatible("^1.0.0", "2.0.0"), Ok(false));
    assert_eq!(is_compatible("^1.0.0", "0.9.9"), Ok(false));
    // The smaller the number on the left, the more careful the range is.
    assert_eq!(is_compatible("^0.2.3", "0.2.9"), Ok(true));
    assert_eq!(is_compatible("^0.2.3", "0.3.0"), Ok(false));
    assert_eq!(is_compatible("^0.0.3", "0.0.3"), Ok(true));
    assert_eq!(is_compatible("^0.0.3", "0.0.4"), Ok(false));
}

#[test]
fn a_tilde_holds_the_same_middle_number() {
    assert_eq!(is_compatible("~1.2.3", "1.2.3"), Ok(true));
    assert_eq!(is_compatible("~1.2.3", "1.2.9"), Ok(true));
    assert_eq!(is_compatible("~1.2.3", "1.3.0"), Ok(false));
    assert_eq!(is_compatible("~1.2.3", "1.2.2"), Ok(false));
}

#[test]
fn a_constraint_that_cannot_be_read_is_an_error_and_not_a_no() {
    // A constraint that says nothing sensible cannot be told.
    assert!(is_compatible("", "0.12.0").is_err());
    assert!(is_compatible(">=abc", "0.12.0").is_err());
    assert!(is_compatible(">=1.2", "0.12.0").is_err());
    assert!(is_compatible(">=", "0.12.0").is_err());
    // A version that cannot be read cannot be told either.
    assert!(is_compatible(">=0.10.0", "0.12").is_err());
    assert!(is_compatible(">=0.10.0", "not-a-version").is_err());
}

#[test]
fn the_reason_of_an_incompatibility_says_both_versions() {
    let said = match compatibility(">=0.13.0", "0.12.0").expect("it can be told") {
        codeweaver_extensions::Compatibility::NotCompatible { reason } => reason,
        other => panic!("expected no fit, got {other:?}"),
    };
    assert!(said.contains(">=0.13.0"), "got {said}");
    assert!(said.contains("0.12.0"), "got {said}");
}

#[test]
fn a_constraint_that_is_read_says_what_it_is() {
    let constraint = parse_constraint(">=0.10.0 <0.13.0").expect("it can be read");
    assert_eq!(constraint.text, ">=0.10.0 <0.13.0");
    assert_eq!(constraint.comparators.len(), 2);
    assert_eq!(constraint.comparators[0].version.to_string(), "0.10.0");
    assert_eq!(constraint.comparators[1].version.to_string(), "0.13.0");
    // A symbol that stands on its own belongs to the number after it.
    let constraint = parse_constraint(">= 0.10.0").expect("it can be read");
    assert_eq!(constraint.comparators.len(), 1);
    assert_eq!(constraint.comparators[0].version.to_string(), "0.10.0");
}

#[test]
fn the_permissions_are_the_ones_that_are_written_down() {
    let names: Vec<&str> = PERMISSIONS.iter().map(|one| one.name).collect();
    assert_eq!(
        names,
        vec![
            "contributes.commands",
            "contributes.views",
            "contributes.menus",
            "contributes.themes",
            "contributes.languages",
            "contributes.languageServers",
            "contributes.snippets",
            "contributes.grammars",
            "workspace.read",
            "workspace.write",
            "editor.read",
            "editor.write",
            "view.write",
            "process.spawn",
            "network.http",
        ]
    );
    assert_eq!(
        implemented_permissions(),
        vec![
            "contributes.commands",
            "contributes.views",
            "contributes.menus",
            "contributes.themes",
            "contributes.languages",
            "contributes.languageServers",
            "contributes.snippets",
            "contributes.grammars",
            "workspace.read",
            "workspace.write",
            "editor.read",
            "editor.write",
            "view.write",
            "process.spawn",
            "network.http",
        ]
    );
}

#[test]
fn every_permission_of_the_contract_is_done_by_the_editor() {
    // The contract keeps the room for a permission that is **promised but not
    // done**: the editor says so rather than pretending. Today there is no
    // such name: everything that is written down is done, and a name that
    // comes later has to be written down with it.
    let promised: Vec<&str> = PERMISSIONS
        .iter()
        .filter(|one| !one.implemented)
        .map(|one| one.name)
        .collect();
    assert!(
        promised.is_empty(),
        "these are in the contract but not done: {promised:?}"
    );
}

#[test]
fn a_permission_that_is_not_there_is_refused() {
    let said = check_permissions(&["filesystem.write".to_owned()])
        .expect_err("it is not a permission of this editor");
    assert!(said.contains("filesystem.write"), "got {said}");
    assert!(said.contains("白名单"), "got {said}");
}

#[test]
fn the_permissions_the_editor_has_are_accepted() {
    assert_eq!(check_permissions(&[]), Ok(()));
    assert_eq!(check_permissions(&["workspace.read".to_owned()]), Ok(()));
    assert_eq!(
        check_permissions(&[
            "contributes.commands".to_owned(),
            "workspace.read".to_owned(),
            "workspace.write".to_owned(),
            "editor.read".to_owned(),
            "editor.write".to_owned(),
            "view.write".to_owned(),
            "process.spawn".to_owned(),
            "network.http".to_owned(),
        ]),
        Ok(())
    );
}
