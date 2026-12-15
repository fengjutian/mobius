use super::*;

#[test]
fn the_context_keys_say_where_the_keyboard_is() {
    let app = app_with_file("context-keys-focus");
    let keys = app.command_context_keys(&app.command_context());
    assert!(
        keys.get("editorTextFocus")
            .is_some_and(when::ContextValue::is_truthy),
        "the text of the editor has the keyboard"
    );
    assert!(
        keys.get("editorFocus")
            .is_some_and(when::ContextValue::is_truthy),
        "the editor has the keyboard"
    );
    for away in [
        "terminalFocus",
        "panelFocus",
        "explorerFocus",
        "inputFocus",
        "viewFocus",
    ] {
        assert!(
            !keys.get(away).is_some_and(when::ContextValue::is_truthy),
            "{away} does not have the keyboard"
        );
    }
}

#[test]
fn the_context_keys_say_what_the_file_is() {
    let directory = scratch_dir("context-keys-file");
    let file = directory.join("notes.rs");
    fs::write(&file, "fn main() {}\n").expect("the file is written");
    let app = NativeApplication::new(Some(file)).expect("the application starts");
    let keys = app.command_context_keys(&app.command_context());
    let text = |name: &str| keys.get(name).map(|value| value.as_text().to_owned());
    assert_eq!(text("resourceFilename").as_deref(), Some("notes.rs"));
    assert_eq!(text("resourceBasename").as_deref(), Some("notes"));
    assert_eq!(text("resourceExtname").as_deref(), Some(".rs"));
    assert_eq!(text("resourceScheme").as_deref(), Some("file"));
    assert_eq!(text("resourceLangId").as_deref(), Some("rust"));
    assert_eq!(text("editorLangId").as_deref(), Some("rust"));
    assert!(
        text("resourcePath").is_some_and(|path| path.ends_with("/notes.rs")),
        "the path is written with slashes"
    );
    assert!(
        text("resourceDirname").is_some_and(|folder| folder.contains("context-keys-file")),
        "the folder of the file is named"
    );
}

#[test]
fn the_context_keys_say_that_the_file_has_changes() {
    let mut app = app_with_file("context-keys-dirty");
    let keys = app.command_context_keys(&app.command_context());
    assert!(
        !keys
            .get("editorIsDirty")
            .is_some_and(when::ContextValue::is_truthy),
        "the file is as it was on the disk"
    );
    app.editor_mut()
        .insert("more ")
        .expect("the text is written");
    app.sync_dirty_flags();
    let keys = app.command_context_keys(&app.command_context());
    assert!(
        keys.get("editorIsDirty")
            .is_some_and(when::ContextValue::is_truthy),
        "the file has changes that are not on the disk"
    );
}

#[test]
fn the_context_keys_say_how_many_folders_the_workspace_has() {
    let mut app = app_with_file("context-keys-workspace");
    app.session_state.open_workspace = Some(workspace_file::Workspace {
        path: scratch_dir("context-keys-workspace-file").join("thing.code-workspace"),
        name: "Thing".to_owned(),
        roots: vec![
            workspace_file::Root {
                name: "one".to_owned(),
                path: PathBuf::from("one"),
                there: true,
            },
            workspace_file::Root {
                name: "two".to_owned(),
                path: PathBuf::from("two"),
                there: true,
            },
        ],
        settings: std::collections::BTreeMap::new(),
    });
    let keys = app.command_context_keys(&app.command_context());
    assert_eq!(
        keys.get("workspaceFolderCount")
            .map(|value| value.as_text().to_owned())
            .as_deref(),
        Some("2")
    );
    assert!(
        keys.get("hasWorkspace")
            .is_some_and(when::ContextValue::is_truthy),
        "there is a workspace"
    );
}

#[test]
fn the_agent_panel_is_closed_until_it_is_opened() {
    let app = NativeApplication::new(None).expect("the application starts");
    let layout = app.window_layout(Size::new(1280.0, 800.0));
    assert_eq!(
        layout.agent_panel.size.width, 0.0,
        "a panel that says 'not configured' is not worth a third of the window"
    );
}

#[test]
fn the_agent_panel_is_opened_and_closed_with_its_key() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.modifiers = ModifiersState::CONTROL | ModifiersState::SHIFT;

    // Ctrl+Shift+Y is the key of the panel of the agent: Ctrl+Shift+M belongs
    // to the problems panel now, the way it does in VS Code.
    assert!(app.run_the_command_of_the_key(&character("y")));
    let layout = app.window_layout(Size::new(1280.0, 800.0));
    assert!(layout.agent_panel.size.width > 0.0, "the panel is open");

    assert!(app.run_the_command_of_the_key(&character("y")));
    let layout = app.window_layout(Size::new(1280.0, 800.0));
    assert_eq!(
        layout.agent_panel.size.width, 0.0,
        "the panel is closed again"
    );
}

#[test]
fn opening_the_agent_panel_gives_its_input_the_keyboard() {
    let mut app = NativeApplication::new(None).expect("the application starts");

    app.toggle_agent_panel();

    assert!(app.agent_state.agent_panel_open);
    assert!(app.agent_state.agent_input_focused);
}

#[test]
fn the_agent_input_caret_blinks_while_it_has_the_keyboard() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.toggle_agent_panel();

    assert!(
        app.agent_caret_visible(),
        "the cycle starts with the caret on"
    );

    app.caret_blink_epoch = Instant::now() - Duration::from_millis(600);
    assert!(
        !app.agent_caret_visible(),
        "the second half hides the caret"
    );
}

#[test]
fn the_agent_input_edits_text_and_escape_returns_the_keyboard() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.focus_agent_input();

    assert!(app.handle_agent_input_key(&character("h"), Some("hello")));
    assert_eq!(app.agent_state.agent_input.text(), "hello");
    assert!(app.handle_agent_input_key(&named(NamedKey::Backspace), None));
    assert_eq!(app.agent_state.agent_input.text(), "hell");
    assert!(app.handle_agent_input_key(&named(NamedKey::Escape), None));
    assert!(!app.agent_state.agent_input_focused);
}

#[test]
fn shift_enter_adds_a_line_and_prompt_history_can_be_recalled() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.focus_agent_input();
    app.handle_agent_input_key(&character("h"), Some("first"));
    app.modifiers = ModifiersState::SHIFT;
    app.handle_agent_input_key(&named(NamedKey::Enter), None);
    app.modifiers = ModifiersState::default();
    app.handle_agent_input_key(&character("s"), Some("second"));
    assert_eq!(app.agent_state.agent_input.text(), "first\nsecond");

    app.agent_state
        .prompt_history
        .push("older question".to_owned());
    app.agent_state.agent_input.set_text("");
    app.handle_agent_input_key(&named(NamedKey::ArrowUp), None);
    assert_eq!(app.agent_state.agent_input.text(), "older question");
}

#[test]
fn conversations_are_managed_without_losing_the_others() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    let first = app.new_agent_conversation("First");
    let second = app.new_agent_conversation("Second");
    assert!(app.select_agent_conversation(first));
    assert!(app.rename_agent_conversation(first, "Renamed"));
    assert_eq!(
        app.agent_state.conversations.active().unwrap().title,
        "Renamed"
    );
    assert!(app.delete_agent_conversation(first));
    assert_eq!(app.agent_state.conversations.active_id, Some(second));
}

#[test]
fn conversation_mode_cycles_through_ask_plan_and_agent() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.new_agent_conversation("Modes");
    assert_eq!(app.cycle_agent_mode(), ConversationMode::Ask);
    assert_eq!(app.cycle_agent_mode(), ConversationMode::Plan);
    assert_eq!(app.cycle_agent_mode(), ConversationMode::Agent);
}

#[test]
fn a_model_choice_belongs_to_the_conversation() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.new_agent_conversation("Models");
    assert!(app.set_agent_model("custom", "coder-large"));
    let conversation = app.agent_state.conversations.active().unwrap();
    assert_eq!(conversation.provider, "custom");
    assert_eq!(conversation.model, "coder-large");
}

#[test]
fn an_empty_agent_question_is_not_sent() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.focus_agent_input();

    assert!(app.handle_agent_input_key(&named(NamedKey::Enter), None));

    assert!(app.agent_state.agent.is_none());
    assert_eq!(
        app.agent_state.agent_error.as_deref(),
        Some("请输入问题后再发送")
    );
}

#[test]
fn the_window_does_not_wait_for_the_agent_endpoint() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.agent_state.endpoint = Some(EndpointSettings {
        program: "codeweaver-no-such-agent-endpoint".to_owned(),
        args: Vec::new(),
        cwd: std::env::temp_dir(),
    });

    let asked_at = Instant::now();
    app.start_agent_turn_with_prompt("hello".to_owned());
    assert!(
        asked_at.elapsed() < Duration::from_secs(2),
        "the question returns at once, the endpoint is started behind it"
    );
    assert!(
        app.agent_state.starting_agent.is_some(),
        "the session that is coming up is remembered"
    );

    let deadline = Instant::now() + Duration::from_secs(10);
    while app.agent_state.starting_agent.is_some() && Instant::now() < deadline {
        app.pump_agent_start();
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(
        app.agent_state.starting_agent.is_none(),
        "the attempt is over"
    );
    assert!(app.agent_state.agent.is_none(), "no session was opened");
    assert!(
        app.agent_state.agent_error.is_some(),
        "the reason the endpoint did not start is reported"
    );
}

#[test]
fn acp_snapshot_updates_can_be_approved_in_the_editor() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let endpoint = root
        .parent()
        .unwrap()
        .join("codeweaver-hermes-lab/dist/acp/server.js");
    if !endpoint.is_file() {
        eprintln!(
            "Skipping ACP integration test: {} is unavailable",
            endpoint.display()
        );
        return;
    }
    let node = std::env::var("CODEWEAVER_TEST_NODE").unwrap_or_else(|_| "node".into());
    if let Err(error) = std::process::Command::new(&node).arg("--version").output() {
        assert!(
            std::env::var_os("CODEWEAVER_TEST_NODE").is_none(),
            "could not start configured Node.js: {error}"
        );
        eprintln!("Skipping ACP integration test: could not start Node.js: {error}");
        return;
    }
    let fixture = root.join("crates/agent-acp/tests/fixtures/mock-acp-agent.mjs");
    let directory = scratch_dir("acp-snapshot-review");
    let path = directory.join("fixture.txt");
    let original = "first\nkeep\nlast\n";
    std::fs::write(&path, original).unwrap();
    let mut app = NativeApplication::new(Some(path.clone())).unwrap();
    app.settings_state.settings_path = Some(directory.join("settings.json"));
    app.put_the_setting(agent::COMMAND, &SettingValue::Text(node));
    let args = serde_json::to_string(&[fixture.to_string_lossy().as_ref(), "snapshot"]).unwrap();
    app.put_the_setting(agent::ARGS, &SettingValue::Text(args));
    app.put_the_setting(
        agent::CWD,
        &SettingValue::Text(directory.to_string_lossy().into_owned()),
    );
    app.start_agent_turn_with_prompt("Propose a change".to_owned());

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.agent_state.starting_agent.is_some() && std::time::Instant::now() < deadline {
        app.pump_agent_start();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        app.agent_state.agent.is_some(),
        "{:?}",
        app.agent_state.agent_error
    );
    while app.agent_state.agent.as_ref().unwrap().is_running()
        && std::time::Instant::now() < deadline
    {
        app.pump_agent();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let panel = app.agent_state.agent.as_ref().unwrap().panel();
    assert_eq!(
        panel.last_stop_reason,
        Some(mobius_agent_acp::StopReason::EndTurn)
    );
    assert!(panel.diff_previews.is_empty());
    assert_eq!(panel.diff_for("fixture.txt").unwrap().hunks.len(), 2);
    assert!(app.decide_hunk(0, HunkDecision::Rejected));
    assert!(app.decide_hunk(1, HunkDecision::Approved));
    app.apply_pending_diff();
    assert_eq!(
        app.panes[front_tab(&app.groups)].editor.text(),
        "first\nkeep\nLAST\n"
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), original);
}

#[test]
fn the_context_that_is_offered_is_the_bounded_snapshot() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let endpoint = root
        .parent()
        .unwrap()
        .join("codeweaver-hermes-lab/dist/acp/server.js");
    if !endpoint.is_file() {
        eprintln!(
            "Skipping ACP integration test: {} is unavailable",
            endpoint.display()
        );
        return;
    }
    let node = std::env::var("CODEWEAVER_TEST_NODE").unwrap_or_else(|_| "node".into());
    if let Err(error) = std::process::Command::new(&node).arg("--version").output() {
        assert!(
            std::env::var_os("CODEWEAVER_TEST_NODE").is_none(),
            "could not start configured Node.js: {error}"
        );
        eprintln!("Skipping ACP integration test: could not start Node.js: {error}");
        return;
    }
    let fixture = root.join("crates/agent-acp/tests/fixtures/mock-acp-agent.mjs");
    let directory = scratch_dir("acp-context-snapshot");
    let path = directory.join("fixture.txt");
    let text = (0..500)
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&path, &text).unwrap();
    let mut app = NativeApplication::new(Some(path.clone())).unwrap();
    // The caret is deep in the file, so the top of the file and the lines
    // around the caret are two different pieces.
    let front = front_tab(&app.groups);
    app.panes[front]
        .editor
        .set_carets(&[mobius_text::TextOffset(3_000)]);
    let session = AgentSession::start(&EndpointSettings {
        program: node,
        args: vec![fixture.to_string_lossy().into_owned(), "context".into()],
        cwd: directory,
    })
    .unwrap();
    app.agent_state.agent = Some(session);
    app.refresh_agent_context();

    let panel = app.agent_state.agent.as_ref().unwrap().panel();
    let head = panel
        .context
        .iter()
        .find(|item| item.piece.kind == mobius_context::PieceKind::FileBody)
        .expect("the top of the file is offered");
    let window = panel
        .context
        .iter()
        .find(|item| item.piece.kind == mobius_context::PieceKind::VisibleRange)
        .expect("the window around the caret is offered");
    // The top of the file is sent, but not all of it, and the lines
    // around the caret are sent instead of the whole file.
    assert!(head.piece.text.contains("line 0"));
    assert!(!head.piece.text.contains("line 100"));
    assert!(!window.piece.text.contains("line 0\n"));
    let sent: usize = panel
        .selected_context()
        .iter()
        .map(|item| item.bytes())
        .sum();
    assert!(
        sent < text.len(),
        "the whole file is not sent: {sent} bytes of {}",
        text.len()
    );
    // The prefix is the part that does not move while the person types.
    let snapshot = app
        .agent_state
        .agent
        .as_ref()
        .unwrap()
        .panel()
        .snapshot
        .as_ref();
    assert!(snapshot.is_some(), "the snapshot is kept");
    assert!(!snapshot.unwrap().prefix_id.is_empty());
}

#[test]
fn the_approved_blocks_reach_the_buffer_through_the_keys() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let endpoint = root
        .parent()
        .unwrap()
        .join("codeweaver-hermes-lab/dist/acp/server.js");
    if !endpoint.is_file() {
        eprintln!(
            "Skipping ACP integration test: {} is unavailable",
            endpoint.display()
        );
        return;
    }
    let node = std::env::var("CODEWEAVER_TEST_NODE").unwrap_or_else(|_| "node".into());
    if let Err(error) = std::process::Command::new(&node).arg("--version").output() {
        assert!(
            std::env::var_os("CODEWEAVER_TEST_NODE").is_none(),
            "could not start configured Node.js: {error}"
        );
        eprintln!("Skipping ACP integration test: could not start Node.js: {error}");
        return;
    }
    let fixture = root.join("crates/agent-acp/tests/fixtures/mock-acp-agent.mjs");
    let directory = scratch_dir("acp-keys-review");
    let path = directory.join("fixture.txt");
    let original = "first\nkeep\nlast\n";
    std::fs::write(&path, original).unwrap();
    let mut app = NativeApplication::new(Some(path.clone())).unwrap();
    let mut session = AgentSession::start(&EndpointSettings {
        program: node,
        args: vec![fixture.to_string_lossy().into_owned(), "snapshot".into()],
        cwd: directory,
    })
    .unwrap();
    session
        .start_prompt_with_context("Propose a change", &[])
        .unwrap();
    app.agent_state.agent = Some(session);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.agent_state.agent.as_ref().unwrap().is_running()
        && std::time::Instant::now() < deadline
    {
        app.pump_agent();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        app.agent_state
            .agent
            .as_ref()
            .unwrap()
            .panel()
            .diff_for("fixture.txt")
            .unwrap()
            .hunks
            .len(),
        2
    );

    // The keys the person presses, in the order the window hands them
    // out: the code actions are asked before the agent is.
    app.modifiers = ModifiersState::CONTROL | ModifiersState::ALT;
    assert!(
        app.handle_agent_key(&character("1")),
        "Ctrl+Alt+1 picks the first block"
    );
    assert!(
        app.handle_agent_key(&character("a")),
        "Ctrl+Alt+A approves the picked block"
    );
    assert!(
        !app.handle_action_key(&named(NamedKey::Enter)),
        "Ctrl+Alt+Enter is not the key of the code actions"
    );
    assert!(
        app.handle_agent_key(&named(NamedKey::Enter)),
        "Ctrl+Alt+Enter writes the approved blocks"
    );

    let proposal = app
        .agent_state
        .agent
        .as_ref()
        .unwrap()
        .panel()
        .diff_for("fixture.txt")
        .unwrap();
    assert_eq!(proposal.approved_count(), 1, "one block is approved");
    assert_eq!(
        app.panes[front_tab(&app.groups)].editor.text(),
        "FIRST\nkeep\nlast\n",
        "the approved block is in the buffer"
    );
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        original,
        "the file on disk is not written yet"
    );
}

#[test]
fn a_submitted_agent_question_is_kept_when_the_endpoint_cannot_start() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.agent_state.endpoint = Some(EndpointSettings {
        program: "codeweaver-endpoint-that-does-not-exist.exe".to_owned(),
        args: Vec::new(),
        cwd: scratch_dir("agent-input-endpoint"),
    });
    app.focus_agent_input();
    app.handle_agent_input_key(&character("h"), Some("explain this code"));

    assert!(app.handle_agent_input_key(&named(NamedKey::Enter), None));

    assert_eq!(app.agent_state.agent_input.text(), "explain this code");

    // The endpoint is started behind the window, so the reason it cannot
    // start is reported by the next frame and not by the key press.
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.agent_state.starting_agent.is_some() && Instant::now() < deadline {
        app.pump_agent_start();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        app.agent_state.agent_error.is_some(),
        "the missing endpoint is reported"
    );
    assert_eq!(app.agent_state.agent_input.text(), "explain this code");
}

#[test]
fn acp_endpoint_uses_saved_user_settings() {
    let (mut app, path) = an_editor_with_its_own_settings("acp-user-settings");
    app.put_the_setting(agent::COMMAND, &SettingValue::Text("node".into()));
    let args = r#"["D:/My Agents/acp-server.js", "--stdio"]"#;
    app.put_the_setting(agent::ARGS, &SettingValue::Text(args.into()));
    app.put_the_setting(agent::CWD, &SettingValue::Text("D:/My Agents".into()));

    let endpoint = app.agent_endpoint().unwrap();
    assert_eq!(endpoint.program, "node");
    assert_eq!(endpoint.args, ["D:/My Agents/acp-server.js", "--stdio"]);
    assert_eq!(endpoint.cwd, PathBuf::from("D:/My Agents"));
    assert_eq!(UserSettings::read(Some(path)).text(agent::ARGS), Some(args));
}

#[test]
fn the_material_of_a_question_does_not_carry_the_value_of_a_secret() {
    let (mut app, _directory) = an_editor_with_its_own_settings("secrets-material");
    app.put_a_secret("github.token", "ghp_abcdefghijklmnop");

    let question = ai_ask::Question {
        title: "解释".to_owned(),
        question: "这是什么".to_owned(),
        material: vec![ai_ask::Material {
            reason: "选中的部分".to_owned(),
            path: "src/app.rs".to_owned(),
            text: "the token is ghp_abcdefghijklmnop".to_owned(),
        }],
    };

    app.ask_the_agent_about(question);

    let material = &app.agent_state.pending_material;
    assert_eq!(material.len(), 1);
    assert!(
        !material[0].text.contains("ghp_abcdefghijklmnop"),
        "the value is in the material: {}",
        material[0].text
    );
    assert!(
        material[0].text.contains("{github.token}"),
        "got {}",
        material[0].text
    );
}

#[test]
fn the_context_of_a_request_does_not_carry_the_value_of_a_secret() {
    let (mut app, _directory) = an_editor_with_its_own_settings("secrets-context");
    app.put_a_secret("github.token", "ghp_abcdefghijklmnop");

    // A file that holds the value of the secret is opened, so that the
    // buffer really holds it.
    let directory = scratch_dir("secrets-context-file");
    let path = directory.join("notes.txt");
    fs::write(&path, "the token is ghp_abcdefghijklmnop\n").unwrap();
    app.open_file(&path);

    // The snapshot is built the way the editor builds it: the pieces are
    // cut out of the buffer, and then the values of the secrets are
    // hidden.
    let front = front_tab(&app.groups);
    let file = context::OpenFile {
        path: "notes.txt",
        editor: &app.panes[front].editor,
        kept_out: false,
    };
    let mut cache = context::Cache::new();
    let snapshot = context::build_snapshot(
        Some(&file),
        &[],
        &[],
        &mobius_context::BudgetPolicy::default(),
        &mut cache,
        &|text| app.settings_state.secrets.mask(text),
    );

    let text: String = snapshot
        .pieces
        .iter()
        .map(|piece| piece.text.as_str())
        .collect::<Vec<&str>>()
        .join("\n");
    assert!(!text.contains("ghp_abcdefghijklmnop"), "got {text}");
    assert!(text.contains("{github.token}"), "got {text}");
}

#[test]
fn a_context_that_is_not_marked_may_leave() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.agent_state.context_is_local_only = false;

    assert!(
        app.the_context_may_leave_with(&an_agent_that_is_not_local()),
        "a context that is not marked goes where the agent is"
    );
}

#[test]
fn a_context_marked_local_only_does_not_go_to_an_endpoint_that_is_not_local() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.agent_state.context_is_local_only = true;

    assert!(
        !app.the_context_may_leave_with(&an_agent_that_is_not_local()),
        "the context stays here"
    );
    let status = app.status.clone().expect("the editor says something");
    assert!(status.contains("仅本机"), "got {status}");
    assert!(status.contains("没有发出去"), "got {status}");
}

#[test]
fn a_context_marked_local_only_goes_to_an_endpoint_that_is_local() {
    let mut app = NativeApplication::new(None).expect("the application starts");
    app.agent_state.context_is_local_only = true;
    let router = mobius_inference::Router::of(vec![mobius_inference::Route::local(
        mobius_inference::Task::Question,
        "the-agent",
        "the-agent",
    )]);

    assert!(
        app.the_context_may_leave_with(&router),
        "the endpoint is on this machine, so the context may go"
    );
}

#[test]
fn the_context_keys_follow_the_box_that_is_open() {
    let mut app = app_with_file("the-context-keys-follow-the-box");
    let keys = app.command_context_keys(&app.command_context());
    assert!(
        keys.get("editorFocus").is_some_and(ContextValue::is_truthy),
        "the editor has the focus"
    );
    assert!(
        keys.get("editorTextFocus")
            .is_some_and(ContextValue::is_truthy),
        "the text has the focus"
    );
    // A box opens: it takes the keys away from the text, and it is an
    // input of its own.
    app.open_palette();
    let keys = app.command_context_keys(&app.command_context());
    assert!(
        !keys.get("editorFocus").is_some_and(ContextValue::is_truthy),
        "the editor does not have the focus"
    );
    assert!(
        !keys
            .get("editorTextFocus")
            .is_some_and(ContextValue::is_truthy),
        "the text does not have the focus"
    );
    assert!(
        keys.get("textInputFocus")
            .is_some_and(ContextValue::is_truthy),
        "the box takes the text input"
    );
    assert!(
        keys.get("inputFocus").is_some_and(ContextValue::is_truthy),
        "the box takes the input"
    );
}
