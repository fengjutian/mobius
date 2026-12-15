use super::*;

#[test]
fn the_line_numbers_are_the_numbers_of_the_lines_of_the_document() {
    let directory = scratch_dir("gutter");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let app = NativeApplication::new(Some(file)).expect("the application starts");

    let window = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let buffer = app.panes[0].editor.buffer();
    let mut measurer = MonospaceMeasurer::new(8.0);
    let text = mobius_ui::TextLayout::build(
        buffer,
        0,
        10,
        400.0,
        16.0,
        app.settings_state.zoom.line_height(),
        &[],
        &mut measurer,
    );
    let numbers = gutter::lines(
        buffer,
        &text.lines,
        window.column(0).expect("there is a column").gutter,
        0,
        app.settings_state.zoom.line_height(),
        &[],
    );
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
    // The setting ID is searchable in every display language.
    let page = app
        .settings_state
        .settings_page
        .as_mut()
        .expect("the page is open");
    page.type_text("editor.fontSize");
    assert_eq!(page.visible().len(), 1, "only the size is left");
    app.handle_page_key(&named(NamedKey::ArrowRight), None);
    assert!(
        (app.settings_state.zoom.font_size() - 15.0).abs() < 0.01,
        "the text is bigger, got {}",
        app.settings_state.zoom.font_size()
    );
    let size = app.panes[0].view.zoom().font_size();
    assert!(
        (size - 15.0).abs() < 0.01,
        "the text is drawn bigger, got {size}"
    );
}

#[test]
fn the_settings_page_finds_a_setting_by_its_name() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_settings();
    // The name of the setting is written in the search box of the page,
    // and the list narrows down to that one setting. The window checks
    // count on this: they do not count the rows of the list.
    app.handle_page_key(&Key::Character("e"), Some("editor.maxTokenizationFileSize"));
    let page = app
        .settings_state
        .settings_page
        .as_ref()
        .expect("the page is open");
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
    let page = app
        .settings_state
        .settings_page
        .as_mut()
        .expect("the page is open");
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
    let written =
        fs::read_to_string(directory.join("settings.json")).expect("the endpoint is written down");
    assert!(
        written.contains("ai.completionUrl"),
        "the endpoint is in the file of the settings, got {written}"
    );
    assert!(written.contains("127.0.0.1:11434"), "got {written}");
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
    let text = mobius_ui::TextLayout::build(
        buffer,
        0,
        10,
        400.0,
        app.settings_state.zoom.font_size(),
        line_height,
        &[],
        &mut measurer,
    );
    let numbers = gutter::lines(
        buffer,
        &text.lines,
        window.column(0).expect("there is a column").gutter,
        0,
        line_height,
        &[],
    );
    // The second number is one row of the text lower than the first one:
    // the numbers follow the size of the text.
    let distance = numbers[1].rect.origin.y - numbers[0].rect.origin.y;
    assert!(
        (distance - line_height).abs() < 0.01,
        "the numbers keep the rows of the text, got {distance} and {line_height}"
    );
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
fn the_spaces_at_the_end_of_a_line_are_taken_away_when_the_file_is_saved() {
    let directory = scratch_dir("trim-whitespace");
    let file = directory.join("main.rs");
    fs::write(&file, "one   \ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.settings_state.trim_trailing_whitespace = true;

    let tab = app
        .tabs_state
        .tabs
        .active()
        .map(|tab| tab.id)
        .expect("a tab is open");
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

    let tab = app
        .tabs_state
        .tabs
        .active()
        .map(|tab| tab.id)
        .expect("a tab is open");
    app.save_tab(tab);

    assert_eq!(fs::read(&file).unwrap(), b"one\r\ntwo\r\n");
    assert!(
        !app.panes[0].is_dirty(),
        "the buffer and the file are the same text"
    );
}

#[test]
fn a_file_that_mixes_its_endings_is_not_given_one() {
    let directory = scratch_dir("eol-mixed");
    let file = directory.join("main.txt");
    fs::write(&file, "one\r\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    assert!(
        app.status
            .as_deref()
            .is_some_and(|said| said.contains("两种行尾")),
        "the editor says the file mixes two endings: {:?}",
        app.status
    );
    // The person asked for CRLF, but the file is not one ending through and
    // through: rewriting it would change a line nobody touched.
    app.settings_state.eol = Eol::Crlf;

    let tab = app
        .tabs_state
        .tabs
        .active()
        .map(|tab| tab.id)
        .expect("a tab is open");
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

    let tab = app
        .tabs_state
        .tabs
        .active()
        .map(|tab| tab.id)
        .expect("a tab is open");
    app.save_tab(tab);

    assert_eq!(fs::read_to_string(&file).unwrap(), "one");
    assert_eq!(
        app.editor().text(),
        "one",
        "the screen says what the file says"
    );
}

#[test]
fn a_line_break_is_put_at_the_end_of_the_file_when_it_is_saved() {
    let directory = scratch_dir("insert-final-newline");
    let file = directory.join("main.txt");
    fs::write(&file, "one").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.settings_state.insert_final_newline = true;

    let tab = app
        .tabs_state
        .tabs
        .active()
        .map(|tab| tab.id)
        .expect("a tab is open");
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

    let tab = app
        .tabs_state
        .tabs
        .active()
        .map(|tab| tab.id)
        .expect("a tab is open");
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
fn a_text_that_the_encoding_cannot_hold_is_not_written() {
    let directory = scratch_dir("gbk-cannot-hold");
    let file = directory.join("main.txt");
    // The bytes of "你好" in GBK.
    let bytes = vec![0xC4, 0xE3, 0xBA, 0xC3];
    fs::write(&file, &bytes).unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    // GBK has no emoji, and the file is not written with one in it.
    app.editor_mut().insert("\u{1F600}").unwrap();
    let tab = app
        .tabs_state
        .tabs
        .active()
        .map(|tab| tab.id)
        .expect("a tab is open");
    app.save_tab(tab);

    assert!(
        app.status
            .as_deref()
            .is_some_and(|said| said.contains("GBK")),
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

    let tab = app
        .tabs_state
        .tabs
        .active()
        .map(|tab| tab.id)
        .expect("a tab is open");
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
        said.contains(
            app.settings_state
                .translator
                .t("status.format_inactive_tab")
        ),
        "the editor says why the file is not formatted, got {said}"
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

    assert!(
        !app.tabs_state.tabs.tabs()[0].dirty,
        "the editor wrote the file by itself"
    );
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

    assert!(
        app.tabs_state.tabs.tabs()[0].dirty,
        "the file is not written before the delay"
    );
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

    assert!(
        !app.tabs_state.tabs.tabs()[0].dirty,
        "the file was written when the focus left"
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "edited original\n",
        "the file on disk has the text of the editor"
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
    hot_exit::write(
        &other_folder,
        &other_file,
        "the work of the other project\n",
        1,
    )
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
    assert_eq!(
        one_folder,
        hot_exit::folder_for(&backups, std::slice::from_ref(&one))
    );

    let restored = app.restore_the_hot_exit();

    assert_eq!(restored, 0, "the other project's work is not put back");
    assert_eq!(
        app.editor().text(),
        "a\n",
        "the file on the disk is what is open"
    );
    assert!(
        other_folder
            .join(hot_exit::file_name_of(&other_file))
            .is_file(),
        "the other project's backup is still there"
    );
}

#[test]
fn a_saved_file_is_not_kept_anymore() {
    let directory = scratch_dir("hot-exit-saved");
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
fn the_settings_of_a_workspace_are_in_force() {
    let (_, file) =
        a_workspace_file_with_settings("workspace-settings", "{ \"editor.fontSize\": 20 }");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.settings_path =
        Some(scratch_dir("workspace-settings-user").join("settings.json"));

    app.open_file(&file);

    assert_eq!(
        app.settings_state.zoom.percent,
        20.0 / 14.0 * 100.0,
        "the workspace size is converted from pixels"
    );
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("工作区定的"), "got {said}");
    // The state line says it too: the size on the screen is not the size
    // of the user.
    let status = app.status_bar_text();
    assert!(
        status.right.contains("Workspace setting"),
        "got {}",
        status.right
    );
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
    assert_eq!(
        app.settings_state.user_zoom.percent, 100.0,
        "the size of the user did not move"
    );
}

#[test]
fn a_workspace_without_a_size_leaves_the_size_of_the_user_alone() {
    let (_, file) =
        a_workspace_file_with_settings("workspace-no-settings", "{ \"editor.tabSize\": 4 }");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.user_zoom = Zoom::of(120.0);
    app.settings_state.zoom = Zoom::of(120.0);

    app.open_file(&file);

    assert_eq!(
        app.settings_state.zoom.percent, 120.0,
        "the size of the user is in force"
    );
    assert_eq!(
        app.settings_state.settings_in_force.source,
        workspace_settings::Source::User
    );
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
    assert_eq!(
        app.settings_state.zoom.percent, 120.0,
        "the size of the user is in force"
    );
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
    app.settings_state.settings_path =
        Some(scratch_dir("workspace-fixed-user").join("settings.json"));
    app.open_file(&file);

    assert!(app.run_named_command("view.zoomIn"));

    assert_eq!(
        app.settings_state.zoom.percent,
        20.0 / 14.0 * 100.0,
        "the size of the workspace is still the one in force"
    );
    assert_eq!(
        app.settings_state.user_zoom.percent, 110.0,
        "the size of the user did change"
    );
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("工作区"), "got {said}");
    assert!(said.contains("用不上"), "got {said}");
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
    assert_eq!(
        app.settings_state.settings_in_force.source,
        workspace_settings::Source::Folder
    );
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("文件夹定的"), "got {said}");
    let status = app.status_bar_text();
    assert!(
        status.right.contains("Folder setting"),
        "got {}",
        status.right
    );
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

    let page = app
        .settings_state
        .settings_page
        .as_mut()
        .expect("the page is open");
    page.set_scope(SettingScope::Folder);
    app.reload_the_settings_page();

    let page = app
        .settings_state
        .settings_page
        .as_ref()
        .expect("the page is open");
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

    let page = app
        .settings_state
        .settings_page
        .as_mut()
        .expect("the page is open");
    page.set_scope(SettingScope::Workspace);
    app.reload_the_settings_page();

    let page = app
        .settings_state
        .settings_page
        .as_ref()
        .expect("the page is open");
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

    let path = directory
        .join("first")
        .join(".vscode")
        .join("settings.json");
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
    assert_eq!(
        app.settings_state.zoom.percent,
        20.0 / 14.0 * 100.0,
        "the workspace says what the size is"
    );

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

    assert!(
        app.session_state.open_workspace.is_none(),
        "the workspace let go"
    );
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

    assert!(
        app.session_state.open_workspace.is_some(),
        "the workspace stays"
    );
    assert_eq!(
        app.settings_state.zoom.percent,
        20.0 / 14.0 * 100.0,
        "the size of the workspace is still the one in force"
    );
}

#[test]
fn the_formatting_answer_goes_into_the_buffer() {
    let path = scratch("format.rs");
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
        range: mobius_lsp::protocol::Range {
            start: mobius_lsp::protocol::Position::new(0, 8),
            end: mobius_lsp::protocol::Position::new(0, 11),
        },
        new_text: ") {".to_owned(),
    }];

    // The answer is about a text that is not the text that is there.
    assert!(!app.apply_formatting(edits, before + 1));
    assert_eq!(
        app.editor().text(),
        "fn main( ){}\n",
        "the text is untouched"
    );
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

    assert!(
        !app.settings_state.format_on_type,
        "the editor does not ask the server"
    );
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
    let tab = app
        .tabs_state
        .tabs
        .active()
        .map(|tab| tab.id)
        .expect("there is a tab");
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
        range: mobius_lsp::protocol::Range {
            start: mobius_lsp::protocol::Position::new(0, 8),
            end: mobius_lsp::protocol::Position::new(0, 11),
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
    app.settings_state.settings_path =
        Some(scratch_dir("settings-limit-at-once").join("settings.json"));
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.handle_page_key(&character(","), None));

    app.modifiers = ModifiersState::default();
    // The setting ID is searchable in every display language.
    let page = app
        .settings_state
        .settings_page
        .as_mut()
        .expect("the page is open");
    page.type_text("editor.maxTokenizationFileSize");
    assert_eq!(page.visible().len(), 1, "only the limit is left");
    assert!(app.handle_page_key(&named(NamedKey::ArrowRight), None));

    assert_eq!(
        app.panes[front_tab(&app.groups)].policy.max_bytes,
        1_100_000,
        "the new limit is in force at once"
    );
}

#[test]
fn a_setting_that_cannot_be_written_is_rolled_back_on_the_page() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let previously_loaded = app
        .settings_state
        .user_settings
        .get(settings::MAX_BYTES)
        .cloned();
    let directory = scratch_dir("settings-write-rollback");
    app.settings_state.settings_path = Some(directory);
    app.open_settings();
    let page = app.settings_state.settings_page.as_mut().unwrap();
    let before = page.value_of(settings::MAX_BYTES).unwrap();
    assert!(page.set_value(settings::MAX_BYTES, &SettingValue::Number(2_000_000.0)));

    app.put_the_setting(settings::MAX_BYTES, &SettingValue::Number(2_000_000.0));

    assert_eq!(
        app.settings_state
            .settings_page
            .as_ref()
            .unwrap()
            .value_of(settings::MAX_BYTES),
        Some(before)
    );
    assert_eq!(
        app.settings_state
            .user_settings
            .get(settings::MAX_BYTES)
            .cloned(),
        previously_loaded
    );
}

#[test]
fn changing_the_chat_provider_keeps_its_model_and_base_url_coherent() {
    let (mut app, _settings) = an_editor_with_its_own_settings("provider-linked-defaults");
    app.open_settings();

    app.put_the_setting(
        agent::PROVIDER,
        &SettingValue::Text("minimax-cn".to_owned()),
    );

    assert_eq!(
        app.settings_state.user_settings.text(agent::MODEL),
        Some("MiniMax-M3")
    );
    assert_eq!(
        app.settings_state.user_settings.text(agent::BASE_URL),
        Some("")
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
    let page = app
        .settings_state
        .settings_page
        .as_ref()
        .expect("the page stays open");
    assert_eq!(page.search(), "x", "the letter is in the search box");
}

#[test]
fn the_page_of_the_keys_lists_the_commands_with_their_keys() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_shortcuts();
    let page = app
        .settings_state
        .shortcuts_page
        .as_ref()
        .expect("the page is open");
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
        app.settings_state
            .settings_page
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
    let index = app
        .settings_state
        .shortcuts_page
        .as_ref()
        .expect("the page is open")
        .rows()
        .iter()
        .position(|row| row.title.contains("格式化文档"))
        .expect("the command is listed");
    let page = app
        .settings_state
        .shortcuts_page
        .as_mut()
        .expect("the page is open");
    for _ in 0..index {
        page.move_selection(1);
    }
    // Enter waits for the new key.
    app.handle_page_key(&named(NamedKey::Enter), None);
    assert!(
        app.settings_state
            .shortcuts_page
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
        app.commands
            .by_key(&pressed)
            .map(|command| command.id.as_str()),
        Some("editor.format"),
        "the command has the new key"
    );
    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("Ctrl+Alt+K"), "got {said}");
    assert!(
        !app.settings_state
            .shortcuts_page
            .as_ref()
            .expect("the page is open")
            .recording(),
        "the page has its answer"
    );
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
        next.commands
            .by_key(&pressed)
            .map(|command| command.id.as_str()),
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
        app.commands
            .by_key(&pressed)
            .map(|command| command.id.as_str()),
        Some("editor.format"),
        "the command has the new key"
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
    let page = app
        .settings_state
        .settings_page
        .as_ref()
        .expect("the page is open");
    let setting = page.setting("one.check").expect("the setting is there");
    assert_eq!(setting.category, settings::EXTENSIONS);
}
#[test]
fn the_extensions_section_lists_what_is_installed() {
    let (directory, _) = a_project_with_an_extension("extensions-view");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.extensions_state.extension_store_path = Some(directory.join("extensions.json"));
    app.load_extensions_from(vec![extensions::project_folder(&directory)]);

    assert_eq!(app.extensions_state.extensions.len(), 1);
    assert!(
        app.extensions_state.extensions[0].enabled,
        "an extension is on by default"
    );

    app.layout_state.sidebar.section = Section::Builtin(activity_bar::Activity::Extensions);
    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 600.0));
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0].title,
        app.settings_state.translator.t("command.extension.market")
    );
    assert_eq!(rows[1].title, "One");
    assert!(rows[1].detail.contains("1.0.0"), "got {}", rows[1].detail);
    assert!(rows[1].detail.contains("开着"), "got {}", rows[1].detail);
}

// ---- The secrets of the person.

#[test]
fn the_paste_key_goes_into_the_api_key_field() {
    let _guard = the_clipboard_of_the_machine();
    clipboard::set_text("sk-pasted-from-clipboard\r\n").expect("the clipboard accepts the key");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_settings();
    let page = app
        .settings_state
        .settings_page
        .as_mut()
        .expect("the settings page is open");
    page.type_text(agent::DEEPSEEK_KEY);
    page.select(0);
    assert!(page.begin_editing(), "the API key field owns the keyboard");

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.handle_page_key(&character("v"), None));

    let page = app.settings_state.settings_page.as_ref().unwrap();
    assert_eq!(page.the_text_being_written(), "sk-pasted-from-clipboard");
    assert_eq!(
        app.editor().text(),
        "",
        "the document does not receive the key"
    );
}

#[test]
fn saving_agent_configuration_clears_the_previous_configuration_error() {
    let (mut app, _settings) = an_editor_with_its_own_settings("agent-error-refresh");
    app.agent_state.agent_error =
        Some("请在设置 → 用户 → AI 中填写 ACP 启动命令和启动参数。".to_owned());

    app.put_the_setting(agent::COMMAND, &SettingValue::Text("node".to_owned()));

    assert_eq!(app.agent_state.agent_error, None);
}

#[test]
fn a_secret_is_kept_and_the_value_is_never_in_the_clear() {
    let (mut app, settings) = an_editor_with_its_own_settings("secrets-keep");
    app.agent_state.agent_error = Some("请填写对应供应商的 API Key。".to_owned());

    app.put_a_secret("github.token", "ghp_abcdefghijklmnop");

    assert_eq!(
        app.settings_state.secrets.get("github.token"),
        Some("ghp_abcdefghijklmnop"),
        "the secret is in the store"
    );
    assert!(
        app.settings_state.secrets.has("github.token"),
        "the secret is in the store"
    );
    // The store is next to the settings of the person.
    let file = settings
        .parent()
        .expect("the settings are in a folder")
        .join(mobius_workspace::secrets::THE_FILE);
    assert!(file.exists(), "the store is written down");
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        !text.contains("ghp_abcdefghijklmnop"),
        "the value is in the clear"
    );
    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("记下了"), "got {said}");
}

#[test]
fn saving_a_provider_key_clears_the_previous_missing_key_error() {
    let (mut app, _settings) = an_editor_with_its_own_settings("provider-key-error-refresh");
    app.agent_state.agent_error = Some("请填写对应供应商的 API Key。".to_owned());

    app.put_a_secret(agent::DEEPSEEK_KEY, "sk-secret");

    assert_eq!(app.agent_state.agent_error, None);
}

#[test]
fn the_value_of_a_secret_is_hidden_on_the_way_out() {
    let (mut app, _directory) = an_editor_with_its_own_settings("secrets-mask");
    app.put_a_secret("github.token", "ghp_abcdefghijklmnop");

    let masked = app
        .settings_state
        .secrets
        .mask("the token is ghp_abcdefghijklmnop");

    assert!(!masked.contains("ghp_abcdefghijklmnop"), "got {masked}");
    assert!(masked.contains("{github.token}"), "got {masked}");
}

#[test]
fn an_empty_value_takes_the_secret_out() {
    let (mut app, _directory) = an_editor_with_its_own_settings("secrets-remove");
    app.put_a_secret("github.token", "ghp_abcdefghijklmnop");

    app.put_a_secret("github.token", "");

    assert!(
        !app.settings_state.secrets.has("github.token"),
        "the secret is gone"
    );
    let said = app.status.clone().expect("the editor says what it did");
    assert!(said.contains("拿掉了"), "got {said}");
}

#[test]
fn the_secrets_are_on_the_page_of_the_settings_and_their_values_are_not() {
    let (mut app, _directory) = an_editor_with_its_own_settings("secrets-page");
    app.put_a_secret("github.token", "ghp_abcdefghijklmnop");

    app.open_settings();

    let page = app
        .settings_state
        .settings_page
        .as_ref()
        .expect("the page is open");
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
    assert_eq!(
        limits.cpu_budget, 1000,
        "the budget is the one of the person"
    );
    assert_eq!(
        limits.memory_bytes,
        8 * 1024 * 1024,
        "the memory is the one of the person"
    );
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
