use super::*;

#[test]
fn problems_are_grouped_by_file_and_open_the_reported_line() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let path = PathBuf::from("C:/project/src/main.rs");
    let uri = mobius_lsp::protocol::file_uri(&path);
    app.language_state.diagnostics.insert(
        uri,
        vec![mobius_lsp::protocol::Diagnostic {
            range: mobius_lsp::protocol::Range {
                start: mobius_lsp::protocol::Position::new(4, 2),
                end: mobius_lsp::protocol::Position::new(4, 5),
            },
            severity: Some(mobius_lsp::protocol::DiagnosticSeverity::Error),
            message: "expected semicolon".to_owned(),
            source: Some("rust-analyzer".to_owned()),
            code: None,
            tags: None,
            related_information: None,
        }],
    );
    app.layout_state.sidebar.section = Section::Builtin(Activity::Problems);

    let rows = app.sidebar_rows(Rect::new(0.0, 28.0, 300.0, 600.0));

    assert_eq!(rows[0].title, "main.rs");
    assert_eq!(rows[1].title, "expected semicolon");
    assert_eq!(rows[1].detail, "第 5 行");
    assert_eq!(rows[1].action, SideBarAction::OpenFileAt { path, line: 5 });
    assert_eq!(app.badges().problems, 1);
}

#[test]
fn the_terminal_key_opens_the_terminal() {
    let mut app = app_with_file("terminal-opens");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.handle_terminal_key(&character("t"), None));
    assert!(
        !app.tasks_state.terminals.is_empty(),
        "the terminal is there"
    );
    assert!(
        app.tasks_state.terminal_has_focus,
        "the terminal has the keyboard"
    );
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
    assert_eq!(
        app.tasks_state.terminals.len(),
        1,
        "only the one that was shown is gone"
    );
    assert_eq!(
        app.tasks_state.active_terminal, 0,
        "the one that is left is shown"
    );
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
    let mine = profiles
        .the_one_named("My Shell")
        .expect("the profile is there");
    assert_eq!(mine.path, PathBuf::from("bash.exe"));
    assert_eq!(mine.args, vec!["-l".to_owned()]);
    assert_eq!(
        profiles
            .the_default_one()
            .map(|profile| profile.name.as_str()),
        Some("My Shell")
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
fn the_terminal_key_takes_the_keyboard_back() {
    let mut app = app_with_file("terminal-back");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_terminal_key(&character("t"), None);
    app.modifiers = ModifiersState::default();
    app.handle_terminal_key(&named(NamedKey::Escape), None);
    assert!(!app.tasks_state.terminal_has_focus);

    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.handle_terminal_key(&character("t"), None));
    assert!(
        app.tasks_state.terminal_has_focus,
        "the keyboard is in the terminal again"
    );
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
        assert!(
            Instant::now() < deadline,
            "the PTY did not drain after the shell exited"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let session = app
        .the_active_terminal()
        .expect("the terminal keeps its screen when the shell is gone");
    assert_eq!(session.output.state, TaskState::Finished(0));
    assert!(
        session
            .output
            .lines
            .iter()
            .any(|line| line.contains("pty-final-line"))
    );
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
    assert!(
        !app.tasks_state.task_panel,
        "there is no output without a task"
    );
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
fn the_output_of_the_task_is_collected() {
    let directory = scratch_dir("task-collect");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.tasks_state.task = Some(
        Task::start(
            "cmd",
            &["/c".to_owned(), "echo the task says hello".to_owned()],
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
        if app
            .tasks_state
            .task_output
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
        app.tasks_state
            .task_output
            .lines
            .iter()
            .any(|line| line.contains("the task says hello")),
        "got {:?}",
        app.tasks_state.task_output.lines
    );
}

#[test]
fn the_escape_key_closes_the_output_of_the_task() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.tasks_state.task_panel = true;

    assert!(app.handle_task_key(&named(NamedKey::Escape)));
    assert!(!app.tasks_state.task_panel, "the panel is closed");
}

#[test]
fn the_tasks_of_the_file_are_in_the_picker() {
    let mut app = app_with_tasks("tasks-picker", THE_TASKS);
    app.open_the_task_picker();
    let picker = app
        .tasks_state
        .task_picker
        .as_ref()
        .expect("the picker is open");
    let labels: Vec<&str> = picker.rows().iter().map(|row| row.label.as_str()).collect();
    assert_eq!(labels, vec!["build", "first", "second"]);
}

/// The picker floats over the editor: a click that misses it closes it, the
/// way it closes the box of the quick open.
#[test]
fn a_click_away_from_the_picker_of_the_tasks_closes_it() {
    let mut app = app_with_tasks("tasks-picker-outside", THE_TASKS);
    app.open_the_task_picker();
    assert!(app.tasks_state.task_picker.is_some(), "the picker is open");

    // The click is in the corner of the window: it is not on the picker.
    app.cursor = Some(Point { x: 4.0, y: 4.0 });
    app.press_body(1.0);

    assert!(
        app.tasks_state.task_picker.is_none(),
        "the picker is closed"
    );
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
        rows.iter()
            .any(|row| row.title.contains("something is wrong")),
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
