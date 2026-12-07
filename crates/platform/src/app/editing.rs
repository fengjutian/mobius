// The editing behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// Creates the application, with the language server to use when it is
    /// given.
    pub(crate) fn build(
        path: Option<PathBuf>,
        server_config: Option<ServerConfig>,
        dev_log: Option<PathBuf>,
    ) -> Result<Self> {
        // The log is opened before anything else happens, so that what
        // happens while the editor starts is in it too. It is also what the
        // `tracing` subscriber of this run writes its lines into.
        let dev_log = dev_log.map(|path| Arc::new(DevLog::open(path)));
        logging::install(dev_log.clone());
        let dev = dev_log.is_some();
        let workspace = Workspace::detached();
        // The keys a person changed live in a file next to the project. The
        // root of the project is the folder of the file that is opened, which
        // is the same folder the tree of files shows.
        let project_root = path
            .as_ref()
            .and_then(|path| path.parent())
            .map(Path::to_path_buf);
        let mut tabs = TabBar::new();
        let mut panes: Vec<EditorPane> = Vec::new();
        let mut server = None;
        let mut detector = ChangeDetector::new();
        let mut tree = None;
        // A workspace file is not a text file: it is opened as a workspace, and
        // that happens once the window is there, so that what went wrong can
        // be said out loud.
        let mut workspace_file_to_open = None;

        // The size of the text the person chose is remembered in a file of the
        // user, next to the file of the keys.
        //
        // The settings are read **before** the file is opened: how big a file
        // may be is one of them, and a file that is too big is opened
        // differently from the others.
        let settings_path = zoom::user_path();
        let user_settings = UserSettings::read(settings_path.clone());
        // The secrets of the person are read next to the settings: both
        // belong to the account, and neither belongs to a project.
        let secrets = secrets::SecretStore::read(settings_path.as_deref());
        // How the editor treats the files that are too big to be treated like
        // the others.
        let large_file_policy = large_file::LargeFilePolicy::from_json(&{
            let mut values = serde_json::Map::new();
            for key in user_settings.keys() {
                if let Some(value) = user_settings.get(key) {
                    values.insert(key.to_owned(), value.clone());
                }
            }
            serde_json::Value::Object(values)
        });
        // An explicit language preference takes precedence over the English default.
        let translator = i18n::Translator::new(
            user_settings
                .text(settings::UI_LANGUAGE)
                .and_then(i18n::parse_locale)
                .unwrap_or(i18n::Locale::EnUs),
        );

        // The repository the file belongs to is found before the file is
        // opened: the branch it is on is said in the state line from the
        // start, and not only after the panel of the changes was opened.
        let repository_root = path
            .as_ref()
            .and_then(|path| git::repository_root(path));
        // The project the file belongs to: the cache of that project is read
        // back before the window is there.
        let the_project = the_roots_of_the_project(path.as_deref());
        match path {
            Some(path) if workspace_file::is_workspace_file(&path) => {
                let tab = tabs.open_scratch("untitled");
                panes.push(EditorPane::scratch(tab, None));
                workspace_file_to_open = Some(path);
            }
            Some(path) => {
                let opened = workspace
                    .open(&path)
                    .map_err(|error| anyhow::anyhow!("could not open {}: {error}", path.display()))?;
                // The language of the file decides how the text is highlighted.
                let language = Language::from_path(opened.path());
                let tab = tabs.open(path.clone(), shell::title_of(&path));
                let mut pane = EditorPane::opened(tab, opened, language);
                let text = pane.editor.text();
                let bytes = text.len() as u64;
                let lines = pane.editor.buffer().line_count();

                // The language of the file also decides which language server runs.
                //
                // A file that is too big is not handed to the server: the
                // server would walk the whole of it, and the editor would
                // spend all its memory on a file that is too big to be read
                // anyway.
                let classification = large_file_policy.classify_file(bytes, lines);
                // A file that is too big is opened read-only, so that the
                // editor does not walk a file it cannot keep up with.
                pane.read_only = large_file_policy.is_read_only(&classification);
                if !large_file_policy.allows_language_server(&classification) {
                    // The file is too big: the server is not started for it.
                } else if let Some(language) = language
                    && let Some(config) = server_config.clone().or_else(|| lsp::server_for(language))
                {
                    let root = lsp::workspace_root(&path);
                    match LspClient::start(&config, &root) {
                        Ok(client) => {
                            let uri = codeweaver_lsp::protocol::file_uri(&path);
                            let _ = client.did_open(&uri, lsp::language_id(language), 1, &text);
                            pane.document_uri = Some(uri);
                            server = Some(client);
                        }
                        Err(error) => {
                            tracing::warn!("could not start the language server: {error}")
                        }
                    }
                }
                // The file is watched from the start, so a change behind the
                // editor's back is noticed and not silently overwritten.
                if let Some(document) = pane.document.as_ref() {
                    detector.watch(document.path(), document.fingerprint());
                }
                // The tree of files shows the folder the open file is in.
                tree = path.parent().map(|root| FileForest::single(root.to_path_buf()));
                panes.push(pane);
            }
            None => {
                // An editor started without a file opens on the welcome page.
                let tab = tabs.open_page(translator.t("welcome.title"), TabKind::Welcome);
                panes.push(EditorPane::scratch(tab, None));
            }
        }

        // The server has been told about the text that is there now.
        if server.is_some() {
            panes[0].server_version = Some(panes[0].editor.version());
        }

        // The window starts with one column, and that column shows the file
        // that is open.
        let mut groups = Groups::new();
        groups.add(0);

        let mut commands = commands::default_registry();
        // The size of the text the person chose is remembered in a file of the
        // user, next to the file of the keys.
        let zoom = zoom::from_settings(&user_settings);
        let mut settings_errors = user_settings.errors().to_vec();
        // What could not be read of the secrets of the person is said in the
        // state line, the way a broken file of settings is.
        settings_errors.extend(secrets.errors().iter().cloned());
        // The index of the symbols of the project, if it was there the last
        // time the editor was closed.
        //
        // A file that cannot be read is a file that is thrown away: the index
        // is a cache, and a cache that cannot be read is made again when it
        // is needed. The reason is said all the same.
        let symbol_index = match the_symbol_index_of(settings_path.as_deref(), &the_project) {
            Ok(index) => index,
            Err(error) => {
                settings_errors.push(error);
                None
            }
        };
        // The index of the meaning, if it was there the last time the editor
        // was closed.
        //
        // It is a cache like the index of the symbols: a file that cannot be
        // read is a file that is thrown away and made again, and the reason
        // is said all the same.
        let semantic_index = match the_semantic_index_of(settings_path.as_deref(), &the_project) {
            Ok(index) => index,
            Err(error) => {
                settings_errors.push(error);
                None
            }
        };
        // The way the files are saved.
        let trim_trailing_whitespace = user_settings
            .flag(settings::TRIM_TRAILING_WHITESPACE)
            .unwrap_or(false);
        // How the files are indented. When the person has not said, the
        // indentation is read from the file itself.
        let tab_size = user_settings
            .number(settings::TAB_SIZE)
            .filter(|size| *size >= 1.0)
            .map(|size| size as usize);
        let insert_spaces = user_settings.flag(settings::INSERT_SPACES);
        let detect_indentation = user_settings
            .flag(settings::DETECT_INDENTATION)
            .unwrap_or(true);
        let indent = match (tab_size, insert_spaces) {
            (Some(tab_size), insert_spaces) => Some(Indent {
                tab_size,
                insert_spaces: insert_spaces.unwrap_or(true),
            }),
            (None, Some(insert_spaces)) => Some(Indent {
                tab_size: 4,
                insert_spaces,
            }),
            (None, None) => None,
        };
        // Whether the file is formatted by the server when it is saved.
        let format_on_save = user_settings
            .flag(settings::FORMAT_ON_SAVE)
            .unwrap_or(false);
        // Whether the line is formatted by the server while it is typed. It
        // is on unless the person says otherwise.
        let format_on_type = user_settings
            .flag(settings::FORMAT_ON_TYPE)
            .unwrap_or(true);
        // When the editor saves a file by itself, and how long it waits
        // before it does.
        let auto_save_mode = auto_save::Mode::parse(user_settings.text(auto_save::MODE));
        let auto_save_delay = Duration::from_millis(
            user_settings
                .number(auto_save::DELAY)
                .unwrap_or(auto_save::DEFAULT_DELAY as f64)
                .clamp(0.0, 600_000.0) as u64,
        );
        // Whether the work that is not saved is kept, so that a crash does
        // not throw it away.
        let hot_exit_mode = hot_exit::Mode::parse(user_settings.text(hot_exit::SETTING));
        // What the editor tells about how it is used. The level comes from
        // the setting, and it is off until the person asks for it.
        let mut telemetry = telemetry::Telemetry::from_settings(Some(&user_settings));
        telemetry.set_destination(telemetry::Destination::for_user());
        // The keys in the file of the user and the file of the project are
        // put over the ones the editor was built with, before anything is
        // read from the registry: what the editor starts with is what the
        // person asked for.
        let changes = keybindings::load(project_root.as_deref());
        let mut keybinding_errors = changes.errors.clone();
        keybinding_errors.extend(keybindings::apply(&mut commands, &changes.bindings));
        let keybindings_changed = changes.bindings.len();
        // Two commands that want one key is a mistake that is said out loud:
        // the person has to know which one of them the key really runs.
        let conflict = commands
            .conflicts()
            .first()
            .map(|conflict| {
                format!(
                    "命令 {} 和 {} 都要 {} 这个键",
                    conflict.first,
                    conflict.second,
                    conflict.keybinding.text()
                )
            });
        // What the editor could not make of the file is said as well: a file
        // that is half applied is a file the person cannot trust.
        let status = conflict.or_else(|| {
            keybinding_errors.first().map(|first| {
                if keybinding_errors.len() > 1 {
                    format!(
                        "{first}（键位文件里还有 {} 处不对）",
                        keybinding_errors.len() - 1
                    )
                } else {
                    first.clone()
                }
            })
        });
        // The same goes for the file of the settings: a size that cannot be
        // read is said out loud, and the usual size is used.
        let status = status.or_else(|| settings_errors.first().cloned());

        // The machine is asked how it is before the models are chosen: the
        // routing table reads the answer ([ADR-0013] §2).
        let device_state = device::the_state_of_the_machine();

        // The model of the line completion is asked before the editor is made:
        // where it is comes from the settings of the person, and the settings
        // of the person are read already.
        let completion_backend =
            ai_endpoints::the_completion_backend_on(&user_settings, device_state);

        let mut application = NativeApplication {
            windows: Vec::new(),
            tabs_state: TabsState {
                tabs,
                pinned_tabs: Default::default(),
                preview_tabs: Default::default(),
                closed_tabs: Vec::new(),
                tab_menu: None,
                app_menu: None,
                tab_drag: None,
                closing_all_tabs: false,
                closing_the_window: false,
                close_the_window_is_wanted: false,
            },

            dev_state: DevState {
                dev,
                dev_log,
                developer: None,
                logged_status: None,
                export_picture: None,
            },

            panels_state: PanelsState {
                prompt: None,
                compare: None,
                save_as_box: None,
                add_folder_box: None,
                remove_root_box: None,
                rename_box: None,
                command_box: None,
                pending_diff: None,
                selected_hunk: 0,
                selected_context: 0,
                conflicts: None,
            },

            layout_state: LayoutState {
                sidebar_width: layout::SIDEBAR_WIDTH,
                agent_width: None,
                bottom_height: None,
                bottom_tab: None,
                bottom_hidden: false,
                split_ratios: Vec::new(),
                zen_mode: false,
                centered_layout: false,
                fullscreen: false,
                resizing_panel: None,
                minimap_drag: None,
                sidebar: SideBar::default(),
                problem_scroll: 0,
                problem_filter: problem_filter::ProblemFilter::new(),
                console_has_focus: false,
                activity_focus: false,
            },

            session_state: SessionState {
                recent_projects: Vec::new(),
                recent: recent::Recent::default(),
                commit_messages: commit_messages::CommitMessages::default(),
                restoring_window: false,
                last_remembered_state: String::new(),
                open_workspace: None,
                last_title: None,
                session_path: None,
                session_saving_failed: false,
                layout_written: std::cell::RefCell::new(None),
                window_made_at: None,
            },

            settings_state: SettingsState {
                settings_page: None,
                shortcuts_page: None,
                user_settings,
                user_keybindings: changes.bindings.clone(),
                secrets,
                policy: HighlightPolicy::default(),
                trim_trailing_whitespace,
                indent,
                detect_indentation,
                format_on_save,
                format_on_type,
                formatted_at: None,
                save_after_format: false,
                auto_save_mode,
                auto_save_delay,
                auto_save_timer: auto_save::Timer::default(),
                auto_save_editor_focused: true,
                hot_exit_folder: None,
                hot_exit_written_at: None,
                hot_exit_mode,
                large_file_policy,
                translator,
                settings_in_force: workspace_settings::Resolved::default(),
                settings_path,
                keybindings_path: None,
                zoom,
                user_zoom: zoom,
                telemetry,
                telemetry_written_at: None,
            },

            extensions_state: ExtensionsState {
                extensions: Vec::new(),
                extension_folder: None,
                extension_store: extensions::Store::default(),
                extension_store_path: None,
                extension_errors: Vec::new(),
                extension_hosts: std::collections::BTreeMap::new(),
                extension_contrib: extension_contrib::Contributions::default(),
                theme_registry: theme::builtin::registry(),
                extension_processes: Vec::new(),
                extension_net: extension_net::Answers::new(),
                extension_host_program: extension_host::HostProgram::from_env(),
                extension_host_problem: None,
                extension_commands: Vec::new(),
                extension_views: Vec::new(),
                extension_pictures: std::collections::BTreeMap::new(),
                extension_picture_ids: std::collections::BTreeMap::new(),
                extension_view_items: std::collections::HashMap::new(),
                extension_menu_buttons: Vec::new(),
                extension_box: None,
                extension_pick_box: None,
                market_box: None,
                loading_market: None,
                installing_extension: None,
            },

            tasks_state: TasksState {
                task: None,
                task_output: TaskOutput::default(),
                task_title: String::new(),
                task_panel: false,
                task_definitions: tasks_json::Tasks::default(),
                task_picker: None,
                profile_picker: None,
                matchers: Vec::new(),
                problems: Vec::new(),
                queue: VecDeque::new(),
                terminals: Vec::new(),
                terminal_tabs: Vec::new(),
                terminal_note: String::new(),
                active_terminal: 0,
                terminal_last_command: String::new(),
                terminal_command: String::new(),
                terminal_has_focus: false,
            },

            language_state: LanguageState {
                server,
                server_generation: 1,
                inlay_hints: Default::default(),
                semantic_tokens: semantic_tokens::SemanticTokens::new(),
                code_lenses: code_lens::CodeLenses::new(),
                signature_help: signature_help::SignatureHelp::new(),
                diagnostics: std::collections::HashMap::new(),
                navigation_request: None,
                navigation_back: Vec::new(),
                navigation_forward: Vec::new(),
                hover_pending: false,
                hover: None,
                highlight_request: None,
                highlight_asked: None,
                outline_request: None,
                workspace_symbol_request: None,
                workspace_symbol_asked: None,
                completion: None,
                snippet: None,
                completion_asked: Vec::new(),
                completion_request: None,
                completion_origin: None,
                actions: None,
                action_target: None,
                formatting: None,
                on_type_formatting: None,
                on_type_off: false,
                preparing_rename: None,
                rename_preview: None,
                renaming: None,
                document_preview: None,
            },

            search_state: SearchState {
                search: None,
                search_needle: String::new(),
                search_hits: Vec::new(),
                collapsed_search_files: Default::default(),
                search_index: search::SharedIndex::default(),
                semantic_index: search::SharedSemanticIndex::of(semantic_index),
                symbol_panel: None,
                symbol_index,
                quick_open: None,
                palette: None,
                replace_review: None,
                command_history: Vec::new(),
            },

            debug_state: DebugSessionState {
                debug_adapter: None,
                debug: None,
                breakpoints: Breakpoints::default(),
                breakpoint_box: None,
                breakpoint_question: BreakpointQuestion::Condition,
                breakpoint_box_line: None,
                debug_expression: None,
                function_box: None,
                watch_box: None,
                console: None,
                completions_asked: None,
                launch_picker: None,
                last_frame_click: None,
            },

            git_state: GitState {
                git: None,
                git_box: None,
                git_clone_result: None,
                current_branch: None,
                source_control: None,
                commit_box: None,
                commit_box_is_an_amend: false,
                commit_box_history: None,
                commit_box_saved: None,
                waiting_for_the_message: false,
            },

            explorer_state: ExplorerState {
                tree,
                folder_opened_explicitly: false,
                folder_picker: None,
                explorer_selection: Vec::new(),
                explorer_anchor: None,
                explorer_focus: false,
                explorer_deleted: Vec::new(),
                explorer_clipboard: None,
                explorer_drag: None,
                explorer_drop_target: None,
                last_explorer_directory_click: None,
                explorer_refresh_at: None,
                explorer_scroll: 0,
                explorer_edit: None,
                explorer_menu: None,
                expanded_paths: Vec::new(),
                badges: BTreeMap::new(),
                badges_result: None,
                badges_asked_at: None,
                explorer_filter: None,
                filtered_tree: None,
                filtered_needle: String::new(),
            },

            agent_state: AgentState {
                agent: None,
                starting_agent: None,
                agent_error: None,
                agent_input: RenameBox::message("询问 AI"),
                agent_input_focused: false,
                agent_scroll: std::cell::Cell::new(None),
                agent_scroll_limit: std::cell::Cell::new(0.0),
                agent_history: None,
                agent_history_path: None,
                agent_history_text: None,
                agent_panel_open: false,
                agent_turn: None,
                pending_material: Vec::new(),
                context_is_local_only: false,
                context_cache: context::Cache::new(),
                device_state,
                device_state_asked_at: None,
                endpoint: None,
            },

            front_window: None,
            new_window_is_wanted: false,
            window: None,
            renderer: None,
            fault: fault::DeviceLoss::from_env(),
            input: TextInputState::default(),
            modifiers: ModifiersState::default(),
            workspace,
            status,
            toasts: toast::Toasts::default(),
            cursor: None,
            clicks: Clicks::default(),
            wheel_remainder: 0.0,
            window_focused: true,
            pinned_paths: Default::default(),
            find: None,
            panes,
            groups,
            detector,
            workspace_undo: workspace_undo::WorkspaceUndo::new(),
            commands,
            theme: theme::builtin::registry().default_theme().clone(),
            inline: inline::Inline::with_backend(completion_backend),
            gpu_gate: gpu_gate::GpuGate::open(),
            gpu: None,
        };

        // The path of the file that is on screen is worked out once here and
        // then kept: the root of the project is found by walking up the disk,
        // and the path does not change by itself.
        application.refresh_crumbs_of(0);
        // The branch the program is on is read at the start as well: the
        // state line says it before anything is done in the window.
        if let Some(root) = repository_root {
            application.remember_the_branch(&root);
        }
        // The text is drawn at the size the person chose.
        application.apply_the_zoom();
        // The theme the person chose is in force from the start: the file of
        // the settings says which one it is.
        if let Some(id) = application.settings_state.user_settings.text(settings::COLOR_THEME)
            && !id.is_empty()
        {
            application.theme = application.extensions_state.theme_registry.by_id_or_first(id).clone();
        }
        // A workspace that was named on the command line is opened now: the
        // window is there, so what went wrong can be said out loud.
        if let Some(path) = workspace_file_to_open {
            application.open_the_workspace(&path);
        }
        // The extensions are read once the project is known: the folder of the
        // project is one of the places they are looked for.
        application.load_extensions();

        // What happened while the editor started is in the log too: a run
        // that failed to start is the run one wants to read about most.
        if application.dev_state.dev_log.is_some() {
            let opened = match application.panes[front_tab(&application.groups)].document.as_ref() {
                Some(document) => format!("打开了 {}", document.path().display()),
                None => "没有打开文件".to_owned(),
            };
            application.note(&format!("开发模式启动，{opened}"));
            if application.language_state.server.is_some() {
                application.note("语言服务器起来了");
            }
            if let Some(conflict) = application.status.clone() {
                application.note(&conflict);
            }
            if keybindings_changed > 0 {
                application.note(&format!(
                    "键位文件：{keybindings_changed} 条改动已生效"
                ));
            }
            for error in &keybinding_errors {
                application.note(error);
            }
        }
        Ok(application)
    }

    /// Puts the caret and the first line of a file back.
    ///
    /// The file on disk may have changed since the session was written — a
    /// place that is past its end is brought inside it, and a caret that
    /// would fall inside a character is moved back to the start of that
    /// character. A place that cannot be put back is not a reason to refuse
    /// to open the file.
    pub(crate) fn restore_the_reading_place(&mut self, index: usize, file: &session::OpenFile) {
        let Some(pane) = self.panes.get_mut(index) else {
            return;
        };
        let text = pane.editor.text();
        if let Some(caret) = file.caret {
            let mut caret = (caret as usize).min(text.len());
            while caret > 0 && !text.is_char_boundary(caret) {
                caret -= 1;
            }
            pane.editor.set_carets(&[TextOffset(caret)]);
        }
        if let Some(scroll) = file.scroll {
            let lines = pane.editor.buffer().line_count();
            pane.view.view.first_line = (scroll as usize).min(lines.saturating_sub(1));
        }
    }

    /// Cancels the selection: one caret is left.
    ///
    /// The escape key does that, and the box of text goes with it.
    pub(crate) fn cancel_the_selection(&mut self) {
        let pane = &mut self.panes[front_tab(&self.groups)];
        pane.editor.collapse_to_primary();
        pane.column = None;
    }

    /// Opens a box of text, or moves the one that is open.
    ///
    /// A box is the same columns of several lines: the corner that moves says
    /// how far the box reaches. The box belongs to the file that is on screen,
    /// so it is where it was when the file is left and come back to.
    pub(crate) fn column_select(&mut self, direction: multicursor::Direction) -> bool {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        let caret = pane.editor.caret().0;
        // The box opens at the caret, or the box that is open moves one step
        // further.
        let mut box_ = match pane.column {
            Some(box_) => box_,
            None => multicursor::ColumnSelection::of(pane.editor.buffer(), caret),
        };
        if !box_.move_current(direction, pane.editor.buffer()) {
            // The edge of the text is the end of the road.
            return false;
        }
        let ranges = multicursor::ranges(pane.editor.buffer(), &box_);
        pane.editor.set_selection_ranges(&ranges);
        pane.column = Some(box_);
        self.status = Some(format!("列选择：{} 行", ranges.len()));
        true
    }

    /// Adds a caret on the next place the same word appears.
    ///
    /// The first press takes the word under the caret; every press after that
    /// adds the next place the word appears. The word is the one the rename
    /// uses: a run of letters, digits and underscores.
    pub(crate) fn add_the_next_word(&mut self) -> bool {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        let buffer = pane.editor.buffer();
        let primary = *pane.editor.selection();
        let taken: Vec<Range<usize>> = pane
            .editor
            .selections()
            .iter()
            .map(|selection| {
                let range = selection.range(buffer);
                range.start.0..range.end.0
            })
            .collect();
        // The word that is already selected, or the word under the caret.
        let word = if primary.is_empty(buffer) {
            rename::word_at_caret(buffer, primary.head(buffer).0)
        } else {
            let range = primary.range(buffer);
            Some((range.start.0, range.end.0))
        };
        let Some((start, end)) = word else {
            self.status = Some("光标处没有词".to_owned());
            return false;
        };
        // Everything that is read from the text is read before the text is
        // changed: the borrow of the buffer and the change cannot live
        // together.
        let text = buffer.slice(TextOffset(start)..TextOffset(end));
        let empty = primary.is_empty(buffer);
        let from = primary.range(buffer).end.0;
        if empty {
            // The first press only takes the word: the next press is the one
            // that looks for the next place.
            pane.editor.select_range(TextOffset(start), TextOffset(end));
            self.status = Some(format!("选中了 {text}"));
            return true;
        }
        let Some(found) = multicursor::next_occurrence(buffer, &text, from, &taken) else {
            self.status = Some("没有下一个了".to_owned());
            return false;
        };
        // The new place is selected like the others: editing then reaches all
        // of them at once.
        let mut ranges: Vec<Range<TextOffset>> = taken
            .iter()
            .map(|range| TextOffset(range.start)..TextOffset(range.end))
            .collect();
        ranges.push(TextOffset(found.start)..TextOffset(found.end));
        pane.editor.set_selection_ranges(&ranges);
        self.status = Some(format!("又选中了一处 {text}"));
        true
    }

    /// Collects the answer of the highlighter.
    ///
    /// The highlighter runs on a thread of its own, so the window keeps
    /// drawing while the answer is being made. The answer belongs to a
    /// version of the text: an answer that arrives after the text changed
    /// again is about a text that is gone, and is dropped.
    pub(crate) fn pump_syntax(&mut self) -> bool {
        let pane = &mut self.panes[front_tab(&self.groups)];
        let version = pane.editor.version();
        let visible = pane.view.visible_range();
        let bytes = pane.editor.buffer().len().0;
        let lines = pane.editor.buffer().line_count();

        // The bracket next to the caret is the only thing about the caret
        // that the highlighter is asked about. A caret in the middle of a
        // word has nothing to do with brackets, and asking about it would
        // copy the whole document for nothing.
        let caret = pane.editor.caret().0;
        let wanted = wanted_caret(pane.editor.buffer(), caret);

        // The caret cannot be inside a folded region: the text is not on the
        // screen, and a caret that cannot be seen is a caret that is lost.
        pane.folds.unfold_at(pane.editor.buffer_mut(), caret);
        // The view has to know which regions are folded: the lines of a folded
        // region are not drawn.
        pane.tell_the_view_about_the_folds();

        // A file that is too big is not parsed at all. The decision is made
        // here, on the thread that draws the picture, so the text of a huge
        // file is never copied for a parse that will not happen: the cost of
        // typing in a big file does not grow with the file.
        if !pane.policy.allows(bytes, lines) {
            pane.asked = Some((version, visible, wanted));
            let changed = !pane.degraded || !pane.highlights.is_empty() || pane.matching.is_some();
            pane.degraded = true;
            pane.highlights.clear();
            pane.matching = None;
            return changed;
        }

        if pane.asked.as_ref() != Some(&(version, visible.clone(), wanted)) {
            pane.syntax
                .request_buffer(pane.editor.buffer(), visible.clone(), caret);
            pane.asked = Some((version, visible, wanted));
        }
        let Some(outcome) = pane.syntax.poll() else {
            return false;
        };
        if outcome.version != pane.editor.version() {
            // The text changed while the highlighter was working.
            return false;
        }
        let changed = outcome.highlights != pane.highlights
            || outcome.degraded != pane.degraded
            || outcome.matching != pane.matching
            || outcome.foldables != pane.foldables;
        pane.highlights = outcome.highlights;
        pane.degraded = outcome.degraded;
        pane.matching = outcome.matching;
        pane.foldables = outcome.foldables;
        // A fold whose region is not there any more is forgotten: it would
        // hide lines that nothing can open again.
        let shown = pane.view.visible_range();
        pane.folds
            .forget_the_gone(pane.editor.buffer_mut(), &pane.foldables, shown);
        changed
    }

    /// Reads the file of a tab again, throwing away the changes in the buffer.
    pub(crate) fn reload_tab(&mut self, tab: TabId) {
        let Some(index) = self.tabs_state.tabs.index_of(tab) else {
            return;
        };
        let Some(path) = self.panes[index]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            return;
        };
        match self.workspace.open(&path) {
            Ok(document) => {
                let text = document.saved_text().to_owned();
                self.panes[index].editor.load_text(text);
                self.panes[index].document = Some(document);
                // The text of the file is new, so the folds of the old text
                // are of no use any more.
                let pane = &mut self.panes[index];
                pane.folds.clear(pane.editor.buffer_mut());
                self.status = Some(format!("已重新加载 {}", path.display()));
            }
            Err(error) => {
                self.status = Some(format!("重新加载失败：{error}"));
            }
        }
    }

    /// Grabs the viewport or jumps to the part of the file clicked on the map.
    ///
    /// The map shows the whole file, so a click on it says where in the file
    /// the person wants to be. The caret stays where it is: the map is for
    /// finding a place, not for moving the caret.
    pub(crate) fn press_minimap(&mut self, point: Point, column: usize, layout: &WindowLayout) {
        let Some(place) = layout.columns.get(column) else {
            return;
        };
        let Some(minimap) = place.minimap else {
            return;
        };
        let Some(tab) = self.groups.front_of(column) else {
            return;
        };
        let pane = &mut self.panes[tab];
        let total = pane.editor.buffer().line_count();
        let visible = ((place.body.size.height / pane.view.zoom().line_height()).floor() as usize).max(1);
        let first = pane.view.view.first_line;
        let map = pane.view.minimap(pane.editor.buffer());
        let (top, bottom) = map.geometry(minimap).viewport_edges(minimap, first, visible);
        if point.y >= top && point.y <= bottom {
            self.layout_state.minimap_drag = Some(MinimapDrag {
                column,
                tab,
                start_y: point.y,
                first_line: first,
            });
            return;
        }
        let Some(line) = map.line_at(point.y, minimap) else {
            return;
        };
        let first = line.saturating_sub(visible / 2).min(total.saturating_sub(1));
        pane.view.view.first_line = first;
    }

    /// Puts the caret on a line of the file that is open.
    pub(crate) fn go_to_line(&mut self, line: usize) {
        let pane = &mut self.panes[front_tab(&self.groups)];
        let buffer = pane.editor.buffer();
        if line == 0 || line > buffer.line_count() {
            return;
        }
        let offset = buffer.line_range(line - 1).start.0;
        pane.editor.set_carets(&[TextOffset(offset)]);
    }

    pub(crate) fn current_navigation_place(&self) -> Option<NavigationPlace> {
        let pane = self.panes.get(front_tab(&self.groups))?;
        let path = pane.document.as_ref()?.path().to_path_buf();
        let line = pane.editor.buffer().line_of_offset(pane.editor.caret().0) + 1;
        Some(NavigationPlace { path, line })
    }

    /// Records the change the agent proposed for the file that is open.
    ///
    /// The version of the buffer at this moment is the baseline: it is what
    /// the change is compared against when the user approves it. When the
    /// panel already holds a baseline — it was recorded when the change
    /// arrived — that one is used.
    pub(crate) fn note_pending_diff(&mut self, path: String, patch: Option<String>) {
        let Some(pane) = self.panes.get(front_tab(&self.groups)) else {
            return;
        };
        let current_version = pane.editor.version();
        let current_text = pane.editor.text();
        let baseline = self.agent_state.agent
            .as_ref()
            .and_then(|session| session.panel().diff_for(&path))
            .and_then(|proposal| {
                Some((
                    proposal.base_version.unwrap_or(current_version),
                    proposal.base_text.clone()?,
                ))
            });
        let (base_version, base_text) = baseline.unwrap_or((current_version, current_text));
        self.panels_state.pending_diff = Some(PendingDiff {
            patch,
            base_version,
            base_text,
            path,
        });
    }

    /// Scrolls the body so that the caret is on screen.
    pub(crate) fn keep_caret_visible(&mut self, scale_factor: f64) {
        let pane = &self.panes[front_tab(&self.groups)];
        let total_lines = pane.editor.buffer().line_count();
        let visible = self.visible_lines(scale_factor);
        let caret = pane.editor.caret().0;
        let pane = &mut self.panes[front_tab(&self.groups)];
        pane.view
            .ensure_caret_visible(pane.editor.buffer(), caret, total_lines, visible);
    }

    /// Keeps an editor action in view when it actually moved or changed text.
    ///
    /// Windows can deliver system keys such as Print Screen to the focused
    /// window. Those keys must not pull a manually scrolled viewport back to
    /// a caret that is intentionally off screen.
    pub(crate) fn keep_changed_editor_input_visible(
        &mut self,
        scale_factor: f64,
        previous_caret: usize,
        previous_version: u64,
    ) {
        let pane = &self.panes[front_tab(&self.groups)];
        if pane.editor.caret().0 != previous_caret
            || pane.editor.buffer().version() != previous_version
        {
            self.keep_caret_visible(scale_factor);
        }
    }

    /// Handles a mouse press in the editor body.
    ///
    /// Ctrl+click adds a caret instead of moving the one that is there.
    pub(crate) fn press_body(&mut self, scale_factor: f64) {
        if self.search_state.replace_review.is_some() { return; }
        let Some(cursor) = self.cursor else {
            return;
        };
        // A click takes the keyboard away from the tree first: the row that is
        // clicked gives it back to the tree at the end.
        self.explorer_state.explorer_focus = false;
        let size = self.window_size(scale_factor);
        if let Some(picker) = self.tasks_state.task_picker.as_ref() {
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            if let Some(number) = picker.task_at(cursor, viewport) {
                self.tasks_state.task_picker = None;
                let definition = self
                    .tasks_state
                    .task_definitions
                    .tasks
                    .get(number)
                    .cloned();
                if let Some(definition) = definition {
                    self.run_the_task(&definition);
                }
            }
            return;
        }
        if let Some(picker) = self.tasks_state.profile_picker.as_ref() {
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            if let Some(number) = picker.profile_at(cursor, viewport) {
                self.tasks_state.profile_picker = None;
                let profiles = self.the_terminal_profiles();
                if let Some(profile) = profiles.profiles.get(number) {
                    let name = profile.name.clone();
                    self.remember_the_default_profile(&name);
                }
            }
            return;
        }
        if let Some(palette) = self.search_state.palette.as_ref() {
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            if let Some(command) = palette.command_at(cursor, viewport) {
                let id = command.id.clone();
                self.search_state.palette = None;
                self.run_named_command(&id);
            }
            return;
        }
        // The menu of the bar that is open takes the click: a click on one of
        // its things runs that thing, a click on another title opens that
        // menu, and a click anywhere else closes the menu.
        if self.tabs_state.app_menu.is_some() {
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            let layout = self.window_layout(size);
            self.press_app_menu(cursor, &layout, viewport);
            return;
        }
        if let Some(menu) = self.tabs_state.tab_menu.take() {
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            if let Some(action) = menu.hit(cursor, viewport) {
                self.run_tab_menu_action(&menu, action);
            }
            return;
        }
        if let Some(menu) = self.explorer_state.explorer_menu.take() {
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            if let Some(action) = menu.hit(cursor, viewport) {
                self.run_explorer_menu_action(&menu, action);
            }
            return;
        }
        // The picker of the files takes the click while it is open: a click on
        // a row opens that file, and a click outside closes the picker. The
        // document behind it does not get the click.
        if self.search_state.quick_open.is_some() {
            self.press_quick_open(cursor, size);
            return;
        }
        // The messages float over the window, and the bell of them is in the
        // bar at the bottom: a click on either of them is not a click on the
        // document.
        if self.press_a_message(cursor, size) {
            return;
        }
        let layout = self.window_layout(size);
        if !self.a_modal_is_open() && let Some(edge) = panel_edge_at(&layout, cursor) {
            self.layout_state.resizing_panel = Some(edge);
            if matches!(edge, PanelEdge::Bottom) {
                self.layout_state.bottom_tab = self.visible_bottom_tab();
            }
            return;
        }
        if let Some(tab) = self.visible_bottom_tab()
            && layout.bottom_height > bottom_panel::HEADER
            && layout.bottom_panel.contains(cursor)
        {
            let panel = layout.bottom_panel;
            match bottom_panel::hit(panel, cursor) {
                Some(bottom_panel::Action::Hide) => self.hide_bottom_panel(),
                Some(bottom_panel::Action::Select(selected)) => {
                    self.select_bottom_tab(selected);
                    match selected {
                        BottomTab::Terminal if self.tasks_state.terminals.is_empty() => self.open_terminal(),
                        BottomTab::DebugConsole if self.debug_state.debug.is_some() => self.open_console(),
                        _ => {}
                    }
                }
                None if tab == BottomTab::Problems => {
                    let body = bottom_panel::content(panel);
                    // The filter row is above the problems: a click on it gives
                    // the keyboard to the filter, and a click on a problem
                    // takes it away again.
                    let filter_row = Rect::new(
                        body.origin.x,
                        body.origin.y,
                        body.size.width,
                        problem_filter::ROW_HEIGHT,
                    );
                    if filter_row.contains(cursor) {
                        self.layout_state.problem_filter.set_focused(true);
                        self.status = Some("筛选问题：打字就能筛，Esc 把键盘还回来".to_owned());
                        return;
                    }
                    self.layout_state.problem_filter.set_focused(false);
                    let rows = self.bottom_problem_rows(body);
                    if let Some(row) = sidebar::hit(&rows, cursor)
                        && let SideBarAction::OpenFileAt { path, line } = &row.action
                    {
                        self.jump_to_place(NavigationPlace { path: path.clone(), line: *line }, true);
                    }
                }
                None if tab == BottomTab::DebugConsole => {
                    self.layout_state.console_has_focus = self.debug_state.console.is_some();
                    self.agent_state.agent_input_focused = false;
                    self.press_the_debug_panel(cursor, size);
                }
                None if tab == BottomTab::Terminal => {
                    self.layout_state.activity_focus = false;
                    self.agent_state.agent_input_focused = false;
                    self.tasks_state.terminal_has_focus = !self.tasks_state.terminals.is_empty();
                    // The row of the terminals is above the screen of the
                    // terminal: a click on one of them shows that one.
                    let total = self.tasks_state.terminals.len();
                    for number in 0..total {
                        let place = bottom_panel::the_terminal_tab(panel, number, total);
                        if place.contains(cursor) {
                            self.tasks_state.active_terminal = number;
                            self.tasks_state.terminal_has_focus = true;
                            break;
                        }
                    }
                }
                None => {}
            }
            return;
        }
        // The bar with the activities is on the left of the window: a click
        // there picks the section of the side bar. The status bar is drawn
        // over the bottom of the bar, so it is not part of it.
        if layout.activity_bar.contains(cursor) && cursor.y < layout.status_bar.origin.y {
            self.take_the_keyboard_from_the_terminal();
            self.agent_state.agent_input_focused = false;
            if activity_bar::settings_rect(layout.activity_bar).contains(cursor) {
                self.open_settings();
                return;
            }
            self.press_activity_bar(cursor, &layout);
            return;
        }
        if let Some(renderer) = self.renderer.as_mut()
            && let Some(index) = menu_bar::index_at(
                layout.menu_bar, cursor,
                &mut RendererMeasurer::new(renderer, TextFamily::SansSerif),
            )
        {
            self.open_app_menu(index);
            return;
        }
        if layout.agent_panel.contains(cursor) {
            self.focus_agent_input();
            let (_, send) = agent_composer_bounds(layout.agent_panel);
            if send.contains(cursor) && !self.agent_state.agent_input.text().trim().is_empty() {
                self.submit_agent_input();
            }
            return;
        }
        // Which column is the click in? The click gives the keyboard to the
        // column it is in: that is what the person means.
        let column = self.column_of_the_click(cursor, &layout);
        if let Some(column) = column {
            self.layout_state.console_has_focus = false;
            self.layout_state.activity_focus = false;
            self.agent_state.agent_input_focused = false;
            self.take_the_keyboard_from_the_terminal();
            let Some(place) = layout.columns.get(column) else {
                return;
            };
            // The tab strip stays interactive above built-in pages.
            if place.tab_bar.contains(cursor) {
                self.press_tab_bar(cursor, column, &layout);
                return;
            }
            // A page of the editor is not text: a click in it belongs to the
            // page, not to the document behind it.
            let front = self.groups.front_of(column);
            let kind = front
                .and_then(|tab| self.tabs_state.tabs.tabs().get(tab))
                .map(|tab| tab.kind);
            if let Some(kind @ (TabKind::Welcome | TabKind::Settings | TabKind::Shortcuts)) = kind {
                self.press_the_page(cursor, place, kind);
                return;
            }
            // The path above the text: a click on a piece of it says where the
            // person wants to be.
            if place.breadcrumbs.contains(cursor) {
                self.press_breadcrumbs(cursor, column, &layout);
                return;
            }
            // The strip with the line numbers: the arrow of a region is in it,
            // and a click on the arrow folds the region or opens it again.
            if place.gutter.size.width > 0.0 && place.gutter.contains(cursor) {
                self.press_gutter(cursor, column, &layout);
                return;
            }
            // The map of the document is on the right of the text: a click on
            // it says where in the file to go.
            if let Some(minimap) = place.minimap
                && minimap.contains(cursor)
            {
                self.press_minimap(cursor, column, &layout);
                return;
            }
        }
        if layout.sidebar.size.width > 0.0 && layout.sidebar.contains(cursor) {
            self.press_side_bar(cursor, layout.sidebar, layout.sidebar_content());
            return;
        }
        // The text of the document is in the column that was clicked.
        let Some(column) = column else {
            return;
        };
        let Some(place) = layout.columns.get(column) else {
            return;
        };
        let body = place.body;
        if !body.contains(cursor) {
            return;
        }
        // The find bar floats over the text: a click on one of its buttons
        // turns a rule of the search on and off, and does not move the caret
        // of the document behind it.
        if self.find.is_some()
            && let Some(rule) = find_rule_at(body, self.find.as_ref().is_some_and(|find| find.replacing()), cursor)
        {
            self.toggle_the_rule_of_the_search(rule);
            return;
        }
        // Alt+click adds another caret; Ctrl+click follows the definition,
        // matching the navigation gesture used by VS Code.
        let follow_definition = self.modifiers.control_key() && !self.modifiers.alt_key();
        let add = self.modifiers.alt_key();
        let Some(tab) = self.groups.front_of(column) else {
            return;
        };
        let pane = &mut self.panes[tab];
        pane.view.press(
            &mut pane.editor,
            cursor.x - body.origin.x,
            cursor.y - body.origin.y,
            add,
        );
        // A double click picks the word under the pointer and a triple click
        // picks the line, the way they do in VS Code.
        let clicks = self.clicks.note(cursor, std::time::Instant::now());
        if clicks >= 2 {
            self.pick_the_word_or_the_line(tab, clicks);
        }
        self.keep_caret_visible(scale_factor);
        if follow_definition {
            self.request_navigation(NavigationRequest::Definition);
        }
    }

    /// Picks the word under the caret, or the line it is on.
    ///
    /// The second click picks the word and the third one picks the line.
    pub(crate) fn pick_the_word_or_the_line(&mut self, tab: usize, clicks: u32) {
        let pane = &mut self.panes[tab];
        let caret = TextOffset(pane.editor.caret().0);
        let buffer = pane.editor.buffer();
        let range = if clicks >= 3 {
            Some(codeweaver_editor_core::select::the_line_at(buffer, caret))
        } else {
            codeweaver_editor_core::select::the_word_at(buffer, caret)
        };
        let Some(range) = range else {
            return;
        };
        pane.editor.select_range(range.start, range.end);
    }

    /// Handles a click in the strip with the line numbers.
    ///
    /// The arrow of a region that can be folded is drawn in that strip: a
    /// click on it folds the region, and a click on it again opens it.
    pub(crate) fn press_gutter(&mut self, cursor: Point, column: usize, layout: &WindowLayout) {
        let Some(place) = layout.columns.get(column) else {
            return;
        };
        let Some(tab) = self.groups.front_of(column) else {
            return;
        };
        let pane = &mut self.panes[tab];
        let line_height = pane.view.zoom().line_height();
        let caret_line = pane.editor.buffer().line_of_offset(pane.editor.caret().0);
        let has_fix = pane.annotations.iter().any(|annotation| {
            pane.editor.buffer().line_of_offset(annotation.range.start) == caret_line
        });
        let fix_hit = has_fix && pane.view.y_of_line(pane.editor.buffer(), caret_line).is_some_and(|y| {
            Rect::new(place.gutter.origin.x + place.gutter.size.width - 20.0, place.body.origin.y + y, 18.0, line_height).contains(cursor)
        });
        if fix_hit {
            self.request_code_action();
            return;
        }
        for foldable in &pane.foldables {
            let Some(y) = pane.view.y_of_line(pane.editor.buffer(), foldable.line) else {
                continue;
            };
            if !folding::arrow_rect(place.gutter, y, line_height).contains(cursor) {
                continue;
            }
            // The arrow folds the region, or opens it again.
            if pane.folds.is_folded(pane.editor.buffer(), foldable) {
                pane.folds.unfold(pane.editor.buffer_mut(), foldable);
            } else {
                pane.folds.fold(pane.editor.buffer_mut(), foldable);
            }
            return;
        }
    }

    /// Folds every region of the file that can be folded.
    ///
    /// The regions the highlighter knows are the ones that begin on a line
    /// that is on screen. Folding the whole file needs the regions of the
    /// whole file, so the file is parsed once here and the regions of that
    /// parse are the answer.
    ///
    /// The parse is the price of the answer. It is paid once, when the
    /// command is pressed, and the file is the one the person is looking at.
    pub(crate) fn fold_every_region(&mut self) {
        let tab = front_tab(&self.groups);
        let Some(regions) = self.all_foldables_of(tab) else {
            self.status = Some("这个文件里没有可以折叠的区域".to_owned());
            return;
        };
        let folded = {
            let pane = &mut self.panes[tab];
            pane.folds.fold_all(pane.editor.buffer_mut(), &regions)
        };
        self.status = Some(format!("折叠了 {folded} 处"));
    }

    /// Opens every region of the file that is folded.
    pub(crate) fn open_every_region(&mut self) {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        let count = pane.folds.len();
        pane.folds.clear(pane.editor.buffer_mut());
        self.status = Some(if count == 0 {
            "这个文件里没有折叠的区域".to_owned()
        } else {
            format!("展开了 {count} 处")
        });
    }

    /// Folds the region the caret is in, or opens it again.
    ///
    /// The region is the smallest one that holds the caret: a caret inside a
    /// function inside a module is in the function, and folding the module
    /// would take the caret out of sight.
    pub(crate) fn toggle_the_region_at_the_caret(&mut self) {
        let tab = front_tab(&self.groups);
        let Some(regions) = self.all_foldables_of(tab) else {
            self.status = Some("光标所在的地方没有可以折叠的区域".to_owned());
            return;
        };
        let caret = self.panes[tab].editor.caret().0;
        let Some(region) = regions
            .iter()
            .filter(|region| region.origin <= caret && caret <= region.end)
            .min_by_key(|region| region.end - region.origin)
        else {
            self.status = Some("光标所在的地方没有可以折叠的区域".to_owned());
            return;
        };
        let region = *region;
        let pane = &mut self.panes[tab];
        if pane.folds.is_folded(pane.editor.buffer(), &region) {
            pane.folds.unfold(pane.editor.buffer_mut(), &region);
            self.status = Some("展开了这一处".to_owned());
        } else {
            pane.folds.fold(pane.editor.buffer_mut(), &region);
            self.status = Some("折叠了这一处".to_owned());
        }
    }

    /// The regions of the whole file that can be folded.
    ///
    /// The highlighter answers for the part of the text that is on screen: a
    /// region that begins off the screen has no arrow next to it. The whole
    /// file needs the regions of the whole file, so the file is parsed once
    /// here and the regions of that parse are the answer.
    ///
    /// `None` when there is no answer: a file without a grammar has no
    /// regions, and a file that is too big to be parsed has none either.
    pub(crate) fn all_foldables_of(&self, tab: usize) -> Option<Vec<Foldable>> {
        let pane = &self.panes[tab];
        let path = pane.document.as_ref()?.path();
        let language = Language::from_path(path)?;
        let text = pane.editor.text();
        let mut syntax = Syntax::new();
        syntax.set_language(Some(language));
        // The limits of the pane are the limits here: a file that the pane
        // does not highlight is a file that cannot be folded either.
        syntax.set_policy(pane.policy);
        syntax.parse_text(
            &text,
            pane.editor.version(),
            pane.editor.buffer().line_count(),
        );
        let regions = syntax.foldables_of_text(&text, 0..text.len());
        (!regions.is_empty()).then_some(regions)
    }

    /// Takes the person to the place of a frame in the code.
    ///
    /// The file of the frame is opened and the caret is put on the line the
    /// frame is on: that is where the program is.
    pub(crate) fn jump_to_the_frame(&mut self, index: usize) {
        let Some(debug) = self.debug_state.debug.as_ref() else {
            return;
        };
        let Some(frame) = debug.frames.get(index) else {
            return;
        };
        let Some((path, line)) = debug::place_of(frame) else {
            // The adapter did not say where the program is: the editor says
            // so instead of doing nothing.
            self.status = Some("这一帧没有位置，跳不了".to_owned());
            return;
        };
        if !self.open_file(&path) {
            // The file could not be opened: the reason was said already.
            return;
        }
        let pane = &mut self.panes[front_tab(&self.groups)];
        let offset = pane.editor.buffer().line_range(line.saturating_sub(1) as usize).start;
        pane.editor.set_carets(&[offset]);
        // The line of the frame is scrolled into the picture: a place that
        // is not on the screen is not a place.
        let scale_factor = self
            .window
            .as_ref()
            .map(|window| window.scale_factor())
            .unwrap_or(1.0);
        self.keep_caret_visible(scale_factor);
        self.status = Some(format!(
            "跳到 {} 的第 {line} 行",
            path.file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| path.display().to_string())
        ));
    }

    /// Moves the caret one visual line up or down.
    ///
    /// When the caret is on the edge of the screen, the body scrolls first,
    /// so the caret can keep moving.
    pub(crate) fn move_caret_vertically(&mut self, scale_factor: f64, delta: isize) {
        {
            let pane = &mut self.panes[front_tab(&self.groups)];
            if pane.view.move_vertical(&mut pane.editor, delta) {
                return;
            }
        }
        let total_lines = self.panes[front_tab(&self.groups)].editor.buffer().line_count();
        self.panes[front_tab(&self.groups)].view.scroll(delta, total_lines);
        self.rebuild_layout(scale_factor);
        let pane = &mut self.panes[front_tab(&self.groups)];
        pane.view.move_vertical(&mut pane.editor, delta);
    }

    /// Scrolls the body the way the wheel was turned.
    ///
    /// A positive delta means the wheel was turned away from the user, which
    /// shows the text above.
    pub(crate) fn scroll_body_by_wheel(&mut self, delta: f32) {
        let accumulated = self.wheel_remainder + delta;
        let lines = accumulated.trunc();
        self.wheel_remainder = accumulated - lines;
        if lines != 0.0 {
            self.scroll_body(-(lines as isize));
        }
    }

    /// Asks the server what could come next at the caret.
    pub(crate) fn completion_target(&self) -> Option<CompletionOrigin> {
        let tab = front_tab(&self.groups);
        let pane = &self.panes[tab];
        Some(CompletionOrigin {
            tab,
            uri: pane.document_uri.clone()?,
            version: pane.editor.buffer().version(),
            caret: pane.editor.caret().0,
        })
    }

    /// Puts the places the server lit up into the document.
    pub(crate) fn receive_the_highlights(
        &mut self,
        answer: Result<Vec<codeweaver_lsp::protocol::DocumentHighlight>, codeweaver_lsp::LspError>,
    ) -> bool {
        let Some((uri, word)) = self.language_state.highlight_request.take() else { return false; };
        let Ok(highlights) = answer else { return false; };
        let pane = &mut self.panes[front_tab(&self.groups)];
        if pane.document_uri.as_deref() != Some(uri.as_str()) {
            return false;
        }
        // The answer is about the word the caret was on then. The caret may
        // have moved since, and the answer would be about a word that is not
        // the one the person is looking at.
        if lsp::the_word_at(pane.editor.buffer(), pane.editor.caret().0) != Some(word) {
            return false;
        }
        pane.occurrences = lsp::highlights_for(pane.editor.buffer(), &highlights);
        true
    }

    /// Opens the box that asks for the new name.
    ///
    /// The box starts with the name that is under the caret, so that the
    /// usual case is a change of a few letters.
    ///
    /// When the server can say whether the place of the caret can be renamed,
    /// it is asked first: the word under the caret is not always the thing
    /// that can be renamed, and the server knows that better than the editor
    /// does.
    pub(crate) fn open_rename_box(&mut self) {
        if self.language_state.server.is_none() {
            self.status = Some("没有语言服务器，重命名不了".to_owned());
            return;
        }
        let Some(uri) = self.panes[front_tab(&self.groups)].document_uri.clone() else {
            self.status = Some("这个文件没有语言服务器，重命名不了".to_owned());
            return;
        };
        let supports = self.language_state.server
            .as_ref()
            .map(|server| server.supports_prepare_rename())
            .unwrap_or(false);
        if supports {
            let caret = self.panes[front_tab(&self.groups)].editor.caret().0;
            let position =
                lsp::position_of(self.panes[front_tab(&self.groups)].editor.buffer(), caret);
            let outcome = self.language_state.server
                .as_ref()
                .map(|server| server.request_prepare_rename(&uri, position));
            match outcome {
                Some(Ok(())) => {
                    self.language_state.preparing_rename = Some(PrepareRename {
                        uri,
                        version: self.panes[front_tab(&self.groups)].editor.version(),
                    });
                    self.status = Some("正在问服务器这里能不能重命名…".to_owned());
                    return;
                }
                Some(Err(error)) => {
                    tracing::warn!(
                        "could not ask the server whether the place can be renamed: {error}"
                    );
                    // The editor falls back to what it can do by itself, and
                    // the reason the server could not be asked is said.
                    self.open_the_rename_box_at_the_caret(Some(&format!(
                        "问服务器能不能重命名失败：{error}；按本地判断"
                    )));
                    return;
                }
                None => {}
            }
        }
        // The server cannot say what it thinks: the editor uses the name
        // that is under the caret.
        self.open_the_rename_box_at_the_caret(None);
    }

    /// Opens the box with the name that is under the caret.
    ///
    /// `note` is said before the rest, when there is something to say about
    /// why the editor is doing this by itself.
    pub(crate) fn open_the_rename_box_at_the_caret(&mut self, note: Option<&str>) {
        let caret = self.panes[front_tab(&self.groups)].editor.caret().0;
        let Some((start, end)) =
            rename::word_at_caret(self.panes[front_tab(&self.groups)].editor.buffer(), caret)
        else {
            self.status = Some("光标处没有可以重命名的名字".to_owned());
            return;
        };
        let name = self.panes[front_tab(&self.groups)]
            .editor
            .buffer()
            .slice(TextOffset(start)..TextOffset(end))
            .to_owned();
        self.panels_state.rename_box = Some(RenameBox::new(name, start));
        self.take_the_keyboard_from_the_terminal();
        let mut status = String::from("输入新名字，回车确认，Esc 取消");
        if let Some(note) = note {
            status = format!("{note}；{status}");
        }
        self.status = Some(status);
    }

    /// Makes the changes of a rename that the user has agreed to.
    ///
    /// The edits of one file are one change of that file: they go in as one
    /// transaction, so one undo takes the whole renaming back.
    ///
    /// A file that is not open in the editor is written to disk through the
    /// workspace service, which refuses to overwrite a file that changed
    /// behind the editor's back.
    pub(crate) fn apply_the_renaming(&mut self, preview: RenamePreview) {
        let outcome = self.apply_workspace_edit(
            &preview.edit,
            &preview.request.uri,
            preview.request.version,
            "重命名",
        );
        let Some(reason) = outcome.reason else {
            if !outcome.changed {
                self.status = Some("没有地方真的被改".to_owned());
                return;
            }
            let mut message = format!("已重命名为 {}", preview.request.new_name);
            message.push_str(&format!("（改了 {} 处", preview.summary.places));
            if outcome.files > 1 {
                message.push_str(&format!("，分布在 {} 个文件里", outcome.files));
            }
            if outcome.written > 0 {
                message.push_str(&format!(
                    "，其中 {} 个不在编辑器里，已写入磁盘",
                    outcome.written
                ));
            }
            message.push('）');
            self.status = Some(message);
            return;
        };
        self.status = Some(reason);
    }

    /// Puts the edits of a change where they belong.
    ///
    /// The edits of one file are one change of that file: they go in as one
    /// transaction, so one undo takes the whole change back.
    ///
    /// A file that is not open in the editor is written to disk through the
    /// workspace service, which refuses to overwrite a file that changed
    /// behind the editor's back.
    ///
    /// `uri` is the file the change was asked about, and `version` is the
    /// version of its text when the question was asked: a change that does
    /// not fit the text that is there now is not put in.
    ///
    /// `what` is how the change is called to the user: a renaming and a code
    /// action are the same work with different words.
    pub(crate) fn apply_workspace_edit(
        &mut self,
        edit: &WorkspaceEdit,
        uri: &str,
        version: u64,
        what: &str,
    ) -> EditOutcome {
        // The change is about the file that was asked about. The tab on
        // screen may be another one by now, and the file may be gone.
        let Some(pane) = self.pane_of_a_file(uri) else {
            return EditOutcome::failed(format!("{what}的那个文件已经不在编辑器里了"));
        };
        if version != self.panes[pane].editor.version() {
            return EditOutcome::failed(format!("文件在{what}期间变了，{what}结果没有用上"));
        }
        if !edit.resource_operations.is_empty() {
            return EditOutcome::failed("服务器要改文件的名字，这个编辑器还做不到".to_owned());
        }
        let files = edit.files();
        if files.is_empty() {
            return EditOutcome::failed("没有要改的地方".to_owned());
        }

        // Every file is worked out before anything is changed: a change that
        // lands in the wrong place is worse than no change at all.
        let mut planned: Vec<(String, FileChanges)> = Vec::new();
        for file in &files {
            let edits = edit.edits_of(file);
            if edits.is_empty() {
                continue;
            }
            let Some(changes) = self.changes_of_a_file(file, &edits) else {
                return EditOutcome::failed(format!(
                    "{what}结果和 {} 对不上，没有改",
                    codeweaver_lsp::protocol::uri_to_path(file)
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|| file.clone())
                ));
            };
            planned.push((file.clone(), changes));
        }
        if planned.is_empty() {
            return EditOutcome::failed("没有要改的地方".to_owned());
        }

        // The files that are not open in the editor go to disk first: if one
        // of them cannot be written, nothing is changed in the editor either.
        let mut written = 0usize;
        for (file, changes) in &planned {
            if self.pane_of_a_file(file).is_some() {
                continue;
            }
            if let Err(error) = self.write_a_file(file, changes) {
                return EditOutcome::failed(format!("{what}没有做完：{error}"));
            }
            written += 1;
        }

        // The files that are open in the editor change in their buffers.
        let mut changed_files = 0usize;
        for (file, changes) in &planned {
            let Some(index) = self.pane_of_a_file(file) else {
                continue;
            };
            if let Err(error) = self.panes[index].editor.replace_edits(changes.clone()) {
                return EditOutcome::failed(format!("{what}结果写不进去：{error}"));
            }
            changed_files += 1;
        }
        if changed_files > 0 {
            self.sync_dirty_flags();
            // The server has to hear about the new text: its answers are
            // about the text that is on screen and not about the text as the
            // file was opened.
            for index in 0..self.panes.len() {
                self.tell_server_about_the_change_of(index);
            }
        }
        EditOutcome {
            changed: changed_files + written > 0,
            files: changed_files + written,
            written,
            reason: None,
        }
    }

    /// The tab whose file is the one with the given URI.
    pub(crate) fn pane_of_a_file(&self, uri: &str) -> Option<usize> {
        // The paths are compared and not the texts of the URIs: a server
        // says a file in its own spelling, and a file that is open is not
        // recognized as open when it is spelled another way. A file that is
        // not recognized is written to the disk behind the back of the
        // person who is editing it.
        let path = codeweaver_lsp::protocol::uri_to_path(uri)?;
        self.panes.iter().position(|pane| {
            pane.document
                .as_ref()
                .is_some_and(|document| lsp::same_file(document.path(), &path))
        })
    }

    /// The changes of one file, as ranges of its text.
    ///
    /// The file is the one that is open in the editor, or the one on disk
    /// when it is not open. A place that is not in the file means the answer
    /// is about a different text, and the file is not changed at all.
    pub(crate) fn changes_of_a_file(
        &self,
        uri: &str,
        edits: &[TextEdit],
    ) -> Option<Vec<(std::ops::Range<TextOffset>, String)>> {
        if let Some(index) = self.pane_of_a_file(uri) {
            return lsp::rename_changes(self.panes[index].editor.buffer(), edits);
        }
        let path = codeweaver_lsp::protocol::uri_to_path(uri)?;
        let document = self.workspace.open(&path).ok()?;
        lsp::rename_changes(&codeweaver_text::Buffer::new(document.saved_text()), edits)
    }

    /// Where the caret is: the line and the column, counting from one.
    pub(crate) fn caret_position(&self) -> (usize, usize) {
        let pane = &self.panes[front_tab(&self.groups)];
        let buffer = pane.editor.buffer();
        let caret = pane.editor.caret().0;
        let line = buffer.line_of_offset(caret);
        let start = buffer.line_range(line).start.0;
        let column = buffer.slice(TextOffset(start)..TextOffset(caret)).chars().count();
        (line + 1, column + 1)
    }

    /// Asks the agent to explain the code that is selected.
    ///
    /// A person who asks "what is this" means the selection, and when there
    /// is no selection the line under the caret.
    pub(crate) fn ask_about_the_selection(&mut self) {
        let front = front_tab(&self.groups);
        let Some(pane) = self.panes.get(front) else {
            self.refuse("没有文件可以问");
            return;
        };
        let buffer = pane.editor.buffer();
        let range = pane.editor.selection().range(buffer);
        let text = if range.is_empty() {
            let line = buffer.line_of_offset(pane.editor.caret().0);
            let from = buffer.line_range(line).start;
            let to = buffer.line_range(line).end;
            buffer.slice(from..to)
        } else {
            buffer.slice(range)
        };
        if text.trim().is_empty() {
            self.refuse("先选中一段代码，或者把光标放在一行上");
            return;
        }
        let document = pane.document.as_ref();
        let path = document
            .map(|document| document.display_path())
            .unwrap_or_else(|| "未保存的文件".to_owned());
        let language = document
            .and_then(|document| self.the_language_of(document.path()))
            .map(|language| language_label(Some(language)))
            .unwrap_or("纯文本")
            .to_owned();
        let question = ai_ask::about_the_selection(&path, &text, &language);
        self.ask_the_agent_about(question);
    }

    /// Puts the work that was not saved into the document that is on screen.
    ///
    /// The red line is about that work, and there has to be some for the
    /// question to mean anything: a device that is lost may not take the
    /// unsaved text of the person with it.
    ///
    /// The text goes in through the editor's own way of writing text into a
    /// document — the same road a keystroke takes.
    pub(crate) fn put_the_unsaved_work_in(&mut self) {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        let end = TextOffset(pane.editor.text().len());
        pane.editor.set_carets(&[end]);
        let marker = format!("\n{}", fault::MARKER);
        if let Err(error) = pane.editor.insert(&marker) {
            tracing::error!("the marker of the fault did not go into the document: {error}");
        }
    }

    /// The address of the file of a tab.
    ///
    /// The address comes from the path of the file and not from the language
    /// server: a file that has no server still has an address, and a
    /// breakpoint can be put on it.
    pub(crate) fn uri_of_a_pane(&self, pane: usize) -> Option<String> {
        let path = self.panes[pane]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())?;
        Some(codeweaver_lsp::protocol::file_uri(&path))
    }

    /// The line the caret is on.
    pub(crate) fn the_line_of_the_caret(&self) -> Option<u32> {
        let caret = self.panes[front_tab(&self.groups)].editor.caret().0;
        let line = self.panes[front_tab(&self.groups)].editor.buffer().line_of_offset(caret) + 1;
        Some(line as u32)
    }

    /// Moves the breakpoints of one file to the lines the text is on now.
    ///
    /// Returns whether a breakpoint moved.
    pub(crate) fn follow_the_breakpoints_of(&mut self, pane: usize) -> bool {
        let Some(uri) = self.uri_of_a_pane(pane) else {
            return false;
        };
        let moved = {
            let Self { panes, debug_state, .. } = self;
            let buffer = panes[pane].editor.buffer();
            debug_state.breakpoints.follow(&uri, buffer)
        };
        if !moved {
            return false;
        }
        // The adapter has to hear about the new lines.
        self.tell_the_adapter_about_the_breakpoints(&uri);
        true
    }

    /// What the commands may ask about.
    ///
    /// The editor tells the registry what is true right now; the registry
    /// says which commands that lets it run.
    pub(crate) fn command_context(&self) -> CommandContext {        let pane = &self.panes[front_tab(&self.groups)];
        let has_name_at_caret = rename::word_at_caret(pane.editor.buffer(), pane.editor.caret().0)
            .is_some();
        let has_repository = pane
            .document
            .as_ref()
            .and_then(|document| git::repository_root(document.path()))
            .is_some();
        CommandContext {
            has_file: pane.document.is_some(),
            has_name_at_caret,
            has_repository,
            has_workspace: self.session_state.open_workspace.is_some(),
        }
    }

    /// The lines of the file that is open, the first line first.
    ///
    /// The lines are read only when the `:` in the box asks for them: reading
    /// the whole document for every key stroke would be a waste.
    pub(crate) fn the_lines_of_the_open_file(&self) -> Vec<String> {
        let Some(pane) = self.panes.get(front_tab(&self.groups)) else {
            return Vec::new();
        };
        pane.editor
            .buffer()
            .text()
            .lines()
            .map(|line| line.trim_end_matches('\r').to_owned())
            .collect()
    }

    /// Puts the caret on that line, and on that column of it when one is
    /// named.
    pub(crate) fn go_to_the_line(&mut self, line: u32, column: Option<u32>) {
        let Some(pane) = self.panes.get_mut(front_tab(&self.groups)) else {
            return;
        };
        let line = line.saturating_sub(1) as usize;
        let start = pane.editor.buffer().line_range(line).start;
        let offset = match column {
            Some(column) => {
                let end = pane.editor.buffer().line_range(line).end;
                let text = pane.editor.buffer().slice(start..end);
                let column = column.saturating_sub(1) as usize;
                // The column is counted in characters, and the text of the
                // line may hold more of them than the line has bytes.
                let taken: String = text.chars().take(column).collect();
                codeweaver_text::TextOffset(start.0 + taken.len())
            }
            None => start,
        };
        pane.editor.set_carets(&[offset]);
        self.keep_caret_visible(1.0);
        self.status = Some(format!("跳到了第 {} 行", line + 1));
    }

    /// Opens the file a symbol is in, and puts the caret on its line.
    pub(crate) fn open_symbol_entry(&mut self, entry: &SymbolEntry, place: &str) {
        if !self.open_file(&entry.path) {
            return;
        }
        let pane = &mut self.panes[front_tab(&self.groups)];
        let line = entry.line.saturating_sub(1);
        let offset = pane.editor.buffer().line_range(line).start;
        pane.editor.set_carets(&[offset]);
        // The line of the symbol is scrolled into the picture: a place that
        // is not on the screen is not opened.
        let scale_factor = self
            .window
            .as_ref()
            .map(|window| window.scale_factor())
            .unwrap_or(1.0);
        self.keep_caret_visible(scale_factor);
        self.status = Some(format!(
            "打开了 {place} 的第 {} 行（{} {}）",
            entry.line,
            entry.kind.name(),
            entry.name
        ));
    }

    /// Changes one file of a bulk edit.
    ///
    /// A file that is open is changed in its buffer, and the step is taken
    /// out of the undo stack of that buffer: the change belongs to the
    /// workspace now, and it may only be taken back once. A file that is not
    /// open is written to the disk.
    ///
    /// Returns the account of the file, or `None` when the file was left
    /// alone.
    pub(crate) fn apply_one_bulk_edit(
        &mut self,
        path: &Path,
        original: &str,
        changes: Vec<(Range<TextOffset>, String)>,
    ) -> Result<Option<workspace_undo::DocumentUndo>, String> {
        let mut edits: Vec<(Range<usize>, String)> = changes
            .into_iter()
            .map(|(range, replacement)| (range.start.0..range.end.0, replacement))
            .collect();
        // The buffer wants the edits in order, and it wants them not to
        // touch each other.
        edits.sort_by_key(|(range, _)| (range.start, range.end));
        if let Some(index) = self.open_pane_for_search_path(path) {
            let pane = &self.panes[index];
            let disk_matches = pane.document.as_ref().is_some_and(|opened| {
                self.workspace.open(path).is_ok_and(|current| current.fingerprint() == opened.fingerprint())
            });
            if pane.editor.text() != original || !disk_matches {
                return Err("缓冲区或磁盘已改变".to_owned());
            }
            let version = pane.editor.buffer().version();
            let text_edits: Vec<codeweaver_text::TextEdit> = edits
                .iter()
                .map(|(range, replacement)| {
                    codeweaver_text::TextEdit::new(
                        TextOffset(range.start)..TextOffset(range.end),
                        replacement.clone(),
                    )
                })
                .collect();
            let plan = workspace_undo::FileEditPlan::new(path, text_edits);
            let transaction = plan.transaction(version);
            self.panes[index]
                .editor
                .apply_transaction(transaction.clone())
                .map_err(|error| error.to_string())?;
            // The step is taken out of the undo stack of the document: it
            // belongs to the workspace now, and it may only be taken back
            // once.
            let Some(entry) = self.panes[index].editor.take_undo_entry() else {
                return Err("这次改动没有留下可以退回的记录".to_owned());
            };
            let after = self.panes[index].editor.text();
            return Ok(Some(workspace_undo::DocumentUndo::with_content(
                path,
                entry.inverse,
                transaction,
                entry.carets_from,
                entry.carets_to,
                workspace_undo::FileContent::new(original, after),
            )));
        }
        // The file is not open: the change is worked out on a buffer of its
        // own, and the result is written to the disk.
        let mut document = self.workspace.open(path).map_err(|error| error.to_string())?;
        if document.saved_text() != original {
            return Err("磁盘内容已改变".to_owned());
        }
        let mut buffer = codeweaver_text::Buffer::new(original);
        let text_edits: Vec<codeweaver_text::TextEdit> = edits
            .iter()
            .map(|(range, replacement)| {
                codeweaver_text::TextEdit::new(
                    TextOffset(range.start)..TextOffset(range.end),
                    replacement.clone(),
                )
            })
            .collect();
        let forward = workspace_undo::FileEditPlan::new(path, text_edits).transaction(buffer.version());
        let applied = buffer.apply(forward.clone()).map_err(|error| error.to_string())?;
        let after = buffer.text();
        self.workspace.save(&mut document, &after).map_err(|error| error.to_string())?;
        Ok(Some(workspace_undo::DocumentUndo::with_content(
            path,
            applied.inverse,
            forward,
            Vec::new(),
            Vec::new(),
            workspace_undo::FileContent::new(original, after),
        )))
    }

    /// The state of the open documents right now.
    ///
    /// The undo stack of the workspace uses it to know whether a change that
    /// touched several files is still the newest one: the depth of the undo
    /// stack of a document is the same as it was then, and nobody has touched
    /// that document since.
    pub(crate) fn the_mark_of_the_open_documents(&self) -> workspace_undo::UndoMark {
        let depths = self
            .panes
            .iter()
            .filter_map(|pane| {
                let path = pane.document.as_ref()?.path().to_path_buf();
                Some((path, pane.editor.undo_depth()))
            })
            .collect();
        workspace_undo::UndoMark::new(depths)
    }

    /// Whether the newest change is the one that touched several files.
    ///
    /// It is not, when the person changed a document after that change: the
    /// change in the document is newer, and it is the one that goes back.
    pub(crate) fn the_workspace_change_is_the_newest(&self) -> bool {
        let Some(group) = self.workspace_undo.peek() else {
            return false;
        };
        let Some(mark) = group.mark() else {
            return true;
        };
        for pane in &self.panes {
            let Some(path) = pane.document.as_ref().map(|document| document.path()) else {
                continue;
            };
            // A document that was not open then is a new one: nobody has
            // changed it, unless its own undo stack says otherwise.
            let expected = mark.depth_of(path).unwrap_or(0);
            if pane.editor.undo_depth() != expected {
                return false;
            }
        }
        true
    }

    /// Adds one step of the indentation to the lines in front.
    ///
    /// The Tab key does this: with nothing selected it puts one step at the
    /// caret, and with lines selected it adds one step to every line the
    /// selection touches.
    pub(crate) fn indent_the_lines(&mut self) {
        let indent = self.the_indentation_of_the_front_pane();
        let tab = front_tab(&self.groups);
        let editor = &mut self.panes[tab].editor;
        let nothing_is_selected = editor
            .selections()
            .iter()
            .all(|selection| selection.is_empty(editor.buffer()));
        let result = if nothing_is_selected {
            editor.insert_indent(&indent)
        } else {
            editor.indent_lines(&indent)
        };
        if let Err(error) = result {
            self.status = Some(format!("缩进没有成功：{error}"));
        }
    }

    /// Takes one step of the indentation away from the lines in front.
    ///
    /// This is what the Shift+Tab key does.
    pub(crate) fn outdent_the_lines(&mut self) {
        let indent = self.the_indentation_of_the_front_pane();
        let tab = front_tab(&self.groups);
        if let Err(error) = self.panes[tab].editor.outdent_lines(&indent) {
            self.status = Some(format!("缩进没有成功：{error}"));
        }
    }

    /// Turns the comments of the lines in front on or off.
    pub(crate) fn toggle_the_comment(&mut self) {
        let Some(token) = self.the_comment_token_of_the_front_file() else {
            return;
        };
        let tab = front_tab(&self.groups);
        if let Err(error) = self.panes[tab].editor.toggle_line_comment(token) {
            self.status = Some(format!("注释没有成功：{error}"));
        }
    }

    /// Moves the lines in front one line up or down.
    pub(crate) fn move_the_lines(&mut self, up: bool) {
        let tab = front_tab(&self.groups);
        let editor = &mut self.panes[tab].editor;
        let result = if up {
            editor.move_lines_up()
        } else {
            editor.move_lines_down()
        };
        if let Err(error) = result {
            self.status = Some(format!("行没有动：{error}"));
        }
    }

    /// Copies the lines in front one line up or down.
    pub(crate) fn copy_the_lines(&mut self, up: bool) {
        let tab = front_tab(&self.groups);
        let editor = &mut self.panes[tab].editor;
        let result = if up {
            editor.copy_lines_up()
        } else {
            editor.copy_lines_down()
        };
        if let Err(error) = result {
            self.status = Some(format!("行没有复制：{error}"));
        }
    }

    /// Joins the lines in front into one line.
    pub(crate) fn join_the_lines(&mut self) {
        let tab = front_tab(&self.groups);
        if let Err(error) = self.panes[tab].editor.join_lines() {
            self.status = Some(format!("行没有合并：{error}"));
        }
    }

    /// Sorts the lines in front.
    pub(crate) fn sort_the_lines(&mut self) {
        let tab = front_tab(&self.groups);
        if let Err(error) = self.panes[tab].editor.sort_lines() {
            self.status = Some(format!("行没有排序：{error}"));
        }
    }

    /// Deletes the lines in front.
    pub(crate) fn delete_the_lines(&mut self) {
        let tab = front_tab(&self.groups);
        if let Err(error) = self.panes[tab].editor.delete_lines() {
            self.status = Some(format!("行没有删掉：{error}"));
        }
    }

    /// Adds a caret above or below the one in front.
    pub(crate) fn add_a_cursor_vertically(&mut self, direction: isize) {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        pane.view.add_cursor_vertically(&mut pane.editor, direction);
    }

    /// Grows the selection outwards: from the word to the line, from the line
    /// to the brackets around it, and from there to the whole document.
    ///
    /// The rule is the one VS Code uses, so that the hand that learned it in
    /// another editor finds it here too.
    pub(crate) fn grow_the_selection(&mut self) {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        let buffer = pane.editor.buffer();
        let selection = pane.editor.selection().range(buffer);
        let Some(bigger) = codeweaver_editor_core::select::grow(buffer, selection) else {
            self.status = Some("选区已经是最外面的了".to_owned());
            return;
        };
        pane.editor.select_range(bigger.start, bigger.end);
    }

    /// Makes the selection smaller, to the range inside it.
    pub(crate) fn shrink_the_selection(&mut self) {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        let buffer = pane.editor.buffer();
        let selection = pane.editor.selection().range(buffer);
        let Some(smaller) = codeweaver_editor_core::select::shrink(buffer, selection) else {
            self.status = Some("选区已经是最里面的了".to_owned());
            return;
        };
        pane.editor.select_range(smaller.start, smaller.end);
    }

    /// Takes back the last change.
    ///
    /// The change may be one the person made in this document, or one that
    /// touched several files at once. The newer one is the one that goes
    /// back.
    pub(crate) fn undo_the_last_change(&mut self) -> Result<(), codeweaver_text::ApplyError> {
        if self.the_workspace_change_is_the_newest() && self.undo_the_workspace_change() {
            return Ok(());
        }
        self.panes[front_tab(&self.groups)].editor.undo()
    }

    /// Makes the last change again.
    pub(crate) fn redo_the_last_change(&mut self) -> Result<(), codeweaver_text::ApplyError> {
        if self.workspace_undo.can_redo() && self.redo_the_workspace_change() {
            return Ok(());
        }
        self.panes[front_tab(&self.groups)].editor.redo()
    }

    /// Puts the caret back where it was before the last move.
    ///
    /// The text is not touched: this is the undo of the caret alone. It is
    /// empty after the text changed, because a place in the old text is no
    /// place in the new one.
    pub(crate) fn undo_the_cursor(&mut self) {
        let editor = &mut self.panes[front_tab(&self.groups)].editor;
        if editor.cursor_undo() {
            self.status = Some("回到了上次的光标位置".to_owned());
        } else {
            self.status = Some("没有可以回去的光标位置了".to_owned());
        }
    }

    /// Puts the selection into the clipboard of the system.
    ///
    /// The clipboard of the system is the one of Windows: the text can be
    /// pasted into another program too.
    pub(crate) fn copy_the_selection(&mut self) {
        let pane = &self.panes[front_tab(&self.groups)];
        let Some(text) = pane.editor.selected_text() else {
            self.status = Some("没有选中任何内容".to_owned());
            return;
        };
        match clipboard::set_text(&text) {
            Ok(()) => self.status = Some(format!("复制了 {} 个字", text.chars().count())),
            Err(reason) => self.status = Some(format!("复制不了：{reason}")),
        }
    }

    /// Puts the selection into the clipboard and takes it out of the text.
    ///
    /// The text goes away in **one** step: one `Ctrl+Z` brings it back.
    pub(crate) fn cut_the_selection(&mut self) {
        if self.refuse_the_change_to_a_read_only_file() {
            return;
        }
        let pane = &self.panes[front_tab(&self.groups)];
        let Some(text) = pane.editor.selected_text() else {
            self.status = Some("没有选中任何内容".to_owned());
            return;
        };
        if let Err(reason) = clipboard::set_text(&text) {
            // The text stays where it is: the clipboard did not take it, so
            // taking it away would lose it.
            self.status = Some(format!("剪切不了：{reason}"));
            return;
        }
        let previous_caret = self.panes[front_tab(&self.groups)].editor.caret().0;
        let previous_version = self.panes[front_tab(&self.groups)].editor.buffer().version();
        let pane = &mut self.panes[front_tab(&self.groups)];
        if let Err(error) = pane.editor.delete_selections() {
            self.status = Some(format!("剪切不了：{error}"));
            return;
        }
        self.after_the_text_changed(previous_caret, previous_version);
        self.status = Some(format!("剪切了 {} 个字", text.chars().count()));
    }

    /// Puts the text of the clipboard of the system where the selections are.
    pub(crate) fn paste_the_clipboard(&mut self) {
        let text = match clipboard::text() {
            Ok(Some(text)) => text,
            Ok(None) => {
                self.status = Some("剪贴板里没有文字".to_owned());
                return;
            }
            Err(reason) => {
                self.status = Some(format!("读不到剪贴板：{reason}"));
                return;
            }
        };
        if self.refuse_the_change_to_a_read_only_file() {
            return;
        }
        // Windows writes the line breaks of the clipboard the way Windows
        // writes them; the text of the document uses one line break.
        let text = text.replace("\r\n", "\n");
        let previous_caret = self.panes[front_tab(&self.groups)].editor.caret().0;
        let previous_version = self.panes[front_tab(&self.groups)].editor.buffer().version();
        let pane = &mut self.panes[front_tab(&self.groups)];
        if let Err(error) = pane.editor.paste_text(&text) {
            self.status = Some(format!("粘贴不了：{error}"));
            return;
        }
        self.after_the_text_changed(previous_caret, previous_version);
        self.status = Some(format!("粘贴了 {} 个字", text.chars().count()));
    }

    /// The things that have to happen after the text of the document in front
    /// has changed.
    ///
    /// The server hears about the new text, the tab says that it has changes
    /// that are not on disk, and the caret is brought back on screen.
    pub(crate) fn after_the_text_changed(&mut self, previous_caret: usize, previous_version: u64) {
        let scale_factor = self
            .window
            .as_ref()
            .map(|window| window.scale_factor())
            .unwrap_or(1.0);
        self.rebuild_layout(scale_factor);
        self.keep_changed_editor_input_visible(scale_factor, previous_caret, previous_version);
        self.tell_server_about_the_change();
        self.sync_dirty_flags();
    }

    /// Opens the file of a place the search found, and puts the caret there.
    ///
    /// The caret is on the line that was found: the place is the point of
    /// the whole search. The root is the folder the place is in, when there is
    /// one: the path that starts at the drive of the machine says less.
    pub(crate) fn open_search_hit(&mut self, hit: &SearchHit, root: Option<&Path>) {
        if !self.open_file(&hit.path) {
            return;
        }
        let pane = &mut self.panes[front_tab(&self.groups)];
        let line = hit.line.saturating_sub(1);
        let offset = pane.editor.buffer().line_range(line).start;
        pane.editor.set_carets(&[offset]);
        // The line that was found is scrolled into the picture: a place that
        // is not on the screen is not opened.
        let scale_factor = self
            .window
            .as_ref()
            .map(|window| window.scale_factor())
            .unwrap_or(1.0);
        self.keep_caret_visible(scale_factor);
        // The place is said in words that are inside the project: the path
        // that starts at the drive of the machine says less.
        let place = match root {
            Some(root) => hit
                .path
                .strip_prefix(root)
                .unwrap_or(&hit.path)
                .display()
                .to_string(),
            None => hit.path.display().to_string(),
        };
        self.status = Some(format!("打开了 {place} 的第 {} 行", hit.line));
    }

    /// Changes the text of a file that the host of the extensions asked for.
    ///
    /// A file that is **open** is changed in the editor: the change is **one
    /// transaction** (one undo takes the whole of it back), the tab says that
    /// it has changes that are not on the disk, and the language server of
    /// **that** file hears about the new text.
    ///
    /// A file that is **not** open is changed on the disk, through the
    /// workspace: a file that somebody else changed on the disk is not
    /// overwritten. That change cannot be undone in the editor — the same
    /// trade-off the renaming of a file that is not open makes — and the
    /// status bar says so.
    pub(crate) fn edit_a_file_for_the_host(
        &mut self,
        path: &Path,
        edits: &[extension_host::TextEdit],
    ) -> Result<(), String> {
        let uri = codeweaver_lsp::protocol::file_uri(path);
        match self.pane_of_a_file(&uri) {
            Some(index) => {
                let changes = extension_host::edits_of(self.panes[index].editor.buffer(), edits)?;
                self.panes[index]
                    .editor
                    .replace_edits(changes)
                    .map_err(|error| format!("写不进去：{error}"))?;
                // The tab now says that it has changes that are not on disk,
                // and the server of **that** file has to hear about the new
                // text: its answers are about the text that is on screen.
                self.sync_dirty_flags();
                self.tell_server_about_the_change_of(index);
                self.status = Some(format!(
                    "扩展改了 {} 的 {} 处",
                    path.display(),
                    edits.len()
                ));
                Ok(())
            }
            None => {
                let mut document = self
                    .workspace
                    .open(path)
                    .map_err(|error| format!("{} 读不出来：{error}", path.display()))?;
                let mut buffer = codeweaver_text::Buffer::new(document.saved_text());
                let changes = extension_host::edits_of(&buffer, edits)?;
                let text_edits: Vec<codeweaver_text::TextEdit> = changes
                    .iter()
                    .map(|(range, text)| {
                        codeweaver_text::TextEdit::new(range.clone(), text.clone())
                    })
                    .collect();
                let transaction = codeweaver_text::Transaction::new(buffer.version(), text_edits);
                buffer
                    .apply(transaction)
                    .map_err(|error| format!("{} 改不了：{error}", path.display()))?;
                self.workspace
                    .save(&mut document, &buffer.text())
                    .map_err(|error| format!("{} 写不进去：{error}", path.display()))?;
                self.status = Some(format!(
                    "扩展改了磁盘上的 {}（{} 处，撤销不回来）",
                    path.display(),
                    edits.len()
                ));
                Ok(())
            }
        }
    }
}