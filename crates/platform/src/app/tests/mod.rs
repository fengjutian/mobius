use super::*;
use std::fs;

use crate::app_modal::{Keyboard, Modal};
use crate::panes::Shape;
use crate::testing::{scratch, scratch_dir, scratch_project, scratch_project_without_build};
use crate::when::ContextValue;
use mobius_lsp::protocol::CodeAction;
use mobius_text::TextOffset;
use mobius_ui::MonospaceMeasurer;

/// The tab that is on screen.
fn active_tab(app: &NativeApplication) -> TabId {
    app.tabs_state.tabs.active().expect("a tab is open").id
}

/// An application with a laid out body, for the checks that need one.
fn app_with_body(text: &str) -> NativeApplication {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let mut measurer = MonospaceMeasurer::new(10.0);
    let pane = app.pane_mut();
    pane.editor.load_text(text);
    pane.view
        .layout(pane.editor.buffer(), 1000.0, 200.0, &mut measurer);
    app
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
        writer.start_file(name, options).expect("the entry starts");
        std::io::Write::write_all(&mut writer, content.as_bytes()).expect("the entry is written");
    }
    writer
        .finish()
        .expect("the package is finished")
        .into_inner()
        .to_vec()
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

/// A key that has a name, like Enter or Escape.
fn named(key: NamedKey) -> Key<&'static str> {
    Key::Named(key)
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
    let rect = menu_bar::menu_rect(
        layout.menu_bar,
        menu,
        viewport,
        &mut MonospaceMeasurer::new(8.0),
    );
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

/// An application with a folder whose files the picker can list.
fn app_with_a_folder(name: &str) -> NativeApplication {
    let root = scratch_dir(name);
    fs::write(root.join("alpha.txt"), "alpha\n").unwrap();
    fs::write(root.join("beta.txt"), "beta\n").unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.open_project_folder(&root));
    app
}

/// The clipboard of the system belongs to the whole machine, so the
/// checks that use it wait for each other.
fn the_clipboard_of_the_machine() -> std::sync::MutexGuard<'static, ()> {
    clipboard::the_clipboard_of_the_machine()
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

/// A model that always says the same thing.
struct TheModel {
    answer: String,
}

impl mobius_inference::completion::CompletionBackend for TheModel {
    fn name(&self) -> &str {
        "测试模型"
    }

    fn complete(
        &self,
        _request: &mobius_inference::completion::CompletionRequest,
    ) -> Result<
        mobius_inference::completion::Completion,
        mobius_inference::completion::CompletionError,
    > {
        Ok(mobius_inference::completion::Completion {
            text: self.answer.clone(),
        })
    }
}

/// A completion item that says which characters end it.
fn an_item_that_ends_with_a_dot() -> mobius_lsp::protocol::CompletionItem {
    serde_json::from_value(serde_json::json!({
        "label": "value",
        "commitCharacters": ["."]
    }))
    .expect("the item of the completion")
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
    // Ctrl+T opens the panel of the symbols, the way VS Code opens it.
    app.modifiers = ModifiersState::CONTROL;
    app.handle_symbol_panel_key(&character("t"), None);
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

/// The range of the first line of a document.
fn the_first_line() -> mobius_lsp::protocol::Range {
    mobius_lsp::protocol::Range {
        start: mobius_lsp::protocol::Position::new(0, 0),
        end: mobius_lsp::protocol::Position::new(0, 3),
    }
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
    app.explorer_state
        .tree
        .as_ref()
        .expect("the tree of files is there")
        .nodes()
        .iter()
        .map(|node| node.name.clone())
        .collect()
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

/// A workspace whose first folder has settings of its own.
fn a_workspace_with_a_folder_that_has_settings(
    name: &str,
    folder_settings: &str,
    workspace_settings: &str,
) -> (PathBuf, PathBuf) {
    let (directory, file) = a_workspace_file_with_settings(name, workspace_settings);
    let folder = directory.join("first");
    fs::create_dir_all(folder.join(".vscode")).expect("the folder is there");
    fs::write(
        folder.join(".vscode").join("settings.json"),
        folder_settings,
    )
    .expect("the file of the settings is written");
    (directory, file)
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

/// The edits of a rename, in the shape the server answers in.
fn rename_edit(uri: &str, new_text: &str) -> WorkspaceEdit {
    let mut changes = std::collections::BTreeMap::new();
    changes.insert(
        uri.to_owned(),
        vec![TextEdit {
            range: mobius_lsp::protocol::Range {
                start: mobius_lsp::protocol::Position::new(0, 3),
                end: mobius_lsp::protocol::Position::new(0, 7),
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
        command: Some(mobius_lsp::protocol::ServerCommand {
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
        disabled: Some(mobius_lsp::protocol::Disabled {
            reason: "没有这个依赖".to_owned(),
        }),
        data: None,
    }
}

/// A repository with a file in it that the editor can open.
///
/// The file is not one that a language server wants: these checks are
/// about git and not about the server.
///
/// Nothing comes back when git cannot be started here: the checks that
/// need it are not run at all.
fn open_git_panel_and_wait(app: &mut NativeApplication) {
    app.open_git_panel();
    wait_for_git_panel_load(app);
}

fn wait_for_git_panel_load(app: &mut NativeApplication) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.git_state.panel_load.is_some() {
        app.pump_git_panel_load();
        assert!(Instant::now() < deadline, "Git panel load timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn git_project(name: &str) -> Option<(PathBuf, PathBuf)> {
    if git::git_is_blocked() {
        return None;
    }
    let directory = scratch_dir(name);
    let file = directory.join("notes.txt");
    fs::write(&file, "the first line\n").expect("the file is written");
    git::run(&directory, &["init", "--quiet"]).expect("the repository is made");
    git::run(&directory, &["config", "user.email", "check@example.com"]).expect("the email is set");
    git::run(&directory, &["config", "user.name", "check"]).expect("the name is set");
    git::run(&directory, &["add", "notes.txt"]).expect("the file is added");
    git::run(&directory, &["commit", "-m", "the first one"]).expect("the commit is made");
    Some((directory, file))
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
    git::run(&directory, &["commit", "-m", "the second one"]).expect("the commit is made");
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
    panel
        .branch_items
        .iter()
        .position(|item| matches!(item, git::BranchItem::Branch(branch) if branch.name == name))
}

/// The text that is in the box that asks for the message of a commit.
fn the_message_in_the_box(app: &NativeApplication) -> String {
    app.git_state
        .commit_box
        .as_ref()
        .map(|box_| box_.text().to_owned())
        .unwrap_or_default()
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

/// An application in development mode, with its log in a folder of its
/// own.
fn app_in_development_mode(name: &str) -> (NativeApplication, PathBuf) {
    let directory = scratch_dir(name);
    let log = directory.join("editor.log");
    let app =
        NativeApplication::in_development_mode(None, log.clone()).expect("the application starts");
    (app, log)
}

/// Opens the page of the keys, with the command that is named picked.
fn the_page_of_the_keys(app: &mut NativeApplication, title: &str) {
    app.open_shortcuts();
    let index = app
        .settings_state
        .shortcuts_page
        .as_ref()
        .expect("the page is open")
        .rows()
        .iter()
        .position(|row| row.title.contains(title))
        .expect("the command is listed");
    let page = app
        .settings_state
        .shortcuts_page
        .as_mut()
        .expect("the page is open");
    for _ in 0..index {
        page.move_selection(1);
    }
}

/// The three keys of the column selection.
fn column_keys() -> ModifiersState {
    ModifiersState::CONTROL | ModifiersState::SHIFT | ModifiersState::ALT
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

/// A project with one extension that brings a command.
///
/// The extension has a program when `with_main` is asked for: an
/// extension without a program has commands that cannot run.
fn a_project_with_an_extension_that_has_commands(name: &str, with_main: bool) -> PathBuf {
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
        writer.start_file(name, options).expect("the entry starts");
        std::io::Write::write_all(&mut writer, content.as_bytes()).expect("the entry is written");
    }
    let bytes = writer
        .finish()
        .expect("the package is finished")
        .into_inner();
    let path = directory.join("my-tool.zip");
    fs::write(&path, bytes).expect("the package is written");
    path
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
        .join(if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        })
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

/// The material that the question of the editor carries.
///
/// The five questions of the roadmap all ask the agent one thing, and the
/// thing they ask about travels with the question as a piece of the
/// context of its own kind.
fn the_material(app: &NativeApplication) -> Vec<mobius_context::Piece> {
    app.agent_state.pending_material.clone()
}

/// A routing table with one agent endpoint that is not on this machine.
fn an_agent_that_is_not_local() -> mobius_inference::Router {
    mobius_inference::Router::of(vec![mobius_inference::Route::remote(
        mobius_inference::Task::Question,
        "the-agent",
        "the-agent",
    )])
}

/// The file the cache of a project is written to.
fn the_cache_of(settings: &std::path::Path, roots: &[std::path::PathBuf]) -> std::path::PathBuf {
    mobius_workspace::cache::the_folder_of(settings, roots)
        .expect("the project has a cache")
        .join(mobius_workspace::semantic::THE_FILE)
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

/// The file the index of the symbols of a project is written to.
fn the_cache_of_the_symbols(
    settings: &std::path::Path,
    roots: &[std::path::PathBuf],
) -> std::path::PathBuf {
    mobius_workspace::cache::the_folder_of(settings, roots)
        .expect("the project has a cache")
        .join(mobius_workspace::index::THE_FILE)
}

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "../agent/tests.rs"]
mod agent_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "../core/tests.rs"]
mod core_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "../debug/tests.rs"]
mod debug_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "document.rs"]
mod document_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "editor.rs"]
mod editor_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "../explorer/tests.rs"]
mod explorer_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "../extensions/tests.rs"]
mod extensions_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "../git/tests.rs"]
mod git_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "keys.rs"]
mod keys_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "../language/tests.rs"]
mod language_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "../layout/tests.rs"]
mod layout_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "../search/tests.rs"]
mod search_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "../session/tests.rs"]
mod session_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "../settings/tests.rs"]
mod settings_tests;

// A name of its own: git, layout and the others are modules of the
// crate already, and a module of this one must not hide them.
#[path = "../tasks/tests.rs"]
mod tasks_tests;
