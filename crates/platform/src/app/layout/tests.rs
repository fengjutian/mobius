use super::*;

#[test]
fn english_sidebar_localizes_titles_actions_and_empty_rows() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.translator = crate::i18n::Translator::new(crate::i18n::Locale::EnUs);
    let panel = Rect::new(48.0, 28.0, 320.0, 500.0);
    for (activity, title, action, row) in [
        (
            Activity::Search,
            "Search",
            "Refresh Search",
            "Open Folder to Search",
        ),
        (
            Activity::Extensions,
            "Extensions",
            "Marketplace",
            "Browse Extension Marketplace…",
        ),
    ] {
        app.layout_state.sidebar.section = Section::Builtin(activity);
        assert_eq!(app.sidebar_title(), title);
        assert_eq!(app.the_actions_of_the_title_bar()[0].title, action);
        assert_eq!(app.sidebar_rows(panel)[0].title, row);
    }
    app.layout_state.sidebar.section = Section::Builtin(Activity::Debug);
    assert_eq!(app.sidebar_title(), "Run and Debug");
    assert!(app.the_actions_of_the_title_bar().is_empty());
    let rows = app.sidebar_rows(panel);
    assert_eq!(rows[0].title, "Run");
    assert_eq!(rows[2].title, "Run and Debug");
}

#[test]
fn workbench_focus_follows_the_keyboard_between_editor_and_explorer() {
    let mut app = app_with_search("workbench-focus");
    app.search_state.search = None;
    let layout = app.window_layout(Size {
        width: 1200.0,
        height: 800.0,
    });
    assert!(layout.sidebar.size.width > 0.0);
    assert_eq!(
        app.workbench_focus_bounds(&layout),
        Some(layout.columns[0].tab_bar)
    );

    app.explorer_state.explorer_focus = true;
    assert_eq!(app.workbench_focus_bounds(&layout), Some(layout.sidebar));

    app.open_quick_open();
    assert!(app.workbench_focus_bounds(&layout).is_none());
    assert!(app.handle_quick_open_key::<&str>(&Key::Named(NamedKey::Escape), None));
    assert_eq!(app.workbench_focus_bounds(&layout), Some(layout.sidebar));
    app.window_focused = false;
    assert!(app.workbench_focus_bounds(&layout).is_none());
}

#[test]
fn the_side_bar_of_the_search_leaves_room_for_the_boxes() {
    let mut app = app_with_search("search-boxes");
    let content = Rect::new(0.0, 28.0, 220.0, 600.0);
    assert!(app.sidebar_rows(content).is_empty());
    app.search_state
        .search
        .as_mut()
        .unwrap()
        .type_text("needle");
    let rows = app.sidebar_rows(content);
    assert!(!rows.is_empty(), "the side bar has something in it");
    // The box the text is looked for in stands at the top of the side bar,
    // and the places that were found are the rows under it.
    let room = app
        .search_state
        .search
        .as_ref()
        .map(search::sidebar_boxes_height)
        .unwrap_or(0.0);
    assert!(room > 0.0, "the search has a box");
    assert!(
        rows[0].rect.origin.y >= content.origin.y + room,
        "the first row is under the box"
    );
}

#[test]
fn the_side_bar_of_the_search_has_a_box_for_the_replacement() {
    let mut app = app_with_search("search-replace");
    // The panel replaces as well as finds.
    assert!(app.run_named_command("search.replaceInFiles"));
    let panel = app
        .search_state
        .search
        .as_ref()
        .expect("the panel of the search is open");
    assert!(panel.is_replacing());
    let room = search::sidebar_boxes_height(panel);
    assert!(room > 40.0, "there are two boxes");

    let content = Rect::new(0.0, 28.0, 220.0, 600.0);
    app.press_the_side_bar(
        Point {
            x: 32.0,
            y: content.origin.y + 50.0,
        },
        content,
        &[],
    );
    assert_eq!(
        app.search_state.search.as_ref().unwrap().focus(),
        search::SearchFocus::Replace
    );
    app.press_the_side_bar(
        Point {
            x: 50.0,
            y: content.origin.y + 14.0,
        },
        content,
        &[],
    );
    app.search_state
        .search
        .as_mut()
        .unwrap()
        .type_text("needle");
    let rows = app.sidebar_rows(content);
    assert!(
        rows[0].rect.origin.y >= content.origin.y + room,
        "the first row is under both boxes"
    );
}

#[test]
fn the_menu_of_the_bar_opens_and_holds_the_commands_of_the_editor() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_app_menu(0);
    let menu = app
        .tabs_state
        .app_menu
        .as_ref()
        .expect("the menu of the file is open");
    assert_eq!(menu.index(), 0);
    assert!(
        menu.items()
            .iter()
            .any(|item| item.command == Some("workbench.save")),
        "saving is in the file menu"
    );
    assert!(
        app.search_state.palette.is_none(),
        "the menu is not the panel of the commands"
    );
}

#[test]
fn clicking_a_thing_of_the_menu_runs_the_command_of_that_thing() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let viewport = Rect::new(0.0, 0.0, 1280.0, 800.0);

    // The thing that runs the command palette is looked up in the menu:
    // the menu grows a thing above it now and then, and the palette is
    // not always the first thing of the view menu.
    app.open_app_menu(3);
    let menu = app
        .tabs_state
        .app_menu
        .as_ref()
        .expect("the menu of the view is open")
        .clone();
    let palette = menu
        .items()
        .iter()
        .position(|item| item.command == Some("workbench.commandPalette"))
        .expect("the palette is in the view menu");
    let point = the_place_of_the_thing(&menu, &layout, viewport, palette)
        .expect("the thing that runs the palette is under a point");

    app.press_app_menu(point, &layout, viewport);

    assert!(app.tabs_state.app_menu.is_none(), "the menu is closed");
    assert!(
        app.search_state.palette.is_some(),
        "the command palette is open"
    );
}

#[test]
fn a_click_that_is_not_on_the_menu_closes_it() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let viewport = Rect::new(0.0, 0.0, 1280.0, 800.0);

    app.open_app_menu(0);
    let point = Point { x: 640.0, y: 400.0 };
    app.press_app_menu(point, &layout, viewport);

    assert!(app.tabs_state.app_menu.is_none(), "the menu is closed");
}

#[test]
fn clicking_the_title_of_the_menu_that_is_open_closes_it() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_app_menu(0);
    assert!(app.tabs_state.app_menu.is_some());
    app.open_app_menu(0);
    assert!(app.tabs_state.app_menu.is_none(), "the menu is closed");
}

#[test]
fn the_escape_key_closes_the_menu_of_the_bar() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_app_menu(0);
    assert!(app.handle_app_menu_key(&named(NamedKey::Escape)));
    assert!(app.tabs_state.app_menu.is_none(), "the menu is closed");
}

#[test]
fn the_keys_walk_through_the_menu_of_the_bar() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_app_menu(1);
    let first = app
        .tabs_state
        .app_menu
        .as_ref()
        .expect("the menu is open")
        .selected();
    assert!(app.handle_app_menu_key(&named(NamedKey::ArrowDown)));
    let second = app
        .tabs_state
        .app_menu
        .as_ref()
        .expect("the menu is open")
        .selected();
    assert_ne!(first, second, "the pick moved");
    assert!(app.handle_app_menu_key(&named(NamedKey::ArrowUp)));
    assert_eq!(
        app.tabs_state
            .app_menu
            .as_ref()
            .expect("the menu is open")
            .selected(),
        first,
        "the pick came back"
    );
}

#[test]
fn clicking_an_activity_picks_the_section_of_the_side_bar() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());

    // The second activity is the search.
    let point = Point {
        x: 24.0,
        y: layout.activity_bar.origin.y + 60.0,
    };
    app.press_activity_bar(point, &layout);
    assert_eq!(
        app.layout_state.sidebar.section,
        Section::Builtin(Activity::Search)
    );
    assert!(app.layout_state.sidebar.is_open(), "the side bar is shown");
    assert!(app.handle_search_key(&Key::Character("n"), Some("n")));
    assert_eq!(app.search_state.search.as_ref().unwrap().needle(), "n");
}

#[test]
fn picking_the_same_activity_again_hides_the_side_bar() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());

    // The search is not the section that is on screen: picking it shows
    // it.
    let point = Point {
        x: 24.0,
        y: layout.activity_bar.origin.y + 60.0,
    };
    app.press_activity_bar(point, &layout);
    assert!(app.layout_state.sidebar.is_open());
    // Picking it again hides the side bar.
    app.press_activity_bar(point, &layout);
    assert!(
        !app.layout_state.sidebar.is_open(),
        "the side bar is hidden"
    );
}

#[test]
fn the_tab_key_walks_through_the_places_of_a_snippet() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.editor_mut().insert("abcdefgh").unwrap();
    // The places of a snippet, and the place where the caret ends up when
    // there is nothing left to fill in.
    app.language_state.snippet = Some(
        completion::SnippetSession::new(vec![
            completion::SnippetPlaceholder {
                index: 1,
                start: 0,
                end: 3,
            },
            completion::SnippetPlaceholder {
                index: 2,
                start: 5,
                end: 8,
            },
            completion::SnippetPlaceholder {
                index: 0,
                start: 8,
                end: 8,
            },
        ])
        .expect("a snippet with places in it has a session"),
    );

    // The tab key goes to the next place, and the place is picked.
    assert!(app.handle_snippet_key(&named(NamedKey::Tab)));
    assert_eq!(
        app.editor().selection_ranges(),
        [TextOffset(5)..TextOffset(8)]
    );
    // The shift+tab key goes back to the one before it.
    app.modifiers = ModifiersState::SHIFT;
    assert!(app.handle_snippet_key(&named(NamedKey::Tab)));
    assert_eq!(
        app.editor().selection_ranges(),
        [TextOffset(0)..TextOffset(3)]
    );
}

#[test]
fn the_tab_key_at_the_end_of_a_snippet_finishes_it() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.editor_mut().insert("abcdefgh").unwrap();
    app.language_state.snippet = Some(
        completion::SnippetSession::new(vec![
            completion::SnippetPlaceholder {
                index: 1,
                start: 0,
                end: 3,
            },
            completion::SnippetPlaceholder {
                index: 0,
                start: 8,
                end: 8,
            },
        ])
        .expect("a snippet with places in it has a session"),
    );

    // The tab key goes to the place where the caret ends up, and the
    // snippet is done.
    assert!(app.handle_snippet_key(&named(NamedKey::Tab)));
    assert_eq!(
        app.editor().selection_ranges(),
        [TextOffset(8)..TextOffset(8)]
    );
    assert!(
        app.language_state.snippet.is_none(),
        "the snippet is finished"
    );
    // The tab key does not belong to the snippet any more.
    assert!(!app.handle_snippet_key(&named(NamedKey::Tab)));
}

#[test]
fn the_tab_key_does_nothing_when_there_is_no_snippet() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(!app.handle_snippet_key(&named(NamedKey::Tab)));
}

#[test]
fn leaving_search_from_the_activity_bar_releases_the_keyboard() {
    let mut app = app_with_search("search-activity-bar");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let files = Point {
        x: 24.0,
        y: layout.activity_bar.origin.y + 20.0,
    };

    app.press_activity_bar(files, &layout);

    assert_eq!(
        app.layout_state.sidebar.selected(),
        Some(&Section::Builtin(Activity::Files))
    );
    assert!(app.search_state.search.is_none());
    assert!(!app.handle_search_key(&character("x"), Some("x")));
}

#[test]
fn what_is_typed_does_not_go_into_the_document_while_the_activity_bar_has_the_keyboard() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("e")));
    app.modifiers = ModifiersState::default();

    // The activity bar eats the key: the document does not see it.
    assert!(app.handle_activity_key(&character("x")));
    assert_eq!(app.panes[front_tab(&app.groups)].editor.text(), "");
}

#[test]
fn the_side_bar_can_be_hidden_and_shown_again() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("b")));
    assert!(
        !app.layout_state.sidebar.is_open(),
        "the side bar is hidden"
    );
    assert!(app.run_the_command_of_the_key(&character("b")));
    assert!(app.layout_state.sidebar.is_open(), "the side bar is shown");
}

#[test]
fn the_status_bar_says_where_the_caret_is() {
    let directory = scratch_dir("status-bar");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    let status = app.status_bar_text();
    assert!(status.right.contains("Ln 1, Col 1"), "got {}", status.right);
    assert!(
        status.right.contains("Rust"),
        "the language is on the bar: got {}",
        status.right
    );
    // The state of the buffer is what the developer panel is for: a
    // status bar that says "Buffer v0 · IME READY" is a debug screen.
    assert!(!status.middle.contains("Buffer v"), "got {}", status.middle);
    // The name of the file is on the window, not in the status bar: the
    // path is long and pushed everything else out.
    assert!(
        app.window_title().ends_with("main.rs — Möbius Editor"),
        "got {}",
        app.window_title()
    );

    // The caret moves down: the status bar says so.
    app.panes[0].editor.set_carets(&[TextOffset(4)]);
    let status = app.status_bar_text();
    assert!(status.right.contains("Ln 2, Col 1"), "got {}", status.right);
}

#[test]
fn the_path_of_the_file_that_is_open_is_said_above_the_text() {
    let project = scratch_project("breadcrumbs");
    let folder = project.join("src");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("main.rs");
    fs::write(&file, "one\ntwo\n").unwrap();
    let app = NativeApplication::new(Some(file)).expect("the application starts");

    let labels: Vec<&str> = app.panes[0]
        .crumbs
        .iter()
        .map(|crumb| crumb.label.as_str())
        .collect();
    assert_eq!(labels.last(), Some(&"main.rs"), "got {labels:?}");
    assert!(labels.contains(&"src"), "got {labels:?}");
    assert!(
        labels.contains(&"breadcrumbs"),
        "the project is in the path, got {labels:?}"
    );
}

#[test]
fn clicking_the_file_of_the_path_says_that_it_is_open() {
    let project = scratch_project("breadcrumbs-file");
    let file = project.join("main.rs");
    fs::write(&file, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());

    let mut measurer = MonospaceMeasurer::new(8.0);
    let strip = breadcrumbs::strip(
        layout.column(0).expect("there is a column").breadcrumbs,
        &app.panes[0].crumbs,
        &mut measurer,
    );
    let last = strip.crumbs.last().expect("the file is in the path");
    let place = last.rect;
    app.go_to_the_place_of_the_path(
        &strip,
        Point {
            x: place.origin.x + 1.0,
            y: place.origin.y + 4.0,
        },
    );

    assert!(
        app.status
            .as_deref()
            .is_some_and(|status| status.contains("已经在这个文件里")),
        "got {:?}",
        app.status
    );
}

#[test]
fn the_path_of_the_file_in_front_is_the_one_that_is_shown() {
    let project = scratch_project("breadcrumbs-tabs");
    let first = project.join("first.rs");
    let second = project.join("second.rs");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();
    let mut app = NativeApplication::new(Some(first)).expect("the application starts");
    app.open_file(&second);

    // The path belongs to the file, so the file that is in front has its
    // own path above the text.
    let front = front_tab(&app.groups);
    let labels: Vec<&str> = app.panes[front]
        .crumbs
        .iter()
        .map(|crumb| crumb.label.as_str())
        .collect();
    assert_eq!(labels.last(), Some(&"second.rs"), "got {labels:?}");
}

#[test]
fn clicking_the_map_jumps_to_that_part_of_the_file() {
    let directory = scratch_dir("minimap");
    let file = directory.join("main.rs");
    let text = (0..200)
        .map(|index| format!("line {index}\n"))
        .collect::<String>();
    fs::write(&file, text).unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let column = layout.column(0).expect("there is a column");

    let minimap = column.minimap.expect("a wide column has a map");
    let pane = &mut app.panes[0];
    let geometry = pane.view.minimap(pane.editor.buffer()).geometry(minimap);
    let point = Point {
        x: minimap.origin.x + 10.0,
        y: minimap.origin.y + geometry.height / 2.0,
    };
    app.press_minimap(point, 0, &layout);
    let first = app.panes[0].view.view.first_line;
    assert!(
        first > 50 && first < 150,
        "the view is in the middle of the file, got {first}"
    );

    // The same press that jumped to the middle remains a drag: the pointer
    // does not need to be released and pressed again on the viewport.
    app.drag_minimap(point.y + 10.0 * geometry.line_height, &layout);
    while app.animate_minimap_drag() {}
    assert_eq!(app.panes[0].view.view.first_line, first + 10);

    let grab = Point {
        x: point.x,
        y: minimap.origin.y + (first + 11) as f32 * geometry.line_height,
    };
    app.press_minimap(grab, 0, &layout);
    let first = first + 10;
    assert_eq!(app.panes[0].view.view.first_line, first);

    app.drag_minimap(grab.y + geometry.line_height / 2.0, &layout);
    while app.animate_minimap_drag() {}
    assert_eq!(app.panes[0].view.view.first_line, first);
    assert_eq!(
        app.panes[0].view.view.scroll_y,
        app.panes[0].view.zoom().line_height() / 2.0
    );

    app.drag_minimap(grab.y + 20.0 * geometry.line_height, &layout);
    while app.animate_minimap_drag() {}
    assert_eq!(app.panes[0].view.view.first_line, first + 20);
    app.drag_minimap(minimap.origin.y - 100.0, &layout);
    while app.animate_minimap_drag() {}
    assert_eq!(app.panes[0].view.view.first_line, 0);
}

#[test]
fn the_map_is_built_again_when_the_text_changed() {
    let directory = scratch_dir("minimap-version");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    let pane = &mut app.panes[0];
    assert_eq!(pane.view.minimap(pane.editor.buffer()).len(), 3);
    // The text changed: the map is built again, and it knows the new
    // line.
    pane.editor.insert("\nfour").expect("the text goes in");
    assert_eq!(pane.view.minimap(pane.editor.buffer()).len(), 4);
}

#[test]
fn the_tab_key_puts_one_step_of_the_indentation_in() {
    let mut app = app_with_body("one");
    app.indent_the_lines();
    assert_eq!(app.editor().text(), "    one");
}

#[test]
fn the_shift_tab_key_takes_one_step_of_the_indentation_away() {
    let mut app = app_with_body("    one\n");
    app.editor_mut().select_range(TextOffset(0), TextOffset(4));
    app.outdent_the_lines();
    assert_eq!(app.editor().text(), "one\n");
}

#[test]
fn the_window_asks_about_the_files_that_have_changes_in_them() {
    let directory = scratch_dir("close-window");
    let file = directory.join("main.rs");
    fs::write(&file, "one\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.editor_mut().insert("two").expect("the text is written");
    app.sync_dirty_flags();

    // The window asks, and it does not go while the question stands.
    app.tabs_state.closing_the_window = true;
    app.ask_about_the_next_dirty_file();
    assert!(
        app.panels_state.prompt.is_some(),
        "the window asks before it goes"
    );
    assert!(!app.tabs_state.close_the_window_is_wanted);

    // An answer that is not one of the two keeps the window open.
    app.handle_prompt_key(&character("x"));
    assert!(!app.tabs_state.closing_the_window, "the window stays");
    assert!(!app.tabs_state.close_the_window_is_wanted);

    // Answering "not now" about the changes lets the window go.
    app.tabs_state.closing_the_window = true;
    app.ask_about_the_next_dirty_file();
    app.handle_prompt_key(&character("d"));
    assert!(
        app.tabs_state.close_the_window_is_wanted,
        "the window may go"
    );
}

#[test]
fn a_file_in_gbk_opens_and_is_written_back_the_same_way() {
    let directory = scratch_dir("gbk-file");
    let file = directory.join("main.txt");
    // The bytes of "你好，世界" in GBK, and the newline after it.
    let bytes = vec![
        0xC4, 0xE3, 0xBA, 0xC3, 0xA3, 0xAC, 0xCA, 0xC0, 0xBD, 0xE7, 0x0A,
    ];
    fs::write(&file, &bytes).unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    assert_eq!(
        app.editor().text(),
        "你好，世界\n",
        "the bytes say what they say"
    );

    let tab = app
        .tabs_state
        .tabs
        .active()
        .map(|tab| tab.id)
        .expect("a tab is open");
    app.save_tab(tab);
    assert_eq!(
        fs::read(&file).unwrap(),
        bytes,
        "the file is written back in the encoding it was read in"
    );
}

#[test]
fn the_status_bar_says_the_encoding_of_the_file() {
    let directory = scratch_dir("gbk-status");
    let file = directory.join("main.txt");
    // The bytes of "你好" in GBK.
    fs::write(&file, [0xC4, 0xE3, 0xBA, 0xC3]).unwrap();

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let right = app.status_bar_text().right;
    assert!(
        right.contains("GBK"),
        "the status bar says which encoding the file is in, got {right}"
    );
}

#[test]
fn an_open_folder_can_be_searched_and_replaced_from_an_untitled_tab() {
    let mut app = app_with_a_folder("search-from-untitled");
    assert!(app.panes[front_tab(&app.groups)].document.is_none());
    assert!(app.run_named_command("search.findInFiles"));
    assert!(app.search_state.search.is_some());
    assert!(app.run_named_command("search.replaceInFiles"));
    assert!(app.search_state.search.as_ref().unwrap().is_replacing());
}

#[test]
fn text_typed_for_search_is_shown_in_the_side_bar() {
    let mut app = app_with_search("search-typed");
    for letter in "needle".chars() {
        let text = letter.to_string();
        app.handle_search_key(&character(&text), Some(&text));
    }

    let rows = app.sidebar_rows(Rect::new(0.0, 28.0, 220.0, 600.0));
    assert!(rows[0].title.contains("needle"), "got {}", rows[0].title);
}

#[test]
fn the_tab_key_takes_the_suggestion_of_the_model() {
    let path = scratch("inline.txt");
    fs::write(&path, "let value = \n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    app.inline = inline::Inline::with_backend(Some(std::sync::Arc::new(TheModel {
        answer: "42;".to_owned(),
    })));
    // The caret stands at the end of the line.
    app.editor_mut().set_carets(&[TextOffset(12)]);
    let tab = front_tab(&app.groups);
    app.inline.note_the_change(tab);
    // The question goes out when the hands have been still.
    std::thread::sleep(inline::DEBOUNCE + Duration::from_millis(10));
    for _ in 0..400 {
        app.pump_inline();
        if app.inline.suggestion().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        app.inline.suggestion().is_some(),
        "the model answered and the answer is on offer"
    );

    assert!(app.handle_lsp_key(&named(NamedKey::Tab)));
    assert_eq!(app.editor().text(), "let value = 42;\n");
}

#[test]
fn the_file_on_disk_can_be_compared_with_the_buffer() {
    let path = scratch("compare.txt");
    fs::write(&path, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    app.editor_mut().load_text("one\nTWO\n");
    let tab = app
        .tabs_state
        .tabs
        .active()
        .map(|tab| tab.id)
        .expect("a tab is open");

    // The file changed on disk, and the question is asked.
    app.panels_state.prompt = Some(Prompt::ChangedOnDisk {
        tab,
        removed: false,
    });
    assert!(app.handle_prompt_key(&character("c")));
    let comparison = app
        .panels_state
        .compare
        .as_ref()
        .expect("the two versions are put next to each other");
    assert_eq!(comparison.rows.len(), 2);
    assert_eq!(compare::how_many_changed(&comparison.rows), 1);
}

#[test]
fn the_buffer_can_be_written_to_another_file_when_the_file_changed_on_disk() {
    let path = scratch("save-as-conflict.txt");
    let other = scratch("save-as-conflict-target.txt");
    let _ = fs::remove_file(&other);
    fs::write(&path, "one\n").unwrap();
    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    app.editor_mut().load_text("two\n");
    let tab = app
        .tabs_state
        .tabs
        .active()
        .map(|tab| tab.id)
        .expect("a tab is open");

    // The file changed on disk, and the answer is to write the buffer
    // somewhere else.
    app.panels_state.prompt = Some(Prompt::ChangedOnDisk {
        tab,
        removed: false,
    });
    assert!(app.handle_prompt_key(&character("a")));
    assert!(
        app.panels_state.save_as_box.is_some(),
        "the box asks for the path"
    );
    app.panels_state
        .save_as_box
        .as_mut()
        .expect("the box is open")
        .set_text(&other.display().to_string());
    assert!(app.handle_save_as_box_key(&named(NamedKey::Enter), None));
    assert_eq!(fs::read_to_string(&other).unwrap(), "two\n");
    // The file on disk is left alone.
    assert_eq!(fs::read_to_string(&path).unwrap(), "one\n");
}

#[test]
fn the_escape_key_throws_the_suggestion_of_the_model_away() {
    let path = scratch("inline-escape.txt");
    fs::write(&path, "let value = \n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    app.inline = inline::Inline::with_backend(Some(std::sync::Arc::new(TheModel {
        answer: "42;".to_owned(),
    })));
    app.editor_mut().set_carets(&[TextOffset(12)]);
    let tab = front_tab(&app.groups);
    app.inline.note_the_change(tab);
    std::thread::sleep(inline::DEBOUNCE + Duration::from_millis(10));
    for _ in 0..400 {
        app.pump_inline();
        if app.inline.suggestion().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.inline.suggestion().is_some());

    assert!(app.handle_lsp_key(&named(NamedKey::Escape)));
    assert!(app.inline.suggestion().is_none());
    assert_eq!(app.editor().text(), "let value = \n");
}

#[test]
fn navigation_history_goes_back_and_forward_between_files() {
    let root = scratch_dir("navigation-history");
    let first = root.join("first.rs");
    let second = root.join("second.rs");
    fs::write(&first, "first\n").unwrap();
    fs::write(&second, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(first.clone())).expect("the first file opens");

    app.jump_to_place(
        NavigationPlace {
            path: second.clone(),
            line: 2,
        },
        true,
    );
    assert_eq!(
        app.panes[front_tab(&app.groups)]
            .document
            .as_ref()
            .unwrap()
            .path(),
        second
    );
    app.navigate_back();
    assert_eq!(
        app.panes[front_tab(&app.groups)]
            .document
            .as_ref()
            .unwrap()
            .path(),
        first
    );
    app.navigate_forward();
    assert_eq!(
        app.panes[front_tab(&app.groups)]
            .document
            .as_ref()
            .unwrap()
            .path(),
        second
    );
    assert_eq!(app.caret_position().0, 2);
}

#[test]
fn a_panel_does_not_open_over_another_one() {
    let mut app = app_with_search("search-over-another");
    // The box of the command does not open over the panel of the search.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(!app.handle_command_key(&character("p"), None));
    assert!(app.panels_state.command_box.is_none());
    // And the panel of the changes does not open over it either.
    assert!(!app.handle_git_key(&character("g"), None));
    assert!(app.git_state.git.is_none());
}

#[test]
fn the_key_of_the_first_column_goes_to_the_first_column() {
    let mut app = app_with_body("one\n");
    app.split_right();
    assert_eq!(app.groups.active(), 1, "the new column has the keyboard");

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("1")));

    assert_eq!(
        app.groups.active(),
        0,
        "the keyboard is in the first column"
    );
}

#[test]
fn the_panel_of_the_symbols_takes_the_keys_while_it_is_open() {
    let mut app = app_with_symbols("symbol-app-panel-keys");
    assert!(app.handle_symbol_panel_key(&character("s"), Some("s")));
    let panel = app
        .search_state
        .symbol_panel
        .as_ref()
        .expect("the panel is open");
    assert_eq!(panel.field().text(), "s");
}

#[test]
fn the_escape_key_closes_the_panel_of_the_symbols() {
    let mut app = app_with_symbols("symbol-app-escape");
    assert!(app.handle_symbol_panel_key(&named(NamedKey::Escape), None));
    assert!(app.search_state.symbol_panel.is_none());
}

#[test]
fn the_panel_of_the_symbols_does_not_open_without_a_file() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL;
    app.handle_symbol_panel_key(&character("t"), None);
    assert!(
        app.search_state.symbol_panel.is_none(),
        "no panel is opened"
    );
    let said = app.status.clone().unwrap_or_default();
    assert!(
        said.contains("没有打开的文件"),
        "the reason is said out loud, got {said}"
    );
}

#[test]
fn the_key_that_brings_back_a_closed_tab_is_not_the_key_of_the_symbols() {
    let mut app = app_with_file("symbol-app-panel-closed-tab");
    assert!(
        app.search_state.symbol_panel.is_none(),
        "no panel is open yet"
    );
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    let taken = app.handle_symbol_panel_key(&character("t"), None);
    assert!(
        !taken,
        "the key is left to the command that brings the tab back"
    );
    assert!(
        app.search_state.symbol_panel.is_none(),
        "no panel is opened"
    );
}

#[test]
fn a_link_of_the_document_is_followed_when_it_is_clicked_with_control() {
    let directory = scratch_project("follow-a-link");
    let file = directory.join("main.rs");
    let other = directory.join("other.rs");
    fs::write(&file, "look at other\n").unwrap();
    fs::write(&other, "fn other() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    let buffer = app.panes[0].editor.buffer();
    let start = lsp::position_of(buffer, 8);
    let end = lsp::position_of(buffer, 13);
    app.panes[0].links = vec![mobius_lsp::protocol::DocumentLink {
        range: mobius_lsp::protocol::Range { start, end },
        target: Some(mobius_lsp::protocol::file_uri(&other)),
        tooltip: None,
    }];
    app.editor_mut().set_carets(&[TextOffset(9)]);

    assert!(
        app.follow_a_link_at_the_caret(0),
        "the caret is on the link, so the link is followed"
    );
    assert!(
        app.tabs_state
            .tabs
            .tabs()
            .iter()
            .any(|tab| tab.path.as_deref() == Some(other.as_path())),
        "the file the link points at is open"
    );
}

#[test]
fn a_link_that_points_at_a_program_is_not_run() {
    let mut app = app_with_body("look at this\n");
    let buffer = app.panes[0].editor.buffer();
    let start = lsp::position_of(buffer, 8);
    let end = lsp::position_of(buffer, 12);
    app.panes[0].links = vec![mobius_lsp::protocol::DocumentLink {
        range: mobius_lsp::protocol::Range { start, end },
        target: Some("cmd://calc".to_owned()),
        tooltip: None,
    }];
    app.editor_mut().set_carets(&[TextOffset(9)]);

    assert!(app.follow_a_link_at_the_caret(0));
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("不是网页"), "got {said}");
}

#[test]
fn the_parts_the_server_says_can_be_folded_are_arrows_too() {
    let mut app = app_with_body("fn one() {\n    one();\n}\n");
    let buffer = app.panes[0].editor.buffer();
    assert!(buffer.line_count() >= 3);
    app.panes[0].server_folds = vec![(0, 2)];
    app.add_the_server_folds(0);

    assert!(
        app.panes[0]
            .foldables
            .iter()
            .any(|foldable| foldable.line == 0 && foldable.end_line == 2),
        "the region the server gave is foldable: {:?}",
        app.panes[0].foldables
    );

    // The same region twice is one region.
    app.add_the_server_folds(0);
    let count = app.panes[0]
        .foldables
        .iter()
        .filter(|foldable| foldable.line == 0 && foldable.end_line == 2)
        .count();
    assert_eq!(count, 1);
}

#[test]
fn the_selection_grows_through_the_parts_the_server_gave() {
    let mut app = app_with_body("fn one() {\n    one();\n}\n");
    let buffer = app.panes[0].editor.buffer();
    let word_start = lsp::position_of(buffer, 0);
    let word_end = lsp::position_of(buffer, 2);
    let whole_start = lsp::position_of(buffer, 0);
    let whole_end = lsp::position_of(buffer, buffer.len().0);
    let version = app.panes[0].editor.version();
    app.panes[0].selection_chain = Some((
        version,
        vec![
            mobius_lsp::protocol::Range {
                start: word_start,
                end: word_end,
            },
            mobius_lsp::protocol::Range {
                start: whole_start,
                end: whole_end,
            },
        ],
    ));
    app.editor_mut().select_range(TextOffset(0), TextOffset(1));

    app.grow_the_selection();

    let selection = app.panes[0]
        .editor
        .selection()
        .range(app.panes[0].editor.buffer());
    assert_eq!(
        (selection.start.0, selection.end.0),
        (0, 2),
        "the selection took the next part the server knows"
    );
}

#[test]
fn the_side_bar_says_how_many_times_the_breakpoint_was_hit() {
    let mut app = app_with_file("breakpoint-hit-count");
    let uri = app.uri_of_the_open_file().expect("the file has an address");
    app.toggle_breakpoint();
    app.debug_state.breakpoints.set_hit_count(&uri, 1, 3);
    app.layout_state.sidebar.section = Section::Builtin(activity_bar::Activity::Debug);

    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 600.0));
    let row = rows
        .iter()
        .find(|row| row.title.contains("第 1 行"))
        .expect("the breakpoint is in the list");
    assert!(
        row.detail.contains("命中 3 次"),
        "the count is said: {}",
        row.detail
    );
}

#[test]
fn two_windows_keep_their_own_documents() {
    let directory = scratch_dir("two-windows");
    let file = directory.join("notes.txt");
    fs::write(&file, "the text\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The first window has the document that was opened in it.
    app.front_window = Some(0);
    // A second window is made. It starts empty.
    app.windows.push(WindowEntry {
        #[cfg(windows)]
        accessibility: None,
        id: WindowId::dummy(),
        handle: None,
        renderer: None,
        title_bar_logo: None,
        invalidation: app_invalidation::PendingInvalidation::default(),
        state: WindowState::default(),
    });
    app.windows.push(WindowEntry {
        #[cfg(windows)]
        accessibility: None,
        id: WindowId::dummy(),
        handle: None,
        renderer: None,
        title_bar_logo: None,
        invalidation: app_invalidation::PendingInvalidation::default(),
        state: WindowState::default(),
    });

    // The second window comes to the front: it has nothing, and the
    // first window keeps its document.
    app.bring_the_window_to_the_front(1);
    assert!(app.panes.is_empty(), "the second window starts empty");
    assert_eq!(
        app.windows[0].state.panes.len(),
        1,
        "the first window keeps its document"
    );

    // The first window comes back: its document is there again.
    app.bring_the_window_to_the_front(0);
    assert_eq!(app.panes.len(), 1, "the first window has its document back");
    assert!(
        app.windows[1].state.panes.is_empty(),
        "the second window is still empty"
    );
}

#[test]
fn the_space_bar_goes_into_the_terminal_and_not_into_the_document() {
    let mut app = app_with_file("terminal-space");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    app.handle_terminal_key(&character("t"), None);
    app.modifiers = ModifiersState::default();

    // The window system names the space bar instead of making it a
    // character: without this the space falls through to the document,
    // and no command can have an argument.
    assert!(app.handle_terminal_key(&named(NamedKey::Space), None));
    assert_eq!(
        app.editor().text(),
        "one\ntwo\n",
        "the space did not go into the document"
    );
}

#[test]
fn opening_a_second_file_gives_a_second_tab() {
    let directory = scratch_dir("tabs");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    assert_eq!(app.tabs_state.tabs.len(), 1);

    assert!(app.open_file(&second));

    assert_eq!(
        app.tabs_state.tabs.len(),
        2,
        "the second file has its own tab"
    );
    assert_eq!(app.panes.len(), 2, "every tab has its own buffer");
    assert_eq!(
        front_tab(&app.groups),
        1,
        "the file that was opened is in front"
    );
    assert_eq!(app.editor().text(), "two\n");
    assert_eq!(
        app.tabs_state.tabs.tabs()[0].title,
        "first.txt",
        "the tab shows the name of the file"
    );
}

#[test]
fn the_next_tab_key_walks_to_the_next_tab() {
    let directory = scratch_dir("tabs-next");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    app.open_file(&second);
    assert_eq!(
        front_tab(&app.groups),
        1,
        "the file that was opened is in front"
    );

    app.modifiers = ModifiersState::CONTROL;
    // Ctrl+PageUp goes back to the tab before this one.
    assert!(app.run_the_command_of_the_key(&named(NamedKey::PageUp)));
    assert_eq!(
        front_tab(&app.groups),
        0,
        "the tab before it is in front now"
    );
    assert_eq!(
        app.editor().text(),
        "one\n",
        "the text of that tab is on screen"
    );

    // And Ctrl+PageDown goes forward to the next one.
    assert!(app.run_the_command_of_the_key(&named(NamedKey::PageDown)));
    assert_eq!(
        front_tab(&app.groups),
        1,
        "the tab after it is in front now"
    );
    assert_eq!(
        app.editor().text(),
        "two\n",
        "the text of that tab is on screen"
    );
}

#[test]
fn the_next_tab_key_stops_at_the_end_of_the_column() {
    let directory = scratch_dir("tabs-next-end");
    let first = directory.join("first.txt");
    fs::write(&first, "one\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&named(NamedKey::PageDown)));

    // VS Code does not go round to the beginning: there is no next tab.
    assert_eq!(front_tab(&app.groups), 0, "the tab stays where it is");
    let said = app.status.clone().expect("the editor says something");
    assert_eq!(said, app.settings_state.translator.t("tabs.no_next"));
}

#[test]
fn the_recent_editor_key_goes_back_to_the_file_that_was_used_before() {
    let directory = scratch_dir("tabs-recent");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    app.open_file(&second);
    assert_eq!(
        front_tab(&app.groups),
        1,
        "the file that was opened is in front"
    );

    // Ctrl+Tab is the file that was in front before this one — not the tab
    // that is written next to this one.
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&named(NamedKey::Tab)));

    assert_eq!(
        front_tab(&app.groups),
        0,
        "the file that was used before is in front"
    );
    assert_eq!(
        app.editor().text(),
        "one\n",
        "the text of that file is on screen"
    );
}

#[test]
fn the_side_bar_key_gives_the_keyboard_to_the_tree() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("0")));

    assert!(
        app.explorer_state.explorer_focus,
        "the tree of the files has the keyboard"
    );
    assert_eq!(
        app.the_keyboard(),
        Keyboard::Explorer,
        "the keyboard is in the tree"
    );
}

#[test]
fn a_file_that_is_already_open_comes_to_the_front_instead() {
    let directory = scratch_dir("tabs-same");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    app.open_file(&second);
    assert_eq!(front_tab(&app.groups), 1);

    // The first file is opened again.
    assert!(app.open_file(&first));

    assert_eq!(app.tabs_state.tabs.len(), 2, "the file is not opened twice");
    assert_eq!(app.panes.len(), 2, "and it does not get a second buffer");
    assert_eq!(
        front_tab(&app.groups),
        0,
        "the tab that was there comes to the front"
    );
}

#[test]
fn closing_a_tab_brings_another_one_to_the_front() {
    let directory = scratch_dir("tabs-close");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    app.open_file(&second);

    app.close_tab(1);

    assert_eq!(app.tabs_state.tabs.len(), 1);
    assert_eq!(app.panes.len(), 1);
    assert_eq!(front_tab(&app.groups), 0);
    assert_eq!(app.editor().text(), "one\n");
}

#[test]
fn closing_the_last_tab_leaves_an_empty_editor() {
    let directory = scratch_dir("tabs-last");
    let only = directory.join("only.txt");
    fs::write(&only, "one\n").unwrap();

    let mut app = NativeApplication::new(Some(only)).expect("the application starts");
    app.close_tab(0);

    assert_eq!(
        app.tabs_state.tabs.len(),
        1,
        "there is always a tab to type into"
    );
    assert_eq!(app.panes.len(), 1);
    assert_eq!(app.editor().text(), "");
}

#[test]
fn an_edit_marks_the_tab_as_changed() {
    let directory = scratch_dir("dirty");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();

    assert!(
        app.tabs_state.tabs.tabs()[0].dirty,
        "the tab has changes that are not on disk"
    );

    app.save_tab(active_tab(&app));
    app.sync_dirty_flags();

    assert!(
        !app.tabs_state.tabs.tabs()[0].dirty,
        "a saved tab has no changes"
    );
}

#[test]
fn a_tab_that_has_no_file_is_not_written_by_itself() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.settings_state.auto_save_mode = auto_save::Mode::AfterDelay;
    app.settings_state.auto_save_delay = Duration::from_millis(0);
    app.editor_mut().insert("written nowhere").unwrap();
    app.sync_dirty_flags();

    app.pump_auto_save();

    assert!(
        app.tabs_state.tabs.tabs()[0].dirty,
        "a tab that has no file behind it waits for the person"
    );
}

#[test]
fn only_the_edited_tab_is_marked_as_changed() {
    let directory = scratch_dir("dirty-one");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    app.open_file(&second);
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();

    assert!(
        !app.tabs_state.tabs.tabs()[0].dirty,
        "the other tab is untouched"
    );
    assert!(
        app.tabs_state.tabs.tabs()[1].dirty,
        "the tab in front is changed"
    );
}

#[test]
fn closing_a_tab_with_unsaved_changes_asks_first() {
    let directory = scratch_dir("close-ask");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();

    app.request_close(0);

    assert_eq!(
        app.panels_state.prompt,
        Some(Prompt::CloseDirty {
            tab: active_tab(&app)
        }),
        "the window has to ask before the work is thrown away"
    );
    assert_eq!(app.tabs_state.tabs.len(), 1, "the tab is still there");
}

#[test]
fn a_tab_without_changes_is_closed_without_a_question() {
    let directory = scratch_dir("close-quiet");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.request_close(0);

    assert!(app.panels_state.prompt.is_none(), "nothing to ask about");
    assert_eq!(
        app.tabs_state.tabs.len(),
        1,
        "an empty editor takes its place"
    );
}

#[test]
fn throwing_the_changes_away_closes_the_tab_and_leaves_the_file_alone() {
    let directory = scratch_dir("close-discard");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();
    app.request_close(0);

    assert!(app.handle_prompt_key(&character("d")));

    assert!(app.panels_state.prompt.is_none());
    assert_eq!(app.tabs_state.tabs.len(), 1, "the tab was closed");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "original\n",
        "the file on disk is untouched"
    );
}

#[test]
fn saving_the_changes_closes_the_tab_and_writes_the_file() {
    let directory = scratch_dir("close-save");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    app.editor_mut().insert("edited ").unwrap();
    app.sync_dirty_flags();
    app.request_close(0);

    assert!(app.handle_prompt_key(&character("s")));

    assert!(app.panels_state.prompt.is_none());
    assert_eq!(app.tabs_state.tabs.len(), 1, "the tab was closed");
    assert_eq!(fs::read_to_string(&file).unwrap(), "edited original\n");
}

#[test]
fn a_workspace_file_is_not_opened_as_a_text_file() {
    let (_, file) = a_workspace_file("workspace-not-text");
    let mut app = NativeApplication::new(None).expect("the application starts");
    let before = app.tabs_state.tabs.len();

    app.open_file(&file);

    assert_eq!(
        app.tabs_state.tabs.len(),
        before,
        "the workspace is not a tab of text"
    );
}

#[test]
fn the_side_bar_says_the_name_of_the_workspace() {
    let (_, file) = a_workspace_file("workspace-title");
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.open_file(&file);

    assert_eq!(app.sidebar_title(), "project");
}

#[test]
fn the_status_bar_says_which_workspace_is_open() {
    let (_, file) = a_workspace_file("workspace-status");
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.open_file(&file);

    let status = app.status_bar_text();
    assert!(
        status.left.contains("Workspace project"),
        "got {}",
        status.left
    );
}

#[test]
fn the_status_bar_says_how_many_folders_the_workspace_has() {
    let (_, file) = a_workspace_file("workspace-count");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    let status = app.status_bar_text();
    assert!(status.left.contains("2 folders"), "got {}", status.left);
}

#[test]
fn a_file_within_the_limit_is_highlighted() {
    let directory = scratch_dir("highlighted");
    let file = directory.join("file.rs");
    fs::write(&file, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app_with_layout(&mut app);

    assert!(wait_for_syntax(&mut app), "the highlighter answers");
    assert!(
        !app.panes[front_tab(&app.groups)].degraded,
        "the file is small enough"
    );
    assert!(
        !app.panes[front_tab(&app.groups)].highlights.is_empty(),
        "the text is coloured"
    );
}

/// The colour of a string has to reach the screen.
///
/// A check that counts the pixels of a string counts them on the window:
/// if the string is not drawn in the colour of a string, the check finds
/// nothing and cannot say what went wrong. This is the place where that
/// is settled, without a window.
#[test]
fn the_string_of_the_file_is_drawn_in_the_colour_of_a_string() {
    let directory = scratch_dir("string-colour");
    let file = directory.join("file.rs");
    fs::write(&file, "fn main() {\n    let name = \"greeting\";\n}\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app_with_layout(&mut app);
    assert!(wait_for_syntax(&mut app), "the highlighter answers");

    let string = app.theme.palette.text.string;
    let pane = &app.panes[front_tab(&app.groups)];
    let mut scene = FrameScene::default();
    let mut measurer = MonospaceMeasurer::new(10.0);
    pane.view.draw(
        &mut scene,
        &pane.editor,
        "",
        Rect::new(0.0, 0.0, 1000.0, 200.0),
        BodyOverlay {
            hide_carets: false,
            find: FindOverlay {
                bar: None,
                matches: &[],
                current: None,
            },
            highlights: &pane.highlights,
            marks: &[],
            annotations: &[],
            occurrences: &[],
            bracket: None,
            ghost: None,
        },
        &mut measurer,
        &app.theme.palette,
    );

    assert!(
        scene.glyph_runs.iter().any(|run| run.color == string),
        "the string is drawn in the colour of a string"
    );
}

#[test]
fn a_file_over_the_limit_is_not_parsed_at_all() {
    let directory = scratch_dir("degraded");
    let file = directory.join("file.rs");
    fs::write(&file, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app_with_layout(&mut app);
    app.pane_mut().set_policy(HighlightPolicy {
        max_bytes: 1,
        max_lines: 1,
    });

    assert!(
        app.pump_syntax(),
        "the window has to say that the file is too big"
    );
    assert!(
        app.panes[front_tab(&app.groups)].degraded,
        "the file is not coloured"
    );
    assert!(app.panes[front_tab(&app.groups)].highlights.is_empty());
    assert!(
        app.status_line().contains("降级模式"),
        "the status line says why, got {}",
        app.status_line()
    );
}

#[test]
fn the_command_that_opens_everything_opens_the_region_of_the_file() {
    let mut app = app_with_a_foldable_region("folding-unfold-all");
    app.run_named_command("editor.foldAll");

    assert!(app.run_named_command("editor.unfoldAll"));

    let pane = &app.panes[front_tab(&app.groups)];
    assert!(pane.folds.is_empty(), "nothing is folded any more");
}

#[test]
fn the_command_that_moves_the_tab_moves_it_into_the_next_column() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.split_right();
    app.split_right();
    let tab = front_tab(&app.groups);
    let before = app.groups.column_of(tab).expect("the tab is in a column");

    assert!(app.run_named_command("workbench.moveTabRight"));

    let after = app.groups.column_of(tab).expect("the tab is in a column");
    assert_ne!(after, before, "the tab is in another column");
}

#[test]
fn the_command_that_moves_the_tab_says_so_when_there_is_only_one_column() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let tab = front_tab(&app.groups);
    let before = app.groups.column_of(tab);

    assert!(app.run_named_command("workbench.moveTabLeft"));

    assert_eq!(
        app.groups.column_of(tab),
        before,
        "the tab stays where it was"
    );
}

#[test]
fn a_region_that_is_folded_hides_its_lines() {
    let mut app = app_with_a_foldable_region("folding");
    let foldable = app.panes[front_tab(&app.groups)].foldables[0];
    {
        let pane = &mut app.panes[front_tab(&app.groups)];
        assert!(pane.folds.fold(pane.editor.buffer_mut(), &foldable));
    }
    app.pump_syntax();
    app_with_layout(&mut app);

    let pane = &app.panes[front_tab(&app.groups)];
    let texts: Vec<String> = pane
        .view
        .visual_lines()
        .iter()
        .map(|line| line.text.clone())
        .collect();
    assert_eq!(
        texts,
        vec!["fn main() {".to_owned(), String::new()],
        "the lines of the folded region are not on the screen"
    );
}

#[test]
fn the_status_line_says_how_many_regions_are_folded() {
    let mut app = app_with_a_foldable_region("folding-status");
    let foldable = app.panes[front_tab(&app.groups)].foldables[0];
    {
        let pane = &mut app.panes[front_tab(&app.groups)];
        pane.folds.fold(pane.editor.buffer_mut(), &foldable);
    }

    assert!(
        app.status_line().contains("折叠 1 处"),
        "the status line says how much is folded, got {}",
        app.status_line()
    );
}

#[test]
fn the_caret_opens_the_region_it_is_in() {
    let mut app = app_with_a_foldable_region("folding-caret");
    let foldable = app.panes[front_tab(&app.groups)].foldables[0];
    {
        let pane = &mut app.panes[front_tab(&app.groups)];
        pane.folds.fold(pane.editor.buffer_mut(), &foldable);
    }
    // The caret goes into the part that is folded away.
    let pane = &mut app.panes[front_tab(&app.groups)];
    pane.editor.set_carets(&[TextOffset(15)]);

    app.pump_syntax();
    assert!(
        app.panes[front_tab(&app.groups)].folds.is_empty(),
        "the region the caret is in is open again"
    );
}

#[test]
fn a_request_that_is_on_its_way_is_not_replaced_by_a_new_one() {
    let path = scratch("on-type-pending.rs");
    fs::write(&path, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(path.clone())).expect("the application starts");
    app.panes[0].document_uri = Some(mobius_lsp::protocol::file_uri(&path));
    // A request is on its way.
    app.language_state.on_type_formatting = Some(7);

    app.format_on_type("}");
    assert_eq!(
        app.language_state.on_type_formatting,
        Some(7),
        "the request that is on its way is left alone"
    );
}

#[test]
fn the_output_panel_takes_the_room_at_the_bottom() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert_eq!(app.task_panel_height(), 0.0);
    app.tasks_state.task_panel = true;
    assert_eq!(app.task_panel_height(), TASK_PANEL_HEIGHT);
}

#[test]
fn the_bottom_panel_restores_its_tab_size_and_visibility() {
    let directory = scratch_dir("bottom-panel-preferences");
    let session = directory.join("session.json");
    let mut app = NativeApplication::new(None).unwrap();
    app.set_session_path(session.clone());
    app.select_bottom_tab(BottomTab::Output);
    app.layout_state.bottom_height = Some(310.0);
    app.hide_bottom_panel();

    let mut restored = NativeApplication::new(None).unwrap();
    restored.set_session_path(session);
    assert_eq!(restored.visible_bottom_tab(), None);
    restored.toggle_bottom_panel();
    assert_eq!(restored.visible_bottom_tab(), Some(BottomTab::Output));
    assert_eq!(
        restored
            .window_layout(Size::new(1200.0, 800.0))
            .bottom_height,
        310.0
    );
    assert!(
        restored
            .window_layout(Size::new(600.0, 230.0))
            .bottom_height
            < 230.0
    );
}

#[test]
fn clicking_a_tab_brings_it_to_the_front() {
    let directory = scratch_dir("tabs-click");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    app.open_file(&second);
    assert_eq!(front_tab(&app.groups), 1);

    // The strip is laid out and hit the same way as it is drawn.
    let size = Size::new(1200.0, 800.0);
    let layout = WindowLayout::of(size, 0.0, true, &Shape::leaf());
    let mut measurer = MonospaceMeasurer::new(13.0);
    let tabs = tabs_of_a_column(&app.tabs_state.tabs, &app.groups, 0);
    let active = front_of_a_column(&app.groups, 0);
    let place = layout.column(0).expect("there is a column");
    let strip = shell::TabStrip::layout(&tabs, active, place.tab_bar, &mut measurer);
    let first_tab = strip.items[0].rect;
    let point = Point {
        x: first_tab.origin.x + 4.0,
        y: first_tab.origin.y + 4.0,
    };

    app.activate_tab_at(point, &strip);

    assert_eq!(
        front_tab(&app.groups),
        0,
        "the tab that was clicked is in front"
    );
}

#[test]
fn raising_the_limit_brings_the_colours_back() {
    let directory = scratch_dir("raised");
    let file = directory.join("file.rs");
    fs::write(&file, "fn main() {}\n").unwrap();

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app_with_layout(&mut app);
    app.pane_mut().set_policy(HighlightPolicy {
        max_bytes: 1,
        max_lines: 1,
    });
    app.pump_syntax();
    assert!(
        app.panes[front_tab(&app.groups)].degraded,
        "the file is too big"
    );

    // The limit is raised again.
    app.set_highlight_policy(HighlightPolicy::default());

    assert!(wait_for_syntax(&mut app), "the highlighter answers again");
    assert!(
        !app.panes[front_tab(&app.groups)].degraded,
        "the file is small enough to be coloured again"
    );
    assert!(
        !app.panes[front_tab(&app.groups)].highlights.is_empty(),
        "the text is coloured again"
    );
}

#[test]
fn the_up_and_down_keys_walk_through_the_messages_that_were_written() {
    let Some((_, file)) = git_project("git-commit-history") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    let root = app
        .the_root_of_the_session()
        .expect("the repository is there");
    app.session_state
        .commit_messages
        .remember(&root, "fix: 修好空指针");
    app.session_state
        .commit_messages
        .remember(&root, "feat: 加上命令面板");

    // The letter c opens the box that asks for the message.
    app.handle_git_key(&character("c"), None);
    assert!(
        app.git_state.commit_box.is_some(),
        "the box asks for the message"
    );

    // The up key goes to the newest message, and then to the one before.
    app.handle_git_key(&named(NamedKey::ArrowUp), None);
    assert_eq!(the_message_in_the_box(&app), "feat: 加上命令面板");
    app.handle_git_key(&named(NamedKey::ArrowUp), None);
    assert_eq!(the_message_in_the_box(&app), "fix: 修好空指针");
    // The oldest message is the oldest one there is.
    app.handle_git_key(&named(NamedKey::ArrowUp), None);
    assert_eq!(the_message_in_the_box(&app), "fix: 修好空指针");

    // The down key goes back to the newer messages.
    app.handle_git_key(&named(NamedKey::ArrowDown), None);
    assert_eq!(the_message_in_the_box(&app), "feat: 加上命令面板");
    app.handle_git_key(&named(NamedKey::ArrowDown), None);
    assert_eq!(
        the_message_in_the_box(&app),
        "",
        "the text that was being written comes back"
    );
}

#[test]
fn what_the_person_writes_is_not_a_message_of_the_history() {
    let Some((_, file)) = git_project("git-commit-history-typed") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    let root = app
        .the_root_of_the_session()
        .expect("the repository is there");
    app.session_state
        .commit_messages
        .remember(&root, "fix: 修好空指针");
    app.handle_git_key(&character("c"), None);
    app.handle_git_key(&named(NamedKey::ArrowUp), None);
    assert_eq!(the_message_in_the_box(&app), "fix: 修好空指针");

    // The person types: the message of the history is not what is in the
    // box any more.
    app.handle_git_key(&character("x"), None);
    assert_eq!(the_message_in_the_box(&app), "fix: 修好空指针x");
    assert!(
        app.git_state.commit_box_history.is_none(),
        "the walk through the history is over"
    );
}

#[test]
fn the_message_that_the_agent_wrote_lands_in_the_box() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    // The answer of the agent is not the message: there is talk around it.
    let answer = "Sure, here it is:\n\n```\nfix: 修好空指针\n```\n";
    assert!(
        app.put_the_message_into_the_box(answer),
        "the message is found"
    );
    assert_eq!(the_message_in_the_box(&app), "fix: 修好空指针");
    // The commit is not made straight away: the message is in a box that
    // can be changed.
    assert!(!app.git_state.commit_box_is_an_amend);
    assert!(
        app.git_state.commit_box_history.is_none(),
        "the message is not one of the history"
    );
}

#[test]
fn an_answer_without_a_message_does_not_open_the_box() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    assert!(
        !app.put_the_message_into_the_box("   "),
        "there is no message"
    );
    assert!(app.git_state.commit_box.is_none(), "no box was opened");
}

#[test]
fn an_empty_message_is_not_committed() {
    let Some((_, file)) = git_project("git-empty-message") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    app.handle_git_key(&character("s"), None);
    app.handle_git_key(&character("c"), None);
    app.handle_git_key(&named(NamedKey::Enter), None);

    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("不能是空的"), "got {status}");
}

#[test]
fn the_space_bar_goes_into_the_message_of_the_commit() {
    let Some((_, file)) = git_project("git-commit-space") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    app.handle_git_key(&character("s"), None);
    app.handle_git_key(&character("c"), None);
    assert!(
        app.git_state.commit_box.is_some(),
        "the box asks for the message"
    );

    // The window system names the space bar: without it no message could
    // have a word in it.
    app.handle_git_key(&named(NamedKey::Space), None);
    app.handle_git_key(&character("o"), None);
    app.handle_git_key(&character("k"), None);

    let typed = app
        .git_state
        .commit_box
        .as_ref()
        .expect("the box is open")
        .text()
        .to_owned();
    assert_eq!(typed, " ok");
}

#[test]
fn the_close_tab_key_closes_the_tab_that_is_in_front() {
    let directory = scratch_dir("close-tab");
    let first = directory.join("one.txt");
    let second = directory.join("two.txt");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();

    let mut app = NativeApplication::new(Some(first)).expect("the application starts");
    app.open_file(&second);
    assert_eq!(app.tabs_state.tabs.len(), 2, "two tabs are open");

    // Ctrl+W is the key of the command that closes the tab.
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("w")));
    assert_eq!(app.tabs_state.tabs.len(), 1, "the tab in front is closed");
}

#[test]
fn a_command_that_is_picked_in_the_panel_runs() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.handle_palette_key(&character("p"), None));
    app.modifiers = ModifiersState::default();

    // Write the name of the command that opens the settings.
    for letter in ["s", "e", "t", "t"] {
        app.handle_palette_key(&character(letter), Some(letter));
    }
    let palette = app
        .search_state
        .palette
        .as_ref()
        .expect("the panel is open");
    // The word is found in more than one command — the panel is fuzzy —
    // but the command that opens the settings is the one that matches the
    // word best, so it is the one that is picked.
    assert_eq!(
        palette.rows().first().map(|row| row.command.id.as_str()),
        Some("workbench.settings"),
        "the command that matches the word best comes first"
    );

    // Enter runs it: the settings panel opens.
    app.handle_palette_key(&named(NamedKey::Enter), None);
    assert!(
        app.search_state.palette.is_none(),
        "the panel of the commands is closed"
    );
    assert!(
        app.settings_state.settings_page.is_some(),
        "the command ran"
    );
}

#[test]
fn the_escape_key_closes_the_panel_of_the_commands() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.handle_palette_key(&character("p"), None));
    app.modifiers = ModifiersState::default();

    assert!(app.handle_palette_key(&named(NamedKey::Escape), None));
    assert!(app.search_state.palette.is_none(), "the panel is closed");
}

#[test]
fn the_developer_key_opens_the_panel_that_shows_the_inside() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("d")));
    assert!(app.dev_state.developer.is_some(), "the panel is open");
}

#[test]
fn the_developer_panel_says_what_the_editor_is_made_of() {
    let app = NativeApplication::new(None).expect("the application starts");
    let lines = app.developer_lines();
    let text: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    assert!(
        text.iter().any(|line| line.contains("editor.format")),
        "the commands are listed: {text:?}"
    );
    assert!(
        text.iter().any(|line| line.contains("键位冲突")),
        "the conflicts are named: {text:?}"
    );
}

#[test]
fn the_developer_panel_says_that_the_editor_is_not_in_development_mode() {
    let app = NativeApplication::new(None).expect("the application starts");
    let lines = app.developer_lines();
    let text: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    assert!(
        text.iter().any(|line| line.contains("没有以开发模式启动")),
        "the panel says why: {text:?}"
    );
}

#[test]
fn the_escape_key_closes_the_developer_panel() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("d")));
    assert!(app.handle_developer_key(&named(NamedKey::Escape), 1.0));
    assert!(app.dev_state.developer.is_none(), "the panel is closed");
}

#[test]
fn a_panel_that_is_open_takes_every_key() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(app.run_the_command_of_the_key(&character("d")));
    // A key that is not the panel's is swallowed by the panel: the
    // document behind it must not see it.
    assert!(app.handle_developer_key(&character("x"), 1.0));
    assert!(app.dev_state.developer.is_some(), "the panel stays open");
}

#[test]
fn the_window_can_be_split_into_three_columns() {
    let directory = scratch_dir("split-three");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    assert!(app.run_named_command("view.splitRight"));
    assert!(app.run_named_command("view.splitRight"));
    assert!(app.run_named_command("view.splitRight"));
    assert_eq!(app.groups.len(), 4, "the window has four columns now");

    // The columns do not lie on top of each other.
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, app.groups.shape());
    assert_eq!(layout.columns.len(), 4);
    for pair in layout.columns.windows(2) {
        assert!(pair[0].column.max_x() <= pair[1].column.origin.x);
    }

    // The status bar says which column has the keyboard.
    let status = app.status_bar_text();
    assert!(status.right.contains("4/4 栏"), "got {}", status.right);
}

#[test]
fn the_window_can_be_split_downwards() {
    let directory = scratch_dir("split-down");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");

    assert!(app.run_named_command("view.splitDown"));
    assert_eq!(app.groups.len(), 2, "the window has two columns now");
    assert!(app.groups.has_stacked(), "the window is divided downwards");

    // The column under the other one is an editor of its own: it has a
    // strip of tabs of its own, under the text of the one above.
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, app.groups.shape());
    let top = layout.column(0).expect("there is a column");
    let bottom = layout.column(1).expect("there is a column");
    assert_eq!(top.tab_bar.origin.y, layout::MENU_BAR_HEIGHT);
    assert!(bottom.tab_bar.origin.y > 0.0);
    assert!(top.body.max_y() <= bottom.body.origin.y);

    // The status bar says the window is divided downwards.
    let status = app.status_bar_text();
    assert!(status.right.contains("上下分栏"), "got {}", status.right);
}

#[test]
fn a_column_that_shows_nothing_is_left_out_of_the_shape() {
    let directory = scratch_dir("split-empty");
    let file = directory.join("main.rs");
    fs::write(&file, "one\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The new column shows a file with no name: it cannot be put back.
    app.run_named_command("view.splitRight");

    let session = app.session();
    assert_eq!(
        session.columns.len(),
        1,
        "only the column with a file is left"
    );
    let shape = session.shape.as_ref().expect("the shape is remembered");
    assert_eq!(shape.leaves(), 1, "the shape left the empty column out");
}

#[test]
fn the_window_can_be_split_into_two_columns() {
    let directory = scratch_dir("split");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    assert_eq!(app.groups.len(), 1, "the window starts with one column");

    assert!(app.run_named_command("view.splitRight"));
    assert_eq!(app.groups.len(), 2, "the window has two columns now");

    // The new column shows a file of its own: the columns do not show the
    // same file twice.
    let front = front_tab(&app.groups);
    assert_ne!(front, 0, "the new column shows a file of its own");
    assert!(
        app.panes[front].document.is_none(),
        "the file of the new column is a new one"
    );

    // The two columns do not lie on top of each other.
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::of_leaves(2));
    let left = layout.column(0).expect("there is a column");
    let right = layout.column(1).expect("there is a column");
    assert!(left.body.max_x() <= right.body.origin.x);
    assert!(right.tab_bar.origin.x > left.tab_bar.origin.x);
}

#[test]
fn clicking_in_a_column_gives_it_the_keyboard() {
    let directory = scratch_dir("split-click");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.run_named_command("view.splitRight");
    assert_eq!(app.groups.active(), 1, "the new column has the keyboard");

    // The click is in the first column: that column gets the keyboard.
    // The layout is worked out here and not by the application: a test
    // has no window, and the size of a window that is not there is
    // nothing at all.
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::of_leaves(2));
    let left = layout.column(0).expect("there is a column");
    let clicked = Point {
        x: left.body.origin.x + 10.0,
        y: left.body.origin.y + 10.0,
    };
    let column = app.column_of_the_click(clicked, &layout);
    assert_eq!(column, Some(0), "the click is in the first column");
    assert_eq!(
        app.groups.active(),
        0,
        "the column that was clicked has the keyboard"
    );
    let status = app.status_bar_text();
    assert!(
        status.right.contains("1/2 栏"),
        "the status bar says which column it is, got {}",
        status.right
    );
}

#[test]
fn the_place_of_a_column_is_kept_when_another_column_is_used() {
    let directory = scratch_dir("split-caret");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.run_named_command("view.splitRight");
    assert_eq!(app.groups.active(), 1, "the new column has the keyboard");

    // The caret of the first column is on the third line.
    let left = app.groups.front_of(0).expect("the first column has a tab");
    app.panes[left].editor.set_carets(&[TextOffset(8)]);
    let before = app.panes[left].editor.caret().0;
    assert_eq!(before, 8, "the caret is where it was put");

    // The other column takes the keyboard, and then the first one gets it
    // back: the place of the caret is where the file was left.
    app.groups.activate(1);
    assert_eq!(app.groups.active(), 1, "the second column has the keyboard");
    app.groups.activate(0);
    assert_eq!(
        app.panes[left].editor.caret().0,
        before,
        "the caret of the column is still where it was"
    );
}

#[test]
fn every_column_shows_the_breakpoints_of_its_own_file() {
    let directory = scratch_dir("split-breakpoints");
    let first = directory.join("first.rs");
    let second = directory.join("second.rs");
    fs::write(&first, "one\ntwo\n").unwrap();
    fs::write(&second, "three\nfour\n").unwrap();
    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    // A breakpoint on the first line of the first file.
    app.toggle_breakpoint();

    // The second file is opened in the second column, with a breakpoint of
    // its own on its second line.
    app.run_named_command("view.splitRight");
    app.open_file(&second);
    app.pane_mut().editor.set_carets(&[TextOffset(6)]);
    app.toggle_breakpoint();

    let columns = app.columns_of_the_window();
    assert_eq!(columns.len(), 2, "the window has two columns");
    let lines_of = |column: &ColumnData| {
        column
            .breakpoints
            .iter()
            .map(|mark| mark.line)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        lines_of(&columns[0]),
        vec![1],
        "the first column has its own"
    );
    assert_eq!(
        lines_of(&columns[1]),
        vec![2],
        "the second column has its own"
    );
}

#[test]
fn each_column_has_its_own_file() {
    let directory = scratch_dir("split-files");
    let first = directory.join("first.rs");
    let second = directory.join("second.rs");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();
    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    app.run_named_command("view.splitRight");

    // The file is opened in the column that has the keyboard.
    app.open_file(&second);
    let right = app.groups.active();
    let tab = app.groups.front_of(right).expect("the column has a tab");
    assert_eq!(
        app.panes[tab]
            .document
            .as_ref()
            .map(|document| document.path()),
        Some(second.as_path()),
        "the file is in the column that has the keyboard"
    );

    // The other column still shows the file it had.
    let left = 1 - right;
    let tab = app.groups.front_of(left).expect("the column has a tab");
    assert_eq!(
        app.panes[tab]
            .document
            .as_ref()
            .map(|document| document.path()),
        Some(first.as_path()),
        "the other column still shows its own file"
    );
}

#[test]
fn the_column_goes_away_when_its_last_tab_is_closed() {
    let directory = scratch_dir("split-close");
    let file = directory.join("main.rs");
    fs::write(&file, "one\ntwo\nthree").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.run_named_command("view.splitRight");
    assert_eq!(app.groups.len(), 2);

    let tab = app.groups.front_of(1).expect("the second column has a tab");
    let id = app.tabs_state.tabs.tabs()[tab].id;
    app.close_tab_by_id(id);
    assert_eq!(app.groups.len(), 1, "the column went away with its tab");
    assert_eq!(
        front_tab(&app.groups),
        0,
        "the file that is left is on screen"
    );
}

#[test]
fn the_column_selection_takes_the_same_column_on_two_lines() {
    let mut app = app_with_body("abcd\nefgh\n");
    // The caret is in the second column of the first line.
    app.pane_mut().editor.set_carets(&[TextOffset(1)]);
    app.modifiers = column_keys();
    assert!(app.run_the_command_of_the_key(&named(NamedKey::ArrowDown)));

    assert_eq!(app.editor().cursor_count(), 2, "the box covers two lines");
    let buffer = app.editor().buffer();
    let ranges: Vec<_> = app
        .editor()
        .selections()
        .iter()
        .map(|selection| selection.range(buffer))
        .collect();
    assert_eq!(ranges[0], TextOffset(1)..TextOffset(1));
    assert_eq!(ranges[1], TextOffset(6)..TextOffset(6));
}

#[test]
fn the_column_selection_grows_with_every_press() {
    let mut app = app_with_body("abcd\nefgh\nijkl\n");
    app.pane_mut().editor.set_carets(&[TextOffset(1)]);
    app.modifiers = column_keys();
    assert!(app.run_the_command_of_the_key(&named(NamedKey::ArrowDown)));
    assert!(app.run_the_command_of_the_key(&named(NamedKey::ArrowDown)));
    assert_eq!(app.editor().cursor_count(), 3, "the box covers three lines");

    // The box gets wider: the same columns on every line.
    assert!(app.run_the_command_of_the_key(&named(NamedKey::ArrowRight)));
    let buffer = app.editor().buffer();
    let ranges: Vec<_> = app
        .editor()
        .selections()
        .iter()
        .map(|selection| selection.range(buffer))
        .collect();
    assert_eq!(ranges[0], TextOffset(1)..TextOffset(2));
    assert_eq!(ranges[1], TextOffset(6)..TextOffset(7));
    assert_eq!(ranges[2], TextOffset(11)..TextOffset(12));
}

#[test]
fn the_column_selection_needs_the_three_keys() {
    let mut app = app_with_body("abcd\nefgh\n");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;
    assert!(!app.run_the_command_of_the_key(&named(NamedKey::ArrowDown)));
    assert!(app.pane_mut().column.is_none(), "the box is not open");
    // The control key with the alt key and the arrow adds a caret below:
    // it is not the box of the column selection.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::ALT;
    let _ = app.run_the_command_of_the_key(&named(NamedKey::ArrowDown));
    assert!(app.pane_mut().column.is_none(), "the box is not open");
}

#[test]
fn the_column_selection_is_over_when_the_keys_are_let_go() {
    let mut app = app_with_body("abcd\nefgh\n");
    app.modifiers = column_keys();
    assert!(app.run_the_command_of_the_key(&named(NamedKey::ArrowDown)));
    assert!(app.pane_mut().column.is_some(), "the box is open");

    // The keys are let go: what is left is a plain selection.
    app.modifiers = ModifiersState::default();
    app.end_the_column_selection();
    assert!(app.pane_mut().column.is_none(), "the box is over");
    assert_eq!(
        app.editor().cursor_count(),
        2,
        "the selection is still there"
    );
}

#[test]
fn the_escape_key_cancels_the_column_selection() {
    let mut app = app_with_body("abcd\nefgh\n");
    app.modifiers = column_keys();
    assert!(app.run_the_command_of_the_key(&named(NamedKey::ArrowDown)));
    assert!(app.pane_mut().column.is_some(), "the box is open");

    app.modifiers = ModifiersState::default();
    app.cancel_the_selection();
    assert!(app.pane_mut().column.is_none(), "the box is over");
    assert_eq!(app.editor().cursor_count(), 1, "one caret is left");
}

#[test]
fn resuming_a_session_opens_its_files_in_its_columns() {
    let directory = scratch_dir("session-resume");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").expect("the file is written");
    fs::write(&second, "two\n").expect("the file is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_session_path(directory.join(session::FILE_NAME));
    let session = Session {
        workspace: None,
        files: vec![
            session::OpenFile::new(first.to_string_lossy().to_string()),
            session::OpenFile::new(second.to_string_lossy().to_string()),
        ],
        columns: vec![session::Column {
            tabs: vec![0, 1],
            front: 0,
        }],
        active: 0,
        shape: None,
        expanded: Vec::new(),
    };
    let notes = app.resume(&session);
    assert!(notes.is_empty(), "got {notes:?}");
    assert_eq!(app.tabs_state.tabs.len(), 2, "the empty start is gone");
    assert_eq!(app.groups.len(), 1);
    assert_eq!(
        app.tabs_state.tabs.active_index(),
        Some(0),
        "the tab that was in front is active"
    );
    assert_eq!(
        app.document().map(|document| document.path().to_path_buf()),
        Some(first.clone()),
        "the file that was in front is in front again"
    );
}

#[test]
fn resuming_keeps_the_columns_of_the_window() {
    let directory = scratch_dir("session-columns");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").expect("the file is written");
    fs::write(&second, "two\n").expect("the file is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    let session = Session {
        workspace: None,
        files: vec![
            session::OpenFile::new(first.to_string_lossy().to_string()),
            session::OpenFile::new(second.to_string_lossy().to_string()),
        ],
        columns: vec![
            session::Column {
                tabs: vec![0],
                front: 0,
            },
            session::Column {
                tabs: vec![1],
                front: 0,
            },
        ],
        active: 1,
        shape: None,
        expanded: Vec::new(),
    };
    let notes = app.resume(&session);
    assert!(notes.is_empty(), "got {notes:?}");
    assert_eq!(app.groups.len(), 2, "the window is split again");
    assert_eq!(app.groups.active(), 1);
    assert_eq!(
        app.document().map(|document| document.path().to_path_buf()),
        Some(second),
        "the active column is the one that had the keyboard"
    );
}

#[test]
fn a_place_past_the_end_of_the_file_is_brought_inside_it() {
    let directory = scratch_dir("session-place-past");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\ntwo\n").expect("the file is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    let session = Session {
        workspace: None,
        files: vec![session::OpenFile {
            path: file.to_string_lossy().to_string(),
            caret: Some(9999),
            scroll: Some(9999),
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
    assert_eq!(app.panes[0].editor.caret().0, "one\ntwo\n".len());
    assert_eq!(
        app.panes[0].view.view.first_line, 2,
        "the last line of the file is the last place the window can show"
    );
}

#[test]
fn the_text_of_another_file_that_is_open_is_changed_in_that_tab() {
    let directory = scratch_dir("extension-edit-open");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "first file\n").expect("the file is written");
    fs::write(&second, "hello file\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&first);
    app.open_file(&second);
    let index = app
        .panes
        .iter()
        .position(|pane| {
            pane.document
                .as_ref()
                .is_some_and(|document| document.path() == second)
        })
        .expect("the second file is open");

    let mut params = a_change_of_the_first_word("other");
    params["path"] = serde_json::json!(second.display().to_string());
    app.apply_the_change("workspace/editFile", &params)
        .expect("the file is changed");

    assert_eq!(
        app.panes[index].editor.text(),
        "other file\n",
        "the text of the other tab changed"
    );
    assert!(
        app.panes[index].is_dirty(),
        "the tab says it has changes that are not on the disk"
    );
}

#[test]
fn the_column_of_a_change_counts_characters() {
    let directory = scratch_dir("extension-edit-chinese");
    let file = directory.join("notes.txt");
    fs::write(&file, "中文中文\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    // The third character of the first line: the third one, not the third
    // byte.
    let said = app
        .apply_the_change(
            "workspace/editFile",
            &serde_json::json!({
                "path": file.display().to_string(),
                "edits": [
                    { "startLine": 1, "startColumn": 3, "endLine": 1, "endColumn": 4, "text": "X" }
                ]
            }),
        )
        .expect("the file is changed");
    assert_eq!(app.editor().text(), "中文X文\n");
    let _ = said;
}

#[test]
fn the_switch_on_the_row_of_the_path_turns_the_text_into_the_preview_and_back() {
    let directory = scratch_dir("document-preview-switch");
    let path = directory.join("notes.md");
    fs::write(&path, "# Title\n\n- one\n- two\n").expect("the file is written");
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    let size = Size::new(1200.0, 800.0);
    let layout = app.window_layout(size);
    let place = *layout.column(0).expect("there is a column");
    let switch = app
        .document_toggle_area_in(&place)
        .expect("a document in Markdown has a switch");
    // The switch is at the right end of the row above the text, where the
    // path does not reach it.
    assert!(place.breadcrumbs.contains(switch.origin));
    assert!(switch.max_x() <= place.breadcrumbs.max_x());
    assert!(switch.origin.x > place.breadcrumbs.origin.x + place.breadcrumbs.size.width / 2.0);

    app.press_in_the_body(
        Point {
            x: switch.origin.x + 4.0,
            y: switch.origin.y + 4.0,
        },
        size,
        1.0,
    );
    assert!(
        app.language_state.document_preview.is_none(),
        "clicking the selected source segment keeps the source open"
    );

    let point = Point {
        x: switch.max_x() - 4.0,
        y: switch.origin.y + 4.0,
    };
    app.press_in_the_body(point, size, 1.0);
    assert!(
        app.language_state.document_preview.is_some(),
        "a click on the switch shows the preview"
    );

    app.press_in_the_body(point, size, 1.0);
    assert!(
        app.language_state.document_preview.is_some(),
        "clicking the selected preview segment keeps the preview open"
    );

    let layout = app.window_layout(size);
    let place = *layout.column(0).expect("there is a column");
    let switch = app
        .document_toggle_area_in(&place)
        .expect("the switch stays on screen while the preview is open");
    app.press_in_the_body(
        Point {
            x: switch.origin.x + 4.0,
            y: switch.origin.y + 4.0,
        },
        size,
        1.0,
    );
    assert!(
        app.language_state.document_preview.is_none(),
        "a second click gives the text back"
    );
}

#[test]
fn a_file_the_preview_cannot_show_has_no_switch_on_its_row() {
    let directory = scratch_dir("document-preview-no-switch");
    let path = directory.join("notes.txt");
    fs::write(&path, "text\n").expect("the file is written");
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    let layout = app.window_layout(Size::new(1200.0, 800.0));
    let place = *layout.column(0).expect("there is a column");
    assert!(app.document_toggle_area_in(&place).is_none());
    // And the command says there is nothing to preview instead of showing a
    // page of nothing.
    app.run_named_command("editor.documentPreview");
    assert!(app.language_state.document_preview.is_none());
}

#[test]
fn the_command_switches_the_source_and_the_preview() {
    let directory = scratch_dir("document-preview-command");
    let path = directory.join("notes.md");
    fs::write(&path, "# Title\n").expect("the file is written");
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    assert!(app.run_named_command("editor.documentPreview"));
    assert!(app.language_state.document_preview.is_some());
    assert!(app.run_named_command("editor.documentPreview"));
    assert!(app.language_state.document_preview.is_none());
}

#[test]
fn the_preview_belongs_to_the_file_it_was_made_from() {
    let directory = scratch_dir("document-preview-tab");
    let first = directory.join("first.md");
    let second = directory.join("second.md");
    fs::write(&first, "# One\n").expect("the file is written");
    fs::write(&second, "# Two\n").expect("the file is written");
    let mut app = NativeApplication::new(Some(first)).expect("the application starts");
    assert!(app.run_named_command("editor.documentPreview"));
    assert!(app.language_state.document_preview.is_some());
    assert!(app.open_file(&second));
    assert!(
        app.language_state.document_preview.is_none(),
        "another file gives the text back"
    );
    app.activate_tab(0);
    assert!(
        app.language_state.document_preview.is_none(),
        "coming back to the file does not bring the preview with it"
    );
}

#[test]
fn a_preview_replaces_only_a_clean_unpinned_preview() {
    let directory = scratch_dir("tab-preview-replacement");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    let third = directory.join("third.txt");
    for path in [&first, &second, &third] {
        fs::write(path, "text").unwrap();
    }
    let mut app = NativeApplication::new(None).unwrap();
    assert!(app.open_file_with_preview(&first, true));
    assert!(app.open_file_with_preview(&second, true));
    assert!(
        app.tabs_state
            .tabs
            .tabs()
            .iter()
            .all(|tab| tab.path.as_ref() != Some(&first))
    );
    assert!(app.tabs_state.closed_tabs.is_empty());
    let second_id = app.pane_mut().tab;
    let menu = TabMenu::new(second_id, 0, Point { x: 0.0, y: 0.0 });
    app.run_tab_menu_action(&menu, "workbench.action.togglePinnedEditor".to_owned());
    assert!(app.open_file_with_preview(&third, true));
    app.close_tabs_in_bulk(true);
    assert!(app.tabs_state.tabs.tab(second_id).is_some());
    assert!(
        app.tabs_state
            .tabs
            .tabs()
            .iter()
            .all(|tab| tab.path.as_ref() != Some(&third))
    );
}

#[test]
fn reopening_a_closed_tab_returns_to_its_file() {
    let directory = scratch_dir("reopen-closed-tab");
    let path = directory.join("notes.txt");
    fs::write(&path, "notes").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    assert!(app.open_file(&path));
    let id = app.pane_mut().tab;
    app.close_tab_by_id(id);
    app.reopen_closed_tab();
    assert_eq!(app.pane_mut().document.as_ref().unwrap().path(), path);
    assert!(app.tabs_state.closed_tabs.is_empty());
}

#[test]
fn clicking_the_ai_activity_opens_and_focuses_the_conversation() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let layout = app.window_layout(Size::new(1280.0, 800.0));

    app.press_activity_bar(
        Point {
            x: layout.activity_bar.origin.x + 24.0,
            y: layout.activity_bar.origin.y + 6.0 * activity_bar::ITEM_HEIGHT + 10.0,
        },
        &layout,
    );

    assert!(app.agent_state.agent_panel_open);
    assert!(app.agent_state.agent_input_focused);
}

#[test]
fn clicking_the_close_button_of_a_tab_closes_it() {
    let directory = scratch_dir("tab-close");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").expect("the file is written");
    fs::write(&second, "two\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&first);
    app.open_file(&second);
    let before = app.tabs_state.tabs.len();
    assert_eq!(before, 3, "the scratch tab and the two files");

    let items: Vec<(Tab, bool)> = app
        .tabs_state
        .tabs
        .tabs()
        .iter()
        .map(|tab| (tab.clone(), tab.dirty))
        .collect();
    let mut measurer = mobius_ui::MonospaceMeasurer::new(8.0);
    let strip = shell::TabStrip::layout(&items, 0, Rect::new(0.0, 0.0, 900.0, 34.0), &mut measurer);

    // A click in the middle of the close button of the first tab.
    let close = strip.items[0].close;
    let point = Point {
        x: close.origin.x + close.size.width / 2.0,
        y: close.origin.y + close.size.height / 2.0,
    };
    app.activate_tab_at(point, &strip);
    assert_eq!(app.tabs_state.tabs.len(), before - 1, "the tab was closed");
}

#[test]
fn a_dirty_tabs_marker_sits_before_its_close_button() {
    let app = NativeApplication::new(None).expect("the application starts");
    let tab = app.tabs_state.tabs.tabs()[0].clone();
    let mut measurer = mobius_ui::MonospaceMeasurer::new(8.0);
    let strip = shell::TabStrip::layout(
        &[(tab, true)],
        0,
        Rect::new(0.0, 0.0, 300.0, 34.0),
        &mut measurer,
    );

    let item = &strip.items[0];
    let marker = item.dirty_marker.expect("a dirty tab has a marker");
    assert_eq!(item.rect.max_x() - item.close.max_x(), shell::TAB_PADDING);
    assert_eq!(marker.max_x(), item.close.origin.x);
    assert!(marker.origin.x >= item.rect.origin.x);
    assert_eq!(marker.origin.y + marker.size.height / 2.0, 17.0);
}

#[test]
fn the_view_of_an_extension_is_on_the_activity_bar() {
    let app = an_editor_with_a_view("extension-view-bar", true);

    let views = app.the_view_sections();
    assert_eq!(views.len(), 1, "the extension brought one view");
    assert_eq!(views[0].label(), "我的面板");

    // The sections are the editor's own seven, and then the views.
    let sections = app.the_sections();
    assert_eq!(sections.len(), 8);
    assert_eq!(sections[7], views[0]);
    assert_eq!(sections[7].id(), "one.panel");
}

#[test]
fn the_rows_of_a_view_are_shown_in_the_side_bar() {
    let mut app = an_editor_with_a_view("extension-view-rows", true);

    app.apply_the_change(
        "view/setItems",
        &serde_json::json!({
            "view": "one.panel",
            "items": [ { "title": "第一条", "detail": "说明", "command": "one.go" } ]
        }),
    )
    .expect("the rows are put in the view");

    app.layout_state.sidebar.section = the_section_of_the_view();
    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 600.0));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "第一条");
    assert_eq!(rows[0].detail, "说明");
    assert_eq!(
        rows[0].action,
        SideBarAction::RunCommand("one.go".to_owned())
    );
}

#[test]
fn tool_sections_put_their_primary_actions_in_the_title_bar() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.layout_state.sidebar.section = Section::Builtin(Activity::Files);
    // The buttons of the resource manager are the ones of a folder that
    // is open: without a folder there is nothing to refresh and nothing
    // to collapse. The test opens one, so that it is about the buttons
    // of the section and not about the state of the section.
    let root = scratch_dir("title-bar-of-the-explorer");
    app.explorer_state.tree = Some(mobius_workspace::tree::FileForest::single(root));
    let explorer = app.the_actions_of_the_title_bar();
    assert!(
        explorer
            .iter()
            .any(|action| action.command == "explorer.refresh")
    );
    assert!(
        explorer
            .iter()
            .any(|action| action.command == "explorer.collapseAll")
    );

    app.layout_state.sidebar.section = Section::Builtin(Activity::SourceControl);
    app.git_state.source_control = Some(GitStatus {
        entries: Vec::new(),
        read_at: None,
    });
    assert!(
        app.the_actions_of_the_title_bar()
            .iter()
            .any(|action| action.command == "git.refreshSidebar")
    );

    // The debugger has no buttons before a session starts: a program that is
    // not running has nothing to stop, and the way to start one is on the
    // empty state of the panel. The test says so, so that a button added here
    // later has to be a decision and not an accident.
    app.layout_state.sidebar.section = Section::Builtin(Activity::Debug);
    assert!(
        app.the_actions_of_the_title_bar().is_empty(),
        "the debugger asks for a session before it offers a button"
    );

    app.layout_state.sidebar.section = Section::Builtin(Activity::Extensions);
    let extensions = app.the_actions_of_the_title_bar();
    assert!(
        extensions
            .iter()
            .any(|action| action.command == "extension.install")
    );
    assert!(
        extensions
            .iter()
            .any(|action| action.command == "extension.reload")
    );
}

#[test]
fn panel_dimensions_centering_and_file_pins_are_restored() {
    let root = scratch_dir("workbench-layout-roundtrip");
    let file = root.join("notes.txt");
    fs::write(&file, "notes").unwrap();
    let session = root.join("session.json");
    let mut app = NativeApplication::new(Some(file.clone())).unwrap();
    app.set_session_path(session.clone());
    app.layout_state.sidebar_width = 280.0;
    app.layout_state.agent_width = Some(350.0);
    app.layout_state.centered_layout = true;
    let id = app.pane_mut().tab;
    app.run_tab_menu_action(
        &TabMenu::new(id, 0, Point { x: 0.0, y: 0.0 }),
        "workbench.action.togglePinnedEditor".to_owned(),
    );
    let mut restored = NativeApplication::new(Some(file)).unwrap();
    restored.set_session_path(session);
    assert_eq!(restored.layout_state.sidebar_width, 280.0);
    assert_eq!(restored.layout_state.agent_width, Some(350.0));
    assert!(restored.layout_state.centered_layout);
    let restored_id = restored.pane_mut().tab;
    assert!(restored.tabs_state.tab_state.is_pinned(&restored_id));
    // F11 is the step into of the debugger now: the keys of the debugger are
    // in the command table, and not written down in the window.
    restored.modifiers = ModifiersState::default();
    assert_eq!(
        restored.command_of_the_key(&named(NamedKey::F11)),
        Some("debug.stepInto".to_owned())
    );
    restored.modifiers = ModifiersState::ALT;
    assert!(restored.run_the_command_of_the_key(&named(NamedKey::F11)));
    assert!(restored.layout_state.fullscreen);
}

#[test]
fn the_menu_of_the_ai_offers_the_five_questions() {
    let menu = crate::menu_bar::MENUS
        .iter()
        .find(|menu| menu.title == "AI")
        .expect("there is a menu of the AI");
    let commands: Vec<&str> = menu
        .entries
        .iter()
        .filter_map(|entry| entry.command)
        .collect();
    for id in [
        "editor.explainSelection",
        "git.reviewChanges",
        "git.generateCommitMessage",
        "debug.explainStop",
        "terminal.suggestFix",
    ] {
        assert!(commands.contains(&id), "the menu offers {id}: {commands:?}");
    }
}

#[test]
fn the_bell_of_the_messages_opens_the_list_of_them() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.refuse("一件事");
    let size = Size::new(1280.0, 800.0);
    let layout = app.window_layout(size);
    let bar = app.status_bar_text();
    let bell = bar.the_bell(layout.status_bar).expect("the bar has a bell");
    let middle = Point {
        x: bell.origin.x + bell.size.width / 2.0,
        y: bell.origin.y + bell.size.height / 2.0,
    };
    assert!(
        app.press_a_message(middle, size),
        "the click was on the bell"
    );
    assert!(app.toasts.center_open(), "the list of the messages is open");
    assert_eq!(app.toasts.the_unread(), 0, "the person has seen them");

    // A click outside of the list closes it.
    assert!(app.press_a_message(Point { x: 10.0, y: 10.0 }, size));
    assert!(!app.toasts.center_open(), "the list is closed");
}

#[test]
fn the_button_of_a_message_runs_the_command_it_names() {
    let directory = scratch_dir("toast-button");
    let file = directory.join("main.rs");
    fs::write(&file, "one\n").expect("the file is written");
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The size is remembered in the file of the check, not in the file of
    // the person who runs the checks.
    app.settings_state.settings_path = Some(directory.join("settings.json"));

    app.toasts.say_with_buttons(
        "点我",
        toast::Severity::Info,
        vec![toast::ToastButton::new("放大", "view.zoomIn")],
    );
    let size = Size::new(1280.0, 800.0);
    let area = app.the_area_of_the_messages(size);
    let mut measurer = MonospaceMeasurer::new(8.0);
    let boxes = toast::the_boxes(area, &app.toasts, &mut measurer);
    let (rect, title) = &boxes[0].buttons[0];
    assert_eq!(title, "放大");
    let middle = Point {
        x: rect.origin.x + rect.size.width / 2.0,
        y: rect.origin.y + rect.size.height / 2.0,
    };
    assert!(app.press_a_message(middle, size), "the button was pressed");
    assert_eq!(
        app.settings_state.zoom.percent, 110.0,
        "the command of the button ran"
    );
    assert!(
        app.toasts.the_visible().is_empty(),
        "the message went away with its button"
    );
}

#[test]
fn the_messages_go_away_when_their_time_is_up() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.announce("一会儿就没了", toast::Severity::Info);
    assert_eq!(app.toasts.the_visible().len(), 1);
    assert!(!app.pump_the_messages(), "the time is not up yet");
    // The time of the message is up: it goes, and the list keeps it.
    app.toasts.say_until(
        "时间到了",
        toast::Severity::Info,
        Some(std::time::Instant::now() - std::time::Duration::from_secs(1)),
        Vec::new(),
    );
    assert!(app.pump_the_messages(), "the message went");
    assert_eq!(app.toasts.the_visible().len(), 1);
    assert_eq!(
        app.toasts.the_history().len(),
        2,
        "the list of the messages keeps them"
    );
}

#[test]
fn the_quiet_mode_keeps_the_messages_off_the_screen() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.run_named_command("notifications.toggleDoNotDisturbMode");
    assert!(app.toasts.do_not_disturb(), "the quiet mode is on");
    app.refuse("一件事");
    assert!(
        app.toasts.the_visible().is_empty(),
        "the message does not float in the corner"
    );
    assert_eq!(app.toasts.the_history().len(), 1, "but it is written down");
}

#[test]
fn the_list_of_the_messages_is_opened_by_a_command() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.run_named_command("notifications.showList"));
    assert!(app.toasts.center_open());
    assert!(app.run_named_command("notifications.hideList"));
    assert!(!app.toasts.center_open());
}

#[test]
fn a_box_takes_the_keyboard_from_the_panels() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    // The panel of the changes and the panel of the search are open.
    app.git_state.git = Some(GitPanel::new(PathBuf::from("."), Vec::new()));
    app.search_state.search = Some(SearchPanel::new(Vec::new(), ""));
    assert!(app.a_modal_is_open(), "the panel of the search is a box");
    // A box opens: the panels give up their place, because a box nobody
    // can see is a box nobody can use.
    app.open_the_install_extension_box();
    assert!(
        app.git_state.git.is_none(),
        "the panel of the changes gave up its place"
    );
    assert!(
        app.search_state.search.is_none(),
        "the panel of the search gave up its place"
    );
    assert_eq!(
        app.the_modal(),
        Modal::ExtensionBox,
        "the box of the extension has the keyboard"
    );
}

#[test]
fn the_right_button_of_the_editor_opens_a_menu_of_what_can_be_done() {
    let path = scratch("editor-menu.txt");
    fs::write(&path, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(path)).expect("the application starts");
    let size = Size::new(1280.0, 800.0);
    let layout = app.window_layout(size);
    let body = layout.columns.first().expect("there is a column").body;
    app.cursor = Some(Point {
        x: body.origin.x + 20.0,
        y: body.origin.y + 10.0,
    });

    assert!(app.press_editor_context_menu(size), "the menu opens");
    let menu = app
        .panels_state
        .editor_menu
        .as_ref()
        .expect("the menu of the editor is open");

    // The menu gives the name of the command, and the command is run the way
    // every other command is run.
    let action = menu.selected();
    assert_eq!(action.command(), "editor.cut");
}
