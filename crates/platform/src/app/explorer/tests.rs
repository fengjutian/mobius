use super::*;

#[test]
fn clicking_a_folder_of_the_path_makes_the_file_tree_look_at_it() {
    let project = scratch_project("breadcrumbs-click");
    let folder = project.join("src");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("main.rs");
    fs::write(&file, "one\ntwo\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());

    let mut measurer = MonospaceMeasurer::new(8.0);
    let strip = breadcrumbs::strip(
        layout.column(0).expect("there is a column").breadcrumbs,
        &app.panes[0].crumbs,
        &mut measurer,
    );
    let index = strip
        .crumbs
        .iter()
        .position(|crumb| crumb.label == "src")
        .expect("the folder is in the path");
    let place = strip.crumbs[index].rect;
    app.go_to_the_place_of_the_path(
        &strip,
        Point {
            x: place.origin.x + 1.0,
            y: place.origin.y + 4.0,
        },
    );

    let root = app
        .explorer_state
        .tree
        .as_ref()
        .expect("the tree of files is there")
        .roots()
        .first()
        .expect("the tree looks at one folder")
        .to_path_buf();
    assert_eq!(root, folder, "the tree looks at the folder of the path");
    assert!(
        app.layout_state.sidebar.is_open(),
        "the side bar shows the files"
    );
}

#[test]
fn clicking_a_folder_of_the_path_keeps_the_folders_above_it() {
    let project = scratch_project("breadcrumbs-keep-levels");
    let folder = project.join("src");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("main.rs");
    fs::write(&file, "one\ntwo\n").unwrap();
    fs::write(project.join("README.md"), "#\n").unwrap();
    let mut app =
        NativeApplication::new(Some(project.join("README.md"))).expect("the application starts");
    // The file of the deeper folder is opened from the tree: the tree
    // keeps the folder of the first file as its root.
    assert!(app.open_file(&file));
    assert_eq!(
        app.explorer_state.tree.as_ref().unwrap().roots()[0],
        project
    );

    let front = front_tab(&app.groups);
    let layout = WindowLayout::of(Size::new(1280.0, 800.0), 0.0, true, &Shape::leaf());
    let mut measurer = MonospaceMeasurer::new(8.0);
    let strip = breadcrumbs::strip(
        layout.column(0).expect("there is a column").breadcrumbs,
        &app.panes[front].crumbs,
        &mut measurer,
    );
    let index = strip
        .crumbs
        .iter()
        .position(|crumb| crumb.label == "src")
        .expect("the folder is in the path");
    let place = strip.crumbs[index].rect;
    app.go_to_the_place_of_the_path(
        &strip,
        Point {
            x: place.origin.x + 1.0,
            y: place.origin.y + 4.0,
        },
    );

    assert_eq!(
        app.explorer_state.tree.as_ref().unwrap().roots()[0],
        project,
        "the tree keeps its root; it does not move onto the folder of the path"
    );
    let panel = app
        .window_layout(Size::new(1280.0, 800.0))
        .sidebar_content();
    let rows = app.sidebar_rows(panel);
    assert!(
        rows.iter()
            .any(|row| row.action == SideBarAction::ToggleDirectory(folder.clone())),
        "the folder of the path is a row of the tree, with the folder above it still there"
    );
}

#[test]
fn a_file_that_another_program_makes_shows_up_in_the_tree() {
    let project = scratch_project("directory-watch");
    let file = project.join("main.rs");
    fs::write(&file, "one\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The first look only learns the names that are there.
    assert!(!app.poll_the_directories(), "nothing changed yet");

    fs::write(project.join("new.rs"), "two\n").unwrap();
    app.explorer_state.directory_watch_at = None;

    assert!(app.poll_the_directories(), "the new file is noticed");
    assert!(
        app.explorer_state
            .tree
            .as_ref()
            .is_some_and(|tree| tree.contains(&project.join("new.rs"))),
        "the tree has the file that appeared"
    );
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("new.rs"), "got {said}");
}

#[test]
fn a_file_that_another_program_throws_away_leaves_the_tree() {
    let project = scratch_project("directory-watch-gone");
    let file = project.join("main.rs");
    let other = project.join("other.rs");
    fs::write(&file, "one\n").unwrap();
    fs::write(&other, "two\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.poll_the_directories();

    fs::remove_file(&other).unwrap();
    app.explorer_state.directory_watch_at = None;

    assert!(app.poll_the_directories(), "the file that went is noticed");
    assert!(
        !app.explorer_state
            .tree
            .as_ref()
            .is_some_and(|tree| tree.contains(&other)),
        "the tree does not have the file that is gone"
    );
}

#[test]
fn the_file_tree_shows_the_folder_of_the_open_file() {
    let directory = scratch_dir("tree");
    let file = directory.join("file.txt");
    fs::write(&file, "one\n").unwrap();

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let tree = app
        .explorer_state
        .tree
        .as_ref()
        .expect("the tree of files is there");
    assert_eq!(tree.roots(), vec![directory.as_path()]);
}

#[test]
fn the_file_tree_lists_the_files_of_the_folder() {
    let directory = scratch_dir("tree-files");
    fs::write(directory.join("one.txt"), "one\n").unwrap();
    fs::write(directory.join("two.txt"), "two\n").unwrap();
    let file = directory.join("one.txt");

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let tree = app
        .explorer_state
        .tree
        .as_ref()
        .expect("the tree of files is there");
    let names: Vec<&str> = tree.nodes().iter().map(|node| node.name.as_str()).collect();
    assert!(
        names.contains(&"one.txt") && names.contains(&"two.txt"),
        "the tree shows the files of the folder, got {names:?}"
    );
}

#[test]
fn the_key_of_everything_selects_every_file_of_the_tree() {
    let directory = scratch_dir("tree-select-all");
    fs::write(directory.join("one.txt"), "one\n").unwrap();
    fs::write(directory.join("two.txt"), "two\n").unwrap();
    let file = directory.join("one.txt");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // The tree has the keyboard: the key says the files of the tree, not
    // the text of the document behind it.
    app.explorer_state.explorer_focus = true;
    app.modifiers = ModifiersState::CONTROL;
    assert!(app.run_the_command_of_the_key(&character("a")));

    assert_eq!(
        app.explorer_state.explorer_tree_state.selected().len(),
        2,
        "every file of the tree is picked"
    );
}

#[test]
fn a_workspace_file_that_is_opened_names_the_folders_of_the_project() {
    let (_, file) = a_workspace_file("workspace-open");
    let mut app = NativeApplication::new(None).expect("the application starts");

    assert!(app.open_file(&file));

    assert_eq!(
        the_names_of_the_tree(&app),
        vec!["first", "one.txt", "乙", "two.txt"]
    );
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("project"), "got {said}");
    assert!(said.contains("2 个文件夹"), "got {said}");
}

#[test]
fn a_folder_of_the_workspace_that_is_not_there_is_said_to_be_missing() {
    let directory = scratch_dir("workspace-missing-folder");
    let file = directory.join("project.code-workspace");
    fs::write(&file, "{ \"folders\": [ { \"path\": \"nowhere\" } ] }").unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.open_file(&file);

    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("nowhere"), "got {said}");
    assert!(said.contains("不在了"), "got {said}");
}

#[test]
fn a_folder_can_be_added_to_the_workspace() {
    let (directory, file) = a_workspace_file("workspace-add");
    let third = directory.join("third");
    fs::create_dir_all(&third).unwrap();
    fs::write(third.join("three.txt"), "three\n").unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    // The command asks for the path of the folder.
    assert!(app.run_named_command("workspace.addFolder"));
    assert!(
        app.panels_state.add_folder_box.is_some(),
        "the box asks for the path"
    );
    for letter in "third".chars() {
        let typed = letter.to_string();
        app.handle_workspace_box_key(&character(&typed), Some(&typed));
    }
    app.handle_workspace_box_key(&named(NamedKey::Enter), None);

    // The tree has the folder in it.
    let names = the_names_of_the_tree(&app);
    assert!(names.contains(&"third".to_owned()), "got {names:?}");
    // The workspace file is written back: the folder is really in it.
    let contents = workspace_file::read(&file).expect("the file is read");
    assert_eq!(contents.folders.len(), 3);
    assert_eq!(contents.folders[2].path, "third");
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("third"), "got {said}");
}

#[test]
fn a_folder_that_is_not_there_is_not_added_to_the_workspace() {
    let (_, file) = a_workspace_file("workspace-add-missing");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    assert!(app.run_named_command("workspace.addFolder"));
    for letter in "nowhere".chars() {
        let typed = letter.to_string();
        app.handle_workspace_box_key(&character(&typed), Some(&typed));
    }
    app.handle_workspace_box_key(&named(NamedKey::Enter), None);

    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("不在了"), "got {said}");
    let contents = workspace_file::read(&file).expect("the file is read");
    assert_eq!(contents.folders.len(), 2, "the folder was not added");
    // The box stays open: the path can be written again.
    assert!(
        app.panels_state.add_folder_box.is_some(),
        "the box is still open"
    );
}

#[test]
fn a_folder_can_be_taken_out_of_the_workspace() {
    let (_, file) = a_workspace_file("workspace-remove");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);

    // The command lists the roots of the workspace.
    assert!(app.run_named_command("workspace.removeFolder"));
    let box_ = app
        .panels_state
        .remove_root_box
        .as_ref()
        .expect("the box lists the roots");
    assert_eq!(box_.roots().len(), 2);
    assert_eq!(
        box_.selected_root().map(|root| root.name.as_str()),
        Some("first")
    );

    // The second root is picked and taken out.
    app.handle_workspace_box_key(&named(NamedKey::ArrowDown), None);
    app.handle_workspace_box_key(&named(NamedKey::Enter), None);

    let names = the_names_of_the_tree(&app);
    assert!(!names.contains(&"乙".to_owned()), "got {names:?}");
    let contents = workspace_file::read(&file).expect("the file is read");
    assert_eq!(contents.folders.len(), 1);
    assert_eq!(contents.folders[0].path, "first");
    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("乙"), "got {said}");
}

#[test]
fn the_workspace_wins_over_the_folder() {
    let (_, file) = a_workspace_with_a_folder_that_has_settings(
        "folder-and-workspace",
        "{ \"editor.fontSize\": 20 }",
        "{ \"editor.fontSize\": 22 }",
    );
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.open_file(&file);

    assert_eq!(
        app.settings_state.zoom.percent,
        22.0 / 14.0 * 100.0,
        "the workspace says what the size is"
    );
    assert_eq!(
        app.settings_state.settings_in_force.source,
        workspace_settings::Source::Workspace
    );
}

#[test]
fn a_setting_of_the_folder_scope_is_written_into_the_folder() {
    let (directory, file) = a_workspace_file_with_settings("folder-write", "{}");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);
    app.open_settings();

    let page = app
        .settings_state
        .settings_page
        .as_mut()
        .expect("the page is open");
    page.set_scope(SettingScope::Folder);
    app.write_the_setting(settings::TAB_SIZE, &SettingValue::Number(8.0))
        .expect("the setting is written");

    let path = directory
        .join("first")
        .join(".vscode")
        .join("settings.json");
    let text = fs::read_to_string(&path).expect("the file is read");
    assert!(text.contains("editor.tabSize"), "got {text}");
    assert!(text.contains("8"), "got {text}");
}

#[test]
fn recent_projects_are_restored_for_the_empty_explorer() {
    let directory = scratch_dir("recent-projects");
    let session = directory.join("session.json");
    let selected = directory.join("project");
    fs::create_dir_all(&selected).unwrap();
    let mut first = NativeApplication::new(None).unwrap();
    first.set_session_path(session.clone());
    assert!(first.open_project_folder(&selected));
    assert!(first.open_project_folder(&selected));

    let mut second = NativeApplication::new(None).unwrap();
    second.set_session_path(session);
    assert_eq!(second.session_state.recent_projects, vec![selected.clone()]);
    let rows = second.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 300.0));
    assert!(
        rows.iter()
            .any(|row| row.action == SideBarAction::OpenFolder(selected.clone()))
    );
}

#[test]
fn project_roots_from_startup_are_added_to_recent_projects() {
    let directory = scratch_dir("recent-project-roots-from-startup");
    let session = directory.join("session.json");
    let project = directory.join("project");
    fs::create_dir_all(&project).unwrap();

    let mut first = NativeApplication::new(None).unwrap();
    first.set_session_path(session.clone());
    first.session_state.project_roots = vec![project.clone()];
    first.remember_current_project_roots();

    let mut second = NativeApplication::new(None).unwrap();
    second.set_session_path(session);
    assert_eq!(second.session_state.recent_projects, vec![project]);
}

#[test]
fn the_empty_explorer_opens_a_folder_and_keeps_its_root() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let panel = Rect::new(0.0, 0.0, 220.0, 300.0);
    let rows = app.sidebar_rows(panel);
    let button = rows
        .iter()
        .find(|row| {
            matches!(
                &row.action, SideBarAction::RunCommand(id) if id == "workspace.openFolder"
            )
        })
        .expect("the empty explorer offers a folder button");
    app.press_the_side_bar(button.rect.origin, panel, &[]);
    assert!(app.panels_state.add_folder_box.is_some());
    let root = scratch_dir("explorer-open-folder");
    let file = root.join("notes.txt");
    fs::write(&file, "notes").expect("the file is written");
    assert!(!app.open_project_folder(&file));
    assert!(app.explorer_state.tree.is_none());
    assert!(app.open_project_folder(&root));
    app.show_tree_of(&root.join("nested").join("notes.txt"));
    assert_eq!(app.explorer_state.tree.as_ref().unwrap().roots()[0], root);
}

#[test]
fn the_name_of_a_new_folder_is_typed_where_the_folder_will_stand() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let root = scratch_dir("explorer-new-folder-row");
    fs::create_dir(root.join("internal")).expect("the folder is made");
    fs::write(root.join("main.go"), "package worker\n").expect("the file is written");
    fs::write(root.join("internal").join("store.go"), "package store\n")
        .expect("the file is written");
    assert!(app.open_project_folder(&root));
    app.show_tree_of(&root.join("internal"));
    let panel = Rect::new(0.0, 0.0, 220.0, 300.0);

    // The folder that is selected is the one the entry goes into.
    app.explorer_pick(&root.join("internal"));
    app.open_explorer_edit("newFolder");
    assert!(app.explorer_state.explorer_edit.is_some());
    app.explorer_state
        .explorer_edit
        .as_mut()
        .expect("the box is open")
        .1
        .set_text("sqls");

    let rows = app.sidebar_rows(panel);
    let index = rows
        .iter()
        .position(|row| matches!(row.action, SideBarAction::Editing(_)))
        .expect("the name is typed in a row of the tree");
    let row = &rows[index];
    assert!(row.directory, "the mark in front of the name is a folder");
    assert_eq!(row.title, "sqls");
    assert!(
        rows[index - 1].title.ends_with("internal"),
        "the row stands inside the folder that is selected, first among its children"
    );
    assert_eq!(row.depth, rows[index - 1].depth + 1);
    assert!(
        rows.len() > index + 1,
        "the rows under the name move down: the row of the file that was there is still drawn"
    );
}

#[test]
fn the_name_of_a_new_file_goes_to_the_top_of_the_tree_when_nothing_is_selected() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let root = scratch_dir("explorer-new-file-row");
    fs::write(root.join("main.go"), "package worker\n").expect("the file is written");
    assert!(app.open_project_folder(&root));
    app.explorer_state.explorer_tree_state.clear_selection();
    app.open_explorer_edit("newFile");
    assert!(app.explorer_state.explorer_edit.is_some());
    app.explorer_state
        .explorer_edit
        .as_mut()
        .expect("the box is open")
        .1
        .set_text("notes.txt");

    let rows = app.sidebar_rows(Rect::new(0.0, 0.0, 220.0, 300.0));
    assert_eq!(rows[0].title, "notes.txt");
    assert!(!rows[0].directory, "a new file is marked as a file");
    assert!(matches!(rows[0].action, SideBarAction::Editing(_)));
    assert_eq!(rows[0].depth, 0);
}

#[test]
fn the_tree_and_the_text_take_the_same_key_by_turns() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let root = scratch_dir("explorer-f2");
    fs::write(root.join("main.go"), "package worker\n").expect("the file is written");
    assert!(app.open_project_folder(&root));
    app.explorer_pick(&root.join("main.go"));

    // The tree has the keys: F2 renames the file that is picked.
    app.explorer_state.explorer_focus = true;
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F2)).as_deref(),
        Some("explorer.rename")
    );
    assert_eq!(
        app.command_of_the_key(&character("c")).as_deref(),
        None,
        "Ctrl+C is read when the control key is held; a plain letter is no command"
    );

    // The text has them: the same key is the name at the caret.
    app.explorer_state.explorer_focus = false;
    assert_eq!(
        app.command_of_the_key(&named(NamedKey::F2)).as_deref(),
        Some("editor.rename")
    );
}

#[test]
fn the_tree_walks_with_the_arrow_keys() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let root = scratch_dir("explorer-arrows");
    fs::write(root.join("a.txt"), "one\n").expect("the file is written");
    fs::write(root.join("b.txt"), "two\n").expect("the file is written");
    assert!(app.open_project_folder(&root));
    app.explorer_state.explorer_focus = true;
    app.explorer_pick(&root.join("a.txt"));

    assert!(app.handle_explorer_key(&named(NamedKey::ArrowDown)));
    assert_eq!(app.explorer_primary(), Some(root.join("b.txt").as_path()));
    assert!(app.handle_explorer_key(&named(NamedKey::ArrowUp)));
    assert_eq!(app.explorer_primary(), Some(root.join("a.txt").as_path()));
    assert!(app.handle_explorer_key(&named(NamedKey::End)));
    assert_eq!(app.explorer_primary(), Some(root.join("b.txt").as_path()));

    // Esc gives the keyboard back to the text.
    assert!(app.handle_explorer_key(&named(NamedKey::Escape)));
    assert!(!app.explorer_state.explorer_focus);
    assert!(!app.handle_explorer_key(&named(NamedKey::ArrowDown)));
}

#[test]
fn ctrl_click_picks_more_than_one_row() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let root = scratch_dir("explorer-multi-pick");
    let first = root.join("one.txt");
    let second = root.join("two.txt");
    for file in [&first, &second] {
        fs::write(file, "x\n").expect("the file is written");
    }
    assert!(app.open_project_folder(&root));

    app.explorer_pick(&first);
    app.explorer_pick_more(&second);
    assert_eq!(
        app.explorer_state.explorer_tree_state.selected(),
        vec![first.clone(), second.clone()]
    );
    app.explorer_pick_more(&first);
    assert_eq!(
        app.explorer_state.explorer_tree_state.selected(),
        std::slice::from_ref(&second)
    );
}

#[test]
#[cfg(windows)]
fn a_deleted_file_can_be_put_back() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let root = scratch_dir("explorer-undo-delete");
    let file = root.join("notes.txt");
    fs::write(&file, "the notes\n").expect("the file is written");
    assert!(app.open_project_folder(&root));
    app.explorer_pick(&file);
    app.open_explorer_edit("delete");
    assert!(app.explorer_state.explorer_edit.is_some());

    app.finish_explorer_edit(ExplorerEdit::Delete(file.clone()), "")
        .expect("the file is deleted");
    assert!(!file.exists(), "the file is off the disk");
    assert_eq!(app.explorer_state.explorer_deleted.len(), 1);

    if !app.explorer_state.explorer_deleted[0].in_the_trash {
        // The machine has no trash for the place the file was in: the
        // file is gone, and the editor says so.
        eprintln!("skipping the put back: this machine has no trash for the file");
        return;
    }
    app.put_the_deleted_back();
    assert!(file.exists(), "the file is back where it was");
    assert_eq!(
        fs::read_to_string(&file).expect("the file is readable"),
        "the notes\n"
    );
    assert!(app.explorer_state.explorer_deleted.is_empty());
}

#[test]
fn a_double_click_does_not_immediately_close_an_explorer_directory() {
    let root = scratch_dir("explorer-directory-double-click");
    let source = root.join("src");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("main.rs"), "fn main() {}\n").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    assert!(app.open_project_folder(&root));

    app.toggle_explorer_directory(&source);
    app.toggle_explorer_directory(&source);

    let tree = app.explorer_state.tree.as_ref().unwrap();
    assert!(
        tree.nodes()
            .iter()
            .any(|node| node.path == source && node.expanded)
    );
    assert!(
        tree.nodes()
            .iter()
            .any(|node| node.path == source.join("main.rs"))
    );
}

#[test]
fn a_subdirectory_that_is_clicked_open_stays_open() {
    let root = scratch_dir("explorer-subdirectory-click");
    let tools = root.join("tools");
    let fixtures = tools.join("fixtures");
    fs::create_dir_all(&fixtures).unwrap();
    fs::write(fixtures.join("alpha.txt"), "a").unwrap();
    fs::write(tools.join("run.ps1"), "x").unwrap();
    fs::write(root.join("README.md"), "#").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    assert!(app.open_project_folder(&root));
    let panel = app
        .window_layout(Size::new(1280.0, 800.0))
        .sidebar_content();

    fn press_row(app: &mut NativeApplication, panel: Rect, path: &Path) {
        let rows = app.sidebar_rows(panel);
        let row = rows
            .iter()
            .find(|row| row.action == SideBarAction::ToggleDirectory(path.to_path_buf()))
            .unwrap_or_else(|| panic!("the row of {} is not there", path.display()));
        let point = Point {
            x: row.rect.origin.x + 30.0,
            y: row.rect.origin.y + row.rect.size.height / 2.0,
        };
        app.press_the_side_bar(point, panel, &[]);
    }

    press_row(&mut app, panel, &tools);
    let rows = app.sidebar_rows(panel);
    assert!(
        rows.iter()
            .any(|row| row.action == SideBarAction::ToggleDirectory(fixtures.clone())),
        "the child directory is shown once its parent is open"
    );

    press_row(&mut app, panel, &fixtures);
    assert!(
        app.explorer_state
            .tree
            .as_ref()
            .unwrap()
            .nodes()
            .iter()
            .any(|node| node.path == fixtures && node.expanded)
    );
    let rows = app.sidebar_rows(panel);
    assert!(
        rows.iter()
            .any(|row| row.action == SideBarAction::OpenFile(fixtures.join("alpha.txt"))),
        "the files of the child directory are shown"
    );

    // The explorer re-reads the folders it shows about once a second; that
    // must not close the directory the person just opened.
    app.explorer_state.explorer_refresh_at = None;
    app.poll_explorer_tree();
    assert!(
        app.explorer_state
            .tree
            .as_ref()
            .unwrap()
            .nodes()
            .iter()
            .any(|node| node.path == fixtures && node.expanded),
        "the directory stays open after the explorer refreshes itself"
    );
}

#[test]
fn the_folders_that_were_open_are_open_again_in_the_next_window() {
    // The editor makes the path of a project absolute before it opens it,
    // and Windows writes that path with its own separator. The path of the
    // check is made absolute the same way, so the two can be compared.
    let root =
        std::path::absolute(scratch_dir("explorer-open-folders")).expect("the path is absolute");
    fs::create_dir_all(root.join("src")).expect("the folder is there");
    fs::write(root.join("src").join("main.rs"), "fn main() {}\n").expect("the file is written");
    let session_path = scratch_dir("explorer-open-folders-session").join("session.json");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_session_path(session_path.clone());
    assert!(app.open_project_folder(&root));

    // The person opens the folder "src".
    app.toggle_explorer_directory(&root.join("src"));

    let session = app.session();
    assert_eq!(
        session.expanded,
        vec![root.join("src").to_string_lossy().to_string()],
        "the session says which folder was open"
    );
    assert!(
        session_path.is_file(),
        "the session is written into the file"
    );

    // The next window finds the folder open.
    let mut next = NativeApplication::new(None).expect("the application starts");
    assert!(next.open_project_folder(&root));
    next.explorer_state.expanded_paths = session.expanded.iter().map(PathBuf::from).collect();
    next.open_the_folders_that_were_open();

    assert!(
        next.explorer_state
            .tree
            .as_ref()
            .expect("the tree is there")
            .nodes()
            .iter()
            .any(|node| node.path == root.join("src") && node.expanded),
        "the folder is open in the next window too"
    );
}

#[test]
fn a_folder_that_was_closed_is_closed_in_the_next_window() {
    let root =
        std::path::absolute(scratch_dir("explorer-closed-folders")).expect("the path is absolute");
    fs::create_dir_all(root.join("src")).expect("the folder is there");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_session_path(scratch_dir("explorer-closed-folders-session").join("session.json"));
    assert!(app.open_project_folder(&root));

    app.toggle_explorer_directory(&root.join("src"));
    // A second press of the same folder right away is a double click and
    // is left alone, so the tree is closed directly: that is what a press
    // a moment later does.
    app.explorer_state
        .tree
        .as_mut()
        .expect("the tree is there")
        .toggle(&root.join("src"));
    app.the_tree_changed();

    assert!(
        app.session().expanded.is_empty(),
        "the folder was closed, so nothing is remembered"
    );
}

#[test]
fn the_filter_box_is_closed_by_escape() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.toggle_the_filter_of_the_tree();
    assert!(
        app.explorer_state.explorer_filter.is_some(),
        "the box is open"
    );

    assert!(app.handle_the_filter_of_the_tree(&named(NamedKey::Escape), None));
    assert!(
        app.explorer_state.explorer_filter.is_none(),
        "the escape key closes the box"
    );
}

#[test]
fn the_command_of_the_filter_opens_the_box() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.run_named_command("explorer.toggleFilter");
    assert!(
        app.explorer_state.explorer_filter.is_some(),
        "the command of the panel opens the box"
    );
    app.run_named_command("explorer.toggleFilter");
    assert!(
        app.explorer_state.explorer_filter.is_none(),
        "the command closes the box again"
    );
}

#[test]
fn a_letter_typed_in_the_tree_goes_into_the_filter() {
    let root = scratch_dir("explorer-filter-letter");
    fs::write(root.join("main.rs"), "fn main() {}\n").expect("the file is written");
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.open_project_folder(&root));
    app.explorer_state.explorer_focus = true;

    assert!(app.handle_explorer_key(&character("m")));
    let box_ = app
        .explorer_state
        .explorer_filter
        .as_ref()
        .expect("the box is open");
    assert_eq!(box_.text(), "m", "the letter is in the box");
    assert!(
        !app.explorer_state.explorer_focus,
        "the keyboard is in the box now"
    );
}

#[test]
fn the_row_under_the_pointer_is_the_place_the_file_would_land_in() {
    let root =
        std::path::absolute(scratch_dir("explorer-drop-target")).expect("the path is absolute");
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

    // Nothing is being dragged: there is no place where a file would land.
    app.cursor = Some(Point {
        x: target.rect.origin.x + 10.0,
        y: target.rect.origin.y + 4.0,
    });
    app.remember_the_drop_target(panel);
    assert!(app.explorer_state.explorer_drop_target.is_none());

    app.explorer_state.explorer_drag = Some((root.join("note.txt"), source.rect.origin));
    app.remember_the_drop_target(panel);
    assert_eq!(
        app.explorer_state.explorer_drop_target,
        Some(root.join("dest")),
        "the row under the pointer is the place the file would land in"
    );
}

#[test]
fn opening_a_file_inside_the_tree_keeps_the_folders_above_it() {
    let root = scratch_dir("explorer-open-inside-tree");
    let vendor = root.join("vendor");
    let fuzzy = vendor.join("vscode-fuzzy");
    fs::create_dir_all(&fuzzy).unwrap();
    let file = fuzzy.join("charCode.ts");
    fs::write(&file, "export const enum CharCode {}\n").unwrap();
    fs::write(root.join("README.md"), "#").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    assert!(app.open_file(&root.join("README.md")));
    assert_eq!(app.explorer_state.tree.as_ref().unwrap().roots()[0], root);
    let panel = app
        .window_layout(Size::new(1280.0, 800.0))
        .sidebar_content();

    // The person clicks down the tree to the file: the folders they
    // opened to get there stay in the tree.
    press_tree_row(&mut app, panel, &vendor);
    press_tree_row(&mut app, panel, &fuzzy);
    press_tree_row(&mut app, panel, &file);
    assert_eq!(app.pane_mut().document.as_ref().unwrap().path(), file);

    assert_eq!(
        app.explorer_state.tree.as_ref().unwrap().roots()[0],
        root,
        "opening the file does not move the tree to the folder of the file"
    );
    let rows = app.sidebar_rows(panel);
    assert!(
        rows.iter()
            .any(|row| row.action == SideBarAction::ToggleDirectory(vendor.clone())),
        "the folder that was opened to reach the file is still a row"
    );
    assert!(
        rows.iter()
            .any(|row| row.action == SideBarAction::ToggleDirectory(fuzzy.clone())),
        "the folder of the file is still a row"
    );
}

#[test]
fn explorer_copy_move_and_refresh_preserve_open_dirty_files() {
    let root = scratch_dir("explorer-copy-move-sync");
    let source = root.join("from.txt");
    let dest = root.join("destination");
    fs::create_dir_all(&dest).unwrap();
    fs::write(&source, "original").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    assert!(app.open_project_folder(&root));
    assert!(app.open_file(&source));
    assert!(app.transfer_explorer_entry(&source, &dest, false));
    assert!(!app.transfer_explorer_entry(&source, &dest, false));
    assert_eq!(
        fs::read_to_string(dest.join("from.txt")).unwrap(),
        "original"
    );
    let moving = root.join("movable.txt");
    fs::write(&moving, "disk").unwrap();
    assert!(app.open_file(&moving));
    app.editor_mut().insert("dirty").unwrap();
    assert!(!app.transfer_explorer_entry(&moving, &dest, true));
    assert!(moving.exists());
    let external = root.join("external.txt");
    fs::write(&external, "new from outside").unwrap();
    app.explorer_state.explorer_refresh_at = None;
    assert!(app.poll_explorer_tree());
    assert!(
        app.explorer_state
            .tree
            .as_ref()
            .unwrap()
            .contains(&external)
    );
    assert!(app.transfer_explorer_entry(&external, &dest, true));
    assert!(!external.exists());
    assert!(dest.join("external.txt").exists());
}

#[test]
fn explorer_file_operations_create_rename_and_delete_inside_the_project() {
    let root = scratch_dir("explorer-file-operations");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.explorer_state.tree = Some(FileForest::single(root.clone()));

    let file = app
        .finish_explorer_edit(ExplorerEdit::NewFile(root.clone()), "note.txt")
        .expect("the file is created")
        .expect("the created path is returned");
    assert!(file.is_file());

    let renamed = app
        .finish_explorer_edit(ExplorerEdit::Rename(file), "renamed.txt")
        .expect("the file is renamed")
        .expect("the renamed path is returned");
    assert!(renamed.is_file());

    app.finish_explorer_edit(ExplorerEdit::Delete(renamed.clone()), "")
        .expect("the file is deleted");
    assert!(!renamed.exists());
}

#[test]
fn explorer_creates_a_folder_and_refuses_to_overwrite_it() {
    let root = scratch_dir("explorer-folder-operations");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.explorer_state.tree = Some(FileForest::single(root.clone()));

    let folder = app
        .finish_explorer_edit(ExplorerEdit::NewFolder(root.clone()), "src")
        .expect("the folder is created")
        .expect("the created path is returned");
    assert!(folder.is_dir());
    assert!(
        app.finish_explorer_edit(ExplorerEdit::NewFolder(root), "src")
            .is_err(),
        "an existing folder is not overwritten"
    );
}

/// The file the index of the meaning is written to.
#[test]
fn the_cache_of_a_project_is_in_a_folder_of_its_own() {
    let directory = scratch_dir("semantic-index-path");
    let project = scratch_project("semantic-index-path-project");
    let file = project.join("main.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.settings_state.settings_path = Some(directory.join("settings.json"));

    let path = app
        .the_path_of_the_semantic_index()
        .expect("the path is there");

    assert_eq!(path.file_name().unwrap(), "semantic.index");
    assert_eq!(
        path.parent().unwrap().parent().unwrap(),
        directory.join("workspaces").as_path(),
        "every project has a cache of its own, next to the settings of the person"
    );
}

#[test]
fn the_project_of_a_workspace_file_is_the_folders_it_names() {
    let directory = scratch_dir("semantic-index-workspace");
    let one = directory.join("one");
    let two = directory.join("two");
    fs::create_dir_all(&one).unwrap();
    fs::create_dir_all(&two).unwrap();
    let workspace = directory.join("project.code-workspace");
    fs::write(
        &workspace,
        "{ \"folders\": [ { \"path\": \"one\" }, { \"path\": \"two\" } ] }",
    )
    .unwrap();

    let roots = the_roots_of_the_project(Some(workspace.as_path()));

    assert_eq!(
        roots,
        vec![one, two],
        "a workspace file names its own folders: the folder it stands in is not the project"
    );
}

#[test]
fn the_two_indexes_of_a_project_are_in_one_folder() {
    let directory = scratch_dir("symbol-index-and-semantic");
    let project = scratch_project("symbol-index-and-semantic-project");
    let file = project.join("main.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.settings_state.settings_path = Some(directory.join("settings.json"));

    let symbols = app
        .the_path_of_the_symbol_index()
        .expect("the path is there");
    let meaning = app
        .the_path_of_the_semantic_index()
        .expect("the path is there");

    assert_eq!(
        symbols.parent(),
        meaning.parent(),
        "the caches of one project are in one folder"
    );
}

#[test]
fn the_tree_of_the_files_takes_the_focus_but_not_the_text() {
    let mut app = app_with_file("the-tree-takes-the-focus");
    app.explorer_state.explorer_focus = true;
    assert_eq!(
        app.the_keyboard(),
        Keyboard::Explorer,
        "the tree of the files has the keyboard"
    );
    // The automatic save that waits for the focus to leave does not count
    // the tree: the person is still in the document, only walking the rows
    // of the tree.
    assert!(
        app.the_editor_has_the_keyboard(),
        "the text is still the text of the document"
    );
    // The keys of the commands do count it: the editor does not have the
    // focus while the tree has it.
    let keys = app.command_context_keys(&app.command_context());
    assert_eq!(
        keys.get("editorFocus"),
        Some(&ContextValue::Bool(false)),
        "the editor does not have the focus"
    );
}
