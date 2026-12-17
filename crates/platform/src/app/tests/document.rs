use super::*;

#[test]
fn opens_a_file_into_the_buffer() {
    let path = scratch("open.txt");
    fs::write(&path, "line one\nline two\n").unwrap();

    let app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    assert_eq!(app.editor().text(), "line one\nline two\n");
    assert_eq!(app.editor().caret().0, 0);
}

#[test]
fn the_status_line_names_the_open_file() {
    let path = scratch("status.txt");
    fs::write(&path, "x\n").unwrap();
    let app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    assert!(app.status_line().contains(&path.display().to_string()));
}

#[test]
fn the_status_line_names_the_language_of_the_file() {
    // The languages that came with the migration: the status bar says which
    // language the file is in, and it is the name a person reads.
    for (name, text, language) in [
        ("style.css", "body { color: red; }\n", "CSS"),
        ("run.sh", "echo hi\n", "Shell"),
        ("Cargo.toml", "title = \"a\"\n", "TOML"),
        ("pom.xml", "<project/>\n", "XML"),
        ("main.rs", "fn main() {}\n", "Rust"),
    ] {
        let path = scratch(name);
        fs::write(&path, text).unwrap();
        let app = NativeApplication::new(Some(path)).expect("the application starts");
        assert_eq!(
            app.language_of_the_open_file(),
            language,
            "the language of {name} is named in the status bar"
        );
    }
}

#[test]
fn an_application_without_a_file_starts_on_an_empty_document() {
    let app = NativeApplication::new(None).expect("the application starts");
    assert_eq!(app.editor().text(), "");
    assert!(app.status_line().contains("untitled"));
}

#[test]
fn the_body_never_scrolls_past_the_end_of_the_document() {
    let mut app = app_with_body("one\ntwo\n");
    app.scroll_body_by_wheel(-100.0, 2);
    assert_eq!(app.view().view.first_line, 1);
    app.scroll_body_by_wheel(-100.0, 10);
    assert_eq!(app.view().view.first_line, 0);
}

#[test]
fn an_empty_document_gives_the_gutter_space_back_to_the_body() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let size = Size::new(1280.0, 800.0);
    let empty = *app.window_layout(size).column(0).unwrap();
    assert_eq!(empty.gutter.size.width, 0.0);
    assert_eq!(
        empty.body.origin.x,
        empty.gutter.origin.x + layout::BODY_INSET
    );

    app.editor_mut().load_text("text");
    let populated = *app.window_layout(size).column(0).unwrap();
    assert_eq!(populated.gutter.size.width, layout::GUTTER_WIDTH);
    assert_eq!(populated.body.max_x(), empty.body.max_x());

    app.editor_mut().load_text("");
    assert_eq!(*app.window_layout(size).column(0).unwrap(), empty);
}

#[test]
fn a_line_is_moved_by_the_command_of_the_editor() {
    let mut app = app_with_body("one\ntwo\n");
    app.editor_mut().select_range(TextOffset(0), TextOffset(0));
    assert!(app.run_named_command("editor.moveLineDown"));
    assert_eq!(app.editor().text(), "two\none\n");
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
    assert!(
        app.panels_state.save_as_box.is_some(),
        "the box asks for the path"
    );

    // The path is written into the box, and the box writes the file.
    app.panels_state
        .save_as_box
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
    app.panels_state
        .save_as_box
        .as_mut()
        .expect("the box is open")
        .set_text(&other.display().to_string());
    assert!(app.handle_save_as_box_key(&named(NamedKey::Enter), None));
    assert_eq!(fs::read_to_string(&other).unwrap(), "keep me\n");
    assert!(
        app.status
            .as_deref()
            .is_some_and(|said| said.contains("另存为失败"))
    );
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
fn the_on_type_answer_goes_into_the_buffer() {
    let path = scratch("on-type.rs");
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

    assert!(
        app.apply_on_type_formatting(edits, before),
        "the text changed"
    );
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
        app.commands
            .by_key(&pressed)
            .map(|command| command.id.as_str()),
        Some("editor.find"),
        "the rest of the file is applied"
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
    assert_eq!(
        text, "goodbye world\n",
        "the file on the disk has the new text"
    );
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
    assert_eq!(
        app.editor().text(),
        "hello world\n",
        "the text did not change"
    );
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
    app.pane_mut()
        .editor
        .select_range(TextOffset(0), TextOffset(5));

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

    let panel = app
        .window_layout(Size::new(1280.0, 800.0))
        .sidebar_content();
    let names: Vec<String> = app
        .sidebar_rows(panel)
        .into_iter()
        .map(|row| row.title)
        .collect();
    assert_eq!(
        names,
        vec!["src".to_owned(), "main.rs".to_owned()],
        "the tree shows the file that matches and the folder it is in"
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
fn the_modal_names_the_box_that_is_open() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert_eq!(app.the_modal(), Modal::None, "no box is open at the start");
    // The page of the settings is a page, not a box: it does not take the
    // keys away from the text.
    app.open_settings();
    assert_eq!(app.the_modal(), Modal::None, "the page is not a box");
    // The palette is a box: it takes every key.
    app.open_palette();
    assert_eq!(
        app.the_modal(),
        Modal::Palette,
        "the palette has the keyboard"
    );
    assert!(app.a_modal_is_open(), "a box is open");
    assert_eq!(
        app.the_keyboard(),
        Keyboard::Modal(Modal::Palette),
        "the keyboard is in the box"
    );
}

#[test]
fn the_files_that_were_opened_lately_are_listed() {
    let path = scratch("recent-file.txt");
    fs::write(&path, "one\n").unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.open_file(&path));

    assert!(app.run_named_command("file.openRecent"));
    let list = app
        .panels_state
        .list_box
        .as_ref()
        .expect("the list of the recent files is open");
    assert_eq!(list.items().len(), 1);
    assert!(
        list.items()[0].title.contains("recent-file.txt"),
        "got {list:?}"
    );

    // The file that is picked is opened.
    app.handle_list_box_key(&named(NamedKey::Enter));
    assert_eq!(app.editor().text(), "one\n");
}
