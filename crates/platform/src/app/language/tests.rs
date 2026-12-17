use super::*;

/// A problem the server found, in the words of the protocol.
///
/// The place is a line and two columns in it, the way the server says it.
fn a_problem(line: u32, from: u32, to: u32) -> mobius_lsp::protocol::Diagnostic {
    mobius_lsp::protocol::Diagnostic {
        range: mobius_lsp::protocol::Range {
            start: mobius_lsp::protocol::Position::new(line, from),
            end: mobius_lsp::protocol::Position::new(line, to),
        },
        severity: Some(mobius_lsp::protocol::DiagnosticSeverity::Error),
        message: "这里不对".to_owned(),
        source: None,
        code: None,
        tags: None,
        related_information: None,
    }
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
fn a_definition_answer_opens_its_file_at_the_reported_line() {
    let root = scratch_dir("definition-navigation");
    let path = root.join("definition.rs");
    fs::write(&path, "one\ntwo\nthree\n").expect("the definition file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.language_state.navigation_request = Some(NavigationRequest::Definition);

    app.receive_navigation_answer(
        mobius_lsp::PlaceQuery::Definition,
        Ok(vec![mobius_lsp::protocol::Location {
            uri: mobius_lsp::protocol::file_uri(&path),
            range: mobius_lsp::protocol::Range {
                start: mobius_lsp::protocol::Position::new(1, 0),
                end: mobius_lsp::protocol::Position::new(1, 3),
            },
        }]),
    );

    assert_eq!(
        app.panes[front_tab(&app.groups)]
            .document
            .as_ref()
            .unwrap()
            .path(),
        path
    );
    assert_eq!(app.caret_position().0, 2);
}

#[test]
fn the_panel_of_the_symbols_shows_only_the_symbols_that_match_the_name() {
    let mut app = app_with_symbols("symbol-app-filter");
    wait_for_the_symbols(&mut app);
    {
        let panel = app
            .search_state
            .symbol_panel
            .as_ref()
            .expect("the panel is open");
        assert_eq!(
            panel.shown().len(),
            2,
            "the two symbols of the file are there"
        );
    }
    for letter in ["s", "e", "c", "o", "n", "d"] {
        assert!(app.handle_symbol_panel_key(&character(letter), Some(letter)));
    }
    let panel = app
        .search_state
        .symbol_panel
        .as_ref()
        .expect("the panel is open");
    assert_eq!(
        panel.shown().len(),
        1,
        "only the symbol whose name has the text in it is left"
    );
    assert_eq!(
        panel.shown()[0].name,
        "second",
        "the symbol that is left is the one that matches"
    );
}

#[test]
fn a_name_that_is_written_before_the_index_comes_keeps_the_symbols() {
    let mut app = app_with_symbols("symbol-app-filter-late");
    for letter in ["s", "e", "c", "o", "n", "d"] {
        assert!(app.handle_symbol_panel_key(&character(letter), Some(letter)));
    }
    wait_for_the_symbols(&mut app);
    let panel = app
        .search_state
        .symbol_panel
        .as_ref()
        .expect("the panel is open");
    assert_eq!(
        panel.shown().len(),
        1,
        "the index that comes later does not take the symbols away"
    );
    assert_eq!(
        panel.shown()[0].name,
        "second",
        "the symbol that is left is the one that matches"
    );
}

#[test]
fn the_symbol_key_opens_the_panel() {
    let app = app_with_symbols("symbol-app-key");
    assert!(
        app.search_state.symbol_panel.is_some(),
        "the panel of the symbols is open"
    );
}

#[test]
fn the_command_of_the_symbols_opens_the_panel() {
    let directory = scratch_project("symbol-app-command");
    let file = directory.join("main.rs");
    fs::write(&file, "fn first() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.run_named_command("workspace.gotoSymbol");
    assert!(
        app.search_state.symbol_panel.is_some(),
        "the panel of the symbols is open"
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

#[test]
fn the_row_above_the_text_says_which_symbol_the_caret_is_in() {
    let directory = scratch_project("crumbs-of-the-symbols");
    let file = directory.join("main.rs");
    fs::write(&file, "mod a {\n    fn run() {\n    }\n}\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    let range = |start: u32, end: u32| mobius_lsp::protocol::Range {
        start: mobius_lsp::protocol::Position::new(start, 0),
        end: mobius_lsp::protocol::Position::new(end, 0),
    };
    let run = mobius_lsp::protocol::DocumentSymbol {
        name: "run".to_owned(),
        detail: None,
        kind: mobius_lsp::protocol::SymbolKind::Function,
        range: range(1, 2),
        selection_range: range(1, 1),
        children: Vec::new(),
    };
    let module = mobius_lsp::protocol::DocumentSymbol {
        name: "a".to_owned(),
        detail: None,
        kind: mobius_lsp::protocol::SymbolKind::Module,
        range: range(0, 3),
        selection_range: range(0, 0),
        children: vec![run],
    };
    app.language_state.outline_request = Some(OutlineRequest {
        uri: mobius_lsp::protocol::file_uri(&file),
        tab: Some(active_tab(&app)),
        panel: false,
    });
    assert!(app.receive_the_document_symbols(Ok(vec![module])));

    // The symbols are in the pane, and the row says where the caret is: the
    // caret is on the first line, which is inside the module and outside the
    // function.
    let labels: Vec<String> = app.panes[0]
        .crumbs
        .iter()
        .map(|crumb| crumb.label.clone())
        .collect();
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
fn the_symbols_of_the_document_are_the_outline() {
    let directory = scratch_project("outline-of-the-document");
    let file = directory.join("main.rs");
    fs::write(&file, "fn first() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.language_state.outline_request = Some(OutlineRequest {
        uri: mobius_lsp::protocol::file_uri(&file),
        tab: None,
        panel: true,
    });

    let inner = mobius_lsp::protocol::DocumentSymbol {
        name: "inner".to_owned(),
        detail: None,
        kind: mobius_lsp::protocol::SymbolKind::Variable,
        range: the_first_line(),
        selection_range: the_first_line(),
        children: Vec::new(),
    };
    let outer = mobius_lsp::protocol::DocumentSymbol {
        name: "first".to_owned(),
        detail: None,
        kind: mobius_lsp::protocol::SymbolKind::Function,
        range: the_first_line(),
        selection_range: the_first_line(),
        children: vec![inner],
    };
    assert!(app.receive_the_document_symbols(Ok(vec![outer])));

    let panel = app
        .search_state
        .symbol_panel
        .as_ref()
        .expect("the outline is open");
    let shown = panel.shown();
    assert_eq!(shown.len(), 2, "the symbol and the one inside it");
    assert_eq!(shown[0].name, "first");
    assert_eq!(shown[0].depth, 0);
    assert_eq!(shown[1].name, "inner");
    assert_eq!(
        shown[1].depth, 1,
        "the inner symbol is inside the other one"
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
    let uri = mobius_lsp::protocol::file_uri(&file);
    app.language_state.highlight_request = Some((uri, 4..9));

    let answer = Ok(vec![mobius_lsp::protocol::DocumentHighlight {
        range: mobius_lsp::protocol::Range {
            start: mobius_lsp::protocol::Position::new(0, 4),
            end: mobius_lsp::protocol::Position::new(0, 9),
        },
        kind: Some(mobius_lsp::protocol::DocumentHighlightKind::Text),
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

    let answer = Ok(vec![mobius_lsp::protocol::SymbolInformation {
        name: "first".to_owned(),
        kind: mobius_lsp::protocol::SymbolKind::Function,
        location: mobius_lsp::protocol::Location {
            uri: mobius_lsp::protocol::file_uri(&file),
            range: the_first_line(),
        },
        container_name: None,
    }]);
    assert!(app.receive_the_workspace_symbols(answer));

    let panel = app
        .search_state
        .symbol_panel
        .as_ref()
        .expect("the panel is open");
    let shown = panel.shown();
    assert_eq!(shown.len(), 1, "the symbol the server found");
    assert_eq!(shown[0].name, "first");
    assert_eq!(shown[0].line, 1);
}

#[test]
fn the_symbols_of_a_workspace_are_all_in_the_panel() {
    let (directory, file) = a_workspace_file("symbol-in-a-workspace");
    fs::write(directory.join("first").join("one.rs"), "fn from_one() {}\n").unwrap();
    fs::write(
        directory.join("second").join("two.rs"),
        "fn from_two() {}\n",
    )
    .unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.run_named_command("workspace.gotoSymbol");
    wait_for_the_symbols(&mut app);
    let panel = app
        .search_state
        .symbol_panel
        .as_ref()
        .expect("the panel is open");
    let names: Vec<&str> = panel
        .shown()
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert!(
        names.contains(&"from_one"),
        "the first root is in it: {names:?}"
    );
    assert!(
        names.contains(&"from_two"),
        "the second root is in it: {names:?}"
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
fn a_file_without_a_server_is_not_asked_to_format_on_type() {
    let path = scratch("on-type-no-server.rs");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    app.panes[0].document_uri = Some(mobius_lsp::protocol::file_uri(&path));

    app.format_on_type("}");
    assert!(app.status.is_none(), "the editor must not ask anybody");
    assert!(
        app.language_state.on_type_formatting.is_none(),
        "no request may be on its way"
    );
    assert_eq!(
        app.editor().text(),
        "fn main() {}\n",
        "the text is untouched"
    );
}

#[test]
fn a_server_that_cannot_format_on_type_is_not_asked_again() {
    let path = scratch("on-type-off.rs");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    app.panes[0].document_uri = Some(mobius_lsp::protocol::file_uri(&path));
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
fn the_file_the_server_says_is_the_file_that_is_open() {
    // A server says a Windows path in the spelling of the web: the
    // drive letter is small and its colon is written as %3A. The file is
    // the same file all the same, and the editor has to know it: a file
    // that is not recognized as open is written to the disk behind the
    // back of the person who is editing it.
    let path = scratch("rename-spelling.rs");
    fs::write(&path, "fn main() {}\n").unwrap();

    let app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let uri = mobius_lsp::protocol::file_uri(&path);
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
    let uri = mobius_lsp::protocol::file_uri(&path);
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
    let uri = mobius_lsp::protocol::file_uri(&path);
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
    let uri = mobius_lsp::protocol::file_uri(&path);
    app.panes[0].document_uri = Some(uri.clone());
    let before = app.editor().version();

    let request = RenameRequest {
        uri: uri.clone(),
        version: before,
        new_name: "run".to_owned(),
        old_name: "main".to_owned(),
    };
    app.apply_rename(rename_edit(&uri, "run"), &request);
    assert!(
        app.language_state.rename_preview.is_some(),
        "the renaming waits"
    );

    app.handle_rename_preview_key(&named(NamedKey::Escape));
    assert!(
        app.language_state.rename_preview.is_none(),
        "the renaming is over"
    );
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
    assert!(
        app.language_state.rename_preview.is_some(),
        "the renaming still waits"
    );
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
fn the_reason_the_server_could_not_be_asked_is_said() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.editor_mut().load_text("let value = 1;\n");
    app.pane_mut().editor.set_carets(&[TextOffset(5)]);

    // The editor is doing this by itself, and the reason why is said.
    app.open_the_rename_box_at_the_caret(Some("问服务器失败；按本地判断"));
    assert!(
        app.panels_state.rename_box.is_some(),
        "the box is still open"
    );
    let said = app.status.clone().expect("the editor said something");
    assert!(said.contains("问服务器失败"), "got {said}");
    assert!(said.contains("回车确认"), "got {said}");
}

#[test]
fn a_rename_answer_for_another_text_is_not_put_in() {
    let path = scratch("rename-stale.txt");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let uri = mobius_lsp::protocol::file_uri(&path);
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
    let main_uri = mobius_lsp::protocol::file_uri(&main);
    let other_uri = mobius_lsp::protocol::file_uri(&other);
    app.panes[0].document_uri = Some(main_uri.clone());
    let before = app.editor().version();

    // The renaming reaches the file that is open and the file that is
    // not open in the editor.
    let mut edit = rename_edit(&main_uri, "run");
    edit.changes
        .insert(other_uri.clone(), edit.changes[&main_uri].clone());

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
    let uri = mobius_lsp::protocol::file_uri(&path);
    app.panes[0].document_uri = Some(uri.clone());
    let before = app.editor().version();

    // The place of the edit is not in the file.
    let mut changes = std::collections::BTreeMap::new();
    changes.insert(
        uri.clone(),
        vec![TextEdit {
            range: mobius_lsp::protocol::Range {
                start: mobius_lsp::protocol::Position::new(9, 0),
                end: mobius_lsp::protocol::Position::new(9, 4),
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

#[test]
fn the_edits_of_a_code_action_go_into_the_buffer() {
    let path = scratch("action.txt");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    let uri = mobius_lsp::protocol::file_uri(&path);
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
fn the_edits_of_a_code_action_go_into_the_file_they_were_asked_about() {
    let directory = scratch_dir("action-target");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "fn main() {}\n").unwrap();
    fs::write(&second, "fn other() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    let first_uri = mobius_lsp::protocol::file_uri(&first);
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
fn the_code_of_a_file_the_project_keeps_out_is_not_sent_to_a_remote_completion() {
    let directory = scratch_dir("completion-kept-out");
    std::fs::create_dir_all(directory.join(".git")).unwrap();
    std::fs::write(directory.join(".gitignore"), "notes.md\n").unwrap();
    let file = directory.join("notes.md");
    std::fs::write(&file, "the first line\n").unwrap();

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let remote = mobius_inference::Router::of(vec![mobius_inference::Route::remote(
        mobius_inference::Task::Completion,
        "https://api.example.com",
        "gpt",
    )]);
    assert!(
        !app.the_completion_may_leave_with(&remote),
        "the code around the caret stays here"
    );

    let local = mobius_inference::Router::of(vec![mobius_inference::Route::local(
        mobius_inference::Task::Completion,
        "http://127.0.0.1:1234",
        "qwen",
    )]);
    assert!(
        app.the_completion_may_leave_with(&local),
        "the model is on this machine, so the code may go"
    );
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
    // Shift+Alt+I puts a caret at the end of every line: that is the key
    // VS Code gives it.
    app.modifiers = ModifiersState::SHIFT | ModifiersState::ALT;
    assert_eq!(
        app.command_of_the_key(&character("i")),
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
    // The keys of the debugger: F5 goes on, F10 goes over, F11 goes in.
    app.modifiers = ModifiersState::default();
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F5)),
        Some("debug.start".to_owned())
    );
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F10)),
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
    // F8 goes to the next problem, the way it does in VS Code.
    app.modifiers = ModifiersState::default();
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F8)),
        Some("editor.nextProblem".to_owned())
    );
    app.modifiers = ModifiersState::SHIFT;
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F8)),
        Some("editor.previousProblem".to_owned())
    );
}

#[test]
fn a_file_without_problems_has_no_next_problem() {
    let path = scratch("problems-none.rs");
    fs::write(&path, "fn main() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");

    assert!(
        !app.goto_the_next_problem(),
        "there is no problem to jump to"
    );
    let said = app.status.clone().expect("the editor said something");
    assert!(
        said.contains("没有下一个问题"),
        "the editor has to say that there is no problem to jump to, got {said}"
    );
    assert!(
        !app.goto_the_previous_problem(),
        "there is no problem to jump to"
    );
    let said = app.status.clone().expect("the editor said something");
    assert!(
        said.contains("没有上一个问题"),
        "the editor has to say that there is no problem to jump to, got {said}"
    );
}

#[test]
fn the_next_problem_is_the_one_the_server_said_about() {
    let path = scratch("problems-next.rs");
    fs::write(&path, "fn first() {}\nfn second() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    let uri = app.uri_of_the_open_file().expect("the file has an address");
    // The server says that the second line is wrong.
    app.language_state
        .diagnostics
        .insert(uri, vec![a_problem(1, 3, 9)]);

    assert!(
        app.goto_the_next_problem(),
        "the problem is there to jump to"
    );

    // The range of the problem is the one that is picked: the text the
    // server talked about is the text that is selected.
    let selection = app.editor().selection().range(app.editor().buffer());
    let picked = app.editor().buffer().slice(selection.clone());
    assert_eq!(
        picked, "second",
        "the part the server talked about is selected"
    );
    let caret = app.editor().caret().0;
    assert!(
        caret >= selection.start.0 && caret <= selection.end.0,
        "the caret is on the problem, got {caret}"
    );
    let said = app.status.clone().expect("the editor said something");
    assert!(
        said.contains("第 2 行"),
        "the editor says which line it jumped to, got {said}"
    );
}

#[test]
fn the_previous_problem_is_the_one_before_the_caret() {
    let path = scratch("problems-previous.rs");
    fs::write(&path, "fn first() {}\nfn second() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    let uri = app.uri_of_the_open_file().expect("the file has an address");
    app.language_state
        .diagnostics
        .insert(uri, vec![a_problem(0, 3, 8), a_problem(1, 3, 9)]);
    // The caret is at the end of the file: the problem before it is the one
    // on the second line.
    let end = app.editor().buffer().len().0;
    app.editor_mut().set_carets(&[TextOffset(end)]);

    assert!(
        app.goto_the_previous_problem(),
        "there is a problem before the caret"
    );
    let selection = app.editor().selection().range(app.editor().buffer());
    let picked = app.editor().buffer().slice(selection.clone());
    assert_eq!(
        picked, "second",
        "the problem before the caret is the one on the second line"
    );

    // The one before that is the problem on the first line: the way back is
    // the way back.
    assert!(
        app.goto_the_previous_problem(),
        "there is a problem before that one too"
    );
    let selection = app.editor().selection().range(app.editor().buffer());
    let picked = app.editor().buffer().slice(selection.clone());
    assert_eq!(picked, "first", "the way back goes to the earlier problem");
}

#[test]
fn the_quick_fix_and_the_refactoring_are_asked_for_apart() {
    use crate::app_language::TheKindOfAction;

    // The list that goes into the request is the list of the kinds: the
    // quick fix asks for the quick fixes only, and the refactoring for the
    // refactorings only.
    assert_eq!(
        TheKindOfAction::QuickFix.the_kinds(),
        &["quickfix"][..],
        "the quick fix asks for the quick fixes only"
    );
    assert_eq!(
        TheKindOfAction::Refactor.the_kinds(),
        &["refactor"][..],
        "the refactoring asks for the refactorings only"
    );
    assert_ne!(
        TheKindOfAction::QuickFix.the_kinds(),
        TheKindOfAction::Refactor.the_kinds(),
        "the two keys of VS Code ask two different questions"
    );
    assert_eq!(
        TheKindOfAction::Everything.the_kinds(),
        &THE_KINDS[..],
        "the question that is not split asks for everything"
    );

    // The two keys say which one of them they are, even when there is no
    // server to ask: the person has to know what did not work.
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.request_the_quick_fix();
    let said = app.status.clone().expect("the editor said something");
    assert!(said.contains("快速修复"), "got {said}");
    app.request_the_refactor();
    let said = app.status.clone().expect("the editor said something");
    assert!(said.contains("重构"), "got {said}");
}

/// An application with a file of that language open.
fn app_with_a_file_of_that_language(name: &str, file_name: &str, text: &str) -> NativeApplication {
    let directory = scratch_dir(name);
    let file = directory.join(file_name);
    fs::write(&file, text).expect("the file is written");
    NativeApplication::new(Some(file)).expect("the application starts")
}

#[test]
fn the_tab_key_puts_a_snippet_into_the_document() {
    // The word that was typed is the prefix of a snippet, and the tab key
    // puts the snippet into the document. This is what VS Code does.
    let mut app = app_with_a_file_of_that_language("snippet-of-the-tab-key", "main.js", "for");
    app.editor_mut().set_carets(&[TextOffset(3)]);

    assert!(app.handle_lsp_key(&named(NamedKey::Tab)));

    let text = app.editor().text();
    assert!(
        text.contains("for (let index = 0"),
        "the snippet of the for loop is in the document, got {text}"
    );
    assert!(
        app.language_state.snippet.is_some(),
        "the places of the snippet are there to be filled in"
    );
}

#[test]
fn the_tab_key_leaves_the_document_alone_when_the_word_is_not_a_prefix() {
    // The word is not the prefix of a snippet, so the tab key is the
    // indentation and nothing else.
    let mut app = app_with_a_file_of_that_language("snippet-of-a-word", "main.js", "before");
    app.editor_mut().set_carets(&[TextOffset(6)]);

    assert!(!app.handle_lsp_key(&named(NamedKey::Tab)));

    assert_eq!(app.editor().text(), "before");
    assert!(app.language_state.snippet.is_none());
}

#[test]
fn the_snippets_that_come_with_the_editor_are_in_the_list_of_the_completions() {
    let app = app_with_a_file_of_that_language("snippets-in-the-list", "main.js", "for");

    let items = app.the_snippet_items();

    let item = items
        .iter()
        .find(|item| item.label == "for")
        .expect("the snippet of the for loop is on offer");
    assert_eq!(item.insert_text_format, Some(2), "it is a snippet");
    assert_eq!(item.detail.as_deref(), Some("For Loop"));
}

#[test]
fn a_language_without_snippets_has_none_in_the_list() {
    // Rust has no snippets of its own: the ones of VS Code are in the
    // market, and the editor does not have them.
    let app = app_with_a_file_of_that_language("snippets-of-rust", "main.rs", "fn main() {}");

    assert!(app.the_snippet_items().is_empty());
}

#[test]
fn the_command_of_the_snippets_lists_the_template_of_a_file() {
    // The HTML document of VS Code is a template of a whole file: it has no
    // prefix, so it never comes out of the list of completions. The command
    // that inserts a snippet is where it is.
    let mut app = app_with_a_file_of_that_language("snippet-command", "page.html", "");

    assert!(app.run_named_command("editor.action.insertSnippet"));

    let popup = app
        .language_state
        .completion
        .as_ref()
        .expect("the list of the snippets is open");
    assert!(
        popup
            .items()
            .iter()
            .any(|item| item.label == "html doc"),
        "the template of the HTML document is in the list"
    );
}
