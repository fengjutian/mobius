use super::*;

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

    assert_eq!(
        app.debug_state.breakpoints.condition_of(&uri, 1),
        Some("c>3")
    );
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
    app.debug_state
        .breakpoints
        .set_condition(&uri, 1, Some("c>3"));

    // The box opens with the condition that is there.
    app.modifiers = ModifiersState::CONTROL;
    app.handle_breakpoint_box_key(&named(NamedKey::F9), None);
    app.modifiers = ModifiersState::default();
    let box_ = app
        .debug_state
        .breakpoint_box
        .as_ref()
        .expect("the box is there");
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
    assert_eq!(
        app.debug_state.breakpoint_question,
        BreakpointQuestion::HitCondition
    );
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
    assert!(
        app.debug_state.breakpoint_box.is_none(),
        "the box is closed"
    );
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
    assert_eq!(
        app.debug_state.breakpoints.hit_condition_of(&uri, 1),
        Some("3")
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
    let box_ = app
        .debug_state
        .debug_expression
        .as_ref()
        .expect("the box is there");
    assert_eq!(box_.text(), "count");

    // The box closes when the expression is asked about.
    app.handle_debug_expression_key(&named(NamedKey::Enter), None);
    assert!(
        app.debug_state.debug_expression.is_none(),
        "the box is closed"
    );
    assert!(
        app.status
            .as_deref()
            .is_some_and(|status| status.contains("没有调试会话")),
        "the editor has to say why it cannot ask: {:?}",
        app.status
    );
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

    assert_eq!(without + 1, with, "the place of the breakpoint was let go");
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

#[test]
fn switching_bottom_tabs_preserves_the_console_draft_without_capturing_input() {
    let mut app = NativeApplication::new(None).unwrap();
    app.debug_state.console = Some(Console::new());
    app.select_bottom_tab(BottomTab::DebugConsole);
    assert!(app.handle_console_key(&character("x"), Some("x")));
    app.select_bottom_tab(BottomTab::Problems);
    assert!(!app.handle_console_key(&character("y"), Some("y")));
    app.select_bottom_tab(BottomTab::DebugConsole);
    assert_eq!(
        app.debug_state
            .console
            .as_ref()
            .unwrap()
            .input()
            .field()
            .text(),
        "x"
    );
    assert!(app.console_receives_input());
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
        app.debug_state
            .console
            .as_ref()
            .expect("the console is open")
            .input()
            .field()
            .text(),
        "x"
    );
    assert_eq!(app.editor().text(), "one two", "the document is untouched");
    // Esc closes it.
    app.debug_state.console = Some(Console::new());
    assert!(app.handle_console_key(&named(NamedKey::Escape), None));
    assert!(app.debug_state.console.is_none(), "the console is closed");
}

#[test]
fn the_names_of_the_adapter_go_into_the_console() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.debug_state.console = Some(Console::new());
    // The person types a word, and the adapter is asked about it.
    assert!(app.handle_console_key(&character("t"), Some("t")));
    app.debug_state.completions_asked = Some("t".to_owned());

    app.take_the_names(vec![Ok(vec![offered("total")])]);

    let console = app
        .debug_state
        .console
        .as_ref()
        .expect("the console is open");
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

    let console = app
        .debug_state
        .console
        .as_ref()
        .expect("the console is open");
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
        app.debug_state
            .console
            .as_ref()
            .expect("the console is open")
            .input()
            .field()
            .text(),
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
