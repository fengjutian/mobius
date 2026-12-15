use super::*;

#[test]
fn source_control_loads_an_open_repository_folder_without_an_editor_file() {
    let Some((root, _)) = git_project("git-sidebar-folder-only") else {
        return;
    };
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.layout_state
        .sidebar
        .show(Section::Builtin(Activity::SourceControl));
    assert!(app.open_project_folder(&root));
    assert!(app.git_state.panel_load.is_some());
    wait_for_git_panel_load(&mut app);
    let status = app
        .git_state
        .source_control
        .as_ref()
        .expect("repository loaded");
    assert!(status.entries.is_empty());
    assert_eq!(
        app.the_repository_of_the_open_file().as_deref(),
        Some(root.as_path())
    );
}

#[test]
fn a_pending_git_load_does_not_reopen_the_panel_after_switching_to_search() {
    let Some((_, file)) = git_project("git-panel-stale") else {
        return;
    };
    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.open_git_panel();
    assert!(app.git_state.panel_load.is_some());
    assert!(app.git_state.git.is_none());

    app.open_search_panel(false);
    wait_for_git_panel_load(&mut app);
    assert!(app.git_state.git.is_none());
    assert!(app.search_state.search.is_some());
}

#[test]
fn the_git_panel_opens_and_shows_what_changed() {
    let Some((_, file)) = git_project("git-panel") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);

    let panel = app.git_state.git.as_ref().expect("the panel is open");
    assert_eq!(panel.entries.len(), 1, "the changed file is in the panel");
    assert_eq!(panel.entries[0].path, "notes.txt");
    assert!(!panel.entries[0].staged, "the change is not staged yet");
    assert!(
        panel.diff.contains("the second line"),
        "the difference is in the panel: {}",
        panel.diff
    );
}

#[test]
fn the_letter_s_stages_the_file_that_is_picked() {
    let Some((_, file)) = git_project("git-stage-key") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    assert!(app.handle_git_key(&character("s"), None));

    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert!(panel.entries[0].staged, "the change is staged");
}

#[test]
fn the_letter_a_changes_the_message_of_the_last_commit() {
    let Some((directory, file)) = git_project("git-amend-panel") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    // The letter a asks for the new message of the last commit.
    app.handle_git_key(&character("a"), None);
    assert!(
        app.git_state.commit_box.is_some(),
        "the box asks for the message"
    );
    app.handle_git_key(&character("n"), None);
    app.handle_git_key(&character("e"), None);
    app.handle_git_key(&named(NamedKey::Enter), None);

    let commits = git::commits(&directory, 1).expect("the commits are read");
    assert_eq!(
        commits[0].message, "ne",
        "the message of the last commit changed"
    );
    // There is still only one commit: it was made again, not made twice.
    assert_eq!(
        git::commits(&directory, 10)
            .expect("the commits are read")
            .len(),
        1
    );
}

#[test]
fn the_message_of_a_commit_is_remembered() {
    let Some((directory, file)) = git_project("git-commit-message") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    // The file goes into the staging area.
    app.handle_git_key(&character("s"), None);
    // The letter c opens the box that asks for the message.
    app.handle_git_key(&character("c"), None);
    assert!(
        app.git_state.commit_box.is_some(),
        "the box asks for the message"
    );
    app.handle_git_key(&character("fix: 修好空指针"), None);
    app.handle_git_key(&named(NamedKey::Enter), None);

    let commits = git::commits(&directory, 1).expect("the commits are read");
    assert_eq!(commits[0].message, "fix: 修好空指针", "the commit is made");
    // The message is remembered: the next commit of this repository may
    // want the same words.
    let root = app
        .the_root_of_the_session()
        .expect("the repository is there");
    assert_eq!(
        app.session_state.commit_messages.the_messages_of(&root),
        &["fix: 修好空指针".to_owned()]
    );
}

#[test]
fn the_answer_of_another_question_does_not_land_in_the_box() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.git_state.waiting_for_the_message = true;

    // Another question is asked: the box is not waiting for its answer.
    app.start_agent_turn_with_prompt("hello".to_owned());
    assert!(
        !app.git_state.waiting_for_the_message,
        "the box is not waiting for an answer that is not its own"
    );
}

#[test]
fn the_letter_z_puts_the_changes_away_and_x_takes_them_back() {
    let Some((_, file)) = git_project("git-stash-panel") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    app.handle_git_key(&character("z"), None);

    // The changes are not on the disk any more.
    let text = fs::read_to_string(&file).expect("the file is read");
    assert_eq!(text.replace("\r\n", "\n"), "the first line\n");
    // The panel says that something is waiting.
    let put_away = {
        let panel = app.git_state.git.as_ref().expect("the panel is open");
        panel.stashes.len()
    };
    assert_eq!(put_away, 1, "one thing is put away");

    // The changes come back.
    app.handle_git_key(&character("x"), None);
    let text = fs::read_to_string(&file).expect("the file is read");
    assert_eq!(text.replace("\r\n", "\n"), "the second line\n");
}

#[test]
fn a_branch_can_be_merged_from_the_panel() {
    let Some((_, file)) = git_project_with_two_branches("git-merge-panel") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    // The letter b opens the page of the branches.
    app.handle_git_key(&character("b"), None);
    let place = {
        let panel = app.git_state.git.as_ref().expect("the panel is open");
        the_place_of_the_branch(panel, "other").expect("the branch is there")
    };
    for _ in 0..place {
        app.handle_git_key(&named(NamedKey::ArrowDown), None);
    }
    // The letter m merges the branch that is picked.
    app.handle_git_key(&character("m"), None);
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("合并不了"), "got {status}");

    // The merge that did not finish can be taken back.
    app.handle_git_key(&character("b"), None);
    app.handle_git_key(&character("k"), None);
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("放回来了"), "got {status}");
}

#[test]
fn the_three_sides_are_shown_when_two_branches_are_compared() {
    let Some((_, file)) = git_project_with_two_branches("git-three-ways-panel") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    app.handle_git_key(&character("b"), None);
    let place = {
        let panel = app.git_state.git.as_ref().expect("the panel is open");
        the_place_of_the_branch(panel, "other").expect("the branch is there")
    };
    for _ in 0..place {
        app.handle_git_key(&named(NamedKey::ArrowDown), None);
    }
    // The letter d shows the three sides of the change.
    app.handle_git_key(&character("d"), None);

    let panel = app.git_state.git.as_ref().expect("the panel is open");
    let three = panel
        .three_ways
        .as_ref()
        .expect("the three sides are there");
    assert!(
        !three.base.is_empty(),
        "the two branches have a commit in common"
    );
    assert!(three.ours.contains("our line"), "got {}", three.ours);
    assert!(!three.ours.contains("their line"), "got {}", three.ours);
    assert!(three.theirs.contains("their line"), "got {}", three.theirs);
    assert!(!three.theirs.contains("our line"), "got {}", three.theirs);
}

#[test]
fn the_enter_key_opens_the_pieces_of_the_change_of_the_file_that_is_picked() {
    let Some((_, file)) = git_project_with_two_changes("git-hunks-page") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    assert!(app.handle_git_key(&named(NamedKey::Enter), None));

    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert_eq!(panel.view(), GitView::Hunks, "the pieces are shown");
    assert_eq!(panel.hunks.len(), 2, "the change has two pieces");
}

#[test]
fn one_piece_of_the_change_can_be_staged_from_the_panel() {
    let Some((directory, file)) = git_project_with_two_changes("git-hunks-stage") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file.clone())).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    app.handle_git_key(&named(NamedKey::Enter), None);
    // The letter s stages the piece that is picked, not the whole file.
    assert!(app.handle_git_key(&character("s"), None));

    // The staging area has the first change and not the second one.
    let staged = git::diff(&directory, "notes.txt", true).expect("the diff is read");
    assert!(staged.contains("ONE"), "got {staged}");
    assert!(!staged.contains("THREE"), "got {staged}");

    // The file on the disk is not touched.
    let text = fs::read_to_string(&file).expect("the file is read");
    assert_eq!(text, "ONE\ntwo\nTHREE\nfour\n");
}

#[test]
fn one_piece_of_the_change_can_be_left_out_of_the_staging_area_from_the_panel() {
    let Some((directory, file)) = git_project_with_two_changes("git-hunks-unstage") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    // The letter s stages the whole file: the file is picked on the page
    // of the files.
    app.handle_git_key(&character("s"), None);
    app.handle_git_key(&named(NamedKey::Enter), None);

    // Now the piece that is picked is a staged one, and the letter u
    // takes it out of the staging area.
    let (view, is_staged) = {
        let panel = app.git_state.git.as_ref().expect("the panel is still open");
        (panel.view(), panel.hunks[0].staged)
    };
    assert_eq!(view, GitView::Hunks);
    assert!(is_staged, "the first piece is staged");
    assert!(app.handle_git_key(&character("u"), None));

    let staged = git::diff(&directory, "notes.txt", true).expect("the diff is read");
    assert!(!staged.contains("ONE"), "got {staged}");
    assert!(staged.contains("THREE"), "got {staged}");
}

#[test]
fn the_panel_commits_what_was_staged() {
    let Some((directory, file)) = git_project("git-commit-key") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    app.handle_git_key(&character("s"), None);
    // C opens the box that asks for the message of the commit.
    app.handle_git_key(&character("c"), None);
    assert!(
        app.git_state.commit_box.is_some(),
        "the box asks for the message"
    );

    app.handle_git_key(&character("o"), None);
    app.handle_git_key(&character("k"), None);
    app.handle_git_key(&named(NamedKey::Enter), None);

    assert!(app.git_state.commit_box.is_none(), "the box is closed");
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("提交了"), "got {status}");
    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert!(panel.entries.is_empty(), "got {:?}", panel.entries);

    // The commit is really in the repository.
    let said = git::run(&directory, &["log", "--oneline"]).expect("the log is read");
    assert!(said.contains("ok"), "got {said}");
}

#[test]
fn the_letter_u_takes_the_file_out_of_the_staging_area() {
    let Some((_, file)) = git_project("git-unstage-key") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    app.handle_git_key(&character("s"), None);
    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert!(panel.entries[0].staged, "the change is staged");

    assert!(app.handle_git_key(&character("u"), None));

    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert_eq!(panel.entries.len(), 1, "the file is still there");
    assert!(
        !panel.entries[0].staged,
        "the change is not staged any more"
    );
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("取消暂存"), "got {status}");
}

#[test]
fn the_letter_l_shows_the_commits_of_the_repository() {
    let Some((_, file)) = git_project("git-log-key") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    assert!(app.handle_git_key(&character("l"), None));

    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert_eq!(panel.view(), GitView::Commits, "the commits are shown");
    assert_eq!(panel.commits.len(), 1, "there is one commit");
    assert_eq!(panel.commits[0].message, "the first one");
    assert!(
        panel.diff.contains("the first line"),
        "what the commit changed is shown: {}",
        panel.diff
    );

    // The escape key goes back to the files, and the panel stays open.
    assert!(app.handle_git_key(&named(NamedKey::Escape), None));
    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert_eq!(panel.view(), GitView::Files, "the files are shown again");
    assert_eq!(panel.entries.len(), 1, "the changed file is still there");
}

#[test]
fn the_git_branch_command_opens_the_branches() {
    let Some((_, file)) = git_project("git-branch-command") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    // Ctrl+Alt+B is the key of the command that shows the branches.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::ALT;
    assert!(app.run_the_command_of_the_key(&character("b")));
    app.modifiers = ModifiersState::default();
    wait_for_git_panel_load(&mut app);

    let panel = app.git_state.git.as_ref().expect("the panel is open");
    assert_eq!(panel.view(), GitView::Branches, "the branches are shown");
}

#[test]
fn the_git_branch_view_shows_the_branches_and_the_remotes() {
    let Some((_, file)) = git_project_with_a_remote("git-branch-view") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    assert!(app.handle_git_key(&character("b"), None));

    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert_eq!(panel.view(), GitView::Branches, "the branches are shown");
    assert!(
        panel
            .branch_items
            .iter()
            .any(|item| matches!(item, git::BranchItem::Remote(_))),
        "the remote is in the list: {:?}",
        panel.branch_items
    );
    assert!(!panel.current_branch.is_empty(), "the branch is known");
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("分支"), "got {status}");
}

#[test]
fn the_git_branch_view_goes_back_to_the_changed_files() {
    let Some((_, file)) = git_project("git-branch-back") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    app.handle_git_key(&character("b"), None);
    assert!(app.handle_git_key(&character("b"), None));

    let panel = app.git_state.git.as_ref().expect("the panel is still open");
    assert_eq!(panel.view(), GitView::Files, "the files are shown again");
}

#[test]
fn the_git_state_line_says_which_branch_the_program_is_on() {
    let Some((_, file)) = git_project("git-branch-state") else {
        return;
    };

    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let branch = app
        .git_state
        .current_branch
        .clone()
        .expect("the branch is known");
    assert!(!branch.is_empty(), "the branch has a name");
}

#[test]
fn a_git_branch_can_be_made_from_the_panel() {
    let Some((directory, file)) = git_project("git-new-branch") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    app.handle_git_key(&character("b"), None);
    app.handle_git_key(&character("n"), None);
    assert!(app.git_state.git_box.is_some(), "the box asks for the name");

    for letter in ["t", "h", "e"] {
        app.handle_git_box_key(&character(letter), None);
    }
    app.handle_git_box_key(&named(NamedKey::Enter), None);

    assert!(app.git_state.git_box.is_none(), "the box is closed");
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("建了"), "got {status}");
    let said = git::run(&directory, &["branch", "--list", "the"]).expect("the branches are read");
    assert!(said.contains("the"), "got {said}");
}

#[test]
fn a_git_branch_can_be_gone_to_from_the_panel() {
    let Some((directory, file)) = git_project("git-switch-branch") else {
        return;
    };
    // Another branch is made, and the first one is gone back to.
    let first = git::current_branch(&directory).expect("the branch is known");
    git::create_branch(&directory, "the-other").expect("the branch is made");
    git::switch_to(&directory, &first).expect("the branch is gone to");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    app.handle_git_key(&character("b"), None);

    // The other branch is picked: the list is walked until it is there.
    for _ in 0..8 {
        let picked = app
            .git_state
            .git
            .as_ref()
            .expect("the panel is open")
            .selected_branch()
            .map(|branch| branch.name.clone());
        if picked.as_deref() == Some("the-other") {
            break;
        }
        app.handle_git_key(&named(NamedKey::ArrowDown), None);
    }
    app.handle_git_key(&named(NamedKey::Enter), None);

    let now = git::current_branch(&directory).expect("the branch is known");
    assert_eq!(now, "the-other", "the branch is gone to");
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("切到"), "got {status}");
}

#[test]
fn the_git_push_is_asked_for_first() {
    let Some((_, file)) = git_project_with_a_remote("git-push-ask") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    app.handle_git_key(&character("b"), None);
    app.handle_git_key(&character("p"), None);

    let asking = app.git_state.git_box.as_ref().expect("the box asks first");
    assert!(
        matches!(asking.asking, git::GitAsking::Push { .. }),
        "got {:?}",
        asking.asking
    );

    // The escape key leaves it alone: nothing is pushed.
    app.handle_git_box_key(&named(NamedKey::Escape), None);
    assert!(app.git_state.git_box.is_none(), "the box is closed");
}

#[test]
fn the_git_push_says_so_when_there_is_no_remote() {
    let Some((_, file)) = git_project("git-push-no-remote") else {
        return;
    };

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    open_git_panel_and_wait(&mut app);
    app.handle_git_key(&character("b"), None);
    app.handle_git_key(&character("p"), None);

    assert!(
        app.git_state.git_box.is_none(),
        "there is nothing to confirm"
    );
    let status = app.status.clone().unwrap_or_default();
    assert!(status.contains("没有远端"), "got {status}");
}

#[test]
fn clone_button_asks_for_url_then_a_new_destination() {
    let mut app = NativeApplication::new(None).unwrap();
    let panel = Rect::new(0.0, 0.0, 240.0, 300.0);
    let button = app
        .sidebar_rows(panel)
        .into_iter()
        .find(|row| row.action == SideBarAction::RunCommand("git.clone".to_owned()))
        .unwrap();
    let point = Point {
        x: button.rect.origin.x + button.rect.size.width / 2.0,
        y: button.rect.origin.y + button.rect.size.height / 2.0,
    };
    app.press_the_side_bar(point, panel, &[]);
    let asking = app.git_state.git_box.as_mut().unwrap();
    assert_eq!(asking.asking, GitAsking::CloneUrl);
    asking.input.type_text("https://example.com/repo.git");
    assert!(app.handle_git_box_key(&named(NamedKey::Enter), None));
    assert!(matches!(
        app.git_state.git_box.as_ref().unwrap().asking,
        GitAsking::CloneDestination { .. }
    ));
    assert!(app.handle_git_box_key(&named(NamedKey::Enter), None));
    assert!(
        app.git_state.git_box.is_some(),
        "an empty destination can be corrected"
    );
    assert!(app.handle_git_box_key(&named(NamedKey::Escape), None));
    assert!(app.git_state.git_box.is_none());
    assert!(app.git_state.git_clone_result.is_none());
}

#[test]
fn source_control_groups_staged_and_unstaged_changes() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.git_state.source_control = Some(GitStatus {
        entries: vec![
            git::GitEntry {
                path: "staged.rs".to_owned(),
                state: "M".to_owned(),
                staged: true,
            },
            git::GitEntry {
                path: "working.rs".to_owned(),
                state: "M".to_owned(),
                staged: false,
            },
        ],
        read_at: None,
    });
    app.layout_state.sidebar.section = Section::Builtin(Activity::SourceControl);

    let rows = app.sidebar_rows(Rect::new(0.0, 28.0, 220.0, 600.0));

    assert_eq!(rows[0].title, "暂存的更改");
    assert_eq!(rows[1].title, "staged.rs");
    assert_eq!(rows[2].title, "取消暂存");
    assert_eq!(rows[3].title, "更改");
    assert_eq!(rows[4].title, "working.rs");
    assert_eq!(rows[5].title, "暂存");
    assert_eq!(
        rows[5].action,
        SideBarAction::StageGitPath("working.rs".to_owned())
    );
}

#[test]
fn source_control_commit_input_does_not_need_the_old_git_panel() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    assert!(app.git_state.git.is_none());

    app.open_source_control_commit_input();

    assert!(app.git_state.commit_box.is_some());
    assert!(
        app.status
            .as_deref()
            .is_some_and(|status| status.contains("提交说明"))
    );
}

#[test]
fn the_commit_message_is_written_about_the_staged_changes() {
    let Some((directory, file)) = git_project("ask-commit") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");
    git::run(&directory, &["add", "notes.txt"]).expect("the change is staged");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.ask_for_the_commit_message();

    let material = the_material(&app);
    assert_eq!(material.len(), 1, "the question carries one piece");
    assert!(
        material[0].text.contains("the second line"),
        "the staged change is the material: {}",
        material[0].text
    );
}

#[test]
fn the_commit_message_falls_back_to_the_changes_that_are_not_staged() {
    let Some((_, file)) = git_project("ask-commit-unstaged") else {
        return;
    };
    fs::write(&file, "the second line\n").expect("the file is changed");

    let mut app = NativeApplication::new(Some(file)).expect("the application starts");
    app.ask_for_the_commit_message();

    let material = the_material(&app);
    assert_eq!(material.len(), 1, "the question carries one piece");
    assert!(
        material[0].text.contains("the second line"),
        "the change of the working tree is the material: {}",
        material[0].text
    );
}
