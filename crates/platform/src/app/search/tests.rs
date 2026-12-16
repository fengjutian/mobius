use super::*;

#[test]
fn the_picker_lists_the_files_of_the_project() {
    let mut app = app_with_a_folder("quick-open-app-list");
    app.open_quick_open();
    let panel = app
        .search_state
        .quick_open
        .as_ref()
        .expect("the picker is open");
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

    let panel = app
        .search_state
        .quick_open
        .as_ref()
        .expect("the picker is open");
    assert_eq!(panel.mode(), quick_open::Mode::Commands);
    assert!(
        !panel.is_empty(),
        "the commands of the editor are listed in the picker"
    );
}

#[test]
fn clicking_a_row_of_the_picker_opens_that_file() {
    let mut app = app_with_a_folder("quick-open-app-click");
    app.open_quick_open();
    let size = Size::new(1280.0, 800.0);
    let viewport = Rect::new(0.0, 0.0, size.width, size.height);
    let layout = app.window_layout(size);
    let body = layout
        .columns
        .get(app.groups.active())
        .map(|column| column.body)
        .expect("the column has a body");
    let panel = app
        .search_state
        .quick_open
        .as_ref()
        .expect("the picker is open");
    let rect = quick_open::panel_bounds(viewport, body, panel);
    // The first row, under the text that is written in.
    let point = Point {
        x: rect.origin.x + 20.0,
        y: rect.origin.y + 52.0,
    };

    app.press_quick_open(point, size);

    assert!(
        app.search_state.quick_open.is_none(),
        "the picker is closed"
    );
    assert_eq!(
        app.editor().text(),
        "alpha\n",
        "the file of the first row is open"
    );
}

#[test]
fn a_click_away_from_the_picker_closes_it_without_touching_the_document() {
    let mut app = app_with_a_folder("quick-open-app-outside");
    app.open_quick_open();
    let size = Size::new(1280.0, 800.0);

    app.press_quick_open(Point { x: 4.0, y: 4.0 }, size);

    assert!(
        app.search_state.quick_open.is_none(),
        "the picker is closed"
    );
    assert_eq!(
        app.editor().text(),
        "",
        "the click did not go into the text"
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

#[test]
fn closing_the_find_bar_restores_agent_input_focus() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.agent_state.agent_input_focused = true;

    app.open_find(false);
    assert!(!app.agent_state.agent_input_focused);
    assert!(app.handle_find_bar_key::<&str>(&Key::Named(NamedKey::Escape), None));

    assert!(app.agent_state.agent_input_focused);
    assert_eq!(app.the_keyboard(), Keyboard::AgentInput);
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
fn the_find_bar_selects_all_and_replaces_the_query() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_find(false);
    app.handle_find_bar_key(&character("c"), Some("c"));
    app.handle_find_bar_key(&character("a"), Some("a"));
    app.handle_find_bar_key(&character("t"), Some("t"));

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.handle_find_bar_key(&character("a"), None));
    app.modifiers = ModifiersState::empty();
    assert!(app.handle_find_bar_key(&character("d"), Some("d")));

    assert_eq!(app.find.as_ref().expect("the bar is open").query(), "d");
}

#[test]
fn escape_closes_the_find_bar() {
    let mut app = app_with_find("one two one");
    assert!(app.handle_find_bar_key(&named(NamedKey::Escape), None));
    assert!(app.find.is_none());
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
fn the_search_key_opens_the_panel() {
    let app = app_with_search("search-key-opens");
    assert!(
        app.search_state.search.is_some(),
        "the panel of the search is open"
    );
    assert_eq!(
        app.layout_state.sidebar.selected(),
        Some(&Section::Builtin(Activity::Search)),
        "search lives in the side bar"
    );
}

#[test]
fn search_results_are_grouped_by_file() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let path = PathBuf::from("src/main.rs");
    app.layout_state.sidebar.section = Section::Builtin(Activity::Search);
    app.search_state.search_hits = vec![
        mobius_workspace::search::SearchHit {
            path: path.clone(),
            line: 3,
            text: "first needle".to_owned(),
            end_line: None,
            score: None,
        },
        mobius_workspace::search::SearchHit {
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
fn reference_answers_become_clickable_search_results() {
    let first = PathBuf::from("C:/project/src/one.rs");
    let second = PathBuf::from("C:/project/src/two.rs");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.language_state.navigation_request = Some(NavigationRequest::References);

    app.receive_navigation_answer(
        mobius_lsp::PlaceQuery::References,
        Ok(vec![
            mobius_lsp::protocol::Location {
                uri: mobius_lsp::protocol::file_uri(&first),
                range: mobius_lsp::protocol::Range {
                    start: mobius_lsp::protocol::Position::new(2, 1),
                    end: mobius_lsp::protocol::Position::new(2, 4),
                },
            },
            mobius_lsp::protocol::Location {
                uri: mobius_lsp::protocol::file_uri(&second),
                range: mobius_lsp::protocol::Range {
                    start: mobius_lsp::protocol::Position::new(7, 0),
                    end: mobius_lsp::protocol::Position::new(7, 3),
                },
            },
        ]),
    );

    assert_eq!(app.search_state.search_hits.len(), 2);
    assert_eq!(app.search_state.search_hits[0].line, 3);
    assert_eq!(app.search_state.search_hits[1].line, 8);
    assert_eq!(
        app.layout_state.sidebar.section,
        Section::Builtin(Activity::Search)
    );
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
    fs::write(
        directory.join("first").join("one.txt"),
        "the needle is here\n",
    )
    .unwrap();
    fs::write(
        directory.join("second").join("two.txt"),
        "the needle is there\n",
    )
    .unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.search_state.search_needle = "needle".to_owned();
    app.open_search_panel(false);
    let panel = app
        .search_state
        .search
        .as_mut()
        .expect("the panel of the search is open");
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
    let panel = app
        .search_state
        .search
        .as_mut()
        .expect("the panel of the search is open");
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
    while app
        .search_state
        .search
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
    app.undo_the_last_change()
        .expect("the change can be taken back");
    assert_eq!(app.editor().text(), "the needle is here\n");
    app.redo_the_last_change()
        .expect("the change can be made again");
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
    while app
        .search_state
        .search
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
    let hits = app
        .search_state
        .search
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
    app.undo_the_last_change()
        .expect("the change can be taken back");
    assert_eq!(
        app.editor().text(),
        "the needle is here\nand the needle is there\n"
    );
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
    while app
        .search_state
        .search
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
    app.undo_the_last_change()
        .expect("the change can be taken back");
    assert_eq!(
        app.editor().text(),
        "the pin is here\n",
        "the change made afterwards went back first"
    );

    // The bulk edit is the newest one now: it goes back as a whole.
    app.undo_the_last_change()
        .expect("the change can be taken back");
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
    while app
        .search_state
        .search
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
    let hits = app
        .search_state
        .search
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
    let hits = app
        .search_state
        .search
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
    assert!(
        app.search_state.replace_review.is_some(),
        "the replacement is shown first"
    );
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
    while app
        .search_state
        .search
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
    assert!(
        app.status
            .as_deref()
            .is_some_and(|status| status.contains("跳过 1"))
    );
    assert_eq!(app.editor().text(), "something else\n");
}

#[test]
fn the_command_box_asks_for_a_command_and_remembers_it() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    // The box is opened by the command: the key it had, Ctrl+Shift+U, belongs
    // to the output panel now, the way it does in VS Code.
    assert!(app.run_named_command("terminal.runCommand"));
    assert!(
        app.panels_state.command_box.is_some(),
        "the box asks for a command"
    );
    app.modifiers = ModifiersState::default();

    for letter in ["c", "a", "t"] {
        app.handle_command_key(&character(letter), None);
    }
    let typed = app
        .panels_state
        .command_box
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
    assert!(app.run_named_command("terminal.runCommand"));
    app.modifiers = ModifiersState::default();
    app.handle_command_key(&named(NamedKey::ArrowUp), None);
    let typed = app
        .panels_state
        .command_box
        .as_ref()
        .expect("the box is open")
        .text()
        .to_owned();
    assert_eq!(typed, "cat");
}

#[test]
fn a_command_that_is_not_written_is_not_run() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.run_named_command("terminal.runCommand"));
    app.modifiers = ModifiersState::default();

    app.handle_command_key(&named(NamedKey::Enter), None);
    assert!(
        app.search_state.command_history.is_empty(),
        "nothing was run"
    );
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("不能是空的"), "got {status}");
}

#[test]
fn the_palette_key_opens_the_panel_of_the_commands() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.handle_palette_key(&character("p"), None));
    let palette = app
        .search_state
        .palette
        .as_ref()
        .expect("the panel is open");
    assert!(!palette.is_empty(), "the editor has commands to show");

    // The keys go to the panel while it is open.
    app.modifiers = ModifiersState::default();
    assert!(app.handle_palette_key(&character("x"), Some("x")));
    let palette = app
        .search_state
        .palette
        .as_ref()
        .expect("the panel is open");
    assert_eq!(palette.input().text(), "x");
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
    let picker = app
        .debug_state
        .launch_picker
        .as_ref()
        .expect("the picker is open");
    assert_eq!(picker.configurations().len(), 2);
    assert_eq!(
        picker
            .selected()
            .map(|configuration| configuration.name.as_str()),
        Some("one"),
        "the first configuration is picked"
    );

    // The arrows move the pick, and Enter starts the one that is picked;
    // without an adapter the editor says so, which is where it ends.
    assert!(app.handle_launch_key(&named(NamedKey::ArrowDown)));
    let picker = app
        .debug_state
        .launch_picker
        .as_ref()
        .expect("the picker is still open");
    assert_eq!(
        picker
            .selected()
            .map(|configuration| configuration.name.as_str()),
        Some("two")
    );
    assert!(app.handle_launch_key(&named(NamedKey::Enter)));
    assert!(
        app.debug_state.launch_picker.is_none(),
        "the picker is closed"
    );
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
    assert!(
        app.debug_state.launch_picker.is_none(),
        "the picker is closed"
    );
    assert!(app.debug_state.debug.is_none(), "nothing was started");
}

#[test]
fn there_is_no_text_to_replace_when_no_file_is_open() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let said = app
        .apply_the_change(
            "editor/replaceSelection",
            &serde_json::json!({ "text": "x" }),
        )
        .expect_err("there is no file open");
    assert!(said.contains("没有打开的文件"), "got {said}");
}

#[test]
fn the_reason_the_index_of_the_meaning_was_not_written_is_said_out_loud() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.search_state
        .semantic_index
        .say_the_problem(Some("语义索引没有写下来：没有地方了".to_owned()));

    app.pump_search();

    assert_eq!(
        app.status.as_deref(),
        Some("语义索引没有写下来：没有地方了"),
        "the person is told why the next run has to make the index again"
    );
}
