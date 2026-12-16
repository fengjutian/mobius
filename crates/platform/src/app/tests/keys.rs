use super::*;

#[test]
fn a_key_that_carries_a_character_is_read_from_it() {
    assert_eq!(key_letter(&character("a")), Some('a'));
    assert_eq!(key_letter(&character("1")), Some('1'));
    assert_eq!(key_letter(&named(NamedKey::Enter)), None);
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

#[test]
fn the_keyboard_walks_through_the_activities() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    // Ctrl+Shift+E gives the keyboard to the activity bar.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("e")));
    assert!(
        app.layout_state.activity_focus,
        "the activity bar has the keyboard"
    );

    app.modifiers = ModifiersState::default();
    assert!(app.handle_activity_key(&named(NamedKey::ArrowDown)));
    assert_eq!(
        app.layout_state.sidebar.section,
        Section::Builtin(Activity::Search)
    );
    assert!(app.handle_activity_key(&named(NamedKey::ArrowUp)));
    assert_eq!(
        app.layout_state.sidebar.section,
        Section::Builtin(Activity::Files)
    );

    // The keyboard goes back to the document.
    assert!(app.handle_activity_key(&named(NamedKey::Escape)));
    assert!(!app.layout_state.activity_focus);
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
fn a_file_in_shift_jis_opens_too() {
    let directory = scratch_dir("shift-jis-file");
    let file = directory.join("main.txt");
    // The bytes of "こんにちは" in Shift_JIS.
    fs::write(
        &file,
        [0x82, 0xB1, 0x82, 0xF1, 0x82, 0xC9, 0x82, 0xBF, 0x82, 0xCD],
    )
    .unwrap();

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    assert_eq!(app.editor().text(), "こんにちは");
}

#[test]
fn the_box_that_asks_for_the_name_takes_the_keys() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.panels_state.rename_box = Some(RenameBox::new("value", 4));

    app.handle_rename_box_key(&character("s"), Some("s"));
    let rename = app
        .panels_state
        .rename_box
        .as_ref()
        .expect("the box is open");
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
fn the_list_of_actions_is_picked_with_the_arrow_keys() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let uri = "file:///tmp/main.rs";
    app.language_state.actions = Some(
        ActionPopup::new(vec![code_action(uri, "one"), code_action(uri, "two")])
            .expect("there is a list"),
    );

    app.handle_action_key(&named(NamedKey::ArrowDown));
    let actions = app
        .language_state
        .actions
        .as_ref()
        .expect("the list is open");
    assert_eq!(actions.selected(), 1);
    app.handle_action_key(&named(NamedKey::ArrowUp));
    let actions = app
        .language_state
        .actions
        .as_ref()
        .expect("the list is open");
    assert_eq!(actions.selected(), 0);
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
fn the_command_box_takes_every_key_while_it_is_open() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.run_named_command("terminal.runCommand"));
    app.modifiers = ModifiersState::default();

    // A key that is not the box's is swallowed by the box: the document
    // behind it must not see it.
    assert!(app.handle_command_key(&character("x"), None));
    assert_eq!(app.editor().text(), "", "the text is not touched");
    assert!(app.panels_state.command_box.is_some(), "the box stays open");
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
        app.commands
            .by_key(&pressed)
            .map(|command| command.id.as_str()),
        Some("editor.find"),
        "the file of the keys is in force"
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
fn closing_the_command_palette_restores_terminal_focus() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.tasks_state.terminal_has_focus = true;

    app.open_palette();
    assert!(!app.tasks_state.terminal_has_focus);
    assert!(app.handle_palette_key::<&str>(&Key::Named(NamedKey::Escape), None));

    assert!(app.tasks_state.terminal_has_focus);
    assert_eq!(app.the_keyboard(), Keyboard::Terminal);
}

#[test]
fn ctrl_g_asks_for_the_line_to_go_to() {
    let path = scratch("goto-line.txt");
    fs::write(&path, "one\ntwo\nthree\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("g")));

    // The box asks for the number of the line: the `:` in it says so.
    let panel = app
        .search_state
        .quick_open
        .as_ref()
        .expect("the box of the line is open");
    assert_eq!(panel.mode(), quick_open::Mode::Line);
}

#[test]
fn the_keys_of_the_second_round_are_the_keys_of_vs_code() {
    let path = scratch("second-round-keys.txt");
    fs::write(&path, "one\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");

    // F10 is the single stepping and F8 goes from one problem to the next.
    // The two of them are not the same key in VS Code either, and the hands
    // that know VS Code reach for F10 when they mean to step over.
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F10)).as_deref(),
        Some("debug.stepOver")
    );
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F8)).as_deref(),
        Some("editor.nextProblem")
    );

    // The quick fix and the refactoring have a key each.
    app.modifiers = ModifiersState::CONTROL;
    assert_eq!(
        app.command_of_the_key(&character(".")).as_deref(),
        Some("editor.quickFix")
    );
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert_eq!(
        app.command_of_the_key(&character("r")).as_deref(),
        Some("editor.refactor")
    );

    // The two keys that take a word away.
    app.modifiers = ModifiersState::CONTROL;
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::Backspace))
            .as_deref(),
        Some("editor.deleteWordLeft")
    );
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::Delete)).as_deref(),
        Some("editor.deleteWordRight")
    );

    // Ctrl+F2 changes every place the word is in at once.
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F2)).as_deref(),
        Some("editor.changeAll")
    );
}

#[test]
fn the_folder_that_leaves_the_workspace_has_no_key_of_its_own() {
    let registry = commands::default_registry();
    let remove = registry
        .get("workspace.removeFolder")
        .expect("the command is in the table");
    assert_eq!(
        remove.key_text(),
        None,
        "the key is the one of the refactoring"
    );
}

#[test]
fn the_keys_of_the_tabs_are_the_keys_of_vs_code() {
    let registry = commands::default_registry();
    for (id, key) in [
        ("workbench.nextTab", "Ctrl+PageDown"),
        ("workbench.previousTab", "Ctrl+PageUp"),
        ("workbench.switchToRecentEditor", "Ctrl+Tab"),
        ("workbench.switchToLeastRecentEditor", "Ctrl+Shift+Tab"),
        ("view.focusSidebar", "Ctrl+0"),
    ] {
        let command = registry.get(id).expect("the command is in the table");
        assert_eq!(command.key_text().as_deref(), Some(key), "the key of {id}");
    }

    // The zoom is reset from the panel of the commands: VS Code does it with
    // the number pad, and this editor cannot say that key.
    let zoom = registry
        .get("view.zoomReset")
        .expect("the command is in the table");
    assert_eq!(zoom.key_text(), None, "the reset of the zoom has no key");
}

#[test]
fn the_keys_of_the_fourth_round_are_the_keys_of_vs_code() {
    let registry = commands::default_registry();
    for (id, key) in [
        // The list of the files that were opened lately.
        ("file.openRecent", "Ctrl+R"),
        // The symbols of the whole project.
        ("workspace.gotoSymbol", "Ctrl+T"),
        // The symbols of the file in front.
        ("editor.showOutline", "Ctrl+Shift+O"),
        // The keyboard goes to the first column of the window.
        ("view.focusFirstGroup", "Ctrl+1"),
    ] {
        let command = registry.get(id).expect("the command is in the table");
        assert_eq!(command.key_text().as_deref(), Some(key), "the key of {id}");
    }
}

#[test]
fn the_key_of_the_recent_files_opens_the_list_of_them() {
    let directory = scratch_dir("recent-files-key");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\n").unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");
    // The list is of the files that were opened during this session.
    assert!(app.open_file(&file));

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("r")));

    assert!(
        app.panels_state.list_box.is_some(),
        "the list of the files is open"
    );
}

#[test]
fn the_key_of_the_symbols_opens_the_panel_of_them() {
    let directory = scratch_dir("symbols-key");
    let file = directory.join("main.rs");
    fs::write(&file, "fn first() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("t")));

    assert!(
        app.search_state.symbol_panel.is_some(),
        "the panel of the symbols is open"
    );
}

#[test]
fn the_keys_of_the_third_round_are_the_keys_of_vs_code() {
    let registry = commands::default_registry();
    for (id, key) in [
        ("editor.selectAll", "Ctrl+A"),
        ("editor.selectLine", "Ctrl+L"),
        ("editor.toggleBlockComment", "Ctrl+Shift+A"),
        ("editor.insertCursorAtEndOfEachLine", "Alt+Shift+I"),
        ("workbench.newFile", "Ctrl+N"),
        // The same key says something else while the tree has it: every
        // file of the tree.
        ("explorer.selectAll", "Ctrl+A"),
    ] {
        let command = registry.get(id).expect("the command is in the table");
        assert_eq!(command.key_text().as_deref(), Some(key), "the key of {id}");
    }

    // The folder that goes into the workspace gives way to the block
    // comment: VS Code's key comes first.
    let add = registry
        .get("workspace.addFolder")
        .expect("the command is in the table");
    assert_eq!(add.key_text().as_deref(), Some("Ctrl+Alt+Shift+A"));
}

#[test]
fn every_command_of_the_table_has_somebody_to_run_it() {
    // The table of the commands and the families that run the commands are
    // two files. A command that is written down in the first one and in
    // neither of the others says "还不知道怎么跑" to the person who pressed
    // its key, and nothing else says so: the button of the panel of the
    // commands runs the command, and the command says it cannot be run.
    // This is the net under that.
    //
    // The arms are looked for as `"<id>" =>`: an id that is only named in
    // a comment of the file is not an arm.
    let dispatcher = include_str!("../commands.rs");
    for command in commands::default_registry().all() {
        let arm = format!("\"{}\" =>", command.id);
        assert!(
            dispatcher.contains(&arm),
            "命令 {} 在命令表里，却没有人接它",
            command.id
        );
    }
}

#[test]
fn every_button_of_the_title_bar_names_a_command_of_the_table() {
    // The buttons of the title bar of the side bar run commands. A button
    // that names a command the table does not have does nothing when it is
    // pressed, and the table is also where the panel of the commands and
    // the keys are read from: a command that is not in it is nowhere.
    let path = scratch("title-bar-commands.txt");
    fs::write(&path, "one\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    let registry = commands::default_registry();

    for activity in Activity::ALL {
        app.layout_state.sidebar.section = Section::Builtin(activity);
        for action in app.the_actions_of_the_title_bar() {
            assert!(
                registry.get(&action.command).is_some(),
                "{} 的按钮指向命令 {}，而命令表里没有它",
                activity.label(),
                action.command
            );
        }
    }
}

#[test]
fn the_three_things_of_the_title_of_the_search_are_commands_of_the_table() {
    // They are run by the buttons of the panel, and they are in the table
    // as well, so they are in the panel of the commands and a key can be
    // bound to them.
    let registry = commands::default_registry();
    for id in [
        "search.refresh",
        "search.clearResults",
        "search.collapseAll",
    ] {
        let command = registry.get(id).expect("the command is in the table");
        assert_eq!(command.key_text(), None, "VS Code gives them no key either");
    }
}

#[test]
fn a_panel_that_is_open_takes_the_keyboard_from_the_document() {
    let mut app = app_with_body("one two");
    assert!(
        app.the_text_may_receive_the_key(),
        "nothing is open, so the document has the keyboard"
    );

    // The comparison of the file with the disk is on the screen. It takes the
    // escape key and nothing else, and without the question the letters
    // would be typed into the file behind it.
    app.panels_state.compare = Some(Compare {
        path: "one.txt".to_owned(),
        rows: Vec::new(),
    });
    assert!(
        !app.the_text_may_receive_the_key(),
        "the panel has the keyboard, not the document"
    );
}
