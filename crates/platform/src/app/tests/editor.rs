use super::*;

#[test]
fn chinese_ime_preedit_is_transient_and_commit_is_one_undo_step() {
    use winit::event::Ime;

    let mut app = app_with_body("prefix\n");
    let before = app.editor().text();
    app.handle_ime(Ime::Enabled);
    app.handle_ime(Ime::Preedit("中文".into(), Some((0, 6))));
    assert_eq!(app.input.preedit(), "中文");
    assert_eq!(app.editor().text(), before);

    app.handle_ime(Ime::Commit("中文".into()));
    assert!(app.input.preedit().is_empty());
    assert!(app.editor().text().contains("中文"));
    app.editor_mut().undo().unwrap();
    assert_eq!(app.editor().text(), before);
}

#[test]
fn saving_writes_the_buffer_back_to_the_file() {
    let path = scratch("save.txt");
    fs::write(&path, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    app.settings_state.translator = crate::i18n::Translator::new(crate::i18n::Locale::EnUs);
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
    let expected = format!("Saved {}", mobius_workspace::display_path(&path));
    assert!(app.status_line().contains(&expected));
}

#[test]
fn saving_refuses_to_overwrite_a_file_that_changed_on_disk() {
    let path = scratch("changed.txt");
    fs::write(&path, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    app.settings_state.translator = crate::i18n::Translator::new(crate::i18n::Locale::EnUs);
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
    assert!(app.status_line().contains("Save failed:"));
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
    app.editor_mut()
        .select_range(TextOffset(99), TextOffset(99));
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

#[test]
fn the_copy_key_puts_the_selection_into_the_clipboard() {
    let _guard = the_clipboard_of_the_machine();
    let mut app = app_with_body("one two three");
    app.pane_mut()
        .editor
        .select_range(TextOffset(4), TextOffset(7));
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
    app.editor_mut()
        .insert(" two")
        .expect("the text is written");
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
fn the_comment_of_a_line_is_turned_on_and_off() {
    let directory = scratch_dir("comment-toggle");
    let file = directory.join("main.rs");
    fs::write(&file, "let x = 1;\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    app.editor_mut().select_range(TextOffset(0), TextOffset(10));
    app.toggle_the_comment();
    assert_eq!(app.editor().text(), "// let x = 1;\n");
    app.toggle_the_comment();
    assert_eq!(app.editor().text(), "let x = 1;\n");
}

#[test]
fn the_key_of_the_whole_text_selects_the_whole_text() {
    let directory = scratch_dir("select-all-key");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.editor_mut().select_range(TextOffset(0), TextOffset(3));

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("a")));

    let range = app.editor().selection().range(app.editor().buffer());
    assert_eq!(
        range,
        TextOffset(0)..TextOffset(8),
        "the whole text is selected"
    );
}

#[test]
fn the_key_of_the_whole_line_selects_the_whole_line() {
    let directory = scratch_dir("select-line-key");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\ntwo\nthree\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.editor_mut().set_carets(&[TextOffset(1)]);

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("l")));

    // The line comes with its break: the range ends at the first column of
    // the line below it, so that typing over it leaves the document with
    // the same number of lines.
    let range = app.editor().selection().range(app.editor().buffer());
    assert_eq!(
        range,
        TextOffset(0)..TextOffset(4),
        "the whole line is selected"
    );
}

#[test]
fn the_block_comment_is_turned_on_with_the_key_of_vs_code() {
    let directory = scratch_dir("block-comment-key");
    let file = directory.join("main.rs");
    fs::write(&file, "let x = 1;\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.editor_mut().select_range(TextOffset(0), TextOffset(10));

    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("a")));
    assert_eq!(app.editor().text(), "/*let x = 1;*/\n");
}

#[test]
fn the_key_of_a_new_file_opens_a_new_document() {
    let mut app = app_with_body("one\n");
    let before = app.tabs_state.tabs.len();

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("n")));

    assert_eq!(app.tabs_state.tabs.len(), before + 1, "a new tab is open");
    assert_eq!(app.editor().text(), "", "the new document is empty");

    // Saving it asks where it goes: there is no file behind it yet.
    assert!(app.run_the_command_of_the_key(&character("s")));
    assert!(
        app.panels_state.save_as_box.is_some(),
        "the box asks for the path of the file"
    );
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
    app.pane_mut()
        .editor
        .select_range(TextOffset(4), TextOffset(7));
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
fn selecting_every_match_gives_every_match_a_caret() {
    let mut app = app_with_find("one two one");
    app.handle_find_bar_key(&character("o"), Some("o"));
    app.modifiers = ModifiersState::ALT;
    app.handle_find_bar_key(&named(NamedKey::Enter), None);
    assert_eq!(app.editor().cursor_count(), 3);
}

#[test]
fn the_selection_grows_from_the_word_to_the_line() {
    let mut app = app_with_body("fn main() {\n    let x = 1;\n}\n");
    // The caret is in the word `main`.
    app.editor_mut().select_range(TextOffset(5), TextOffset(5));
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
    app.editor_mut().select_range(TextOffset(0), TextOffset(12));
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
    app.editor_mut().select_range(TextOffset(5), TextOffset(5));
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

#[test]
fn hover_answers_accept_markup_content_and_escape_closes_them() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.language_state.hover_pending = true;

    app.receive_hover_answer(serde_json::json!({
        "contents": { "kind": "markdown", "value": "```rust\nfn answer() -> i32\n```" }
    }));

    assert!(
        app.language_state
            .hover
            .as_deref()
            .is_some_and(|text| text.contains("fn answer"))
    );
    assert!(app.handle_lsp_key(&named(NamedKey::Escape)));
    assert!(app.language_state.hover.is_none());
}

#[test]
fn hover_text_accepts_the_legacy_array_shape() {
    let text = hover_text(&serde_json::json!([
        { "language": "rust", "value": "fn run()" },
        "Runs the task"
    ]))
    .expect("the hover has text");

    assert!(text.contains("fn run()"));
    assert!(text.contains("Runs the task"));
}

#[test]
fn the_color_under_the_caret_is_said_once() {
    let mut app = app_with_body("let fill = \"#ff0000\";\n");
    let line = mobius_lsp::protocol::Position::new(0, 0);
    let range = mobius_lsp::protocol::Range {
        start: line,
        end: mobius_lsp::protocol::Position::new(0, 4),
    };
    app.panes[0].colors = vec![mobius_lsp::protocol::ColorInformation {
        range,
        color: mobius_lsp::protocol::Color {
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
fn the_word_at_the_caret_is_the_word_around_it() {
    let buffer = mobius_text::Buffer::new("let alpha = alpha;\n");
    assert_eq!(
        lsp::the_word_at(&buffer, 0),
        Some(0..3),
        "the word at the start"
    );
    assert_eq!(
        lsp::the_word_at(&buffer, 5),
        Some(4..9),
        "the word after it"
    );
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
    let page = app
        .settings_state
        .settings_page
        .as_mut()
        .expect("the page is open");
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
    let bracket = pane.bracket.clone().expect("the bracket is found");
    let mate = bracket.mate.expect("the bracket has a mate");
    assert_eq!(
        &text[mate], ")",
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
    let end_of_the_line =
        TextOffset(text.find("second_argument);").unwrap() + "second_argument);".len());
    app.editor_mut().set_carets(&[end_of_the_line]);
    app.pump_syntax();
    let after_the_bracket =
        TextOffset(text.find("second_argument)").unwrap() + "second_argument)".len());
    app.editor_mut().set_carets(&[after_the_bracket]);

    // The answer is waited for in a way that does not depend on the caret
    // having moved the highlighter: the wait ends when the bracket is
    // there, and not when something else changed.
    let mut matching = None;
    for _ in 0..400 {
        app.pump_syntax();
        matching = app.panes[front_tab(&app.groups)].bracket.clone();
        if matching.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let matching = matching.expect("the bracket that goes with the one next to the caret is found");
    let mate = matching.mate.expect("the bracket has a mate");
    assert_eq!(
        &text[mate], "(",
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
        pane.bracket.is_none(),
        "a caret that is not next to a bracket has no bracket"
    );
}

#[test]
fn the_command_that_folds_everything_folds_the_region_of_the_file() {
    let mut app = app_with_a_foldable_region("folding-all");

    assert!(app.run_named_command("editor.foldAll"));

    let pane = &app.panes[front_tab(&app.groups)];
    assert_eq!(pane.folds.len(), 1, "the function is folded");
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
fn the_name_under_the_caret_is_used_when_the_server_cannot_be_asked() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.editor_mut().load_text("let value = 1;\n");
    app.pane_mut().editor.set_carets(&[TextOffset(5)]);

    app.open_the_rename_box_at_the_caret(None);
    let rename = app
        .panels_state
        .rename_box
        .as_ref()
        .expect("the box is open");
    assert_eq!(rename.text(), "value");
    assert_eq!(rename.start(), 4);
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
    assert_eq!(
        app.editor().cursor_count(),
        2,
        "the next place has a caret too"
    );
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
fn the_word_on_the_left_of_the_caret_goes_away_with_the_control_key_and_the_backspace() {
    let mut app = app_with_body("one two");
    // The caret is behind the space that follows the first word.
    app.pane_mut().editor.set_carets(&[TextOffset(4)]);
    app.modifiers = ModifiersState::CONTROL;

    assert!(app.run_the_command_of_the_key(&named(NamedKey::Backspace)));
    assert_eq!(
        app.editor().text(),
        "two",
        "the word and the space are gone"
    );
}

#[test]
fn two_spaces_before_the_caret_are_the_ones_that_go_away() {
    let mut app = app_with_body("one  two");
    // The caret is behind the two spaces.
    app.pane_mut().editor.set_carets(&[TextOffset(5)]);
    app.modifiers = ModifiersState::CONTROL;

    // Two spaces are not a word: only the spaces are taken away, and the
    // words on both sides of them stay where they are.
    assert!(app.run_the_command_of_the_key(&named(NamedKey::Backspace)));
    assert_eq!(app.editor().text(), "onetwo", "only the spaces are gone");
}

#[test]
fn the_word_on_the_right_of_the_caret_goes_away_with_the_control_key_and_the_delete() {
    let mut app = app_with_body("one two");
    app.pane_mut().editor.set_carets(&[TextOffset(0)]);
    app.modifiers = ModifiersState::CONTROL;

    assert!(app.run_the_command_of_the_key(&named(NamedKey::Delete)));
    assert_eq!(app.editor().text(), " two", "the word is gone");
}

#[test]
fn every_place_of_the_word_is_picked_at_once() {
    let mut app = app_with_body("one two one two one");
    app.pane_mut().editor.set_carets(&[TextOffset(5)]);
    app.modifiers = ModifiersState::CONTROL;

    // Ctrl+F2: the word under the caret is picked everywhere it is, and
    // the change that is typed afterwards reaches all of those places.
    assert!(app.run_the_command_of_the_key(&named(NamedKey::F2)));
    let buffer = app.editor().buffer();
    let places: Vec<_> = app
        .editor()
        .selections()
        .iter()
        .map(|selection| selection.range(buffer))
        .collect();
    assert_eq!(places.len(), 2, "the word is in two places");
    assert_eq!(places[0], TextOffset(4)..TextOffset(7));
    assert_eq!(places[1], TextOffset(12)..TextOffset(15));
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
    assert!(
        !app.panes[0].is_dirty(),
        "putting the caret back is not an edit"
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
    app.editor_mut()
        .undo()
        .expect("the change can be taken back");
    assert_eq!(
        app.editor().text(),
        "hello world\n",
        "the whole change went back with one undo"
    );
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
    let index = app
        .tabs_state
        .tabs
        .index_of(file)
        .expect("the dirty tab remains open");
    assert!(app.panes[index].is_dirty());
    assert!(matches!(
        app.panels_state.prompt,
        Some(Prompt::ChangedOnDisk { .. })
    ));
    assert_eq!(fs::read_to_string(path).unwrap(), "different on disk");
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
fn a_file_that_is_dragged_with_the_copy_key_held_is_copied() {
    let root =
        std::path::absolute(scratch_dir("explorer-drag-copy")).expect("the path is absolute");
    fs::create_dir_all(root.join("dest")).expect("the folder is there");
    fs::write(root.join("note.txt"), "note\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.open_project_folder(&root));

    let panel = app
        .window_layout(Size::new(1280.0, 800.0))
        .sidebar_content();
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

    assert!(
        root.join("note.txt").is_file(),
        "the file is still where it was"
    );
    assert!(
        root.join("dest").join("note.txt").is_file(),
        "the file is copied into the folder"
    );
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

    assert!(
        app.agent_state.agent_panel_open,
        "the panel of the agent opens itself"
    );
    let material = the_material(&app);
    assert_eq!(material.len(), 1, "the question carries one piece");
    assert_eq!(material[0].kind, mobius_context::PieceKind::Material);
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
fn the_paste_of_the_clipboard_goes_into_the_find_bar_and_not_into_the_document() {
    let mut app = app_with_find("one two");
    let before = app.editor().text().to_owned();

    // Ctrl+V is the key of the paste command of the editor, and the command
    // would put the text into the document behind the bar. The bar has the
    // keyboard while it is open, so it is asked first.
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.the_key_is_the_paste_of_the_clipboard(&character("v")));
    assert!(
        app.the_find_bar_takes_the_key_first(&character("v")),
        "the bar is asked before the command"
    );
    assert!(
        app.handle_find_bar_key(&character("v"), None),
        "the bar takes the key"
    );
    assert_eq!(
        app.editor().text(),
        before,
        "the document behind the bar is not written into"
    );
}

#[test]
fn enter_in_the_field_of_the_replacement_replaces_the_match_that_is_current() {
    let mut app = app_with_find("one two");

    // The bar writes what is searched for.
    app.handle_find_bar_key(&character("t"), Some("t"));
    app.handle_find_bar_key(&character("w"), Some("w"));
    app.handle_find_bar_key(&character("o"), Some("o"));
    // Tab moves to the field that says what replaces what was found.
    app.handle_find_bar_key(&named(NamedKey::Tab), None);
    app.handle_find_bar_key(&character("x"), Some("x"));
    // Enter replaces the match that is current.
    app.handle_find_bar_key(&named(NamedKey::Enter), None);

    assert_eq!(app.editor().text(), "one x");
    assert_eq!(
        app.find.as_ref().expect("the bar is open").query(),
        "two",
        "the text that was searched for is not touched"
    );
}
