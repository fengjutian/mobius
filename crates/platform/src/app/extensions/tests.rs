use super::*;
use crate::app_extensions::{BackgroundWake, send_and_wake};

#[test]
fn a_background_extension_answer_wakes_the_owner_after_it_is_sent() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let (wake_sender, wake_receiver) = std::sync::mpsc::channel();
    let wake: BackgroundWake = Some(Arc::new(move || {
        let _ = wake_sender.send(());
    }));

    send_and_wake(&sender, "ready", &wake);

    assert_eq!(receiver.recv().expect("the answer arrives"), "ready");
    wake_receiver.recv().expect("the owner is woken");
}

#[test]
fn an_extension_that_is_not_a_path_is_looked_for_in_the_markets() {
    let (mut app, _) = an_editor_with_its_own_settings("extension-no-market");
    // Without a market there is nowhere to look.
    assert!(!app.install_the_extension("publisher.name"));
    assert!(
        app.status
            .as_deref()
            .is_some_and(|text| text.contains("没有配市场"))
    );
}

#[test]
fn a_market_that_does_not_have_the_extension_says_so() {
    let (mut app, _) = an_editor_with_an_empty_market("market-check");
    // The name is not a path, so the editor looks for it in the market —
    // and the market does not have it. The install runs on a thread of
    // its own, so the window answers at once.
    assert!(app.install_the_extension("publisher.name"));
    assert!(
        app.status
            .as_deref()
            .is_some_and(|text| text.contains("正在从市场装扩展")),
        "got {:?}",
        app.status
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while app.extensions_state.installing_extension.is_some() && Instant::now() < deadline {
        app.pump_extension_install();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(app.extensions_state.installing_extension.is_none());
    assert!(
        app.status
            .as_deref()
            .is_some_and(|text| text.contains("里没有扩展 publisher.name")),
        "got {:?}",
        app.status
    );
}

#[test]
fn the_market_is_read_and_what_it_has_is_shown() {
    let mut app = an_editor_with_a_market("market-box");
    assert!(app.run_named_command("extension.market"));
    wait_for_the_market(&mut app);
    assert!(app.extensions_state.loading_market.is_none());

    let box_ = app
        .extensions_state
        .market_box
        .as_ref()
        .expect("the box lists the market");
    assert_eq!(box_.items().len(), 1);
    assert_eq!(box_.items()[0].name, "Rust Tools");
    assert_eq!(box_.items()[0].id, "codeweaver.rust-tools");
    assert_eq!(box_.items()[0].version, "1.2.0");
    assert_eq!(box_.items()[0].state, MarketState::NotInstalled);
}

#[test]
fn an_extension_that_is_picked_in_the_market_is_installed() {
    let package = a_package_to_install("market-package");
    let bytes = fs::read(&package).expect("the package is read");
    let (url, server) = serve_once(bytes);

    // The market says the extension is there, and where to get it.
    let directory = crate::testing::scratch_dir("market-install");
    let market = directory.join("market.json");
    fs::write(
        &market,
        format!(
            r#"{{ "extensions": [ {{ "id": "my-tool", "name": "my-tool",
                 "version": "1.0.0", "displayName": "My Tool",
                 "downloadUrl": "{url}" }} ] }}"#
        ),
    )
    .expect("the market is written");

    let (mut app, folder) = an_editor_with_its_own_extension_folder("extension-market-install");
    let _ = app.settings_state.user_settings.set(
        EXTENSION_MARKETPLACES,
        serde_json::json!([market.display().to_string()]),
    );

    // The market is read, and what it has is shown.
    assert!(app.run_named_command("extension.market"));
    wait_for_the_market(&mut app);
    let box_ = app
        .extensions_state
        .market_box
        .as_ref()
        .expect("the box lists the market");
    assert_eq!(box_.items().len(), 1);
    assert_eq!(box_.items()[0].name, "My Tool");

    // The picked extension is installed.
    app.handle_extension_box_key(&named(NamedKey::Enter), None);
    assert!(
        app.extensions_state.installing_extension.is_some(),
        "the install is on its way"
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while app.extensions_state.installing_extension.is_some() && Instant::now() < deadline {
        app.pump_extension_install();
        std::thread::sleep(Duration::from_millis(20));
    }
    server.join().expect("the server stops");
    assert!(
        app.extensions_state.installing_extension.is_none(),
        "the install is done"
    );
    assert_eq!(
        app.extensions_state.extensions.len(),
        1,
        "the extension is installed"
    );
    assert!(
        folder.join("my-tool").is_dir(),
        "the extension is in the folder of the user"
    );

    // The market it came from is written down.
    let store = app
        .extensions_state
        .extension_store_path
        .clone()
        .expect("the switches have a place");
    let loaded = extensions::read_store(&store);
    assert_eq!(
        loaded.store.source_of("my-tool"),
        Some(market.display().to_string().as_str()),
        "the market of the extension is remembered"
    );
}

#[test]
fn an_extension_of_the_market_is_brought_up_to_date() {
    // The extension that is installed is the old one.
    let (mut app, folder) = an_editor_with_its_own_extension_folder("extension-market-upgrade");
    let installed = folder.join("my-tool");
    fs::create_dir_all(&installed).expect("the folder is made");
    fs::write(
        installed.join("extension.json"),
        r#"{ "name": "my-tool", "displayName": "My Tool", "version": "1.0.0",
                 "engines": { "codeweaver": ">=0.10.0" }, "main": "./main.js" }"#,
    )
    .expect("the manifest is written");
    fs::write(installed.join("main.js"), "// the 1.0.0 one\n").expect("the program is written");
    app.load_extensions_from(vec![folder.clone()]);
    assert_eq!(
        app.extensions_state.extensions.len(),
        1,
        "the extension is installed"
    );

    // The market has a newer one.
    let bytes = a_package_of_a_version("market-upgrade", "2.0.0");
    let (url, server) = serve_once(bytes);
    let directory = crate::testing::scratch_dir("market-upgrade-market");
    let market = directory.join("market.json");
    fs::write(
        &market,
        format!(
            r#"{{ "extensions": [ {{ "id": "my-tool", "name": "my-tool",
                 "version": "2.0.0", "displayName": "My Tool",
                 "downloadUrl": "{url}" }} ] }}"#
        ),
    )
    .expect("the market is written");
    let _ = app.settings_state.user_settings.set(
        EXTENSION_MARKETPLACES,
        serde_json::json!([market.display().to_string()]),
    );

    // The market is read: the extension is there, and it may be
    // brought up to date.
    assert!(app.run_named_command("extension.market"));
    wait_for_the_market(&mut app);
    let box_ = app
        .extensions_state
        .market_box
        .as_ref()
        .expect("the box lists the market");
    assert_eq!(box_.items().len(), 1);
    assert_eq!(box_.items()[0].state, MarketState::Upgradable);
    assert_eq!(
        box_.items()[0].installed_version.as_deref(),
        Some("1.0.0"),
        "the version that is installed is said"
    );

    // The picked extension is brought up to date.
    app.handle_extension_box_key(&named(NamedKey::Enter), None);
    assert!(
        app.extensions_state.installing_extension.is_some(),
        "the upgrade is on its way"
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while app.extensions_state.installing_extension.is_some() && Instant::now() < deadline {
        app.pump_extension_install();
        std::thread::sleep(Duration::from_millis(20));
    }
    server.join().expect("the server stops");
    assert!(
        app.extensions_state.installing_extension.is_none(),
        "the upgrade is done"
    );

    // The new version is the one that is installed now.
    assert_eq!(
        app.extensions_state.extensions.len(),
        1,
        "the extension is still there"
    );
    assert_eq!(app.extensions_state.extensions[0].manifest.version, "2.0.0");
    assert_eq!(
        fs::read_to_string(installed.join("main.js")).expect("the program is there"),
        "// the 2.0.0 one\n",
        "the new program is in place"
    );
    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("升好了"), "got {said}");
}

#[test]
fn an_extension_of_the_market_is_taken_back_to_an_older_version() {
    // The extension that is installed is the newer one.
    let (mut app, folder) = an_editor_with_its_own_extension_folder("extension-market-downgrade");
    let installed = folder.join("my-tool");
    fs::create_dir_all(&installed).expect("the folder is made");
    fs::write(
        installed.join("extension.json"),
        r#"{ "name": "my-tool", "displayName": "My Tool", "version": "2.0.0",
             "engines": { "codeweaver": ">=0.10.0" }, "main": "./main.js" }"#,
    )
    .expect("the manifest is written");
    fs::write(installed.join("main.js"), "// the 2.0.0 one\n").expect("the program is written");
    app.load_extensions_from(vec![folder.clone()]);
    assert_eq!(
        app.extensions_state.extensions.len(),
        1,
        "the extension is installed"
    );

    // The market has an older one.
    let bytes = a_package_of_a_version("market-downgrade", "1.0.0");
    let (url, server) = serve_once(bytes);
    let directory = crate::testing::scratch_dir("market-downgrade-market");
    let market = directory.join("market.json");
    fs::write(
        &market,
        format!(
            r#"{{ "extensions": [ {{ "id": "my-tool", "name": "my-tool",
                 "version": "1.0.0", "displayName": "My Tool",
                 "downloadUrl": "{url}" }} ] }}"#
        ),
    )
    .expect("the market is written");
    let _ = app.settings_state.user_settings.set(
        EXTENSION_MARKETPLACES,
        serde_json::json!([market.display().to_string()]),
    );

    // The market is read: the extension is there, and it may be taken back.
    assert!(app.run_named_command("extension.market"));
    wait_for_the_market(&mut app);
    let box_ = app
        .extensions_state
        .market_box
        .as_ref()
        .expect("the box lists the market");
    assert_eq!(box_.items().len(), 1);
    assert_eq!(box_.items()[0].state, MarketState::Downgradable);
    assert_eq!(
        box_.items()[0].installed_version.as_deref(),
        Some("2.0.0"),
        "the version that is installed is said"
    );

    // The picked extension is taken back.
    app.handle_extension_box_key(&named(NamedKey::Enter), None);
    assert!(
        app.extensions_state.installing_extension.is_some(),
        "the downgrade is on its way"
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while app.extensions_state.installing_extension.is_some() && Instant::now() < deadline {
        app.pump_extension_install();
        std::thread::sleep(Duration::from_millis(20));
    }
    server.join().expect("the server stops");
    assert!(
        app.extensions_state.installing_extension.is_none(),
        "the downgrade is done"
    );

    // The older version is the one that is installed now.
    assert_eq!(
        app.extensions_state.extensions.len(),
        1,
        "the extension is still there"
    );
    assert_eq!(app.extensions_state.extensions[0].manifest.version, "1.0.0");
    assert_eq!(
        fs::read_to_string(installed.join("main.js")).expect("the program is there"),
        "// the 1.0.0 one\n",
        "the older program is in place"
    );
    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("降好了"), "got {said}");
}

#[test]
fn writing_in_the_market_narrows_the_list_down() {
    let mut app = an_editor_with_a_market("market-filter");
    assert!(app.run_named_command("extension.market"));
    wait_for_the_market(&mut app);

    let box_ = app
        .extensions_state
        .market_box
        .as_ref()
        .expect("the box lists the market");
    assert_eq!(box_.items().len(), 1);
    assert_eq!(box_.visible().len(), 1);

    // Writing something that is not there leaves nothing to pick.
    app.handle_extension_box_key(&character("z"), None);
    let box_ = app
        .extensions_state
        .market_box
        .as_ref()
        .expect("the box is still open");
    assert_eq!(box_.filter(), "z");
    assert_eq!(box_.visible().len(), 0);
    assert!(box_.selected_item().is_none(), "there is nothing to pick");

    // Taking it away brings the list back.
    app.handle_extension_box_key(&named(NamedKey::Backspace), None);
    let box_ = app
        .extensions_state
        .market_box
        .as_ref()
        .expect("the box is still open");
    assert_eq!(box_.filter(), "");
    assert_eq!(box_.visible().len(), 1);
}

#[test]
fn the_market_can_be_narrowed_down_to_a_category() {
    let mut app = an_editor_with_categories("market-category");
    assert!(app.run_named_command("extension.market"));
    wait_for_the_market(&mut app);

    // The categories of the market are there to be picked.
    let box_ = app
        .extensions_state
        .market_box
        .as_ref()
        .expect("the box lists the market");
    assert_eq!(box_.categories(), vec!["programming", "formatters"]);
    assert_eq!(box_.visible().len(), 2);
    assert_eq!(box_.items()[0].categories, vec!["programming"]);

    // Tab picks the first category, and the list narrows down to it.
    app.handle_extension_box_key(&named(NamedKey::Tab), None);
    let box_ = app
        .extensions_state
        .market_box
        .as_ref()
        .expect("the box is still open");
    assert_eq!(box_.category(), Some("programming"));
    assert_eq!(box_.visible().len(), 1);
    assert_eq!(box_.visible()[0].id, "codeweaver.rust-tools");

    // The next one, and then every category again.
    app.handle_extension_box_key(&named(NamedKey::Tab), None);
    let box_ = app
        .extensions_state
        .market_box
        .as_ref()
        .expect("the box is still open");
    assert_eq!(box_.category(), Some("formatters"));
    app.handle_extension_box_key(&named(NamedKey::Tab), None);
    let box_ = app
        .extensions_state
        .market_box
        .as_ref()
        .expect("the box is still open");
    assert_eq!(box_.category(), None, "every category comes back");
    assert_eq!(box_.visible().len(), 2);
}

#[test]
fn a_market_that_is_not_written_in_the_settings_says_so() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.run_named_command("extension.market"));
    assert!(
        app.status
            .as_deref()
            .is_some_and(|text| text.contains("没有配市场")),
        "got {:?}",
        app.status
    );
    assert!(
        app.extensions_state.market_box.is_none(),
        "there is no market to show"
    );
}

#[test]
fn an_extension_of_the_market_that_is_already_there_is_not_installed_again() {
    let mut app = an_editor_with_a_market("market-installed");
    assert!(app.run_named_command("extension.market"));
    wait_for_the_market(&mut app);

    // The extension is installed by hand: the market says it is there.
    let box_ = app
        .extensions_state
        .market_box
        .as_mut()
        .expect("the box lists the market");
    assert!(box_.mark_installed("codeweaver.rust-tools"));

    app.handle_extension_box_key(&named(NamedKey::Enter), None);
    assert!(
        app.extensions_state.installing_extension.is_none(),
        "nothing is installed: it is already there"
    );
    assert!(
        app.status
            .as_deref()
            .is_some_and(|text| text.contains("已经装过了")),
        "got {:?}",
        app.status
    );
}

#[test]
fn the_key_an_extension_binds_is_put_on_its_command() {
    let directory = scratch_dir("extension-keybinding");
    let extension = extensions::project_folder(&directory).join("one");
    fs::create_dir_all(&extension).expect("the folder is made");
    fs::write(
        extension.join("extension.json"),
        r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                 "engines": { "codeweaver": ">=0.10.0" },
                 "contributes": {
                     "commands": [ { "command": "one.go", "title": "跑 One" } ],
                     "keybindings": [ { "key": "ctrl+alt+b", "command": "one.go" } ]
                 } }"#,
    )
    .expect("the manifest is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    let command = app.commands.get("one.go").expect("the command is there");
    let key = command.keybinding.as_ref().expect("the key is on it");
    assert_eq!(key.text(), "Ctrl+Alt+B");
}

#[test]
fn an_extension_is_switched_off_and_the_switch_is_remembered() {
    let (directory, _) = a_project_with_an_extension("extensions-toggle");
    let store = directory.join("extensions.json");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(store.clone());
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    app.toggle_extension("one");
    assert!(
        !app.extensions_state.extensions[0].enabled,
        "the extension is off"
    );
    let loaded = extensions::read_store(&store);
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    assert!(loaded.store.is_disabled("one"), "the switch is on disk");

    // Switching it on again takes the entry out of the file.
    app.toggle_extension("one");
    assert!(app.extensions_state.extensions[0].enabled);
    let loaded = extensions::read_store(&store);
    assert!(!loaded.store.is_disabled("one"));
}

#[test]
fn an_extension_that_is_switched_off_is_not_told_to_the_host_any_more() {
    let source = an_extension_to_install("toggle-host");
    let (mut app, _) = an_editor_with_its_own_extension_folder("extensions-toggle-host");
    assert!(app.install_the_extension(&source.display().to_string()));
    assert_eq!(
        extension_host::specs_of(&app.extensions_state.extensions).len(),
        1,
        "the host is told about the extension"
    );

    app.toggle_extension("my-tool");
    assert!(
        extension_host::specs_of(&app.extensions_state.extensions).is_empty(),
        "the host is not told about an extension that is off"
    );

    // The host is started again, so that the extension that was switched
    // off is not running any more.
    app.set_extension_host(extension_host::HostProgram {
        program: "this-program-is-not-there-at-all".to_owned(),
        args: Vec::new(),
    });
    app.toggle_extension("my-tool");
    assert!(
        app.extensions_state.extension_host_problem.is_some(),
        "the host was started again"
    );
}

#[test]
fn an_empty_extensions_section_says_where_to_put_one() {
    let directory = scratch_dir("extensions-empty-section");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.translator = crate::i18n::Translator::new(crate::i18n::Locale::ZhCn);
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(Vec::new());
    app.layout_state.sidebar.section = Section::Builtin(activity_bar::Activity::Extensions);

    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 600.0));
    assert_eq!(rows.len(), 3);
    assert!(
        rows[0].title.contains("浏览扩展市场"),
        "got {}",
        rows[0].title
    );
    assert_eq!(
        rows[0].action,
        SideBarAction::RunCommand("extension.market".to_owned())
    );
    assert!(rows[1].title.contains("安装扩展"), "got {}", rows[1].title);
    assert_eq!(
        rows[1].action,
        SideBarAction::RunCommand("extension.install".to_owned())
    );
    assert!(
        rows[2].title.contains("extensions"),
        "got {}",
        rows[2].title
    );
}

#[test]
fn an_extension_that_cannot_be_read_is_named_in_the_section() {
    let directory = scratch_dir("extensions-broken-section");
    let extension = extensions::project_folder(&directory).join("broken");
    fs::create_dir_all(&extension).expect("the folder is made");
    fs::write(extension.join("extension.json"), "{ not json").expect("the file is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);
    app.layout_state.sidebar.section = Section::Builtin(activity_bar::Activity::Extensions);

    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 600.0));
    assert_eq!(rows.len(), 3, "the error has a row of its own");
    assert!(
        rows[2].title.contains("读不出来"),
        "the reason is in the row: {}",
        rows[2].title
    );
}

#[test]
fn the_command_of_an_extension_is_in_the_command_table() {
    let directory = a_project_with_an_extension_that_has_commands("extension-command", true);
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    let command = app
        .commands
        .get("one.go")
        .expect("the command of the extension is in the table");
    assert_eq!(command.title, "跑 One");
    assert_eq!(
        command.category, "One",
        "the group is the name of the extension"
    );
}

#[test]
fn the_command_of_an_extension_is_in_the_panel() {
    let directory = a_project_with_an_extension_that_has_commands("extension-panel", true);
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    app.open_palette();
    let palette = app
        .search_state
        .palette
        .as_ref()
        .expect("the panel is open");
    let found = palette
        .rows()
        .into_iter()
        .find(|row| row.command.id == "one.go")
        .expect("the command of the extension is in the panel");
    assert_eq!(found.command.category, "One");
}

#[test]
fn an_extension_that_is_switched_off_takes_its_command_with_it() {
    let directory = a_project_with_an_extension_that_has_commands("extension-switch-off", true);
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);
    assert!(app.commands.get("one.go").is_some(), "the command is there");

    app.toggle_extension("one");
    assert!(
        app.commands.get("one.go").is_none(),
        "the command of an extension that is off is gone"
    );
    assert!(app.extensions_state.extension_commands.is_empty());
}

#[test]
fn the_command_of_an_extension_without_a_program_says_that_it_cannot_run() {
    let directory = a_project_with_an_extension_that_has_commands("extension-no-main", false);
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    assert!(app.run_named_command("one.go"));
    let status = app.status.clone().expect("the editor says something");
    assert!(status.contains("没有程序"), "got {status}");
}

#[test]
fn the_command_of_an_extension_without_a_host_says_that_there_is_none() {
    let directory = a_project_with_an_extension_that_has_commands("extension-no-host", true);
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);
    assert!(
        app.extensions_state.extension_hosts.is_empty(),
        "there is no host"
    );

    assert!(app.run_named_command("one.go"));
    let status = app.status.clone().expect("the editor says something");
    assert!(status.contains("扩展宿主没有起来"), "got {status}");
}

#[test]
fn a_host_that_cannot_be_started_says_why() {
    // **One host per extension**: a host is only started when there is an
    // extension for it to serve.
    let source = an_extension_to_install("host-cannot-start");
    let (mut app, _) = an_editor_with_its_own_extension_folder("extension-host-no-host");
    assert!(app.install_the_extension(&source.display().to_string()));
    app.set_extension_host(extension_host::HostProgram {
        program: "this-program-is-not-there-at-all".to_owned(),
        args: Vec::new(),
    });
    app.start_extension_host();

    assert!(
        app.extensions_state.extension_hosts.is_empty(),
        "there is no host"
    );
    let problem = app
        .extensions_state
        .extension_host_problem
        .clone()
        .expect("the editor says why");
    assert!(problem.contains("宿主起不来"), "got {problem}");
}

#[test]
fn a_command_that_belongs_to_nobody_is_not_run_by_the_host() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(!app.run_named_command("nothing.likes.this"));
    let status = app.status.clone().expect("the editor says something");
    assert!(status.contains("nothing.likes.this"), "got {status}");
}

#[test]
fn an_extension_is_installed_and_its_command_comes_with_it() {
    let source = an_extension_to_install("install");
    let (mut app, folder) = an_editor_with_its_own_extension_folder("extension-install");

    // The command opens the box that asks for the folder.
    assert!(app.run_named_command("extension.install"));
    assert!(
        app.extensions_state.extension_box.is_some(),
        "the box asks for the path"
    );

    app.extensions_state
        .extension_box
        .as_mut()
        .expect("the box is open")
        .set_text(&source.display().to_string());
    app.handle_extension_box_key(&named(NamedKey::Enter), None);

    assert_eq!(
        app.extensions_state.extensions.len(),
        1,
        "the extension is installed"
    );
    assert!(
        app.commands.get("my-tool.go").is_some(),
        "its command is in the command table"
    );
    assert!(
        folder.join("my-tool").is_dir(),
        "the extension is in the folder of the user"
    );
    assert!(
        app.extensions_state.extension_box.is_none(),
        "the box is closed"
    );
    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("装好了"), "got {said}");
}

#[test]
fn an_extension_in_a_package_is_installed_and_its_command_comes_with_it() {
    let package = a_package_to_install("package");
    let (mut app, folder) = an_editor_with_its_own_extension_folder("extension-install-package");

    // The command opens the box that asks for the path.
    assert!(app.run_named_command("extension.install"));
    app.extensions_state
        .extension_box
        .as_mut()
        .expect("the box is open")
        .set_text(&package.display().to_string());
    app.handle_extension_box_key(&named(NamedKey::Enter), None);

    assert_eq!(
        app.extensions_state.extensions.len(),
        1,
        "the extension is installed"
    );
    assert!(
        app.commands.get("my-tool.go").is_some(),
        "its command is in the command table"
    );
    assert!(
        folder.join("my-tool").join("extension.json").is_file(),
        "the extension is in the folder of the user"
    );
    assert!(
        folder.join("my-tool").join("main.js").is_file(),
        "the program came along"
    );
    assert!(
        app.extensions_state.extension_box.is_none(),
        "the box is closed"
    );
    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("装好了"), "got {said}");
    assert!(said.contains("zip"), "the package is named: got {said}");
}

#[test]
fn a_folder_that_is_not_an_extension_is_not_installed_and_the_reason_is_said() {
    let directory = scratch_dir("extension-install-not-an-extension");
    let source = directory.join("source");
    fs::create_dir_all(&source).expect("the folder is made");
    let (mut app, _) =
        an_editor_with_its_own_extension_folder("extension-install-not-an-extension-editor");

    assert!(app.run_named_command("extension.install"));
    app.extensions_state
        .extension_box
        .as_mut()
        .expect("the box is open")
        .set_text(&source.display().to_string());
    app.handle_extension_box_key(&named(NamedKey::Enter), None);

    assert!(
        app.extensions_state.extensions.is_empty(),
        "nothing was installed"
    );
    let said = app.status.clone().expect("the editor says why");
    assert!(said.contains("extension.json"), "got {said}");
    assert!(
        app.extensions_state.extension_box.is_some(),
        "the box stays open"
    );
}

#[test]
fn an_extension_that_is_already_installed_is_not_installed_again() {
    let source = an_extension_to_install("twice");
    let (mut app, _) = an_editor_with_its_own_extension_folder("extension-install-twice");
    assert!(app.install_the_extension(&source.display().to_string()));
    assert_eq!(app.extensions_state.extensions.len(), 1);

    assert!(!app.install_the_extension(&source.display().to_string()));
    let said = app.status.clone().expect("the editor says why");
    assert!(said.contains("已经装过"), "got {said}");
    assert_eq!(
        app.extensions_state.extensions.len(),
        1,
        "there is still one extension"
    );
}

#[test]
fn an_extension_is_taken_away_and_its_command_goes_with_it() {
    let source = an_extension_to_install("other-tab");
    let (mut app, folder) = an_editor_with_its_own_extension_folder("extension-uninstall");
    assert!(app.install_the_extension(&source.display().to_string()));
    assert!(
        app.commands.get("my-tool.go").is_some(),
        "the command is there"
    );

    assert!(app.run_named_command("extension.uninstall"));
    let box_ = app
        .extensions_state
        .extension_pick_box
        .as_ref()
        .expect("the box lists the extensions");
    assert_eq!(box_.items().len(), 1);
    assert!(
        box_.items()[0].removable,
        "it is the user's own, so it may go"
    );

    // The first Enter says it again: nothing is taken away yet.
    app.handle_extension_box_key(&named(NamedKey::Enter), None);
    assert!(
        folder.join("my-tool").is_dir(),
        "it is still there: nothing was taken away"
    );
    let said = app.status.clone().expect("the editor says what it will do");
    assert!(said.contains("回车就是删了"), "got {said}");

    // The second Enter takes it away.
    app.handle_extension_box_key(&named(NamedKey::Enter), None);
    assert!(!folder.join("my-tool").exists(), "the folder is gone");
    assert!(
        app.extensions_state.extensions.is_empty(),
        "the extension is not there anymore"
    );
    assert!(
        app.commands.get("my-tool.go").is_none(),
        "its command is gone with it"
    );
}

#[test]
fn the_market_an_extension_came_from_is_forgotten_when_it_is_taken_away() {
    let source = an_extension_to_install("forget-source");
    let (mut app, _folder) = an_editor_with_its_own_extension_folder("extension-uninstall-source");
    assert!(app.install_the_extension(&source.display().to_string()));
    let store_path = app
        .extensions_state
        .extension_store_path
        .clone()
        .expect("the switches have a place");

    // The extension is written down as coming from a market.
    let mut store = extensions::read_store(&store_path).store;
    store.record_source("my-tool", "https://example.org/index.json");
    extensions::write_store(&store_path, &store).expect("the store is written");

    assert!(app.run_named_command("extension.uninstall"));
    app.handle_extension_box_key(&named(NamedKey::Enter), None);
    app.handle_extension_box_key(&named(NamedKey::Enter), None);
    assert!(
        app.extensions_state.extensions.is_empty(),
        "the extension is gone"
    );

    let loaded = extensions::read_store(&store_path);
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    assert_eq!(
        loaded.store.source_of("my-tool"),
        None,
        "the market of an extension that is not there any more is not left behind"
    );
}

#[test]
fn the_extension_of_the_project_is_not_taken_away() {
    let (directory, extension) = a_project_with_an_extension("extension-project-stays");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_folder = Some(directory.join("extensions"));
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    assert!(app.run_named_command("extension.uninstall"));
    let box_ = app
        .extensions_state
        .extension_pick_box
        .as_ref()
        .expect("the box lists the extensions");
    assert_eq!(box_.items().len(), 1);
    assert!(
        !box_.items()[0].removable,
        "the extension of the project is not the user's to take away"
    );

    app.handle_extension_box_key(&named(NamedKey::Enter), None);
    assert!(extension.is_dir(), "the source is still there");
    let said = app.status.clone().expect("the editor says why");
    assert!(said.contains("关掉"), "got {said}");
    assert!(
        app.extensions_state.extension_pick_box.is_none(),
        "the box is closed"
    );
}

#[test]
fn the_extensions_are_read_again_when_they_are_reloaded() {
    let source = an_extension_to_install("undo");
    let (mut app, folder) = an_editor_with_its_own_extension_folder("extension-reload");
    assert!(app.extensions_state.extensions.is_empty());

    // The extension is put into the folder by hand: the reload is what
    // finds it.
    fs::create_dir_all(folder.join("my-tool")).expect("the folder is made");
    fs::copy(
        source.join("extension.json"),
        folder.join("my-tool").join("extension.json"),
    )
    .expect("the manifest is copied");

    assert!(app.run_named_command("extension.reload"));
    assert_eq!(
        app.extensions_state.extensions.len(),
        1,
        "the extension is found"
    );
    assert!(
        app.commands.get("my-tool.go").is_some(),
        "its command is in the command table"
    );
}

#[test]
fn the_host_is_started_again_when_the_extensions_are_reloaded() {
    // **One host per extension**: the host is only started when there is
    // an extension for it to serve.
    let source = an_extension_to_install("host-reload");
    let (mut app, _) = an_editor_with_its_own_extension_folder("extension-host-reload");
    assert!(app.install_the_extension(&source.display().to_string()));
    app.set_extension_host(extension_host::HostProgram {
        program: "this-program-is-not-there-at-all".to_owned(),
        args: Vec::new(),
    });
    app.start_extension_host();
    assert!(
        app.extensions_state.extension_host_problem.is_some(),
        "the host could not start"
    );

    // The reload starts the host again: the reason it could not start is
    // said again, and not the one from before.
    app.extensions_state.extension_host_problem = Some("the reason from before".to_owned());
    app.reload_the_extensions();
    let problem = app
        .extensions_state
        .extension_host_problem
        .clone()
        .expect("the host was asked again");
    assert!(problem.contains("宿主起不来"), "got {problem}");
    assert_ne!(problem, "the reason from before", "the reason is a new one");
}

#[test]
fn the_host_that_is_running_knows_about_the_extension_that_was_just_installed() {
    // The host is told which extensions there are when it is started: a
    // host that is not started again does not know about the extension
    // that was just installed. The fake host says which extensions it was
    // told, and the log of the run is where the editor keeps what it
    // heard.
    let Some(host) = the_fake_host() else {
        return;
    };
    let source = an_extension_to_install("closed");
    let (mut app, _) = an_editor_with_its_own_extension_folder("extension-host-restart");
    let log = scratch("extension-host-restart.log");
    app.dev_state.dev_log = Some(Arc::new(devlog::DevLog::open(log.clone())));

    app.set_extension_host(extension_host::HostProgram {
        program: host.display().to_string(),
        args: Vec::new(),
    });
    // **One host per extension**: the host of an extension is started
    // when the extension is there, and it is told about that extension.
    assert!(app.install_the_extension(&source.display().to_string()));
    app.start_extension_host();
    assert!(
        !app.extensions_state.extension_hosts.is_empty(),
        "the host is running"
    );

    // What the host said about the extensions it was told is in the log.
    let mut said = String::new();
    for _ in 0..100 {
        app.pump_extension_host();
        said = fs::read_to_string(&log).unwrap_or_default();
        if said.contains("my-tool") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        said.contains("my-tool"),
        "the host that is running now was told about the extension: {said}"
    );
}

#[test]
fn the_view_of_an_extension_that_has_no_program_is_not_there_and_it_is_said() {
    let app = an_editor_with_a_view("extension-view-no-main", false);

    assert!(
        app.the_view_sections().is_empty(),
        "a view without a program could never be filled"
    );
    let status = app.status.clone().expect("the editor says something");
    assert!(status.contains("视图"), "got {status}");
    assert!(status.contains("one.panel"), "got {status}");
}

#[test]
fn a_method_the_extension_did_not_ask_for_is_refused() {
    // The extension says in its manifest what it needs. A method that
    // belongs to a permission it did not ask for is **refused**: the
    // editor gives an extension nothing more than it said it needs.
    let mut app = an_editor_with_a_manifest(
        "extension-permission-gate",
        r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "main": "./main.js" }"#,
    );
    let said = the_ready_answer(
        &mut app,
        "one",
        "process/spawn",
        &serde_json::json!({ "command": "cmd" }),
    )
    .expect_err("the extension did not ask for it");
    assert!(said.contains("process.spawn"), "got {said}");
    assert!(said.contains("没有要"), "got {said}");
}

#[test]
fn a_method_the_extension_asked_for_is_not_refused() {
    let mut app = an_editor_with_a_manifest(
        "extension-permission-asked",
        r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "main": "./main.js",
                "permissions": [ "workspace.read" ] }"#,
    );
    let answer = the_ready_answer(
        &mut app,
        "one",
        "workspace/workspaceFolders",
        &serde_json::json!({}),
    )
    .expect("the extension asked for it");
    assert!(answer.get("folders").is_some(), "got {answer}");
}

#[test]
fn a_process_the_extension_asked_for_is_started_and_the_editor_holds_it() {
    let mut app = an_editor_with_a_manifest(
        "extension-process-spawn",
        r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "main": "./main.js",
                "permissions": [ "process.spawn" ] }"#,
    );
    let answer = the_ready_answer(
        &mut app,
        "one",
        "process/spawn",
        &serde_json::json!({ "command": "cmd", "args": [ "/c", "exit" ] }),
    )
    .expect("the process starts");
    assert!(
        answer["pid"].as_u64().is_some_and(|pid| pid > 0),
        "got {answer}"
    );
    assert_eq!(
        app.extensions_state.extension_processes.len(),
        1,
        "the editor holds the process of the extension"
    );
}

#[test]
fn a_process_that_is_over_is_taken_back() {
    let mut app = an_editor_with_a_manifest(
        "extension-process-reaped",
        r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "main": "./main.js",
                "permissions": [ "process.spawn" ] }"#,
    );
    the_ready_answer(
        &mut app,
        "one",
        "process/spawn",
        &serde_json::json!({ "command": "cmd", "args": [ "/c", "exit" ] }),
    )
    .expect("the process starts");
    // The process is over, but the editor does not know that yet: it is
    // asked, and the handle is taken back.
    for _ in 0..40 {
        app.reap_the_extension_processes();
        if app.extensions_state.extension_processes.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        app.extensions_state.extension_processes.is_empty(),
        "the editor does not keep the shell of a process that is gone"
    );
}

#[test]
fn the_network_of_an_extension_is_asked_on_a_thread_of_its_own() {
    let mut app = an_editor_with_a_manifest(
        "extension-network",
        r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "main": "./main.js",
                "permissions": [ "network.http" ] }"#,
    );
    // A server that says one thing and stops.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the port is free");
    let address = listener.local_addr().expect("the address");
    std::thread::spawn(move || {
        use std::io::{BufRead as _, BufReader, Write};
        let (mut stream, _) = listener.accept().expect("a caller");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .expect("the timeout");
        let mut reader = BufReader::new(&mut stream);
        loop {
            let mut line = String::new();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            if line == "\r\n" {
                break;
            }
        }
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello"
        )
        .expect("the answer is written");
    });

    let answer = app.the_answer_of_the_host(
        "one",
        7,
        "network/http",
        &serde_json::json!({
            "method": "GET",
            "url": format!("http://{address}/thing"),
        }),
    );
    assert!(
        matches!(answer, TheAnswer::Later),
        "the window does not wait for the network"
    );

    // The answer comes back on its own, and the editor writes it to the
    // host that asked for it.
    let mut answered = Vec::new();
    for _ in 0..200 {
        answered = app.answer_the_hosts_that_went_to_the_network();
        if !answered.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(answered.len(), 1, "the answer of the network came back");
    assert_eq!(answered[0].extension, "one");
    assert_eq!(answered[0].id, 7);
    let answer = answered[0].answer.as_ref().expect("the network answered");
    assert_eq!(answer["status"], 200);
    assert_eq!(answer["body"], "hello");
}

#[test]
fn the_theme_of_an_extension_is_in_the_registry_and_can_be_picked() {
    let directory = a_project_with_a_manifest(
        "extension-theme",
        r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "contributes": { "themes": [
                    { "id": "one.night", "label": "One Night", "path": "theme.json" }
                ] } }"#,
    );
    let extension = extensions::project_folder(&directory).join("one");
    fs::write(
        extension.join("theme.json"),
        r##"{ "name": "One Night", "colors": { "editor.background": "#101014" } }"##,
    )
    .expect("the theme is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    assert_eq!(app.extensions_state.extension_contrib.themes.len(), 1);
    let theme = app
        .extensions_state
        .theme_registry
        .by_id("one.night")
        .expect("the theme of the extension is in the registry");
    assert_eq!(theme.label, "One Night");

    // The person can pick it in the settings.
    let values = app.settings_values();
    let page = settings::catalog(&values, &app.extensions_state.theme_registry);
    let choice = page
        .iter()
        .find(|setting| setting.id == settings::COLOR_THEME)
        .expect("the theme is a setting");
    let settings::Control::Choice { options, .. } = &choice.control else {
        panic!("the theme is a choice");
    };
    assert!(
        options.iter().any(|option| option.value == "one.night"),
        "the theme of the extension is on offer: {options:?}"
    );
}

#[test]
fn the_language_of_an_extension_says_which_files_are_in_it() {
    let app = an_editor_with_a_manifest(
        "extension-language",
        r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "contributes": { "languages": [
                    { "id": "rust", "extensions": [ ".rsx" ] }
                ] } }"#,
    );
    let path = Path::new("C:/work/a.rsx");
    let rust = mobius_syntax::registry::language_of("rust").expect("rust is there");
    assert_eq!(
        app.the_language_of(path),
        Some(rust.clone()),
        "the extension says the file is Rust"
    );
    // A file the editor knows by itself is not changed.
    assert_eq!(app.the_language_of(Path::new("C:/work/a.rs")), Some(rust));
}

#[test]
fn the_language_of_an_extension_is_in_the_registry_and_its_files_are_recognized() {
    let app = an_editor_with_a_manifest(
        "extension-language-of-its-own",
        r#"{ "name": "one-mylang", "displayName": "One", "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "contributes": { "languages": [
                { "id": "mylang-one", "label": "My Lang", "extensions": [ ".myl" ] }
            ] } }"#,
    );
    let language = mobius_syntax::registry::language_of("mylang-one")
        .expect("the language of the extension is in the registry");
    assert_eq!(
        app.the_language_id_of(Path::new("C:/work/a.myl")),
        Some(language.clone()),
        "the file of that language is recognized by its extension"
    );
    assert_eq!(
        app.the_label_of_the_language(&language),
        "My Lang",
        "the name the person reads is the one the extension gave"
    );
}

#[test]
fn a_language_of_an_extension_with_the_name_of_a_language_of_the_editor_is_refused() {
    let app = an_editor_with_a_manifest(
        "extension-language-of-the-editor",
        r#"{ "name": "one-rust", "displayName": "One", "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "contributes": { "languages": [
                { "id": "rust", "extensions": [ ".rsx" ] }
            ] } }"#,
    );
    let language = mobius_syntax::registry::language_of("rust").expect("rust is there");
    let info = mobius_syntax::registry::info_of(&language).expect("the language is there");
    assert!(
        info.extension.is_none(),
        "the language is still the one of the editor"
    );
    assert!(
        app.extensions_state
            .extension_contrib
            .refusals
            .iter()
            .any(|refusal| refusal.contains("内置")),
        "got {:?}",
        app.extensions_state.extension_contrib.refusals
    );
}

#[test]
fn the_language_of_an_extension_is_gone_when_the_extension_is_switched_off() {
    let directory = a_project_with_a_manifest(
        "extension-language-switched-off",
        r#"{ "name": "one-mylang-off", "displayName": "One", "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "contributes": { "languages": [
                { "id": "mylang-off", "extensions": [ ".moff" ] }
            ] } }"#,
    );
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);
    assert!(
        mobius_syntax::registry::language_of("mylang-off").is_some(),
        "the language of the extension is in the registry"
    );

    app.toggle_extension("one-mylang-off");
    assert!(
        mobius_syntax::registry::language_of("mylang-off").is_none(),
        "the language is gone with the extension"
    );
}

#[test]
fn the_language_server_of_an_extension_is_found_and_is_given_its_own_variables() {
    let app = an_editor_with_a_manifest(
        "extension-language-server",
        r#"{ "name": "one-server", "displayName": "One", "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "contributes": { "languages": [
                { "id": "mylang-server", "extensions": [ ".msrv" ] }
            ], "languageServers": [ { "id": "one.server", "label": "One Server",
                "languages": [ "mylang-server" ], "program": "server.exe",
                "args": [ "--stdio" ], "env": { "ONE_TOKEN": "abc" } } ] } }"#,
    );
    let language = mobius_syntax::registry::language_of("mylang-server")
        .expect("the language of the extension is in the registry");
    let config = lsp::server_for(&app.extensions_state.extension_contrib, &language)
        .expect("the server of the extension is found");
    assert!(
        config.program.ends_with("server.exe"),
        "the program of the server is in the folder of the extension: {}",
        config.program
    );
    assert_eq!(config.args, vec!["--stdio".to_owned()]);
    assert_eq!(
        config.env,
        vec![("ONE_TOKEN".to_owned(), "abc".to_owned())],
        "the server is given the variables the extension declared"
    );
}

#[test]
fn a_grammar_that_cannot_be_loaded_does_not_stop_the_file_from_opening() {
    let directory = a_project_with_a_manifest(
        "extension-grammar-that-fails",
        r#"{ "name": "one-mylang-bad", "displayName": "One", "version": "1.0.0",
            "engines": { "codeweaver": ">=0.10.0" },
            "contributes": { "languages": [
                { "id": "mylang-bad", "extensions": [ ".mbad" ], "grammar": "mylang-bad.wasm" }
            ] } }"#,
    );
    let extension = extensions::project_folder(&directory).join("one");
    // The file of the grammar is there, but it is not a Wasm module.
    fs::write(
        extension.join("mylang-bad.wasm"),
        b"this is not a wasm module",
    )
    .expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);
    assert!(
        mobius_syntax::registry::language_of("mylang-bad").is_some(),
        "the language of the extension is in the registry"
    );

    // The file of that language opens.
    let file = directory.join("a.mbad");
    fs::write(&file, "one line\n").expect("the file is written");
    assert!(app.open_file(&file), "the file opens");
    assert_eq!(app.editor().text(), "one line\n");

    // The grammar is loaded in the background, and it does not come.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !app.pump_the_grammars() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        app.status
            .as_deref()
            .unwrap_or_default()
            .contains("没有语法"),
        "the reason is said out loud: {:?}",
        app.status
    );
    // The file is still open, and its text is still there: a language whose
    // grammar did not come is read as plain text, and that is all.
    assert_eq!(app.editor().text(), "one line\n");
}

#[test]
fn the_snippets_of_an_extension_are_in_the_list_of_the_completions() {
    let directory = a_project_with_a_manifest(
        "extension-snippets",
        r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "contributes": { "snippets": [
                    { "language": "rust", "path": "snippets.json" }
                ] } }"#,
    );
    let extension = extensions::project_folder(&directory).join("one");
    fs::write(
        extension.join("snippets.json"),
        r#"{ "打印": { "prefix": "dbg", "body": [ "dbg!($1);" ], "description": "打印" } }"#,
    )
    .expect("the snippets are written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    assert_eq!(app.extensions_state.extension_contrib.snippets.len(), 1);
    let items = app.extensions_state.extension_contrib.items_of("Rust");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, "dbg");
    assert_eq!(items[0].insert_text.as_deref(), Some("dbg!($1);"));
    assert_eq!(items[0].insert_text_format, Some(2), "it is a snippet");
}

#[test]
fn the_queries_of_an_extension_are_added_to_the_language() {
    let directory = a_project_with_a_manifest(
        "extension-grammar",
        r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "contributes": { "grammars": [
                    { "language": "rust", "path": "extra.scm" }
                ] } }"#,
    );
    let extension = extensions::project_folder(&directory).join("one");
    fs::write(extension.join("extra.scm"), "(identifier) @function")
        .expect("the queries are written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    let queries = app.extensions_state.extension_contrib.queries_of("Rust");
    assert_eq!(queries.len(), 1);
    assert!(queries[0].contains("@function"), "got {}", queries[0]);
}

#[test]
fn the_picture_of_an_extension_is_read_and_the_view_has_it() {
    let directory = a_project_with_a_manifest(
        "extension-icon",
        r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "main": "./main.js",
                "icon": "icon.png",
                "contributes": { "views": { "sidebar": [
                    { "id": "one.panel", "name": "我的面板" }
                ] } } }"#,
    );
    let extension = extensions::project_folder(&directory).join("one");
    let picture = image::RgbaImage::from_pixel(8, 8, image::Rgba([10, 20, 30, 255]));
    picture
        .save(extension.join("icon.png"))
        .expect("the picture is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    assert_eq!(app.extensions_state.extension_views.len(), 1);
    assert!(
        app.extensions_state.extension_views[0].picture.is_some(),
        "the view knows the picture of the extension"
    );
    // The picture is read, and it is a square of the size the bar wants.
    let path = app.extensions_state.extension_views[0]
        .picture
        .clone()
        .expect("the picture is there");
    let read = extension_icons::read_a_picture(&path, 64).expect("the picture is read");
    assert_eq!(read.width, 64);
    assert_eq!(read.height, 64);
}

#[test]
fn the_rows_of_a_view_are_thrown_away_when_the_host_is_started_again() {
    let mut app = an_editor_with_a_view("extension-view-restart", true);
    app.apply_the_change(
        "view/setItems",
        &serde_json::json!({
            "view": "one.panel",
            "items": [ { "title": "第一条" } ]
        }),
    )
    .expect("the rows are put in the view");

    // The rows came from the host that is going away: they are not true
    // any more once it is gone.
    app.restart_the_extension_host();

    app.layout_state.sidebar.section = the_section_of_the_view();
    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 600.0));
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0].title.contains("还没有内容"),
        "got {}",
        rows[0].title
    );
}

#[test]
fn the_extensions_section_says_that_an_extension_brings_a_view() {
    let mut app = an_editor_with_a_view("extension-view-listed", true);
    app.settings_state.translator = crate::i18n::Translator::new(crate::i18n::Locale::ZhCn);
    app.layout_state.sidebar.section = Section::Builtin(activity_bar::Activity::Extensions);

    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 600.0));
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "浏览扩展市场…");
    assert!(
        rows[1].detail.contains("1 个视图"),
        "the view of the extension is said: {}",
        rows[1].detail
    );
}

#[test]
fn clicking_the_view_of_an_extension_asks_the_host_to_load_it() {
    let Some(host) = the_fake_host() else {
        return;
    };
    let mut app = an_editor_with_a_view("extension-view-load", true);
    let log = scratch("extension-view-load.log");
    app.dev_state.dev_log = Some(Arc::new(devlog::DevLog::open(log.clone())));
    app.set_extension_host(extension_host::HostProgram {
        program: host.display().to_string(),
        args: Vec::new(),
    });
    app.start_extension_host();
    assert!(
        !app.extensions_state.extension_hosts.is_empty(),
        "the host is running"
    );

    // The view is the sixth one on the bar: the five of the editor, and
    // then the view of the extension.
    let layout = app.window_layout(Size::new(1280.0, 800.0));
    app.press_activity_bar(
        Point {
            x: layout.activity_bar.origin.x + 10.0,
            y: layout.activity_bar.origin.y + 7.0 * 48.0 + 10.0,
        },
        &layout,
    );
    assert_eq!(app.layout_state.sidebar.section, the_section_of_the_view());

    // The host was asked to load the extension of the view.
    let mut said = String::new();
    for _ in 0..100 {
        app.pump_extension_host();
        said = fs::read_to_string(&log).unwrap_or_default();
        if said.contains("加载好了") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        said.contains("扩展 one 加载好了"),
        "the host was asked to load the extension of the view: {said}"
    );
}

#[test]
fn the_button_of_an_extension_is_in_the_title_bar_of_its_view() {
    let mut app = an_editor_with_a_button("extension-button");
    app.layout_state.sidebar.section = the_section_of_the_view();

    let actions = app.the_actions_of_the_title_bar();
    assert_eq!(actions.len(), 1, "the extension brought one button");
    // The button says the title of the command: one place says it.
    assert_eq!(actions[0].title, "跑 One");
    assert_eq!(actions[0].command, "one.go");
}

#[test]
fn an_extension_does_not_put_its_button_on_a_section_of_the_editor() {
    let mut app = an_editor_with_a_button("extension-button-other");
    app.layout_state.sidebar.section = Section::Builtin(activity_bar::Activity::Files);

    assert!(
        app.the_actions_of_the_title_bar()
            .iter()
            .all(|action| action.command != "one.go"),
        "an extension does not put buttons on the sections of the editor"
    );
}

#[test]
fn a_menu_entry_that_is_not_the_extensions_own_is_refused() {
    let directory = scratch_dir("extension-button-not-ours");
    let extension = extensions::project_folder(&directory).join("one");
    fs::create_dir_all(&extension).expect("the folder is made");
    fs::write(
        extension.join("extension.json"),
        r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                 "engines": { "codeweaver": ">=0.10.0" }, "main": "./main.js",
                 "contributes": {
                    "commands": [ { "command": "one.go", "title": "跑 One" } ],
                    "views": { "sidebar": [
                        { "id": "one.panel", "name": "我的面板" }
                    ] },
                    "menus": { "view/title": [
                        { "command": "somebody.else", "when": "view == one.panel" }
                    ] }
                 } }"#,
    )
    .expect("the manifest is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    assert!(
        app.extensions_state.extension_menu_buttons.is_empty(),
        "the button is not there"
    );
    let status = app.status.clone().expect("the editor says something");
    assert!(status.contains("somebody.else"), "got {status}");
}

#[test]
fn an_extension_that_is_switched_off_takes_its_button_with_it() {
    let mut app = an_editor_with_a_button("extension-button-switch-off");
    app.layout_state.sidebar.section = the_section_of_the_view();
    assert_eq!(app.the_actions_of_the_title_bar().len(), 1);

    app.toggle_extension("one");
    assert!(
        app.the_actions_of_the_title_bar().is_empty(),
        "the button of an extension that is off is gone"
    );
}
