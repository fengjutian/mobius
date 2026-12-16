use super::*;

#[test]
fn a_window_without_a_renderer_has_not_lost_its_device() {
    // The check that decides whether the renderer is made again asks the
    // renderer first: a window that has no renderer at all has no device
    // to lose.
    let app = NativeApplication::new(None).expect("the application starts");
    assert!(!app.renderer_of_the_front_window_is_lost());
}

#[test]
fn a_renderer_cannot_be_made_again_without_a_window() {
    // There is no window to draw on, so there is no renderer to make: the
    // editor says nothing and carries on.
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(!app.rebuild_the_renderer());
}

#[test]
fn an_editor_without_a_device_does_not_lose_one() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let folder = crate::testing::scratch_dir("device-loss-no-device");
    let trigger = folder.join("go");
    std::fs::write(&trigger, "go").expect("the file that sets the fault off is written");
    app.fault = fault::DeviceLoss::armed(trigger, folder.join("report.json"));

    // There is no window here, so there is no device to lose: the fault
    // waits for one instead of going off.
    app.fire_the_device_loss_fault();

    let text = app.panes[front_tab(&app.groups)].editor.text();
    assert!(!text.contains(fault::MARKER), "got {text}");
}

#[test]
fn the_fault_puts_the_work_that_was_not_saved_into_the_document() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let folder = crate::testing::scratch_dir("device-loss-fault");
    let trigger = folder.join("go");
    std::fs::write(&trigger, "go").expect("the file that sets the fault off is written");
    app.fault = fault::DeviceLoss::armed(trigger, folder.join("report.json"));

    // There is no window here, so there is no device to destroy: the
    // work that is not saved is put in all the same.
    app.put_the_unsaved_work_in();

    let pane = &app.panes[front_tab(&app.groups)];
    let text = pane.editor.text();
    assert!(text.contains(fault::MARKER), "got {text}");
    assert!(
        pane.is_dirty(),
        "the work of the person is not on the disk yet"
    );
}

#[test]
fn the_report_of_the_fault_says_that_the_device_did_not_come_back() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let folder = crate::testing::scratch_dir("device-loss-report");
    let trigger = folder.join("go");
    let report = folder.join("report.json");
    std::fs::write(&trigger, "go").expect("the file that sets the fault off is written");
    app.fault = fault::DeviceLoss::armed(trigger, report.clone());

    // There is no window here, so there is no device to destroy: the
    // fault is set off by hand.
    app.put_the_unsaved_work_in();
    let snapshot = app.the_snapshot_of_the_front_document();
    app.fault.fired(snapshot);
    // There is no window, so there is no device to make again. The report
    // says so instead of saying nothing at all.
    assert!(!app.rebuild_the_renderer());

    let written = std::fs::read_to_string(&report).expect("the report is written");
    let value: serde_json::Value = serde_json::from_str(&written).expect("the report is JSON");
    assert_eq!(value["lost"], true, "got {written}");
    assert_eq!(value["recovered"], false, "got {written}");
    assert_eq!(value["textKept"], true, "got {written}");
    assert_eq!(value["dirtyKept"], true, "got {written}");
    assert_eq!(value["passed"], false, "got {written}");
}

#[test]
fn a_key_the_window_could_not_name_is_read_from_its_code() {
    // A machine with a Chinese input method does not name the keys that
    // are pressed with Ctrl and Alt. The shortcuts have to work there too.
    assert_eq!(key_letter(&unnamed(0x41)), Some('A'));
    assert_eq!(key_letter(&unnamed(0x31)), Some('1'));
    assert_eq!(key_letter(&unnamed(0x0d)), None);
}

#[test]
fn a_file_that_is_opened_later_is_drawn_at_the_size_of_the_window() {
    let directory = scratch_dir("zoom-later");
    let first = directory.join("first.rs");
    let second = directory.join("second.rs");
    fs::write(&first, "one\ntwo").unwrap();
    fs::write(&second, "three\nfour").unwrap();
    let mut app = NativeApplication::new(Some(first)).expect("the application starts");
    app.settings_state.settings_path = Some(directory.join("settings.json"));
    app.run_named_command("view.zoomIn");

    assert!(app.open_file(&second));
    let last = app.panes.len() - 1;
    assert_eq!(
        app.panes[last].view.zoom().percent,
        110.0,
        "the file that is opened later is drawn at the size of the window"
    );
}

#[test]
fn an_unsupported_file_is_refused_without_opening_a_tab() {
    let directory = scratch_dir("unsupported-file");
    let file = directory.join("program.bin");
    fs::write(&file, b"\x00\x01\x02\x03").unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");
    let before = app.tabs_state.tabs.len();

    assert!(!app.open_file(&file));

    assert_eq!(app.tabs_state.tabs.len(), before);
    assert!(
        app.status
            .as_deref()
            .is_some_and(|status| status.contains(".bin")),
        "got {:?}",
        app.status
    );
    assert_eq!(app.toasts.the_visible().len(), 1);
    assert!(app.toasts.the_visible()[0].text.contains(".bin"));
}

#[test]
fn a_zip_file_opens_as_a_read_only_directory_listing() {
    use std::io::Write;

    let directory = scratch_dir("zip-read-only");
    let file = directory.join("archive.zip");
    let cursor = std::io::Cursor::new(Vec::new());
    let mut archive = zip::ZipWriter::new(cursor);
    archive
        .start_file("folder/notes.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    archive.write_all(b"hello").unwrap();
    fs::write(&file, archive.finish().unwrap().into_inner()).unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");

    assert!(app.open_file(&file), "got {:?}", app.status);
    let pane = &app.panes[front_tab(&app.groups)];
    assert!(pane.editor.text().contains("folder/notes.txt"));
    assert!(pane.editor.text().contains("5"));
    assert!(pane.read_only);
    assert!(!pane.is_dirty());
}

#[test]
fn office_file_extensions_are_supported() {
    for name in [
        "a.doc", "a.docx", "a.docm", "a.xls", "a.xlsx", "a.xlsm", "a.xlsb", "a.ppt", "a.pptx",
        "a.pptm",
    ] {
        assert!(
            crate::app_session::is_office_document(Path::new(name)),
            "{name}"
        );
    }
    assert!(crate::app_session::is_zip_archive(Path::new("a.ZIP")));
}

#[test]
fn an_office_file_that_cannot_be_read_uses_a_message_and_does_not_open() {
    let directory = scratch_dir("broken-office-message");
    let file = directory.join("broken.xls");
    fs::write(&file, b"not an Excel document").unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");
    let before = app.tabs_state.tabs.len();

    assert!(!app.open_file(&file));

    assert_eq!(app.tabs_state.tabs.len(), before);
    assert_eq!(app.toasts.the_visible().len(), 1);
    assert!(app.toasts.the_visible()[0].text.contains("broken.xls"));
}

#[test]
fn a_plain_text_file_still_opens() {
    let directory = scratch_dir("supported-text-file");
    let file = directory.join("notes.txt");
    fs::write(&file, "hello\n").unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");

    assert!(app.open_file(&file));
    assert_eq!(app.editor().text(), "hello\n");
}

#[test]
fn a_docx_file_opens_as_extracted_read_only_text() {
    use std::io::Write;

    let directory = scratch_dir("docx-read-only");
    let file = directory.join("letter.docx");
    let cursor = std::io::Cursor::new(Vec::new());
    let mut archive = zip::ZipWriter::new(cursor);
    let options = zip::write::SimpleFileOptions::default();
    archive.start_file("[Content_Types].xml", options).unwrap();
    archive.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#).unwrap();
    archive.start_file("_rels/.rels", options).unwrap();
    archive.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#).unwrap();
    archive.start_file("word/document.xml", options).unwrap();
    archive.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Hello from Word</w:t></w:r></w:p><w:sectPr/></w:body></w:document>"#).unwrap();
    let bytes = archive.finish().unwrap().into_inner();
    fs::write(&file, bytes).unwrap();
    let mut app = NativeApplication::new(None).expect("the application starts");

    assert!(app.open_file(&file), "got {:?}", app.status);
    let pane = &app.panes[front_tab(&app.groups)];
    assert!(pane.editor.text().contains("Hello from Word"));
    assert!(pane.read_only);
    assert!(!pane.is_dirty());

    let started_with_word = NativeApplication::new(Some(file)).expect("the application starts");
    let pane = &started_with_word.panes[front_tab(&started_with_word.groups)];
    assert!(pane.editor.text().contains("Hello from Word"));
    assert!(pane.read_only);
}

#[test]
fn the_window_says_what_it_is_in_words() {
    let directory = scratch_project("accessibility-tree");
    let file = directory.join("main.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let app = NativeApplication::new(Some(file)).expect("the application starts");

    let tree = app.the_accessibility_tree();
    let text = tree.to_text();
    assert!(text.contains("窗口：Möbius Editor"), "got {text}");
    assert!(text.contains("编辑器：main.rs"), "got {text}");
    assert!(text.contains("状态栏"), "got {text}");
    assert!(tree.count() >= 5, "the window has its parts");
}

#[test]
fn the_accessible_view_says_what_is_in_the_window() {
    let mut app = app_with_body("one\ntwo\n");
    app.status = Some("好了".to_owned());
    app.show_the_accessibility_view();

    let pane = app.panes.last().expect("the view is open");
    assert!(pane.read_only, "the view is a picture, not a document");
    let said = pane.editor.text();
    assert!(said.contains("窗口"), "got {said}");
    assert!(said.contains("状态栏"), "got {said}");
    assert!(
        said.contains("好了"),
        "the state line is in the view: {said}"
    );
}

#[test]
fn the_numbers_of_the_window_say_what_the_window_is_in_words() {
    let app = app_with_body("one\n");
    let scale = 1.0;
    let layout = app.window_layout(app.window_size(scale));
    let numbers = app.the_numbers_of_the_layout(&layout);

    assert!(
        numbers["accessibility"]["text"]
            .as_str()
            .is_some_and(|text| text.contains("窗口")),
        "got {}",
        numbers["accessibility"]
    );
    assert!(numbers["accessibility"]["parts"].as_u64().unwrap_or(0) >= 5);
}

#[test]
fn the_work_that_is_not_saved_is_kept_in_a_backup() {
    let directory = scratch_dir("hot-exit-backup");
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
    let written = hot_exit::read_all(&folder);
    assert_eq!(written.len(), 1, "the work is in a backup");
    assert_eq!(written[0].path, file);
    assert_eq!(written[0].text, "edited original\n");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "original\n",
        "the file on the disk is not touched"
    );
}

#[test]
fn a_backup_of_a_file_that_is_gone_is_not_put_back() {
    let directory = scratch_dir("hot-exit-gone");
    let backups = directory.join("backups");
    let gone = directory.join("gone.txt");
    hot_exit::write(&hot_exit::folder_for(&backups, &[]), &gone, "the work\n", 1)
        .expect("the backup is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_hot_exit_folder(backups);
    app.settings_state.hot_exit_mode = hot_exit::Mode::OnExit;

    let restored = app.restore_the_hot_exit();

    assert_eq!(restored, 0, "a file that is not there is not opened");
    assert_eq!(
        app.tabs_state.tabs.len(),
        1,
        "there is always a tab to type into"
    );
}

#[test]
fn a_file_that_was_changed_while_the_work_was_in_the_backup_is_said_out_loud() {
    let directory = scratch_dir("hot-exit-changed");
    let backups = directory.join("backups");
    let file = directory.join("file.txt");
    fs::write(&file, "original\n").unwrap();
    // The backup was made when the file was last changed at the time one
    // — a file that was changed after that is a file that somebody else
    // had a hand in.
    fs::create_dir_all(hot_exit::folder_for(&backups, &[])).unwrap();
    let data = serde_json::to_vec(&serde_json::json!({
        "path": file.to_string_lossy().into_owned(),
        "text": "the work that was not saved\n",
        "at": 1,
        "mtime": 1,
    }))
    .unwrap();
    fs::write(
        hot_exit::folder_for(&backups, &[]).join(hot_exit::file_name_of(&file)),
        data,
    )
    .unwrap();

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_hot_exit_folder(backups);
    app.settings_state.hot_exit_mode = hot_exit::Mode::OnExit;

    app.restore_the_hot_exit();

    let said = app.status.clone().expect("the editor says what happened");
    assert!(said.contains("被改过"), "got {said}");
    assert_eq!(app.editor().text(), "the work that was not saved\n");
}

#[test]
fn a_workspace_that_is_opened_on_the_command_line_is_the_tree_of_the_window() {
    let (_, file) = a_workspace_file("workspace-argument");

    let app = NativeApplication::new(Some(file)).expect("the application starts");

    assert_eq!(
        the_names_of_the_tree(&app),
        vec!["first", "one.txt", "乙", "two.txt"]
    );
    assert_eq!(app.sidebar_title(), "project");
}

#[test]
fn the_shape_of_the_window_is_remembered() {
    let directory = scratch_dir("split-shape");
    let first = directory.join("first.rs");
    let second = directory.join("second.rs");
    let third = directory.join("third.rs");
    fs::write(&first, "one\n").unwrap();
    fs::write(&second, "two\n").unwrap();
    fs::write(&third, "three\n").unwrap();

    let mut app = NativeApplication::new(Some(first.clone())).expect("the application starts");
    // A column with a file of its own in it: the file is opened in the
    // column that has the keyboard.
    app.run_named_command("view.splitRight");
    app.open_file(&second);
    app.run_named_command("view.splitDown");
    app.open_file(&third);
    assert_eq!(app.groups.len(), 3, "the window has three columns now");

    let session = app.session();
    assert_eq!(session.columns.len(), 3, "the three columns are remembered");
    let shape = session.shape.as_ref().expect("the shape is remembered");
    assert_eq!(shape.leaves(), 3);
    assert!(
        shape.has_stacked(),
        "the shape says the window is divided downwards"
    );

    // A window that is put back has the same shape.
    let mut other = NativeApplication::new(None).expect("the application starts");
    let notes = other.resume(&session);
    assert!(notes.is_empty(), "got {notes:?}");
    assert_eq!(other.groups.len(), 3, "the window is split again");
    assert!(other.groups.has_stacked(), "the shape came back with it");
}

#[test]
fn the_session_of_the_window_says_what_is_open() {
    let directory = scratch_dir("session-shape");
    let first = directory.join("first.txt");
    let second = directory.join("second.txt");
    fs::write(&first, "one\n").expect("the file is written");
    fs::write(&second, "two\n").expect("the file is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&first);
    app.open_file(&second);

    let session = app.session();
    assert_eq!(session.files.len(), 2);
    assert_eq!(session.columns.len(), 1);
    assert_eq!(session.columns[0].tabs, vec![0, 1]);
    assert_eq!(session.columns[0].front, 1, "the second file is in front");
    assert_eq!(session.active, 0);
}

#[test]
fn a_file_of_the_session_that_is_gone_is_left_out_and_named() {
    let directory = scratch_dir("session-gone");
    let there = directory.join("there.txt");
    fs::write(&there, "here\n").expect("the file is written");
    let missing = directory.join("gone.txt");

    let mut app = NativeApplication::new(None).expect("the application starts");
    let session = Session {
        workspace: None,
        files: vec![
            session::OpenFile::new(missing.to_string_lossy().to_string()),
            session::OpenFile::new(there.to_string_lossy().to_string()),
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
    assert_eq!(notes.len(), 1, "got {notes:?}");
    assert!(notes[0].contains("gone.txt"), "got {notes:?}");
    assert_eq!(
        app.tabs_state.tabs.len(),
        1,
        "the file that is there is open"
    );
}

#[test]
fn opening_a_file_writes_the_session_when_there_is_a_place_for_it() {
    let directory = scratch_dir("session-write");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\n").expect("the file is written");
    let path = directory.join(session::FILE_NAME);

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_session_path(path.clone());
    app.open_file(&file);

    let loaded = session::read(&path);
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    assert_eq!(loaded.session.files.len(), 1);
    assert_eq!(
        loaded.session.files[0].path,
        file.to_string_lossy().to_string()
    );
}

#[test]
fn saving_an_unchanged_session_does_not_rewrite_its_files() {
    let directory = scratch_dir("session-write-cache");
    let path = directory.join(session::FILE_NAME);
    let layout = directory.join("workbench-layout.json");
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_session_path(path.clone());
    app.save_session();

    for file in [&path, &layout] {
        fs::OpenOptions::new()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
    }
    app.save_session();
    for file in [&path, &layout] {
        assert_eq!(
            fs::metadata(file).unwrap().modified().unwrap(),
            std::time::UNIX_EPOCH
        );
    }

    fs::remove_file(&path).unwrap();
    fs::remove_file(&layout).unwrap();
    app.save_session();
    assert!(path.is_file());
    assert!(layout.is_file());
}

#[test]
fn a_window_with_no_place_for_a_session_writes_nothing() {
    let directory = scratch_dir("session-nowhere");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\n").expect("the file is written");

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.open_file(&file);
    assert!(
        !directory.join(session::FILE_NAME).exists(),
        "nothing was written"
    );
}

#[test]
fn a_session_that_cannot_be_written_is_said_out_loud() {
    let directory = scratch_dir("session-unwritable");
    let file = directory.join("notes.txt");
    fs::write(&file, "one\n").expect("the file is written");
    // The place of the session is a folder: writing there cannot work.
    let path = directory.join("a-folder");
    fs::create_dir_all(&path).expect("the folder is made");

    let mut app = NativeApplication::new(None).expect("the application starts");
    app.set_session_path(path);
    app.open_file(&file);
    let said = app.status.clone().unwrap_or_default();
    assert!(said.contains("没有记住"), "got {said}");
}

#[test]
fn the_files_of_a_window_that_is_put_back_are_not_remembered() {
    let directory = scratch_dir("recent-resume");
    let session = directory.join(session::FILE_NAME);
    let file = directory.join("main.rs");
    fs::write(&file, "one\n").unwrap();
    let mut app = NativeApplication::new(None).unwrap();
    app.set_session_path(session);

    let window = Session {
        workspace: None,
        files: vec![session::OpenFile::new(file.to_string_lossy().to_string())],
        columns: vec![session::Column {
            tabs: vec![0],
            front: 0,
        }],
        active: 0,
        shape: None,
        expanded: Vec::new(),
    };
    app.resume(&window);

    assert!(
        app.session_state.recent.files.is_empty(),
        "the file of a window that is put back was not opened now: {:?}",
        app.session_state.recent.files
    );
}

#[test]
fn a_mistake_is_said_in_the_corner_of_the_window() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.refuse("保存不了这个文件");
    assert_eq!(
        app.toasts.the_visible().len(),
        1,
        "the mistake is on the screen"
    );
    assert_eq!(app.toasts.the_visible()[0].text, "保存不了这个文件");
    // The bell says that there is something that has not been read.
    let bar = app.status_bar_text();
    let bell = bar.bell.expect("the bar has a bell");
    assert_eq!(bell.unread, 1);
}
