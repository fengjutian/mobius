use super::*;
use std::fs;

use crate::app_modal::{Keyboard, Modal};
use crate::panes::Shape;
use crate::testing::{scratch, scratch_dir, scratch_project, scratch_project_without_build};
use crate::when::ContextValue;
use codeweaver_lsp::protocol::CodeAction;
use codeweaver_text::TextOffset;
use codeweaver_ui::MonospaceMeasurer;

#[test]
fn opens_a_file_into_the_buffer() {
    let path = scratch("open.txt");
    fs::write(&path, "line one\nline two\n").unwrap();

    let app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    assert_eq!(app.editor().text(), "line one\nline two\n");
    assert_eq!(app.editor().caret().0, 0);
}

#[test]
fn saving_writes_the_buffer_back_to_the_file() {
    let path = scratch("save.txt");
    fs::write(&path, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    app.editor_mut().insert("edited ").unwrap();
    assert!(
        app.status_line().contains('●'),
        "the file must show as changed"
    );

    app.save_tab(active_tab(&app));

    assert_eq!(fs::read_to_string(&path).unwrap(), "edited original\n");
    assert!(
        !app.status_line().contains('●'),
        "a saved file must not show as changed"
    );
    assert!(app.status_line().contains("已保存"));
}

#[test]
fn saving_refuses_to_overwrite_a_file_that_changed_on_disk() {
    let path = scratch("changed.txt");
    fs::write(&path, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    app.editor_mut().insert("mine ").unwrap();

    // Something else writes the file after the editor opened it.
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&path, "somebody else wrote this\n").unwrap();

    app.save_tab(active_tab(&app));

    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "somebody else wrote this\n",
        "the outside change must survive"
    );
    assert!(app.status_line().contains("保存失败"));
}

/// The tab that is on screen.
fn active_tab(app: &NativeApplication) -> TabId {
    app.tabs_state.tabs.active().expect("a tab is open").id
}

#[test]
fn the_status_line_names_the_open_file() {
    let path = scratch("status.txt");
    fs::write(&path, "x\n").unwrap();
    let app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    assert!(app.status_line().contains(&path.display().to_string()));
}

#[test]
fn an_application_without_a_file_starts_on_an_empty_document() {
    let app = NativeApplication::new(None).expect("the application starts");
    assert_eq!(app.editor().text(), "");
    assert!(app.status_line().contains("untitled"));
}

#[test]
fn a_window_without_a_renderer_has_not_lost_its_device() {
    // The check that decides whether the renderer is made again asks the
    // renderer first: a window that has no renderer at all has no device
    // to lose.
    let app = NativeApplication::new(None).expect("the application starts");
    assert!(!app.renderer_of_the_front_window_is_lost());
}

#[test]
fn a_renderer_cannot_be_made_again_without_a_window() {
    // There is no window to draw on, so there is no renderer to make: the
    // editor says nothing and carries on.
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(!app.rebuild_the_renderer());
}

#[test]
fn an_editor_without_a_device_does_not_lose_one() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let folder = crate::testing::scratch_dir("device-loss-no-device");
    let trigger = folder.join("go");
    std::fs::write(&trigger, "go").expect("the file that sets the fault off is written");
    app.fault = fault::DeviceLoss::armed(trigger, folder.join("report.json"));

    // There is no window here, so there is no device to lose: the fault
    // waits for one instead of going off.
    app.fire_the_device_loss_fault();

    let text = app.panes[front_tab(&app.groups)].editor.text();
    assert!(!text.contains(fault::MARKER), "got {text}");
}

#[test]
fn the_fault_puts_the_work_that_was_not_saved_into_the_document() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let folder = crate::testing::scratch_dir("device-loss-fault");
    let trigger = folder.join("go");
    std::fs::write(&trigger, "go").expect("the file that sets the fault off is written");
    app.fault = fault::DeviceLoss::armed(trigger, folder.join("report.json"));

    // There is no window here, so there is no device to destroy: the
    // work that is not saved is put in all the same.
    app.put_the_unsaved_work_in();

    let pane = &app.panes[front_tab(&app.groups)];
    let text = pane.editor.text();
    assert!(text.contains(fault::MARKER), "got {text}");
    assert!(
        pane.is_dirty(),
        "the work of the person is not on the disk yet"
    );
}

#[test]
fn the_report_of_the_fault_says_that_the_device_did_not_come_back() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let folder = crate::testing::scratch_dir("device-loss-report");
    let trigger = folder.join("go");
    let report = folder.join("report.json");
    std::fs::write(&trigger, "go").expect("the file that sets the fault off is written");
    app.fault = fault::DeviceLoss::armed(trigger, report.clone());

    // There is no window here, so there is no device to destroy: the
    // fault is set off by hand.
    app.put_the_unsaved_work_in();
    let snapshot = app.the_snapshot_of_the_front_document();
    app.fault.fired(snapshot);
    // There is no window, so there is no device to make again. The report
    // says so instead of saying nothing at all.
    assert!(!app.rebuild_the_renderer());

    let written = std::fs::read_to_string(&report).expect("the report is written");
    let value: serde_json::Value = serde_json::from_str(&written).expect("the report is JSON");
    assert_eq!(value["lost"], true, "got {written}");
    assert_eq!(value["recovered"], false, "got {written}");
    assert_eq!(value["textKept"], true, "got {written}");
    assert_eq!(value["dirtyKept"], true, "got {written}");
    assert_eq!(value["passed"], false, "got {written}");
}

/// An application with a laid out body, for the checks that need one.
fn app_with_body(text: &str) -> NativeApplication {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let mut measurer = MonospaceMeasurer::new(10.0);
    let pane = app.pane_mut();
    pane.editor.load_text(text);
    pane
        .view
        .layout(pane.editor.buffer(), 1000.0, 200.0, &mut measurer);
    app
}

#[test]
fn an_extension_that_is_not_a_path_is_looked_for_in_the_markets() {
    let (mut app, _) = an_editor_with_its_own_settings("extension-no-market");
    // Without a market there is nowhere to look.
    assert!(!app.install_the_extension("publisher.name"));
    assert!(app.status.as_deref().is_some_and(|text| text.contains("没有配市场")));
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

/// An editor that knows a market with one extension in it.
fn an_editor_with_a_market(key: &str) -> NativeApplication {
    let directory = crate::testing::scratch_dir(key);
    let market = directory.join("market.json");
    std::fs::write(
        &market,
            r#"{ "extensions": [
                { "id": "codeweaver.rust-tools", "name": "rust-tools",
                  "version": "1.2.0", "displayName": "Rust Tools",
                  "description": "几个 Rust 项目的命令",
                  "downloadUrl": "https://example.org/rust-tools.zip" }
            ] }"#,
    )
    .expect("the market is written");
    let mut app = an_editor_with_settings_in(directory.join("settings.json"));
    let _ = app.settings_state.user_settings.set(
        EXTENSION_MARKETPLACES,
        serde_json::json!([market.display().to_string()]),
    );
    app
}

/// An editor that knows a market that has nothing in it.
fn an_editor_with_an_empty_market(key: &str) -> (NativeApplication, PathBuf) {
    let directory = crate::testing::scratch_dir(key);
    let market = directory.join("market.json");
    std::fs::write(&market, "{ \"extensions\": [] }").expect("the market is written");
    let mut app = an_editor_with_settings_in(directory.join("settings.json"));
    let _ = app.settings_state.user_settings.set(
        EXTENSION_MARKETPLACES,
        serde_json::json!([market.display().to_string()]),
    );
    (app, market)
}

/// Waits for the thread that reads the markets.
fn wait_for_the_market(app: &mut NativeApplication) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while app.extensions_state.loading_market.is_some() && Instant::now() < deadline {
        app.pump_extension_market();
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A server that answers one request and stops.
///
/// The package of an extension comes over the network in the real world,
/// and the check downloads it the same way: a server of its own, on the
/// machine of the check.
fn serve_once(body: Vec<u8>) -> (String, std::thread::JoinHandle<()>) {
    use std::io::{BufRead as _, BufReader, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("the server binds");
    let address = listener.local_addr().expect("the server has an address");
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("a request comes");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("the request is read in time");
        let mut reader = BufReader::new(&mut stream);
        loop {
            let mut line = String::new();
            assert_ne!(reader.read_line(&mut line).expect("a line comes"), 0);
            if line == "\r\n" {
                break;
            }
        }
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .expect("the answer is written");
        stream.write_all(&body).expect("the body is written");
    });
    (format!("http://{address}/package.zip"), handle)
}

#[test]
fn the_market_is_read_and_what_it_has_is_shown() {
    let mut app = an_editor_with_a_market("market-box");
    assert!(app.run_named_command("extension.market"));
    wait_for_the_market(&mut app);
    assert!(app.extensions_state.loading_market.is_none());

    let box_ = app.extensions_state.market_box.as_ref().expect("the box lists the market");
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

    let (mut app, folder) =
        an_editor_with_its_own_extension_folder("extension-market-install");
    let _ = app.settings_state.user_settings.set(
        EXTENSION_MARKETPLACES,
        serde_json::json!([market.display().to_string()]),
    );

    // The market is read, and what it has is shown.
    assert!(app.run_named_command("extension.market"));
    wait_for_the_market(&mut app);
    let box_ = app.extensions_state.market_box.as_ref().expect("the box lists the market");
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
    assert!(app.extensions_state.installing_extension.is_none(), "the install is done");
    assert_eq!(app.extensions_state.extensions.len(), 1, "the extension is installed");
    assert!(
        folder.join("my-tool").is_dir(),
        "the extension is in the folder of the user"
    );

    // The market it came from is written down.
    let store = app.extensions_state.extension_store_path.clone().expect("the switches have a place");
    let loaded = extensions::read_store(&store);
    assert_eq!(
        loaded.store.source_of("my-tool"),
        Some(market.display().to_string().as_str()),
        "the market of the extension is remembered"
    );
}

/// A package with an extension of that version in it.
fn a_package_of_a_version(_key: &str, version: &str) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, content) in [
        (
            "my-tool/extension.json",
            format!(
                r#"{{ "name": "my-tool", "displayName": "My Tool", "version": "{version}",
                     "engines": {{ "codeweaver": ">=0.10.0" }}, "main": "./main.js" }}"#
            ),
        ),
        ("my-tool/main.js", format!("// the {version} one\n")),
    ] {
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        writer
            .start_file(name, options)
            .expect("the entry starts");
        std::io::Write::write_all(&mut writer, content.as_bytes())
            .expect("the entry is written");
    }
    writer
        .finish()
        .expect("the package is finished")
        .into_inner()
        .to_vec()
}

#[test]
fn an_extension_of_the_market_is_brought_up_to_date() {
    // The extension that is installed is the old one.
    let (mut app, folder) =
        an_editor_with_its_own_extension_folder("extension-market-upgrade");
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
    assert_eq!(app.extensions_state.extensions.len(), 1, "the extension is installed");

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
    let box_ = app.extensions_state.market_box.as_ref().expect("the box lists the market");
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
    assert!(app.extensions_state.installing_extension.is_none(), "the upgrade is done");

    // The new version is the one that is installed now.
    assert_eq!(app.extensions_state.extensions.len(), 1, "the extension is still there");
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
fn writing_in_the_market_narrows_the_list_down() {        let mut app = an_editor_with_a_market("market-filter");
    assert!(app.run_named_command("extension.market"));
    wait_for_the_market(&mut app);

    let box_ = app.extensions_state.market_box.as_ref().expect("the box lists the market");
    assert_eq!(box_.items().len(), 1);
    assert_eq!(box_.visible().len(), 1);

    // Writing something that is not there leaves nothing to pick.
    app.handle_extension_box_key(&character("z"), None);
    let box_ = app.extensions_state.market_box.as_ref().expect("the box is still open");
    assert_eq!(box_.filter(), "z");
    assert_eq!(box_.visible().len(), 0);
    assert!(box_.selected_item().is_none(), "there is nothing to pick");

    // Taking it away brings the list back.
    app.handle_extension_box_key(&named(NamedKey::Backspace), None);
    let box_ = app.extensions_state.market_box.as_ref().expect("the box is still open");
    assert_eq!(box_.filter(), "");
    assert_eq!(box_.visible().len(), 1);
}

/// An editor that knows a market with two extensions in two categories.
fn an_editor_with_categories(key: &str) -> NativeApplication {
    let directory = crate::testing::scratch_dir(key);
    let market = directory.join("market.json");
    std::fs::write(
        &market,
            r#"{ "extensions": [
                { "id": "codeweaver.rust-tools", "name": "rust-tools",
                  "version": "1.2.0", "displayName": "Rust Tools",
                  "categories": ["programming"],
                  "downloadUrl": "https://example.org/rust-tools.zip" },
                { "id": "codeweaver.rust-format", "name": "rust-format",
                  "version": "0.9.0", "displayName": "Rust Format",
                  "categories": ["formatters"],
                  "downloadUrl": "https://example.org/rust-format.zip" }
            ] }"#,
    )
    .expect("the market is written");
    let mut app = an_editor_with_settings_in(directory.join("settings.json"));
    let _ = app.settings_state.user_settings.set(
        EXTENSION_MARKETPLACES,
        serde_json::json!([market.display().to_string()]),
    );
    app
}

#[test]
fn the_market_can_be_narrowed_down_to_a_category() {
    let mut app = an_editor_with_categories("market-category");
    assert!(app.run_named_command("extension.market"));
    wait_for_the_market(&mut app);

    // The categories of the market are there to be picked.
    let box_ = app.extensions_state.market_box.as_ref().expect("the box lists the market");
    assert_eq!(box_.categories(), vec!["programming", "formatters"]);
    assert_eq!(box_.visible().len(), 2);
    assert_eq!(box_.items()[0].categories, vec!["programming"]);

    // Tab picks the first category, and the list narrows down to it.
    app.handle_extension_box_key(&named(NamedKey::Tab), None);
    let box_ = app.extensions_state.market_box.as_ref().expect("the box is still open");
    assert_eq!(box_.category(), Some("programming"));
    assert_eq!(box_.visible().len(), 1);
    assert_eq!(box_.visible()[0].id, "codeweaver.rust-tools");

    // The next one, and then every category again.
    app.handle_extension_box_key(&named(NamedKey::Tab), None);
    let box_ = app.extensions_state.market_box.as_ref().expect("the box is still open");
    assert_eq!(box_.category(), Some("formatters"));
    app.handle_extension_box_key(&named(NamedKey::Tab), None);
    let box_ = app.extensions_state.market_box.as_ref().expect("the box is still open");
    assert_eq!(box_.category(), None, "every category comes back");
    assert_eq!(box_.visible().len(), 2);
}

#[test]
fn the_side_bar_of_the_search_leaves_room_for_the_boxes() {
    let mut app = app_with_search("search-boxes");
    let content = Rect::new(0.0, 28.0, 220.0, 600.0);
    assert!(app.sidebar_rows(content).is_empty());
    app.search_state.search.as_mut().unwrap().type_text("needle");
    let rows = app.sidebar_rows(content);
    assert!(!rows.is_empty(), "the side bar has something in it");
    // The box the text is looked for in stands at the top of the side bar,
    // and the places that were found are the rows under it.
    let room = app.search_state.search
        .as_ref()
        .map(search::sidebar_boxes_height)
        .unwrap_or(0.0);
    assert!(room > 0.0, "the search has a box");
    assert!(
        rows[0].rect.origin.y >= content.origin.y + room,
        "the first row is under the box"
    );
}

#[test]
fn the_side_bar_of_the_search_has_a_box_for_the_replacement() {
    let mut app = app_with_search("search-replace");
    // The panel replaces as well as finds.
    assert!(app.run_named_command("search.replaceInFiles"));
    let panel = app.search_state.search.as_ref().expect("the panel of the search is open");
    assert!(panel.is_replacing());
    let room = search::sidebar_boxes_height(panel);
    assert!(room > 40.0, "there are two boxes");

    let content = Rect::new(0.0, 28.0, 220.0, 600.0);
    app.press_the_side_bar(Point { x: 24.0, y: content.origin.y + room - 14.0 }, content, &[]);
    assert_eq!(app.search_state.search.as_ref().unwrap().focus(), search::SearchFocus::Replace);
    app.press_the_side_bar(Point { x: 24.0, y: content.origin.y + 14.0 }, content, &[]);
    app.search_state.search.as_mut().unwrap().type_text("needle");
    let rows = app.sidebar_rows(content);
    assert!(
        rows[0].rect.origin.y >= content.origin.y + room,
        "the first row is under both boxes"
    );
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
    assert!(app.extensions_state.market_box.is_none(), "there is no market to show");
}

#[test]
fn an_extension_of_the_market_that_is_already_there_is_not_installed_again() {
    let mut app = an_editor_with_a_market("market-installed");
    assert!(app.run_named_command("extension.market"));
    wait_for_the_market(&mut app);

    // The extension is installed by hand: the market says it is there.
    let box_ = app.extensions_state.market_box.as_mut().expect("the box lists the market");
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
fn the_wheel_turned_towards_the_user_scrolls_down() {
    let mut app = app_with_body("one\ntwo\nthree\nfour\n");
    // The wheel reports a negative delta when it is turned towards the
    // user.
    let lines = app.vertical_wheel_lines(MouseScrollDelta::LineDelta(0.0, -1.0), 1.0);
    app.scroll_body_by_wheel(lines);
    assert_eq!(app.view().view.first_line, 3);
    app.scroll_body_by_wheel(0.5);
    assert_eq!(app.view().view.first_line, 3);
    app.scroll_body_by_wheel(1.5);
    assert_eq!(app.view().view.first_line, 1);
}

#[test]
fn the_body_never_scrolls_past_the_end_of_the_document() {
    let mut app = app_with_body("one\ntwo\n");
    app.scroll_body_by_wheel(-100.0);
    // The document has three lines, the last one empty.
    assert_eq!(app.view().view.first_line, 2);
}

#[test]
fn the_caret_moves_a_visual_line_at_a_time() {
    let mut app = app_with_body("first\nsecond\n");
    app.editor_mut().select_range(TextOffset(3), TextOffset(3));
    app.move_caret_vertically(1.0, 1);
    // The caret keeps its column: three characters into the next line.
    assert_eq!(app.editor().caret().0, 9);
    app.move_caret_vertically(1.0, -1);
    assert_eq!(app.editor().caret().0, 3);
}

#[test]
fn the_caret_stays_on_screen_when_it_leaves_the_view() {
    let mut app = app_with_body(&"line\n".repeat(20));
    app.editor_mut().select_range(TextOffset(99), TextOffset(99));
    app.keep_caret_visible(1.0);
    assert!(
        app.view().view.first_line > 0,
        "the view must follow the caret"
    );
}

#[test]
fn a_system_key_does_not_pull_a_scrolled_view_back_to_the_caret() {
    let mut app = app_with_body(&"line\n".repeat(40));
    let previous_caret = app.editor().caret().0;
    let previous_version = app.editor().buffer().version();
    app.view_mut().view.first_line = 30;

    // Print Screen and other unhandled system keys do not edit the
    // buffer or move the caret, so their keyboard-event cleanup must
    // leave a manually scrolled viewport where it is.
    app.keep_changed_editor_input_visible(1.0, previous_caret, previous_version);

    assert_eq!(app.view().view.first_line, 30);
}

#[test]
fn adding_a_caret_below_gives_every_caret_a_neighbour() {
    let mut app = app_with_body("one\ntwo\nthree\n");
    let pane = app.pane_mut();
    pane.editor.select_range(TextOffset(1), TextOffset(1));
    assert!(pane.view.add_cursor_vertically(&mut pane.editor, 1));
    assert_eq!(pane.editor.cursor_count(), 2);
    // The new caret keeps the column: the second character of the line
    // below.
    assert_eq!(pane.editor.carets(), vec![TextOffset(1), TextOffset(5)]);
}

#[test]
fn adding_a_caret_at_the_edge_of_the_document_does_nothing() {
    let mut app = app_with_body("one\ntwo\n");
    // The last line of the document has no line below it.
    let pane = app.pane_mut();
    pane.editor.select_range(TextOffset(8), TextOffset(8));
    assert!(!pane.view.add_cursor_vertically(&mut pane.editor, 1));
    assert_eq!(pane.editor.cursor_count(), 1);
}

#[test]
fn typing_writes_at_every_caret() {
    let mut app = app_with_body("one\ntwo\n");
    let pane = app.pane_mut();
    pane.editor.select_range(TextOffset(1), TextOffset(1));
    pane.view.add_cursor_vertically(&mut pane.editor, 1);
    pane.editor.insert("X").unwrap();
    assert_eq!(pane.editor.text(), "oXne\ntXwo\n");
}

#[test]
fn holding_shift_extends_the_selection_to_the_line_below() {
    let mut app = app_with_body("one\ntwo\n");
    let pane = app.pane_mut();
    pane.editor.select_range(TextOffset(1), TextOffset(1));
    assert!(pane.view.extend_vertical(&mut pane.editor, 1));
    assert_eq!(
        pane.editor.selection().range(pane.editor.buffer()),
        TextOffset(1)..TextOffset(5)
    );
}

/// An application with the find bar open.
fn app_with_find(text: &str) -> NativeApplication {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.editor_mut().load_text(text);
    app.modifiers = ModifiersState::CONTROL;
    // Ctrl+F is the key of a command: the command route opens the bar.
    app.run_the_command_of_the_key(&character("f"));
    app.modifiers = ModifiersState::default();
    app
}

/// A key that carries a character.
fn character(text: &str) -> Key<&'_ str> {
    Key::Character(text)
}

/// A key that the window could not name, with the code of the key.
fn unnamed(code: u16) -> Key<&'static str> {
    Key::Unidentified(NativeKey::Windows(code))
}

#[test]
fn a_key_that_carries_a_character_is_read_from_it() {
    assert_eq!(key_letter(&character("a")), Some('a'));
    assert_eq!(key_letter(&character("1")), Some('1'));
    assert_eq!(key_letter(&named(NamedKey::Enter)), None);
}

#[test]
fn a_key_the_window_could_not_name_is_read_from_its_code() {
    // A machine with a Chinese input method does not name the keys that
    // are pressed with Ctrl and Alt. The shortcuts have to work there too.
    assert_eq!(key_letter(&unnamed(0x41)), Some('A'));
    assert_eq!(key_letter(&unnamed(0x31)), Some('1'));
    assert_eq!(key_letter(&unnamed(0x0d)), None);
}

#[test]
fn the_keys_of_the_layout_are_the_characters_they_stand_for() {
    // The code of the backslash is 0xDC, and the character of 0xDC is not
    // a backslash: without the table a shortcut with such a key in it can
    // never be pressed.
    assert_eq!(key_letter(&unnamed(0xDC)), Some('\\'));
    assert_eq!(key_letter(&unnamed(0xBC)), Some(','));
    assert_eq!(key_letter(&unnamed(0xBA)), Some(';'));
    assert_eq!(key_letter(&unnamed(0xBF)), Some('/'));
}

/// A key that has a name, like Enter or Escape.
fn named(key: NamedKey) -> Key<&'static str> {
    Key::Named(key)
}

#[test]
fn the_menu_of_the_bar_opens_and_holds_the_commands_of_the_editor() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_app_menu(0);
    let menu = app.tabs_state.app_menu.as_ref().expect("the menu of the file is open");
    assert_eq!(menu.index(), 0);
    assert!(
        menu.items().iter().any(|item| item.command == Some("workbench.save")),
        "saving is in the file menu"
    );
    assert!(app.search_state.palette.is_none(), "the menu is not the panel of the commands");
}

#[test]
fn clicking_a_thing_of_the_menu_runs_the_command_of_that_thing() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let viewport = Rect::new(0.0, 0.0, 1280.0, 800.0);

    // The thing that runs the command palette is looked up in the menu:
    // the menu grows a thing above it now and then, and the palette is
    // not always the first thing of the view menu.
    app.open_app_menu(3);
    let menu = app.tabs_state.app_menu
        .as_ref()
        .expect("the menu of the view is open")
        .clone();
    let palette = menu
        .items()
        .iter()
        .position(|item| item.command == Some("workbench.commandPalette"))
        .expect("the palette is in the view menu");
    let point = the_place_of_the_thing(&menu, &layout, viewport, palette)
        .expect("the thing that runs the palette is under a point");

    app.press_app_menu(point, &layout, viewport);

    assert!(app.tabs_state.app_menu.is_none(), "the menu is closed");
    assert!(app.search_state.palette.is_some(), "the command palette is open");
}

/// The place of one thing of an open menu.
///
/// The place is found by hitting the menu with a point: the menu knows
/// where its things are, and a test does not have to know it.
fn the_place_of_the_thing(
    menu: &menu_bar::MenuState,
    layout: &WindowLayout,
    viewport: Rect,
    index: usize,
) -> Option<Point> {
    let rect = menu_bar::menu_rect(layout.menu_bar, menu, viewport, &mut MonospaceMeasurer::new(8.0));
    let mut y = rect.origin.y;
    while y < rect.max_y() {
        let point = Point {
            x: rect.origin.x + 20.0,
            y,
        };
        let hit = menu_bar::hit(
            layout.menu_bar,
            menu,
            point,
            viewport,
            &mut MonospaceMeasurer::new(8.0),
        );
        if hit == menu_bar::Hit::Entry(index) {
            return Some(point);
        }
        y += 1.0;
    }
    None
}

#[test]
fn a_click_that_is_not_on_the_menu_closes_it() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let viewport = Rect::new(0.0, 0.0, 1280.0, 800.0);

    app.open_app_menu(0);
    let point = Point { x: 640.0, y: 400.0 };
    app.press_app_menu(point, &layout, viewport);

    assert!(app.tabs_state.app_menu.is_none(), "the menu is closed");
}

#[test]
fn clicking_the_title_of_the_menu_that_is_open_closes_it() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_app_menu(0);
    assert!(app.tabs_state.app_menu.is_some());
    app.open_app_menu(0);
    assert!(app.tabs_state.app_menu.is_none(), "the menu is closed");
}

#[test]
fn the_escape_key_closes_the_menu_of_the_bar() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_app_menu(0);
    assert!(app.handle_app_menu_key(&named(NamedKey::Escape)));
    assert!(app.tabs_state.app_menu.is_none(), "the menu is closed");
}

#[test]
fn the_keys_walk_through_the_menu_of_the_bar() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_app_menu(1);
    let first = app.tabs_state.app_menu.as_ref().expect("the menu is open").selected();
    assert!(app.handle_app_menu_key(&named(NamedKey::ArrowDown)));
    let second = app.tabs_state.app_menu.as_ref().expect("the menu is open").selected();
    assert_ne!(first, second, "the pick moved");
    assert!(app.handle_app_menu_key(&named(NamedKey::ArrowUp)));
    assert_eq!(
        app.tabs_state.app_menu.as_ref().expect("the menu is open").selected(),
        first,
        "the pick came back"
    );
}

/// An application with a folder whose files the picker can list.
fn app_with_a_folder(name: &str) -> NativeApplication {
    let root = scratch_dir(name);
    fs::write(root.join("alpha.txt"), "alpha\n").unwrap();
    fs::write(root.join("beta.txt"), "beta\n").unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.open_project_folder(&root));
    app
}

#[test]
fn the_picker_lists_the_files_of_the_project() {
    let mut app = app_with_a_folder("quick-open-app-list");
    app.open_quick_open();
    let panel = app.search_state.quick_open.as_ref().expect("the picker is open");
    let names: Vec<_> = panel
        .shown()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["alpha.txt", "beta.txt"]);
}

#[test]
fn the_colon_in_the_picker_moves_the_caret_to_that_line() {
    let mut app = app_with_a_folder("quick-open-app-line");
    let root = scratch_dir("quick-open-app-line");
    fs::write(root.join("alpha.txt"), "one\ntwo\nthree\n").expect("the file is written");
    assert!(app.open_file(&root.join("alpha.txt")));
    app.open_quick_open();

    // The `:` asks for a line of the file that is open.
    app.handle_quick_open_key(&character(":"), Some(":"));
    app.handle_quick_open_key(&character("3"), Some("3"));
    app.handle_quick_open_key(&named(NamedKey::Enter), None);

    let pane = &app.panes[front_tab(&app.groups)];
    assert_eq!(
        pane.editor.caret().0,
        8,
        "the caret is at the start of the third line"
    );
}

#[test]
fn the_greater_than_sign_in_the_picker_lists_the_commands() {
    let mut app = app_with_a_folder("quick-open-app-commands");
    app.open_quick_open();

    app.handle_quick_open_key(&character(">"), Some(">"));

    let panel = app.search_state.quick_open.as_ref().expect("the picker is open");
    assert_eq!(panel.mode(), quick_open::Mode::Commands);
    assert!(
        !panel.is_empty(),
        "the commands of the editor are listed in the picker"
    );
}

#[test]
fn clicking_a_row_of_the_picker_opens_that_file() {        let mut app = app_with_a_folder("quick-open-app-click");
    app.open_quick_open();
    let size = Size::new(1280.0, 800.0);
    let viewport = Rect::new(0.0, 0.0, size.width, size.height);
    let layout = app.window_layout(size);
    let body = layout
        .columns
        .get(app.groups.active())
        .map(|column| column.body)
        .expect("the column has a body");
    let panel = app.search_state.quick_open.as_ref().expect("the picker is open");
    let rect = quick_open::panel_bounds(viewport, body, panel);
    // The first row, under the text that is written in.
    let point = Point { x: rect.origin.x + 20.0, y: rect.origin.y + 52.0 };

    app.press_quick_open(point, size);

    assert!(app.search_state.quick_open.is_none(), "the picker is closed");
    assert_eq!(app.editor().text(), "alpha\n", "the file of the first row is open");
}

#[test]
fn a_click_away_from_the_picker_closes_it_without_touching_the_document() {
    let mut app = app_with_a_folder("quick-open-app-outside");
    app.open_quick_open();
    let size = Size::new(1280.0, 800.0);

    app.press_quick_open(Point { x: 4.0, y: 4.0 }, size);

    assert!(app.search_state.quick_open.is_none(), "the picker is closed");
    assert_eq!(app.editor().text(), "", "the click did not go into the text");
}

#[test]
fn clicking_an_activity_picks_the_section_of_the_side_bar() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());

    // The second activity is the search.
    let point = Point {
        x: 24.0,
        y: layout.activity_bar.origin.y + 60.0,
    };
    app.press_activity_bar(point, &layout);
    assert_eq!(app.layout_state.sidebar.section, Section::Builtin(Activity::Search));
    assert!(app.layout_state.sidebar.is_open(), "the side bar is shown");
}

#[test]
fn picking_the_same_activity_again_hides_the_side_bar() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());

    // The search is not the section that is on screen: picking it shows
    // it.
    let point = Point {
        x: 24.0,
        y: layout.activity_bar.origin.y + 60.0,
    };
    app.press_activity_bar(point, &layout);
    assert!(app.layout_state.sidebar.is_open());
    // Picking it again hides the side bar.
    app.press_activity_bar(point, &layout);
    assert!(!app.layout_state.sidebar.is_open(), "the side bar is hidden");
}

#[test]
fn the_layout_that_is_written_out_has_the_numbers_the_checks_need() {
    let app = NativeApplication::new(None).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let numbers = app.the_numbers_of_the_layout(&layout);

    // The places of the parts of the window.
    assert_eq!(numbers["textTop"], 88.0);
    assert_eq!(
        numbers["textLeft"],
        layout::ACTIVITY_BAR_WIDTH
            + layout::SIDEBAR_WIDTH
            + 4.0
            + layout::GUTTER_WIDTH
            + layout::BODY_INSET
    );
    assert_eq!(
        numbers["columns"][0]["gutter"]["x"],
        layout::ACTIVITY_BAR_WIDTH + layout::SIDEBAR_WIDTH + 4.0
    );
    // The sizes of the things in it: a check that clicks on the second
    // activity has to know how high one activity is.
    assert_eq!(numbers["activityItemHeight"], 48.0);
    assert_eq!(numbers["breadcrumbsPadding"], 12.0);
    assert_eq!(numbers["sidebarTitleHeight"], 28.0);
    assert_eq!(numbers["lineHeight"], 20.0);
}

#[test]
fn the_tab_key_walks_through_the_places_of_a_snippet() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.editor_mut().insert("abcdefgh").unwrap();
    // The places of a snippet, and the place where the caret ends up when
    // there is nothing left to fill in.
    app.language_state.snippet = Some(
        completion::SnippetSession::new(vec![
            completion::SnippetPlaceholder {
                index: 1,
                start: 0,
                end: 3,
            },
            completion::SnippetPlaceholder {
                index: 2,
                start: 5,
                end: 8,
            },
            completion::SnippetPlaceholder {
                index: 0,
                start: 8,
                end: 8,
            },
        ])
        .expect("a snippet with places in it has a session"),
    );

    // The tab key goes to the next place, and the place is picked.
    assert!(app.handle_snippet_key(&named(NamedKey::Tab)));
    assert_eq!(app.editor().selection_ranges(), [TextOffset(5)..TextOffset(8)]);
    // The shift+tab key goes back to the one before it.
    app.modifiers = ModifiersState::SHIFT;
    assert!(app.handle_snippet_key(&named(NamedKey::Tab)));
    assert_eq!(app.editor().selection_ranges(), [TextOffset(0)..TextOffset(3)]);
}

#[test]
fn the_tab_key_at_the_end_of_a_snippet_finishes_it() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.editor_mut().insert("abcdefgh").unwrap();
    app.language_state.snippet = Some(
        completion::SnippetSession::new(vec![
            completion::SnippetPlaceholder {
                index: 1,
                start: 0,
                end: 3,
            },
            completion::SnippetPlaceholder {
                index: 0,
                start: 8,
                end: 8,
            },
        ])
        .expect("a snippet with places in it has a session"),
    );

    // The tab key goes to the place where the caret ends up, and the
    // snippet is done.
    assert!(app.handle_snippet_key(&named(NamedKey::Tab)));
    assert_eq!(app.editor().selection_ranges(), [TextOffset(8)..TextOffset(8)]);
    assert!(app.language_state.snippet.is_none(), "the snippet is finished");
    // The tab key does not belong to the snippet any more.
    assert!(!app.handle_snippet_key(&named(NamedKey::Tab)));
}

#[test]
fn the_tab_key_does_nothing_when_there_is_no_snippet() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(!app.handle_snippet_key(&named(NamedKey::Tab)));
}

#[test]
fn leaving_search_from_the_activity_bar_releases_the_keyboard() {
    let mut app = app_with_search("search-activity-bar");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let files = Point {
        x: 24.0,
        y: layout.activity_bar.origin.y + 20.0,
    };

    app.press_activity_bar(files, &layout);

    assert_eq!(app.layout_state.sidebar.selected(), Some(&Section::Builtin(Activity::Files)));
    assert!(app.search_state.search.is_none());
    assert!(!app.handle_search_key(&character("x"), Some("x")));
}

#[test]
fn the_keyboard_walks_through_the_activities() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    // Ctrl+Shift+E gives the keyboard to the activity bar.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("e")));
    assert!(app.layout_state.activity_focus, "the activity bar has the keyboard");

    app.modifiers = ModifiersState::default();
    assert!(app.handle_activity_key(&named(NamedKey::ArrowDown)));
    assert_eq!(app.layout_state.sidebar.section, Section::Builtin(Activity::Search));
    assert!(app.handle_activity_key(&named(NamedKey::ArrowUp)));
    assert_eq!(app.layout_state.sidebar.section, Section::Builtin(Activity::Files));

    // The keyboard goes back to the document.
    assert!(app.handle_activity_key(&named(NamedKey::Escape)));
    assert!(!app.layout_state.activity_focus);
}

#[test]
fn what_is_typed_does_not_go_into_the_document_while_the_activity_bar_has_the_keyboard() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("e")));
    app.modifiers = ModifiersState::default();

    // The activity bar eats the key: the document does not see it.
    assert!(app.handle_activity_key(&character("x")));
    assert_eq!(app.panes[front_tab(&app.groups)].editor.text(), "");
}

#[test]
fn the_side_bar_can_be_hidden_and_shown_again() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("b")));
    assert!(!app.layout_state.sidebar.is_open(), "the side bar is hidden");
    assert!(app.run_the_command_of_the_key(&character("b")));
    assert!(app.layout_state.sidebar.is_open(), "the side bar is shown");
}

#[test]
fn the_status_bar_says_where_the_caret_is() {
    let directory = scratch_dir("status-bar");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    let status = app.status_bar_text();
    assert!(status.right.contains("行 1，列 1"), "got {}", status.right);
    assert!(
        status.right.contains("Rust"),
        "the language is on the bar: got {}",
        status.right
    );
    // The state of the buffer is what the developer panel is for: a
    // status bar that says "Buffer v0 · IME READY" is a debug screen.
    assert!(!status.middle.contains("Buffer v"), "got {}", status.middle);
    // The name of the file is on the window, not in the status bar: the
    // path is long and pushed everything else out.
    assert!(
        app.window_title().contains("main.rs"),
        "got {}",
        app.window_title()
    );

    // The caret moves down: the status bar says so.
    app.panes[0].editor.set_carets(&[TextOffset(4)]);
    let status = app.status_bar_text();
    assert!(status.right.contains("行 2，列 1"), "got {}", status.right);
}

#[test]
fn the_path_of_the_file_that_is_open_is_said_above_the_text() {
    let project = scratch_project("breadcrumbs");
    let folder = project.join("src");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("main.rs");
    fs::write(&file, "one\ntwo\n").unwrap();
    let app = NativeApplication::new(Some(file)).expect("the application starts");

    let labels: Vec<&str> = app.panes[0].crumbs.iter().map(|crumb| crumb.label.as_str()).collect();
    assert_eq!(labels.last(), Some(&"main.rs"), "got {labels:?}");
    assert!(labels.contains(&"src"), "got {labels:?}");
    assert!(
        labels.contains(&"breadcrumbs"),
        "the project is in the path, got {labels:?}"
    );
}

#[test]
fn clicking_a_folder_of_the_path_makes_the_file_tree_look_at_it() {
    let project = scratch_project("breadcrumbs-click");
    let folder = project.join("src");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("main.rs");
    fs::write(&file, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());

    let mut measurer = MonospaceMeasurer::new(8.0);
    let strip = breadcrumbs::strip(layout.column(0).expect("there is a column").breadcrumbs, &app.panes[0].crumbs, &mut measurer);
    let index = strip
        .crumbs
        .iter()
        .position(|crumb| crumb.label == "src")
        .expect("the folder is in the path");
    let place = strip.crumbs[index].rect;
    app.go_to_the_place_of_the_path(
        &strip,
        Point {
            x: place.origin.x + 1.0,
            y: place.origin.y + 4.0,
        },
    );

    let root = app.explorer_state.tree
        .as_ref()
        .expect("the tree of files is there")
        .roots()
        .first()
        .expect("the tree looks at one folder")
        .to_path_buf();
    assert_eq!(root, folder, "the tree looks at the folder of the path");
    assert!(app.layout_state.sidebar.is_open(), "the side bar shows the files");
}

#[test]
fn clicking_a_folder_of_the_path_keeps_the_folders_above_it() {
    let project = scratch_project("breadcrumbs-keep-levels");
    let folder = project.join("src");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("main.rs");
    fs::write(&file, "one\ntwo\n").unwrap();
    fs::write(project.join("README.md"), "#\n").unwrap();
    let mut app = NativeApplication::new(Some(project.join("README.md")))
        .expect("the application starts");
    // The file of the deeper folder is opened from the tree: the tree
    // keeps the folder of the first file as its root.
    assert!(app.open_file(&file));
    assert_eq!(app.explorer_state.tree.as_ref().unwrap().roots()[0], project);

    let front = front_tab(&app.groups);
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let mut measurer = MonospaceMeasurer::new(8.0);
    let strip = breadcrumbs::strip(
        layout.column(0).expect("there is a column").breadcrumbs,
        &app.panes[front].crumbs,
        &mut measurer,
    );
    let index = strip
        .crumbs
        .iter()
        .position(|crumb| crumb.label == "src")
        .expect("the folder is in the path");
    let place = strip.crumbs[index].rect;
    app.go_to_the_place_of_the_path(
        &strip,
        Point {
            x: place.origin.x + 1.0,
            y: place.origin.y + 4.0,
        },
    );

    assert_eq!(
        app.explorer_state.tree.as_ref().unwrap().roots()[0],
        project,
        "the tree keeps its root; it does not move onto the folder of the path"
    );
    let panel = app.window_layout(Size::new(1280.0, 800.0)).sidebar_content();
    let rows = app.sidebar_rows(panel);
    assert!(
        rows.iter().any(|row| row.action == SideBarAction::ToggleDirectory(folder.clone())),
        "the folder of the path is a row of the tree, with the folder above it still there"
    );
}

#[test]
fn clicking_the_file_of_the_path_says_that_it_is_open() {
    let project = scratch_project("breadcrumbs-file");
    let file = project.join("main.rs");
    fs::write(&file, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());

    let mut measurer = MonospaceMeasurer::new(8.0);
    let strip = breadcrumbs::strip(layout.column(0).expect("there is a column").breadcrumbs, &app.panes[0].crumbs, &mut measurer);
    let last = strip.crumbs.last().expect("the file is in the path");
    let place = last.rect;
    app.go_to_the_place_of_the_path(
        &strip,
        Point {
            x: place.origin.x + 1.0,
            y: place.origin.y + 4.0,
        },
    );

    assert!(
        app.status
            .as_deref()
            .is_some_and(|status| status.contains("已经在这个文件里")),
        "got {:?}",
        app.status
    );
}

#[test]
fn the_path_of_the_file_in_front_is_the_one_that_is_shown() {        let project = scratch_project("breadcrumbs-tabs");
    let first = project.join("first.rs");
    let second = project.join("second.rs");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();
    let mut app = NativeApplication::new(Some(first)).expect("the application starts");
    app.open_file(&second);

    // The path belongs to the file, so the file that is in front has its
    // own path above the text.
    let front = front_tab(&app.groups);
    let labels: Vec<&str> = app.panes[front]
        .crumbs
        .iter()
        .map(|crumb| crumb.label.as_str())
        .collect();
    assert_eq!(labels.last(), Some(&"second.rs"), "got {labels:?}");
}

#[test]
fn clicking_the_map_jumps_to_that_part_of_the_file() {
    let directory = scratch_dir("minimap");
    let file = directory.join("main.rs");
    let text = (0..200)
        .map(|index| format!("line {index}\n"))
        .collect::<String>();
    fs::write(&file, text).unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let column = layout.column(0).expect("there is a column");

    let minimap = column.minimap.expect("a wide column has a map");
    let pane = &mut app.panes[0];
    let geometry = pane
        .view
        .minimap(pane.editor.buffer())
        .geometry(minimap);
    let point = Point {
        x: minimap.origin.x + 10.0,
        y: minimap.origin.y + geometry.height / 2.0,
    };
    app.press_minimap(point, 0, &layout);
    let first = app.panes[0].view.view.first_line;
    assert!(
        first > 50 && first < 150,
        "the view is in the middle of the file, got {first}"
    );

    let grab = Point {
        x: point.x,
        y: minimap.origin.y + (first + 1) as f32 * geometry.line_height,
    };
    app.press_minimap(grab, 0, &layout);
    assert_eq!(app.panes[0].view.view.first_line, first);
    app.drag_minimap(grab.y + 20.0 * geometry.line_height, &layout);
    assert_eq!(app.panes[0].view.view.first_line, first + 20);
    app.drag_minimap(minimap.origin.y - 100.0, &layout);
    assert_eq!(app.panes[0].view.view.first_line, 0);
}

#[test]
fn the_map_is_built_again_when_the_text_changed() {
    let directory = scratch_dir("minimap-version");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    let pane = &mut app.panes[0];
    assert_eq!(pane.view.minimap(pane.editor.buffer()).len(), 3);
    // The text changed: the map is built again, and it knows the new
    // line.
    pane.editor.insert("\nfour").expect("the text goes in");
    assert_eq!(pane.view.minimap(pane.editor.buffer()).len(), 4);
}

#[test]
fn an_empty_document_gives_the_gutter_space_back_to_the_body() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let size = Size::new(1280.0, 800.0);
    let empty = *app.window_layout(size).column(0).unwrap();
    assert_eq!(empty.gutter.size.width, 0.0);
    assert_eq!(empty.body.origin.x, empty.gutter.origin.x + layout::BODY_INSET);

    app.editor_mut().load_text("text");
    let populated = *app.window_layout(size).column(0).unwrap();
    assert_eq!(populated.gutter.size.width, layout::GUTTER_WIDTH);
    assert_eq!(populated.body.max_x(), empty.body.max_x());

    app.editor_mut().load_text("");
    assert_eq!(*app.window_layout(size).column(0).unwrap(), empty);
}

#[test]
fn the_line_numbers_are_the_numbers_of_the_lines_of_the_document() {
    let directory = scratch_dir("gutter");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let app = NativeApplication::new(Some(file)).expect("the application starts");

    let window = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let buffer = app.panes[0].editor.buffer();
    let mut measurer = MonospaceMeasurer::new(8.0);
    let text = codeweaver_ui::TextLayout::build(
        buffer,
        0,
        10,
        400.0,
        16.0,
        app.settings_state.zoom.line_height(),
        &[],
        &mut measurer,
    );
    let numbers = gutter::lines(buffer, &text.lines, window.column(0).expect("there is a column").gutter, 0, app.settings_state.zoom.line_height(), &[]);
    assert_eq!(
        numbers.iter().map(|line| line.number).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
}

#[test]
fn the_command_makes_the_text_bigger_and_the_size_is_remembered() {
    let directory = scratch_dir("zoom-command");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The size is remembered in the file of the check, not in the file of
    // the person who runs the checks.
    app.settings_state.settings_path = Some(directory.join("settings.json"));

    assert_eq!(app.settings_state.zoom.percent, 100.0);
    assert!(app.run_named_command("view.zoomIn"));
    assert_eq!(app.settings_state.zoom.percent, 110.0);
    let size = app.panes[0].view.zoom().font_size();
    assert!((size - 15.4).abs() < 0.01, "the text is bigger, got {size}");
    let written = fs::read_to_string(directory.join("settings.json"))
        .expect("the size is remembered in the file");
    assert!(
        written.contains("editor.fontSize"),
        "the size is written the way VS Code writes it, got {written}"
    );
    assert!(written.contains("15.4"), "got {written}");

    assert!(app.run_named_command("view.zoomOut"));
    assert_eq!(app.settings_state.zoom.percent, 100.0);
    assert!(app.run_named_command("view.zoomReset"));
    assert_eq!(app.settings_state.zoom.percent, 100.0);
}

#[test]
fn the_size_of_the_text_is_changed_in_the_page_and_the_limits_are_left_alone() {
    let directory = scratch_dir("zoom-page");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.settings_state.settings_path = Some(directory.join("settings.json"));

    app.open_settings();
    // The size of the text is found by its name.
    let page = app.settings_state.settings_page.as_mut().expect("the page is open");
    page.type_text("字号");
    assert_eq!(page.visible().len(), 1, "only the size is left");
    app.handle_page_key(&named(NamedKey::ArrowRight), None);
    assert!(
        (app.settings_state.zoom.font_size() - 15.0).abs() < 0.01,
        "the text is bigger, got {}",
        app.settings_state.zoom.font_size()
    );
    let size = app.panes[0].view.zoom().font_size();
    assert!((size - 15.0).abs() < 0.01, "the text is drawn bigger, got {size}");
}

#[test]
fn the_settings_page_finds_a_setting_by_its_name() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_settings();
    // The name of the setting is written in the search box of the page,
    // and the list narrows down to that one setting. The window checks
    // count on this: they do not count the rows of the list.
    app.handle_page_key(
        &Key::Character("e"),
        Some("editor.maxTokenizationFileSize"),
    );
    let page = app.settings_state.settings_page.as_ref().expect("the page is open");
    assert_eq!(page.visible().len(), 1, "only that setting is left");
    assert_eq!(
        page.selected_setting().map(|setting| setting.id.as_str()),
        Some("editor.maxTokenizationFileSize"),
        "the setting that is left is the one that is picked"
    );
}

#[test]
fn the_model_of_the_line_completion_is_asked_when_the_settings_say_where_it_is() {
    let directory = scratch_dir("ai-endpoint-setting");
    let file = directory.join("main.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The settings of the test are not the settings of the person who
    // runs the tests.
    app.settings_state.settings_path = Some(directory.join("settings.json"));
    assert!(!app.inline.is_ready(), "there is no model to ask");

    app.open_settings();
    // The endpoint is found by the name of the setting.
    let page = app.settings_state.settings_page.as_mut().expect("the page is open");
    page.type_text("行内补全的端点");
    assert_eq!(page.visible().len(), 1, "only the endpoint is left");
    // Enter starts to write in the box of the setting.
    app.handle_page_key(&named(NamedKey::Enter), None);
    app.handle_page_key(&Key::Character("h"), Some("http://127.0.0.1:11434"));
    // Enter keeps what is written.
    app.handle_page_key(&named(NamedKey::Enter), None);

    assert!(
        app.inline.is_ready(),
        "the model that the settings name is asked"
    );
    let written = fs::read_to_string(directory.join("settings.json"))
        .expect("the endpoint is written down");
    assert!(
        written.contains("ai.completionUrl"),
        "the endpoint is in the file of the settings, got {written}"
    );
    assert!(written.contains("127.0.0.1:11434"), "got {written}");
}

#[test]
fn the_model_of_the_line_completion_is_named_in_the_status_line_when_it_changes() {
    let directory = scratch_dir("ai-endpoint-status");
    let file = directory.join("main.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.settings_state.settings_path = Some(directory.join("settings.json"));

    app.put_the_setting(
        ai_endpoints::COMPLETION_URL,
        &SettingValue::Text("http://127.0.0.1:11434".to_owned()),
    );
    let status = app.status.clone().expect("the status says what happened");
    assert!(
        status.contains("本机"),
        "the person is told where the data of the model ends up, got {status}"
    );
}

#[test]
fn a_file_that_is_opened_later_is_drawn_at_the_size_of_the_window() {
    let directory = scratch_dir("zoom-later");
    let first = directory.join("first.rs");
    let second = directory.join("second.rs");
    fs::write(&first, "one\ntwo").unwrap();
    fs::write(&second, "three\nfour").unwrap();
    let mut app = NativeApplication::new(Some(first)).expect("the application starts");
    app.settings_state.settings_path = Some(directory.join("settings.json"));
    app.run_named_command("view.zoomIn");

    assert!(app.open_file(&second));
    let last = app.panes.len() - 1;
    assert_eq!(
        app.panes[last].view.zoom().percent,
        110.0,
        "the file that is opened later is drawn at the size of the window"
    );
}

#[test]
fn the_numbers_of_the_lines_stay_on_their_lines_when_the_text_is_bigger() {
    let directory = scratch_dir("zoom-gutter");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.settings_state.settings_path = Some(directory.join("settings.json"));
    app.run_named_command("view.zoomIn");

    let window = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let buffer = app.panes[0].editor.buffer();
    let mut measurer = MonospaceMeasurer::new(8.0);
    let line_height = app.settings_state.zoom.line_height();
    let text = codeweaver_ui::TextLayout::build(
        buffer,
        0,
        10,
        400.0,
        app.settings_state.zoom.font_size(),
        line_height,
        &[],
        &mut measurer,
    );
    let numbers = gutter::lines(buffer, &text.lines, window.column(0).expect("there is a column").gutter, 0, line_height, &[]);
    // The second number is one row of the text lower than the first one:
    // the numbers follow the size of the text.
    let distance = numbers[1].rect.origin.y - numbers[0].rect.origin.y;
    assert!(
        (distance - line_height).abs() < 0.01,
        "the numbers keep the rows of the text, got {distance} and {line_height}"
    );
}

#[test]
fn the_find_key_opens_the_find_bar() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    // Ctrl+F is the key of a command: the command route opens the bar.
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("f")));
    assert!(app.find.is_some());
    // Ctrl+H replaces as well as finds.
    assert!(app.handle_find_key(&character("h")));
    assert!(app.find.as_ref().expect("the find bar is open").replacing());
}

/// The clipboard of the system belongs to the whole machine, so the
/// checks that use it wait for each other.
fn the_clipboard_of_the_machine() -> std::sync::MutexGuard<'static, ()> {
    clipboard::the_clipboard_of_the_machine()
}

#[test]
fn the_copy_key_puts_the_selection_into_the_clipboard() {
    let _guard = the_clipboard_of_the_machine();
    let mut app = app_with_body("one two three");
    app.pane_mut().editor.select_range(TextOffset(4), TextOffset(7));
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("c")));
    assert_eq!(
        clipboard::text().expect("the clipboard answers").as_deref(),
        Some("two")
    );
    // The text of the document is not changed by copying it.
    assert_eq!(app.editor().text(), "one two three");
}

#[test]
fn the_undo_command_takes_the_change_back_and_the_redo_command_makes_it_again() {
    let mut app = app_with_body("one");
    app.editor_mut().insert(" two").expect("the text is written");
    assert_eq!(app.editor().text(), " twoone");

    // Ctrl+Z is the key of the command `editor.undo`.
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("z")));
    app.modifiers = ModifiersState::default();
    assert_eq!(app.editor().text(), "one");

    // Ctrl+Y is the key of the command `editor.redo`.
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("y")));
    app.modifiers = ModifiersState::default();
    assert_eq!(app.editor().text(), " twoone");
}

#[test]
fn the_history_keys_are_not_taken_by_another_command() {
    // Ctrl+Shift+Z has to reach the redo: the command table may not
    // swallow it as the undo.
    let registry = commands::default_registry();
    let pressed = commands::PressedKey {
        letter: Some('z'),
        name: None,
        ctrl: true,
        alt: false,
        shift: true,
        cmd: false,
    };
    assert!(registry.by_key(&pressed).is_none());
}

#[test]
fn the_tab_key_puts_one_step_of_the_indentation_in() {
    let mut app = app_with_body("one");
    app.indent_the_lines();
    assert_eq!(app.editor().text(), "    one");
}

#[test]
fn the_indentation_of_a_file_is_read_from_the_file_itself() {
    let directory = scratch_dir("indent-detection");
    let file = directory.join("main.rs");
    fs::write(&file, "fn main() {\n  let x = 1;\n}\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    // The file is indented with two spaces, so one step is two spaces.
    app.indent_the_lines();
    assert_eq!(app.editor().text(), "  fn main() {\n  let x = 1;\n}\n");
}

#[test]
fn the_shift_tab_key_takes_one_step_of_the_indentation_away() {
    let mut app = app_with_body("    one\n");
    app.editor_mut()
        .select_range(TextOffset(0), TextOffset(4));
    app.outdent_the_lines();
    assert_eq!(app.editor().text(), "one\n");
}

#[test]
fn the_comment_of_a_line_is_turned_on_and_off() {
    let directory = scratch_dir("comment-toggle");
    let file = directory.join("main.rs");
    fs::write(&file, "let x = 1;\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    app.editor_mut()
        .select_range(TextOffset(0), TextOffset(10));
    app.toggle_the_comment();
    assert_eq!(app.editor().text(), "// let x = 1;\n");
    app.toggle_the_comment();
    assert_eq!(app.editor().text(), "let x = 1;\n");
}

#[test]
fn a_line_is_moved_by_the_command_of_the_editor() {
    let mut app = app_with_body("one\ntwo\n");
    app.editor_mut().select_range(TextOffset(0), TextOffset(0));
    assert!(app.run_named_command("editor.moveLineDown"));
    assert_eq!(app.editor().text(), "two\none\n");
}

#[test]
fn the_window_asks_about_the_files_that_have_changes_in_them() {
    let directory = scratch_dir("close-window");
    let file = directory.join("main.rs");
    fs::write(&file, "one\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.editor_mut().insert("two").expect("the text is written");
    app.sync_dirty_flags();

    // The window asks, and it does not go while the question stands.
    app.tabs_state.closing_the_window = true;
    app.ask_about_the_next_dirty_file();
    assert!(app.panels_state.prompt.is_some(), "the window asks before it goes");
    assert!(!app.tabs_state.close_the_window_is_wanted);

    // An answer that is not one of the two keeps the window open.
    app.handle_prompt_key(&character("x"));
    assert!(!app.tabs_state.closing_the_window, "the window stays");
    assert!(!app.tabs_state.close_the_window_is_wanted);

    // Answering "not now" about the changes lets the window go.
    app.tabs_state.closing_the_window = true;
    app.ask_about_the_next_dirty_file();
    app.handle_prompt_key(&character("d"));
    assert!(app.tabs_state.close_the_window_is_wanted, "the window may go");
}

#[test]
fn the_spaces_at_the_end_of_a_line_are_taken_away_when_the_file_is_saved() {
    let directory = scratch_dir("trim-whitespace");
    let file = directory.join("main.rs");
    fs::write(&file, "one   \ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.settings_state.trim_trailing_whitespace = true;

    let tab = app.tabs_state.tabs.active().map(|tab| tab.id).expect("a tab is open");
    app.save_tab(tab);
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\ntwo\n");
}

#[test]
fn the_line_ending_of_the_setting_is_what_the_file_is_written_with() {
    let directory = scratch_dir("eol-setting");
    let file = directory.join("main.txt");
    fs::write(&file, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    // The file was written with line feeds; the person asked for CRLF.
    app.settings_state.eol = Eol::Crlf;

    let tab = app.tabs_state.tabs.active().map(|tab| tab.id).expect("a tab is open");
    app.save_tab(tab);

    assert_eq!(fs::read(&file).unwrap(), b"one\r\ntwo\r\n");
    assert!(!app.panes[0].is_dirty(), "the buffer and the file are the same text");
}

#[test]
fn a_file_that_mixes_its_endings_is_not_given_one() {
    let directory = scratch_dir("eol-mixed");
    let file = directory.join("main.txt");
    fs::write(&file, "one\r\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    assert!(
        app.status.as_deref().is_some_and(|said| said.contains("两种行尾")),
        "the editor says the file mixes two endings: {:?}",
        app.status
    );
    // The person asked for CRLF, but the file is not one ending through and
    // through: rewriting it would change a line nobody touched.
    app.settings_state.eol = Eol::Crlf;

    let tab = app.tabs_state.tabs.active().map(|tab| tab.id).expect("a tab is open");
    app.save_tab(tab);

    assert_eq!(fs::read(&file).unwrap(), b"one\r\ntwo\n");
}

#[test]
fn the_empty_lines_at_the_end_are_taken_away_when_the_file_is_saved() {
    let directory = scratch_dir("trim-final-newlines");
    let file = directory.join("main.txt");
    fs::write(&file, "one\n\n\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.settings_state.trim_final_newlines = true;

    let tab = app.tabs_state.tabs.active().map(|tab| tab.id).expect("a tab is open");
    app.save_tab(tab);

    assert_eq!(fs::read_to_string(&file).unwrap(), "one");
    assert_eq!(app.editor().text(), "one", "the screen says what the file says");
}

#[test]
fn a_line_break_is_put_at_the_end_of_the_file_when_it_is_saved() {
    let directory = scratch_dir("insert-final-newline");
    let file = directory.join("main.txt");
    fs::write(&file, "one").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.settings_state.insert_final_newline = true;

    let tab = app.tabs_state.tabs.active().map(|tab| tab.id).expect("a tab is open");
    app.save_tab(tab);

    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n");
}

#[test]
fn the_two_ends_of_the_file_settings_work_together() {
    // The empty lines go first and the one line break comes after them: a
    // file that ends with three empty lines ends with one line break.
    let directory = scratch_dir("end-of-file-both");
    let file = directory.join("main.txt");
    fs::write(&file, "one\n\n\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.settings_state.trim_final_newlines = true;
    app.settings_state.insert_final_newline = true;

    let tab = app.tabs_state.tabs.active().map(|tab| tab.id).expect("a tab is open");
    app.save_tab(tab);

    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n");
}

#[test]
fn the_setting_of_the_line_ending_is_written_down_and_read_back() {
    let mut app = app_with_body("one\n");
    let directory = scratch_dir("eol-setting-written");
    app.settings_state.settings_path = Some(directory.join("settings.json"));
    app.put_the_setting(settings::EOL, &SettingValue::Text("\r\n".to_owned()));
    assert_eq!(app.settings_state.eol, Eol::Crlf);
    assert_eq!(
        app.settings_state.user_settings.get(settings::EOL),
        Some(&serde_json::Value::from("\r\n")),
        "the ending is written into the file of the settings"
    );

    // The value is read back when the settings are worked out again.
    app.apply_the_settings_of_the_workspace();
    assert_eq!(app.settings_state.eol, Eol::Crlf);
}

#[test]
fn a_file_in_gbk_opens_and_is_written_back_the_same_way() {
    let directory = scratch_dir("gbk-file");
    let file = directory.join("main.txt");
    // The bytes of "你好，世界" in GBK, and the newline after it.
    let bytes = vec![
        0xC4, 0xE3, 0xBA, 0xC3, 0xA3, 0xAC, 0xCA, 0xC0, 0xBD, 0xE7, 0x0A,
    ];
    fs::write(&file, &bytes).unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    assert_eq!(
        app.editor().text(),
        "你好，世界\n",
        "the bytes say what they say"
    );

    let tab = app.tabs_state.tabs.active().map(|tab| tab.id).expect("a tab is open");
    app.save_tab(tab);
    assert_eq!(
        fs::read(&file).unwrap(),
        bytes,
        "the file is written back in the encoding it was read in"
    );
}

#[test]
fn a_file_in_shift_jis_opens_too() {
    let directory = scratch_dir("shift-jis-file");
    let file = directory.join("main.txt");
    // The bytes of "こんにちは" in Shift_JIS.
    fs::write(&file, [0x82, 0xB1, 0x82, 0xF1, 0x82, 0xC9, 0x82, 0xBF, 0x82, 0xCD]).unwrap();

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    assert_eq!(app.editor().text(), "こんにちは");
}

#[test]
fn the_status_bar_says_the_encoding_of_the_file() {
    let directory = scratch_dir("gbk-status");
    let file = directory.join("main.txt");
    // The bytes of "你好" in GBK.
    fs::write(&file, [0xC4, 0xE3, 0xBA, 0xC3]).unwrap();

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let right = app.status_bar_text().right;
    assert!(
        right.contains("GBK"),
        "the status bar says which encoding the file is in, got {right}"
    );
}

#[test]
fn a_text_that_the_encoding_cannot_hold_is_not_written() {
    let directory = scratch_dir("gbk-cannot-hold");
    let file = directory.join("main.txt");
    // The bytes of "你好" in GBK.
    let bytes = vec![0xC4, 0xE3, 0xBA, 0xC3];
    fs::write(&file, &bytes).unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    // GBK has no emoji, and the file is not written with one in it.
    app.editor_mut().insert("\u{1F600}").unwrap();
    let tab = app.tabs_state.tabs.active().map(|tab| tab.id).expect("a tab is open");
    app.save_tab(tab);

    assert!(
        app.status.as_deref().is_some_and(|said| said.contains("GBK")),
        "the editor says what the file is written in: {:?}",
        app.status
    );
    assert_eq!(
        fs::read(&file).unwrap(),
        bytes,
        "the file is left alone: nothing is written that the file cannot hold"
    );
}

#[test]
fn the_setting_of_the_encoding_is_written_down_and_read_back() {
    let mut app = app_with_body("one\n");
    let directory = scratch_dir("encoding-setting-written");
    app.settings_state.settings_path = Some(directory.join("settings.json"));
    app.put_the_setting(settings::ENCODING, &SettingValue::Text("gbk".to_owned()));
    assert_eq!(app.settings_state.encoding, Some(Encoding::Gbk));
    assert_eq!(
        app.settings_state.user_settings.get(settings::ENCODING),
        Some(&serde_json::Value::from("gbk")),
        "the encoding is written into the file of the settings"
    );

    // The value is read back when the settings are worked out again.
    app.apply_the_settings_of_the_workspace();
    assert_eq!(app.settings_state.encoding, Some(Encoding::Gbk));
}

#[test]
fn the_encoding_the_person_names_is_used_for_the_files_that_do_not_say() {
    let directory = scratch_dir("named-encoding");
    let file = directory.join("main.txt");
    // The bytes of "你好" in GBK.
    let bytes = vec![0xC4, 0xE3, 0xBA, 0xC3];
    fs::write(&file, &bytes).unwrap();

    let mut app = NativeApplication::new(None).expect("the application starts");
    // The person says the files of this project are GBK.
    app.settings_state.encoding = Some(Encoding::Gbk);
    app.workspace.set_the_encoding(Some(Encoding::Gbk));

    // The file is opened with the encoding the person named.
    assert!(app.open_the_text_of_the_file(&file, false));
    assert_eq!(app.editor().text(), "你好");
}

#[test]
fn a_file_that_is_saved_with_the_formatting_on_is_written_once() {
    // There is no server here, so there is nothing to wait for: the file is
    // written as it is, and nothing is left pending.
    let directory = scratch_dir("format-on-save-no-server");
    let file = directory.join("main.txt");
    fs::write(&file, "one\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.settings_state.format_on_save = true;

    let tab = app.tabs_state.tabs.active().map(|tab| tab.id).expect("a tab is open");
    app.save_tab(tab);

    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n");
    assert!(
        app.settings_state.save_after_format.is_none(),
        "there is no server to wait for, so nothing is left to be written again"
    );
}

#[test]
fn a_file_behind_the_one_in_front_says_why_it_is_not_formatted() {
    let directory = scratch_dir("format-on-save-behind");
    let front = directory.join("front.txt");
    let behind = directory.join("behind.txt");
    fs::write(&front, "front\n").unwrap();
    fs::write(&behind, "behind\n").unwrap();
    let mut app = NativeApplication::new(Some(behind.clone())).expect("the application starts");
    app.open_file(&front);
    let behind_tab = app
        .tabs_state
        .tabs
        .tabs()
        .iter()
        .find(|tab| tab.path.as_deref() == Some(behind.as_path()))
        .map(|tab| tab.id)
        .expect("the other file is open");
    app.settings_state.format_on_save = true;

    app.save_tab(behind_tab);

    assert_eq!(fs::read_to_string(&behind).unwrap(), "behind\n");
    let said = app.status.clone().expect("the editor says something");
    assert!(
        said.contains("后面的标签"),
        "the editor says why the file is not formatted, got {said}"
    );
}

#[test]
fn a_file_that_another_program_makes_shows_up_in_the_tree() {
    let project = scratch_project("directory-watch");
    let file = project.join("main.rs");
    fs::write(&file, "one\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The first look only learns the names that are there.
    assert!(!app.poll_the_directories(), "nothing changed yet");

    fs::write(project.join("new.rs"), "two\n").unwrap();
    app.explorer_state.directory_watch_at = None;

    assert!(app.poll_the_directories(), "the new file is noticed");
    assert!(
        app.explorer_state
            .tree
            .as_ref()
            .is_some_and(|tree| tree.contains(&project.join("new.rs"))),
        "the tree has the file that appeared"
    );
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("new.rs"), "got {said}");
}

#[test]
fn a_file_that_another_program_throws_away_leaves_the_tree() {
    let project = scratch_project("directory-watch-gone");
    let file = project.join("main.rs");
    let other = project.join("other.rs");
    fs::write(&file, "one\n").unwrap();
    fs::write(&other, "two\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.poll_the_directories();

    fs::remove_file(&other).unwrap();
    app.explorer_state.directory_watch_at = None;

    assert!(app.poll_the_directories(), "the file that went is noticed");
    assert!(
        !app.explorer_state
            .tree
            .as_ref()
            .is_some_and(|tree| tree.contains(&other)),
        "the tree does not have the file that is gone"
    );
}

#[test]
fn the_window_says_what_it_is_in_words() {
    let directory = scratch_project("accessibility-tree");
    let file = directory.join("main.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let app = NativeApplication::new(Some(file)).expect("the application starts");

    let tree = app.the_accessibility_tree();
    let text = tree.to_text();
    assert!(text.contains("窗口：Möbius Editor"), "got {text}");
    assert!(text.contains("编辑器：main.rs"), "got {text}");
    assert!(text.contains("状态栏"), "got {text}");
    assert!(tree.count() >= 5, "the window has its parts");
}

#[test]
fn the_accessible_view_says_what_is_in_the_window() {
    let mut app = app_with_body("one\ntwo\n");
    app.status = Some("好了".to_owned());
    app.show_the_accessibility_view();

    let pane = app.panes.last().expect("the view is open");
    assert!(pane.read_only, "the view is a picture, not a document");
    let said = pane.editor.text();
    assert!(said.contains("窗口"), "got {said}");
    assert!(said.contains("状态栏"), "got {said}");
    assert!(said.contains("好了"), "the state line is in the view: {said}");
}

#[test]
fn the_numbers_of_the_window_say_what_the_window_is_in_words() {
    let app = app_with_body("one\n");
    let scale = 1.0;
    let layout = app.window_layout(app.window_size(scale));
    let numbers = app.the_numbers_of_the_layout(&layout);

    assert!(
        numbers["accessibility"]["text"]
            .as_str()
            .is_some_and(|text| text.contains("窗口")),
        "got {}",
        numbers["accessibility"]
    );
    assert!(numbers["accessibility"]["parts"].as_u64().unwrap_or(0) >= 5);
}

#[test]
fn the_copy_key_without_a_selection_says_so() {
    let mut app = app_with_body("one two");
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("c")));
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("没有选中"),
        "the editor has to say that there is nothing to copy"
    );
}

#[test]
fn the_paste_key_puts_the_text_of_the_clipboard_into_the_document() {
    let _guard = the_clipboard_of_the_machine();
    clipboard::set_text("pasted").expect("the text goes into the clipboard");
    let mut app = app_with_body("one ");
    app.pane_mut().editor.set_carets(&[TextOffset(4)]);
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("v")));
    assert_eq!(app.editor().text(), "one pasted");
}

#[test]
fn the_paste_key_with_an_empty_clipboard_leaves_the_document_alone() {
    let _guard = the_clipboard_of_the_machine();
    clipboard::set_text("").expect("the clipboard is emptied");
    let mut app = app_with_body("one ");
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("v")));
    assert_eq!(app.editor().text(), "one ");
}

#[test]
fn the_cut_key_takes_the_text_out_and_keeps_it_in_the_clipboard() {
    let _guard = the_clipboard_of_the_machine();
    let mut app = app_with_body("one two");
    app.pane_mut().editor.select_range(TextOffset(4), TextOffset(7));
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("x")));
    assert_eq!(app.editor().text(), "one ");
    assert_eq!(
        clipboard::text().expect("the clipboard answers").as_deref(),
        Some("two")
    );
    // One undo brings the text back.
    app.pane_mut().editor.undo().expect("the text comes back");
    assert_eq!(app.editor().text(), "one two");
}

#[test]
fn the_clipboard_keys_need_the_control_key() {
    let mut app = app_with_body("one two");
    assert!(!app.run_the_command_of_the_key(&character("c")));
    assert!(!app.run_the_command_of_the_key(&character("v")));
    assert!(!app.run_the_command_of_the_key(&character("x")));
}

#[test]
fn the_find_bar_takes_the_keys_while_it_is_open() {
    let mut app = app_with_find("one two one");
    app.handle_find_bar_key(&character("o"), Some("o"));
    // The text goes into the query, not into the document.
    assert_eq!(app.editor().text(), "one two one");
    let find = app.find.as_ref().expect("the find bar is open");
    assert_eq!(find.query(), "o");
    assert_eq!(find.match_count(), 3);
}

#[test]
fn escape_closes_the_find_bar() {
    let mut app = app_with_find("one two one");
    assert!(app.handle_find_bar_key(&named(NamedKey::Escape), None));
    assert!(app.find.is_none());
}

#[test]
fn selecting_every_match_gives_every_match_a_caret() {
    let mut app = app_with_find("one two one");
    app.handle_find_bar_key(&character("o"), Some("o"));
    app.modifiers = ModifiersState::ALT;
    app.handle_find_bar_key(&named(NamedKey::Enter), None);
    assert_eq!(app.editor().cursor_count(), 3);
}

#[test]
fn the_next_match_walks_through_the_matches() {
    let mut app = app_with_find("one two one");
    app.handle_find_bar_key(&character("o"), Some("o"));
    let find = app.find.as_ref().expect("the find bar is open");
    assert_eq!(find.current_index(), 0);
    app.handle_find_bar_key(&named(NamedKey::Enter), None);
    let find = app.find.as_ref().expect("the find bar is open");
    assert_eq!(find.current_index(), 1);
}

#[test]
fn the_find_bar_has_the_same_rules_as_the_search_panel() {
    let mut app = app_with_find("cat catalog cat");
    app.handle_find_bar_key(&character("c"), Some("c"));
    app.handle_find_bar_key(&character("a"), Some("a"));
    app.handle_find_bar_key(&character("t"), Some("t"));
    let find = app.find.as_ref().expect("the find bar is open");
    assert_eq!(find.match_count(), 3);

    // Alt+W turns the whole word rule on: `cat` in `catalog` is not a
    // whole word.
    app.modifiers = ModifiersState::ALT;
    app.handle_find_bar_key(&character("w"), None);
    app.modifiers = ModifiersState::default();
    let find = app.find.as_ref().expect("the find bar is open");
    assert!(find.whole_word());
    assert_eq!(find.match_count(), 2);
}

#[test]
fn the_query_of_the_find_bar_can_be_a_regular_expression() {
    let mut app = app_with_find("a1 b2 c3");
    app.handle_find_bar_key(&character("["), Some("["));
    app.handle_find_bar_key(&character("a"), Some("a"));
    app.handle_find_bar_key(&character("-"), Some("-"));
    app.handle_find_bar_key(&character("c"), Some("c"));
    app.handle_find_bar_key(&character("]"), Some("]"));
    app.handle_find_bar_key(&character("1"), Some("1"));
    let find = app.find.as_ref().expect("the find bar is open");
    assert_eq!(find.match_count(), 0);

    // Alt+R turns the regular expression rule on.
    app.modifiers = ModifiersState::ALT;
    app.handle_find_bar_key(&character("r"), None);
    app.modifiers = ModifiersState::default();
    let find = app.find.as_ref().expect("the find bar is open");
    assert!(find.regex());
    assert_eq!(find.match_count(), 1);
}

#[test]
fn a_click_on_the_button_of_a_rule_turns_the_rule_on_and_off() {
    let mut app = app_with_find("cat catalog cat");
    app.handle_find_bar_key(&character("c"), Some("c"));
    app.handle_find_bar_key(&character("a"), Some("a"));
    app.handle_find_bar_key(&character("t"), Some("t"));

    let body = Rect::new(0.0, 0.0, 1200.0, 800.0);
    let (_, whole_word) = find_rule_buttons(body, false)[1];
    let place = find_rule_buttons(body, false)[1].0;
    let point = Point { x: place.origin.x + 4.0, y: place.origin.y + 4.0 };
    assert_eq!(find_rule_at(body, false, point), Some(whole_word));

    app.toggle_the_rule_of_the_search(whole_word);
    let find = app.find.as_ref().expect("the find bar is open");
    assert!(find.whole_word());
    assert_eq!(find.match_count(), 2);
}

#[test]
fn the_selection_grows_from_the_word_to_the_line() {
    let mut app = app_with_body("fn main() {\n    let x = 1;\n}\n");
    // The caret is in the word `main`.
    app.editor_mut()
        .select_range(TextOffset(5), TextOffset(5));
    // The first step picks the word the caret is in.
    assert!(app.run_named_command("editor.expandSelection"));
    {
        let editor = app.editor();
        let range = editor.selection().range(editor.buffer());
        assert_eq!(range, TextOffset(3)..TextOffset(7));
    }
    // The second step picks the line the word is on, with its line break.
    assert!(app.run_named_command("editor.expandSelection"));
    let editor = app.editor();
    let range = editor.selection().range(editor.buffer());
    assert_eq!(range, TextOffset(0)..TextOffset(12));
}

#[test]
fn the_selection_shrinks_back_to_the_word() {
    let mut app = app_with_body("fn main() {\n    let x = 1;\n}\n");
    app.editor_mut()
        .select_range(TextOffset(0), TextOffset(12));
    assert!(app.run_named_command("editor.shrinkSelection"));
    let editor = app.editor();
    let range = editor.selection().range(editor.buffer());
    assert_eq!(range, TextOffset(0)..TextOffset(2));
}

#[test]
fn a_double_click_picks_the_word_and_a_triple_click_picks_the_line() {
    let mut app = app_with_body("let value = 1;\n");
    let tab = front_tab(&app.groups);
    // The pointer is on the word `value`.
    app.editor_mut()
        .select_range(TextOffset(5), TextOffset(5));
    app.pick_the_word_or_the_line(tab, 2);
    let editor = app.editor();
    let range = editor.selection().range(editor.buffer());
    assert_eq!(range, TextOffset(4)..TextOffset(9));

    // The third click picks the line.
    app.pick_the_word_or_the_line(tab, 3);
    let editor = app.editor();
    let range = editor.selection().range(editor.buffer());
    assert_eq!(range, TextOffset(0)..TextOffset(15));
}

/// An application with a file that is open, and the panel of the search
/// open on it.
///
/// The name is the one of the test: every test gets a folder of its own,
/// so that two tests that run at the same time do not take each other's
/// files away.
fn app_with_search(name: &str) -> NativeApplication {
    let directory = scratch_project(name);
    let file = directory.join("notes.txt");
    fs::write(&file, "the needle is here\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_search_key(&character("f"), None);
    app.modifiers = ModifiersState::default();
    app
}

#[test]
fn an_open_folder_can_be_searched_and_replaced_from_an_untitled_tab() {
    let mut app = app_with_a_folder("search-from-untitled");
    assert!(app.panes[front_tab(&app.groups)].document.is_none());
    assert!(app.run_named_command("search.findInFiles"));
    assert!(app.search_state.search.is_some());
    assert!(app.run_named_command("search.replaceInFiles"));
    assert!(app.search_state.search.as_ref().unwrap().is_replacing());
}

#[test]
fn the_search_key_opens_the_panel() {
    let app = app_with_search("search-key-opens");
    assert!(app.search_state.search.is_some(), "the panel of the search is open");
    assert_eq!(
        app.layout_state.sidebar.selected(),
        Some(&Section::Builtin(Activity::Search)),
        "search lives in the side bar"
    );
}

#[test]
fn text_typed_for_search_is_shown_in_the_side_bar() {
    let mut app = app_with_search("search-typed");
    for letter in "needle".chars() {
        let text = letter.to_string();
        app.handle_search_key(&character(&text), Some(&text));
    }

    let rows = app.sidebar_rows(Rect::new(0.0, 28.0, 220.0, 600.0));
    assert!(rows[0].title.contains("needle"), "got {}", rows[0].title);
}

#[test]
fn search_results_are_grouped_by_file() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let path = PathBuf::from("src/main.rs");
    app.layout_state.sidebar.section = Section::Builtin(Activity::Search);
    app.search_state.search_hits = vec![
        codeweaver_workspace::search::SearchHit {
            path: path.clone(),
            line: 3,
            text: "first needle".to_owned(),
            end_line: None,
            score: None,
        },
        codeweaver_workspace::search::SearchHit {
            path,
            line: 8,
            text: "second needle".to_owned(),
            end_line: None,
            score: None,
        },
    ];

    let rows = app.sidebar_rows(Rect::new(0.0, 28.0, 260.0, 600.0));

    assert_eq!(rows[0].title, "main.rs");
    assert_eq!(rows[0].detail, "2");
    assert_eq!(rows[1].depth, 1);
    assert_eq!(rows[1].title, "first needle");
    assert_eq!(rows[2].title, "second needle");
}

#[test]
fn problems_are_grouped_by_file_and_open_the_reported_line() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let path = PathBuf::from("C:/project/src/main.rs");
    let uri = codeweaver_lsp::protocol::file_uri(&path);
    app.language_state.diagnostics.insert(uri, vec![codeweaver_lsp::protocol::Diagnostic {
        range: codeweaver_lsp::protocol::Range {
            start: codeweaver_lsp::protocol::Position::new(4, 2),
            end: codeweaver_lsp::protocol::Position::new(4, 5),
        },
        severity: Some(codeweaver_lsp::protocol::DiagnosticSeverity::Error),
        message: "expected semicolon".to_owned(),
        source: Some("rust-analyzer".to_owned()),
        code: None,
        tags: None,
        related_information: None,
    }]);
    app.layout_state.sidebar.section = Section::Builtin(Activity::Problems);

    let rows = app.sidebar_rows(Rect::new(0.0, 28.0, 300.0, 600.0));

    assert_eq!(rows[0].title, "main.rs");
    assert_eq!(rows[1].title, "expected semicolon");
    assert_eq!(rows[1].detail, "第 5 行");
    assert_eq!(rows[1].action, SideBarAction::OpenFileAt { path, line: 5 });
    assert_eq!(app.badges().problems, 1);
}

#[test]
fn a_definition_answer_opens_its_file_at_the_reported_line() {
    let root = scratch_dir("definition-navigation");
    let path = root.join("definition.rs");
    fs::write(&path, "one\ntwo\nthree\n").expect("the definition file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.language_state.navigation_request = Some(NavigationRequest::Definition);

    app.receive_navigation_answer(
        codeweaver_lsp::PlaceQuery::Definition,
        Ok(vec![codeweaver_lsp::protocol::Location {
            uri: codeweaver_lsp::protocol::file_uri(&path),
            range: codeweaver_lsp::protocol::Range {
                start: codeweaver_lsp::protocol::Position::new(1, 0),
                end: codeweaver_lsp::protocol::Position::new(1, 3),
            },
        }]),
    );

    assert_eq!(app.panes[front_tab(&app.groups)].document.as_ref().unwrap().path(), path);
    assert_eq!(app.caret_position().0, 2);
}

#[test]
fn reference_answers_become_clickable_search_results() {
    let first = PathBuf::from("C:/project/src/one.rs");
    let second = PathBuf::from("C:/project/src/two.rs");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.language_state.navigation_request = Some(NavigationRequest::References);

    app.receive_navigation_answer(
        codeweaver_lsp::PlaceQuery::References,
        Ok(vec![
            codeweaver_lsp::protocol::Location {
                uri: codeweaver_lsp::protocol::file_uri(&first),
                range: codeweaver_lsp::protocol::Range {
                    start: codeweaver_lsp::protocol::Position::new(2, 1),
                    end: codeweaver_lsp::protocol::Position::new(2, 4),
                },
            },
            codeweaver_lsp::protocol::Location {
                uri: codeweaver_lsp::protocol::file_uri(&second),
                range: codeweaver_lsp::protocol::Range {
                    start: codeweaver_lsp::protocol::Position::new(7, 0),
                    end: codeweaver_lsp::protocol::Position::new(7, 3),
                },
            },
        ]),
    );

    assert_eq!(app.search_state.search_hits.len(), 2);
    assert_eq!(app.search_state.search_hits[0].line, 3);
    assert_eq!(app.search_state.search_hits[1].line, 8);
    assert_eq!(app.layout_state.sidebar.section, Section::Builtin(Activity::Search));
}

#[test]
fn hover_answers_accept_markup_content_and_escape_closes_them() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.language_state.hover_pending = true;

    app.receive_hover_answer(serde_json::json!({
        "contents": { "kind": "markdown", "value": "```rust\nfn answer() -> i32\n```" }
    }));

    assert!(app.language_state.hover.as_deref().is_some_and(|text| text.contains("fn answer")));
    assert!(app.handle_lsp_key(&named(NamedKey::Escape)));
    assert!(app.language_state.hover.is_none());
}

/// A model that always says the same thing.
struct TheModel {
    answer: String,
}

impl codeweaver_inference::completion::CompletionBackend for TheModel {
    fn name(&self) -> &str {
        "测试模型"
    }

    fn complete(
        &self,
        _request: &codeweaver_inference::completion::CompletionRequest,
    ) -> Result<
        codeweaver_inference::completion::Completion,
        codeweaver_inference::completion::CompletionError,
    > {
        Ok(codeweaver_inference::completion::Completion {
            text: self.answer.clone(),
        })
    }
}

#[test]
fn the_tab_key_takes_the_suggestion_of_the_model() {
    let path = scratch("inline.txt");
    fs::write(&path, "let value = \n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    app.inline = inline::Inline::with_backend(Some(std::sync::Arc::new(TheModel {
        answer: "42;".to_owned(),
    })));
    // The caret stands at the end of the line.
    app.editor_mut().set_carets(&[TextOffset(12)]);
    let tab = front_tab(&app.groups);
    app.inline.note_the_change(tab);
    // The question goes out when the hands have been still.
    std::thread::sleep(inline::DEBOUNCE + Duration::from_millis(10));
    for _ in 0..400 {
        app.pump_inline();
        if app.inline.suggestion().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        app.inline.suggestion().is_some(),
        "the model answered and the answer is on offer"
    );

    assert!(app.handle_lsp_key(&named(NamedKey::Tab)));
    assert_eq!(app.editor().text(), "let value = 42;\n");
}

/// A completion item that says which characters end it.
fn an_item_that_ends_with_a_dot() -> codeweaver_lsp::protocol::CompletionItem {
    serde_json::from_value(serde_json::json!({
        "label": "value",
        "commitCharacters": ["."]
    }))
    .expect("the item of the completion")
}

#[test]
fn a_character_that_ends_the_item_takes_the_item_into_the_document() {
    let mut app = app_with_body("let val = 1;\n");
    // The caret stands after "val".
    app.editor_mut().set_carets(&[TextOffset(7)]);
    app.language_state.completion = CompletionPopup::new(vec![an_item_that_ends_with_a_dot()], 4);
    // The character is not a key of the list: it goes on to the editor,
    // and the item is in the document before it.
    assert!(!app.handle_lsp_key(&character(".")));
    assert_eq!(app.editor().text(), "let value = 1;\n");
    assert!(app.language_state.completion.is_none(), "the list closes");
}

#[test]
fn a_character_that_does_not_end_the_item_leaves_the_document_alone() {
    let mut app = app_with_body("let val = 1;\n");
    app.editor_mut().set_carets(&[TextOffset(7)]);
    app.language_state.completion = CompletionPopup::new(vec![an_item_that_ends_with_a_dot()], 4);
    assert!(!app.handle_lsp_key(&character("x")));
    assert_eq!(app.editor().text(), "let val = 1;\n");
}

#[test]
fn the_buffer_can_be_written_to_another_file() {
    let path = scratch("save-as-source.txt");
    let other = scratch("save-as-target.txt");
    let _ = fs::remove_file(&other);
    fs::write(&path, "hello\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    app.editor_mut().load_text("hello world\n");

    // The command opens the box that asks for the path.
    app.run_named_command("workbench.saveAs");
    assert!(app.panels_state.save_as_box.is_some(), "the box asks for the path");

    // The path is written into the box, and the box writes the file.
    app.panels_state.save_as_box
        .as_mut()
        .expect("the box is open")
        .set_text(&other.display().to_string());
    assert!(app.handle_save_as_box_key(&named(NamedKey::Enter), None));
    assert_eq!(fs::read_to_string(&other).unwrap(), "hello world\n");
    // The tab points at the file that was written.
    let document = app
        .panes
        .first()
        .and_then(|pane| pane.document.as_ref())
        .expect("the tab still has a file");
    assert_eq!(document.path(), other.as_path());
}

#[test]
fn a_file_that_is_already_there_is_not_written_over() {
    let path = scratch("save-as-keep-source.txt");
    let other = scratch("save-as-keep-target.txt");
    fs::write(&path, "hello\n").unwrap();
    fs::write(&other, "keep me\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    app.editor_mut().load_text("hello world\n");

    app.run_named_command("workbench.saveAs");
    app.panels_state.save_as_box
        .as_mut()
        .expect("the box is open")
        .set_text(&other.display().to_string());
    assert!(app.handle_save_as_box_key(&named(NamedKey::Enter), None));
    assert_eq!(fs::read_to_string(&other).unwrap(), "keep me\n");
    assert!(app.status.as_deref().is_some_and(|said| said.contains("另存为失败")));
}

#[test]
fn the_file_on_disk_can_be_compared_with_the_buffer() {
    let path = scratch("compare.txt");
    fs::write(&path, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    app.editor_mut().load_text("one\nTWO\n");
    let tab = app.tabs_state.tabs.active().map(|tab| tab.id).expect("a tab is open");

    // The file changed on disk, and the question is asked.
    app.panels_state.prompt = Some(Prompt::ChangedOnDisk { tab, removed: false });
    assert!(app.handle_prompt_key(&character("c")));
    let comparison = app.panels_state.compare
        .as_ref()
        .expect("the two versions are put next to each other");
    assert_eq!(comparison.rows.len(), 2);
    assert_eq!(compare::how_many_changed(&comparison.rows), 1);
}

#[test]
fn the_buffer_can_be_written_to_another_file_when_the_file_changed_on_disk() {
    let path = scratch("save-as-conflict.txt");
    let other = scratch("save-as-conflict-target.txt");
    let _ = fs::remove_file(&other);
    fs::write(&path, "one\n").unwrap();
    let mut app =
        NativeApplication::new(Some(path.clone())).expect("the application starts");
    app.editor_mut().load_text("two\n");
    let tab = app.tabs_state.tabs.active().map(|tab| tab.id).expect("a tab is open");

    // The file changed on disk, and the answer is to write the buffer
    // somewhere else.
    app.panels_state.prompt = Some(Prompt::ChangedOnDisk { tab, removed: false });
    assert!(app.handle_prompt_key(&character("a")));
    assert!(app.panels_state.save_as_box.is_some(), "the box asks for the path");
    app.panels_state.save_as_box
        .as_mut()
        .expect("the box is open")
        .set_text(&other.display().to_string());
    assert!(app.handle_save_as_box_key(&named(NamedKey::Enter), None));
    assert_eq!(fs::read_to_string(&other).unwrap(), "two\n");
    // The file on disk is left alone.
    assert_eq!(fs::read_to_string(&path).unwrap(), "one\n");
}

#[test]
fn the_escape_key_throws_the_suggestion_of_the_model_away() {
    let path = scratch("inline-escape.txt");
    fs::write(&path, "let value = \n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    app.inline = inline::Inline::with_backend(Some(std::sync::Arc::new(TheModel {
        answer: "42;".to_owned(),
    })));
    app.editor_mut().set_carets(&[TextOffset(12)]);
    let tab = front_tab(&app.groups);
    app.inline.note_the_change(tab);
    std::thread::sleep(inline::DEBOUNCE + Duration::from_millis(10));
    for _ in 0..400 {
        app.pump_inline();
        if app.inline.suggestion().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.inline.suggestion().is_some());

    assert!(app.handle_lsp_key(&named(NamedKey::Escape)));
    assert!(app.inline.suggestion().is_none());
    assert_eq!(app.editor().text(), "let value = \n");
}

#[test]
fn hover_text_accepts_the_legacy_array_shape() {
    let text = hover_text(&serde_json::json!([
        { "language": "rust", "value": "fn run()" },
        "Runs the task"
    ])).expect("the hover has text");

    assert!(text.contains("fn run()"));
    assert!(text.contains("Runs the task"));
}

#[test]
fn navigation_history_goes_back_and_forward_between_files() {
    let root = scratch_dir("navigation-history");
    let first = root.join("first.rs");
    let second = root.join("second.rs");
    fs::write(&first, "first\n").unwrap();
    fs::write(&second, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(first.clone())).expect("the first file opens");

    app.jump_to_place(NavigationPlace { path: second.clone(), line: 2 }, true);
    assert_eq!(app.panes[front_tab(&app.groups)].document.as_ref().unwrap().path(), second);
    app.navigate_back();
    assert_eq!(app.panes[front_tab(&app.groups)].document.as_ref().unwrap().path(), first);
    app.navigate_forward();
    assert_eq!(app.panes[front_tab(&app.groups)].document.as_ref().unwrap().path(), second);
    assert_eq!(app.caret_position().0, 2);
}

#[test]
fn the_panel_of_the_search_takes_the_keys_while_it_is_open() {
    let mut app = app_with_search("search-takes-keys");
    assert!(app.handle_search_key(&character("n"), Some("n")));
    let panel = app.search_state.search.as_ref().expect("the panel is open");
    assert_eq!(panel.needle(), "n");
    assert_eq!(
        app.editor().text(),
        "the needle is here\n",
        "the word did not go into the document"
    );
}

#[test]
fn the_escape_key_closes_the_panel_of_the_search() {
    let mut app = app_with_search("search-escape");
    assert!(app.handle_search_key(&named(NamedKey::Escape), None));
    assert!(app.search_state.search.is_none());
}

#[test]
fn a_panel_does_not_open_over_another_one() {
    let mut app = app_with_search("search-over-another");
    // The box of the command does not open over the panel of the search.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(!app.handle_command_key(&character("p"), None));
    assert!(app.panels_state.command_box.is_none());
    // And the panel of the changes does not open over it either.
    assert!(!app.handle_git_key(&character("g"), None));
    assert!(app.git_state.git.is_none());
}

#[test]
fn the_search_opens_the_place_that_is_picked() {
    let directory = scratch_project("search-opens");
    let file = directory.join("notes.txt");
    fs::write(&file, "the first line\nthe needle is here\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_search_key(&character("f"), None);
    app.modifiers = ModifiersState::default();
    for letter in ["n", "e", "e", "d", "l", "e"] {
        app.handle_search_key(&character(letter), Some(letter));
    }
    app.handle_search_key(&named(NamedKey::Enter), None);

    // The answer comes in on the thread of the search.
    for _ in 0..200 {
        if app.pump_search() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let panel = app.search_state.search.as_ref().expect("the panel is open");
    assert_eq!(panel.hits().len(), 1, "the word was found");

    // The focus is on the places now, so the enter key opens one of them.
    assert!(app.handle_search_key(&named(NamedKey::Enter), None));
    assert!(app.search_state.search.is_none(), "the panel is closed");
    let expected = app.editor().buffer().line_range(1).start.0;
    assert_eq!(
        app.editor().caret().0,
        expected,
        "the caret is on the line that was found"
    );
}

#[test]
fn a_search_in_a_workspace_looks_in_every_root() {
    let (directory, file) = a_workspace_file("search-in-a-workspace");
    fs::write(directory.join("first").join("one.txt"), "the needle is here\n").unwrap();
    fs::write(directory.join("second").join("two.txt"), "the needle is there\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.search_state.search_needle = "needle".to_owned();
    app.open_search_panel(false);
    let panel = app.search_state.search.as_mut().expect("the panel of the search is open");
    panel.start_search();

    // The answer comes in on the thread of the search.
    for _ in 0..200 {
        if app.pump_search() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let panel = app.search_state.search.as_ref().expect("the panel is open");
    let names: Vec<&str> = panel
        .hits()
        .iter()
        .filter_map(|hit| hit.path.file_name())
        .filter_map(|name| name.to_str())
        .collect();
    assert_eq!(names.len(), 2, "both roots are searched, got {names:?}");
    assert!(names.contains(&"one.txt"), "the first root is searched");
    assert!(names.contains(&"two.txt"), "the second root is searched");
}

#[test]
fn a_search_without_a_workspace_looks_in_the_project_of_the_open_file() {
    let project = scratch_project("search-without-a-workspace");
    let file = project.join("notes.txt");
    fs::write(&file, "the needle is here\n").unwrap();
    let other = project.join("more");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("two.txt"), "the needle is there\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.search_state.search_needle = "needle".to_owned();
    app.open_search_panel(false);
    let panel = app.search_state.search.as_mut().expect("the panel of the search is open");
    panel.start_search();
    for _ in 0..200 {
        if app.pump_search() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let panel = app.search_state.search.as_ref().expect("the panel is open");
    assert_eq!(
        panel.hits().len(),
        2,
        "the whole project is searched, not one folder"
    );
}

/// An application with a file that is open, and the panel of the symbols
/// open on it.
///
/// Every check gets a folder of its own: the scratch folder is emptied
/// before it is made, so two checks that share one folder wipe each
/// other's files.
fn app_with_symbols(name: &str) -> NativeApplication {
    let directory = scratch_project(name);
    let file = directory.join("main.rs");
    fs::write(&file, "fn first() {}\nfn second() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_symbol_panel_key(&character("o"), None);
    app.modifiers = ModifiersState::default();
    app
}

/// Waits for the index of the symbols to come in.
fn wait_for_the_symbols(app: &mut NativeApplication) {
    for _ in 0..200 {
        if app.pump_symbol_panel() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn the_panel_of_the_symbols_shows_only_the_symbols_that_match_the_name() {
    let mut app = app_with_symbols("symbol-app-filter");
    wait_for_the_symbols(&mut app);
    {
        let panel = app.search_state.symbol_panel.as_ref().expect("the panel is open");
        assert_eq!(panel.shown().len(), 2, "the two symbols of the file are there");
    }
    for letter in ["s", "e", "c", "o", "n", "d"] {
        assert!(app.handle_symbol_panel_key(&character(letter), Some(letter)));
    }
    let panel = app.search_state.symbol_panel.as_ref().expect("the panel is open");
    assert_eq!(
        panel.shown().len(),
        1,
        "only the symbol whose name has the text in it is left"
    );
    assert_eq!(panel.shown()[0].name, "second", "the symbol that is left is the one that matches");
}

#[test]
fn a_name_that_is_written_before_the_index_comes_keeps_the_symbols() {
    let mut app = app_with_symbols("symbol-app-filter-late");
    for letter in ["s", "e", "c", "o", "n", "d"] {
        assert!(app.handle_symbol_panel_key(&character(letter), Some(letter)));
    }
    wait_for_the_symbols(&mut app);
    let panel = app.search_state.symbol_panel.as_ref().expect("the panel is open");
    assert_eq!(
        panel.shown().len(),
        1,
        "the index that comes later does not take the symbols away"
    );
    assert_eq!(panel.shown()[0].name, "second", "the symbol that is left is the one that matches");
}

#[test]
fn the_symbol_key_opens_the_panel() {
    let app = app_with_symbols("symbol-app-key");
    assert!(app.search_state.symbol_panel.is_some(), "the panel of the symbols is open");
}

#[test]
fn the_command_of_the_symbols_opens_the_panel() {
    let directory = scratch_project("symbol-app-command");
    let file = directory.join("main.rs");
    fs::write(&file, "fn first() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.run_named_command("workspace.gotoSymbol");
    assert!(app.search_state.symbol_panel.is_some(), "the panel of the symbols is open");
}

#[test]
fn the_panel_of_the_symbols_takes_the_keys_while_it_is_open() {
    let mut app = app_with_symbols("symbol-app-panel-keys");
    assert!(app.handle_symbol_panel_key(&character("s"), Some("s")));
    let panel = app.search_state.symbol_panel.as_ref().expect("the panel is open");
    assert_eq!(panel.field().text(), "s");
}

#[test]
fn the_escape_key_closes_the_panel_of_the_symbols() {
    let mut app = app_with_symbols("symbol-app-escape");
    assert!(app.handle_symbol_panel_key(&named(NamedKey::Escape), None));
    assert!(app.search_state.symbol_panel.is_none());
}

#[test]
fn the_panel_of_the_symbols_does_not_open_without_a_file() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_symbol_panel_key(&character("o"), None);
    assert!(app.search_state.symbol_panel.is_none(), "no panel is opened");
    let said = app.status.clone().unwrap_or_default();
    assert!(
        said.contains("没有打开的文件"),
        "the reason is said out loud, got {said}"
    );
}

#[test]
fn the_symbol_is_opened_where_it_is_defined() {
    let mut app = app_with_symbols("symbol-app-open");
    wait_for_the_symbols(&mut app);
    for letter in ["s", "e", "c", "o", "n", "d"] {
        app.handle_symbol_panel_key(&character(letter), Some(letter));
    }
    assert!(app.handle_symbol_panel_key(&named(NamedKey::Enter), None));
    let expected = app.editor().buffer().line_range(1).start.0;
    assert_eq!(
        app.editor().caret().0,
        expected,
        "the caret is on the line the symbol is defined on"
    );
}

/// The range of the first line of a document.
fn the_first_line() -> codeweaver_lsp::protocol::Range {
    codeweaver_lsp::protocol::Range {
        start: codeweaver_lsp::protocol::Position::new(0, 0),
        end: codeweaver_lsp::protocol::Position::new(0, 3),
    }
}

#[test]
fn the_row_above_the_text_says_which_symbol_the_caret_is_in() {
    let directory = scratch_project("crumbs-of-the-symbols");
    let file = directory.join("main.rs");
    fs::write(&file, "mod a {\n    fn run() {\n    }\n}\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    let range = |start: u32, end: u32| codeweaver_lsp::protocol::Range {
        start: codeweaver_lsp::protocol::Position::new(start, 0),
        end: codeweaver_lsp::protocol::Position::new(end, 0),
    };
    let run = codeweaver_lsp::protocol::DocumentSymbol {
        name: "run".to_owned(),
        detail: None,
        kind: codeweaver_lsp::protocol::SymbolKind::Function,
        range: range(1, 2),
        selection_range: range(1, 1),
        children: Vec::new(),
    };
    let module = codeweaver_lsp::protocol::DocumentSymbol {
        name: "a".to_owned(),
        detail: None,
        kind: codeweaver_lsp::protocol::SymbolKind::Module,
        range: range(0, 3),
        selection_range: range(0, 0),
        children: vec![run],
    };
    app.language_state.outline_request = Some(OutlineRequest {
        uri: codeweaver_lsp::protocol::file_uri(&file),
        tab: Some(active_tab(&app)),
        panel: false,
    });
    assert!(app.receive_the_document_symbols(Ok(vec![module])));

    // The symbols are in the pane, and the row says where the caret is: the
    // caret is on the first line, which is inside the module and outside the
    // function.
    let labels: Vec<String> = app.panes[0].crumbs.iter().map(|crumb| crumb.label.clone()).collect();
    assert!(labels.contains(&"a".to_owned()), "got {labels:?}");
    assert!(
        !labels.contains(&"run".to_owned()),
        "the caret is not in the function yet: {labels:?}"
    );

    // The caret goes to the line of the function: the chain is the module and
    // the function again.
    let line = app.editor().buffer().line_range(1).start.0;
    app.editor_mut().set_carets(&[TextOffset(line)]);
    app.pump_the_crumbs();
    assert!(
        app.panes[0].crumbs.iter().any(|crumb| crumb.label == "run"),
        "the function the caret is in is in the row"
    );
}

#[test]
fn a_symbol_in_the_row_takes_the_caret_to_its_line() {
    let directory = scratch_project("crumbs-click-symbol");
    let file = directory.join("main.rs");
    fs::write(&file, "mod a {\n    fn run() {\n    }\n}\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    let mut measurer = MonospaceMeasurer::new(10.0);
    let crumbs = vec![
        breadcrumbs::Crumb {
            label: "main.rs".to_owned(),
            path: file.clone(),
            file: true,
            line: None,
            rect: Rect::new(0.0, 0.0, 0.0, 0.0),
        },
        breadcrumbs::Crumb {
            label: "run".to_owned(),
            path: file.clone(),
            file: false,
            line: Some(2),
            rect: Rect::new(0.0, 0.0, 0.0, 0.0),
        },
    ];
    let strip = breadcrumbs::strip(
        Rect::new(0.0, 0.0, 600.0, breadcrumbs::HEIGHT),
        &crumbs,
        &mut measurer,
    );
    let point = strip.crumbs[1].rect;
    app.go_to_the_place_of_the_path(
        &strip,
        Point {
            x: point.origin.x + 1.0,
            y: point.origin.y + 1.0,
        },
    );

    let line = app.editor().buffer().line_of_offset(app.editor().caret().0);
    assert_eq!(line, 1, "the caret is on the line of the symbol");
}

#[test]
fn the_color_under_the_caret_is_said_once() {
    let mut app = app_with_body("let fill = \"#ff0000\";\n");
    let line = codeweaver_lsp::protocol::Position::new(0, 0);
    let range = codeweaver_lsp::protocol::Range {
        start: line,
        end: codeweaver_lsp::protocol::Position::new(0, 4),
    };
    app.panes[0].colors = vec![codeweaver_lsp::protocol::ColorInformation {
        range,
        color: codeweaver_lsp::protocol::Color {
            red: 1.0,
            green: 0.0,
            blue: 0.0,
            alpha: 1.0,
        },
    }];
    app.editor_mut().set_carets(&[TextOffset(1)]);

    assert!(app.pump_the_color_under_the_caret());
    let said = app.status.clone().expect("the editor says the colour");
    assert!(said.contains("#ff0000"), "got {said}");

    // The same place again says nothing new.
    assert!(!app.pump_the_color_under_the_caret());
}

#[test]
fn a_link_of_the_document_is_followed_when_it_is_clicked_with_control() {
    let directory = scratch_project("follow-a-link");
    let file = directory.join("main.rs");
    let other = directory.join("other.rs");
    fs::write(&file, "look at other\n").unwrap();
    fs::write(&other, "fn other() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    let buffer = app.panes[0].editor.buffer();
    let start = lsp::position_of(buffer, 8);
    let end = lsp::position_of(buffer, 13);
    app.panes[0].links = vec![codeweaver_lsp::protocol::DocumentLink {
        range: codeweaver_lsp::protocol::Range { start, end },
        target: Some(codeweaver_lsp::protocol::file_uri(&other)),
        tooltip: None,
    }];
    app.editor_mut().set_carets(&[TextOffset(9)]);

    assert!(
        app.follow_a_link_at_the_caret(0),
        "the caret is on the link, so the link is followed"
    );
    assert!(
        app.tabs_state
            .tabs
            .tabs()
            .iter()
            .any(|tab| tab.path.as_deref() == Some(other.as_path())),
        "the file the link points at is open"
    );
}

#[test]
fn a_link_that_points_at_a_program_is_not_run() {
    let mut app = app_with_body("look at this\n");
    let buffer = app.panes[0].editor.buffer();
    let start = lsp::position_of(buffer, 8);
    let end = lsp::position_of(buffer, 12);
    app.panes[0].links = vec![codeweaver_lsp::protocol::DocumentLink {
        range: codeweaver_lsp::protocol::Range { start, end },
        target: Some("cmd://calc".to_owned()),
        tooltip: None,
    }];
    app.editor_mut().set_carets(&[TextOffset(9)]);

    assert!(app.follow_a_link_at_the_caret(0));
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("不是网页"), "got {said}");
}

#[test]
fn the_parts_the_server_says_can_be_folded_are_arrows_too() {
    let mut app = app_with_body("fn one() {\n    one();\n}\n");
    let buffer = app.panes[0].editor.buffer();
    assert!(buffer.line_count() >= 3);
    app.panes[0].server_folds = vec![(0, 2)];
    app.add_the_server_folds(0);

    assert!(
        app.panes[0]
            .foldables
            .iter()
            .any(|foldable| foldable.line == 0 && foldable.end_line == 2),
        "the region the server gave is foldable: {:?}",
        app.panes[0].foldables
    );

    // The same region twice is one region.
    app.add_the_server_folds(0);
    let count = app.panes[0].foldables
        .iter()
        .filter(|foldable| foldable.line == 0 && foldable.end_line == 2)
        .count();
    assert_eq!(count, 1);
}

#[test]
fn the_selection_grows_through_the_parts_the_server_gave() {
    let mut app = app_with_body("fn one() {\n    one();\n}\n");
    let buffer = app.panes[0].editor.buffer();
    let word_start = lsp::position_of(buffer, 0);
    let word_end = lsp::position_of(buffer, 2);
    let whole_start = lsp::position_of(buffer, 0);
    let whole_end = lsp::position_of(buffer, buffer.len().0);
    let version = app.panes[0].editor.version();
    app.panes[0].selection_chain = Some((
        version,
        vec![
            codeweaver_lsp::protocol::Range {
                start: word_start,
                end: word_end,
            },
            codeweaver_lsp::protocol::Range {
                start: whole_start,
                end: whole_end,
            },
        ],
    ));
    app.editor_mut().select_range(TextOffset(0), TextOffset(1));

    app.grow_the_selection();

    let selection = app.panes[0].editor.selection().range(app.panes[0].editor.buffer());
    assert_eq!(
        (selection.start.0, selection.end.0),
        (0, 2),
        "the selection took the next part the server knows"
    );
}

#[test]
fn the_symbols_of_the_document_are_the_outline() {
    let directory = scratch_project("outline-of-the-document");
    let file = directory.join("main.rs");
    fs::write(&file, "fn first() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.language_state.outline_request = Some(OutlineRequest {
        uri: codeweaver_lsp::protocol::file_uri(&file),
        tab: None,
        panel: true,
    });

    let inner = codeweaver_lsp::protocol::DocumentSymbol {
        name: "inner".to_owned(),
        detail: None,
        kind: codeweaver_lsp::protocol::SymbolKind::Variable,
        range: the_first_line(),
        selection_range: the_first_line(),
        children: Vec::new(),
    };
    let outer = codeweaver_lsp::protocol::DocumentSymbol {
        name: "first".to_owned(),
        detail: None,
        kind: codeweaver_lsp::protocol::SymbolKind::Function,
        range: the_first_line(),
        selection_range: the_first_line(),
        children: vec![inner],
    };
    assert!(app.receive_the_document_symbols(Ok(vec![outer])));

    let panel = app.search_state.symbol_panel.as_ref().expect("the outline is open");
    let shown = panel.shown();
    assert_eq!(shown.len(), 2, "the symbol and the one inside it");
    assert_eq!(shown[0].name, "first");
    assert_eq!(shown[0].depth, 0);
    assert_eq!(shown[1].name, "inner");
    assert_eq!(shown[1].depth, 1, "the inner symbol is inside the other one");
}

#[test]
fn the_word_at_the_caret_is_the_word_around_it() {
    let buffer = codeweaver_text::Buffer::new("let alpha = alpha;\n");
    assert_eq!(lsp::the_word_at(&buffer, 0), Some(0..3), "the word at the start");
    assert_eq!(lsp::the_word_at(&buffer, 5), Some(4..9), "the word after it");
    assert_eq!(
        lsp::the_word_at(&buffer, 6),
        Some(4..9),
        "the caret is in the middle of the word"
    );
    assert_eq!(
        lsp::the_word_at(&buffer, 10),
        None,
        "there is no word at the space"
    );
}

#[test]
fn the_places_the_server_lit_up_light_up_the_word() {
    let directory = scratch_project("highlight-of-the-word");
    let file = directory.join("main.rs");
    fs::write(&file, "let alpha = alpha;\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.pane_mut()
        .editor
        .select_range(TextOffset(5), TextOffset(5));
    let uri = codeweaver_lsp::protocol::file_uri(&file);
    app.language_state.highlight_request = Some((uri, 4..9));

    let answer = Ok(vec![codeweaver_lsp::protocol::DocumentHighlight {
        range: codeweaver_lsp::protocol::Range {
            start: codeweaver_lsp::protocol::Position::new(0, 4),
            end: codeweaver_lsp::protocol::Position::new(0, 9),
        },
        kind: Some(codeweaver_lsp::protocol::DocumentHighlightKind::Text),
    }]);
    assert!(app.receive_the_highlights(answer));
    let pane = &app.panes[front_tab(&app.groups)];
    assert_eq!(pane.occurrences, vec![4..9], "the word is lit up");
}

#[test]
fn the_symbols_of_the_workspace_go_into_the_panel() {
    let directory = scratch_project("symbols-of-the-workspace");
    let file = directory.join("main.rs");
    fs::write(&file, "fn first() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.search_state.symbol_panel = Some(SymbolPanel::from_the_server(vec![directory.clone()]));
    app.language_state.workspace_symbol_request = Some("first".to_owned());
    app.language_state.workspace_symbol_asked = Some("first".to_owned());

    let answer = Ok(vec![codeweaver_lsp::protocol::SymbolInformation {
        name: "first".to_owned(),
        kind: codeweaver_lsp::protocol::SymbolKind::Function,
        location: codeweaver_lsp::protocol::Location {
            uri: codeweaver_lsp::protocol::file_uri(&file),
            range: the_first_line(),
        },
        container_name: None,
    }]);
    assert!(app.receive_the_workspace_symbols(answer));

    let panel = app.search_state.symbol_panel.as_ref().expect("the panel is open");
    let shown = panel.shown();
    assert_eq!(shown.len(), 1, "the symbol the server found");
    assert_eq!(shown[0].name, "first");
    assert_eq!(shown[0].line, 1);
}

#[test]
fn the_symbols_of_a_workspace_are_all_in_the_panel() {
    let (directory, file) = a_workspace_file("symbol-in-a-workspace");
    fs::write(directory.join("first").join("one.rs"), "fn from_one() {}\n").unwrap();
    fs::write(directory.join("second").join("two.rs"), "fn from_two() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.run_named_command("workspace.gotoSymbol");
    wait_for_the_symbols(&mut app);
    let panel = app.search_state.symbol_panel.as_ref().expect("the panel is open");
    let names: Vec<&str> = panel
        .shown()
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert!(names.contains(&"from_one"), "the first root is in it: {names:?}");
    assert!(names.contains(&"from_two"), "the second root is in it: {names:?}");
}

#[test]
fn a_breakpoint_follows_the_line_that_was_added_above_it() {
    let directory = scratch_dir("breakpoint-follows");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\ntwo\nthree\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    let uri = app.uri_of_the_open_file().expect("the file has an address");
    // The caret is on the third line.
    app.pane_mut().editor.set_carets(&[TextOffset(8)]);
    app.toggle_breakpoint();
    assert_eq!(app.debug_state.breakpoints.lines_of(&uri), vec![3]);

    // A line is put above the breakpoint.
    app.pane_mut().editor.set_carets(&[TextOffset(0)]);
    app.pane_mut()
        .editor
        .insert("zero\n")
        .expect("the text fits");
    app.follow_the_breakpoints();

    assert_eq!(
        app.debug_state.breakpoints.lines_of(&uri),
        vec![4],
        "the breakpoint is on the line the text is on now"
    );
}

#[test]
fn the_condition_key_asks_for_the_condition_of_the_breakpoint() {
    let mut app = app_with_file("breakpoint-condition");
    let uri = app.uri_of_the_open_file().expect("the file has an address");
    app.toggle_breakpoint();
    assert_eq!(app.debug_state.breakpoints.lines_of(&uri), vec![1]);

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.handle_breakpoint_box_key(&named(NamedKey::F9), None));
    assert!(
        app.debug_state.breakpoint_box.is_some(),
        "the box that asks for the condition is open"
    );
    assert_eq!(app.debug_state.breakpoint_box_line, Some(1));
}

#[test]
fn a_condition_that_is_written_is_remembered() {
    let mut app = app_with_file("breakpoint-condition-written");
    let uri = app.uri_of_the_open_file().expect("the file has an address");
    app.toggle_breakpoint();

    app.modifiers = ModifiersState::CONTROL;
    app.handle_breakpoint_box_key(&named(NamedKey::F9), None);
    app.modifiers = ModifiersState::default();
    for letter in ["c", ">", "3"] {
        app.handle_breakpoint_box_key(&character(letter), Some(letter));
    }
    app.handle_breakpoint_box_key(&named(NamedKey::Enter), None);

    assert_eq!(app.debug_state.breakpoints.condition_of(&uri, 1), Some("c>3"));
    assert!(
        app.debug_state.breakpoint_box.is_none(),
        "the box is closed"
    );
}

#[test]
fn an_empty_condition_takes_the_condition_away() {
    let mut app = app_with_file("breakpoint-condition-empty");
    let uri = app.uri_of_the_open_file().expect("the file has an address");
    app.toggle_breakpoint();
    app.debug_state.breakpoints.set_condition(&uri, 1, Some("c>3"));

    // The box opens with the condition that is there.
    app.modifiers = ModifiersState::CONTROL;
    app.handle_breakpoint_box_key(&named(NamedKey::F9), None);
    app.modifiers = ModifiersState::default();
    let box_ = app.debug_state.breakpoint_box.as_ref().expect("the box is there");
    assert_eq!(box_.text(), "c>3");

    // The condition is taken away by erasing it and confirming.
    for _ in 0..3 {
        app.handle_breakpoint_box_key(&named(NamedKey::Backspace), None);
    }
    app.handle_breakpoint_box_key(&named(NamedKey::Enter), None);
    assert_eq!(app.debug_state.breakpoints.condition_of(&uri, 1), None);
    assert_eq!(
        app.debug_state.breakpoints.lines_of(&uri),
        vec![1],
        "the breakpoint is still there"
    );
}

#[test]
fn a_line_without_a_breakpoint_has_no_condition_to_ask_for() {
    let mut app = app_with_file("breakpoint-condition-none");
    app.modifiers = ModifiersState::CONTROL;
    app.handle_breakpoint_box_key(&named(NamedKey::F9), None);

    assert!(
        app.debug_state.breakpoint_box.is_none(),
        "there is no box to open"
    );
    assert!(
        app.status
            .as_deref()
            .is_some_and(|status| status.contains("还没有断点")),
        "the editor has to say why: {:?}",
        app.status
    );
}

#[test]
fn the_shift_of_the_key_asks_for_the_hit_condition() {
    let mut app = app_with_file("breakpoint-hit-condition");
    let uri = app.uri_of_the_open_file().expect("the file has an address");
    app.toggle_breakpoint();

    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.handle_breakpoint_box_key(&named(NamedKey::F9), None));
    assert!(
        app.debug_state.breakpoint_box.is_some(),
        "the box that asks for the hit condition is open"
    );
    assert_eq!(app.debug_state.breakpoint_box_line, Some(1));
    assert_eq!(app.debug_state.breakpoint_question, BreakpointQuestion::HitCondition);
    assert!(
        app.status
            .as_deref()
            .is_some_and(|status| status.contains("第几次命中才停")),
        "the editor has to say what it is asking: {:?}",
        app.status
    );
    let _ = uri;
}

#[test]
fn a_hit_condition_that_is_written_is_remembered() {
    let mut app = app_with_file("breakpoint-hit-condition-written");
    let uri = app.uri_of_the_open_file().expect("the file has an address");
    app.toggle_breakpoint();

    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_breakpoint_box_key(&named(NamedKey::F9), None);
    app.modifiers = ModifiersState::default();
    app.handle_breakpoint_box_key(&character("3"), Some("3"));
    app.handle_breakpoint_box_key(&named(NamedKey::Enter), None);

    assert_eq!(
        app.debug_state.breakpoints.hit_condition_of(&uri, 1),
        Some("3"),
        "the third hit is the one that stops the program"
    );
    assert!(app.debug_state.breakpoint_box.is_none(), "the box is closed");
}

#[test]
fn the_condition_and_the_hit_condition_do_not_take_each_other_away() {
    let mut app = app_with_file("breakpoint-condition-and-hit");
    let uri = app.uri_of_the_open_file().expect("the file has an address");
    app.toggle_breakpoint();

    // The condition is written.
    app.modifiers = ModifiersState::CONTROL;
    app.handle_breakpoint_box_key(&named(NamedKey::F9), None);
    app.modifiers = ModifiersState::default();
    app.handle_breakpoint_box_key(&character("c"), Some("c"));
    app.handle_breakpoint_box_key(&named(NamedKey::Enter), None);

    // The hit condition is written too.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_breakpoint_box_key(&named(NamedKey::F9), None);
    app.modifiers = ModifiersState::default();
    app.handle_breakpoint_box_key(&character("3"), Some("3"));
    app.handle_breakpoint_box_key(&named(NamedKey::Enter), None);

    assert_eq!(app.debug_state.breakpoints.condition_of(&uri, 1), Some("c"));
    assert_eq!(app.debug_state.breakpoints.hit_condition_of(&uri, 1), Some("3"));
}

#[test]
fn the_side_bar_says_how_many_times_the_breakpoint_was_hit() {
    let mut app = app_with_file("breakpoint-hit-count");
    let uri = app.uri_of_the_open_file().expect("the file has an address");
    app.toggle_breakpoint();
    app.debug_state.breakpoints.set_hit_count(&uri, 1, 3);
    app.layout_state.sidebar.section = Section::Builtin(activity_bar::Activity::Debug);

    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 600.0));
    let row = rows
        .iter()
        .find(|row| row.title.contains("第 1 行"))
        .expect("the breakpoint is in the list");
    assert!(
        row.detail.contains("命中 3 次"),
        "the count is said: {}",
        row.detail
    );
}

#[test]
fn the_breakpoint_in_the_margin_says_how_many_times_it_was_hit() {
    let mut app = app_with_file("breakpoint-hit-mark");
    let uri = app.uri_of_the_open_file().expect("the file has an address");
    app.toggle_breakpoint();
    app.debug_state.breakpoints.set_hit_count(&uri, 1, 3);

    let marks = app.breakpoint_marks_of(&uri);
    assert_eq!(marks.len(), 1);
    assert_eq!(
        marks[0].hit_count,
        Some(3),
        "the margin says how many times the breakpoint was hit"
    );
}

#[test]
fn without_a_debug_session_there_is_nothing_to_evaluate() {
    let mut app = app_with_file("debug-expression-none");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.handle_debug_expression_key(&character("e"), None));
    assert!(
        app.debug_state.debug_expression.is_none(),
        "there is no box to open"
    );
    assert!(
        app.status
            .as_deref()
            .is_some_and(|status| status.contains("没有调试会话")),
        "the editor has to say why: {:?}",
        app.status
    );
}

#[test]
fn an_empty_expression_is_not_asked_about() {
    let mut app = app_with_file("debug-expression-empty");
    app.evaluate_the_expression("   ");
    assert!(
        app.status
            .as_deref()
            .is_some_and(|status| status.contains("不能是空的")),
        "the editor has to say why: {:?}",
        app.status
    );
}

#[test]
fn the_expression_box_takes_the_keys_that_are_typed() {
    let mut app = app_with_file("debug-expression-typed");
    app.debug_state.debug_expression = Some(CommandBox::titled("求值"));

    for letter in ["c", "o", "u", "n", "t"] {
        assert!(app.handle_debug_expression_key(&character(letter), Some(letter)));
    }
    let box_ = app.debug_state.debug_expression.as_ref().expect("the box is there");
    assert_eq!(box_.text(), "count");

    // The box closes when the expression is asked about.
    app.handle_debug_expression_key(&named(NamedKey::Enter), None);
    assert!(app.debug_state.debug_expression.is_none(), "the box is closed");
    assert!(
        app.status
            .as_deref()
            .is_some_and(|status| status.contains("没有调试会话")),
        "the editor has to say why it cannot ask: {:?}",
        app.status
    );
}

#[test]
fn a_bulk_edit_can_be_made_again_after_it_was_taken_back() {
    let directory = scratch_project("search-replaces-redo");
    let file = directory.join("notes.txt");
    fs::write(&file, "the needle is here\n").unwrap();
    let other = directory.join("other.txt");
    fs::write(&other, "a needle here\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_search_key(&character("h"), None);
    app.modifiers = ModifiersState::default();
    for letter in ["n", "e", "e", "d", "l", "e"] {
        app.handle_search_key(&character(letter), Some(letter));
    }
    app.handle_search_key(&named(NamedKey::Enter), None);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while app.search_state.search
        .as_ref()
        .is_some_and(|panel| panel.is_running())
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the search did not finish"
        );
        app.pump_search();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.handle_search_key(&named(NamedKey::Tab), None);
    for letter in ["p", "i", "n"] {
        app.handle_search_key(&character(letter), Some(letter));
    }
    app.handle_search_key(&named(NamedKey::Enter), None);
    assert!(app.search_state.replace_review.is_some());
    for _ in 0..3 {
        app.handle_search_key(&named(NamedKey::Enter), None);
    }
    assert!(app.search_state.replace_review.is_none());
    assert_eq!(app.editor().text(), "the pin is here\n");

    // The change goes back, and it is made again.
    app.undo_the_last_change().expect("the change can be taken back");
    assert_eq!(app.editor().text(), "the needle is here\n");
    app.redo_the_last_change().expect("the change can be made again");
    assert_eq!(
        app.editor().text(),
        "the pin is here\n",
        "the change is in the buffer again"
    );
    assert_eq!(
        fs::read_to_string(&other).unwrap(),
        "a pin here\n",
        "the file on disk was changed again"
    );
}

#[test]
fn two_windows_keep_their_own_documents() {
    let directory = scratch_dir("two-windows");
    let file = directory.join("notes.txt");
    fs::write(&file, "the text\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The first window has the document that was opened in it.
    app.front_window = Some(0);
    // A second window is made. It starts empty.
    app.windows.push(WindowEntry {
        id: WindowId::dummy(),
        handle: None,
        renderer: None,
        state: WindowState::default(),
    });
    app.windows.push(WindowEntry {
        id: WindowId::dummy(),
        handle: None,
        renderer: None,
        state: WindowState::default(),
    });

    // The second window comes to the front: it has nothing, and the
    // first window keeps its document.
    app.bring_the_window_to_the_front(1);
    assert!(app.panes.is_empty(), "the second window starts empty");
    assert_eq!(
        app.windows[0].state.panes.len(),
        1,
        "the first window keeps its document"
    );

    // The first window comes back: its document is there again.
    app.bring_the_window_to_the_front(0);
    assert_eq!(app.panes.len(), 1, "the first window has its document back");
    assert!(
        app.windows[1].state.panes.is_empty(),
        "the second window is still empty"
    );
}

#[test]
fn the_text_is_replaced_in_the_files_that_were_found() {
    let directory = scratch_project("search-replaces");
    let file = directory.join("notes.txt");
    fs::write(&file, "the needle is here\nand the needle is there\n").unwrap();
    let other = directory.join("other.txt");
    fs::write(&other, "a needle here\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The panel is opened to find and to replace.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_search_key(&character("h"), None);
    app.modifiers = ModifiersState::default();
    for letter in ["n", "e", "e", "d", "l", "e"] {
        app.handle_search_key(&character(letter), Some(letter));
    }
    app.handle_search_key(&named(NamedKey::Enter), None);

    // The search runs on a thread of its own: the answer comes later.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while app.search_state.search
        .as_ref()
        .is_some_and(|panel| panel.is_running())
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the search did not finish"
        );
        app.pump_search();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let hits = app.search_state.search
        .as_ref()
        .expect("the panel is open")
        .hits()
        .to_vec();
    // The text is in two files, and in three places: the file that is
    // open holds it twice.
    let files: std::collections::HashSet<_> = hits.iter().map(|hit| &hit.path).collect();
    assert_eq!(files.len(), 2, "the text is in two files");
    assert_eq!(hits.len(), 3, "the text is in three places");

    // The search is done: the focus is on the places that were found.
    // The tab key goes on to the replacement.
    app.handle_search_key(&named(NamedKey::Tab), None);
    for letter in ["p", "i", "n"] {
        app.handle_search_key(&character(letter), Some(letter));
    }
    app.handle_search_key(&named(NamedKey::Enter), None);
    assert!(app.search_state.replace_review.is_some());
    assert_eq!(fs::read_to_string(&other).unwrap(), "a needle here\n");
    for _ in 0..4 {
        app.handle_search_key(&named(NamedKey::Enter), None);
    }
    assert!(app.search_state.replace_review.is_none());

    // The file that is open changes in its buffer.
    assert_eq!(
        app.editor().text(),
        "the pin is here\nand the pin is there\n"
    );
    // The file that is not open goes to disk.
    assert_eq!(
        fs::read_to_string(&other).unwrap(),
        "a pin here\n",
        "the file on disk was changed"
    );
    // One undo takes the whole change back: the file that is open and
    // the file on the disk. The change of both files is one change of
    // the workspace.
    app.undo_the_last_change().expect("the change can be taken back");
    assert_eq!(app.editor().text(), "the needle is here\nand the needle is there\n");
    assert_eq!(
        fs::read_to_string(&other).unwrap(),
        "a needle here\n",
        "the file on disk was taken back as well"
    );
}

#[test]
fn a_change_that_is_made_after_the_bulk_edit_is_taken_back_first() {
    let directory = scratch_project("search-replaces-in-order");
    let file = directory.join("notes.txt");
    fs::write(&file, "the needle is here\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_search_key(&character("h"), None);
    app.modifiers = ModifiersState::default();
    for letter in ["n", "e", "e", "d", "l", "e"] {
        app.handle_search_key(&character(letter), Some(letter));
    }
    app.handle_search_key(&named(NamedKey::Enter), None);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while app.search_state.search
        .as_ref()
        .is_some_and(|panel| panel.is_running())
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the search did not finish"
        );
        app.pump_search();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.handle_search_key(&named(NamedKey::Tab), None);
    for letter in ["p", "i", "n"] {
        app.handle_search_key(&character(letter), Some(letter));
    }
    app.handle_search_key(&named(NamedKey::Enter), None);
    assert!(app.search_state.replace_review.is_some());
    for _ in 0..2 {
        app.handle_search_key(&named(NamedKey::Enter), None);
    }
    assert!(app.search_state.replace_review.is_none());
    assert_eq!(app.editor().text(), "the pin is here\n");

    // The person changes the document after the bulk edit: that change
    // is newer, so it is the one that goes back.
    app.editor_mut().insert("!").expect("the text goes in");
    assert_eq!(app.editor().text(), "!the pin is here\n");
    app.undo_the_last_change().expect("the change can be taken back");
    assert_eq!(
        app.editor().text(),
        "the pin is here\n",
        "the change made afterwards went back first"
    );

    // The bulk edit is the newest one now: it goes back as a whole.
    app.undo_the_last_change().expect("the change can be taken back");
    assert_eq!(
        app.editor().text(),
        "the needle is here\n",
        "the bulk edit went back as one change"
    );
}

#[test]
fn only_the_files_of_the_kinds_that_are_wanted_are_replaced() {
    let directory = scratch_project("search-replaces-by-kind");
    let file = directory.join("main.rs");
    fs::write(&file, "the needle is here\n").unwrap();
    let other = directory.join("notes.txt");
    fs::write(&other, "a needle here\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    // The panel is opened to find and to replace.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_search_key(&character("h"), None);
    app.modifiers = ModifiersState::default();
    for letter in ["n", "e", "e", "d", "l", "e"] {
        app.handle_search_key(&character(letter), Some(letter));
    }
    app.handle_search_key(&named(NamedKey::Enter), None);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while app.search_state.search
        .as_ref()
        .is_some_and(|panel| panel.is_running())
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the search did not finish"
        );
        app.pump_search();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let hits = app.search_state.search
        .as_ref()
        .expect("the panel is open")
        .hits()
        .to_vec();
    assert_eq!(hits.len(), 2, "the text is in two files");

    // Only the Rust files are wanted: the other file is taken out of the
    // list of the places that are found.
    app.modifiers = ModifiersState::ALT;
    app.handle_search_key(&character("t"), None);
    app.modifiers = ModifiersState::default();
    for letter in ["r", "s"] {
        app.handle_search_key(&character(letter), Some(letter));
    }
    let hits = app.search_state.search
        .as_ref()
        .expect("the panel is open")
        .hits()
        .to_vec();
    assert_eq!(hits.len(), 1, "only the Rust file is left");
    assert_eq!(hits[0].path, file);

    // The replacement is written and confirmed: the file that is not of
    // the kind that is wanted is left alone.
    app.handle_search_key(&named(NamedKey::Tab), None);
    app.handle_search_key(&named(NamedKey::Tab), None);
    app.handle_search_key(&named(NamedKey::Tab), None);
    for letter in ["p", "i", "n"] {
        app.handle_search_key(&character(letter), Some(letter));
    }
    app.handle_search_key(&named(NamedKey::Enter), None);
    assert!(app.search_state.replace_review.is_some(), "the replacement is shown first");
    for _ in 0..4 {
        app.handle_search_key(&named(NamedKey::Enter), None);
    }
    assert!(app.search_state.replace_review.is_none());
    assert_eq!(
        app.editor().text(),
        "the pin is here\n",
        "the file that was wanted is changed"
    );
    assert_eq!(
        fs::read_to_string(&other).unwrap(),
        "a needle here\n",
        "the file of another kind is left alone"
    );
}

#[test]
fn a_file_that_does_not_hold_the_text_any_more_is_not_changed() {
    let directory = scratch_project("search-replaces-changed");
    let file = directory.join("notes.txt");
    fs::write(&file, "the needle is here\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The search finds the text.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_search_key(&character("f"), None);
    app.modifiers = ModifiersState::default();
    for letter in ["n", "e", "e", "d", "l", "e"] {
        app.handle_search_key(&character(letter), Some(letter));
    }
    app.handle_search_key(&named(NamedKey::Enter), None);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while app.search_state.search
        .as_ref()
        .is_some_and(|panel| panel.is_running())
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the search did not finish"
        );
        app.pump_search();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    // The file changes after the search: it does not hold the text any
    // more, and the replacement leaves it alone rather than change it in
    // the wrong place.
    let panel = app.search_state.search.take().expect("the panel is open");
    app.begin_replace_review(&panel, "needle", "pin");
    assert!(app.search_state.replace_review.is_some());
    app.editor_mut().load_text("something else\n");
    app.handle_replace_review(&named(NamedKey::Enter));
    app.handle_replace_review(&named(NamedKey::Enter));
    assert!(app.status.as_deref().is_some_and(|status| status.contains("跳过 1")));
    assert_eq!(app.editor().text(), "something else\n");
}

#[test]
fn the_place_of_a_breakpoint_is_released_when_it_is_taken_away() {
    let directory = scratch_dir("breakpoint-released");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\ntwo\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.pane_mut().editor.set_carets(&[TextOffset(4)]);
    app.toggle_breakpoint();
    let with = app.pane_mut().editor.buffer().anchor_count();

    app.toggle_breakpoint();
    let without = app.pane_mut().editor.buffer().anchor_count();

    assert_eq!(
        without + 1,
        with,
        "the place of the breakpoint was let go"
    );
}

#[test]
fn the_breakpoints_of_a_file_that_is_opened_again_follow_the_text() {
    let directory = scratch_dir("breakpoint-reopened");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\ntwo\nthree\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    let uri = app.uri_of_the_open_file().expect("the file has an address");
    app.pane_mut().editor.set_carets(&[TextOffset(8)]);
    app.toggle_breakpoint();

    // The file is closed and opened again: the places of the breakpoints
    // died with the buffer of the closed file.
    app.close_tab(0);
    app.open_file(&file);
    assert_eq!(app.debug_state.breakpoints.lines_of(&uri), vec![3]);

    // A line is put above the breakpoint.
    app.pane_mut().editor.set_carets(&[TextOffset(0)]);
    app.pane_mut()
        .editor
        .insert("zero\n")
        .expect("the text fits");
    app.follow_the_breakpoints();

    assert_eq!(app.debug_state.breakpoints.lines_of(&uri), vec![4]);
}

/// An application with a file that is open.
fn app_with_file(name: &str) -> NativeApplication {
    let directory = scratch_dir(name);
    let file = directory.join("notes.txt");
    fs::write(&file, "one\ntwo\n").unwrap();
    NativeApplication::new(Some(file)).expect("the application starts")
}

/// An application with a file that has the same word on two lines.
///
/// The word cursor needs a word that appears more than once: the first
/// line and the third one have "alpha" in them.
fn app_with_the_same_word(name: &str) -> NativeApplication {
    let directory = scratch_dir(name);
    let file = directory.join("main.rs");
    fs::write(&file, "alpha one\nbeta two\nalpha three\n").unwrap();
    NativeApplication::new(Some(file)).expect("the application starts")
}

#[test]
fn the_caret_is_at_the_start_of_a_file_that_is_opened() {
    let mut app = app_with_the_same_word("word-cursor-caret");
    assert_eq!(
        app.pane_mut().editor.caret(),
        TextOffset(0),
        "the caret is at the start of the document"
    );
}

#[test]
fn the_word_cursor_takes_the_word_under_the_caret_of_a_file_that_is_opened() {
    let mut app = app_with_the_same_word("word-cursor-first");
    assert!(app.add_the_next_word(), "the word is taken");
    assert_eq!(
        app.pane_mut().editor.selection_ranges(),
        vec![TextOffset(0)..TextOffset(5)],
        "the first word of the first line is selected"
    );
}

#[test]
fn the_word_cursor_of_a_file_that_is_opened_reaches_the_third_line() {
    let mut app = app_with_the_same_word("word-cursor-second");
    app.add_the_next_word();
    assert!(app.add_the_next_word(), "the next place is taken");
    let ranges = app.pane_mut().editor.selection_ranges();
    assert_eq!(ranges.len(), 2, "two places are selected");
    assert!(
        ranges.contains(&(TextOffset(19)..TextOffset(24))),
        "the word of the third line is one of them: {ranges:?}"
    );
}

#[test]
fn the_terminal_key_opens_the_terminal() {
    let mut app = app_with_file("terminal-opens");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.handle_terminal_key(&character("t"), None));
    assert!(!app.tasks_state.terminals.is_empty(), "the terminal is there");
    assert!(app.tasks_state.terminal_has_focus, "the terminal has the keyboard");
    assert_eq!(app.visible_bottom_tab(), Some(BottomTab::Terminal));
}

#[test]
fn a_second_terminal_does_not_take_the_first_one_away() {
    let mut app = app_with_file("terminal-two");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_terminal_key(&character("t"), None);
    app.modifiers = ModifiersState::default();
    assert_eq!(app.tasks_state.terminals.len(), 1);

    app.new_terminal();
    assert_eq!(
        app.tasks_state.terminals.len(),
        2,
        "the terminal that was running is still there"
    );
    assert_eq!(app.tasks_state.active_terminal, 1, "the new one is shown");
    // Each terminal keeps its own number, so that the person can tell
    // them apart in the row above the screen.
    let numbers: Vec<usize> = app
        .tasks_state
        .terminals
        .iter()
        .map(|session| session.number)
        .collect();
    assert_eq!(numbers, vec![1, 2]);
}

#[test]
fn the_row_of_the_terminals_says_how_many_of_them_there_are() {
    let mut app = app_with_file("terminal-row");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_terminal_key(&character("t"), None);
    app.modifiers = ModifiersState::default();
    app.new_terminal();
    app.pump_terminal();
    assert_eq!(app.tasks_state.terminal_tabs.len(), 2);
    assert_eq!(app.tasks_state.terminal_tabs[1].number, 2);
}

#[test]
fn closing_a_terminal_leaves_the_others_alone() {
    let mut app = app_with_file("terminal-close");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_terminal_key(&character("t"), None);
    app.modifiers = ModifiersState::default();
    app.new_terminal();
    assert_eq!(app.tasks_state.terminals.len(), 2);

    app.close_terminal();
    assert_eq!(app.tasks_state.terminals.len(), 1, "only the one that was shown is gone");
    assert_eq!(app.tasks_state.active_terminal, 0, "the one that is left is shown");
}

#[test]
fn the_profiles_of_the_settings_are_the_shells_the_terminal_starts_with() {
    let mut app = app_with_file("terminal-profiles");
    let platform = terminal_profiles::Platform::the_machine();
    let path = scratch_dir("terminal-profiles").join("settings.json");
    let text = format!(
        "{{ \"{}\": {{ \"My Shell\": {{ \"path\": \"bash.exe\", \"args\": [\"-l\"] }} }}, \"{}\": \"My Shell\" }}",
        platform.the_profiles_key(),
        platform.the_default_key()
    );
    fs::write(&path, text).expect("the settings are written");
    app.settings_state.user_settings = UserSettings::read(Some(path));

    let profiles = app.the_terminal_profiles();
    let mine = profiles.the_one_named("My Shell").expect("the profile is there");
    assert_eq!(mine.path, PathBuf::from("bash.exe"));
    assert_eq!(mine.args, vec!["-l".to_owned()]);
    assert_eq!(
        profiles.the_default_one().map(|profile| profile.name.as_str()),
        Some("My Shell")
    );
}

#[test]
fn the_default_profile_is_written_into_the_settings() {
    let mut app = app_with_file("terminal-profile-write");
    let path = scratch_dir("terminal-profile-write").join("settings.json");
    fs::write(&path, "{}").expect("the settings are written");
    app.settings_state.user_settings = UserSettings::read(Some(path));

    app.remember_the_default_profile("My Shell");
    let key = terminal_profiles::Platform::the_machine().the_default_key();
    assert_eq!(
        app.settings_state.user_settings.text(&key),
        Some("My Shell"),
        "the name of the profile is in the settings"
    );
}

#[test]
fn what_is_typed_goes_into_the_terminal_and_not_into_the_document() {
    let mut app = app_with_file("terminal-types");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_terminal_key(&character("t"), None);
    app.modifiers = ModifiersState::default();

    assert!(app.handle_terminal_key(&character("e"), Some("e")));
    assert_eq!(
        app.editor().text(),
        "one\ntwo\n",
        "the letter did not go into the document"
    );
}

#[test]
fn the_escape_key_gives_the_keyboard_back_to_the_document() {
    let mut app = app_with_file("terminal-escape");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_terminal_key(&character("t"), None);
    app.modifiers = ModifiersState::default();

    assert!(app.handle_terminal_key(&named(NamedKey::Escape), None));
    assert!(
        !app.tasks_state.terminal_has_focus,
        "the keyboard is the document's again"
    );
    assert!(
        !app.tasks_state.terminals.is_empty(),
        "the terminal is still there: the shell goes on"
    );

    // What is typed now goes into the document. The terminal lets the key
    // go: what the document does with it is the window's business, so
    // what the terminal is asked for is that it does not take the key.
    assert!(!app.handle_terminal_key(&character("x"), Some("x")));
    assert_eq!(
        app.editor().text(),
        "one\ntwo\n",
        "the terminal did not put the letter into the document either"
    );
}

#[test]
fn the_space_bar_goes_into_the_terminal_and_not_into_the_document() {
    let mut app = app_with_file("terminal-space");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_terminal_key(&character("t"), None);
    app.modifiers = ModifiersState::default();

    // The window system names the space bar instead of making it a
    // character: without this the space falls through to the document,
    // and no command can have an argument.
    assert!(app.handle_terminal_key(&named(NamedKey::Space), None));
    assert_eq!(
        app.editor().text(),
        "one\ntwo\n",
        "the space did not go into the document"
    );
}

#[test]
fn the_terminal_key_takes_the_keyboard_back() {
    let mut app = app_with_file("terminal-back");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_terminal_key(&character("t"), None);
    app.modifiers = ModifiersState::default();
    app.handle_terminal_key(&named(NamedKey::Escape), None);
    assert!(!app.tasks_state.terminal_has_focus);

    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.handle_terminal_key(&character("t"), None));
    assert!(app.tasks_state.terminal_has_focus, "the keyboard is in the terminal again");
    app.modifiers = ModifiersState::default();
    assert!(app.handle_terminal_key(&character("e"), Some("e")));
}

#[test]
fn a_task_and_the_terminal_keep_independent_output() {
    let mut app = app_with_file("terminal-task");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_terminal_key(&character("t"), None);

    app.run_command("cmd /c echo task-output");
    assert_eq!(app.visible_bottom_tab(), Some(BottomTab::Output));
    assert!(app.tasks_state.task.is_some());
    assert!(!app.tasks_state.terminals.is_empty());
    assert!(!app.tasks_state.terminal_has_focus);
    app.open_terminal();
    assert_eq!(app.visible_bottom_tab(), Some(BottomTab::Terminal));
    assert!(app.tasks_state.terminal_has_focus);
    app.hide_bottom_panel();
    assert!(!app.tasks_state.terminals.is_empty());
    assert!(app.tasks_state.task.is_some());
}

#[test]
fn the_terminal_gives_the_keyboard_up_when_a_shortcut_is_pressed() {
    let mut app = app_with_file("terminal-shortcut");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_terminal_key(&character("t"), None);
    app.modifiers = ModifiersState::default();

    // Ctrl and a letter: the shortcut belongs to the editor.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(!app.handle_terminal_key(&character("f"), Some("f")));
    assert!(
        !app.tasks_state.terminal_has_focus,
        "the keyboard is the editor's again, so what is typed goes where the shortcut opened"
    );
}

#[test]
fn the_enter_key_sends_the_line_to_the_shell() {
    let mut app = app_with_file("terminal-sends");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_terminal_key(&character("t"), None);
    app.modifiers = ModifiersState::default();
    for letter in ["e", "c", "h", "o"] {
        app.handle_terminal_key(&character(letter), Some(letter));
    }
    // The window system names the space bar: without it the command
    // could not have an argument.
    app.handle_terminal_key(&named(NamedKey::Space), None);
    for letter in ["h", "e", "l", "l", "o"] {
        app.handle_terminal_key(&character(letter), Some(letter));
    }
    app.handle_terminal_key(&named(NamedKey::Enter), None);

    // The shell says it on a thread of its own.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let output = app
            .the_active_terminal_mut()
            .expect("the shell is running")
            .terminal
            .output();
        if output.lines.iter().any(|line| line.contains("hello")) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the shell did not say it: {:?}",
            output.lines
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    app.write_terminal_input("echo pty-final-line\rexit\r");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.pump_terminal();
        let state = app
            .the_active_terminal()
            .map(|session| session.output.state.clone());
        if matches!(state, Some(TaskState::Finished(_))) {
            break;
        }
        assert!(Instant::now() < deadline, "the PTY did not drain after the shell exited");
        std::thread::sleep(Duration::from_millis(20));
    }
    let session = app
        .the_active_terminal()
        .expect("the terminal keeps its screen when the shell is gone");
    assert_eq!(session.output.state, TaskState::Finished(0));
    assert!(session.output.lines.iter().any(|line| line.contains("pty-final-line")));
}

#[test]
fn opening_a_second_file_gives_a_second_tab() {
    let directory = scratch_dir("tabs");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    assert_eq!(app.tabs_state.tabs.len(), 1);

    assert!(app.open_file(&second));

    assert_eq!(app.tabs_state.tabs.len(), 2, "the second file has its own tab");
    assert_eq!(app.panes.len(), 2, "every tab has its own buffer");
    assert_eq!(front_tab(&app.groups), 1, "the file that was opened is in front");
    assert_eq!(app.editor().text(), "two\n");
    assert_eq!(
        app.tabs_state.tabs.tabs()[0].title,
        "first.txt",
        "the tab shows the name of the file"
    );
}

#[test]
fn a_file_that_is_already_open_comes_to_the_front_instead() {
    let directory = scratch_dir("tabs-same");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    app.open_file(&second);
    assert_eq!(front_tab(&app.groups), 1);

    // The first file is opened again.
    assert!(app.open_file(&first));

    assert_eq!(app.tabs_state.tabs.len(), 2, "the file is not opened twice");
    assert_eq!(app.panes.len(), 2, "and it does not get a second buffer");
    assert_eq!(front_tab(&app.groups), 0, "the tab that was there comes to the front");
}

#[test]
fn closing_a_tab_brings_another_one_to_the_front() {
    let directory = scratch_dir("tabs-close");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    app.open_file(&second);

    app.close_tab(1);

    assert_eq!(app.tabs_state.tabs.len(), 1);
    assert_eq!(app.panes.len(), 1);
    assert_eq!(front_tab(&app.groups), 0);
    assert_eq!(app.editor().text(), "one\n");
}

#[test]
fn closing_the_last_tab_leaves_an_empty_editor() {
    let directory = scratch_dir("tabs-last");
    let only = directory.join("only.txt");
    fs::write(&only, "one\n").unwrap();

    let mut app = NativeApplication::new(Some(only)).expect("the application starts");
    app.close_tab(0);

    assert_eq!(app.tabs_state.tabs.len(), 1, "there is always a tab to type into");
    assert_eq!(app.panes.len(), 1);
    assert_eq!(app.editor().text(), "");
}

#[test]
fn an_edit_marks_the_tab_as_changed() {
    let directory = scratch_dir("dirty");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();

    assert!(app.tabs_state.tabs.tabs()[0].dirty, "the tab has changes that are not on disk");

    app.save_tab(active_tab(&app));
    app.sync_dirty_flags();

    assert!(!app.tabs_state.tabs.tabs()[0].dirty, "a saved tab has no changes");
}

#[test]
fn the_file_is_written_by_the_editor_itself_after_the_delay() {
    let directory = scratch_dir("auto-save-delay");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.settings_state.auto_save_mode = auto_save::Mode::AfterDelay;
    app.settings_state.auto_save_delay = Duration::from_millis(0);
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();

    app.pump_auto_save();
    app.sync_dirty_flags();

    assert!(!app.tabs_state.tabs.tabs()[0].dirty, "the editor wrote the file by itself");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "edited original\n",
        "the file on disk has the text of the editor"
    );
}

#[test]
fn a_file_that_is_still_being_changed_is_not_written_yet() {
    let directory = scratch_dir("auto-save-waiting");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.settings_state.auto_save_mode = auto_save::Mode::AfterDelay;
    app.settings_state.auto_save_delay = Duration::from_secs(60);
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();

    app.pump_auto_save();
    app.sync_dirty_flags();

    assert!(app.tabs_state.tabs.tabs()[0].dirty, "the file is not written before the delay");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "original\n",
        "the file on disk still has the text it had"
    );
}

#[test]
fn the_file_is_written_when_the_keyboard_leaves_the_editor() {
    let directory = scratch_dir("auto-save-focus");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.settings_state.auto_save_mode = auto_save::Mode::OnFocusChange;
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();

    // The keyboard walks into the input of the agent.
    app.agent_state.agent_input_focused = true;
    app.pump_auto_save();
    app.sync_dirty_flags();

    assert!(!app.tabs_state.tabs.tabs()[0].dirty, "the file was written when the focus left");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "edited original\n",
        "the file on disk has the text of the editor"
    );
}

#[test]
fn nothing_is_written_when_the_automatic_save_is_off() {
    let directory = scratch_dir("auto-save-off");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.settings_state.auto_save_mode = auto_save::Mode::Off;
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();

    app.pump_auto_save();
    app.agent_state.agent_input_focused = true;
    app.pump_auto_save();
    app.sync_dirty_flags();

    assert!(
        app.tabs_state.tabs.tabs()[0].dirty,
        "the file waits for the person to save it"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "original\n");
}

#[test]
fn the_automatic_save_is_changed_in_the_page_and_remembered() {
    let directory = scratch_dir("auto-save-page");
    let file = directory.join("main.rs");
    fs::write(&file, "one\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.settings_state.settings_path = Some(directory.join("settings.json"));

    app.open_settings();
    let page = app.settings_state.settings_page.as_mut().expect("the page is open");
    let index = page
        .settings()
        .iter()
        .position(|setting| setting.id == settings::AUTO_SAVE)
        .expect("the automatic save is in the list");
    let row = page.row_of(index).expect("the setting is on the page");
    page.select(row);

    // The list of the choices opens, the next one is picked.
    app.handle_page_key(&named(NamedKey::Enter), None);
    app.handle_page_key(&named(NamedKey::ArrowDown), None);
    app.handle_page_key(&named(NamedKey::Enter), None);

    assert_eq!(
        app.settings_state.auto_save_mode,
        auto_save::Mode::AfterDelay,
        "the editor saves by itself after a pause"
    );
    let written = fs::read_to_string(directory.join("settings.json"))
        .expect("the setting is remembered in the file");
    assert!(
        written.contains("files.autoSave"),
        "the setting is written the way VS Code writes it, got {written}"
    );
}

#[test]
fn a_tab_that_has_no_file_is_not_written_by_itself() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.auto_save_mode = auto_save::Mode::AfterDelay;
    app.settings_state.auto_save_delay = Duration::from_millis(0);
    app.editor_mut().insert("written nowhere").unwrap();
    app.sync_dirty_flags();

    app.pump_auto_save();

    assert!(
        app.tabs_state.tabs.tabs()[0].dirty,
        "a tab that has no file behind it waits for the person"
    );
}

#[test]
fn the_work_that_is_not_saved_is_kept_in_a_backup() {
    let directory = scratch_dir("hot-exit-backup");
    let backups = directory.join("backups");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.set_hot_exit_folder(backups.clone());
    app.settings_state.hot_exit_mode = hot_exit::Mode::OnExit;
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();

    app.pump_hot_exit();

    let folder = app.the_folder_of_the_backups().expect("there is a folder");
    let written = hot_exit::read_all(&folder);
    assert_eq!(written.len(), 1, "the work is in a backup");
    assert_eq!(written[0].path, file);
    assert_eq!(written[0].text, "edited original\n");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "original\n",
        "the file on the disk is not touched"
    );
}

#[test]
fn nothing_is_kept_when_the_work_is_not_kept() {
    let directory = scratch_dir("hot-exit-off");
    let backups = directory.join("backups");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.set_hot_exit_folder(backups.clone());
    app.settings_state.hot_exit_mode = hot_exit::Mode::Off;
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();

    app.pump_hot_exit();

    assert!(
        hot_exit::read_all(&app.the_folder_of_the_backups().expect("there is a folder")).is_empty(),
        "nothing is kept when the person says nothing is kept"
    );
}

#[test]
fn the_work_that_was_not_saved_is_put_back_into_the_editor() {
    let directory = scratch_dir("hot-exit-restore");
    let backups = directory.join("backups");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();
    hot_exit::write(
        &hot_exit::folder_for(&backups, &[]),
        &file,
        "the work that was not saved\n",
        1,
    )
    .expect("the backup is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_hot_exit_folder(backups);
    app.settings_state.hot_exit_mode = hot_exit::Mode::OnExit;

    let restored = app.restore_the_hot_exit();

    assert_eq!(restored, 1, "the file that was worked on is back");
    assert_eq!(app.editor().text(), "the work that was not saved\n");
    assert!(
        app.tabs_state.tabs.tabs().iter().any(|tab| tab.dirty),
        "the file has changes that are not on the disk"
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "original\n",
        "the file on the disk is not touched"
    );
}

#[test]
fn the_work_of_one_project_is_not_put_back_in_another() {
    let directory = scratch_dir("hot-exit-project-isolation");
    let backups = directory.join("backups");
    let one = scratch_project("hot-exit-project-one");
    let other = scratch_project("hot-exit-project-two");
    let one_file = one.join("a.txt");
    let other_file = other.join("b.txt");
    fs::write(&one_file, "a\n").unwrap();
    fs::write(&other_file, "b\n").unwrap();

    // The work of the other project is kept in the other project's folder.
    let other_folder = hot_exit::folder_for(&backups, std::slice::from_ref(&other));
    hot_exit::write(&other_folder, &other_file, "the work of the other project\n", 1)
        .expect("the backup is written");

    // A window that opens the first project reads the first project's folder,
    // and only that one.
    let mut app = NativeApplication::new(Some(one_file.clone())).expect("the application starts");
    app.set_hot_exit_folder(backups.clone());
    app.settings_state.hot_exit_mode = hot_exit::Mode::OnExit;
    let one_folder = app.the_folder_of_the_backups().expect("there is a folder");
    assert_ne!(
        one_folder, other_folder,
        "the two projects keep their work in two folders"
    );
    assert_eq!(one_folder, hot_exit::folder_for(&backups, std::slice::from_ref(&one)));

    let restored = app.restore_the_hot_exit();

    assert_eq!(restored, 0, "the other project's work is not put back");
    assert_eq!(app.editor().text(), "a\n", "the file on the disk is what is open");
    assert!(
        other_folder.join(hot_exit::file_name_of(&other_file)).is_file(),
        "the other project's backup is still there"
    );
}

#[test]
fn a_backup_of_a_file_that_is_gone_is_not_put_back() {
    let directory = scratch_dir("hot-exit-gone");
    let backups = directory.join("backups");
    let gone = directory.join("gone.txt");
    hot_exit::write(
        &hot_exit::folder_for(&backups, &[]),
        &gone,
        "the work\n",
        1,
    )
    .expect("the backup is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_hot_exit_folder(backups);
    app.settings_state.hot_exit_mode = hot_exit::Mode::OnExit;

    let restored = app.restore_the_hot_exit();

    assert_eq!(restored, 0, "a file that is not there is not opened");
    assert_eq!(app.tabs_state.tabs.len(), 1, "there is always a tab to type into");
}

#[test]
fn a_file_that_was_changed_while_the_work_was_in_the_backup_is_said_out_loud() {
    let directory = scratch_dir("hot-exit-changed");
    let backups = directory.join("backups");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();
    // The backup was made when the file was last changed at the time one
    // — a file that was changed after that is a file that somebody else
    // had a hand in.
    fs::create_dir_all(hot_exit::folder_for(&backups, &[])).unwrap();
    let data = serde_json::to_vec(&serde_json::json!({
        "path": file.to_string_lossy().into_owned(),
        "text": "the work that was not saved\n",
        "at": 1,
        "mtime": 1,
    }))
    .unwrap();
    fs::write(
        hot_exit::folder_for(&backups, &[]).join(hot_exit::file_name_of(&file)),
        data,
    )
    .unwrap();

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_hot_exit_folder(backups);
    app.settings_state.hot_exit_mode = hot_exit::Mode::OnExit;

    app.restore_the_hot_exit();

    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("被改过"), "got {said}");
    assert_eq!(app.editor().text(), "the work that was not saved\n");
}

#[test]
fn a_saved_file_is_not_kept_anymore() {        let directory = scratch_dir("hot-exit-saved");
    let backups = directory.join("backups");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.set_hot_exit_folder(backups.clone());
    app.settings_state.hot_exit_mode = hot_exit::Mode::OnExit;
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();
    app.pump_hot_exit();
    let folder = app.the_folder_of_the_backups().expect("there is a folder");
    assert_eq!(
        hot_exit::read_all(&folder).len(),
        1,
        "the work is in a backup"
    );

    app.save_tab(active_tab(&app));

    assert!(
        hot_exit::read_all(&folder).is_empty(),
        "the work is on the disk now, so the backup is not needed"
    );
}

#[test]
fn only_the_edited_tab_is_marked_as_changed() {
    let directory = scratch_dir("dirty-one");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    app.open_file(&second);
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();

    assert!(!app.tabs_state.tabs.tabs()[0].dirty, "the other tab is untouched");
    assert!(app.tabs_state.tabs.tabs()[1].dirty, "the tab in front is changed");
}

#[test]
fn closing_a_tab_with_unsaved_changes_asks_first() {
    let directory = scratch_dir("close-ask");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();

    app.request_close(0);

    assert_eq!(
        app.panels_state.prompt,
        Some(Prompt::CloseDirty {
            tab: active_tab(&app)
        }),
        "the window has to ask before the work is thrown away"
    );
    assert_eq!(app.tabs_state.tabs.len(), 1, "the tab is still there");
}

#[test]
fn a_tab_without_changes_is_closed_without_a_question() {
    let directory = scratch_dir("close-quiet");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.request_close(0);

    assert!(app.panels_state.prompt.is_none(), "nothing to ask about");
    assert_eq!(app.tabs_state.tabs.len(), 1, "an empty editor takes its place");
}

#[test]
fn throwing_the_changes_away_closes_the_tab_and_leaves_the_file_alone() {
    let directory = scratch_dir("close-discard");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();
    app.request_close(0);

    assert!(app.handle_prompt_key(&character("d")));

    assert!(app.panels_state.prompt.is_none());
    assert_eq!(app.tabs_state.tabs.len(), 1, "the tab was closed");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "original\n",
        "the file on disk is untouched"
    );
}

#[test]
fn saving_the_changes_closes_the_tab_and_writes_the_file() {
    let directory = scratch_dir("close-save");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();
    app.request_close(0);

    assert!(app.handle_prompt_key(&character("s")));

    assert!(app.panels_state.prompt.is_none());
    assert_eq!(app.tabs_state.tabs.len(), 1, "the tab was closed");
    assert_eq!(fs::read_to_string(&file).unwrap(), "edited original\n");
}

#[test]
fn a_file_that_changed_on_disk_is_asked_about() {
    let directory = scratch_dir("changed-on-disk");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");

    // Somebody else writes the file. The text is longer, so the change
    // cannot be hidden by the clock's resolution.
    fs::write(&file, "somebody else wrote this\n").unwrap();

    assert!(app.poll_disk(), "the change is noticed");
    assert_eq!(
        app.panels_state.prompt,
        Some(Prompt::ChangedOnDisk {
            tab: active_tab(&app),
            removed: false
        })
    );
}

#[test]
fn a_file_that_is_asked_about_is_not_asked_about_twice() {
    let directory = scratch_dir("changed-once");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    fs::write(&file, "somebody else wrote this\n").unwrap();

    assert!(app.poll_disk());
    assert!(!app.poll_disk(), "the change was already reported");
}

#[test]
fn reloading_throws_the_changes_in_the_buffer_away() {
    let directory = scratch_dir("changed-reload");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.editor_mut().insert("mine ").unwrap();
    fs::write(&file, "somebody else wrote this\n").unwrap();
    app.poll_disk();

    assert!(app.handle_prompt_key(&character("r")));

    assert_eq!(
        app.editor().text(),
        "somebody else wrote this\n",
        "the file on disk is what the buffer holds now"
    );
}

#[test]
fn saving_over_a_change_writes_the_buffer_to_the_file() {
    let directory = scratch_dir("changed-save");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.editor_mut().insert("mine ").unwrap();
    fs::write(&file, "somebody else wrote this\n").unwrap();
    app.poll_disk();

    assert!(app.handle_prompt_key(&character("s")));

    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "mine original\n",
        "the user was asked and said so"
    );
}

#[test]
fn the_file_tree_shows_the_folder_of_the_open_file() {
    let directory = scratch_dir("tree");
    let file = directory.join("file.txt");
    fs::write(&file, "one\n").unwrap();

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let tree = app.explorer_state.tree.as_ref().expect("the tree of files is there");
    assert_eq!(tree.roots(), vec![directory.as_path()]);
}

#[test]
fn the_file_tree_lists_the_files_of_the_folder() {
    let directory = scratch_dir("tree-files");
    fs::write(directory.join("one.txt"), "one\n").unwrap();
    fs::write(directory.join("two.txt"), "two\n").unwrap();
    let file = directory.join("one.txt");

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let tree = app.explorer_state.tree.as_ref().expect("the tree of files is there");
    let names: Vec<&str> = tree.nodes().iter().map(|node| node.name.as_str()).collect();
    assert!(
        names.contains(&"one.txt") && names.contains(&"two.txt"),
        "the tree shows the files of the folder, got {names:?}"
    );
}

/// A workspace file with two folders in it, and the folders themselves.
///
/// The folders are called `first` and `second`, and the second one is
/// given the name 乙 in the workspace file.
fn a_workspace_file(name: &str) -> (PathBuf, PathBuf) {
    let directory = scratch_dir(name);
    let first = directory.join("first");
    let second = directory.join("second");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&second).unwrap();
    fs::write(first.join("one.txt"), "one\n").unwrap();
    fs::write(second.join("two.txt"), "two\n").unwrap();
    let file = directory.join("project.code-workspace");
    fs::write(
        &file,
        "{ \"folders\": [ { \"path\": \"first\" }, { \"path\": \"second\", \"name\": \"乙\" } ] }",
    )
    .unwrap();
    (directory, file)
}

/// The names of the rows of the tree of files.
fn the_names_of_the_tree(app: &NativeApplication) -> Vec<String> {
    app.explorer_state.tree
        .as_ref()
        .expect("the tree of files is there")
        .nodes()
        .iter()
        .map(|node| node.name.clone())
        .collect()
}

#[test]
fn a_workspace_file_that_is_opened_names_the_folders_of_the_project() {
    let (_, file) = a_workspace_file("workspace-open");
    let mut app = NativeApplication::new(None).expect("the application starts");

    assert!(app.open_file(&file));

    assert_eq!(
        the_names_of_the_tree(&app),
        vec!["first", "one.txt", "乙", "two.txt"]
    );
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("project"), "got {said}");
    assert!(said.contains("2 个文件夹"), "got {said}");
}

#[test]
fn a_workspace_file_is_not_opened_as_a_text_file() {
    let (_, file) = a_workspace_file("workspace-not-text");
    let mut app = NativeApplication::new(None).expect("the application starts");
    let before = app.tabs_state.tabs.len();

    app.open_file(&file);

    assert_eq!(app.tabs_state.tabs.len(), before, "the workspace is not a tab of text");
}

#[test]
fn the_side_bar_says_the_name_of_the_workspace() {
    let (_, file) = a_workspace_file("workspace-title");
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.open_file(&file);

    assert_eq!(app.sidebar_title(), "project");
}

#[test]
fn the_status_bar_says_which_workspace_is_open() {
    let (_, file) = a_workspace_file("workspace-status");
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.open_file(&file);

    let status = app.status_bar_text();
    assert!(
        status.left.contains("工作区 project"),
        "got {}",
        status.left
    );
}

#[test]
fn a_workspace_that_cannot_be_read_says_why() {
    let directory = scratch_dir("workspace-broken");
    let file = directory.join("project.code-workspace");
    fs::write(&file, "{ not json").unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");

    assert!(!app.open_file(&file));

    let said = app.status.clone().expect("the editor says what is wrong");
    assert!(said.contains("JSON"), "got {said}");
}

#[test]
fn a_folder_of_the_workspace_that_is_not_there_is_said_to_be_missing() {
    let directory = scratch_dir("workspace-missing-folder");
    let file = directory.join("project.code-workspace");
    fs::write(&file, "{ \"folders\": [ { \"path\": \"nowhere\" } ] }").unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.open_file(&file);

    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("nowhere"), "got {said}");
    assert!(said.contains("不在了"), "got {said}");
}

#[test]
fn the_tree_of_a_workspace_does_not_follow_the_file_that_is_opened() {
    let (directory, file) = a_workspace_file("workspace-tree");
    let other = directory.join("other.txt");
    fs::write(&other, "other\n").unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);
    let before = the_names_of_the_tree(&app);

    app.open_file(&other);

    assert_eq!(the_names_of_the_tree(&app), before);
}

#[test]
fn the_workspace_is_written_back_into_its_own_file() {
    let (_, file) = a_workspace_file("workspace-save");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    assert!(app.run_named_command("workspace.save"));

    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("project.code-workspace"), "got {said}");
    let contents = workspace_file::read(&file).expect("the file is read");
    assert_eq!(contents.folders.len(), 2);
    assert_eq!(contents.folders[0].path, "first");
    assert_eq!(contents.folders[1].name.as_deref(), Some("乙"));
}

#[test]
fn a_project_without_a_workspace_gets_one_of_its_own() {
    let directory = scratch_dir("workspace-create");
    fs::write(directory.join("one.txt"), "one\n").unwrap();
    let file = directory.join("one.txt");
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    assert!(app.run_named_command("workspace.save"));

    let written = directory.join(format!("workspace-create{}", workspace_file::SUFFIX));
    assert!(written.exists(), "the workspace file is there");
    let contents = workspace_file::read(&written).expect("the file is read");
    assert_eq!(contents.folders.len(), 1);
    assert_eq!(contents.folders[0].path, ".");
}

#[test]
fn a_folder_can_be_added_to_the_workspace() {
    let (directory, file) = a_workspace_file("workspace-add");
    let third = directory.join("third");
    fs::create_dir_all(&third).unwrap();
    fs::write(third.join("three.txt"), "three\n").unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    // The command asks for the path of the folder.
    assert!(app.run_named_command("workspace.addFolder"));
    assert!(app.panels_state.add_folder_box.is_some(), "the box asks for the path");
    for letter in "third".chars() {
        let typed = letter.to_string();
        app.handle_workspace_box_key(&character(&typed), Some(&typed));
    }
    app.handle_workspace_box_key(&named(NamedKey::Enter), None);

    // The tree has the folder in it.
    let names = the_names_of_the_tree(&app);
    assert!(names.contains(&"third".to_owned()), "got {names:?}");
    // The workspace file is written back: the folder is really in it.
    let contents = workspace_file::read(&file).expect("the file is read");
    assert_eq!(contents.folders.len(), 3);
    assert_eq!(contents.folders[2].path, "third");
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("third"), "got {said}");
}

#[test]
fn a_folder_that_is_not_there_is_not_added_to_the_workspace() {
    let (_, file) = a_workspace_file("workspace-add-missing");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    assert!(app.run_named_command("workspace.addFolder"));
    for letter in "nowhere".chars() {
        let typed = letter.to_string();
        app.handle_workspace_box_key(&character(&typed), Some(&typed));
    }
    app.handle_workspace_box_key(&named(NamedKey::Enter), None);

    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("不在了"), "got {said}");
    let contents = workspace_file::read(&file).expect("the file is read");
    assert_eq!(contents.folders.len(), 2, "the folder was not added");
    // The box stays open: the path can be written again.
    assert!(app.panels_state.add_folder_box.is_some(), "the box is still open");
}

#[test]
fn a_folder_can_be_taken_out_of_the_workspace() {
    let (_, file) = a_workspace_file("workspace-remove");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    // The command lists the roots of the workspace.
    assert!(app.run_named_command("workspace.removeFolder"));
    let box_ = app.panels_state.remove_root_box.as_ref().expect("the box lists the roots");
    assert_eq!(box_.roots().len(), 2);
    assert_eq!(box_.selected_root().map(|root| root.name.as_str()), Some("first"));

    // The second root is picked and taken out.
    app.handle_workspace_box_key(&named(NamedKey::ArrowDown), None);
    app.handle_workspace_box_key(&named(NamedKey::Enter), None);

    let names = the_names_of_the_tree(&app);
    assert!(!names.contains(&"乙".to_owned()), "got {names:?}");
    let contents = workspace_file::read(&file).expect("the file is read");
    assert_eq!(contents.folders.len(), 1);
    assert_eq!(contents.folders[0].path, "first");
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("乙"), "got {said}");
}

#[test]
fn the_roots_of_a_workspace_cannot_be_changed_without_a_workspace() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    assert!(!app.run_named_command("workspace.addFolder"));
    assert!(app.panels_state.add_folder_box.is_none(), "no box is opened");
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("还没有工作区"), "got {said}");

    assert!(!app.run_named_command("workspace.removeFolder"));
    assert!(app.panels_state.remove_root_box.is_none(), "no box is opened");
}

#[test]
fn the_status_bar_says_how_many_folders_the_workspace_has() {
    let (_, file) = a_workspace_file("workspace-count");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    let status = app.status_bar_text();
    assert!(
        status.left.contains("2 个文件夹"),
        "got {}",
        status.left
    );
}

#[test]
fn a_workspace_that_is_opened_on_the_command_line_is_the_tree_of_the_window() {
    let (_, file) = a_workspace_file("workspace-argument");

    let app = NativeApplication::new(Some(file)).expect("the application starts");

    assert_eq!(
        the_names_of_the_tree(&app),
        vec!["first", "one.txt", "乙", "two.txt"]
    );
    assert_eq!(app.sidebar_title(), "project");
}

/// A workspace file with settings in it, and the folder they are about.
fn a_workspace_file_with_settings(name: &str, settings: &str) -> (PathBuf, PathBuf) {
    let directory = scratch_dir(name);
    let folder = directory.join("first");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("one.txt"), "one\n").unwrap();
    let file = directory.join("project.code-workspace");
    fs::write(
        &file,
        format!("{{ \"folders\": [ {{ \"path\": \"first\" }} ], \"settings\": {settings} }}"),
    )
    .unwrap();
    (directory, file)
}

#[test]
fn the_settings_of_a_workspace_are_in_force() {
    let (_, file) = a_workspace_file_with_settings(
        "workspace-settings",
        "{ \"editor.fontSize\": 20 }",
    );
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.settings_path = Some(scratch_dir("workspace-settings-user").join("settings.json"));

    app.open_file(&file);

    assert_eq!(app.settings_state.zoom.percent, 20.0 / 14.0 * 100.0, "the workspace size is converted from pixels");
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("工作区定的"), "got {said}");
    // The state line says it too: the size on the screen is not the size
    // of the user.
    let status = app.status_bar_text();
    assert!(status.right.contains("工作区定的"), "got {}", status.right);
}

#[test]
fn the_size_of_the_user_is_left_alone_when_the_workspace_has_one() {
    let (directory, file) =
        a_workspace_file_with_settings("workspace-settings-user", "{ \"editor.fontSize\": 20 }");
    let mut app = NativeApplication::new(None).expect("the application starts");
    let user_settings = directory.join("user-settings.json");
    app.settings_state.settings_path = Some(user_settings.clone());

    app.open_file(&file);

    assert!(
        !user_settings.exists(),
        "the settings of the user are not written by the workspace"
    );
    assert_eq!(app.settings_state.user_zoom.percent, 100.0, "the size of the user did not move");
}

#[test]
fn a_workspace_without_a_size_leaves_the_size_of_the_user_alone() {
    let (_, file) =
        a_workspace_file_with_settings("workspace-no-settings", "{ \"editor.tabSize\": 4 }");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.user_zoom = Zoom::of(120.0);
    app.settings_state.zoom = Zoom::of(120.0);

    app.open_file(&file);

    assert_eq!(app.settings_state.zoom.percent, 120.0, "the size of the user is in force");
    assert_eq!(app.settings_state.settings_in_force.source, workspace_settings::Source::User);
}

#[test]
fn a_broken_size_in_the_workspace_is_named_and_the_size_of_the_user_is_used() {
    let (_, file) =
        a_workspace_file_with_settings("workspace-broken-size", "{ \"editor.fontSize\": \"big\" }");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.user_zoom = Zoom::of(120.0);
    app.settings_state.zoom = Zoom::of(120.0);

    app.open_file(&file);

    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("不是一个数字"), "got {said}");
    assert_eq!(app.settings_state.zoom.percent, 120.0, "the size of the user is in force");
}

#[test]
fn a_setting_the_editor_does_not_know_is_named() {
    let (_, file) = a_workspace_file_with_settings(
        "workspace-unknown-setting",
        "{ \"editor.fontSize\": 20, \"editor.wordWrap\": \"on\" }",
    );
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.open_file(&file);

    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("editor.wordWrap"), "got {said}");
    assert!(said.contains("还不认"), "got {said}");
}

#[test]
fn the_size_cannot_be_changed_while_the_workspace_has_one() {
    let (_, file) =
        a_workspace_file_with_settings("workspace-fixed-size", "{ \"editor.fontSize\": 20 }");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.settings_path = Some(scratch_dir("workspace-fixed-user").join("settings.json"));
    app.open_file(&file);

    assert!(app.run_named_command("view.zoomIn"));

    assert_eq!(
        app.settings_state.zoom.percent, 20.0 / 14.0 * 100.0,
        "the size of the workspace is still the one in force"
    );
    assert_eq!(app.settings_state.user_zoom.percent, 110.0, "the size of the user did change");
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("工作区"), "got {said}");
    assert!(said.contains("用不上"), "got {said}");
}

/// A workspace whose first folder has settings of its own.
fn a_workspace_with_a_folder_that_has_settings(
    name: &str,
    folder_settings: &str,
    workspace_settings: &str,
) -> (PathBuf, PathBuf) {
    let (directory, file) = a_workspace_file_with_settings(name, workspace_settings);
    let folder = directory.join("first");
    fs::create_dir_all(folder.join(".vscode")).expect("the folder is there");
    fs::write(folder.join(".vscode").join("settings.json"), folder_settings)
        .expect("the file of the settings is written");
    (directory, file)
}

#[test]
fn the_settings_of_a_folder_are_in_force() {
    let (_, file) = a_workspace_with_a_folder_that_has_settings(
        "folder-settings",
        "{ \"editor.fontSize\": 20 }",
        "{}",
    );
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.user_zoom = Zoom::of(120.0);
    app.settings_state.zoom = Zoom::of(120.0);

    app.open_file(&file);

    assert_eq!(
        app.settings_state.zoom.percent,
        20.0 / 14.0 * 100.0,
        "the folder says what the size is"
    );
    assert_eq!(app.settings_state.settings_in_force.source, workspace_settings::Source::Folder);
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("文件夹定的"), "got {said}");
    let status = app.status_bar_text();
    assert!(status.right.contains("文件夹定的"), "got {}", status.right);
}

#[test]
fn the_workspace_wins_over_the_folder() {
    let (_, file) = a_workspace_with_a_folder_that_has_settings(
        "folder-and-workspace",
        "{ \"editor.fontSize\": 20 }",
        "{ \"editor.fontSize\": 22 }",
    );
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.open_file(&file);

    assert_eq!(
        app.settings_state.zoom.percent,
        22.0 / 14.0 * 100.0,
        "the workspace says what the size is"
    );
    assert_eq!(
        app.settings_state.settings_in_force.source,
        workspace_settings::Source::Workspace
    );
}

#[test]
fn a_setting_of_the_folder_scope_is_written_into_the_folder() {
    let (directory, file) = a_workspace_file_with_settings("folder-write", "{}");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);
    app.open_settings();

    let page = app.settings_state.settings_page.as_mut().expect("the page is open");
    page.set_scope(SettingScope::Folder);
    app.write_the_setting(settings::TAB_SIZE, &SettingValue::Number(8.0))
        .expect("the setting is written");

    let path = directory
        .join("first")
        .join(".vscode")
        .join("settings.json");
    let text = fs::read_to_string(&path).expect("the file is read");
    assert!(text.contains("editor.tabSize"), "got {text}");
    assert!(text.contains("8"), "got {text}");
}

#[test]
fn the_settings_of_the_folder_are_shown_on_the_page_with_their_kind() {
    let (_, file) = a_workspace_with_a_folder_that_has_settings(
        "folder-scope-kind",
        "{ \"editor.formatOnSave\": true }",
        "{}",
    );
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);
    app.open_settings();

    let page = app.settings_state.settings_page.as_mut().expect("the page is open");
    page.set_scope(SettingScope::Folder);
    app.reload_the_settings_page();

    let page = app.settings_state.settings_page.as_ref().expect("the page is open");
    assert_eq!(
        page.value_of(settings::FORMAT_ON_SAVE),
        Some(SettingValue::Flag(true)),
        "the switch of the folder is shown as a switch"
    );
}

#[test]
fn the_settings_of_the_workspace_are_shown_on_the_page_with_their_kind() {
    let (_, file) =
        a_workspace_file_with_settings("workspace-scope-kind", "{ \"editor.fontSize\": 20 }");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);
    app.open_settings();

    let page = app.settings_state.settings_page.as_mut().expect("the page is open");
    page.set_scope(SettingScope::Workspace);
    app.reload_the_settings_page();

    let page = app.settings_state.settings_page.as_ref().expect("the page is open");
    assert_eq!(
        page.value_of(settings::FONT_SIZE),
        Some(SettingValue::Number(20.0)),
        "the number of the workspace is shown as a number"
    );
}

#[test]
fn the_settings_of_the_folder_can_be_opened_as_they_are_written_down() {
    let (directory, file) = a_workspace_file_with_settings("folder-json", "{}");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    assert!(app.run_named_command("workbench.openFolderSettingsJson"));

    let path = directory.join("first").join(".vscode").join("settings.json");
    assert!(path.exists(), "the file is made");
    let open = app.panes[front_tab(&app.groups)]
        .document
        .as_ref()
        .expect("the file is open");
    assert_eq!(open.path(), path.as_path());
}

#[test]
fn the_settings_of_the_user_can_be_opened_as_they_are_written_down() {
    let directory = scratch_dir("user-settings-json");
    let path = directory.join("settings.json");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.settings_path = Some(path.clone());

    assert!(app.run_named_command("workbench.openSettingsJson"));

    assert!(path.exists(), "the file is made");
}

#[test]
fn the_settings_of_the_workspace_are_opened_as_the_text_they_are() {
    let (_, file) = a_workspace_file_with_settings("workspace-json", "{}");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    assert!(app.run_named_command("workbench.openWorkspaceSettingsJson"));

    // The file of the workspace is opened as the text it is: it is not
    // opened as a workspace a second time.
    let open = app.panes[front_tab(&app.groups)]
        .document
        .as_ref()
        .expect("the file is open");
    assert_eq!(open.path(), file.as_path());
}

#[test]
fn the_size_of_the_user_is_in_force_again_when_the_workspace_lets_go() {
    let (directory, file) =
        a_workspace_file_with_settings("workspace-lets-go", "{ \"editor.fontSize\": 20 }");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.settings_path = Some(directory.join("user-settings.json"));
    app.settings_state.user_zoom = Zoom::of(120.0);
    app.settings_state.zoom = Zoom::of(120.0);
    app.open_file(&file);
    assert_eq!(app.settings_state.zoom.percent, 20.0 / 14.0 * 100.0, "the workspace says what the size is");

    // The folder of the path is clicked on, and the tree of the workspace
    // does not hold it: the workspace lets go of the tree, and of the
    // settings with it.
    let folder = directory.join("outside");
    fs::create_dir_all(&folder).expect("the folder is there");
    let strip = breadcrumbs::Strip {
        crumbs: vec![breadcrumbs::Crumb {
            label: "outside".to_owned(),
            path: folder,
            file: false,
            line: None,
            rect: Rect::new(0.0, 0.0, 60.0, 20.0),
        }],
        separators: Vec::new(),
        dots: None,
    };
    app.go_to_the_place_of_the_path(&strip, Point { x: 10.0, y: 10.0 });

    assert!(app.session_state.open_workspace.is_none(), "the workspace let go");
    assert_eq!(
        app.settings_state.zoom.percent, 120.0,
        "the size of the user is in force again"
    );
}

#[test]
fn the_workspace_stays_when_the_tree_holds_the_folder_already() {
    let (directory, file) =
        a_workspace_file_with_settings("workspace-keeps-tree", "{ \"editor.fontSize\": 20 }");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.settings_path = Some(directory.join("user-settings.json"));
    app.settings_state.user_zoom = Zoom::of(120.0);
    app.settings_state.zoom = Zoom::of(120.0);
    app.open_file(&file);

    // The folder of the path is clicked on, and the tree of the workspace
    // holds it already: the tree stays where it is, and the workspace
    // stays with it. The size of the workspace is still the one in force.
    let folder = directory.join("first");
    let strip = breadcrumbs::Strip {
        crumbs: vec![breadcrumbs::Crumb {
            label: "first".to_owned(),
            path: folder,
            file: false,
            line: None,
            rect: Rect::new(0.0, 0.0, 60.0, 20.0),
        }],
        separators: Vec::new(),
        dots: None,
    };
    app.go_to_the_place_of_the_path(&strip, Point { x: 10.0, y: 10.0 });

    assert!(app.session_state.open_workspace.is_some(), "the workspace stays");
    assert_eq!(
        app.settings_state.zoom.percent, 20.0 / 14.0 * 100.0,
        "the size of the workspace is still the one in force"
    );
}

/// An application whose body is laid out, so the highlighter has a range
/// of the text to work on.
fn app_with_layout(app: &mut NativeApplication) {
    let mut measurer = MonospaceMeasurer::new(10.0);
    let pane = app.pane_mut();
    pane.view
        .layout(pane.editor.buffer(), 1000.0, 200.0, &mut measurer);
}

/// Waits for the highlighter to answer.
///
/// The highlighter runs on a thread of its own, so the answer is not there
/// the moment it is asked for. The wait is bounded: a highlighter that
/// never answers fails the test instead of hanging it.
fn wait_for_syntax(app: &mut NativeApplication) -> bool {
    for _ in 0..400 {
        if app.pump_syntax() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    false
}

#[test]
fn a_file_within_the_limit_is_highlighted() {
    let directory = scratch_dir("highlighted");
    let file = directory.join("file.rs");
    fs::write(&file, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app_with_layout(&mut app);

    assert!(wait_for_syntax(&mut app), "the highlighter answers");
    assert!(!app.panes[front_tab(&app.groups)].degraded, "the file is small enough");
    assert!(
        !app.panes[front_tab(&app.groups)].highlights.is_empty(),
        "the text is coloured"
    );
}

/// The colour of a string has to reach the screen.
///
/// A check that counts the pixels of a string counts them on the window:
/// if the string is not drawn in the colour of a string, the check finds
/// nothing and cannot say what went wrong. This is the place where that
/// is settled, without a window.
#[test]
fn the_string_of_the_file_is_drawn_in_the_colour_of_a_string() {
    let directory = scratch_dir("string-colour");
    let file = directory.join("file.rs");
    fs::write(&file, "fn main() {\n    let name = \"greeting\";\n}\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app_with_layout(&mut app);
    assert!(wait_for_syntax(&mut app), "the highlighter answers");

    let string = app.theme.palette.text.string;
    let pane = &app.panes[front_tab(&app.groups)];
    let mut scene = FrameScene::default();
    let mut measurer = MonospaceMeasurer::new(10.0);
    pane.view.draw(
        &mut scene,
        &pane.editor,
        "",
        Rect::new(0.0, 0.0, 1000.0, 200.0),
        BodyOverlay {
            find: FindOverlay {
                bar: None,
                matches: &[],
                current: None,
            },
            highlights: &pane.highlights,
            marks: &[],
            annotations: &[],
            occurrences: &[],
            bracket: None,
            ghost: None,
        },
        &mut measurer,
        &app.theme.palette,
    );

    assert!(
        scene.glyph_runs.iter().any(|run| run.color == string),
        "the string is drawn in the colour of a string"
    );
}

#[test]
fn a_file_over_the_limit_is_not_parsed_at_all() {
    let directory = scratch_dir("degraded");
    let file = directory.join("file.rs");
    fs::write(&file, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app_with_layout(&mut app);
    app.pane_mut().set_policy(HighlightPolicy {
        max_bytes: 1,
        max_lines: 1,
    });

    assert!(
        app.pump_syntax(),
        "the window has to say that the file is too big"
    );
    assert!(app.panes[front_tab(&app.groups)].degraded, "the file is not coloured");
    assert!(app.panes[front_tab(&app.groups)].highlights.is_empty());
    assert!(
        app.status_line().contains("降级模式"),
        "the status line says why, got {}",
        app.status_line()
    );
}

#[test]
fn a_degraded_file_can_still_be_edited_and_saved() {
    let directory = scratch_dir("degraded-editable");
    let file = directory.join("file.rs");
    fs::write(&file, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app_with_layout(&mut app);
    app.pane_mut().set_policy(HighlightPolicy {
        max_bytes: 1,
        max_lines: 1,
    });
    app.pump_syntax();

    app.editor_mut().insert("// edited\n").unwrap();
    app.save_tab(active_tab(&app));

    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "// edited\nfn main() {}\n",
        "a file without colours is still a file"
    );
}

#[test]
fn the_bracket_next_to_the_caret_is_found() {
    let directory = scratch_dir("bracket");
    let file = directory.join("file.rs");
    fs::write(&file, "fn main() {\n    foo(1);\n}\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app_with_layout(&mut app);
    // The caret goes right after the "(" of the call.
    let text = app.editor().text();
    let caret = TextOffset(text.find("foo(").unwrap() + 4);
    app.editor_mut().set_carets(&[caret]);

    assert!(wait_for_syntax(&mut app), "the highlighter answers");
    let pane = &app.panes[front_tab(&app.groups)];
    let matching = pane.matching.clone().expect("the bracket is found");
    assert_eq!(
        &text[matching], ")",
        "the bracket that goes with the one next to the caret is found"
    );
}

#[test]
fn the_bracket_next_to_a_caret_that_moved_is_found() {
    let directory = scratch_dir("bracket-moved");
    let file = directory.join("file.rs");
    fs::write(
        &file,
        "fn main() {\n    let value = compute(first_argument, second_argument);\n}\n",
    )
    .unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app_with_layout(&mut app);
    // The highlighter is asked about the caret that is there when the file
    // opens: one that is not next to a bracket.
    assert!(wait_for_syntax(&mut app), "the highlighter answers");

    let text = app.editor().text();
    // The caret walks to the bracket of the call: to the start of the line
    // of the call, to the end of it, and to the bracket itself.
    let start_of_the_line = TextOffset(text.find("    let value").unwrap());
    app.editor_mut().set_carets(&[start_of_the_line]);
    app.pump_syntax();
    let end_of_the_line = TextOffset(text.find("second_argument);").unwrap() + "second_argument);".len());
    app.editor_mut().set_carets(&[end_of_the_line]);
    app.pump_syntax();
    let after_the_bracket = TextOffset(text.find("second_argument)").unwrap() + "second_argument)".len());
    app.editor_mut().set_carets(&[after_the_bracket]);

    // The answer is waited for in a way that does not depend on the caret
    // having moved the highlighter: the wait ends when the bracket is
    // there, and not when something else changed.
    let mut matching = None;
    for _ in 0..400 {
        app.pump_syntax();
        matching = app.panes[front_tab(&app.groups)].matching.clone();
        if matching.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let matching = matching.expect("the bracket that goes with the one next to the caret is found");
    assert_eq!(
        &text[matching], "(",
        "the bracket that goes with the one next to the caret is found"
    );
}

#[test]
fn a_caret_that_is_not_next_to_a_bracket_finds_none() {
    let directory = scratch_dir("no-bracket");
    let file = directory.join("file.rs");
    fs::write(&file, "fn main() {\n    foo(1);\n}\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app_with_layout(&mut app);
    // The caret goes in the middle of the word "foo".
    let text = app.editor().text();
    let caret = TextOffset(text.find("foo(").unwrap() + 1);
    app.editor_mut().set_carets(&[caret]);

    assert!(wait_for_syntax(&mut app), "the highlighter answers");
    let pane = &app.panes[front_tab(&app.groups)];
    assert!(
        pane.matching.is_none(),
        "a caret that is not next to a bracket has no bracket"
    );
}

/// An application with a file that has one region that can be folded.
fn app_with_a_foldable_region(name: &str) -> NativeApplication {
    let directory = scratch_dir(name);
    let file = directory.join("file.rs");
    fs::write(&file, "fn main() {\n    let x = 1;\n}\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app_with_layout(&mut app);
    assert!(wait_for_syntax(&mut app), "the highlighter answers");
    assert_eq!(
        app.panes[front_tab(&app.groups)].foldables.len(),
        1,
        "the function can be folded"
    );
    app
}

#[test]
fn the_command_that_folds_everything_folds_the_region_of_the_file() {
    let mut app = app_with_a_foldable_region("folding-all");

    assert!(app.run_named_command("editor.foldAll"));

    let pane = &app.panes[front_tab(&app.groups)];
    assert_eq!(pane.folds.len(), 1, "the function is folded");
}

#[test]
fn the_command_that_opens_everything_opens_the_region_of_the_file() {
    let mut app = app_with_a_foldable_region("folding-unfold-all");
    app.run_named_command("editor.foldAll");

    assert!(app.run_named_command("editor.unfoldAll"));

    let pane = &app.panes[front_tab(&app.groups)];
    assert!(pane.folds.is_empty(), "nothing is folded any more");
}

#[test]
fn the_command_that_folds_the_region_of_the_caret_folds_it_and_opens_it_again() {
    let mut app = app_with_a_foldable_region("folding-toggle");
    // The caret goes into the body of the function.
    app.editor_mut().set_carets(&[TextOffset(5)]);

    assert!(app.run_named_command("editor.toggleFold"));
    assert_eq!(app.panes[front_tab(&app.groups)].folds.len(), 1);

    assert!(app.run_named_command("editor.toggleFold"));
    assert!(app.panes[front_tab(&app.groups)].folds.is_empty());
}

#[test]
fn the_command_that_moves_the_tab_moves_it_into_the_next_column() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.split_right();
    app.split_right();
    let tab = front_tab(&app.groups);
    let before = app.groups.column_of(tab).expect("the tab is in a column");

    assert!(app.run_named_command("workbench.moveTabRight"));

    let after = app.groups.column_of(tab).expect("the tab is in a column");
    assert_ne!(after, before, "the tab is in another column");
}

#[test]
fn the_command_that_moves_the_tab_says_so_when_there_is_only_one_column() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let tab = front_tab(&app.groups);
    let before = app.groups.column_of(tab);

    assert!(app.run_named_command("workbench.moveTabLeft"));

    assert_eq!(
        app.groups.column_of(tab),
        before,
        "the tab stays where it was"
    );
}

#[test]
fn a_region_that_is_folded_hides_its_lines() {
    let mut app = app_with_a_foldable_region("folding");
    let foldable = app.panes[front_tab(&app.groups)].foldables[0];
    {
        let pane = &mut app.panes[front_tab(&app.groups)];
        assert!(pane.folds.fold(pane.editor.buffer_mut(), &foldable));
    }
    app.pump_syntax();
    app_with_layout(&mut app);

    let pane = &app.panes[front_tab(&app.groups)];
    let texts: Vec<String> = pane
        .view
        .visual_lines()
        .iter()
        .map(|line| line.text.clone())
        .collect();
    assert_eq!(
        texts,
        vec!["fn main() {".to_owned(), String::new()],
        "the lines of the folded region are not on the screen"
    );
}

#[test]
fn the_status_line_says_how_many_regions_are_folded() {
    let mut app = app_with_a_foldable_region("folding-status");
    let foldable = app.panes[front_tab(&app.groups)].foldables[0];
    {
        let pane = &mut app.panes[front_tab(&app.groups)];
        pane.folds.fold(pane.editor.buffer_mut(), &foldable);
    }

    assert!(
        app.status_line().contains("折叠 1 处"),
        "the status line says how much is folded, got {}",
        app.status_line()
    );
}

#[test]
fn the_caret_opens_the_region_it_is_in() {
    let mut app = app_with_a_foldable_region("folding-caret");
    let foldable = app.panes[front_tab(&app.groups)].foldables[0];
    {
        let pane = &mut app.panes[front_tab(&app.groups)];
        pane.folds.fold(pane.editor.buffer_mut(), &foldable);
    }
    // The caret goes into the part that is folded away.
    let pane = &mut app.panes[front_tab(&app.groups)];
    pane.editor.set_carets(&[TextOffset(15)]);

    app.pump_syntax();
    assert!(
        app.panes[front_tab(&app.groups)].folds.is_empty(),
        "the region the caret is in is open again"
    );
}

#[test]
fn the_formatting_answer_goes_into_the_buffer() {
    let path = scratch("format.rs");
    fs::write(&path, "fn main( ){}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let before = app.editor().version();
    let edits = vec![TextEdit {
        range: codeweaver_lsp::protocol::Range {
            start: codeweaver_lsp::protocol::Position::new(0, 8),
            end: codeweaver_lsp::protocol::Position::new(0, 11),
        },
        new_text: ") {".to_owned(),
    }];

    assert!(app.apply_formatting(edits, before), "the text changed");
    assert_eq!(app.editor().text(), "fn main() {}\n");
    assert_eq!(
        app.editor().version(),
        before + 1,
        "the edits are one change of the document"
    );
    assert!(
        app.status_line().contains('●'),
        "the file has to be marked as changed, got {}",
        app.status_line()
    );
}

#[test]
fn a_formatting_answer_for_another_text_is_not_put_in() {
    let path = scratch("format-stale.rs");
    fs::write(&path, "fn main( ){}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let before = app.editor().version();
    let edits = vec![TextEdit {
        range: codeweaver_lsp::protocol::Range {
            start: codeweaver_lsp::protocol::Position::new(0, 8),
            end: codeweaver_lsp::protocol::Position::new(0, 11),
        },
        new_text: ") {".to_owned(),
    }];

    // The answer is about a text that is not the text that is there.
    assert!(!app.apply_formatting(edits, before + 1));
    assert_eq!(app.editor().text(), "fn main( ){}\n", "the text is untouched");
}

#[test]
fn the_setting_that_turns_the_formatting_while_typing_off_is_in_the_page() {
    let app = NativeApplication::new(None).expect("the application starts");
    let values = app.settings_values();
    let page = settings::catalog(&values, &app.extensions_state.theme_registry);
    let setting = page
        .iter()
        .find(|setting| setting.id == settings::FORMAT_ON_TYPE)
        .expect("the setting is in the page of the settings");

    assert!(
        matches!(setting.control, settings::Control::Toggle { .. }),
        "the setting is a switch"
    );
    assert_eq!(
        setting.default,
        settings::Value::Flag(true),
        "it is on unless the person says otherwise"
    );
}

#[test]
fn the_setting_that_turns_the_formatting_while_typing_off_reaches_the_editor() {
    let directory = scratch_dir("format-on-type");
    let file = directory.join("file.rs");
    fs::write(&file, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The settings of the person are written into a file of this test,
    // not into the file of the person who is running the tests.
    app.settings_state.settings_path = Some(directory.join("settings.json"));

    app.put_the_setting(settings::FORMAT_ON_TYPE, &SettingValue::Flag(false));

    assert!(!app.settings_state.format_on_type, "the editor does not ask the server");
    let written = fs::read_to_string(directory.join("settings.json")).unwrap();
    assert!(
        written.contains("editor.formatOnType"),
        "the setting is written down: {written}"
    );
}

#[test]
fn a_file_that_is_saved_is_written_even_when_the_server_cannot_format_it() {
    let path = scratch("format-on-save.rs");
    fs::write(&path, "fn main( ){}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    app.settings_state.format_on_save = true;
    let tab = app.tabs_state.tabs.active().map(|tab| tab.id).expect("there is a tab");
    app.save_tab(tab);

    // The file is on the disk. The formatting comes after it, and a server
    // that says nothing does not keep the file from being saved.
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "fn main( ){}\n",
        "the file is written"
    );
}

#[test]
fn a_file_that_has_been_formatted_is_not_formatted_again() {
    let path = scratch("format-on-save-twice.rs");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let before = app.editor().version();
    let edits = vec![TextEdit {
        range: codeweaver_lsp::protocol::Range {
            start: codeweaver_lsp::protocol::Position::new(0, 8),
            end: codeweaver_lsp::protocol::Position::new(0, 11),
        },
        new_text: ") {".to_owned(),
    }];
    assert!(app.apply_formatting(edits, before), "the text changed");
    assert_eq!(
        app.settings_state.formatted_at,
        Some(app.editor().version()),
        "the editor knows that the text is formatted"
    );

    // The text has not changed since it was formatted: the server would
    // say the same thing again, and that would be a change nobody asked
    // for.
    let index = front_tab(&app.groups);
    assert!(
        !app.format_the_file_before_saving(index),
        "the text did not change, so the server is not asked again"
    );
    assert!(
        app.language_state.formatting.is_none(),
        "the server is not asked to format the same text twice"
    );
}

#[test]
fn a_file_that_the_server_says_is_already_formatted_is_not_formatted_again() {
    let path = scratch("format-on-save-nothing.rs");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let before = app.editor().version();
    // The server says there is nothing to change.
    assert!(!app.apply_formatting(Vec::new(), before));
    assert_eq!(
        app.settings_state.formatted_at,
        Some(app.editor().version()),
        "the editor knows that the text is formatted"
    );
}

#[test]
fn a_second_format_request_is_not_sent_while_one_is_on_its_way() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.language_state.formatting = Some(app.editor().version());

    app.request_format();
    assert!(
        app.status.is_none(),
        "the editor must not ask the server twice for one press of the key"
    );
}

#[test]
fn the_format_key_says_when_there_is_no_server() {
    // Formatting is a command of a file: a file has to be open for it.
    let path = scratch("format.txt");
    fs::write(&path, "let value = 1;\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    app.modifiers = ModifiersState::ALT | ModifiersState::SHIFT;

    assert!(app.run_the_command_of_the_key(&character("f")));
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("没有语言服务器"),
        "the editor has to say why it cannot format"
    );
}

#[test]
fn the_format_key_is_only_the_key_with_alt_and_shift() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::ALT;
    assert!(!app.run_the_command_of_the_key(&character("f")));
    app.modifiers = ModifiersState::SHIFT;
    assert!(!app.run_the_command_of_the_key(&character("f")));
}

#[test]
fn the_on_type_answer_goes_into_the_buffer() {
    let path = scratch("on-type.rs");
    fs::write(&path, "fn main( ){}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let before = app.editor().version();
    let edits = vec![TextEdit {
        range: codeweaver_lsp::protocol::Range {
            start: codeweaver_lsp::protocol::Position::new(0, 8),
            end: codeweaver_lsp::protocol::Position::new(0, 11),
        },
        new_text: ") {".to_owned(),
    }];

    assert!(app.apply_on_type_formatting(edits, before), "the text changed");
    assert_eq!(app.editor().text(), "fn main() {}\n");
    assert_eq!(
        app.editor().version(),
        before + 1,
        "the edits are one change of the document"
    );
    // One undo takes the whole thing back.
    app.editor_mut().undo().unwrap();
    assert_eq!(app.editor().text(), "fn main( ){}\n");
}

#[test]
fn an_on_type_answer_for_another_text_is_not_put_in() {
    let path = scratch("on-type-stale.rs");
    fs::write(&path, "fn main( ){}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let before = app.editor().version();
    let edits = vec![TextEdit {
        range: codeweaver_lsp::protocol::Range {
            start: codeweaver_lsp::protocol::Position::new(0, 8),
            end: codeweaver_lsp::protocol::Position::new(0, 11),
        },
        new_text: ") {".to_owned(),
    }];

    // The answer is about a text that is not the text that is there:
    // the person kept typing.
    assert!(!app.apply_on_type_formatting(edits, before + 1));
    assert_eq!(app.editor().text(), "fn main( ){}\n", "the text is untouched");
}

#[test]
fn a_file_without_a_server_is_not_asked_to_format_on_type() {
    let path = scratch("on-type-no-server.rs");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    app.panes[0].document_uri = Some(codeweaver_lsp::protocol::file_uri(&path));

    app.format_on_type("}");
    assert!(app.status.is_none(), "the editor must not ask anybody");
    assert!(
        app.language_state.on_type_formatting.is_none(),
        "no request may be on its way"
    );
    assert_eq!(app.editor().text(), "fn main() {}\n", "the text is untouched");
}

#[test]
fn a_server_that_cannot_format_on_type_is_not_asked_again() {
    let path = scratch("on-type-off.rs");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    app.panes[0].document_uri = Some(codeweaver_lsp::protocol::file_uri(&path));
    // The server has said that it does not do this.
    app.language_state.on_type_off = true;

    app.format_on_type("}");
    assert!(app.status.is_none(), "the editor must not ask again");
    assert!(
        app.language_state.on_type_formatting.is_none(),
        "no request may be on its way"
    );
}

#[test]
fn a_request_that_is_on_its_way_is_not_replaced_by_a_new_one() {
    let path = scratch("on-type-pending.rs");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    app.panes[0].document_uri = Some(codeweaver_lsp::protocol::file_uri(&path));
    // A request is on its way.
    app.language_state.on_type_formatting = Some(7);

    app.format_on_type("}");
    assert_eq!(
        app.language_state.on_type_formatting,
        Some(7),
        "the request that is on its way is left alone"
    );
}

/// The edits of a rename, in the shape the server answers in.
fn rename_edit(uri: &str, new_text: &str) -> WorkspaceEdit {
    let mut changes = std::collections::BTreeMap::new();
    changes.insert(
        uri.to_owned(),
        vec![TextEdit {
            range: codeweaver_lsp::protocol::Range {
                start: codeweaver_lsp::protocol::Position::new(0, 3),
                end: codeweaver_lsp::protocol::Position::new(0, 7),
            },
            new_text: new_text.to_owned(),
        }],
    );
    WorkspaceEdit {
        changes,
        document_changes: Vec::new(),
        resource_operations: Vec::new(),
    }
}

#[test]
fn the_file_the_server_says_is_the_file_that_is_open() {
    // A server says a Windows path in the spelling of the web: the
    // drive letter is small and its colon is written as %3A. The file is
    // the same file all the same, and the editor has to know it: a file
    // that is not recognized as open is written to the disk behind the
    // back of the person who is editing it.
    let path = scratch("rename-spelling.rs");
    fs::write(&path, "fn main() {}\n").unwrap();

    let app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let uri = codeweaver_lsp::protocol::file_uri(&path);
    assert!(
        app.pane_of_a_file(&uri).is_some(),
        "the file that is open is found in the spelling of the editor"
    );

    // The spelling of a server: the drive letter is small and its colon
    // is written as %3A. The colon of the scheme is not written that
    // way: the scheme is not a part of the path.
    #[cfg(windows)]
    {
        let rest = uri.strip_prefix("file://").expect("the uri is a file uri");
        let said = format!("file://{}", rest.replace(':', "%3A").to_lowercase());
        assert!(
            app.pane_of_a_file(&said).is_some(),
            "the file that is open is found in the spelling of the server: {said}"
        );
    }
}

#[test]
fn a_rename_waits_for_the_user_to_say_yes() {
    let path = scratch("rename.txt");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let uri = codeweaver_lsp::protocol::file_uri(&path);
    app.panes[0].document_uri = Some(uri.clone());
    let before = app.editor().version();

    let request = RenameRequest {
        uri: uri.clone(),
        version: before,
        new_name: "run".to_owned(),
        old_name: "main".to_owned(),
    };
    assert!(
        app.apply_rename(rename_edit(&uri, "run"), &request),
        "the editor waits for the user"
    );
    assert_eq!(
        app.editor().text(),
        "fn main() {}\n",
        "nothing is changed before the user says yes"
    );

    // The user says yes.
    app.handle_rename_preview_key(&named(NamedKey::Enter));
    assert_eq!(app.editor().text(), "fn run() {}\n");
    assert_eq!(
        app.editor().version(),
        before + 1,
        "the edits of one file are one change of the document"
    );
    // One undo takes the whole renaming back.
    app.editor_mut().undo().unwrap();
    assert_eq!(app.editor().text(), "fn main() {}\n");
}

#[test]
fn the_editor_says_what_a_rename_is_about_to_change() {
    let path = scratch("rename-says.txt");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let uri = codeweaver_lsp::protocol::file_uri(&path);
    app.panes[0].document_uri = Some(uri.clone());
    let before = app.editor().version();

    let request = RenameRequest {
        uri: uri.clone(),
        version: before,
        new_name: "run".to_owned(),
        old_name: "main".to_owned(),
    };
    app.apply_rename(rename_edit(&uri, "run"), &request);
    let said = app.status.clone().expect("the editor said something");
    assert!(said.contains("1 个文件"), "got {said}");
    assert!(said.contains("1 处"), "got {said}");
    assert!(said.contains("回车才改"), "got {said}");
    assert!(said.contains("Esc 取消"), "got {said}");
}

#[test]
fn a_rename_that_is_cancelled_changes_nothing() {
    let path = scratch("rename-cancelled.txt");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let uri = codeweaver_lsp::protocol::file_uri(&path);
    app.panes[0].document_uri = Some(uri.clone());
    let before = app.editor().version();

    let request = RenameRequest {
        uri: uri.clone(),
        version: before,
        new_name: "run".to_owned(),
        old_name: "main".to_owned(),
    };
    app.apply_rename(rename_edit(&uri, "run"), &request);
    assert!(app.language_state.rename_preview.is_some(), "the renaming waits");

    app.handle_rename_preview_key(&named(NamedKey::Escape));
    assert!(app.language_state.rename_preview.is_none(), "the renaming is over");
    assert_eq!(app.editor().text(), "fn main() {}\n", "nothing was changed");
    assert_eq!(app.editor().version(), before, "the text is untouched");
}

#[test]
fn a_rename_that_waits_takes_every_key() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.language_state.rename_preview = Some(RenamePreview {
        edit: WorkspaceEdit::default(),
        request: RenameRequest {
            uri: "file:///C:/work/main.rs".to_owned(),
            version: 0,
            new_name: "run".to_owned(),
            old_name: "main".to_owned(),
        },
        summary: rename::RenameSummary::default(),
        changes: Vec::new(),
    });

    // Nothing may happen behind the renaming that the user cannot see.
    assert!(app.handle_rename_preview_key(&character("x")));
    assert!(app.language_state.rename_preview.is_some(), "the renaming still waits");
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("回车才改"),
        "the editor has to say how the renaming is confirmed"
    );
}

#[test]
fn a_rename_that_waits_is_a_modal_box() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(!app.a_modal_is_open(), "there is no box at the start");
    app.language_state.rename_preview = Some(RenamePreview {
        edit: WorkspaceEdit::default(),
        request: RenameRequest {
            uri: "file:///C:/work/main.rs".to_owned(),
            version: 0,
            new_name: "run".to_owned(),
            old_name: "main".to_owned(),
        },
        summary: rename::RenameSummary::default(),
        changes: Vec::new(),
    });
    assert!(
        app.a_modal_is_open(),
        "two boxes may not be open at the same time"
    );
}

#[test]
fn the_name_under_the_caret_is_used_when_the_server_cannot_be_asked() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.editor_mut().load_text("let value = 1;\n");
    app.pane_mut().editor.set_carets(&[TextOffset(5)]);

    app.open_the_rename_box_at_the_caret(None);
    let rename = app.panels_state.rename_box.as_ref().expect("the box is open");
    assert_eq!(rename.text(), "value");
    assert_eq!(rename.start(), 4);
}

#[test]
fn a_place_with_no_name_says_that_there_is_none() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.editor_mut().load_text("let value = 1;\n");
    // The caret is in front of the equals sign.
    app.pane_mut().editor.set_carets(&[TextOffset(10)]);

    app.open_the_rename_box_at_the_caret(None);
    assert!(app.panels_state.rename_box.is_none(), "there is nothing to rename");
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("没有可以重命名的名字"),
        "the editor has to say why there is no name"
    );
}

#[test]
fn the_reason_the_server_could_not_be_asked_is_said() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.editor_mut().load_text("let value = 1;\n");
    app.pane_mut().editor.set_carets(&[TextOffset(5)]);

    // The editor is doing this by itself, and the reason why is said.
    app.open_the_rename_box_at_the_caret(Some("问服务器失败；按本地判断"));
    assert!(app.panels_state.rename_box.is_some(), "the box is still open");
    let said = app.status.clone().expect("the editor said something");
    assert!(said.contains("问服务器失败"), "got {said}");
    assert!(said.contains("回车确认"), "got {said}");
}

#[test]
fn a_rename_answer_for_another_text_is_not_put_in() {
    let path = scratch("rename-stale.txt");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let uri = codeweaver_lsp::protocol::file_uri(&path);
    app.panes[0].document_uri = Some(uri.clone());
    let before = app.editor().version();

    // The request was made for another version of the text.
    let request = RenameRequest {
        uri: uri.clone(),
        version: before + 1,
        new_name: "run".to_owned(),
        old_name: "main".to_owned(),
    };
    assert!(!app.apply_rename(rename_edit(&uri, "run"), &request));
    assert_eq!(app.editor().text(), "fn main() {}\n");
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("变了"),
        "the editor has to say why the renaming was not used"
    );
}

#[test]
fn a_rename_of_a_file_that_is_not_open_goes_to_the_disk() {
    let directory = scratch_dir("rename-other");
    let main = directory.join("main.txt");
    let other = directory.join("other.txt");
    fs::write(&main, "fn main() {}\n").unwrap();
    fs::write(&other, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(main.clone())).expect("the application starts");
    let main_uri = codeweaver_lsp::protocol::file_uri(&main);
    let other_uri = codeweaver_lsp::protocol::file_uri(&other);
    app.panes[0].document_uri = Some(main_uri.clone());
    let before = app.editor().version();

    // The renaming reaches the file that is open and the file that is
    // not open in the editor.
    let mut edit = rename_edit(&main_uri, "run");
    edit.changes.insert(other_uri.clone(), edit.changes[&main_uri].clone());

    let request = RenameRequest {
        uri: main_uri.clone(),
        version: before,
        new_name: "run".to_owned(),
        old_name: "main".to_owned(),
    };
    assert!(app.apply_rename(edit, &request), "the renaming waits");
    assert_eq!(
        app.editor().text(),
        "fn main() {}\n",
        "nothing is changed before the user says yes"
    );
    app.handle_rename_preview_key(&named(NamedKey::Enter));
    assert_eq!(app.editor().text(), "fn run() {}\n");
    assert_eq!(
        fs::read_to_string(&other).unwrap(),
        "fn run() {}\n",
        "the file that is not open in the editor was written to the disk"
    );
}

#[test]
fn a_rename_that_does_not_fit_the_file_is_not_put_in() {
    let path = scratch("rename-mismatch.txt");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let uri = codeweaver_lsp::protocol::file_uri(&path);
    app.panes[0].document_uri = Some(uri.clone());
    let before = app.editor().version();

    // The place of the edit is not in the file.
    let mut changes = std::collections::BTreeMap::new();
    changes.insert(
        uri.clone(),
        vec![TextEdit {
            range: codeweaver_lsp::protocol::Range {
                start: codeweaver_lsp::protocol::Position::new(9, 0),
                end: codeweaver_lsp::protocol::Position::new(9, 4),
            },
            new_text: "run".to_owned(),
        }],
    );
    let request = RenameRequest {
        uri: uri.clone(),
        version: before,
        new_name: "run".to_owned(),
        old_name: "main".to_owned(),
    };
    // The editor waits for the user, and the place of the edit does not
    // fit the file: the answer is refused when it is put in.
    assert!(app.apply_rename(
        WorkspaceEdit {
            changes,
            document_changes: Vec::new(),
            resource_operations: Vec::new(),
        },
        &request
    ));
    app.handle_rename_preview_key(&named(NamedKey::Enter));
    assert_eq!(app.editor().text(), "fn main() {}\n");
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("对不上"),
        "the editor has to say why the renaming was not used"
    );
}

#[test]
fn the_rename_key_says_when_there_is_no_server() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.editor_mut().load_text("let value = 1;\n");
    // The caret is in a name, so the command can be used at all.
    app.pane_mut().editor.set_carets(&[TextOffset(5)]);

    assert!(app.run_the_command_of_the_key(&named(NamedKey::F2)));
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("没有语言服务器"),
        "the editor has to say why it cannot rename"
    );
    assert!(
        app.panels_state.rename_box.is_none(),
        "there is nothing to rename without a server"
    );
}

#[test]
fn the_rename_key_is_only_the_f2_key() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(!app.run_the_command_of_the_key(&character("f")));
    assert!(!app.run_the_command_of_the_key(&named(NamedKey::Enter)));
}

#[test]
fn the_box_that_asks_for_the_name_takes_the_keys() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.panels_state.rename_box = Some(RenameBox::new("value", 4));

    app.handle_rename_box_key(&character("s"), Some("s"));
    let rename = app.panels_state.rename_box.as_ref().expect("the box is open");
    assert_eq!(rename.text(), "values");

    // The box goes away when the name is confirmed.
    app.handle_rename_box_key(&named(NamedKey::Enter), None);
    assert!(app.panels_state.rename_box.is_none());
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("没有语言服务器"),
        "the editor has to say why it cannot rename"
    );
}

#[test]
fn the_box_goes_away_when_the_renaming_is_cancelled() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.panels_state.rename_box = Some(RenameBox::new("value", 4));

    app.handle_rename_box_key(&named(NamedKey::Escape), None);
    assert!(app.panels_state.rename_box.is_none());
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("取消")
    );
}

#[test]
fn a_name_that_is_not_changed_is_not_sent_to_the_server() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.panels_state.rename_box = Some(RenameBox::new("value", 4));

    app.handle_rename_box_key(&named(NamedKey::Enter), None);
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("没有变"),
        "the editor has to say that nothing was renamed"
    );
}
/// A code action that changes the text of the file that is open.
fn code_action(uri: &str, new_text: &str) -> CodeAction {
    CodeAction {
        title: "改个名".to_owned(),
        kind: Some("quickfix".to_owned()),
        edit: Some(rename_edit(uri, new_text)),
        command: None,
        disabled: None,
        data: None,
    }
}

/// A code action that only runs a command.
fn command_action(title: &str) -> CodeAction {
    CodeAction {
        title: title.to_owned(),
        kind: None,
        edit: None,
        command: Some(codeweaver_lsp::protocol::ServerCommand {
            title: title.to_owned(),
            command: "some.command".to_owned(),
            arguments: Vec::new(),
        }),
        disabled: None,
        data: None,
    }
}

/// A code action the server kept to itself.
///
/// The server offers the thing by its name only: the changes are asked
/// for again.
fn an_unresolved_action() -> CodeAction {
    CodeAction {
        title: "慢慢来".to_owned(),
        kind: Some("quickfix".to_owned()),
        edit: None,
        command: None,
        disabled: None,
        data: Some(serde_json::json!({ "id": 7 })),
    }
}

/// A code action the server cannot do.
fn a_disabled_action() -> CodeAction {
    CodeAction {
        title: "做不了".to_owned(),
        kind: Some("quickfix".to_owned()),
        edit: None,
        command: None,
        disabled: Some(codeweaver_lsp::protocol::Disabled {
            reason: "没有这个依赖".to_owned(),
        }),
        data: None,
    }
}

#[test]
fn the_edits_of_a_code_action_go_into_the_buffer() {
    let path = scratch("action.txt");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let uri = codeweaver_lsp::protocol::file_uri(&path);
    app.panes[0].document_uri = Some(uri.clone());
    let before = app.editor().version();

    let popup = ActionPopup::new(vec![code_action(&uri, "run")]).expect("there is a list");
    app.apply_code_action(&popup);

    assert_eq!(app.editor().text(), "fn run() {}\n");
    assert_eq!(
        app.editor().version(),
        before + 1,
        "the edits of the action are one change of the document"
    );
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("改个名"),
        "the editor has to say what it did"
    );
}

#[test]
fn a_code_action_that_only_runs_a_command_says_so() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let popup = ActionPopup::new(vec![command_action("整理导入")]).expect("there is a list");

    app.apply_code_action(&popup);

    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("没有语言服务器"),
        "the editor has to say why the command did not run"
    );
}

#[test]
fn a_code_action_the_server_kept_to_itself_is_asked_for_again() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let popup = ActionPopup::new(vec![an_unresolved_action()]).expect("there is a list");

    app.apply_code_action(&popup);

    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("没有语言服务器"),
        "the editor has to ask the server for the whole thing"
    );
}

#[test]
fn a_code_action_the_server_cannot_do_is_not_done() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let popup = ActionPopup::new(vec![a_disabled_action()]).expect("there is a list");

    app.apply_code_action(&popup);

    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("没有这个依赖"),
        "the editor has to say why the thing cannot be done"
    );
}

#[test]
fn the_command_puts_the_caret_back_where_it_was() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.editor_mut().load_text("one two");
    app.editor_mut().move_right();
    app.editor_mut().move_right();
    assert_eq!(app.editor().caret(), TextOffset(2));

    assert!(app.run_named_command("editor.cursorUndo"));
    assert_eq!(app.editor().caret(), TextOffset(1));
}

#[test]
fn the_list_of_actions_is_picked_with_the_arrow_keys() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let uri = "file:///tmp/main.rs";
    app.language_state.actions = Some(
        ActionPopup::new(vec![code_action(uri, "one"), code_action(uri, "two")])
            .expect("there is a list"),
    );

    app.handle_action_key(&named(NamedKey::ArrowDown));
    let actions = app.language_state.actions.as_ref().expect("the list is open");
    assert_eq!(actions.selected(), 1);
    app.handle_action_key(&named(NamedKey::ArrowUp));
    let actions = app.language_state.actions.as_ref().expect("the list is open");
    assert_eq!(actions.selected(), 0);
}

#[test]
fn the_build_key_says_when_there_is_nothing_to_build() {
    // A project that has no build command has nothing to build.
    let directory = scratch_project_without_build("build-nothing");
    let file = directory.join("main.py");
    fs::write(&file, "print(1)\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;

    assert!(app.run_the_command_of_the_key(&character("b")));
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("没有可以跑的命令"),
        "the editor has to say that there is nothing to run"
    );
    assert!(!app.tasks_state.task_panel, "there is no output without a task");
}

#[test]
fn a_second_task_is_not_started_while_one_is_running() {
    let directory = scratch_dir("task-second");
    let file = directory.join("notes.txt");
    fs::write(&file, "notes\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.tasks_state.task = Some(
        Task::start(
            "cmd",
            &["/c".to_owned(), "ping -n 20 127.0.0.1 > nul".to_owned()],
            &directory,
        )
        .expect("the task starts"),
    );
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;

    assert!(app.run_the_command_of_the_key(&character("b")));
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("已经有任务在跑了"),
        "the editor has to say that there is already a task"
    );
}

#[test]
fn the_build_key_is_only_control_and_shift_with_b() {
    let directory = scratch_project_without_build("build-key");
    let file = directory.join("main.py");
    fs::write(&file, "print(1)\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    // Without the modifiers the key is not the key of the command.
    assert!(!app.run_the_command_of_the_key(&character("b")));
    app.modifiers = ModifiersState::CONTROL;
    // Ctrl+B is the key of the side bar now; the build wants the shift
    // with it.
    assert_ne!(
        app.command_of_the_key(&character("b")).as_deref(),
        Some("task.build")
    );
    // With them the command runs: the editor looks for the build command.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert_eq!(
        app.command_of_the_key(&character("b")).as_deref(),
        Some("task.build")
    );
    // But only with the `b`.
    assert_ne!(
        app.command_of_the_key(&character("a")).as_deref(),
        Some("task.build")
    );
}

#[test]
fn the_output_panel_takes_the_room_at_the_bottom() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert_eq!(app.task_panel_height(), 0.0);
    app.tasks_state.task_panel = true;
    assert_eq!(app.task_panel_height(), TASK_PANEL_HEIGHT);
}

#[test]
fn the_output_of_the_task_is_collected() {
    let directory = scratch_dir("task-collect");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.tasks_state.task = Some(
        Task::start(
            "cmd",
            &[
                "/c".to_owned(),
                "echo the task says hello".to_owned(),
            ],
            &directory,
        )
        .expect("the task starts"),
    );

    // The task talks on a thread of its own, so the output is waited for.
    let mut noticed = false;
    for _ in 0..400 {
        if app.pump_task() {
            noticed = true;
        }
        if app.tasks_state.task_output
            .lines
            .iter()
            .any(|line| line.contains("the task says hello"))
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    assert!(noticed, "the editor has to notice what the task said");
    assert!(
        app.tasks_state.task_output
            .lines
            .iter()
            .any(|line| line.contains("the task says hello")),
        "got {:?}",
        app.tasks_state.task_output.lines
    );
}

#[test]
fn the_bottom_panel_restores_its_tab_size_and_visibility() {
    let directory = scratch_dir("bottom-panel-preferences");
    let session = directory.join("session.json");
    let mut app = NativeApplication::new(None).unwrap();
    app.set_session_path(session.clone());
    app.select_bottom_tab(BottomTab::Output);
    app.layout_state.bottom_height = Some(310.0);
    app.hide_bottom_panel();

    let mut restored = NativeApplication::new(None).unwrap();
    restored.set_session_path(session);
    assert_eq!(restored.visible_bottom_tab(), None);
    restored.toggle_bottom_panel();
    assert_eq!(restored.visible_bottom_tab(), Some(BottomTab::Output));
    assert_eq!(restored.window_layout(Size::new(1200.0, 800.0)).bottom_height, 310.0);
    assert!(restored.window_layout(Size::new(600.0, 230.0)).bottom_height < 230.0);
}

#[test]
fn switching_bottom_tabs_preserves_the_console_draft_without_capturing_input() {
    let mut app = NativeApplication::new(None).unwrap();
    app.debug_state.console = Some(Console::new());
    app.select_bottom_tab(BottomTab::DebugConsole);
    assert!(app.handle_console_key(&character("x"), Some("x")));
    app.select_bottom_tab(BottomTab::Problems);
    assert!(!app.handle_console_key(&character("y"), Some("y")));
    app.select_bottom_tab(BottomTab::DebugConsole);
    assert_eq!(app.debug_state.console.as_ref().unwrap().input().field().text(), "x");
    assert!(app.console_receives_input());
}

#[test]
fn the_escape_key_closes_the_output_of_the_task() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.tasks_state.task_panel = true;

    assert!(app.handle_task_key(&named(NamedKey::Escape)));
    assert!(!app.tasks_state.task_panel, "the panel is closed");
}

#[test]
fn the_edits_of_a_code_action_go_into_the_file_they_were_asked_about() {
    let directory = scratch_dir("action-target");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "fn main() {}\n").unwrap();
    fs::write(&second, "fn other() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    let first_uri = codeweaver_lsp::protocol::file_uri(&first);
    app.panes[0].document_uri = Some(first_uri.clone());
    // The operations were asked about the first file.
    app.language_state.action_target = Some((first_uri.clone(), app.editor().version()));

    // The user looks at the other file before picking one.
    assert!(app.open_file(&second));
    let second_index = front_tab(&app.groups);

    let popup = ActionPopup::new(vec![code_action(&first_uri, "run")]).expect("there is a list");
    app.apply_code_action(&popup);

    assert_eq!(
        app.panes[0].editor.text(),
        "fn run() {}\n",
        "the edit went into the file the operations were asked about"
    );
    assert_eq!(
        app.panes[second_index].editor.text(),
        "fn other() {}\n",
        "the file on screen was not touched"
    );
}

#[test]
fn the_code_action_key_says_when_there_is_no_server() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::ALT;

    assert!(app.handle_action_key(&named(NamedKey::Enter)));
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("没有语言服务器"),
        "the editor has to say why it cannot ask for code actions"
    );
}

#[test]
fn the_code_action_key_is_only_alt_and_enter() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(!app.handle_action_key(&named(NamedKey::Enter)));
    app.modifiers = ModifiersState::ALT;
    assert!(!app.handle_action_key(&character("a")));
}

#[test]
fn the_list_of_actions_goes_away_when_it_is_cancelled() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let uri = "file:///tmp/main.rs";
    app.language_state.actions = Some(
        ActionPopup::new(vec![code_action(uri, "one")]).expect("there is a list"),
    );

    app.handle_action_key(&named(NamedKey::Escape));
    assert!(app.language_state.actions.is_none());
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("取消")
    );
}


#[test]
fn clicking_a_tab_brings_it_to_the_front() {
    let directory = scratch_dir("tabs-click");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    app.open_file(&second);
    assert_eq!(front_tab(&app.groups), 1);

    // The strip is laid out and hit the same way as it is drawn.
    let size = Size::new(1200.0, 800.0);
    let layout = WindowLayout::of(size, 0.0, true, &Shape::leaf());
    let mut measurer = MonospaceMeasurer::new(13.0);
    let tabs = tabs_of_a_column(&app.tabs_state.tabs, &app.groups, 0);
    let active = front_of_a_column(&app.groups, 0);
    let place = layout.column(0).expect("there is a column");
    let strip = shell::TabStrip::layout(&tabs, active, place.tab_bar, &mut measurer);
    let first_tab = strip.items[0].rect;
    let point = Point {
        x: first_tab.origin.x + 4.0,
        y: first_tab.origin.y + 4.0,
    };

    app.activate_tab_at(point, &strip);

    assert_eq!(front_tab(&app.groups), 0, "the tab that was clicked is in front");
}

#[test]
fn the_settings_page_starts_on_the_values_in_force() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_highlight_policy(HighlightPolicy {
        max_bytes: 500_000,
        max_lines: 20_000,
    });

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.handle_page_key(&character(","), None));

    let values = app.settings_values();
    assert_eq!(
        values.max_bytes, 500_000,
        "the page shows the limit that is in force"
    );
    assert_eq!(values.max_lines, 20_000);
}

#[test]
fn the_settings_page_changes_the_limit_at_once() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.handle_page_key(&character(","), None));

    app.modifiers = ModifiersState::default();
    // The limit of the size of a file is found by its name.
    let page = app.settings_state.settings_page.as_mut().expect("the page is open");
    page.type_text("语法高亮的大小上限");
    assert_eq!(page.visible().len(), 1, "only the limit is left");
    assert!(app.handle_page_key(&named(NamedKey::ArrowRight), None));

    assert_eq!(
        app.panes[front_tab(&app.groups)].policy.max_bytes,
        1_100_000,
        "the new limit is in force at once"
    );
}

#[test]
fn the_settings_page_takes_every_key_while_it_is_in_front() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.handle_page_key(&character(","), None));
    app.modifiers = ModifiersState::default();

    // A key that is not one of the page's goes into the search box of the
    // page, and not into the document behind it.
    assert!(app.handle_page_key(&character("x"), Some("x")));
    assert_eq!(app.editor().text(), "", "the text is not touched");
    let page = app.settings_state.settings_page.as_ref().expect("the page stays open");
    assert_eq!(page.search(), "x", "the letter is in the search box");
}

#[test]
fn raising_the_limit_brings_the_colours_back() {
    let directory = scratch_dir("raised");
    let file = directory.join("file.rs");
    fs::write(&file, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app_with_layout(&mut app);
    app.pane_mut().set_policy(HighlightPolicy {
        max_bytes: 1,
        max_lines: 1,
    });
    app.pump_syntax();
    assert!(app.panes[front_tab(&app.groups)].degraded, "the file is too big");

    // The limit is raised again.
    app.set_highlight_policy(HighlightPolicy::default());

    assert!(wait_for_syntax(&mut app), "the highlighter answers again");
    assert!(
        !app.panes[front_tab(&app.groups)].degraded,
        "the file is small enough to be coloured again"
    );
    assert!(
        !app.panes[front_tab(&app.groups)].highlights.is_empty(),
        "the text is coloured again"
    );
}

/// A repository with a file in it that the editor can open.
///
/// The file is not one that a language server wants: these checks are
/// about git and not about the server.
///
/// Nothing comes back when git cannot be started here: the checks that
/// need it are not run at all.
fn git_project(name: &str) -> Option<(PathBuf, PathBuf)> {
    if git::git_is_blocked() {
        return None;
    }
    let directory = scratch_dir(name);
    let file = directory.join("notes.txt");
    fs::write(&file, "the first line\n").expect("the file is written");
    git::run(&directory, &["init", "--quiet"]).expect("the repository is made");
    git::run(&directory, &["config", "user.email", "check@example.com"])
        .expect("the email is set");
    git::run(&directory, &["config", "user.name", "check"]).expect("the name is set");
    git::run(&directory, &["add", "notes.txt"]).expect("the file is added");
    git::run(&directory, &["commit", "-m", "the first one"]).expect("the commit is made");
    Some((directory, file))
}

#[test]
fn the_git_panel_opens_and_shows_what_changed() {
    let Some((_, file)) = git_project("git-panel") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();

    let panel = app.git_state.git.as_ref().expect("the panel is open");
    assert_eq!(panel.entries.len(), 1, "the changed file is in the panel");
    assert_eq!(panel.entries[0].path, "notes.txt");
    assert!(!panel.entries[0].staged, "the change is not staged yet");
    assert!(
        panel.diff.contains("the second line"),
        "the difference is in the panel: {}",
        panel.diff
    );
}

#[test]
fn the_letter_s_stages_the_file_that_is_picked() {
    let Some((_, file)) = git_project("git-stage-key") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    assert!(app.handle_git_key(&character("s"), None));

    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert!(panel.entries[0].staged, "the change is staged");
}

/// A repository with a file that has two changes in it.
///
/// The changes are in two places of the file, so that git makes two
/// pieces of them: two changes that are next to each other are one
/// change.
fn git_project_with_two_changes(name: &str) -> Option<(PathBuf, PathBuf)> {
    let (directory, file) = git_project(name)?;
    fs::write(&file, "one\ntwo\nthree\nfour\n").expect("the file is written");
    git::run(&directory, &["add", "notes.txt"]).expect("the file is added");
    git::run(&directory, &["commit", "-m", "the second one"])
        .expect("the commit is made");
    fs::write(&file, "ONE\ntwo\nTHREE\nfour\n").expect("the file is changed");
    Some((directory, file))
}

/// A repository with two branches that went their own ways.
///
/// The two branches changed the same file in different ways, so that a
/// merge of the two cannot be done.
fn git_project_with_two_branches(name: &str) -> Option<(PathBuf, PathBuf)> {
    let (directory, file) = git_project(name)?;
    // The other branch is made first: the two branches part here.
    git::run(&directory, &["branch", "other"]).expect("the branch is made");
    // The branch that is checked out changes the file.
    fs::write(&file, "our line\n").expect("the file is changed");
    git::run(&directory, &["commit", "-am", "ours"]).expect("the commit is made");
    // The other branch changes it in another way.
    git::run(&directory, &["checkout", "other"]).expect("the branch is gone to");
    fs::write(&file, "their line\n").expect("the file is changed");
    git::run(&directory, &["commit", "-am", "theirs"]).expect("the commit is made");
    git::run(&directory, &["checkout", "-"]).expect("the branch is gone back to");
    Some((directory, file))
}

/// The place of the branch that is called `other` in the panel.
fn the_place_of_the_branch(panel: &GitPanel, name: &str) -> Option<usize> {
    panel.branch_items.iter().position(|item| {
        matches!(item, git::BranchItem::Branch(branch) if branch.name == name)
    })
}

/// The text that is in the box that asks for the message of a commit.
fn the_message_in_the_box(app: &NativeApplication) -> String {
    app.git_state
        .commit_box
        .as_ref()
        .map(|box_| box_.text().to_owned())
        .unwrap_or_default()
}

#[test]
fn the_letter_a_changes_the_message_of_the_last_commit() {
    let Some((directory, file)) = git_project("git-amend-panel") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.open_git_panel();
    // The letter a asks for the new message of the last commit.
    app.handle_git_key(&character("a"), None);
    assert!(app.git_state.commit_box.is_some(), "the box asks for the message");
    app.handle_git_key(&character("n"), None);
    app.handle_git_key(&character("e"), None);
    app.handle_git_key(&named(NamedKey::Enter), None);

    let commits = git::commits(&directory, 1).expect("the commits are read");
    assert_eq!(commits[0].message, "ne", "the message of the last commit changed");
    // There is still only one commit: it was made again, not made twice.
    assert_eq!(git::commits(&directory, 10).expect("the commits are read").len(), 1);
}

#[test]
fn the_message_of_a_commit_is_remembered() {
    let Some((directory, file)) = git_project("git-commit-message") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    // The file goes into the staging area.
    app.handle_git_key(&character("s"), None);
    // The letter c opens the box that asks for the message.
    app.handle_git_key(&character("c"), None);
    assert!(app.git_state.commit_box.is_some(), "the box asks for the message");
    app.handle_git_key(&character("fix: 修好空指针"), None);
    app.handle_git_key(&named(NamedKey::Enter), None);

    let commits = git::commits(&directory, 1).expect("the commits are read");
    assert_eq!(commits[0].message, "fix: 修好空指针", "the commit is made");
    // The message is remembered: the next commit of this repository may
    // want the same words.
    let root = app.the_root_of_the_session().expect("the repository is there");
    assert_eq!(
        app.session_state.commit_messages.the_messages_of(&root),
        &["fix: 修好空指针".to_owned()]
    );
}

#[test]
fn the_up_and_down_keys_walk_through_the_messages_that_were_written() {
    let Some((_, file)) = git_project("git-commit-history") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    let root = app.the_root_of_the_session().expect("the repository is there");
    app.session_state
        .commit_messages
        .remember(&root, "fix: 修好空指针");
    app.session_state
        .commit_messages
        .remember(&root, "feat: 加上命令面板");

    // The letter c opens the box that asks for the message.
    app.handle_git_key(&character("c"), None);
    assert!(app.git_state.commit_box.is_some(), "the box asks for the message");

    // The up key goes to the newest message, and then to the one before.
    app.handle_git_key(&named(NamedKey::ArrowUp), None);
    assert_eq!(the_message_in_the_box(&app), "feat: 加上命令面板");
    app.handle_git_key(&named(NamedKey::ArrowUp), None);
    assert_eq!(the_message_in_the_box(&app), "fix: 修好空指针");
    // The oldest message is the oldest one there is.
    app.handle_git_key(&named(NamedKey::ArrowUp), None);
    assert_eq!(the_message_in_the_box(&app), "fix: 修好空指针");

    // The down key goes back to the newer messages.
    app.handle_git_key(&named(NamedKey::ArrowDown), None);
    assert_eq!(the_message_in_the_box(&app), "feat: 加上命令面板");
    app.handle_git_key(&named(NamedKey::ArrowDown), None);
    assert_eq!(
        the_message_in_the_box(&app),
        "",
        "the text that was being written comes back"
    );
}

#[test]
fn what_the_person_writes_is_not_a_message_of_the_history() {
    let Some((_, file)) = git_project("git-commit-history-typed") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    let root = app.the_root_of_the_session().expect("the repository is there");
    app.session_state
        .commit_messages
        .remember(&root, "fix: 修好空指针");
    app.handle_git_key(&character("c"), None);
    app.handle_git_key(&named(NamedKey::ArrowUp), None);
    assert_eq!(the_message_in_the_box(&app), "fix: 修好空指针");

    // The person types: the message of the history is not what is in the
    // box any more.
    app.handle_git_key(&character("x"), None);
    assert_eq!(the_message_in_the_box(&app), "fix: 修好空指针x");
    assert!(
        app.git_state.commit_box_history.is_none(),
        "the walk through the history is over"
    );
}

#[test]
fn the_message_that_the_agent_wrote_lands_in_the_box() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    // The answer of the agent is not the message: there is talk around it.
    let answer = "Sure, here it is:\n\n```\nfix: 修好空指针\n```\n";
    assert!(app.put_the_message_into_the_box(answer), "the message is found");
    assert_eq!(the_message_in_the_box(&app), "fix: 修好空指针");
    // The commit is not made straight away: the message is in a box that
    // can be changed.
    assert!(!app.git_state.commit_box_is_an_amend);
    assert!(
        app.git_state.commit_box_history.is_none(),
        "the message is not one of the history"
    );
}

#[test]
fn an_answer_without_a_message_does_not_open_the_box() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    assert!(!app.put_the_message_into_the_box("   "), "there is no message");
    assert!(app.git_state.commit_box.is_none(), "no box was opened");
}

#[test]
fn the_answer_of_another_question_does_not_land_in_the_box() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.git_state.waiting_for_the_message = true;

    // Another question is asked: the box is not waiting for its answer.
    app.start_agent_turn_with_prompt("hello".to_owned());
    assert!(
        !app.git_state.waiting_for_the_message,
        "the box is not waiting for an answer that is not its own"
    );
}

#[test]
fn the_letter_z_puts_the_changes_away_and_x_takes_them_back() {
    let Some((_, file)) = git_project("git-stash-panel") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.open_git_panel();
    app.handle_git_key(&character("z"), None);

    // The changes are not on the disk any more.
    let text = fs::read_to_string(&file).expect("the file is read");
    assert_eq!(text.replace("\r\n", "\n"), "the first line\n");
    // The panel says that something is waiting.
    let put_away = {
        let panel = app.git_state.git.as_ref().expect("the panel is open");
        panel.stashes.len()
    };
    assert_eq!(put_away, 1, "one thing is put away");

    // The changes come back.
    app.handle_git_key(&character("x"), None);
    let text = fs::read_to_string(&file).expect("the file is read");
    assert_eq!(text.replace("\r\n", "\n"), "the second line\n");
}

#[test]
fn a_branch_can_be_merged_from_the_panel() {
    let Some((_, file)) = git_project_with_two_branches("git-merge-panel") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    // The letter b opens the page of the branches.
    app.handle_git_key(&character("b"), None);
    let place = {
        let panel = app.git_state.git.as_ref().expect("the panel is open");
        the_place_of_the_branch(panel, "other").expect("the branch is there")
    };
    for _ in 0..place {
        app.handle_git_key(&named(NamedKey::ArrowDown), None);
    }
    // The letter m merges the branch that is picked.
    app.handle_git_key(&character("m"), None);
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("合并不了"), "got {status}");

    // The merge that did not finish can be taken back.
    app.handle_git_key(&character("b"), None);
    app.handle_git_key(&character("k"), None);
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("放回来了"), "got {status}");
}

#[test]
fn the_three_sides_are_shown_when_two_branches_are_compared() {
    let Some((_, file)) = git_project_with_two_branches("git-three-ways-panel") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    app.handle_git_key(&character("b"), None);
    let place = {
        let panel = app.git_state.git.as_ref().expect("the panel is open");
        the_place_of_the_branch(panel, "other").expect("the branch is there")
    };
    for _ in 0..place {
        app.handle_git_key(&named(NamedKey::ArrowDown), None);
    }
    // The letter d shows the three sides of the change.
    app.handle_git_key(&character("d"), None);

    let panel = app.git_state.git.as_ref().expect("the panel is open");
    let three = panel.three_ways.as_ref().expect("the three sides are there");
    assert!(!three.base.is_empty(), "the two branches have a commit in common");
    assert!(three.ours.contains("our line"), "got {}", three.ours);
    assert!(!three.ours.contains("their line"), "got {}", three.ours);
    assert!(three.theirs.contains("their line"), "got {}", three.theirs);
    assert!(!three.theirs.contains("our line"), "got {}", three.theirs);
}

#[test]
fn the_enter_key_opens_the_pieces_of_the_change_of_the_file_that_is_picked() {
    let Some((_, file)) = git_project_with_two_changes("git-hunks-page") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    assert!(app.handle_git_key(&named(NamedKey::Enter), None));

    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert_eq!(panel.view(), GitView::Hunks, "the pieces are shown");
    assert_eq!(panel.hunks.len(), 2, "the change has two pieces");
}

#[test]
fn one_piece_of_the_change_can_be_staged_from_the_panel() {
    let Some((directory, file)) = git_project_with_two_changes("git-hunks-stage") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.open_git_panel();
    app.handle_git_key(&named(NamedKey::Enter), None);
    // The letter s stages the piece that is picked, not the whole file.
    assert!(app.handle_git_key(&character("s"), None));

    // The staging area has the first change and not the second one.
    let staged = git::diff(&directory, "notes.txt", true).expect("the diff is read");
    assert!(staged.contains("ONE"), "got {staged}");
    assert!(!staged.contains("THREE"), "got {staged}");

    // The file on the disk is not touched.
    let text = fs::read_to_string(&file).expect("the file is read");
    assert_eq!(text, "ONE\ntwo\nTHREE\nfour\n");
}

#[test]
fn one_piece_of_the_change_can_be_left_out_of_the_staging_area_from_the_panel() {
    let Some((directory, file)) = git_project_with_two_changes("git-hunks-unstage") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    // The letter s stages the whole file: the file is picked on the page
    // of the files.
    app.handle_git_key(&character("s"), None);
    app.handle_git_key(&named(NamedKey::Enter), None);

    // Now the piece that is picked is a staged one, and the letter u
    // takes it out of the staging area.
    let (view, is_staged) = {
        let panel = app.git_state.git.as_ref().expect("the panel is still open");
        (panel.view(), panel.hunks[0].staged)
    };
    assert_eq!(view, GitView::Hunks);
    assert!(is_staged, "the first piece is staged");
    assert!(app.handle_git_key(&character("u"), None));

    let staged = git::diff(&directory, "notes.txt", true).expect("the diff is read");
    assert!(!staged.contains("ONE"), "got {staged}");
    assert!(staged.contains("THREE"), "got {staged}");
}

#[test]
fn the_panel_commits_what_was_staged() {
    let Some((directory, file)) = git_project("git-commit-key") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    app.handle_git_key(&character("s"), None);
    // C opens the box that asks for the message of the commit.
    app.handle_git_key(&character("c"), None);
    assert!(app.git_state.commit_box.is_some(), "the box asks for the message");

    app.handle_git_key(&character("o"), None);
    app.handle_git_key(&character("k"), None);
    app.handle_git_key(&named(NamedKey::Enter), None);

    assert!(app.git_state.commit_box.is_none(), "the box is closed");
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("提交了"), "got {status}");
    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert!(panel.entries.is_empty(), "got {:?}", panel.entries);

    // The commit is really in the repository.
    let said = git::run(&directory, &["log", "--oneline"]).expect("the log is read");
    assert!(said.contains("ok"), "got {said}");
}

/// The tasks of a project, as they are written in the file of the tasks.
    const THE_TASKS: &str = r#"{
      "version": "2.0.0",
      "tasks": [
        {
          "label": "build",
          "type": "shell",
          "command": "echo building",
          "group": { "kind": "build", "isDefault": true }
        },
        { "label": "first", "type": "shell", "command": "echo first" },
        { "label": "second", "type": "shell", "command": "echo second", "dependsOn": ["first"] }
      ]
    }"#;

/// An application with a project that has a file of tasks.
fn app_with_tasks(name: &str, tasks: &str) -> NativeApplication {
    let root = scratch_dir(name);
    fs::create_dir_all(root.join(".vscode")).expect("the folder is made");
    fs::write(root.join(".vscode").join("tasks.json"), tasks).expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.open_project_folder(&root));
    app
}

/// Waits for the tasks that are running to be done.
fn wait_for_the_tasks(app: &mut NativeApplication) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        app.pump_task();
        let running = app
            .tasks_state
            .task
            .as_ref()
            .is_some_and(|task| task.is_running());
        if !running && app.tasks_state.queue.is_empty() {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the task did not finish in time"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// The task with that name, of the file of the tasks.
fn the_task(app: &NativeApplication, label: &str) -> tasks_json::TaskDefinition {
    app.tasks_state
        .task_definitions
        .tasks
        .iter()
        .find(|task| task.label == label)
        .cloned()
        .expect("the task is in the file")
}

#[test]
fn the_tasks_of_the_file_are_in_the_picker() {
    let mut app = app_with_tasks("tasks-picker", THE_TASKS);
    app.open_the_task_picker();
    let picker = app.tasks_state.task_picker.as_ref().expect("the picker is open");
    let labels: Vec<&str> = picker.rows().iter().map(|row| row.label.as_str()).collect();
    assert_eq!(labels, vec!["build", "first", "second"]);
}

#[test]
fn the_default_build_task_of_the_file_is_the_one_that_runs() {
    let mut app = app_with_tasks("tasks-build", THE_TASKS);
    app.start_build_task();
    assert_eq!(
        app.tasks_state.task_title, "echo building",
        "the task of the file is the one that runs, not the guess of the manifest"
    );
}

#[test]
fn the_task_that_another_one_depends_on_runs_first() {
    let mut app = app_with_tasks("tasks-depends-on", THE_TASKS);
    let definition = the_task(&app, "second");
    app.run_the_task(&definition);
    assert_eq!(
        app.tasks_state.task_title, "echo first",
        "the task that is depended on runs first"
    );
    // The other one runs after it.
    wait_for_the_tasks(&mut app);
    assert_eq!(app.tasks_state.task_title, "echo second");
}

#[test]
fn the_problems_of_a_task_are_in_the_problems_panel() {
        let tasks = r#"{
          "version": "2.0.0",
          "tasks": [
            {
              "label": "check",
              "type": "shell",
              "command": "echo notes.txt:7: something is wrong",
              "problemMatcher": {
                "owner": "my-tool",
                "pattern": {
                  "regexp": "^(.*):(\\d+): (.*)$",
                  "file": 1,
                  "line": 2,
                  "message": 3
                }
              }
            }
          ]
        }"#;
    let mut app = app_with_tasks("tasks-problems", tasks);
    let definition = the_task(&app, "check");
    app.run_the_task(&definition);
    wait_for_the_tasks(&mut app);

    assert_eq!(app.tasks_state.problems.len(), 1, "the problem is found");
    let problem = &app.tasks_state.problems[0];
    assert_eq!(problem.line, 7);
    assert_eq!(problem.message, "something is wrong");
    assert_eq!(problem.source, "my-tool");
    // The problem is in the panel of the problems.
    let rows = app.diagnostic_rows();
    assert!(
        rows.iter().any(|row| row.title.contains("something is wrong")),
        "got {rows:?}"
    );
}

#[test]
fn the_filter_of_the_panel_narrows_the_problems_of_a_task_down() {
        let tasks = r#"{
          "version": "2.0.0",
          "tasks": [
            {
              "label": "check",
              "type": "shell",
              "command": "echo notes.txt:7: something is wrong",
              "problemMatcher": {
                "owner": "my-tool",
                "pattern": {
                  "regexp": "^(.*):(\\d+): (.*)$",
                  "file": 1,
                  "line": 2,
                  "message": 3
                }
              }
            }
          ]
        }"#;
    let mut app = app_with_tasks("tasks-problems-filtered", tasks);
    let definition = the_task(&app, "check");
    app.run_the_task(&definition);
    wait_for_the_tasks(&mut app);
    assert_eq!(app.tasks_state.problems.len(), 1, "the problem is found");

    // The filter of the panel hides the problems of a task as well: the
    // needle is a word that is in neither the path nor the message.
    app.layout_state.problem_filter.look_for('z');
    let rows = app.diagnostic_rows();
    assert!(
        rows.iter().any(|row| row.title.contains("没有匹配的问题")),
        "got {rows:?}"
    );
}

#[test]
fn an_empty_message_is_not_committed() {
    let Some((_, file)) = git_project("git-empty-message") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    app.handle_git_key(&character("s"), None);
    app.handle_git_key(&character("c"), None);
    app.handle_git_key(&named(NamedKey::Enter), None);

    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("不能是空的"), "got {status}");
}

#[test]
fn the_space_bar_goes_into_the_message_of_the_commit() {
    let Some((_, file)) = git_project("git-commit-space") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    app.handle_git_key(&character("s"), None);
    app.handle_git_key(&character("c"), None);
    assert!(app.git_state.commit_box.is_some(), "the box asks for the message");

    // The window system names the space bar: without it no message could
    // have a word in it.
    app.handle_git_key(&named(NamedKey::Space), None);
    app.handle_git_key(&character("o"), None);
    app.handle_git_key(&character("k"), None);

    let typed = app.git_state.commit_box
        .as_ref()
        .expect("the box is open")
        .text()
        .to_owned();
    assert_eq!(typed, " ok");
}

#[test]
fn the_letter_u_takes_the_file_out_of_the_staging_area() {
    let Some((_, file)) = git_project("git-unstage-key") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    app.handle_git_key(&character("s"), None);
    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert!(panel.entries[0].staged, "the change is staged");

    assert!(app.handle_git_key(&character("u"), None));

    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert_eq!(panel.entries.len(), 1, "the file is still there");
    assert!(
        !panel.entries[0].staged,
        "the change is not staged any more"
    );
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("取消暂存"), "got {status}");
}

#[test]
fn the_letter_u_says_so_when_there_is_nothing_to_unstage() {
    let Some((_, file)) = git_project("git-unstage-nothing") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    assert!(app.handle_git_key(&character("u"), None));

    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("没有暂存"), "got {status}");
}

#[test]
fn the_letter_l_shows_the_commits_of_the_repository() {
    let Some((_, file)) = git_project("git-log-key") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    assert!(app.handle_git_key(&character("l"), None));

    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert_eq!(panel.view(), GitView::Commits, "the commits are shown");
    assert_eq!(panel.commits.len(), 1, "there is one commit");
    assert_eq!(panel.commits[0].message, "the first one");
    assert!(
        panel.diff.contains("the first line"),
        "what the commit changed is shown: {}",
        panel.diff
    );

    // The escape key goes back to the files, and the panel stays open.
    assert!(app.handle_git_key(&named(NamedKey::Escape), None));
    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert_eq!(panel.view(), GitView::Files, "the files are shown again");
    assert_eq!(panel.entries.len(), 1, "the changed file is still there");
}

/// A repository with a file in it and a remote of its own.
///
/// The remote is a bare repository on this machine: the checks push to it
/// and fetch from it without asking anything of the network.
fn git_project_with_a_remote(name: &str) -> Option<(PathBuf, PathBuf)> {
    let (directory, file) = git_project(name)?;
    let remote = scratch_dir(&format!("{name}-remote"));
    git::run(&remote, &["init", "--quiet", "--bare"]).expect("the remote is made");
    git::run(
        &directory,
        &["remote", "add", "origin", &remote.to_string_lossy()],
    )
    .expect("the remote is added");
    Some((directory, file))
}

#[test]
fn the_git_branch_command_opens_the_branches() {
    let Some((_, file)) = git_project("git-branch-command") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // Ctrl+Alt+B is the key of the command that shows the branches.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::ALT;
    assert!(app.run_the_command_of_the_key(&character("b")));
    app.modifiers = ModifiersState::default();

    let panel = app.git_state.git.as_ref().expect("the panel is open");
    assert_eq!(panel.view(), GitView::Branches, "the branches are shown");
}

#[test]
fn the_git_branch_view_shows_the_branches_and_the_remotes() {
    let Some((_, file)) = git_project_with_a_remote("git-branch-view") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    assert!(app.handle_git_key(&character("b"), None));

    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert_eq!(panel.view(), GitView::Branches, "the branches are shown");
    assert!(
        panel
            .branch_items
            .iter()
            .any(|item| matches!(item, git::BranchItem::Remote(_))),
        "the remote is in the list: {:?}",
        panel.branch_items
    );
    assert!(!panel.current_branch.is_empty(), "the branch is known");
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("分支"), "got {status}");
}

#[test]
fn the_git_branch_view_goes_back_to_the_changed_files() {
    let Some((_, file)) = git_project("git-branch-back") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    app.handle_git_key(&character("b"), None);
    assert!(app.handle_git_key(&character("b"), None));

    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert_eq!(panel.view(), GitView::Files, "the files are shown again");
}

#[test]
fn the_git_state_line_says_which_branch_the_program_is_on() {
    let Some((_, file)) = git_project("git-branch-state") else {
        return;
    };

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let branch = app.git_state.current_branch.clone().expect("the branch is known");
    assert!(!branch.is_empty(), "the branch has a name");
}

#[test]
fn a_git_branch_can_be_made_from_the_panel() {
    let Some((directory, file)) = git_project("git-new-branch") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    app.handle_git_key(&character("b"), None);
    app.handle_git_key(&character("n"), None);
    assert!(app.git_state.git_box.is_some(), "the box asks for the name");

    for letter in ["t", "h", "e"] {
        app.handle_git_box_key(&character(letter), None);
    }
    app.handle_git_box_key(&named(NamedKey::Enter), None);

    assert!(app.git_state.git_box.is_none(), "the box is closed");
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("建了"), "got {status}");
    let said = git::run(&directory, &["branch", "--list", "the"]).expect("the branches are read");
    assert!(said.contains("the"), "got {said}");
}

#[test]
fn a_git_branch_can_be_gone_to_from_the_panel() {
    let Some((directory, file)) = git_project("git-switch-branch") else {
        return;
    };
    // Another branch is made, and the first one is gone back to.
    let first = git::current_branch(&directory).expect("the branch is known");
    git::create_branch(&directory, "the-other").expect("the branch is made");
    git::switch_to(&directory, &first).expect("the branch is gone to");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    app.handle_git_key(&character("b"), None);

    // The other branch is picked: the list is walked until it is there.
    for _ in 0..8 {
        let picked = app.git_state.git
            .as_ref()
            .expect("the panel is open")
            .selected_branch()
            .map(|branch| branch.name.clone());
        if picked.as_deref() == Some("the-other") {
            break;
        }
        app.handle_git_key(&named(NamedKey::ArrowDown), None);
    }
    app.handle_git_key(&named(NamedKey::Enter), None);

    let now = git::current_branch(&directory).expect("the branch is known");
    assert_eq!(now, "the-other", "the branch is gone to");
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("切到"), "got {status}");
}

#[test]
fn the_git_push_is_asked_for_first() {
    let Some((_, file)) = git_project_with_a_remote("git-push-ask") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    app.handle_git_key(&character("b"), None);
    app.handle_git_key(&character("p"), None);

    let asking = app.git_state.git_box.as_ref().expect("the box asks first");
    assert!(
        matches!(asking.asking, git::GitAsking::Push { .. }),
        "got {:?}",
        asking.asking
    );

    // The escape key leaves it alone: nothing is pushed.
    app.handle_git_box_key(&named(NamedKey::Escape), None);
    assert!(app.git_state.git_box.is_none(), "the box is closed");
}

#[test]
fn the_git_push_says_so_when_there_is_no_remote() {
    let Some((_, file)) = git_project("git-push-no-remote") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    app.handle_git_key(&character("b"), None);
    app.handle_git_key(&character("p"), None);

    assert!(app.git_state.git_box.is_none(), "there is nothing to confirm");
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("没有远端"), "got {status}");
}

#[test]
fn the_command_box_asks_for_a_command_and_remembers_it() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    // Ctrl+Shift+U is the key of the command that asks for a command.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("u")));
    assert!(app.panels_state.command_box.is_some(), "the box asks for a command");
    app.modifiers = ModifiersState::default();

    for letter in ["c", "a", "t"] {
        app.handle_command_key(&character(letter), None);
    }
    let typed = app.panels_state.command_box
        .as_ref()
        .expect("the box is open")
        .text()
        .to_owned();
    assert_eq!(typed, "cat");

    // Enter runs it. There is no file, so the editor says that it does
    // not know where to run it -- and the command is kept anyway.
    app.handle_command_key(&named(NamedKey::Enter), None);
    assert!(app.panels_state.command_box.is_none(), "the box is closed");
    assert_eq!(app.search_state.command_history, vec!["cat".to_owned()]);
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("不知道在哪儿跑"), "got {status}");

    // The next time the box opens, the command is there: the up key
    // walks the history.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("u")));
    app.modifiers = ModifiersState::default();
    app.handle_command_key(&named(NamedKey::ArrowUp), None);
    let typed = app.panels_state.command_box
        .as_ref()
        .expect("the box is open")
        .text()
        .to_owned();
    assert_eq!(typed, "cat");
}

#[test]
fn a_command_that_is_not_written_is_not_run() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("u")));
    app.modifiers = ModifiersState::default();

    app.handle_command_key(&named(NamedKey::Enter), None);
    assert!(app.search_state.command_history.is_empty(), "nothing was run");
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("不能是空的"), "got {status}");
}

#[test]
fn the_command_box_takes_every_key_while_it_is_open() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("u")));
    app.modifiers = ModifiersState::default();

    // A key that is not the box's is swallowed by the box: the document
    // behind it must not see it.
    assert!(app.handle_command_key(&character("x"), None));
    assert_eq!(app.editor().text(), "", "the text is not touched");
    assert!(app.panels_state.command_box.is_some(), "the box stays open");
}

#[test]
fn the_close_tab_key_closes_the_tab_that_is_in_front() {
    let directory = scratch_dir("close-tab");
    let first = directory.join("one.txt");
    let second = directory.join("two.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first)).expect("the application starts");
    app.open_file(&second);
    assert_eq!(app.tabs_state.tabs.len(), 2, "two tabs are open");

    // Ctrl+W is the key of the command that closes the tab.
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("w")));
    assert_eq!(app.tabs_state.tabs.len(), 1, "the tab in front is closed");
}

#[test]
fn the_palette_key_opens_the_panel_of_the_commands() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.handle_palette_key(&character("p"), None));
    let palette = app.search_state.palette.as_ref().expect("the panel is open");
    assert!(!palette.is_empty(), "the editor has commands to show");

    // The keys go to the panel while it is open.
    app.modifiers = ModifiersState::default();
    assert!(app.handle_palette_key(&character("x"), Some("x")));
    let palette = app.search_state.palette.as_ref().expect("the panel is open");
    assert_eq!(palette.input().text(), "x");
}

#[test]
fn a_command_that_is_picked_in_the_panel_runs() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.handle_palette_key(&character("p"), None));
    app.modifiers = ModifiersState::default();

    // Write the name of the command that opens the settings.
    for letter in ["s", "e", "t", "t"] {
        app.handle_palette_key(&character(letter), Some(letter));
    }
    let palette = app.search_state.palette.as_ref().expect("the panel is open");
    // The word is found in more than one command — the panel is fuzzy —
    // but the command that opens the settings is the one that matches the
    // word best, so it is the one that is picked.
    assert_eq!(
        palette.rows().first().map(|row| row.command.id.as_str()),
        Some("workbench.settings"),
        "the command that matches the word best comes first"
    );

    // Enter runs it: the settings panel opens.
    app.handle_palette_key(&named(NamedKey::Enter), None);
    assert!(app.search_state.palette.is_none(), "the panel of the commands is closed");
    assert!(app.settings_state.settings_page.is_some(), "the command ran");
}

#[test]
fn the_escape_key_closes_the_panel_of_the_commands() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.handle_palette_key(&character("p"), None));
    app.modifiers = ModifiersState::default();

    assert!(app.handle_palette_key(&named(NamedKey::Escape), None));
    assert!(app.search_state.palette.is_none(), "the panel is closed");
}

#[test]
fn the_places_of_a_snippet_that_share_a_number_are_filled_in_together() {
    let directory = scratch_dir("snippet-places");
    let file = directory.join("main.rs");
    fs::write(&file, "let a = 1;\nlet b = 2;\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // A `$1` that is written twice: the two places are one step of the
    // walk, and what is typed stands in both of them.
    app.language_state.snippet = completion::SnippetSession::new(vec![
        completion::SnippetPlaceholder {
            index: 1,
            start: 4,
            end: 7,
        },
        completion::SnippetPlaceholder {
            index: 1,
            start: 15,
            end: 18,
        },
    ]);

    assert!(app.handle_snippet_key(&named(NamedKey::Tab)));
    let editor = &app.panes[front_tab(&app.groups)].editor;
    assert_eq!(
        editor.selection_ranges(),
        [TextOffset(4)..TextOffset(7), TextOffset(15)..TextOffset(18)],
        "the two places are picked together"
    );
    // The status bar says how many steps there are: the two places that
    // share the number are one step.
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("1/1"), "got {status}");
}

#[test]
fn a_command_that_needs_something_it_does_not_have_says_why() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    // No file is open: the commands that need one cannot be used.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(!app.run_the_command_of_the_key(&character("b")));
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("没有打开的文件"), "got {status}");
}

/// An application in development mode, with its log in a folder of its
/// own.
fn app_in_development_mode(name: &str) -> (NativeApplication, PathBuf) {
    let directory = scratch_dir(name);
    let log = directory.join("editor.log");
    let app = NativeApplication::in_development_mode(None, log.clone())
        .expect("the application starts");
    (app, log)
}

#[test]
fn the_development_mode_writes_what_the_editor_says() {
    let (mut app, log) = app_in_development_mode("dev-mode-log");
    app.status = Some("编辑器说了一句话".to_owned());
    app.log_the_status_if_it_changed();

    let text = fs::read_to_string(&log).expect("the log is read");
    assert!(text.contains("编辑器说了一句话"), "got {text}");
}

#[test]
fn the_status_is_written_to_the_log_once_per_change() {
    let (mut app, log) = app_in_development_mode("dev-mode-once");
    app.status = Some("一句话".to_owned());
    app.log_the_status_if_it_changed();
    app.log_the_status_if_it_changed();
    app.log_the_status_if_it_changed();

    let text = fs::read_to_string(&log).expect("the log is read");
    assert_eq!(text.matches("一句话").count(), 1, "got {text}");
}

#[test]
fn an_editor_that_is_not_in_development_mode_writes_no_log() {
    let app = NativeApplication::new(None).expect("the application starts");
    assert!(app.dev_state.dev_log.is_none(), "there is no log without the mode");
    assert!(!app.dev_state.dev, "the editor is not in development mode");
}

#[test]
fn the_developer_key_opens_the_panel_that_shows_the_inside() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("d")));
    assert!(app.dev_state.developer.is_some(), "the panel is open");
}

#[test]
fn the_developer_panel_says_what_the_editor_is_made_of() {
    let app = NativeApplication::new(None).expect("the application starts");
    let lines = app.developer_lines();
    let text: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    assert!(
        text.iter().any(|line| line.contains("editor.format")),
        "the commands are listed: {text:?}"
    );
    assert!(
        text.iter().any(|line| line.contains("键位冲突")),
        "the conflicts are named: {text:?}"
    );
}

#[test]
fn the_developer_panel_says_that_the_editor_is_not_in_development_mode() {
    let app = NativeApplication::new(None).expect("the application starts");
    let lines = app.developer_lines();
    let text: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    assert!(
        text.iter().any(|line| line.contains("没有以开发模式启动")),
        "the panel says why: {text:?}"
    );
}

#[test]
fn the_escape_key_closes_the_developer_panel() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("d")));
    assert!(app.handle_developer_key(&named(NamedKey::Escape), 1.0));
    assert!(app.dev_state.developer.is_none(), "the panel is closed");
}

#[test]
fn a_panel_that_is_open_takes_every_key() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("d")));
    // A key that is not the panel's is swallowed by the panel: the
    // document behind it must not see it.
    assert!(app.handle_developer_key(&character("x"), 1.0));
    assert!(app.dev_state.developer.is_some(), "the panel stays open");
}

#[test]
fn the_page_of_the_keys_lists_the_commands_with_their_keys() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_shortcuts();
    let page = app.settings_state.shortcuts_page.as_ref().expect("the page is open");
    let rows = page.rows();
    assert!(rows.len() > 2, "the commands are there");
    assert!(
        rows.iter().any(|row| row.title.contains("格式化文档")),
        "a command is listed with its name"
    );
    assert!(
        rows.iter().any(|row| row.key.contains("Alt+Shift+F")),
        "the key of the command is there"
    );
    assert!(
        rows.iter().any(|row| row.key.contains("Ctrl+Shift+P")),
        "the key of the palette is there"
    );
}

#[test]
fn a_chord_of_a_command_is_not_typed_into_the_page() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_settings();
    app.modifiers = ModifiersState::CONTROL;
    // Ctrl+W closes the tab: it is not a letter for the page.
    assert!(
        !app.handle_page_key(&character("w"), None),
        "the chord is the command's"
    );
    assert_eq!(
        app.settings_state.settings_page
            .as_ref()
            .expect("the page is open")
            .search(),
        "",
        "the letter of the chord did not go into the search box"
    );
    app.modifiers = ModifiersState::default();
}

#[test]
fn a_key_is_given_to_a_command_on_the_page_of_the_keys() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_shortcuts();
    let index = app.settings_state.shortcuts_page
        .as_ref()
        .expect("the page is open")
        .rows()
        .iter()
        .position(|row| row.title.contains("格式化文档"))
        .expect("the command is listed");
    let page = app.settings_state.shortcuts_page.as_mut().expect("the page is open");
    for _ in 0..index {
        page.move_selection(1);
    }
    // Enter waits for the new key.
    app.handle_page_key(&named(NamedKey::Enter), None);
    assert!(
        app.settings_state.shortcuts_page
            .as_ref()
            .expect("the page is open")
            .recording(),
        "the page waits for a key"
    );
    app.modifiers = ModifiersState::CONTROL | ModifiersState::ALT;
    assert!(app.handle_page_key(&character("k"), None));
    app.modifiers = ModifiersState::default();

    let pressed = commands::PressedKey {
        letter: Some('k'),
        ctrl: true,
        alt: true,
        ..commands::PressedKey::default()
    };
    assert_eq!(
        app.commands.by_key(&pressed).map(|command| command.id.as_str()),
        Some("editor.format"),
        "the command has the new key"
    );
    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("Ctrl+Alt+K"), "got {said}");
    assert!(
        !app.settings_state.shortcuts_page
            .as_ref()
            .expect("the page is open")
            .recording(),
        "the page has its answer"
    );
}

/// Opens the page of the keys, with the command that is named picked.
fn the_page_of_the_keys(app: &mut NativeApplication, title: &str) {
    app.open_shortcuts();
    let index = app.settings_state.shortcuts_page
        .as_ref()
        .expect("the page is open")
        .rows()
        .iter()
        .position(|row| row.title.contains(title))
        .expect("the command is listed");
    let page = app.settings_state.shortcuts_page.as_mut().expect("the page is open");
    for _ in 0..index {
        page.move_selection(1);
    }
}

#[test]
fn the_key_that_is_changed_is_written_into_the_file_of_the_user() {
    let directory = scratch_dir("keybindings-written");
    let file = directory.join("notes.txt");
    fs::write(&file, "the first line\n").expect("the file is written");
    // The file of the keys of the user is not the file of the project.
    let user = scratch_dir("keybindings-written-user").join("keybindings.json");
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.settings_state.keybindings_path = Some(user.clone());

    the_page_of_the_keys(&mut app, "格式化文档");
    // Enter waits for the new key.
    app.handle_page_key(&named(NamedKey::Enter), None);
    app.modifiers = ModifiersState::CONTROL | ModifiersState::ALT;
    assert!(app.handle_page_key(&character("k"), None));
    app.modifiers = ModifiersState::default();

    let written = fs::read_to_string(&user).expect("the key is written down");
    assert!(written.contains("editor.format"), "got {written}");
    assert!(written.contains("ctrl+alt+k"), "got {written}");
    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("已写进"), "got {said}");
}

#[test]
fn the_key_that_was_changed_is_the_key_the_next_run_has() {
    let directory = scratch_dir("keybindings-next-run");
    let file = directory.join("notes.txt");
    fs::write(&file, "the first line\n").expect("the file is written");
    let user = scratch_dir("keybindings-next-run-user").join("keybindings.json");
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.settings_state.keybindings_path = Some(user.clone());

    the_page_of_the_keys(&mut app, "格式化文档");
    app.handle_page_key(&named(NamedKey::Enter), None);
    app.modifiers = ModifiersState::CONTROL | ModifiersState::ALT;
    assert!(app.handle_page_key(&character("k"), None));
    app.modifiers = ModifiersState::default();

    // The next run reads the file of the user and puts the keys in.
    let changes = keybindings::read(&user);
    assert!(changes.errors.is_empty(), "got {:?}", changes.errors);
    let mut next = NativeApplication::new(Some(file)).expect("the application starts");
    let errors = keybindings::apply(&mut next.commands, &changes.bindings);
    assert!(errors.is_empty(), "got {errors:?}");
    let pressed = commands::PressedKey {
        letter: Some('k'),
        ctrl: true,
        alt: true,
        ..commands::PressedKey::default()
    };
    assert_eq!(
        next.commands.by_key(&pressed).map(|command| command.id.as_str()),
        Some("editor.format"),
        "the next run has the key that was changed"
    );
}

#[test]
fn a_file_of_keys_that_cannot_be_written_is_said_out_loud() {
    let directory = scratch_dir("keybindings-cannot-write");
    let file = directory.join("notes.txt");
    fs::write(&file, "the first line\n").expect("the file is written");
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    // The folder of the file of the keys is the file itself: the key
    // cannot be written there.
    app.settings_state.keybindings_path = Some(file.join("keybindings.json"));

    the_page_of_the_keys(&mut app, "格式化文档");
    app.handle_page_key(&named(NamedKey::Enter), None);
    app.modifiers = ModifiersState::CONTROL | ModifiersState::ALT;
    assert!(app.handle_page_key(&character("k"), None));
    app.modifiers = ModifiersState::default();

    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("没有写进文件"), "got {said}");
    // The key is the new one in the editor all the same.
    let pressed = commands::PressedKey {
        letter: Some('k'),
        ctrl: true,
        alt: true,
        ..commands::PressedKey::default()
    };
    assert_eq!(
        app.commands.by_key(&pressed).map(|command| command.id.as_str()),
        Some("editor.format"),
        "the command has the new key"
    );
}

#[test]
fn a_change_of_a_key_without_a_file_to_write_it_in_is_said_out_loud() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    the_page_of_the_keys(&mut app, "格式化文档");
    app.handle_page_key(&named(NamedKey::Enter), None);
    assert!(app.handle_page_key(&character("k"), None));

    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("没有写进文件"), "got {said}");
}

#[test]
fn the_keys_of_the_file_are_in_force_when_the_editor_starts() {
    let directory = scratch_dir("keybindings-start");
    let file = directory.join("notes.txt");
    fs::write(&file, "the first line\n").expect("the file is written");
    fs::write(
        directory.join("keybindings.json"),
        r#"[{ "key": "ctrl+alt+j", "command": "editor.find" }]"#,
    )
    .expect("the file of the keys is written");

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let pressed = commands::PressedKey {
        letter: Some('j'),
        ctrl: true,
        alt: true,
        ..commands::PressedKey::default()
    };
    assert_eq!(
        app.commands.by_key(&pressed).map(|command| command.id.as_str()),
        Some("editor.find"),
        "the file of the keys is in force"
    );
}

#[test]
fn the_context_keys_say_where_the_keyboard_is() {
    let app = app_with_file("context-keys-focus");
    let keys = app.command_context_keys(&app.command_context());
    assert!(
        keys.get("editorTextFocus")
            .is_some_and(when::ContextValue::is_truthy),
        "the text of the editor has the keyboard"
    );
    assert!(
        keys.get("editorFocus")
            .is_some_and(when::ContextValue::is_truthy),
        "the editor has the keyboard"
    );
    for away in [
        "terminalFocus",
        "panelFocus",
        "explorerFocus",
        "inputFocus",
        "viewFocus",
    ] {
        assert!(
            !keys.get(away).is_some_and(when::ContextValue::is_truthy),
            "{away} does not have the keyboard"
        );
    }
}

#[test]
fn the_context_keys_say_what_the_file_is() {
    let directory = scratch_dir("context-keys-file");
    let file = directory.join("notes.rs");
    fs::write(&file, "fn main() {}\n").expect("the file is written");
    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let keys = app.command_context_keys(&app.command_context());
    let text = |name: &str| keys.get(name).map(|value| value.as_text().to_owned());
    assert_eq!(text("resourceFilename").as_deref(), Some("notes.rs"));
    assert_eq!(text("resourceBasename").as_deref(), Some("notes"));
    assert_eq!(text("resourceExtname").as_deref(), Some(".rs"));
    assert_eq!(text("resourceScheme").as_deref(), Some("file"));
    assert_eq!(text("resourceLangId").as_deref(), Some("rust"));
    assert_eq!(text("editorLangId").as_deref(), Some("rust"));
    assert!(
        text("resourcePath")
            .is_some_and(|path| path.ends_with("/notes.rs")),
        "the path is written with slashes"
    );
    assert!(
        text("resourceDirname")
            .is_some_and(|folder| folder.contains("context-keys-file")),
        "the folder of the file is named"
    );
}

#[test]
fn the_context_keys_say_that_the_file_has_changes() {
    let mut app = app_with_file("context-keys-dirty");
    let keys = app.command_context_keys(&app.command_context());
    assert!(
        !keys.get("editorIsDirty")
            .is_some_and(when::ContextValue::is_truthy),
        "the file is as it was on the disk"
    );
    app.editor_mut()
        .insert("more ")
        .expect("the text is written");
    app.sync_dirty_flags();
    let keys = app.command_context_keys(&app.command_context());
    assert!(
        keys.get("editorIsDirty")
            .is_some_and(when::ContextValue::is_truthy),
        "the file has changes that are not on the disk"
    );
}

#[test]
fn the_context_keys_say_how_many_folders_the_workspace_has() {
    let mut app = app_with_file("context-keys-workspace");
    app.session_state.open_workspace = Some(workspace_file::Workspace {
        path: scratch_dir("context-keys-workspace-file").join("thing.code-workspace"),
        name: "Thing".to_owned(),
        roots: vec![
            workspace_file::Root {
                name: "one".to_owned(),
                path: PathBuf::from("one"),
                there: true,
            },
            workspace_file::Root {
                name: "two".to_owned(),
                path: PathBuf::from("two"),
                there: true,
            },
        ],
        settings: std::collections::BTreeMap::new(),
    });
    let keys = app.command_context_keys(&app.command_context());
    assert_eq!(
        keys.get("workspaceFolderCount")
            .map(|value| value.as_text().to_owned())
            .as_deref(),
        Some("2")
    );
    assert!(
        keys.get("hasWorkspace")
            .is_some_and(when::ContextValue::is_truthy),
        "there is a workspace"
    );
}

#[test]
fn a_keybinding_that_asks_for_the_file_only_works_on_that_file() {
    let directory = scratch_dir("context-keys-when");
    let file = directory.join("notes.rs");
    fs::write(&file, "fn main() {}\n").expect("the file is written");
    fs::write(
        directory.join("keybindings.json"),
        r#"[{ "key": "ctrl+alt+j", "command": "editor.find", "when": "resourceExtname == .rs" }]"#,
    )
    .expect("the file of the keys is written");

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let context = app.command_context();
    let keys = app.command_context_keys(&context);
    assert!(
        app.commands.is_enabled_with("editor.find", &context, &keys),
        "the condition holds: the file is a rust file"
    );
}

#[test]
fn a_keybinding_that_asks_for_the_file_does_not_work_on_another_file() {
    let directory = scratch_dir("context-keys-when-not");
    let file = directory.join("notes.txt");
    fs::write(&file, "the first line\n").expect("the file is written");
    fs::write(
        directory.join("keybindings.json"),
        r#"[{ "key": "ctrl+alt+j", "command": "editor.find", "when": "resourceExtname == .rs" }]"#,
    )
    .expect("the file of the keys is written");

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let context = app.command_context();
    let keys = app.command_context_keys(&context);
    assert!(
        !app.commands.is_enabled_with("editor.find", &context, &keys),
        "the condition does not hold: the file is not a rust file"
    );
}

#[test]
fn a_keybinding_with_a_regex_in_it_only_works_on_the_matching_file() {
    let directory = scratch_dir("context-keys-regex");
    let file = directory.join("notes.rs");
    fs::write(&file, "fn main() {}\n").expect("the file is written");
    fs::write(
        directory.join("keybindings.json"),
        r#"[{ "key": "ctrl+alt+j", "command": "editor.find", "when": "resourceFilename =~ /^notes\\.rs$/" }]"#,
    )
    .expect("the file of the keys is written");

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let context = app.command_context();
    let keys = app.command_context_keys(&context);
    assert!(
        app.commands.is_enabled_with("editor.find", &context, &keys),
        "the name of the file matches the pattern"
    );
}

#[test]
fn a_file_of_keys_that_names_a_command_that_is_not_there_is_said_out_loud() {
    let directory = scratch_dir("keybindings-wrong");
    let file = directory.join("notes.txt");
    fs::write(&file, "the first line\n").expect("the file is written");
    fs::write(
        directory.join("keybindings.json"),
        r#"[{ "key": "ctrl+alt+j", "command": "editor.noSuchCommand" }]"#,
    )
    .expect("the file of the keys is written");

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let said = app.status.clone().expect("the editor says what is wrong");
    assert!(said.contains("editor.noSuchCommand"), "got {said}");
}

#[test]
fn a_condition_that_holds_leaves_the_command_on() {
    let directory = scratch_dir("keybindings-when-holds");
    let file = directory.join("notes.txt");
    fs::write(&file, "the first line\n").expect("the file is written");
    fs::write(
        directory.join("keybindings.json"),
        r#"[{ "key": "ctrl+alt+j", "command": "editor.find", "when": "editorTextFocus" }]"#,
    )
    .expect("the file of the keys is written");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The editor has the keyboard, so the condition holds and the
    // command runs.
    assert!(
        app.run_named_command("editor.find"),
        "the command is in force"
    );
}

#[test]
fn a_condition_that_does_not_hold_turns_the_command_off() {
    let directory = scratch_dir("keybindings-when-not");
    let file = directory.join("notes.txt");
    fs::write(&file, "the first line\n").expect("the file is written");
    fs::write(
        directory.join("keybindings.json"),
        r#"[{ "key": "ctrl+alt+j", "command": "editor.find", "when": "editorReadonly" }]"#,
    )
    .expect("the file of the keys is written");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The file is not read-only, so the condition does not hold and the
    // command cannot be used.
    assert!(!app.run_named_command("editor.find"), "the command is off");
    let said = app.status.clone().expect("the editor says why");
    assert!(said.contains("editorReadonly"), "got {said}");
}

#[test]
fn a_condition_that_cannot_be_read_leaves_the_rest_of_the_file_alone() {
    let directory = scratch_dir("keybindings-when-wrong");
    let file = directory.join("notes.txt");
    fs::write(&file, "the first line\n").expect("the file is written");
    fs::write(
        directory.join("keybindings.json"),
        r#"[{ "key": "ctrl+alt+j", "command": "editor.find", "when": "editorTextFocus &&" }]"#,
    )
    .expect("the file of the keys is written");

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let said = app.status.clone().expect("the editor says what is wrong");
    assert!(said.contains("when"), "got {said}");
    // The key of the line is still in force: the rest of the file is
    // applied even though the condition could not be read.
    let pressed = commands::PressedKey {
        letter: Some('j'),
        ctrl: true,
        alt: true,
        ..commands::PressedKey::default()
    };
    assert_eq!(
        app.commands.by_key(&pressed).map(|command| command.id.as_str()),
        Some("editor.find"),
        "the rest of the file is applied"
    );
}

#[test]
fn the_window_can_be_split_into_three_columns() {
    let directory = scratch_dir("split-three");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    assert!(app.run_named_command("view.splitRight"));
    assert!(app.run_named_command("view.splitRight"));
    assert!(app.run_named_command("view.splitRight"));
    assert_eq!(app.groups.len(), 4, "the window has four columns now");

    // The columns do not lie on top of each other.
    let layout = WindowLayout::of(
        Size::new(1280.0, 800.0),
        0.0,
        true,
        app.groups.shape(),
    );
    assert_eq!(layout.columns.len(), 4);
    for pair in layout.columns.windows(2) {
        assert!(pair[0].column.max_x() <= pair[1].column.origin.x);
    }

    // The status bar says which column has the keyboard.
    let status = app.status_bar_text();
    assert!(status.right.contains("4/4 栏"), "got {}", status.right);
}

#[test]
fn the_window_can_be_split_downwards() {
    let directory = scratch_dir("split-down");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    assert!(app.run_named_command("view.splitDown"));
    assert_eq!(app.groups.len(), 2, "the window has two columns now");
    assert!(app.groups.has_stacked(), "the window is divided downwards");

    // The column under the other one is an editor of its own: it has a
    // strip of tabs of its own, under the text of the one above.
    let layout = WindowLayout::of(
        Size::new(1280.0, 800.0),
        0.0,
        true,
        app.groups.shape(),
    );
    let top = layout.column(0).expect("there is a column");
    let bottom = layout.column(1).expect("there is a column");
    assert_eq!(top.tab_bar.origin.y, layout::MENU_BAR_HEIGHT);
    assert!(bottom.tab_bar.origin.y > 0.0);
    assert!(top.body.max_y() <= bottom.body.origin.y);

    // The status bar says the window is divided downwards.
    let status = app.status_bar_text();
    assert!(status.right.contains("上下分栏"), "got {}", status.right);
}

#[test]
fn the_shape_of_the_window_is_remembered() {
    let directory = scratch_dir("split-shape");
    let first = directory.join("first.rs");
    let second = directory.join("second.rs");
    let third = directory.join("third.rs");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();
    fs::write(&third, "three\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    // A column with a file of its own in it: the file is opened in the
    // column that has the keyboard.
    app.run_named_command("view.splitRight");
    app.open_file(&second);
    app.run_named_command("view.splitDown");
    app.open_file(&third);
    assert_eq!(app.groups.len(), 3, "the window has three columns now");

    let session = app.session();
    assert_eq!(session.columns.len(), 3, "the three columns are remembered");
    let shape = session.shape.as_ref().expect("the shape is remembered");
    assert_eq!(shape.leaves(), 3);
    assert!(shape.has_stacked(), "the shape says the window is divided downwards");

    // A window that is put back has the same shape.
    let mut other = NativeApplication::new(None).expect("the application starts");
    let notes = other.resume(&session);
    assert!(notes.is_empty(), "got {notes:?}");
    assert_eq!(other.groups.len(), 3, "the window is split again");
    assert!(
        other.groups.has_stacked(),
        "the shape came back with it"
    );
}

#[test]
fn a_column_that_shows_nothing_is_left_out_of_the_shape() {
    let directory = scratch_dir("split-empty");
    let file = directory.join("main.rs");
    fs::write(&file, "one\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The new column shows a file with no name: it cannot be put back.
    app.run_named_command("view.splitRight");

    let session = app.session();
    assert_eq!(session.columns.len(), 1, "only the column with a file is left");
    let shape = session.shape.as_ref().expect("the shape is remembered");
    assert_eq!(shape.leaves(), 1, "the shape left the empty column out");
}

#[test]
fn the_window_can_be_split_into_two_columns() {
    let directory = scratch_dir("split");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    assert_eq!(app.groups.len(), 1, "the window starts with one column");

    assert!(app.run_named_command("view.splitRight"));
    assert_eq!(app.groups.len(), 2, "the window has two columns now");

    // The new column shows a file of its own: the columns do not show the
    // same file twice.
    let front = front_tab(&app.groups);
    assert_ne!(front, 0, "the new column shows a file of its own");
    assert!(
        app.panes[front].document.is_none(),
        "the file of the new column is a new one"
    );

    // The two columns do not lie on top of each other.
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::of_leaves(2));
    let left = layout.column(0).expect("there is a column");
    let right = layout.column(1).expect("there is a column");
    assert!(left.body.max_x() <= right.body.origin.x);
    assert!(right.tab_bar.origin.x > left.tab_bar.origin.x);
}

#[test]
fn clicking_in_a_column_gives_it_the_keyboard() {
    let directory = scratch_dir("split-click");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.run_named_command("view.splitRight");
    assert_eq!(app.groups.active(), 1, "the new column has the keyboard");

    // The click is in the first column: that column gets the keyboard.
    // The layout is worked out here and not by the application: a test
    // has no window, and the size of a window that is not there is
    // nothing at all.
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::of_leaves(2));
    let left = layout.column(0).expect("there is a column");
    let clicked = Point {
        x: left.body.origin.x + 10.0,
        y: left.body.origin.y + 10.0,
    };
    let column = app.column_of_the_click(clicked, &layout);
    assert_eq!(column, Some(0), "the click is in the first column");
    assert_eq!(app.groups.active(), 0, "the column that was clicked has the keyboard");
    let status = app.status_bar_text();
    assert!(
        status.right.contains("1/2 栏"),
        "the status bar says which column it is, got {}",
        status.right
    );
}

#[test]
fn the_place_of_a_column_is_kept_when_another_column_is_used() {
    let directory = scratch_dir("split-caret");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.run_named_command("view.splitRight");
    assert_eq!(app.groups.active(), 1, "the new column has the keyboard");

    // The caret of the first column is on the third line.
    let left = app.groups.front_of(0).expect("the first column has a tab");
    app.panes[left].editor.set_carets(&[TextOffset(8)]);
    let before = app.panes[left].editor.caret().0;
    assert_eq!(before, 8, "the caret is where it was put");

    // The other column takes the keyboard, and then the first one gets it
    // back: the place of the caret is where the file was left.
    app.groups.activate(1);
    assert_eq!(app.groups.active(), 1, "the second column has the keyboard");
    app.groups.activate(0);
    assert_eq!(
        app.panes[left].editor.caret().0,
        before,
        "the caret of the column is still where it was"
    );
}

#[test]
fn every_column_shows_the_breakpoints_of_its_own_file() {
    let directory = scratch_dir("split-breakpoints");
    let first = directory.join("first.rs");
    let second = directory.join("second.rs");
    fs::write(&first, "one\ntwo\n").unwrap();
    fs::write(&second, "three\nfour\n").unwrap();
    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    // A breakpoint on the first line of the first file.
    app.toggle_breakpoint();

    // The second file is opened in the second column, with a breakpoint of
    // its own on its second line.
    app.run_named_command("view.splitRight");
    app.open_file(&second);
    app.pane_mut().editor.set_carets(&[TextOffset(6)]);
    app.toggle_breakpoint();

    let columns = app.columns_of_the_window();
    assert_eq!(columns.len(), 2, "the window has two columns");
    let lines_of = |column: &ColumnData| {
        column
            .breakpoints
            .iter()
            .map(|mark| mark.line)
            .collect::<Vec<_>>()
    };
    assert_eq!(lines_of(&columns[0]), vec![1], "the first column has its own");
    assert_eq!(lines_of(&columns[1]), vec![2], "the second column has its own");
}

#[test]
fn each_column_has_its_own_file() {
    let directory = scratch_dir("split-files");
    let first = directory.join("first.rs");
    let second = directory.join("second.rs");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();
    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    app.run_named_command("view.splitRight");

    // The file is opened in the column that has the keyboard.
    app.open_file(&second);
    let right = app.groups.active();
    let tab = app.groups.front_of(right).expect("the column has a tab");
    assert_eq!(
        app.panes[tab].document.as_ref().map(|document| document.path()),
        Some(second.as_path()),
        "the file is in the column that has the keyboard"
    );

    // The other column still shows the file it had.
    let left = 1 - right;
    let tab = app.groups.front_of(left).expect("the column has a tab");
    assert_eq!(
        app.panes[tab].document.as_ref().map(|document| document.path()),
        Some(first.as_path()),
        "the other column still shows its own file"
    );
}

#[test]
fn the_column_goes_away_when_its_last_tab_is_closed() {
    let directory = scratch_dir("split-close");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.run_named_command("view.splitRight");
    assert_eq!(app.groups.len(), 2);

    let tab = app
        .groups
        .front_of(1)
        .expect("the second column has a tab");
    let id = app.tabs_state.tabs.tabs()[tab].id;
    app.close_tab_by_id(id);
    assert_eq!(app.groups.len(), 1, "the column went away with its tab");
    assert_eq!(front_tab(&app.groups), 0, "the file that is left is on screen");
}

/// The three keys of the column selection.
fn column_keys() -> ModifiersState {
    ModifiersState::CONTROL | ModifiersState::SHIFT | ModifiersState::ALT
}

#[test]
fn the_column_selection_takes_the_same_column_on_two_lines() {
    let mut app = app_with_body("abcd\nefgh\n");
    // The caret is in the second column of the first line.
    app.pane_mut().editor.set_carets(&[TextOffset(1)]);
    app.modifiers = column_keys();
    assert!(app.run_the_command_of_the_key(&named(NamedKey::ArrowDown)));

    assert_eq!(app.editor().cursor_count(), 2, "the box covers two lines");
    let buffer = app.editor().buffer();
    let ranges: Vec<_> = app
        .editor()
        .selections()
        .iter()
        .map(|selection| selection.range(buffer))
        .collect();
    assert_eq!(ranges[0], TextOffset(1)..TextOffset(1));
    assert_eq!(ranges[1], TextOffset(6)..TextOffset(6));
}

#[test]
fn the_column_selection_grows_with_every_press() {
    let mut app = app_with_body("abcd\nefgh\nijkl\n");
    app.pane_mut().editor.set_carets(&[TextOffset(1)]);
    app.modifiers = column_keys();
    assert!(app.run_the_command_of_the_key(&named(NamedKey::ArrowDown)));
    assert!(app.run_the_command_of_the_key(&named(NamedKey::ArrowDown)));
    assert_eq!(app.editor().cursor_count(), 3, "the box covers three lines");

    // The box gets wider: the same columns on every line.
    assert!(app.run_the_command_of_the_key(&named(NamedKey::ArrowRight)));
    let buffer = app.editor().buffer();
    let ranges: Vec<_> = app
        .editor()
        .selections()
        .iter()
        .map(|selection| selection.range(buffer))
        .collect();
    assert_eq!(ranges[0], TextOffset(1)..TextOffset(2));
    assert_eq!(ranges[1], TextOffset(6)..TextOffset(7));
    assert_eq!(ranges[2], TextOffset(11)..TextOffset(12));
}

#[test]
fn the_column_selection_needs_the_three_keys() {
    let mut app = app_with_body("abcd\nefgh\n");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(!app.run_the_command_of_the_key(&named(NamedKey::ArrowDown)));
    assert!(app.pane_mut().column.is_none(), "the box is not open");
    // The control key with the alt key and the arrow adds a caret below:
    // it is not the box of the column selection.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::ALT;
    let _ = app.run_the_command_of_the_key(&named(NamedKey::ArrowDown));
    assert!(app.pane_mut().column.is_none(), "the box is not open");
}

#[test]
fn the_column_selection_is_over_when_the_keys_are_let_go() {
    let mut app = app_with_body("abcd\nefgh\n");
    app.modifiers = column_keys();
    assert!(app.run_the_command_of_the_key(&named(NamedKey::ArrowDown)));
    assert!(app.pane_mut().column.is_some(), "the box is open");

    // The keys are let go: what is left is a plain selection.
    app.modifiers = ModifiersState::default();
    app.end_the_column_selection();
    assert!(app.pane_mut().column.is_none(), "the box is over");
    assert_eq!(app.editor().cursor_count(), 2, "the selection is still there");
}

#[test]
fn the_escape_key_cancels_the_column_selection() {
    let mut app = app_with_body("abcd\nefgh\n");
    app.modifiers = column_keys();
    assert!(app.run_the_command_of_the_key(&named(NamedKey::ArrowDown)));
    assert!(app.pane_mut().column.is_some(), "the box is open");

    app.modifiers = ModifiersState::default();
    app.cancel_the_selection();
    assert!(app.pane_mut().column.is_none(), "the box is over");
    assert_eq!(app.editor().cursor_count(), 1, "one caret is left");
}

#[test]
fn the_word_cursor_takes_the_next_place_of_the_same_word() {
    let mut app = app_with_body("one two one");
    app.pane_mut().editor.set_carets(&[TextOffset(1)]);
    app.modifiers = ModifiersState::CONTROL;

    // The first press takes the word under the caret.
    assert!(app.run_the_command_of_the_key(&character("d")));
    assert_eq!(app.editor().cursor_count(), 1, "the word is selected");
    assert_eq!(
        app.editor().selection().range(app.editor().buffer()),
        TextOffset(0)..TextOffset(3)
    );

    // The second press adds the next place of that word.
    assert!(app.run_the_command_of_the_key(&character("d")));
    assert_eq!(app.editor().cursor_count(), 2, "the next place has a caret too");
    let buffer = app.editor().buffer();
    let places: Vec<_> = app
        .editor()
        .selections()
        .iter()
        .map(|selection| selection.range(buffer))
        .collect();
    assert_eq!(places[0], TextOffset(0)..TextOffset(3));
    assert_eq!(places[1], TextOffset(8)..TextOffset(11));
}

#[test]
fn the_word_cursor_says_when_there_is_no_next_one() {
    let mut app = app_with_body("one two");
    app.pane_mut().editor.set_carets(&[TextOffset(1)]);
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("d")));
    assert!(app.run_the_command_of_the_key(&character("d")));
    assert_eq!(app.editor().cursor_count(), 1, "there is only one place");
    assert!(
        app.status
            .as_ref()
            .expect("the editor says something")
            .contains("没有下一个"),
        "the editor has to say that there is no next one"
    );
}

#[test]
fn resuming_a_session_opens_its_files_in_its_columns() {
    let directory = scratch_dir("session-resume");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").expect("the file is written");
    fs::write(&second, "two\n").expect("the file is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_session_path(directory.join(session::FILE_NAME));
    let session = Session {
        workspace: None,
        files: vec![
            session::OpenFile::new(first.to_string_lossy().to_string()),
            session::OpenFile::new(second.to_string_lossy().to_string()),
        ],
        columns: vec![session::Column {
            tabs: vec![0, 1],
            front: 0,
        }],
        active: 0,
        shape: None,
        expanded: Vec::new(),
    };
    let notes = app.resume(&session);
    assert!(notes.is_empty(), "got {notes:?}");
    assert_eq!(app.tabs_state.tabs.len(), 2, "the empty start is gone");
    assert_eq!(app.groups.len(), 1);
    assert_eq!(
        app.tabs_state.tabs.active_index(),
        Some(0),
        "the tab that was in front is active"
    );
    assert_eq!(
        app.document().map(|document| document.path().to_path_buf()),
        Some(first.clone()),
        "the file that was in front is in front again"
    );
}

#[test]
fn resuming_keeps_the_columns_of_the_window() {
    let directory = scratch_dir("session-columns");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").expect("the file is written");
    fs::write(&second, "two\n").expect("the file is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    let session = Session {
        workspace: None,
        files: vec![
            session::OpenFile::new(first.to_string_lossy().to_string()),
            session::OpenFile::new(second.to_string_lossy().to_string()),
        ],
        columns: vec![
            session::Column {
                tabs: vec![0],
                front: 0,
            },
            session::Column {
                tabs: vec![1],
                front: 0,
            },
        ],
        active: 1,
        shape: None,
        expanded: Vec::new(),
    };
    let notes = app.resume(&session);
    assert!(notes.is_empty(), "got {notes:?}");
    assert_eq!(app.groups.len(), 2, "the window is split again");
    assert_eq!(app.groups.active(), 1);
    assert_eq!(
        app.document().map(|document| document.path().to_path_buf()),
        Some(second),
        "the active column is the one that had the keyboard"
    );
}

#[test]
fn the_session_of_the_window_says_what_is_open() {
    let directory = scratch_dir("session-shape");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").expect("the file is written");
    fs::write(&second, "two\n").expect("the file is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&first);
    app.open_file(&second);

    let session = app.session();
    assert_eq!(session.files.len(), 2);
    assert_eq!(session.columns.len(), 1);
    assert_eq!(session.columns[0].tabs, vec![0, 1]);
    assert_eq!(session.columns[0].front, 1, "the second file is in front");
    assert_eq!(session.active, 0);
}

#[test]
fn a_file_of_the_session_that_is_gone_is_left_out_and_named() {
    let directory = scratch_dir("session-gone");
    let there = directory.join("there.txt");
    fs::write(&there, "here\n").expect("the file is written");
    let missing = directory.join("gone.txt");

    let mut app = NativeApplication::new(None).expect("the application starts");
    let session = Session {
        workspace: None,
        files: vec![
            session::OpenFile::new(missing.to_string_lossy().to_string()),
            session::OpenFile::new(there.to_string_lossy().to_string()),
        ],
        columns: vec![session::Column {
            tabs: vec![0, 1],
            front: 0,
        }],
        active: 0,
        shape: None,
        expanded: Vec::new(),
    };
    let notes = app.resume(&session);
    assert_eq!(notes.len(), 1, "got {notes:?}");
    assert!(notes[0].contains("gone.txt"), "got {notes:?}");
    assert_eq!(app.tabs_state.tabs.len(), 1, "the file that is there is open");
}

#[test]
fn opening_a_file_writes_the_session_when_there_is_a_place_for_it() {
    let directory = scratch_dir("session-write");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\n").expect("the file is written");
    let path = directory.join(session::FILE_NAME);

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_session_path(path.clone());
    app.open_file(&file);

    let loaded = session::read(&path);
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    assert_eq!(loaded.session.files.len(), 1);
    assert_eq!(
        loaded.session.files[0].path,
        file.to_string_lossy().to_string()
    );
}

#[test]
fn a_window_with_no_place_for_a_session_writes_nothing() {
    let directory = scratch_dir("session-nowhere");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\n").expect("the file is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);
    assert!(
        !directory.join(session::FILE_NAME).exists(),
        "nothing was written"
    );
}

#[test]
fn resuming_puts_the_caret_and_the_scroll_back() {
    let directory = scratch_dir("session-place");
    let file = directory.join("notes.txt");
    let text: String = (0..20).map(|line| format!("line {line}\n")).collect();
    fs::write(&file, &text).expect("the file is written");
    // The caret is on the fifth line of the file, and the window was
    // scrolled to the ninth one.
    let caret = text.find("line 4").expect("the line is there") + 2;

    let mut app = NativeApplication::new(None).expect("the application starts");
    let session = Session {
        workspace: None,
        files: vec![session::OpenFile {
            path: file.to_string_lossy().to_string(),
            caret: Some(caret as u64),
            scroll: Some(9),
        }],
        columns: vec![session::Column {
            tabs: vec![0],
            front: 0,
        }],
        active: 0,
        shape: None,
        expanded: Vec::new(),
    };
    let notes = app.resume(&session);
    assert!(notes.is_empty(), "got {notes:?}");
    assert_eq!(app.panes[0].editor.caret().0, caret, "the caret is back");
    assert_eq!(app.panes[0].view.view.first_line, 9, "the scroll is back");
    assert!(!app.panes[0].is_dirty(), "putting the caret back is not an edit");
}

#[test]
fn a_place_past_the_end_of_the_file_is_brought_inside_it() {
    let directory = scratch_dir("session-place-past");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\ntwo\n").expect("the file is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    let session = Session {
        workspace: None,
        files: vec![session::OpenFile {
            path: file.to_string_lossy().to_string(),
            caret: Some(9999),
            scroll: Some(9999),
        }],
        columns: vec![session::Column {
            tabs: vec![0],
            front: 0,
        }],
        active: 0,
        shape: None,
        expanded: Vec::new(),
    };
    let notes = app.resume(&session);
    assert!(notes.is_empty(), "got {notes:?}");
    assert_eq!(app.panes[0].editor.caret().0, "one\ntwo\n".len());
    assert_eq!(
        app.panes[0].view.view.first_line,
        2,
        "the last line of the file is the last place the window can show"
    );
}

#[test]
fn a_caret_inside_a_character_is_moved_back_to_its_start() {
    let directory = scratch_dir("session-place-inside");
    let file = directory.join("notes.txt");
    fs::write(&file, "中文\n").expect("the file is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    let session = Session {
        workspace: None,
        files: vec![session::OpenFile {
            path: file.to_string_lossy().to_string(),
            // The second byte of the first character: not a place a
            // caret can be.
            caret: Some(1),
            scroll: None,
        }],
        columns: vec![session::Column {
            tabs: vec![0],
            front: 0,
        }],
        active: 0,
        shape: None,
        expanded: Vec::new(),
    };
    app.resume(&session);
    assert_eq!(app.panes[0].editor.caret().0, 0);
}

#[test]
fn the_session_says_where_the_caret_and_the_scroll_are() {
    let directory = scratch_dir("session-place-write");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\ntwo\nthree\n").expect("the file is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);
    // The editor was born with an empty tab; the file is the second pane.
    let index = app
        .panes
        .iter()
        .position(|pane| pane.document.is_some())
        .expect("the file is open");
    app.panes[index].editor.set_carets(&[TextOffset(5)]);
    app.panes[index].view.view.first_line = 2;

    let session = app.session();
    assert_eq!(session.files[0].caret, Some(5));
    assert_eq!(session.files[0].scroll, Some(2));
}

#[test]
fn a_session_that_cannot_be_written_is_said_out_loud() {
    let directory = scratch_dir("session-unwritable");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\n").expect("the file is written");
    // The place of the session is a folder: writing there cannot work.
    let path = directory.join("a-folder");
    fs::create_dir_all(&path).expect("the folder is made");

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_session_path(path);
    app.open_file(&file);
    let said = app.status.clone().unwrap_or_default();
    assert!(said.contains("没有记住"), "got {said}");
}

#[test]
fn the_console_says_why_it_cannot_open_without_a_session() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.run_named_command("debug.console"));
    assert!(app.debug_state.console.is_none(), "no session, no console");
    let said = app.status.clone().unwrap_or_default();
    assert!(said.contains("没有调试会话"), "got {said}");
}

#[test]
fn the_console_takes_the_keys_while_it_is_open() {
    let mut app = app_with_body("one two");
    app.debug_state.console = Some(Console::new());
    // A letter goes into the console, not into the document.
    assert!(app.handle_console_key(&character("x"), Some("x")));
    assert_eq!(
        app.debug_state.console.as_ref().expect("the console is open").input().field().text(),
        "x"
    );
    assert_eq!(app.editor().text(), "one two", "the document is untouched");
    // Esc closes it.
    app.debug_state.console = Some(Console::new());
    assert!(app.handle_console_key(&named(NamedKey::Escape), None));
    assert!(app.debug_state.console.is_none(), "the console is closed");
}

/// A name the adapter offers.
fn offered(label: &str) -> CompletionItem {
    CompletionItem {
        label: label.to_owned(),
        text: None,
        kind: Some("field".to_owned()),
        start: Some(0),
        length: Some(1),
    }
}

#[test]
fn the_names_of_the_adapter_go_into_the_console() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.debug_state.console = Some(Console::new());
    // The person types a word, and the adapter is asked about it.
    assert!(app.handle_console_key(&character("t"), Some("t")));
    app.debug_state.completions_asked = Some("t".to_owned());

    app.take_the_names(vec![Ok(vec![offered("total")])]);

    let console = app.debug_state.console.as_ref().expect("the console is open");
    assert_eq!(console.suggestions().len(), 1, "the name is there");
    assert_eq!(console.suggestions()[0].label, "total");
}

#[test]
fn the_names_of_an_old_text_are_thrown_away() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.debug_state.console = Some(Console::new());
    assert!(app.handle_console_key(&character("t"), Some("t")));
    // The question was asked for "t", and the person typed on.
    app.debug_state.completions_asked = Some("t".to_owned());
    assert!(app.handle_console_key(&character("o"), Some("o")));

    app.take_the_names(vec![Ok(vec![offered("total")])]);

    let console = app.debug_state.console.as_ref().expect("the console is open");
    assert!(
        console.suggestions().is_empty(),
        "the answer is about the old text: it is of no use"
    );
}

#[test]
fn the_adapter_is_not_asked_without_a_session() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.debug_state.console = Some(Console::new());
    assert!(app.handle_console_key(&character("t"), Some("t")));
    assert!(
        app.debug_state.completions_asked.is_none(),
        "no session, no question, and no complaint either"
    );
}

#[test]
fn the_reason_the_adapter_gave_is_said_out_loud() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.debug_state.console = Some(Console::new());
    app.take_the_names(vec![Err(DapError::Remote {
        message: "这个线程已经跑起来了".to_owned(),
    })]);
    let said = app.status.clone().unwrap_or_default();
    assert!(said.contains("补全问不了"), "got {said}");
    assert!(said.contains("这个线程已经跑起来了"), "got {said}");
}

#[test]
fn the_console_keeps_the_keyboard_until_a_command_key_comes() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.debug_state.console = Some(Console::new());
    app.select_bottom_tab(BottomTab::DebugConsole);
    // The console has the keyboard: a letter goes into it, and not into
    // the document behind it.
    assert!(app.handle_console_key(&character("x"), Some("x")));
    assert_eq!(
        app.debug_state.console.as_ref().expect("the console is open").input().field().text(),
        "x"
    );
    // A key that runs a command takes the keyboard back: the console
    // gives it up, and the command runs. The console is a panel of the
    // bottom now, and the panel of the command is in the side bar: they
    // are not on top of each other.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(
        !app.handle_console_key(&character("f"), None),
        "the key belongs to the command, not to the console"
    );
    assert!(
        !app.layout_state.console_has_focus,
        "the keyboard went back to the editor"
    );
}

/// A project with one file and, when asked for, a launch.json.
fn a_project_with_launch(name: &str, launch: Option<&str>) -> (PathBuf, PathBuf) {
    let directory = scratch_dir(name);
    let file = directory.join("main.txt");
    fs::write(&file, "print(\"hello\")\n").expect("the file is written");
    if let Some(launch) = launch {
        let folder = directory.join(".vscode");
        fs::create_dir_all(&folder).expect("the folder is made");
        fs::write(folder.join("launch.json"), launch).expect("launch.json is written");
    }
    (directory, file)
}

#[test]
fn the_configuration_of_the_project_says_how_the_program_starts() {
    let (directory, file) = a_project_with_launch(
        "launch-config",
        Some(
                r#"{ "version": "0.2.0", "configurations": [
                    { "name": "跑测试", "program": "${file}", "args": ["--fast"],
                      "cwd": "${workspaceFolder}", "justMyCode": false }
                ] }"#,
        ),
    );
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    let (request, name, notes) = app.the_launch_request().expect("the request is made");
    assert_eq!(name, "跑测试");
    assert!(notes.is_empty(), "got {notes:?}");
    assert_eq!(request.program, file.to_string_lossy());
    assert_eq!(request.args, vec!["--fast".to_owned()]);
    assert_eq!(
        request.cwd.as_deref(),
        Some(directory.to_string_lossy().as_ref())
    );
    assert_eq!(
        request.extra.get("justMyCode"),
        Some(&serde_json::json!(false))
    );
}

#[test]
fn a_project_without_a_file_runs_the_one_that_is_open() {
    let (directory, file) = a_project_with_launch("launch-none", None);
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    let (request, name, _) = app.the_launch_request().expect("the request is made");
    assert_eq!(name, "当前文件");
    assert_eq!(request.program, debug::path_for_the_adapter(&file));
    assert_eq!(
        request.cwd.as_deref(),
        Some(debug::path_for_the_adapter(&directory).as_str())
    );
    assert!(request.args.is_empty());
}

#[test]
fn a_launch_file_that_cannot_be_read_is_said_out_loud() {
    let (_, file) = a_project_with_launch("launch-broken", Some("{ not json"));
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    let said = app
        .the_launch_request()
        .expect_err("a broken file is not a request");
    assert!(said.contains("读不出来"), "got {said}");
}

#[test]
fn the_picker_lists_the_configurations_and_starts_the_one_that_is_picked() {
    let (_, file) = a_project_with_launch(
        "launch-pick",
        Some(
                r#"{ "configurations": [
                    { "name": "one", "program": "${file}" },
                    { "name": "two", "program": "${file}", "args": ["--two"] }
                ] }"#,
        ),
    );
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    assert!(app.run_named_command("debug.pick"));
    let picker = app.debug_state.launch_picker.as_ref().expect("the picker is open");
    assert_eq!(picker.configurations().len(), 2);
    assert_eq!(
        picker.selected().map(|configuration| configuration.name.as_str()),
        Some("one"),
        "the first configuration is picked"
    );

    // The arrows move the pick, and Enter starts the one that is picked;
    // without an adapter the editor says so, which is where it ends.
    assert!(app.handle_launch_key(&named(NamedKey::ArrowDown)));
    let picker = app.debug_state.launch_picker.as_ref().expect("the picker is still open");
    assert_eq!(
        picker.selected().map(|configuration| configuration.name.as_str()),
        Some("two")
    );
    assert!(app.handle_launch_key(&named(NamedKey::Enter)));
    assert!(app.debug_state.launch_picker.is_none(), "the picker is closed");
    let said = app.status.clone().unwrap_or_default();
    assert!(said.contains("没有调试适配器"), "got {said}");
}

#[test]
fn the_picker_can_be_closed_without_starting_anything() {
    let (_, file) = a_project_with_launch(
        "launch-pick-close",
        Some(r#"{ "configurations": [{ "name": "one", "program": "${file}" }] }"#),
    );
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    assert!(app.run_named_command("debug.pick"));
    assert!(app.handle_launch_key(&named(NamedKey::Escape)));
    assert!(app.debug_state.launch_picker.is_none(), "the picker is closed");
    assert!(app.debug_state.debug.is_none(), "nothing was started");
}

/// A project with one extension in its own folder.
fn a_project_with_an_extension(name: &str) -> (PathBuf, PathBuf) {
    let directory = scratch_dir(name);
    let extension = extensions::project_folder(&directory).join("one");
    fs::create_dir_all(&extension).expect("the folder is made");
    fs::write(
        extension.join("extension.json"),
            r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                 "engines": { "codeweaver": ">=0.10.0" } }"#,
    )
    .expect("the manifest is written");
    (directory, extension)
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
fn the_settings_of_an_extension_are_on_the_page_of_the_settings() {
    let directory = scratch_dir("extension-settings");
    let extension = extensions::project_folder(&directory).join("one");
    fs::create_dir_all(&extension).expect("the folder is made");
    fs::write(
        extension.join("extension.json"),
            r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                 "engines": { "codeweaver": ">=0.10.0" },
                 "contributes": {
                     "configuration": { "properties": {
                         "one.check": { "type": "boolean", "default": true }
                     } }
                 } }"#,
    )
    .expect("the manifest is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    app.open_settings();
    let page = app.settings_state.settings_page.as_ref().expect("the page is open");
    let setting = page.setting("one.check").expect("the setting is there");
    assert_eq!(setting.category, settings::EXTENSIONS);
}    #[test]
fn the_extensions_section_lists_what_is_installed() {
    let (directory, _) = a_project_with_an_extension("extensions-view");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    assert_eq!(app.extensions_state.extensions.len(), 1);
    assert!(app.extensions_state.extensions[0].enabled, "an extension is on by default");

    app.layout_state.sidebar.section = Section::Builtin(activity_bar::Activity::Extensions);
    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 600.0));
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "浏览扩展市场…");
    assert_eq!(rows[1].title, "One");
    assert!(rows[1].detail.contains("1.0.0"), "got {}", rows[1].detail);
    assert!(rows[1].detail.contains("开着"), "got {}", rows[1].detail);
}

#[test]
fn an_extension_is_switched_off_and_the_switch_is_remembered() {
    let (directory, _) = a_project_with_an_extension("extensions-toggle");
    let store = directory.join("extensions.json");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(store.clone());
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    app.toggle_extension("one");
    assert!(!app.extensions_state.extensions[0].enabled, "the extension is off");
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

/// A project with one extension that brings a command.
///
/// The extension has a program when `with_main` is asked for: an
/// extension without a program has commands that cannot run.
fn a_project_with_an_extension_that_has_commands(
    name: &str,
    with_main: bool,
) -> PathBuf {
    let directory = scratch_dir(name);
    let extension = extensions::project_folder(&directory).join("one");
    fs::create_dir_all(&extension).expect("the folder is made");
    let main = if with_main {
        r#""main": "./main.js","#
    } else {
        ""
    };
    fs::write(
        extension.join("extension.json"),
        format!(
            r#"{{ "name": "one", "displayName": "One", "version": "1.0.0",
                 "engines": {{ "codeweaver": ">=0.10.0" }},{main}
                 "contributes": {{ "commands": [
                    {{ "command": "one.go", "title": "跑 One" }}
                 ] }} }}"#
        ),
    )
    .expect("the manifest is written");
    directory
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
    assert_eq!(command.category, "One", "the group is the name of the extension");
}

#[test]
fn the_command_of_an_extension_is_in_the_panel() {
    let directory = a_project_with_an_extension_that_has_commands("extension-panel", true);
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    app.open_palette();
    let palette = app.search_state.palette.as_ref().expect("the panel is open");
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
    assert!(app.extensions_state.extension_hosts.is_empty(), "there is no host");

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

    assert!(app.extensions_state.extension_hosts.is_empty(), "there is no host");
    let problem = app.extensions_state.extension_host_problem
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
fn a_file_that_is_open_is_not_written_from_the_outside() {
    let directory = scratch_dir("extension-write-open");
    let file = directory.join("notes.txt");
    fs::write(&file, "what is in the file\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    let said = app
        .apply_the_change(
            "workspace/writeFile",
            &serde_json::json!({ "path": file.display().to_string(), "text": "new text" }),
        )
        .expect_err("the file is open");
    assert!(said.contains("正开着"), "got {said}");
    let text = fs::read_to_string(&file).expect("the file is read");
    assert_eq!(text, "what is in the file\n", "the file was not touched");
}

#[test]
fn a_file_that_is_not_open_is_written() {
    let directory = scratch_dir("extension-write-closed");
    let file = directory.join("notes.txt");
    fs::write(&file, "what is in the file\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.apply_the_change(
        "workspace/writeFile",
        &serde_json::json!({ "path": file.display().to_string(), "text": "new text" }),
    )
    .expect("the file is written");
    let text = fs::read_to_string(&file).expect("the file is read");
    assert_eq!(text, "new text", "the file has the new text");
}

#[test]
fn a_file_that_is_not_there_is_not_written() {
    let directory = scratch_dir("extension-write-missing");
    let file = directory.join("nowhere.txt");
    let mut app = NativeApplication::new(None).expect("the application starts");

    let said = app
        .apply_the_change(
            "workspace/writeFile",
            &serde_json::json!({ "path": file.display().to_string(), "text": "new text" }),
        )
        .expect_err("there is no such file");
    assert!(said.contains("读不出来"), "got {said}");
    assert!(!file.exists(), "nothing was written");
}

// ---- DF-1005: the extension changes the text of another file.

/// The change an extension asks for: the first word of the first line is
/// replaced.
///
/// The two columns are **places**: the first word is five characters long,
/// so it ends at the sixth column — the same way the editor counts the
/// column of a caret that stands after it.
fn a_change_of_the_first_word(text: &str) -> serde_json::Value {
    serde_json::json!({
        "path": "",
        "edits": [
            {
                "startLine": 1, "startColumn": 1,
                "endLine": 1, "endColumn": 6,
                "text": text
            }
        ]
    })
}

#[test]
fn the_text_of_another_file_that_is_open_is_changed_in_that_tab() {
    let directory = scratch_dir("extension-edit-open");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "first file\n").expect("the file is written");
    fs::write(&second, "hello file\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&first);
    app.open_file(&second);
    let index = app
        .panes
        .iter()
        .position(|pane| {
            pane.document
                .as_ref()
                .is_some_and(|document| document.path() == second)
        })
        .expect("the second file is open");

    let mut params = a_change_of_the_first_word("other");
    params["path"] = serde_json::json!(second.display().to_string());
    app.apply_the_change("workspace/editFile", &params)
        .expect("the file is changed");

    assert_eq!(
        app.panes[index].editor.text(),
        "other file\n",
        "the text of the other tab changed"
    );
    assert!(
        app.panes[index].is_dirty(),
        "the tab says it has changes that are not on the disk"
    );
}

#[test]
fn the_change_of_another_file_is_one_undo() {
    let directory = scratch_dir("extension-edit-undo");
    let file = directory.join("notes.txt");
    fs::write(&file, "hello world\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    let mut params = a_change_of_the_first_word("goodbye");
    params["path"] = serde_json::json!(file.display().to_string());
    app.apply_the_change("workspace/editFile", &params)
        .expect("the file is changed");
    assert_eq!(app.editor().text(), "goodbye world\n");

    // One undo takes the whole change back.
    app.editor_mut().undo().expect("the change can be taken back");
    assert_eq!(
        app.editor().text(),
        "hello world\n",
        "the whole change went back with one undo"
    );
}

#[test]
fn a_file_that_is_not_open_is_changed_on_the_disk() {
    let directory = scratch_dir("extension-edit-closed");
    let file = directory.join("notes.txt");
    fs::write(&file, "hello world\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");

    let mut params = a_change_of_the_first_word("goodbye");
    params["path"] = serde_json::json!(file.display().to_string());
    app.apply_the_change("workspace/editFile", &params)
        .expect("the file is changed");

    let text = fs::read_to_string(&file).expect("the file is read");
    assert_eq!(text, "goodbye world\n", "the file on the disk has the new text");
    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("撤销不回来"), "got {said}");
}

#[test]
fn a_change_that_is_outside_the_file_is_refused_and_the_reason_is_said() {
    let directory = scratch_dir("extension-edit-outside");
    let file = directory.join("notes.txt");
    fs::write(&file, "hello world\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    let said = app
        .apply_the_change(
            "workspace/editFile",
            &serde_json::json!({
                "path": file.display().to_string(),
                "edits": [
                    { "startLine": 9, "startColumn": 1, "endLine": 9, "endColumn": 2, "text": "x" }
                ]
            }),
        )
        .expect_err("there is no ninth line");
    assert!(said.contains("第 9 行"), "got {said}");
    assert!(said.contains("2 行"), "got {said}");
    assert_eq!(app.editor().text(), "hello world\n", "the text did not change");
}

#[test]
fn a_line_starts_at_one() {
    let directory = scratch_dir("extension-edit-zero");
    let file = directory.join("notes.txt");
    fs::write(&file, "hello world\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    let said = app
        .apply_the_change(
            "workspace/editFile",
            &serde_json::json!({
                "path": file.display().to_string(),
                "edits": [
                    { "startLine": 0, "startColumn": 1, "endLine": 0, "endColumn": 2, "text": "x" }
                ]
            }),
        )
        .expect_err("there is no zeroth line");
    assert!(said.contains("从 1 起算"), "got {said}");
}

#[test]
fn the_column_of_a_change_counts_characters() {
    let directory = scratch_dir("extension-edit-chinese");
    let file = directory.join("notes.txt");
    fs::write(&file, "中文中文\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    // The third character of the first line: the third one, not the third
    // byte.
    let said = app
        .apply_the_change(
            "workspace/editFile",
            &serde_json::json!({
                "path": file.display().to_string(),
                "edits": [
                    { "startLine": 1, "startColumn": 3, "endLine": 1, "endColumn": 4, "text": "X" }
                ]
            }),
        )
        .expect("the file is changed");
    assert_eq!(app.editor().text(), "中文X文\n");
    let _ = said;
}

#[test]
fn a_file_that_cannot_be_read_is_not_changed() {
    let directory = scratch_dir("extension-edit-missing");
    let file = directory.join("nowhere.txt");
    let mut app = NativeApplication::new(None).expect("the application starts");

    let mut params = a_change_of_the_first_word("x");
    params["path"] = serde_json::json!(file.display().to_string());
    let said = app
        .apply_the_change("workspace/editFile", &params)
        .expect_err("there is no such file");
    assert!(said.contains("读不出来"), "got {said}");
    assert!(!file.exists(), "nothing was written");
}

#[test]
fn the_text_of_the_file_that_is_open_is_replaced_and_it_is_dirty_afterwards() {
    let directory = scratch_dir("extension-replace");
    let file = directory.join("notes.txt");
    fs::write(&file, "hello world\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);
    app.pane_mut().editor.select_range(TextOffset(0), TextOffset(5));

    app.apply_the_change(
        "editor/replaceSelection",
        &serde_json::json!({ "text": "goodbye" }),
    )
    .expect("the text is replaced");
    assert_eq!(app.pane_mut().editor.text(), "goodbye world\n");

    // The tab says that it has changes that are not on the disk.
    assert!(app.pane_mut().is_dirty(), "the tab is dirty");
}

#[test]
fn there_is_no_text_to_replace_when_no_file_is_open() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let said = app
        .apply_the_change("editor/replaceSelection", &serde_json::json!({ "text": "x" }))
        .expect_err("there is no file open");
    assert!(said.contains("没有打开的文件"), "got {said}");
}

#[test]
fn the_caret_is_moved_where_the_host_says() {
    let directory = scratch_dir("extension-caret");
    let file = directory.join("notes.txt");
    fs::write(&file, "first\nsecond\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    app.apply_the_change(
        "editor/setSelection",
        &serde_json::json!({ "line": 2, "column": 3 }),
    )
    .expect("the caret moves");
    assert_eq!(app.pane_mut().editor.caret().0, 8, "after 'sec'");
}

#[test]
fn clone_button_asks_for_url_then_a_new_destination() {
    let mut app = NativeApplication::new(None).unwrap();
    let panel = Rect::new(0.0, 0.0, 240.0, 300.0);
    let button = app.sidebar_rows(panel).into_iter().find(|row| {
        row.action == SideBarAction::RunCommand("git.clone".to_owned())
    }).unwrap();
    let point = Point {
        x: button.rect.origin.x + button.rect.size.width / 2.0,
        y: button.rect.origin.y + button.rect.size.height / 2.0,
    };
    app.press_the_side_bar(point, panel, &[]);
    let asking = app.git_state.git_box.as_mut().unwrap();
    assert_eq!(asking.asking, GitAsking::CloneUrl);
    asking.input.type_text("https://example.com/repo.git");
    assert!(app.handle_git_box_key(&named(NamedKey::Enter), None));
    assert!(matches!(app.git_state.git_box.as_ref().unwrap().asking, GitAsking::CloneDestination { .. }));
    assert!(app.handle_git_box_key(&named(NamedKey::Enter), None));
    assert!(app.git_state.git_box.is_some(), "an empty destination can be corrected");
    assert!(app.handle_git_box_key(&named(NamedKey::Escape), None));
    assert!(app.git_state.git_box.is_none());
    assert!(app.git_state.git_clone_result.is_none());
}

#[test]
fn recent_projects_are_restored_for_the_empty_explorer() {
    let directory = scratch_dir("recent-projects");
    let session = directory.join("session.json");
    let selected = directory.join("project");
    fs::create_dir_all(&selected).unwrap();
    let mut first = NativeApplication::new(None).unwrap();
    first.set_session_path(session.clone());
    assert!(first.open_project_folder(&selected));
    assert!(first.open_project_folder(&selected));

    let mut second = NativeApplication::new(None).unwrap();
    second.set_session_path(session);
    assert_eq!(second.session_state.recent_projects, vec![selected.clone()]);
    let rows = second.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 300.0));
    assert!(rows.iter().any(|row| row.action == SideBarAction::OpenFolder(selected.clone())));
}

#[test]
fn a_command_that_was_run_is_remembered_and_put_back() {
    let directory = scratch_dir("recent-command");
    let session = directory.join(session::FILE_NAME);
    let mut app = NativeApplication::new(None).unwrap();
    app.set_session_path(session.clone());

    assert!(app.run_named_command("workbench.commandPalette"));
    assert_eq!(
        app.session_state.recent.commands.first().map(String::as_str),
        Some("workbench.commandPalette"),
        "the command that ran is one of the commands that were used lately"
    );

    // The list is there the next time the editor starts.
    let mut second = NativeApplication::new(None).unwrap();
    second.set_session_path(session);
    assert_eq!(
        second.session_state.recent.commands.first().map(String::as_str),
        Some("workbench.commandPalette")
    );
}

#[test]
fn a_file_that_was_opened_is_remembered_and_put_back() {
    let directory = scratch_dir("recent-file");
    let session = directory.join(session::FILE_NAME);
    let first = directory.join("first.rs");
    let second_file = directory.join("second.rs");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second_file, "two\n").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    app.set_session_path(session.clone());

    assert!(app.open_file(&first));
    assert!(app.open_file(&second_file));
    // A file that is opened again comes back to the front.
    assert!(app.open_file(&first));
    let files = app.session_state.recent.files.clone();
    assert_eq!(
        files,
        vec![
            first.to_string_lossy().to_string(),
            second_file.to_string_lossy().to_string()
        ]
    );

    let mut second = NativeApplication::new(None).unwrap();
    second.set_session_path(session);
    assert_eq!(second.session_state.recent.files, files);
}

#[test]
fn the_files_of_a_window_that_is_put_back_are_not_remembered() {
    let directory = scratch_dir("recent-resume");
    let session = directory.join(session::FILE_NAME);
    let file = directory.join("main.rs");
    fs::write(&file, "one\n").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    app.set_session_path(session);

    let window = Session {
        workspace: None,
        files: vec![session::OpenFile::new(file.to_string_lossy().to_string())],
        columns: vec![session::Column {
            tabs: vec![0],
            front: 0,
        }],
        active: 0,
        shape: None,
        expanded: Vec::new(),
    };
    app.resume(&window);

    assert!(
        app.session_state.recent.files.is_empty(),
        "the file of a window that is put back was not opened now: {:?}",
        app.session_state.recent.files
    );
}

#[test]
fn a_preview_replaces_only_a_clean_unpinned_preview() {
    let directory = scratch_dir("tab-preview-replacement");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    let third = directory.join("third.txt");
    for path in [&first, &second, &third] {
        fs::write(path, "text").unwrap();
    }
    let mut app = NativeApplication::new(None).unwrap();
    assert!(app.open_file_with_preview(&first, true));
    assert!(app.open_file_with_preview(&second, true));
    assert!(app.tabs_state.tabs.tabs().iter().all(|tab| tab.path.as_ref() != Some(&first)));
    assert!(app.tabs_state.closed_tabs.is_empty());
    let second_id = app.pane_mut().tab;
    let menu = TabMenu::new(second_id, 0, Point { x: 0.0, y: 0.0 });
    app.run_tab_menu_action(&menu, TabMenuAction::TogglePinned);
    assert!(app.open_file_with_preview(&third, true));
    app.close_tabs_in_bulk(true);
    assert!(app.tabs_state.tabs.tab(second_id).is_some());
    assert!(app.tabs_state.tabs.tabs().iter().all(|tab| tab.path.as_ref() != Some(&third)));
}

#[test]
fn closing_all_never_discards_a_file_when_saving_fails() {
    let directory = scratch_dir("close-all-save-conflict");
    let path = directory.join("notes.txt");
    fs::write(&path, "original").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    assert!(app.open_file(&path));
    let file = app.pane_mut().tab;
    app.pane_mut().editor.insert("unsaved").unwrap();
    fs::write(&path, "different on disk").unwrap();

    app.close_tabs_in_bulk(false);
    assert!(app.handle_prompt_key(&character("s")));
    let index = app.tabs_state.tabs.index_of(file).expect("the dirty tab remains open");
    assert!(app.panes[index].is_dirty());
    assert!(matches!(app.panels_state.prompt, Some(Prompt::ChangedOnDisk { .. })));
    assert_eq!(fs::read_to_string(path).unwrap(), "different on disk");
}

#[test]
fn reopening_a_closed_tab_returns_to_its_file() {
    let directory = scratch_dir("reopen-closed-tab");
    let path = directory.join("notes.txt");
    fs::write(&path, "notes").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    assert!(app.open_file(&path));
    let id = app.pane_mut().tab;
    app.close_tab_by_id(id);
    app.reopen_closed_tab();
    assert_eq!(app.pane_mut().document.as_ref().unwrap().path(), path);
    assert!(app.tabs_state.closed_tabs.is_empty());
}

#[test]
fn the_empty_explorer_opens_a_folder_and_keeps_its_root() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let panel = Rect::new(0.0, 0.0, 220.0, 300.0);
    let rows = app.sidebar_rows(panel);
    let button = rows.iter().find(|row| matches!(
        &row.action, SideBarAction::RunCommand(id) if id == "workspace.openFolder"
    )).expect("the empty explorer offers a folder button");
    app.press_the_side_bar(button.rect.origin, panel, &[]);
    assert!(app.panels_state.add_folder_box.is_some());
    let root = scratch_dir("explorer-open-folder");
    let file = root.join("notes.txt");
    fs::write(&file, "notes").expect("the file is written");
    assert!(!app.open_project_folder(&file));
    assert!(app.explorer_state.tree.is_none());
    assert!(app.open_project_folder(&root));
    app.show_tree_of(&root.join("nested").join("notes.txt"));
    assert_eq!(app.explorer_state.tree.as_ref().unwrap().roots()[0], root);
}

#[test]
fn the_name_of_a_new_folder_is_typed_where_the_folder_will_stand() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let root = scratch_dir("explorer-new-folder-row");
    fs::create_dir(root.join("internal")).expect("the folder is made");
    fs::write(root.join("main.go"), "package worker\n").expect("the file is written");
    fs::write(root.join("internal").join("store.go"), "package store\n")
        .expect("the file is written");
    assert!(app.open_project_folder(&root));
    app.show_tree_of(&root.join("internal"));
    let panel = Rect::new(0.0, 0.0, 220.0, 300.0);

    // The folder that is selected is the one the entry goes into.
    app.explorer_state.explorer_selection = vec![root.join("internal")];
    app.open_explorer_edit("newFolder");
    assert!(app.explorer_state.explorer_edit.is_some());
    app.explorer_state.explorer_edit.as_mut().expect("the box is open").1.set_text("sqls");

    let rows = app.sidebar_rows(panel);
    let index = rows
        .iter()
        .position(|row| matches!(row.action, SideBarAction::Editing(_)))
        .expect("the name is typed in a row of the tree");
    let row = &rows[index];
    assert!(row.directory, "the mark in front of the name is a folder");
    assert_eq!(row.title, "sqls");
    assert!(
        rows[index - 1].title.ends_with("internal"),
        "the row stands inside the folder that is selected, first among its children"
    );
    assert_eq!(row.depth, rows[index - 1].depth + 1);
    assert!(
        rows.len() > index + 1,
        "the rows under the name move down: the row of the file that was there is still drawn"
    );
}

#[test]
fn the_name_of_a_new_file_goes_to_the_top_of_the_tree_when_nothing_is_selected() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let root = scratch_dir("explorer-new-file-row");
    fs::write(root.join("main.go"), "package worker\n").expect("the file is written");
    assert!(app.open_project_folder(&root));
    app.explorer_state.explorer_selection.clear();
    app.open_explorer_edit("newFile");
    assert!(app.explorer_state.explorer_edit.is_some());
    app.explorer_state.explorer_edit.as_mut().expect("the box is open").1.set_text("notes.txt");

    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 300.0));
    assert_eq!(rows[0].title, "notes.txt");
    assert!(!rows[0].directory, "a new file is marked as a file");
    assert!(matches!(rows[0].action, SideBarAction::Editing(_)));
    assert_eq!(rows[0].depth, 0);
}

#[test]
fn the_tree_and_the_text_take_the_same_key_by_turns() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let root = scratch_dir("explorer-f2");
    fs::write(root.join("main.go"), "package worker\n").expect("the file is written");
    assert!(app.open_project_folder(&root));
    app.explorer_pick(&root.join("main.go"));

    // The tree has the keys: F2 renames the file that is picked.
    app.explorer_state.explorer_focus = true;
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F2)).as_deref(),
        Some("explorer.rename")
    );
    assert_eq!(
        app.command_of_the_key(&character("c")).as_deref(),
        None,
        "Ctrl+C is read when the control key is held; a plain letter is no command"
    );

    // The text has them: the same key is the name at the caret.
    app.explorer_state.explorer_focus = false;
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F2)).as_deref(),
        Some("editor.rename")
    );
}

#[test]
fn the_tree_walks_with_the_arrow_keys() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let root = scratch_dir("explorer-arrows");
    fs::write(root.join("a.txt"), "one\n").expect("the file is written");
    fs::write(root.join("b.txt"), "two\n").expect("the file is written");
    assert!(app.open_project_folder(&root));
    app.explorer_state.explorer_focus = true;
    app.explorer_pick(&root.join("a.txt"));

    assert!(app.handle_explorer_key(&named(NamedKey::ArrowDown)));
    assert_eq!(app.explorer_primary(), Some(root.join("b.txt").as_path()));
    assert!(app.handle_explorer_key(&named(NamedKey::ArrowUp)));
    assert_eq!(app.explorer_primary(), Some(root.join("a.txt").as_path()));
    assert!(app.handle_explorer_key(&named(NamedKey::End)));
    assert_eq!(app.explorer_primary(), Some(root.join("b.txt").as_path()));

    // Esc gives the keyboard back to the text.
    assert!(app.handle_explorer_key(&named(NamedKey::Escape)));
    assert!(!app.explorer_state.explorer_focus);
    assert!(!app.handle_explorer_key(&named(NamedKey::ArrowDown)));
}

#[test]
fn ctrl_click_picks_more_than_one_row() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let root = scratch_dir("explorer-multi-pick");
    let first = root.join("one.txt");
    let second = root.join("two.txt");
    for file in [&first, &second] {
        fs::write(file, "x\n").expect("the file is written");
    }
    assert!(app.open_project_folder(&root));

    app.explorer_pick(&first);
    app.explorer_pick_more(&second);
    assert_eq!(app.explorer_state.explorer_selection, vec![first.clone(), second.clone()]);
    app.explorer_pick_more(&first);
    assert_eq!(app.explorer_state.explorer_selection, vec![second.clone()]);
}

#[test]
#[cfg(windows)]
fn a_deleted_file_can_be_put_back() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let root = scratch_dir("explorer-undo-delete");
    let file = root.join("notes.txt");
    fs::write(&file, "the notes\n").expect("the file is written");
    assert!(app.open_project_folder(&root));
    app.explorer_pick(&file);
    app.open_explorer_edit("delete");
    assert!(app.explorer_state.explorer_edit.is_some());

    app.finish_explorer_edit(ExplorerEdit::Delete(file.clone()), "")
        .expect("the file is deleted");
    assert!(!file.exists(), "the file is off the disk");
    assert_eq!(app.explorer_state.explorer_deleted.len(), 1);

    if !app.explorer_state.explorer_deleted[0].in_the_trash {
        // The machine has no trash for the place the file was in: the
        // file is gone, and the editor says so.
        eprintln!("skipping the put back: this machine has no trash for the file");
        return;
    }
    app.put_the_deleted_back();
    assert!(file.exists(), "the file is back where it was");
    assert_eq!(
        fs::read_to_string(&file).expect("the file is readable"),
        "the notes\n"
    );
    assert!(app.explorer_state.explorer_deleted.is_empty());
}

#[test]
fn the_agent_panel_is_closed_until_it_is_opened() {
    let app = NativeApplication::new(None).expect("the application starts");
    let layout = app.window_layout(Size::new(1280.0, 800.0));
    assert_eq!(
        layout.agent_panel.size.width, 0.0,
        "a panel that says 'not configured' is not worth a third of the window"
    );
}

#[test]
fn the_agent_panel_is_opened_and_closed_with_its_key() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;

    assert!(app.run_the_command_of_the_key(&character("m")));
    let layout = app.window_layout(Size::new(1280.0, 800.0));
    assert!(layout.agent_panel.size.width > 0.0, "the panel is open");

    assert!(app.run_the_command_of_the_key(&character("m")));
    let layout = app.window_layout(Size::new(1280.0, 800.0));
    assert_eq!(layout.agent_panel.size.width, 0.0, "the panel is closed again");
}

#[test]
fn opening_the_agent_panel_gives_its_input_the_keyboard() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.toggle_agent_panel();

    assert!(app.agent_state.agent_panel_open);
    assert!(app.agent_state.agent_input_focused);
}

#[test]
fn clicking_the_ai_activity_opens_and_focuses_the_conversation() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let layout = app.window_layout(Size::new(1280.0, 800.0));

    app.press_activity_bar(
        Point {
            x: layout.activity_bar.origin.x + 24.0,
            y: layout.activity_bar.origin.y + 6.0 * activity_bar::ITEM_HEIGHT + 10.0,
        },
        &layout,
    );

    assert!(app.agent_state.agent_panel_open);
    assert!(app.agent_state.agent_input_focused);
}

#[test]
fn empty_tool_sections_offer_real_commands_instead_of_dead_text() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let panel = Rect::new(0.0, 0.0, 220.0, 600.0);

    app.layout_state.sidebar.section = Section::Builtin(Activity::Search);
    assert_eq!(
        app.sidebar_rows(panel)[0].action,
        SideBarAction::RunCommand("workspace.openFolder".to_owned())
    );
    app.layout_state.sidebar.section = Section::Builtin(Activity::SourceControl);
    assert_eq!(
        app.sidebar_rows(panel)[0].action,
        SideBarAction::RunCommand("git.showChanges".to_owned())
    );
    app.layout_state.sidebar.section = Section::Builtin(Activity::Debug);
    assert_eq!(
        app.sidebar_rows(panel)[0].action,
        SideBarAction::RunCommand("debug.start".to_owned())
    );
}

#[test]
fn source_control_groups_staged_and_unstaged_changes() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.git_state.source_control = Some(GitStatus {
        entries: vec![
            git::GitEntry {
                path: "staged.rs".to_owned(),
                state: "M".to_owned(),
                staged: true,
            },
            git::GitEntry {
                path: "working.rs".to_owned(),
                state: "M".to_owned(),
                staged: false,
            },
        ],
    });
    app.layout_state.sidebar.section = Section::Builtin(Activity::SourceControl);

    let rows = app.sidebar_rows(Rect::new(0.0, 28.0, 220.0, 600.0));

    assert_eq!(rows[0].title, "暂存的更改");
    assert_eq!(rows[1].title, "staged.rs");
    assert_eq!(rows[2].title, "取消暂存");
    assert_eq!(rows[3].title, "更改");
    assert_eq!(rows[4].title, "working.rs");
    assert_eq!(rows[5].title, "暂存");
    assert_eq!(
        rows[5].action,
        SideBarAction::StageGitPath("working.rs".to_owned())
    );
}

#[test]
fn source_control_commit_input_does_not_need_the_old_git_panel() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.git_state.git.is_none());

    app.open_source_control_commit_input();

    assert!(app.git_state.commit_box.is_some());
    assert!(app.status.as_deref().is_some_and(|status| status.contains("提交说明")));
}

#[test]
fn the_agent_input_edits_text_and_escape_returns_the_keyboard() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.focus_agent_input();

    assert!(app.handle_agent_input_key(&character("h"), Some("hello")));
    assert_eq!(app.agent_state.agent_input.text(), "hello");
    assert!(app.handle_agent_input_key(&named(NamedKey::Backspace), None));
    assert_eq!(app.agent_state.agent_input.text(), "hell");
    assert!(app.handle_agent_input_key(&named(NamedKey::Escape), None));
    assert!(!app.agent_state.agent_input_focused);
}

#[test]
fn the_composer_puts_the_composition_where_the_caret_is() {
    // The composition of an input method stands at the caret: the text
    // after it follows it, and the caret stands after the composition.
    let mut input = RenameBox::message("询问 AI");
    input.set_text("abcd");
    input.left();
    input.left();
    let (question, caret) = the_question_of_the_composer(&input, "zhong");
    assert_eq!(question, "abzhongcd");
    assert_eq!(caret, 7, "the caret stands after the composition");

    // A box with nothing in it and nothing composed is the box that shows
    // the question it asks.
    let empty = RenameBox::message("询问 AI");
    let (question, caret) = the_question_of_the_composer(&empty, "");
    assert_eq!(question, "");
    assert_eq!(caret, 0);
}

#[test]
fn an_empty_agent_question_is_not_sent() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.focus_agent_input();

    assert!(app.handle_agent_input_key(&named(NamedKey::Enter), None));

    assert!(app.agent_state.agent.is_none());
    assert_eq!(app.agent_state.agent_error.as_deref(), Some("请输入问题后再发送"));
}

#[test]
fn the_window_does_not_wait_for_the_agent_endpoint() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.agent_state.endpoint = Some(EndpointSettings {
        program: "codeweaver-no-such-agent-endpoint".to_owned(),
        args: Vec::new(),
        cwd: std::env::temp_dir(),
    });

    let asked_at = Instant::now();
    app.start_agent_turn_with_prompt("hello".to_owned());
    assert!(
        asked_at.elapsed() < Duration::from_secs(2),
        "the question returns at once, the endpoint is started behind it"
    );
    assert!(
        app.agent_state.starting_agent.is_some(),
        "the session that is coming up is remembered"
    );

    let deadline = Instant::now() + Duration::from_secs(10);
    while app.agent_state.starting_agent.is_some() && Instant::now() < deadline {
        app.pump_agent_start();
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(app.agent_state.starting_agent.is_none(), "the attempt is over");
    assert!(app.agent_state.agent.is_none(), "no session was opened");
    assert!(
        app.agent_state.agent_error.is_some(),
        "the reason the endpoint did not start is reported"
    );
}

#[test]
fn acp_snapshot_updates_can_be_approved_in_the_editor() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let endpoint = root.parent().unwrap().join("codeweaver-hermes-lab/dist/acp/server.js");
    if !endpoint.is_file() {
        eprintln!("Skipping ACP integration test: {} is unavailable", endpoint.display());
        return;
    }
    let node = std::env::var("CODEWEAVER_TEST_NODE").unwrap_or_else(|_| "node".into());
    if let Err(error) = std::process::Command::new(&node).arg("--version").output() {
        assert!(std::env::var_os("CODEWEAVER_TEST_NODE").is_none(), "could not start configured Node.js: {error}");
        eprintln!("Skipping ACP integration test: could not start Node.js: {error}");
        return;
    }
    let fixture = root.join("crates/agent-acp/tests/fixtures/mock-acp-agent.mjs");
    let directory = scratch_dir("acp-snapshot-review");
    let path = directory.join("fixture.txt");
    let original = "first\nkeep\nlast\n";
    std::fs::write(&path, original).unwrap();
    let mut app = NativeApplication::new(Some(path.clone())).unwrap();
    app.settings_state.settings_path = Some(directory.join("settings.json"));
    app.put_the_setting(agent::COMMAND, &SettingValue::Text(node));
    let args = serde_json::to_string(&[fixture.to_string_lossy().as_ref(), "snapshot"]).unwrap();
    app.put_the_setting(agent::ARGS, &SettingValue::Text(args));
    app.put_the_setting(agent::CWD, &SettingValue::Text(directory.to_string_lossy().into_owned()));
    app.start_agent_turn_with_prompt("Propose a change".to_owned());

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.agent_state.starting_agent.is_some() && std::time::Instant::now() < deadline {
        app.pump_agent_start();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(app.agent_state.agent.is_some(), "{:?}", app.agent_state.agent_error);
    while app.agent_state.agent.as_ref().unwrap().is_running() && std::time::Instant::now() < deadline {
        app.pump_agent();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let panel = app.agent_state.agent.as_ref().unwrap().panel();
    assert_eq!(panel.last_stop_reason, Some(codeweaver_agent_acp::StopReason::EndTurn));
    assert!(panel.diff_previews.is_empty());
    assert_eq!(panel.diff_for("fixture.txt").unwrap().hunks.len(), 2);
    assert!(app.decide_hunk(0, HunkDecision::Rejected));
    assert!(app.decide_hunk(1, HunkDecision::Approved));
    app.apply_pending_diff();
    assert_eq!(app.panes[front_tab(&app.groups)].editor.text(), "first\nkeep\nLAST\n");
    assert_eq!(std::fs::read_to_string(path).unwrap(), original);
}

#[test]
fn the_context_that_is_offered_is_the_bounded_snapshot() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let endpoint = root.parent().unwrap().join("codeweaver-hermes-lab/dist/acp/server.js");
    if !endpoint.is_file() {
        eprintln!("Skipping ACP integration test: {} is unavailable", endpoint.display());
        return;
    }
    let node = std::env::var("CODEWEAVER_TEST_NODE").unwrap_or_else(|_| "node".into());
    if let Err(error) = std::process::Command::new(&node).arg("--version").output() {
        assert!(std::env::var_os("CODEWEAVER_TEST_NODE").is_none(), "could not start configured Node.js: {error}");
        eprintln!("Skipping ACP integration test: could not start Node.js: {error}");
        return;
    }
    let fixture = root.join("crates/agent-acp/tests/fixtures/mock-acp-agent.mjs");
    let directory = scratch_dir("acp-context-snapshot");
    let path = directory.join("fixture.txt");
    let text = (0..500)
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&path, &text).unwrap();
    let mut app = NativeApplication::new(Some(path.clone())).unwrap();
    // The caret is deep in the file, so the top of the file and the lines
    // around the caret are two different pieces.
    let front = front_tab(&app.groups);
    app.panes[front]
        .editor
        .set_carets(&[codeweaver_text::TextOffset(3_000)]);
    let session = AgentSession::start(&EndpointSettings {
        program: node,
        args: vec![fixture.to_string_lossy().into_owned(), "context".into()],
        cwd: directory,
    }).unwrap();
    app.agent_state.agent = Some(session);
    app.refresh_agent_context();

    let panel = app.agent_state.agent.as_ref().unwrap().panel();
    let head = panel
        .context
        .iter()
        .find(|item| item.piece.kind == codeweaver_context::PieceKind::FileBody)
        .expect("the top of the file is offered");
    let window = panel
        .context
        .iter()
        .find(|item| item.piece.kind == codeweaver_context::PieceKind::VisibleRange)
        .expect("the window around the caret is offered");
    // The top of the file is sent, but not all of it, and the lines
    // around the caret are sent instead of the whole file.
    assert!(head.piece.text.contains("line 0"));
    assert!(!head.piece.text.contains("line 100"));
    assert!(!window.piece.text.contains("line 0\n"));
    let sent: usize = panel
        .selected_context()
        .iter()
        .map(|item| item.bytes())
        .sum();
    assert!(
        sent < text.len(),
        "the whole file is not sent: {sent} bytes of {}",
        text.len()
    );
    // The prefix is the part that does not move while the person types.
    let snapshot = app.agent_state.agent.as_ref().unwrap().panel().snapshot.as_ref();
    assert!(snapshot.is_some(), "the snapshot is kept");
    assert!(!snapshot.unwrap().prefix_id.is_empty());
}

#[test]
fn the_key_that_writes_the_approved_blocks_is_not_the_key_of_the_code_actions() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    // Alt+Enter asks the server what it offers to do about the place of
    // the caret.
    app.modifiers = ModifiersState::ALT;
    assert!(
        app.handle_action_key(&named(NamedKey::Enter)),
        "Alt+Enter is the key of the code actions"
    );

    // Ctrl+Alt+Enter writes the approved blocks of a change into the
    // buffer. The code actions must not take it: a change that is
    // approved but never written is not approved at all.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::ALT;
    assert!(
        !app.handle_action_key(&named(NamedKey::Enter)),
        "Ctrl+Alt+Enter is not the key of the code actions"
    );
}

#[test]
fn the_approved_blocks_reach_the_buffer_through_the_keys() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let endpoint = root.parent().unwrap().join("codeweaver-hermes-lab/dist/acp/server.js");
    if !endpoint.is_file() {
        eprintln!("Skipping ACP integration test: {} is unavailable", endpoint.display());
        return;
    }
    let node = std::env::var("CODEWEAVER_TEST_NODE").unwrap_or_else(|_| "node".into());
    if let Err(error) = std::process::Command::new(&node).arg("--version").output() {
        assert!(std::env::var_os("CODEWEAVER_TEST_NODE").is_none(), "could not start configured Node.js: {error}");
        eprintln!("Skipping ACP integration test: could not start Node.js: {error}");
        return;
    }
    let fixture = root.join("crates/agent-acp/tests/fixtures/mock-acp-agent.mjs");
    let directory = scratch_dir("acp-keys-review");
    let path = directory.join("fixture.txt");
    let original = "first\nkeep\nlast\n";
    std::fs::write(&path, original).unwrap();
    let mut app = NativeApplication::new(Some(path.clone())).unwrap();
    let mut session = AgentSession::start(&EndpointSettings {
        program: node,
        args: vec![fixture.to_string_lossy().into_owned(), "snapshot".into()],
        cwd: directory,
    }).unwrap();
    session.start_prompt_with_context("Propose a change", &[]).unwrap();
    app.agent_state.agent = Some(session);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.agent_state.agent.as_ref().unwrap().is_running() && std::time::Instant::now() < deadline {
        app.pump_agent();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        app.agent_state.agent.as_ref().unwrap().panel().diff_for("fixture.txt").unwrap().hunks.len(),
        2
    );

    // The keys the person presses, in the order the window hands them
    // out: the code actions are asked before the agent is.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::ALT;
    assert!(
        app.handle_agent_key(&character("1")),
        "Ctrl+Alt+1 picks the first block"
    );
    assert!(
        app.handle_agent_key(&character("a")),
        "Ctrl+Alt+A approves the picked block"
    );
    assert!(
        !app.handle_action_key(&named(NamedKey::Enter)),
        "Ctrl+Alt+Enter is not the key of the code actions"
    );
    assert!(
        app.handle_agent_key(&named(NamedKey::Enter)),
        "Ctrl+Alt+Enter writes the approved blocks"
    );

    let proposal = app.agent_state.agent.as_ref().unwrap().panel().diff_for("fixture.txt").unwrap();
    assert_eq!(proposal.approved_count(), 1, "one block is approved");
    assert_eq!(
        app.panes[front_tab(&app.groups)].editor.text(),
        "FIRST\nkeep\nlast\n",
        "the approved block is in the buffer"
    );
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        original,
        "the file on disk is not written yet"
    );
}

#[test]
fn a_submitted_agent_question_is_kept_when_the_endpoint_cannot_start() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.agent_state.endpoint = Some(EndpointSettings {
        program: "codeweaver-endpoint-that-does-not-exist.exe".to_owned(),
        args: Vec::new(),
        cwd: scratch_dir("agent-input-endpoint"),
    });
    app.focus_agent_input();
    app.handle_agent_input_key(&character("h"), Some("explain this code"));

    assert!(app.handle_agent_input_key(&named(NamedKey::Enter), None));

    assert_eq!(app.agent_state.agent_input.text(), "explain this code");

    // The endpoint is started behind the window, so the reason it cannot
    // start is reported by the next frame and not by the key press.
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.agent_state.starting_agent.is_some() && Instant::now() < deadline {
        app.pump_agent_start();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        app.agent_state.agent_error.is_some(),
        "the missing endpoint is reported"
    );
    assert_eq!(app.agent_state.agent_input.text(), "explain this code");
}

// ---- DF-1004: the extensions are installed, taken away, and read again.

/// An extension in a folder of its own, ready to be installed.
///
/// It brings a command, so that the command table can be looked at after
/// it is installed.
///
/// The `key` is the name of the folder the extension is written in:
/// **every check has a folder of its own**, because a scratch folder is
/// wiped before it is made, and two checks that share one wipe each
/// other's.
fn an_extension_to_install(key: &str) -> PathBuf {
    let directory = scratch_dir(&format!("extension-to-install-{key}"));
    let folder = directory.join("source").join("my-tool");
    fs::create_dir_all(&folder).expect("the folder is made");
    fs::write(
        folder.join("extension.json"),
            r#"{ "name": "my-tool", "displayName": "My Tool", "version": "1.0.0",
                 "engines": { "codeweaver": ">=0.10.0" }, "main": "./main.js",
                 "contributes": { "commands": [
                    { "command": "my-tool.go", "title": "跑 My Tool" }
                 ] } }"#,
    )
    .expect("the manifest is written");
    folder
}

/// An editor whose extensions live in a folder of their own.
///
/// The folder of the user is not touched: the checks of this crate write
/// in a folder of their own. The settings are in a file of their own for
/// the same reason — a check that writes a setting must not write into the
/// settings of the person who runs it.
fn an_editor_with_its_own_extension_folder(name: &str) -> (NativeApplication, PathBuf) {
    let directory = scratch_dir(name);
    let folder = directory.join("extensions");
    fs::create_dir_all(&folder).expect("the folder is made");
    let mut app = an_editor_with_settings_in(directory.join("settings.json"));
    app.extensions_state.extension_folder = Some(folder.clone());
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![folder.clone()]);
    (app, folder)
}

/// An editor whose settings are in a file of their own.
///
/// The file of the person who runs the tests is not touched: a check that
/// writes a setting must not write into the settings of the person. It
/// also must not **read** them: a check that says what happens when a
/// setting is not there would otherwise be told about the settings of
/// whoever runs the checks.
fn an_editor_with_its_own_settings(name: &str) -> (NativeApplication, PathBuf) {
    let directory = scratch_dir(name);
    let path = directory.join("settings.json");
    let app = an_editor_with_settings_in(path.clone());
    (app, path)
}

#[test]
fn acp_endpoint_uses_saved_user_settings() {
    let (mut app, path) = an_editor_with_its_own_settings("acp-user-settings");
    app.put_the_setting(agent::COMMAND, &SettingValue::Text("node".into()));
    let args = r#"["D:/My Agents/acp-server.js", "--stdio"]"#;
    app.put_the_setting(agent::ARGS, &SettingValue::Text(args.into()));
    app.put_the_setting(agent::CWD, &SettingValue::Text("D:/My Agents".into()));

    let endpoint = app.agent_endpoint().unwrap();
    assert_eq!(endpoint.program, "node");
    assert_eq!(endpoint.args, ["D:/My Agents/acp-server.js", "--stdio"]);
    assert_eq!(endpoint.cwd, PathBuf::from("D:/My Agents"));
    assert_eq!(UserSettings::read(Some(path)).text(agent::ARGS), Some(args));
}

/// An editor whose settings are in the file that is named.
fn an_editor_with_settings_in(path: PathBuf) -> NativeApplication {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.settings_path = Some(path.clone());
    app.settings_state.user_settings = UserSettings::read(Some(path.clone()));
    // The secrets live next to the settings: a check must not read or
    // write the secrets of the person who runs it.
    app.settings_state.secrets = secrets::SecretStore::read(Some(&path));
    app
}

#[test]
fn an_extension_is_installed_and_its_command_comes_with_it() {
    let source = an_extension_to_install("install");
    let (mut app, folder) = an_editor_with_its_own_extension_folder("extension-install");

    // The command opens the box that asks for the folder.
    assert!(app.run_named_command("extension.install"));
    assert!(app.extensions_state.extension_box.is_some(), "the box asks for the path");

    app.extensions_state.extension_box
        .as_mut()
        .expect("the box is open")
        .set_text(&source.display().to_string());
    app.handle_extension_box_key(&named(NamedKey::Enter), None);

    assert_eq!(app.extensions_state.extensions.len(), 1, "the extension is installed");
    assert!(
        app.commands.get("my-tool.go").is_some(),
        "its command is in the command table"
    );
    assert!(
        folder.join("my-tool").is_dir(),
        "the extension is in the folder of the user"
    );
    assert!(app.extensions_state.extension_box.is_none(), "the box is closed");
    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("装好了"), "got {said}");
}

// ---- The secrets of the person.

#[test]
fn a_secret_is_kept_and_the_value_is_never_in_the_clear() {
    let (mut app, settings) = an_editor_with_its_own_settings("secrets-keep");

    app.put_a_secret("github.token", "ghp_abcdefghijklmnop");

    assert_eq!(
        app.settings_state.secrets.get("github.token"),
        Some("ghp_abcdefghijklmnop"),
        "the secret is in the store"
    );
    assert!(app.settings_state.secrets.has("github.token"), "the secret is in the store");
    // The store is next to the settings of the person.
    let file = settings
        .parent()
        .expect("the settings are in a folder")
        .join(codeweaver_workspace::secrets::THE_FILE);
    assert!(file.exists(), "the store is written down");
    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains("ghp_abcdefghijklmnop"), "the value is in the clear");
    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("记下了"), "got {said}");
}

#[test]
fn the_value_of_a_secret_is_hidden_on_the_way_out() {
    let (mut app, _directory) = an_editor_with_its_own_settings("secrets-mask");
    app.put_a_secret("github.token", "ghp_abcdefghijklmnop");

    let masked = app.settings_state.secrets.mask("the token is ghp_abcdefghijklmnop");

    assert!(!masked.contains("ghp_abcdefghijklmnop"), "got {masked}");
    assert!(masked.contains("{github.token}"), "got {masked}");
}

#[test]
fn an_empty_value_takes_the_secret_out() {
    let (mut app, _directory) = an_editor_with_its_own_settings("secrets-remove");
    app.put_a_secret("github.token", "ghp_abcdefghijklmnop");

    app.put_a_secret("github.token", "");

    assert!(!app.settings_state.secrets.has("github.token"), "the secret is gone");
    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("拿掉了"), "got {said}");
}

#[test]
fn the_secrets_are_on_the_page_of_the_settings_and_their_values_are_not() {
    let (mut app, _directory) = an_editor_with_its_own_settings("secrets-page");
    app.put_a_secret("github.token", "ghp_abcdefghijklmnop");

    app.open_settings();

    let page = app.settings_state.settings_page.as_ref().expect("the page is open");
    let secret = page
        .settings()
        .iter()
        .find(|setting| setting.category == "secrets")
        .expect("the secrets have a kind of their own");
    let settings::Control::Secret { name, is_set } = &secret.control else {
        panic!("the secret is a box of its own");
    };
    assert_eq!(name, "github.token");
    assert!(is_set, "the secret has a value");
    // The value is not in the page: the box knows only that there is one.
    let value = secret.control.value();
    assert_eq!(value, settings::Value::Flag(true));
}

#[test]
fn the_secrets_are_given_to_the_terminal_as_environment_variables() {
    let (mut app, _directory) = an_editor_with_its_own_settings("secrets-terminal");
    app.put_a_secret("github.token", "ghp_abcdefghijklmnop");

    let variables = app.settings_state.secrets.environment();

    assert!(
        variables.contains(&("GITHUB_TOKEN".to_owned(), "ghp_abcdefghijklmnop".to_owned())),
        "got {variables:?}"
    );
}

#[test]
fn the_material_of_a_question_does_not_carry_the_value_of_a_secret() {
    let (mut app, _directory) = an_editor_with_its_own_settings("secrets-material");
    app.put_a_secret("github.token", "ghp_abcdefghijklmnop");

    let question = ai_ask::Question {
        title: "解释".to_owned(),
        question: "这是什么".to_owned(),
        material: vec![ai_ask::Material {
            reason: "选中的部分".to_owned(),
            path: "src/app.rs".to_owned(),
            text: "the token is ghp_abcdefghijklmnop".to_owned(),
        }],
    };

    app.ask_the_agent_about(question);

    let material = &app.agent_state.pending_material;
    assert_eq!(material.len(), 1);
    assert!(
        !material[0].text.contains("ghp_abcdefghijklmnop"),
        "the value is in the material: {}",
        material[0].text
    );
    assert!(
        material[0].text.contains("{github.token}"),
        "got {}",
        material[0].text
    );
}

#[test]
fn the_context_of_a_request_does_not_carry_the_value_of_a_secret() {
    let (mut app, _directory) = an_editor_with_its_own_settings("secrets-context");
    app.put_a_secret("github.token", "ghp_abcdefghijklmnop");

    // A file that holds the value of the secret is opened, so that the
    // buffer really holds it.
    let directory = scratch_dir("secrets-context-file");
    let path = directory.join("notes.txt");
    fs::write(&path, "the token is ghp_abcdefghijklmnop\n").unwrap();
    app.open_file(&path);

    // The snapshot is built the way the editor builds it: the pieces are
    // cut out of the buffer, and then the values of the secrets are
    // hidden.
    let front = front_tab(&app.groups);
    let file = context::OpenFile {
        path: "notes.txt",
        editor: &app.panes[front].editor,
        kept_out: false,
    };
    let mut cache = context::Cache::new();
    let snapshot = context::build_snapshot(
        Some(&file),
        &[],
        &[],
        &codeweaver_context::BudgetPolicy::default(),
        &mut cache,
        &|text| app.settings_state.secrets.mask(text),
    );

    let text: String = snapshot
        .pieces
        .iter()
        .map(|piece| piece.text.as_str())
        .collect::<Vec<&str>>()
        .join("\n");
    assert!(!text.contains("ghp_abcdefghijklmnop"), "got {text}");
    assert!(text.contains("{github.token}"), "got {text}");
}

// ---- DF-1008: an extension that comes in a package is installed.

/// A package with an extension in it, ready to be installed.
///
/// The `key` is the name of the folder the package is written in:
/// **every check has a folder of its own**, because a scratch folder is
/// wiped before it is made, and two checks that share one wipe each
/// other's.
fn a_package_to_install(key: &str) -> PathBuf {
    let directory = scratch_dir(&format!("extension-package-to-install-{key}"));
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, content) in [
        (
            "my-tool/extension.json",
                r#"{ "name": "my-tool", "displayName": "My Tool", "version": "1.0.0",
                     "engines": { "codeweaver": ">=0.10.0" }, "main": "./main.js",
                     "contributes": { "commands": [
                        { "command": "my-tool.go", "title": "跑 My Tool" }
                     ] } }"#,
        ),
        ("my-tool/main.js", "export function activate() {}\n"),
    ] {
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        writer
            .start_file(name, options)
            .expect("the entry starts");
        std::io::Write::write_all(&mut writer, content.as_bytes())
            .expect("the entry is written");
    }
    let bytes = writer
        .finish()
        .expect("the package is finished")
        .into_inner();
    let path = directory.join("my-tool.zip");
    fs::write(&path, bytes).expect("the package is written");
    path
}

#[test]
fn an_extension_in_a_package_is_installed_and_its_command_comes_with_it() {
    let package = a_package_to_install("package");
    let (mut app, folder) =
        an_editor_with_its_own_extension_folder("extension-install-package");

    // The command opens the box that asks for the path.
    assert!(app.run_named_command("extension.install"));
    app.extensions_state.extension_box
        .as_mut()
        .expect("the box is open")
        .set_text(&package.display().to_string());
    app.handle_extension_box_key(&named(NamedKey::Enter), None);

    assert_eq!(app.extensions_state.extensions.len(), 1, "the extension is installed");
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
    assert!(app.extensions_state.extension_box.is_none(), "the box is closed");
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
    app.extensions_state.extension_box
        .as_mut()
        .expect("the box is open")
        .set_text(&source.display().to_string());
    app.handle_extension_box_key(&named(NamedKey::Enter), None);

    assert!(app.extensions_state.extensions.is_empty(), "nothing was installed");
    let said = app.status.clone().expect("the editor says why");
    assert!(said.contains("extension.json"), "got {said}");
    assert!(app.extensions_state.extension_box.is_some(), "the box stays open");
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
    assert_eq!(app.extensions_state.extensions.len(), 1, "there is still one extension");
}

#[test]
fn an_extension_is_taken_away_and_its_command_goes_with_it() {
    let source = an_extension_to_install("other-tab");
    let (mut app, folder) = an_editor_with_its_own_extension_folder("extension-uninstall");
    assert!(app.install_the_extension(&source.display().to_string()));
    assert!(app.commands.get("my-tool.go").is_some(), "the command is there");

    assert!(app.run_named_command("extension.uninstall"));
    let box_ = app.extensions_state.extension_pick_box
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
    assert!(app.extensions_state.extensions.is_empty(), "the extension is not there anymore");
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
    let store_path = app.extensions_state.extension_store_path
        .clone()
        .expect("the switches have a place");

    // The extension is written down as coming from a market.
    let mut store = extensions::read_store(&store_path).store;
    store.record_source("my-tool", "https://example.org/index.json");
    extensions::write_store(&store_path, &store).expect("the store is written");

    assert!(app.run_named_command("extension.uninstall"));
    app.handle_extension_box_key(&named(NamedKey::Enter), None);
    app.handle_extension_box_key(&named(NamedKey::Enter), None);
    assert!(app.extensions_state.extensions.is_empty(), "the extension is gone");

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
    let box_ = app.extensions_state.extension_pick_box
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
    assert!(app.extensions_state.extension_pick_box.is_none(), "the box is closed");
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
    assert_eq!(app.extensions_state.extensions.len(), 1, "the extension is found");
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
    assert!(app.extensions_state.extension_host_problem.is_some(), "the host could not start");

    // The reload starts the host again: the reason it could not start is
    // said again, and not the one from before.
    app.extensions_state.extension_host_problem = Some("the reason from before".to_owned());
    app.reload_the_extensions();
    let problem = app.extensions_state.extension_host_problem
        .clone()
        .expect("the host was asked again");
    assert!(problem.contains("宿主起不来"), "got {problem}");
    assert_ne!(problem, "the reason from before", "the reason is a new one");
}

/// The fake host of the checks, when it has been built.
///
/// The binary belongs to the crate of the extension host: it is built
/// when the whole workspace is checked. A check that is not run is not a
/// check that passed, and it says so.
fn the_fake_host() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "fake-extension-host.exe"
    } else {
        "fake-extension-host"
    };
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join(if cfg!(debug_assertions) { "debug" } else { "release" })
        .join(name);
    if path.is_file() {
        Some(path)
    } else {
        eprintln!(
            "BLOCKED: the fake host has not been built ({}); the check of the host that is \
             replaced is not run at all. Build the whole workspace and run it again.",
            path.display()
        );
        None
    }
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
    assert!(!app.extensions_state.extension_hosts.is_empty(), "the host is running");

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
fn clicking_the_close_button_of_a_tab_closes_it() {
    let directory = scratch_dir("tab-close");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").expect("the file is written");
    fs::write(&second, "two\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&first);
    app.open_file(&second);
    let before = app.tabs_state.tabs.len();
    assert_eq!(before, 3, "the scratch tab and the two files");

    let items: Vec<(Tab, bool)> = app.tabs_state.tabs
        .tabs()
        .iter()
        .map(|tab| (tab.clone(), tab.dirty))
        .collect();
    let mut measurer = codeweaver_ui::MonospaceMeasurer::new(8.0);
    let strip = shell::TabStrip::layout(&items, 0, Rect::new(0.0, 0.0, 900.0, 34.0), &mut measurer);

    // A click in the middle of the close button of the first tab.
    let close = strip.items[0].close;
    let point = Point {
        x: close.origin.x + close.size.width / 2.0,
        y: close.origin.y + close.size.height / 2.0,
    };
    app.activate_tab_at(point, &strip);
    assert_eq!(app.tabs_state.tabs.len(), before - 1, "the tab was closed");
}

// ---- DF-1006: the extension has a view of its own.

/// A project with one extension that brings a view of its own.
///
/// The extension has a program when `with_main` is asked for: a view of
/// an extension without a program could never be filled.
fn a_project_with_an_extension_that_has_a_view(name: &str, with_main: bool) -> PathBuf {
    let directory = scratch_dir(name);
    let extension = extensions::project_folder(&directory).join("one");
    fs::create_dir_all(&extension).expect("the folder is made");
    let main = if with_main {
        r#""main": "./main.js","#
    } else {
        ""
    };
    fs::write(
        extension.join("extension.json"),
        format!(
            r#"{{ "name": "one", "displayName": "One", "version": "1.0.0",
                 "engines": {{ "codeweaver": ">=0.10.0" }},{main}
                 "contributes": {{
                    "commands": [ {{ "command": "one.go", "title": "跑 One" }} ],
                    "views": {{ "sidebar": [
                        {{ "id": "one.panel", "name": "我的面板" }}
                    ] }}
                 }} }}"#
        ),
    )
    .expect("the manifest is written");
    directory
}

/// An editor with an extension that brings a view of its own.
fn an_editor_with_a_view(name: &str, with_main: bool) -> NativeApplication {
    let directory = a_project_with_an_extension_that_has_a_view(name, with_main);
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);
    app
}

/// The section of the view of the extension, as the side bar knows it.
fn the_section_of_the_view() -> Section {
    Section::View {
        id: "one.panel".to_owned(),
        name: "我的面板".to_owned(),
        icon: None,
        picture: None,
    }
}

#[test]
fn the_view_of_an_extension_is_on_the_activity_bar() {
    let app = an_editor_with_a_view("extension-view-bar", true);

    let views = app.the_view_sections();
    assert_eq!(views.len(), 1, "the extension brought one view");
    assert_eq!(views[0].label(), "我的面板");

    // The sections are the editor's own seven, and then the views.
    let sections = app.the_sections();
    assert_eq!(sections.len(), 8);
    assert_eq!(sections[7], views[0]);
    assert_eq!(sections[7].id(), "one.panel");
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
fn the_rows_of_a_view_are_shown_in_the_side_bar() {
    let mut app = an_editor_with_a_view("extension-view-rows", true);

    app.apply_the_change(
        "view/setItems",
        &serde_json::json!({
            "view": "one.panel",
            "items": [ { "title": "第一条", "detail": "说明", "command": "one.go" } ]
        }),
    )
    .expect("the rows are put in the view");

    app.layout_state.sidebar.section = the_section_of_the_view();
    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 600.0));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "第一条");
    assert_eq!(rows[0].detail, "说明");
    assert_eq!(rows[0].action, SideBarAction::RunCommand("one.go".to_owned()));
}

#[test]
fn the_rows_of_a_view_are_replaced_and_not_added_to() {
    let mut app = an_editor_with_a_view("extension-view-replace", true);

    app.apply_the_change(
        "view/setItems",
        &serde_json::json!({
            "view": "one.panel",
            "items": [ { "title": "第一条" }, { "title": "第二条" } ]
        }),
    )
    .expect("the rows are put in the view");
    app.apply_the_change(
        "view/setItems",
        &serde_json::json!({
            "view": "one.panel",
            "items": [ { "title": "只有这一条" } ]
        }),
    )
    .expect("the rows are put in the view again");

    app.layout_state.sidebar.section = the_section_of_the_view();
    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 600.0));
    assert_eq!(rows.len(), 1, "the second call replaced the first one");
    assert_eq!(rows[0].title, "只有这一条");
}

#[test]
fn a_view_that_is_not_there_is_refused() {
    let mut app = an_editor_with_a_view("extension-view-unknown", true);

    let said = app
        .apply_the_change(
            "view/setItems",
            &serde_json::json!({ "view": "nothing.likes.this", "items": [] }),
        )
        .expect_err("there is no such view");
    assert!(said.contains("没有这个视图"), "got {said}");
}

/// A project with an extension whose manifest is what is given.
fn a_project_with_a_manifest(name: &str, manifest: &str) -> PathBuf {
    let directory = scratch_dir(name);
    let extension = extensions::project_folder(&directory).join("one");
    fs::create_dir_all(&extension).expect("the folder is made");
    fs::write(extension.join("extension.json"), manifest).expect("the manifest is written");
    directory
}

/// An editor with an extension whose manifest is what is given.
fn an_editor_with_a_manifest(name: &str, manifest: &str) -> NativeApplication {
    let directory = a_project_with_a_manifest(name, manifest);
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);
    app
}

/// The answer of the editor, when it is ready now.
fn the_ready_answer(
    app: &mut NativeApplication,
    extension: &str,
    method: &str,
    params: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    match app.the_answer_of_the_host(extension, 1, method, params) {
        TheAnswer::Ready(answer) => answer,
        TheAnswer::Later => panic!("the answer was not ready yet"),
    }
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
    assert!(answer["pid"].as_u64().is_some_and(|pid| pid > 0), "got {answer}");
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
fn a_process_without_a_command_is_refused() {
    let mut app = an_editor_with_a_manifest(
        "extension-process-no-command",
            r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "main": "./main.js",
                "permissions": [ "process.spawn" ] }"#,
    );
    let said = the_ready_answer(
        &mut app,
        "one",
        "process/spawn",
        &serde_json::json!({ "args": [] }),
    )
    .expect_err("there is no command");
    assert!(said.contains("command"), "got {said}");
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
    let theme = app.extensions_state.theme_registry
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
    assert_eq!(
        app.the_language_of(path),
        Some(codeweaver_syntax::Language::Rust),
        "the extension says the file is Rust"
    );
    // A file the editor knows by itself is not changed.
    assert_eq!(
        app.the_language_of(Path::new("C:/work/a.rs")),
        Some(codeweaver_syntax::Language::Rust)
    );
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
    let language = codeweaver_syntax::registry::language_of("mylang-one")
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
    let language = codeweaver_syntax::registry::language_of("rust").expect("rust is there");
    let info = codeweaver_syntax::registry::info_of(&language).expect("the language is there");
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
        codeweaver_syntax::registry::language_of("mylang-off").is_some(),
        "the language of the extension is in the registry"
    );

    app.toggle_extension("one-mylang-off");
    assert!(
        codeweaver_syntax::registry::language_of("mylang-off").is_none(),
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
    let language = codeweaver_syntax::registry::language_of("mylang-server")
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
    fs::write(extension.join("mylang-bad.wasm"), b"this is not a wasm module")
        .expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);
    assert!(
        codeweaver_syntax::registry::language_of("mylang-bad").is_some(),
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
    picture.save(extension.join("icon.png")).expect("the picture is written");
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
fn an_icon_that_is_not_a_picture_is_refused_and_it_is_said() {
    let app = an_editor_with_a_manifest(
        "extension-icon-outside",
            r#"{ "name": "one", "displayName": "One", "version": "1.0.0",
                "engines": { "codeweaver": ">=0.10.0" },
                "main": "./main.js",
                "icon": "../../outside.png" }"#,
    );
    let status = app.status.clone().expect("the editor says something");
    assert!(status.contains("文件夹"), "got {status}");
}

#[test]
fn a_view_with_nothing_in_it_says_so() {
    let mut app = an_editor_with_a_view("extension-view-empty", true);

    app.layout_state.sidebar.section = the_section_of_the_view();
    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 600.0));
    assert_eq!(rows.len(), 1);
    assert!(rows[0].title.contains("还没有内容"), "got {}", rows[0].title);
    // The view says **whose** view it is.
    assert!(rows[0].detail.contains("One"), "got {}", rows[0].detail);
}

#[test]
fn a_row_without_a_command_says_so_when_it_is_pressed() {
    let mut app = an_editor_with_a_view("extension-view-no-command", true);
    app.apply_the_change(
        "view/setItems",
        &serde_json::json!({
            "view": "one.panel",
            "items": [ { "title": "没有命令的一行" } ]
        }),
    )
    .expect("the rows are put in the view");
    app.layout_state.sidebar.section = the_section_of_the_view();

    app.press_the_side_bar(
        Point { x: 10.0, y: 10.0 },
        Rect::new(0.0, 0.0, 220.0, 600.0),
        &[],
    );
    let status = app.status.clone().expect("the editor says something");
    assert!(status.contains("没有命令"), "got {status}");
}

#[test]
fn the_command_of_a_row_is_run() {
    let mut app = an_editor_with_a_view("extension-view-command", true);
    app.apply_the_change(
        "view/setItems",
        &serde_json::json!({
            "view": "one.panel",
            "items": [ { "title": "有命令的一行", "command": "one.go" } ]
        }),
    )
    .expect("the rows are put in the view");
    app.layout_state.sidebar.section = the_section_of_the_view();

    app.press_the_side_bar(
        Point { x: 10.0, y: 10.0 },
        Rect::new(0.0, 0.0, 220.0, 600.0),
        &[],
    );
    // The command is the one of the extension: there is no host here, so
    // the editor says that it cannot run it — and it says **which**
    // command it was.
    let status = app.status.clone().expect("the editor says something");
    assert!(status.contains("one.go"), "got {status}");
}

#[test]
fn a_command_of_a_row_that_is_not_there_is_said() {
    let mut app = an_editor_with_a_view("extension-view-bad-command", true);
    app.apply_the_change(
        "view/setItems",
        &serde_json::json!({
            "view": "one.panel",
            "items": [ { "title": "一条", "command": "nothing.likes.this" } ]
        }),
    )
    .expect("the rows are put in the view");
    app.layout_state.sidebar.section = the_section_of_the_view();

    app.press_the_side_bar(
        Point { x: 10.0, y: 10.0 },
        Rect::new(0.0, 0.0, 220.0, 600.0),
        &[],
    );
    let status = app.status.clone().expect("the editor says something");
    assert!(status.contains("没有这条命令"), "got {status}");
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
    assert!(rows[0].title.contains("还没有内容"), "got {}", rows[0].title);
}

#[test]
fn the_extensions_section_says_that_an_extension_brings_a_view() {
    let mut app = an_editor_with_a_view("extension-view-listed", true);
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
    assert!(!app.extensions_state.extension_hosts.is_empty(), "the host is running");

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

// ---- DF-1007: the extension puts a button in the title bar of its view.

/// A project with one extension that brings a view of its own and a
/// button in the title bar of that view.
fn a_project_with_an_extension_that_has_a_button(name: &str) -> PathBuf {
    let directory = scratch_dir(name);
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
                        { "command": "one.go", "when": "view == one.panel" }
                    ] }
                 } }"#,
    )
    .expect("the manifest is written");
    directory
}

/// An editor with an extension that brings a button with it.
fn an_editor_with_a_button(name: &str) -> NativeApplication {
    let directory = a_project_with_an_extension_that_has_a_button(name);
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);
    app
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
fn tool_sections_put_their_primary_actions_in_the_title_bar() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.layout_state.sidebar.section = Section::Builtin(Activity::Files);
    // The buttons of the resource manager are the ones of a folder that
    // is open: without a folder there is nothing to refresh and nothing
    // to collapse. The test opens one, so that it is about the buttons
    // of the section and not about the state of the section.
    let root = scratch_dir("title-bar-of-the-explorer");
    app.explorer_state.tree = Some(codeweaver_workspace::tree::FileForest::single(root));
    let explorer = app.the_actions_of_the_title_bar();
    assert!(explorer.iter().any(|action| action.command == "explorer.refresh"));
    assert!(explorer.iter().any(|action| action.command == "explorer.collapseAll"));

    app.layout_state.sidebar.section = Section::Builtin(Activity::SourceControl);
    assert_eq!(app.the_actions_of_the_title_bar()[0].command, "git.refreshSidebar");

    app.layout_state.sidebar.section = Section::Builtin(Activity::Debug);
    let debug = app.the_actions_of_the_title_bar();
    assert!(debug.iter().any(|action| action.command == "debug.start"));
    assert!(debug.iter().any(|action| action.command == "debug.stop"));

    app.layout_state.sidebar.section = Section::Builtin(Activity::Extensions);
    let extensions = app.the_actions_of_the_title_bar();
    assert!(extensions.iter().any(|action| action.command == "extension.install"));
    assert!(extensions.iter().any(|action| action.command == "extension.reload"));
}

#[test]
fn a_double_click_does_not_immediately_close_an_explorer_directory() {
    let root = scratch_dir("explorer-directory-double-click");
    let source = root.join("src");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("main.rs"), "fn main() {}\n").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    assert!(app.open_project_folder(&root));

    app.toggle_explorer_directory(&source);
    app.toggle_explorer_directory(&source);

    let tree = app.explorer_state.tree.as_ref().unwrap();
    assert!(tree.nodes().iter().any(|node| node.path == source && node.expanded));
    assert!(tree.nodes().iter().any(|node| node.path == source.join("main.rs")));
}

#[test]
fn a_subdirectory_that_is_clicked_open_stays_open() {
    let root = scratch_dir("explorer-subdirectory-click");
    let tools = root.join("tools");
    let fixtures = tools.join("fixtures");
    fs::create_dir_all(&fixtures).unwrap();
    fs::write(fixtures.join("alpha.txt"), "a").unwrap();
    fs::write(tools.join("run.ps1"), "x").unwrap();
    fs::write(root.join("README.md"), "#").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    assert!(app.open_project_folder(&root));
    let panel = app.window_layout(Size::new(1280.0, 800.0)).sidebar_content();

    fn press_row(app: &mut NativeApplication, panel: Rect, path: &Path) {
        let rows = app.sidebar_rows(panel);
        let row = rows
            .iter()
            .find(|row| row.action == SideBarAction::ToggleDirectory(path.to_path_buf()))
            .unwrap_or_else(|| panic!("the row of {} is not there", path.display()));
        let point = Point {
            x: row.rect.origin.x + 30.0,
            y: row.rect.origin.y + row.rect.size.height / 2.0,
        };
        app.press_the_side_bar(point, panel, &[]);
    }

    press_row(&mut app, panel, &tools);
    let rows = app.sidebar_rows(panel);
    assert!(
        rows.iter().any(|row| row.action == SideBarAction::ToggleDirectory(fixtures.clone())),
        "the child directory is shown once its parent is open"
    );

    press_row(&mut app, panel, &fixtures);
    assert!(app.explorer_state.tree.as_ref().unwrap().nodes().iter().any(|node| node.path == fixtures && node.expanded));
    let rows = app.sidebar_rows(panel);
    assert!(
        rows.iter().any(|row| row.action == SideBarAction::OpenFile(fixtures.join("alpha.txt"))),
        "the files of the child directory are shown"
    );

    // The explorer re-reads the folders it shows about once a second; that
    // must not close the directory the person just opened.
    app.explorer_state.explorer_refresh_at = None;
    app.poll_explorer_tree();
    assert!(
        app.explorer_state.tree.as_ref().unwrap().nodes().iter().any(|node| node.path == fixtures && node.expanded),
        "the directory stays open after the explorer refreshes itself"
    );
}

#[test]
fn the_folders_that_were_open_are_open_again_in_the_next_window() {
    // The editor makes the path of a project absolute before it opens it,
    // and Windows writes that path with its own separator. The path of the
    // check is made absolute the same way, so the two can be compared.
    let root = std::path::absolute(scratch_dir("explorer-open-folders")).expect("the path is absolute");
    fs::create_dir_all(root.join("src")).expect("the folder is there");
    fs::write(root.join("src").join("main.rs"), "fn main() {}\n")
        .expect("the file is written");
    let session_path = scratch_dir("explorer-open-folders-session").join("session.json");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_session_path(session_path.clone());
    assert!(app.open_project_folder(&root));

    // The person opens the folder "src".
    app.toggle_explorer_directory(&root.join("src"));

    let session = app.session();
    assert_eq!(
        session.expanded,
        vec![root.join("src").to_string_lossy().to_string()],
        "the session says which folder was open"
    );
    assert!(
        session_path.is_file(),
        "the session is written into the file"
    );

    // The next window finds the folder open.
    let mut next = NativeApplication::new(None).expect("the application starts");
    assert!(next.open_project_folder(&root));
    next.explorer_state.expanded_paths = session
        .expanded
        .iter()
        .map(PathBuf::from)
        .collect();
    next.open_the_folders_that_were_open();

    assert!(
        next.explorer_state
            .tree
            .as_ref()
            .expect("the tree is there")
            .nodes()
            .iter()
            .any(|node| node.path == root.join("src") && node.expanded),
        "the folder is open in the next window too"
    );
}

#[test]
fn a_folder_that_was_closed_is_closed_in_the_next_window() {
    let root = std::path::absolute(scratch_dir("explorer-closed-folders")).expect("the path is absolute");
    fs::create_dir_all(root.join("src")).expect("the folder is there");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_session_path(scratch_dir("explorer-closed-folders-session").join("session.json"));
    assert!(app.open_project_folder(&root));

    app.toggle_explorer_directory(&root.join("src"));
    // A second press of the same folder right away is a double click and
    // is left alone, so the tree is closed directly: that is what a press
    // a moment later does.
    app.explorer_state
        .tree
        .as_mut()
        .expect("the tree is there")
        .toggle(&root.join("src"));
    app.the_tree_changed();

    assert!(
        app.session().expanded.is_empty(),
        "the folder was closed, so nothing is remembered"
    );
}

#[test]
fn the_filter_box_shows_only_the_files_that_match() {
    let root = scratch_dir("explorer-filter");
    fs::create_dir_all(root.join("src")).expect("the folder is there");
    fs::write(root.join("src").join("main.rs"), "fn main() {}\n").expect("the file is written");
    fs::write(root.join("README.md"), "#\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.open_project_folder(&root));

    app.toggle_the_filter_of_the_tree();
    for letter in ["m", "a", "i", "n"] {
        assert!(
            app.handle_the_filter_of_the_tree(&character(letter), None),
            "the box takes the key"
        );
    }

    let panel = app.window_layout(Size::new(1280.0, 800.0)).sidebar_content();
    let names: Vec<String> = app.sidebar_rows(panel).into_iter().map(|row| row.title).collect();
    assert_eq!(
        names,
        vec!["src".to_owned(), "main.rs".to_owned()],
        "the tree shows the file that matches and the folder it is in"
    );
}

#[test]
fn the_filter_box_is_closed_by_escape() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.toggle_the_filter_of_the_tree();
    assert!(app.explorer_state.explorer_filter.is_some(), "the box is open");

    assert!(app.handle_the_filter_of_the_tree(&named(NamedKey::Escape), None));
    assert!(
        app.explorer_state.explorer_filter.is_none(),
        "the escape key closes the box"
    );
}

#[test]
fn the_command_of_the_filter_opens_the_box() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.run_named_command("explorer.toggleFilter");
    assert!(
        app.explorer_state.explorer_filter.is_some(),
        "the command of the panel opens the box"
    );
    app.run_named_command("explorer.toggleFilter");
    assert!(
        app.explorer_state.explorer_filter.is_none(),
        "the command closes the box again"
    );
}

#[test]
fn a_letter_typed_in_the_tree_goes_into_the_filter() {
    let root = scratch_dir("explorer-filter-letter");
    fs::write(root.join("main.rs"), "fn main() {}\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.open_project_folder(&root));
    app.explorer_state.explorer_focus = true;

    assert!(app.handle_explorer_key(&character("m")));
    let box_ = app
        .explorer_state
        .explorer_filter
        .as_ref()
        .expect("the box is open");
    assert_eq!(box_.text(), "m", "the letter is in the box");
    assert!(
        !app.explorer_state.explorer_focus,
        "the keyboard is in the box now"
    );
}

#[test]
fn a_file_that_is_dragged_with_the_copy_key_held_is_copied() {
    let root = std::path::absolute(scratch_dir("explorer-drag-copy")).expect("the path is absolute");
    fs::create_dir_all(root.join("dest")).expect("the folder is there");
    fs::write(root.join("note.txt"), "note\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.open_project_folder(&root));

    let panel = app.window_layout(Size::new(1280.0, 800.0)).sidebar_content();
    let rows = app.sidebar_rows(panel);
    let source = rows
        .iter()
        .find(|row| row.action == SideBarAction::OpenFile(root.join("note.txt")))
        .expect("the row of the file is there");
    let target = rows
        .iter()
        .find(|row| row.action == SideBarAction::ToggleDirectory(root.join("dest")))
        .expect("the row of the folder is there");

    app.explorer_state.explorer_drag = Some((root.join("note.txt"), source.rect.origin));
    app.cursor = Some(Point {
        x: target.rect.origin.x + 10.0,
        y: target.rect.origin.y + 4.0,
    });
    app.modifiers = ModifiersState::CONTROL;
    app.finish_explorer_drag(panel);

    assert!(root.join("note.txt").is_file(), "the file is still where it was");
    assert!(
        root.join("dest").join("note.txt").is_file(),
        "the file is copied into the folder"
    );
}

#[test]
fn the_row_under_the_pointer_is_the_place_the_file_would_land_in() {
    let root = std::path::absolute(scratch_dir("explorer-drop-target")).expect("the path is absolute");
    fs::create_dir_all(root.join("dest")).expect("the folder is there");
    fs::write(root.join("note.txt"), "note\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.open_project_folder(&root));

    let panel = app.window_layout(Size::new(1280.0, 800.0)).sidebar_content();
    let rows = app.sidebar_rows(panel);
    let source = rows
        .iter()
        .find(|row| row.action == SideBarAction::OpenFile(root.join("note.txt")))
        .expect("the row of the file is there");
    let target = rows
        .iter()
        .find(|row| row.action == SideBarAction::ToggleDirectory(root.join("dest")))
        .expect("the row of the folder is there");

    // Nothing is being dragged: there is no place where a file would land.
    app.cursor = Some(Point {
        x: target.rect.origin.x + 10.0,
        y: target.rect.origin.y + 4.0,
    });
    app.remember_the_drop_target(panel);
    assert!(app.explorer_state.explorer_drop_target.is_none());

    app.explorer_state.explorer_drag = Some((root.join("note.txt"), source.rect.origin));
    app.remember_the_drop_target(panel);
    assert_eq!(
        app.explorer_state.explorer_drop_target,
        Some(root.join("dest")),
        "the row under the pointer is the place the file would land in"
    );
}

/// Presses the row of the tree that stands for `path`, whether the row
/// opens or closes a directory or opens a file.
fn press_tree_row(app: &mut NativeApplication, panel: Rect, path: &Path) {
    let rows = app.sidebar_rows(panel);
    let row = rows
        .iter()
        .find(|row| match &row.action {
            SideBarAction::OpenFile(open) | SideBarAction::ToggleDirectory(open) => open == path,
            _ => false,
        })
        .unwrap_or_else(|| panic!("the row of {} is not there", path.display()));
    let point = Point {
        x: row.rect.origin.x + 30.0,
        y: row.rect.origin.y + row.rect.size.height / 2.0,
    };
    app.press_the_side_bar(point, panel, &[]);
}

#[test]
fn opening_a_file_inside_the_tree_keeps_the_folders_above_it() {
    let root = scratch_dir("explorer-open-inside-tree");
    let vendor = root.join("vendor");
    let fuzzy = vendor.join("vscode-fuzzy");
    fs::create_dir_all(&fuzzy).unwrap();
    let file = fuzzy.join("charCode.ts");
    fs::write(&file, "export const enum CharCode {}\n").unwrap();
    fs::write(root.join("README.md"), "#").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    assert!(app.open_file(&root.join("README.md")));
    assert_eq!(app.explorer_state.tree.as_ref().unwrap().roots()[0], root);
    let panel = app.window_layout(Size::new(1280.0, 800.0)).sidebar_content();

    // The person clicks down the tree to the file: the folders they
    // opened to get there stay in the tree.
    press_tree_row(&mut app, panel, &vendor);
    press_tree_row(&mut app, panel, &fuzzy);
    press_tree_row(&mut app, panel, &file);
    assert_eq!(app.pane_mut().document.as_ref().unwrap().path(), file);

    assert_eq!(
        app.explorer_state.tree.as_ref().unwrap().roots()[0],
        root,
        "opening the file does not move the tree to the folder of the file"
    );
    let rows = app.sidebar_rows(panel);
    assert!(
        rows.iter().any(|row| row.action == SideBarAction::ToggleDirectory(vendor.clone())),
        "the folder that was opened to reach the file is still a row"
    );
    assert!(
        rows.iter().any(|row| row.action == SideBarAction::ToggleDirectory(fuzzy.clone())),
        "the folder of the file is still a row"
    );
}

#[test]
fn explorer_copy_move_and_refresh_preserve_open_dirty_files() {
    let root = scratch_dir("explorer-copy-move-sync");
    let source = root.join("from.txt");
    let dest = root.join("destination");
    fs::create_dir_all(&dest).unwrap();
    fs::write(&source, "original").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    assert!(app.open_project_folder(&root));
    assert!(app.open_file(&source));
    assert!(app.transfer_explorer_entry(&source, &dest, false));
    assert!(!app.transfer_explorer_entry(&source, &dest, false));
    assert_eq!(fs::read_to_string(dest.join("from.txt")).unwrap(), "original");
    let moving = root.join("movable.txt");
    fs::write(&moving, "disk").unwrap();
    assert!(app.open_file(&moving));
    app.editor_mut().insert("dirty").unwrap();
    assert!(!app.transfer_explorer_entry(&moving, &dest, true));
    assert!(moving.exists());
    let external = root.join("external.txt");
    fs::write(&external, "new from outside").unwrap();
    app.explorer_state.explorer_refresh_at = None;
    assert!(app.poll_explorer_tree());
    assert!(app.explorer_state.tree.as_ref().unwrap().contains(&external));
    assert!(app.transfer_explorer_entry(&external, &dest, true));
    assert!(!external.exists());
    assert!(dest.join("external.txt").exists());
}

#[test]
fn panel_dimensions_centering_and_file_pins_are_restored() {
    let root = scratch_dir("workbench-layout-roundtrip");
    let file = root.join("notes.txt");
    fs::write(&file, "notes").unwrap();
    let session = root.join("session.json");
    let mut app = NativeApplication::new(Some(file.clone())).unwrap();
    app.set_session_path(session.clone());
    app.layout_state.sidebar_width = 280.0;
    app.layout_state.agent_width = Some(350.0);
    app.layout_state.centered_layout = true;
    let id = app.pane_mut().tab;
    app.run_tab_menu_action(&TabMenu::new(id, 0, Point { x: 0.0, y: 0.0 }), TabMenuAction::TogglePinned);
    let mut restored = NativeApplication::new(Some(file)).unwrap();
    restored.set_session_path(session);
    assert_eq!(restored.layout_state.sidebar_width, 280.0);
    assert_eq!(restored.layout_state.agent_width, Some(350.0));
    assert!(restored.layout_state.centered_layout);
    let restored_id = restored.pane_mut().tab;
    assert!(restored.tabs_state.pinned_tabs.contains(&restored_id));
    // F11 is the step into of the debugger now: the keys of the debugger are
    // in the command table, and not written down in the window.
    restored.modifiers = ModifiersState::default();
    assert_eq!(
        restored.command_of_the_key(&named(NamedKey::F11)),
        Some("debug.stepInto".to_owned())
    );
    restored.modifiers = ModifiersState::ALT;
    assert!(restored.run_the_command_of_the_key(&named(NamedKey::F11)));
    assert!(restored.layout_state.fullscreen);
}

#[test]
fn explorer_file_operations_create_rename_and_delete_inside_the_project() {
    let root = scratch_dir("explorer-file-operations");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.explorer_state.tree = Some(FileForest::single(root.clone()));

    let file = app
        .finish_explorer_edit(ExplorerEdit::NewFile(root.clone()), "note.txt")
        .expect("the file is created")
        .expect("the created path is returned");
    assert!(file.is_file());

    let renamed = app
        .finish_explorer_edit(ExplorerEdit::Rename(file), "renamed.txt")
        .expect("the file is renamed")
        .expect("the renamed path is returned");
    assert!(renamed.is_file());

    app.finish_explorer_edit(ExplorerEdit::Delete(renamed.clone()), "")
        .expect("the file is deleted");
    assert!(!renamed.exists());
}

#[test]
fn explorer_creates_a_folder_and_refuses_to_overwrite_it() {
    let root = scratch_dir("explorer-folder-operations");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.explorer_state.tree = Some(FileForest::single(root.clone()));

    let folder = app
        .finish_explorer_edit(ExplorerEdit::NewFolder(root.clone()), "src")
        .expect("the folder is created")
        .expect("the created path is returned");
    assert!(folder.is_dir());
    assert!(
        app.finish_explorer_edit(ExplorerEdit::NewFolder(root), "src").is_err(),
        "an existing folder is not overwritten"
    );
}

#[test]
fn pressing_the_button_of_a_view_runs_its_command() {
    let mut app = an_editor_with_a_button("extension-button-press");
    app.layout_state.sidebar.section = the_section_of_the_view();
    let layout = app.window_layout(Size::new(1280.0, 800.0));

    // The buttons of the title bar are worked out the way the window does
    // it, and the one that is there is pressed.
    let actions = app.the_actions_of_the_title_bar();
    let mut measurer = codeweaver_ui::MonospaceMeasurer::new(8.0);
    let buttons = sidebar::title_buttons(layout.sidebar, &app.sidebar_title(), &actions, &mut measurer);
    assert_eq!(buttons.len(), 1);
    let button = &buttons[0];
    app.press_the_side_bar(
        Point {
            x: button.rect.origin.x + 2.0,
            y: button.rect.origin.y + 2.0,
        },
        layout.sidebar_content(),
        &buttons,
    );

    // The command is the one of the extension: there is no host here, so
    // the editor says that it cannot run it — and it says **which**
    // command it was.
    let status = app.status.clone().expect("the editor says something");
    assert!(status.contains("扩展宿主没有起来"), "got {status}");
    assert!(status.contains("one.go"), "got {status}");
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

    assert!(app.extensions_state.extension_menu_buttons.is_empty(), "the button is not there");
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

/// The material that the question of the editor carries.
///
/// The five questions of the roadmap all ask the agent one thing, and the
/// thing they ask about travels with the question as a piece of the
/// context of its own kind.
fn the_material(app: &NativeApplication) -> Vec<codeweaver_context::Piece> {
    app.agent_state.pending_material.clone()
}

#[test]
fn the_selection_is_explained_with_the_code_that_was_asked_about() {
    let path = scratch("ask-selection.rs");
    fs::write(&path, "fn main() {\n    println!(\"hi\");\n}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    // The line of the print is selected.
    app.editor_mut()
        .select_range(TextOffset(12), TextOffset(31));

    app.ask_about_the_selection();

    assert!(app.agent_state.agent_panel_open, "the panel of the agent opens itself");
    let material = the_material(&app);
    assert_eq!(material.len(), 1, "the question carries one piece");
    assert_eq!(material[0].kind, codeweaver_context::PieceKind::Material);
    assert_eq!(material[0].text.trim(), "println!(\"hi\");");
}

#[test]
fn the_line_under_the_caret_is_explained_when_nothing_is_selected() {
    let path = scratch("ask-caret-line.rs");
    fs::write(&path, "fn main() {\n    println!(\"hi\");\n}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    // The caret is on the second line, and nothing is selected.
    app.editor_mut()
        .select_range(TextOffset(14), TextOffset(14));

    app.ask_about_the_selection();

    let material = the_material(&app);
    assert_eq!(material.len(), 1, "the question carries one piece");
    assert!(
        material[0].text.contains("println!"),
        "the line under the caret is the material: {}",
        material[0].text
    );
}

#[test]
fn the_changes_of_the_working_tree_are_reviewed() {
    let Some((_, file)) = git_project("ask-changes") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.ask_about_the_changes();

    let material = the_material(&app);
    assert_eq!(material.len(), 1, "the question carries one piece");
    assert_eq!(material[0].kind, codeweaver_context::PieceKind::Material);
    assert!(
        material[0].text.contains("the second line"),
        "the difference is the material: {}",
        material[0].text
    );
}

#[test]
fn the_commit_message_is_written_about_the_staged_changes() {
    let Some((directory, file)) = git_project("ask-commit") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");
    git::run(&directory, &["add", "notes.txt"]).expect("the change is staged");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.ask_for_the_commit_message();

    let material = the_material(&app);
    assert_eq!(material.len(), 1, "the question carries one piece");
    assert!(
        material[0].text.contains("the second line"),
        "the staged change is the material: {}",
        material[0].text
    );
}

#[test]
fn the_commit_message_falls_back_to_the_changes_that_are_not_staged() {
    let Some((_, file)) = git_project("ask-commit-unstaged") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.ask_for_the_commit_message();

    let material = the_material(&app);
    assert_eq!(material.len(), 1, "the question carries one piece");
    assert!(
        material[0].text.contains("the second line"),
        "the change of the working tree is the material: {}",
        material[0].text
    );
}

#[test]
fn a_debug_stop_without_a_session_says_so() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.ask_about_the_debug_stop();

    let status = app.status.clone().expect("the editor says something");
    assert!(status.contains("没有调试会话"), "got {status}");
    assert!(
        the_material(&app).is_empty(),
        "there is nothing to ask about"
    );
}

#[test]
fn the_terminal_question_carries_the_command_that_was_run() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.write_terminal_input("cargo build");
    app.write_terminal_input("\r");

    app.ask_about_the_terminal();

    let material = the_material(&app);
    assert_eq!(material.len(), 1, "the question carries one piece");
    assert!(
        material[0].text.contains("cargo build"),
        "the command that was run is the material: {}",
        material[0].text
    );
}

#[test]
fn the_five_questions_have_their_own_commands() {
    let registry = crate::commands::default_registry();
    for (id, key) in [
        ("editor.explainSelection", "Ctrl+Alt+D"),
        ("git.reviewChanges", "Ctrl+Alt+W"),
        ("git.generateCommitMessage", "Ctrl+Alt+Shift+M"),
        ("debug.explainStop", "Ctrl+Alt+I"),
        ("terminal.suggestFix", "Ctrl+Alt+Shift+T"),
    ] {
        let command = registry
            .get(id)
            .unwrap_or_else(|| panic!("the command {id} is there"));
        assert_eq!(command.key_text().as_deref(), Some(key), "the key of {id}");
    }
}

#[test]
fn the_menu_of_the_ai_offers_the_five_questions() {
    let menu = crate::menu_bar::MENUS
        .iter()
        .find(|menu| menu.title == "AI")
        .expect("there is a menu of the AI");
    let commands: Vec<&str> = menu
        .entries
        .iter()
        .filter_map(|entry| entry.command)
        .collect();
    for id in [
        "editor.explainSelection",
        "git.reviewChanges",
        "git.generateCommitMessage",
        "debug.explainStop",
        "terminal.suggestFix",
    ] {
        assert!(commands.contains(&id), "the menu offers {id}: {commands:?}");
    }
}

/// A routing table with one agent endpoint that is not on this machine.
fn an_agent_that_is_not_local() -> codeweaver_inference::Router {
    codeweaver_inference::Router::of(vec![codeweaver_inference::Route::remote(
        codeweaver_inference::Task::Question,
        "the-agent",
        "the-agent",
    )])
}

#[test]
fn a_context_that_is_not_marked_may_leave() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.agent_state.context_is_local_only = false;

    assert!(
        app.the_context_may_leave_with(&an_agent_that_is_not_local()),
        "a context that is not marked goes where the agent is"
    );
}

#[test]
fn a_context_marked_local_only_does_not_go_to_an_endpoint_that_is_not_local() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.agent_state.context_is_local_only = true;

    assert!(
        !app.the_context_may_leave_with(&an_agent_that_is_not_local()),
        "the context stays here"
    );
    let status = app.status.clone().expect("the editor says something");
    assert!(status.contains("仅本机"), "got {status}");
    assert!(status.contains("没有发出去"), "got {status}");
}

#[test]
fn a_context_marked_local_only_goes_to_an_endpoint_that_is_local() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.agent_state.context_is_local_only = true;
    let router = codeweaver_inference::Router::of(vec![codeweaver_inference::Route::local(
        codeweaver_inference::Task::Question,
        "the-agent",
        "the-agent",
    )]);

    assert!(
        app.the_context_may_leave_with(&router),
        "the endpoint is on this machine, so the context may go"
    );
}

#[test]
fn the_material_of_a_file_the_project_keeps_out_may_not_leave() {
    let directory = scratch_dir("material-kept-out");
    std::fs::create_dir_all(directory.join(".git")).unwrap();
    std::fs::write(directory.join(".gitignore"), "notes.md\n").unwrap();
    let file = directory.join("notes.md");
    std::fs::write(&file, "the first line\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    assert!(
        app.the_front_file_is_kept_out(),
        "the project keeps this file out"
    );

    app.ask_about_the_selection();

    let material = the_material(&app);
    assert_eq!(material.len(), 1, "the question carries one piece");
    assert!(
        material[0].local_only,
        "the material of a file that stays here may not leave"
    );
}

#[test]
fn the_code_of_a_file_the_project_keeps_out_is_not_sent_to_a_remote_completion() {
    let directory = scratch_dir("completion-kept-out");
    std::fs::create_dir_all(directory.join(".git")).unwrap();
    std::fs::write(directory.join(".gitignore"), "notes.md\n").unwrap();
    let file = directory.join("notes.md");
    std::fs::write(&file, "the first line\n").unwrap();

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let remote = codeweaver_inference::Router::of(vec![codeweaver_inference::Route::remote(
        codeweaver_inference::Task::Completion,
        "https://api.example.com",
        "gpt",
    )]);
    assert!(
        !app.the_completion_may_leave_with(&remote),
        "the code around the caret stays here"
    );

    let local = codeweaver_inference::Router::of(vec![codeweaver_inference::Route::local(
        codeweaver_inference::Task::Completion,
        "http://127.0.0.1:1234",
        "qwen",
    )]);
    assert!(
        app.the_completion_may_leave_with(&local),
        "the model is on this machine, so the code may go"
    );
}

/// The file the cache of a project is written to.
fn the_cache_of(
    settings: &std::path::Path,
    roots: &[std::path::PathBuf],
) -> std::path::PathBuf {
    codeweaver_workspace::cache::the_folder_of(settings, roots)
        .expect("the project has a cache")
        .join(codeweaver_workspace::semantic::THE_FILE)
}

/// Waits for the cache of a project to be written down.
fn wait_for_the_cache(path: &std::path::Path) {
    let mut waited = 0;
    while !path.exists() && waited < 10_000 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        waited += 20;
    }
    assert!(
        path.exists(),
        "the cache is written down: {}",
        path.display()
    );
}

/// The file the index of the meaning is written to.
#[test]
fn the_cache_of_a_project_is_in_a_folder_of_its_own() {
    let directory = scratch_dir("semantic-index-path");
    let project = scratch_project("semantic-index-path-project");
    let file = project.join("main.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.settings_state.settings_path = Some(directory.join("settings.json"));

    let path = app
        .the_path_of_the_semantic_index()
        .expect("the path is there");

    assert_eq!(path.file_name().unwrap(), "semantic.index");
    assert_eq!(
        path.parent().unwrap().parent().unwrap(),
        directory.join("workspaces").as_path(),
        "every project has a cache of its own, next to the settings of the person"
    );
}

#[test]
fn the_project_of_the_file_is_the_project_the_editor_searches() {
    let project = scratch_project("semantic-index-same-project");
    let file = project.join("main.rs");
    fs::write(&file, "fn main() {}\n").unwrap();

    let app = NativeApplication::new(Some(file.clone())).expect("the application starts");

    assert_eq!(
        the_roots_of_the_project(Some(file.as_path())),
        app.the_roots_to_search(),
        "the cache is looked for under the name the editor gives the project later"
    );
}

#[test]
fn the_project_of_a_workspace_file_is_the_folders_it_names() {
    let directory = scratch_dir("semantic-index-workspace");
    let one = directory.join("one");
    let two = directory.join("two");
    fs::create_dir_all(&one).unwrap();
    fs::create_dir_all(&two).unwrap();
    let workspace = directory.join("project.code-workspace");
    fs::write(
        &workspace,
        "{ \"folders\": [ { \"path\": \"one\" }, { \"path\": \"two\" } ] }",
    )
    .unwrap();

    let roots = the_roots_of_the_project(Some(workspace.as_path()));

    assert_eq!(
        roots,
        vec![one, two],
        "a workspace file names its own folders: the folder it stands in is not the project"
    );
}

#[test]
fn two_projects_have_two_caches() {
    let directory = scratch_dir("semantic-index-two-projects");
    let one = scratch_project("semantic-index-project-one");
    let two = scratch_project("semantic-index-project-two");
    let settings = directory.join("settings.json");

    let first = the_cache_of(&settings, std::slice::from_ref(&one));
    let second = the_cache_of(&settings, std::slice::from_ref(&two));

    assert_ne!(
        first, second,
        "the cache of one project is not the cache of another"
    );
}

#[test]
fn there_is_no_index_of_the_meaning_on_the_first_run() {
    let directory = scratch_dir("semantic-index-first-run");
    let project = scratch_project("semantic-index-first-run-project");
    let settings = directory.join("settings.json");

    let index = the_semantic_index_of(Some(&settings), std::slice::from_ref(&project))
        .expect("the file is not there yet");

    assert!(index.is_none(), "there is nothing to read");
}

#[test]
fn there_is_no_index_of_the_meaning_without_a_project() {
    let directory = scratch_dir("semantic-index-no-project");
    let settings = directory.join("settings.json");

    let index = the_semantic_index_of(Some(&settings), &[]).expect("there is no project");

    assert!(index.is_none(), "there is nothing to read");
}

#[test]
fn the_index_of_the_meaning_is_read_back_from_the_disk() {
    let directory = scratch_dir("semantic-index-read-back");
    let project = scratch_project("semantic-index-read-back-project");
    fs::write(project.join("main.rs"), "fn main() {}\n").unwrap();
    let settings = directory.join("settings.json");
    let backend = codeweaver_inference::the_backend();
    let index = codeweaver_workspace::semantic::SemanticIndex::build(
        std::slice::from_ref(&project),
        backend.as_ref(),
    );
    index
        .save_to(&the_cache_of(&settings, std::slice::from_ref(&project)))
        .expect("the index is written down");

    let read_back = the_semantic_index_of(Some(&settings), std::slice::from_ref(&project))
        .expect("the index is read");

    let index = read_back.expect("there is an index");
    assert_eq!(
        index.roots(),
        [project].as_slice(),
        "the index is of that project"
    );
    assert!(index.files() >= 1, "the file of the project is in it");
}

#[test]
fn an_index_of_the_meaning_that_is_damaged_is_said_out_loud() {
    let directory = scratch_dir("semantic-index-damaged");
    let project = scratch_project("semantic-index-damaged-project");
    let settings = directory.join("settings.json");
    let path = the_cache_of(&settings, std::slice::from_ref(&project));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "not an index").unwrap();

    let problem = the_semantic_index_of(Some(&settings), std::slice::from_ref(&project))
        .expect_err("the file cannot be read");

    assert!(problem.contains("读不出来"), "got {problem}");
}

#[test]
fn the_index_of_the_meaning_is_written_down_and_read_back() {
    let directory = scratch_dir("semantic-index-round-trip");
    let project = scratch_project("semantic-index-round-trip-project");
    let file = project.join("main.rs");
    fs::write(&file, "fn main() { println!(\"hello\"); }\n").unwrap();
    let settings = directory.join("settings.json");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.settings_state.settings_path = Some(settings.clone());
    let path = app
        .the_path_of_the_semantic_index()
        .expect("the path is there");
    app.start_the_semantic_index();

    // The index is made on a thread of its own: the file is there when
    // that thread is done.
    wait_for_the_cache(&path);

    let read_back = the_semantic_index_of(Some(&settings), std::slice::from_ref(&project))
        .expect("the index is read");
    let index = read_back.expect("there is an index");
    assert_eq!(
        index.roots(),
        [project].as_slice(),
        "the index is of that project"
    );
    assert!(index.files() >= 1, "the file of the project is in it");
}

#[test]
fn the_cache_of_a_project_is_kept_when_another_project_is_opened() {
    let directory = scratch_dir("semantic-index-two-round-trips");
    let one = scratch_project("semantic-index-kept-project");
    let two = scratch_project("semantic-index-other-project");
    let file_of_one = one.join("one.rs");
    fs::write(&file_of_one, "fn one() {}\n").unwrap();
    let file_of_two = two.join("two.rs");
    fs::write(&file_of_two, "fn two() {}\n").unwrap();
    let settings = directory.join("settings.json");

    // The first project is indexed.
    let mut app = NativeApplication::new(Some(file_of_one)).expect("the application starts");
    app.settings_state.settings_path = Some(settings.clone());
    app.start_the_semantic_index();
    let cache_of_one = the_cache_of(&settings, std::slice::from_ref(&one));
    wait_for_the_cache(&cache_of_one);

    // Another project is indexed: it has a cache of its own.
    let mut other = NativeApplication::new(Some(file_of_two)).expect("the application starts");
    other.settings_state.settings_path = Some(settings.clone());
    other.start_the_semantic_index();
    let cache_of_two = the_cache_of(&settings, std::slice::from_ref(&two));
    wait_for_the_cache(&cache_of_two);

    assert_ne!(cache_of_one, cache_of_two);
    assert!(
        cache_of_one.exists(),
        "the cache of the first project is left alone"
    );

    // The first project is opened again: its cache is read back.
    let read_back = the_semantic_index_of(Some(&settings), std::slice::from_ref(&one))
        .expect("the cache is read");
    let index = read_back.expect("there is a cache");
    assert_eq!(
        index.roots(),
        [one].as_slice(),
        "the cache that was read is of that project"
    );
}

#[test]
fn the_reason_the_index_of_the_meaning_was_not_written_is_said_out_loud() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.search_state.semantic_index
        .say_the_problem(Some("语义索引没有写下来：没有地方了".to_owned()));

    app.pump_search();

    assert_eq!(
        app.status.as_deref(),
        Some("语义索引没有写下来：没有地方了"),
        "the person is told why the next run has to make the index again"
    );
}

/// The file the index of the symbols of a project is written to.
fn the_cache_of_the_symbols(
    settings: &std::path::Path,
    roots: &[std::path::PathBuf],
) -> std::path::PathBuf {
    codeweaver_workspace::cache::the_folder_of(settings, roots)
        .expect("the project has a cache")
        .join(codeweaver_workspace::index::THE_FILE)
}

#[test]
fn the_index_of_the_symbols_is_in_the_cache_of_the_project() {
    let directory = scratch_dir("symbol-index-path");
    let project = scratch_project("symbol-index-path-project");
    let file = project.join("main.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.settings_state.settings_path = Some(directory.join("settings.json"));

    let path = app
        .the_path_of_the_symbol_index()
        .expect("the path is there");

    assert_eq!(path.file_name().unwrap(), "symbol-index.txt");
    assert_eq!(
        path.parent().unwrap().parent().unwrap(),
        directory.join("workspaces").as_path(),
        "every project has a cache of its own"
    );
}

#[test]
fn the_two_indexes_of_a_project_are_in_one_folder() {
    let directory = scratch_dir("symbol-index-and-semantic");
    let project = scratch_project("symbol-index-and-semantic-project");
    let file = project.join("main.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.settings_state.settings_path = Some(directory.join("settings.json"));

    let symbols = app
        .the_path_of_the_symbol_index()
        .expect("the path is there");
    let meaning = app
        .the_path_of_the_semantic_index()
        .expect("the path is there");

    assert_eq!(
        symbols.parent(),
        meaning.parent(),
        "the caches of one project are in one folder"
    );
}

#[test]
fn there_is_no_index_of_the_symbols_on_the_first_run() {
    let directory = scratch_dir("symbol-index-first-run");
    let project = scratch_project("symbol-index-first-run-project");
    let settings = directory.join("settings.json");

    let index = the_symbol_index_of(Some(&settings), std::slice::from_ref(&project))
        .expect("the file is not there yet");

    assert!(index.is_none(), "there is nothing to read");
}

#[test]
fn an_index_of_the_symbols_that_is_damaged_is_said_out_loud() {
    let directory = scratch_dir("symbol-index-damaged");
    let project = scratch_project("symbol-index-damaged-project");
    let settings = directory.join("settings.json");
    let path = the_cache_of_the_symbols(&settings, std::slice::from_ref(&project));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "not an index").unwrap();

    let problem = the_symbol_index_of(Some(&settings), std::slice::from_ref(&project))
        .expect_err("the file cannot be read");

    assert!(problem.contains("读不出来"), "got {problem}");
}

#[test]
fn the_index_of_the_symbols_is_written_down_and_read_back() {
    let directory = scratch_dir("symbol-index-round-trip");
    let project = scratch_project("symbol-index-round-trip-project");
    let file = project.join("main.rs");
    fs::write(
        &file,
        "fn answer() -> u32 { 42 }\nfn main() { let x = answer(); }\n",
    )
    .unwrap();
    let settings = directory.join("settings.json");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.settings_state.settings_path = Some(settings.clone());
    app.open_symbol_panel();
    // The panel works on a thread of its own: the index comes when it
    // comes.
    let mut waited = 0;
    while !app.pump_symbol_panel() && waited < 10_000 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        waited += 20;
    }

    let path = the_cache_of_the_symbols(&settings, std::slice::from_ref(&project));
    assert!(
        path.exists(),
        "the index is written down: {}",
        path.display()
    );

    let read_back = the_symbol_index_of(Some(&settings), std::slice::from_ref(&project))
        .expect("the index is read");
    let index = read_back.expect("there is an index");
    assert!(index.files >= 1, "the file of the project is in it");
    assert!(
        index.entries.iter().any(|entry| entry.name == "answer"),
        "the symbol of the project is in it"
    );
}

#[test]
fn a_mistake_is_said_in_the_corner_of_the_window() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.refuse("保存不了这个文件");
    assert_eq!(
        app.toasts.the_visible().len(),
        1,
        "the mistake is on the screen"
    );
    assert_eq!(app.toasts.the_visible()[0].text, "保存不了这个文件");
    // The bell says that there is something that has not been read.
    let bar = app.status_bar_text();
    let bell = bar.bell.expect("the bar has a bell");
    assert_eq!(bell.unread, 1);
}

#[test]
fn the_bell_of_the_messages_opens_the_list_of_them() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.refuse("一件事");
    let size = Size::new(1280.0, 800.0);
    let layout = app.window_layout(size);
    let bar = app.status_bar_text();
    let bell = bar.the_bell(layout.status_bar).expect("the bar has a bell");
    let middle = Point {
        x: bell.origin.x + bell.size.width / 2.0,
        y: bell.origin.y + bell.size.height / 2.0,
    };
    assert!(app.press_a_message(middle, size), "the click was on the bell");
    assert!(app.toasts.center_open, "the list of the messages is open");
    assert_eq!(app.toasts.the_unread(), 0, "the person has seen them");

    // A click outside of the list closes it.
    assert!(app.press_a_message(Point { x: 10.0, y: 10.0 }, size));
    assert!(!app.toasts.center_open, "the list is closed");
}

#[test]
fn the_button_of_a_message_runs_the_command_it_names() {
    let directory = scratch_dir("toast-button");
    let file = directory.join("main.rs");
    fs::write(&file, "one\n").expect("the file is written");
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The size is remembered in the file of the check, not in the file of
    // the person who runs the checks.
    app.settings_state.settings_path = Some(directory.join("settings.json"));

    app.toasts.say_with_buttons(
        "点我",
        toast::Severity::Info,
        vec![toast::ToastButton::new("放大", "view.zoomIn")],
    );
    let size = Size::new(1280.0, 800.0);
    let area = app.the_area_of_the_messages(size);
    let mut measurer = MonospaceMeasurer::new(8.0);
    let boxes = toast::the_boxes(area, &app.toasts, &mut measurer);
    let (rect, title) = &boxes[0].buttons[0];
    assert_eq!(title, "放大");
    let middle = Point {
        x: rect.origin.x + rect.size.width / 2.0,
        y: rect.origin.y + rect.size.height / 2.0,
    };
    assert!(app.press_a_message(middle, size), "the button was pressed");
    assert_eq!(
        app.settings_state.zoom.percent, 110.0,
        "the command of the button ran"
    );
    assert!(
        app.toasts.the_visible().is_empty(),
        "the message went away with its button"
    );
}

#[test]
fn the_messages_go_away_when_their_time_is_up() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.announce("一会儿就没了", toast::Severity::Info);
    assert_eq!(app.toasts.the_visible().len(), 1);
    assert!(!app.pump_the_messages(), "the time is not up yet");
    // The time of the message is up: it goes, and the list keeps it.
    app.toasts.say_until(
        "时间到了",
        toast::Severity::Info,
        Some(std::time::Instant::now() - std::time::Duration::from_secs(1)),
        Vec::new(),
    );
    assert!(app.pump_the_messages(), "the message went");
    assert_eq!(app.toasts.the_visible().len(), 1);
    assert_eq!(
        app.toasts.the_history().len(),
        2,
        "the list of the messages keeps them"
    );
}

#[test]
fn the_quiet_mode_keeps_the_messages_off_the_screen() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.run_named_command("notifications.toggleDoNotDisturbMode");
    assert!(app.toasts.do_not_disturb, "the quiet mode is on");
    app.refuse("一件事");
    assert!(
        app.toasts.the_visible().is_empty(),
        "the message does not float in the corner"
    );
    assert_eq!(app.toasts.the_history().len(), 1, "but it is written down");
}

#[test]
fn the_list_of_the_messages_is_opened_by_a_command() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.run_named_command("notifications.showList"));
    assert!(app.toasts.center_open);
    assert!(app.run_named_command("notifications.hideList"));
    assert!(!app.toasts.center_open);
}

#[test]
fn the_modal_names_the_box_that_is_open() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert_eq!(app.the_modal(), Modal::None, "no box is open at the start");
    // The page of the settings is a page, not a box: it does not take the
    // keys away from the text.
    app.open_settings();
    assert_eq!(app.the_modal(), Modal::None, "the page is not a box");
    // The palette is a box: it takes every key.
    app.open_palette();
    assert_eq!(app.the_modal(), Modal::Palette, "the palette has the keyboard");
    assert!(app.a_modal_is_open(), "a box is open");
    assert_eq!(
        app.the_keyboard(),
        Keyboard::Modal(Modal::Palette),
        "the keyboard is in the box"
    );
}

#[test]
fn a_box_takes_the_keyboard_from_the_panels() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    // The panel of the changes and the panel of the search are open.
    app.git_state.git = Some(GitPanel::new(PathBuf::from("."), Vec::new()));
    app.search_state.search = Some(SearchPanel::new(Vec::new(), ""));
    assert!(app.a_modal_is_open(), "the panel of the search is a box");
    // A box opens: the panels give up their place, because a box nobody
    // can see is a box nobody can use.
    app.open_the_install_extension_box();
    assert!(
        app.git_state.git.is_none(),
        "the panel of the changes gave up its place"
    );
    assert!(
        app.search_state.search.is_none(),
        "the panel of the search gave up its place"
    );
    assert_eq!(
        app.the_modal(),
        Modal::ExtensionBox,
        "the box of the extension has the keyboard"
    );
}

#[test]
fn the_editor_loses_the_keyboard_when_a_box_is_open() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_palette();
    assert!(
        !app.the_editor_has_the_keyboard(),
        "the box took the keyboard from the text"
    );
    assert_eq!(
        app.the_keyboard(),
        Keyboard::Modal(Modal::Palette),
        "the keyboard is in the box"
    );
}

#[test]
fn the_tree_of_the_files_takes_the_focus_but_not_the_text() {
    let mut app = app_with_file("the-tree-takes-the-focus");
    app.explorer_state.explorer_focus = true;
    assert_eq!(
        app.the_keyboard(),
        Keyboard::Explorer,
        "the tree of the files has the keyboard"
    );
    // The automatic save that waits for the focus to leave does not count
    // the tree: the person is still in the document, only walking the rows
    // of the tree.
    assert!(
        app.the_editor_has_the_keyboard(),
        "the text is still the text of the document"
    );
    // The keys of the commands do count it: the editor does not have the
    // focus while the tree has it.
    let keys = app.command_context_keys(&app.command_context());
    assert_eq!(
        keys.get("editorFocus"),
        Some(&ContextValue::Bool(false)),
        "the editor does not have the focus"
    );
}

#[test]
fn the_context_keys_follow_the_box_that_is_open() {
    let mut app = app_with_file("the-context-keys-follow-the-box");
    let keys = app.command_context_keys(&app.command_context());
    assert!(
        keys.get("editorFocus")
            .is_some_and(ContextValue::is_truthy),
        "the editor has the focus"
    );
    assert!(
        keys.get("editorTextFocus")
            .is_some_and(ContextValue::is_truthy),
        "the text has the focus"
    );
    // A box opens: it takes the keys away from the text, and it is an
    // input of its own.
    app.open_palette();
    let keys = app.command_context_keys(&app.command_context());
    assert!(
        !keys.get("editorFocus")
            .is_some_and(ContextValue::is_truthy),
        "the editor does not have the focus"
    );
    assert!(
        !keys.get("editorTextFocus")
            .is_some_and(ContextValue::is_truthy),
        "the text does not have the focus"
    );
    assert!(
        keys.get("textInputFocus")
            .is_some_and(ContextValue::is_truthy),
        "the box takes the text input"
    );
    assert!(
        keys.get("inputFocus")
            .is_some_and(ContextValue::is_truthy),
        "the box takes the input"
    );
}

#[test]
fn the_limits_of_the_modules_of_the_extensions_come_from_the_settings() {
    let mut app = app_with_file("wasm-limits");
    let path = scratch_dir("wasm-limits").join("settings.json");
    fs::write(
        &path,
        r#"{"extensions.wasmCpuBudget": 1000, "extensions.wasmMemoryMb": 8}"#,
    )
    .expect("the settings are written");
    app.settings_state.user_settings = UserSettings::read(Some(path));

    let limits = app.the_wasm_limits();
    assert_eq!(limits.cpu_budget, 1000, "the budget is the one of the person");
    assert_eq!(limits.memory_bytes, 8 * 1024 * 1024, "the memory is the one of the person");
}

#[test]
fn the_limits_of_the_modules_cannot_be_loosened_by_the_settings() {
    let mut app = app_with_file("wasm-limits-looser");
    let path = scratch_dir("wasm-limits-looser").join("settings.json");
    fs::write(
        &path,
        r#"{"extensions.wasmCpuBudget": 100000000000000000, "extensions.wasmMemoryMb": 100000}"#,
    )
    .expect("the settings are written");
    app.settings_state.user_settings = UserSettings::read(Some(path));

    // The ceiling of the editor is the ceiling: a number in the settings may
    // make the limits smaller, never larger.
    let defaults = extension_host::WasmLimits::default();
    let limits = app.the_wasm_limits();
    assert_eq!(limits.cpu_budget, defaults.cpu_budget);
    assert_eq!(limits.memory_bytes, defaults.memory_bytes);
}
#[test]
fn the_keys_of_vs_code_are_the_keys_of_this_editor() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    // The two panels of the bottom take the keys VS Code gives them.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert_eq!(
        app.command_of_the_key(&character("m")),
        Some("view.problemsPanel".to_owned())
    );
    assert_eq!(
        app.command_of_the_key(&character("u")),
        Some("view.outputPanel".to_owned())
    );
    // Ctrl+Shift+T brings back the tab that was closed.
    assert_eq!(
        app.command_of_the_key(&character("t")),
        Some("workbench.reopenClosedTab".to_owned())
    );
    // Ctrl+Shift+L puts a caret at the end of every line.
    assert_eq!(
        app.command_of_the_key(&character("l")),
        Some("editor.insertCursorAtEndOfEachLine".to_owned())
    );
    // Ctrl+` opens the terminal, the way it does in VS Code.
    app.modifiers = ModifiersState::CONTROL;
    assert_eq!(
        app.command_of_the_key(&character("`")),
        Some("terminal.toggle".to_owned())
    );
    // Ctrl+G asks for the line to go to, Ctrl+Enter opens a line below.
    assert_eq!(
        app.command_of_the_key(&character("g")),
        Some("editor.gotoLine".to_owned())
    );
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::Enter)),
        Some("editor.insertLineBelow".to_owned())
    );
    // The keys of the debugger: F5 goes on, F8 goes over, F11 goes in.
    app.modifiers = ModifiersState::default();
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F5)),
        Some("debug.start".to_owned())
    );
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F8)),
        Some("debug.stepOver".to_owned())
    );
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F11)),
        Some("debug.stepInto".to_owned())
    );
    // Shift+F11 goes out of the call, Shift+F5 ends the debugging.
    app.modifiers = ModifiersState::SHIFT;
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F11)),
        Some("debug.stepOut".to_owned())
    );
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F5)),
        Some("debug.stop".to_owned())
    );
}

#[test]
fn ctrl_enter_opens_a_line_under_the_caret() {
    let path = scratch("insert-line-below.txt");
    fs::write(&path, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&named(NamedKey::Enter)));

    // The line is not cut in two: a new empty line is below it, the way it
    // is in VS Code.
    assert_eq!(app.editor().text(), "one\n\ntwo\n");
    assert_eq!(app.editor().caret().0, 4);
}

#[test]
fn ctrl_shift_enter_opens_a_line_above_the_caret() {
    let path = scratch("insert-line-above.txt");
    fs::write(&path, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    app.editor_mut().set_carets(&[TextOffset(4)]);

    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&named(NamedKey::Enter)));

    assert_eq!(app.editor().text(), "one\n\ntwo\n");
}

#[test]
fn the_right_button_of_the_editor_opens_a_menu_of_what_can_be_done() {
    let path = scratch("editor-menu.txt");
    fs::write(&path, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    let size = Size::new(1280.0, 800.0);
    let layout = app.window_layout(size);
    let body = layout
        .columns
        .get(0)
        .expect("there is a column")
        .body;
    app.cursor = Some(Point {
        x: body.origin.x + 20.0,
        y: body.origin.y + 10.0,
    });

    assert!(app.press_editor_context_menu(size), "the menu opens");
    let menu = app
        .panels_state
        .editor_menu
        .as_ref()
        .expect("the menu of the editor is open");

    // The menu gives the name of the command, and the command is run the way
    // every other command is run.
    let action = menu.selected();
    assert_eq!(action.command(), "editor.cut");
}

#[test]
fn the_files_that_were_opened_lately_are_listed() {
    let path = scratch("recent-file.txt");
    fs::write(&path, "one\n").unwrap();
    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");

    assert!(app.run_named_command("file.openRecent"));
    let list = app
        .panels_state
        .list_box
        .as_ref()
        .expect("the list of the recent files is open");
    assert_eq!(list.items().len(), 1);
    assert!(list.items()[0].title.contains("recent-file.txt"), "got {list:?}");

    // The file that is picked is opened.
    app.handle_list_box_key(&named(NamedKey::Enter));
    assert_eq!(app.editor().text(), "one\n");
}

#[test]
fn a_file_can_be_read_with_another_encoding() {
    let path = scratch("gbk.txt");
    // The two characters "你好", written the way GBK writes them.
    fs::write(&path, [0xC4, 0xE3, 0xBA, 0xC3]).unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");

    // The list of the encodings opens.
    assert!(app.run_named_command("file.reopenWithEncoding"));
    assert!(
        app.panels_state.list_box.is_some(),
        "the list of the encodings is open"
    );

    // The GBK is picked: the choices start with "auto", and GBK is the sixth.
    for _ in 0..5 {
        app.handle_list_box_key(&named(NamedKey::ArrowDown));
    }
    app.handle_list_box_key(&named(NamedKey::Enter));

    assert_eq!(app.editor().text(), "你好");
}