use super::*;

#[test]
fn the_wheel_turned_towards_the_user_scrolls_down() {
    let mut app = app_with_body("one\ntwo\nthree\nfour\n");
    // The wheel reports a negative delta when it is turned towards the
    // user.
    let lines = app.vertical_wheel_lines(MouseScrollDelta::LineDelta(0.0, -1.0), 1.0);
    app.scroll_body_by_wheel(lines, 2);
    assert_eq!(app.view().view.first_line, 3);
    app.scroll_body_by_wheel(0.5, 2);
    assert_eq!(app.view().view.first_line, 2);
    assert_eq!(
        app.view().view.scroll_y,
        app.view().zoom().line_height() / 2.0
    );
    app.scroll_body_by_wheel(1.5, 2);
    assert_eq!(app.view().view.first_line, 1);
    assert_eq!(app.view().view.scroll_y, 0.0);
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
fn a_click_on_the_button_of_a_rule_turns_the_rule_on_and_off() {
    let mut app = app_with_find("cat catalog cat");
    app.handle_find_bar_key(&character("c"), Some("c"));
    app.handle_find_bar_key(&character("a"), Some("a"));
    app.handle_find_bar_key(&character("t"), Some("t"));

    let body = Rect::new(0.0, 0.0, 1200.0, 800.0);
    let (_, whole_word) = find_rule_buttons(body, false)[1];
    let place = find_rule_buttons(body, false)[1].0;
    let point = Point {
        x: place.origin.x + 4.0,
        y: place.origin.y + 4.0,
    };
    assert_eq!(find_rule_at(body, false, point), Some(whole_word));

    app.toggle_the_rule_of_the_search(whole_word);
    let find = app.find.as_ref().expect("the find bar is open");
    assert!(find.whole_word());
    assert_eq!(find.match_count(), 2);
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
fn the_roots_of_a_workspace_cannot_be_changed_without_a_workspace() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    assert!(!app.run_named_command("workspace.addFolder"));
    assert!(
        app.panels_state.add_folder_box.is_none(),
        "no box is opened"
    );
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("还没有工作区"), "got {said}");

    assert!(!app.run_named_command("workspace.removeFolder"));
    assert!(
        app.panels_state.remove_root_box.is_none(),
        "no box is opened"
    );
}

#[test]
fn an_on_type_answer_for_another_text_is_not_put_in() {
    let path = scratch("on-type-stale.rs");
    fs::write(&path, "fn main( ){}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let before = app.editor().version();
    let edits = vec![TextEdit {
        range: mobius_lsp::protocol::Range {
            start: mobius_lsp::protocol::Position::new(0, 8),
            end: mobius_lsp::protocol::Position::new(0, 11),
        },
        new_text: ") {".to_owned(),
    }];

    // The answer is about a text that is not the text that is there:
    // the person kept typing.
    assert!(!app.apply_on_type_formatting(edits, before + 1));
    assert_eq!(
        app.editor().text(),
        "fn main( ){}\n",
        "the text is untouched"
    );
}

#[test]
fn a_place_with_no_name_says_that_there_is_none() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.editor_mut().load_text("let value = 1;\n");
    // The caret is in front of the equals sign.
    app.pane_mut().editor.set_carets(&[TextOffset(10)]);

    app.open_the_rename_box_at_the_caret(None);
    assert!(
        app.panels_state.rename_box.is_none(),
        "there is nothing to rename"
    );
    assert!(
        app.status
            .as_ref()
            .expect("the editor said something")
            .contains("没有可以重命名的名字"),
        "the editor has to say why there is no name"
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
fn the_list_of_actions_goes_away_when_it_is_cancelled() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let uri = "file:///tmp/main.rs";
    app.language_state.actions =
        Some(ActionPopup::new(vec![code_action(uri, "one")]).expect("there is a list"));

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
fn the_letter_u_says_so_when_there_is_nothing_to_unstage() {
    let Some((_, file)) = git_project("git-unstage-nothing") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    assert!(app.handle_git_key(&character("u"), None));

    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("没有暂存"), "got {status}");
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
    assert!(
        app.dev_state.dev_log.is_none(),
        "there is no log without the mode"
    );
    assert!(!app.dev_state.dev, "the editor is not in development mode");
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
fn a_command_that_was_run_is_remembered_and_put_back() {
    let directory = scratch_dir("recent-command");
    let session = directory.join(session::FILE_NAME);
    let mut app = NativeApplication::new(None).unwrap();
    app.set_session_path(session.clone());

    assert!(app.run_named_command("workbench.commandPalette"));
    assert_eq!(
        app.session_state
            .recent
            .commands
            .first()
            .map(String::as_str),
        Some("workbench.commandPalette"),
        "the command that ran is one of the commands that were used lately"
    );

    // The list is there the next time the editor starts.
    let mut second = NativeApplication::new(None).unwrap();
    second.set_session_path(session);
    assert_eq!(
        second
            .session_state
            .recent
            .commands
            .first()
            .map(String::as_str),
        Some("workbench.commandPalette")
    );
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
    let rows = app.sidebar_rows(panel);
    assert_eq!(rows[0].action, SideBarAction::None);
    assert_eq!(
        rows[1].action,
        SideBarAction::RunCommand("workspace.openFolder".to_owned())
    );
    assert_eq!(
        rows[2].action,
        SideBarAction::RunCommand("git.clone".to_owned())
    );
    assert!(app.the_actions_of_the_title_bar().is_empty());
    app.layout_state.sidebar.section = Section::Builtin(Activity::Debug);
    assert!(
        app.sidebar_rows(panel)
            .iter()
            .any(|row| { row.action == SideBarAction::RunCommand("debug.start".to_owned()) })
    );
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
    assert!(
        rows[0].title.contains("还没有内容"),
        "got {}",
        rows[0].title
    );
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
fn pressing_the_button_of_a_view_runs_its_command() {
    let mut app = an_editor_with_a_button("extension-button-press");
    app.layout_state.sidebar.section = the_section_of_the_view();
    let layout = app.window_layout(Size::new(1280.0, 800.0));

    // The buttons of the title bar are worked out the way the window does
    // it, and the one that is there is pressed.
    let actions = app.the_actions_of_the_title_bar();
    let mut measurer = mobius_ui::MonospaceMeasurer::new(8.0);
    let buttons = sidebar::title_buttons(
        layout.sidebar,
        &app.sidebar_title(),
        &actions,
        &mut measurer,
    );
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
fn the_changes_of_the_working_tree_are_reviewed() {
    let Some((_, file)) = git_project("ask-changes") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.ask_about_the_changes();

    let material = the_material(&app);
    assert_eq!(material.len(), 1, "the question carries one piece");
    assert_eq!(material[0].kind, mobius_context::PieceKind::Material);
    assert!(
        material[0].text.contains("the second line"),
        "the difference is the material: {}",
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
    let backend = mobius_inference::the_backend();
    let index = mobius_workspace::semantic::SemanticIndex::build(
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
