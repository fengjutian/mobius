// The parts of `NativeApplication` that more than one area needs.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

/// What the editor has before the window is made.
///
/// The preparation opens the file that was asked for, reads the settings of
/// the person and starts the language server. Everything it finds is handed
/// to the rest of the startup.
struct ThePreparation {
    /// The log of this run, when the editor is in development mode.
    dev_log: Option<Arc<DevLog>>,
    /// Whether the editor is in development mode.
    dev: bool,
    /// The workspace services.
    workspace: Workspace,
    /// The root of the project, when a file was opened.
    project_root: Option<PathBuf>,
    /// The tabs that are open.
    tabs: TabBar,
    /// The pane of every tab.
    panes: Vec<EditorPane>,
    /// The language server of the open document, if there is one.
    server: Option<LspClient>,
    /// The watcher of the files that are open.
    detector: ChangeDetector,
    /// The tree of the files of the project.
    tree: Option<FileForest>,
    /// The workspace file that is to be opened.
    workspace_file_to_open: Option<PathBuf>,
    /// A non-plain-text or extension-defined file opened after startup.
    file_to_open: Option<PathBuf>,
    /// Where the size of the text is remembered.
    settings_path: Option<PathBuf>,
    /// The settings of the person.
    user_settings: UserSettings,
    /// The secrets of the person.
    secrets: secrets::SecretStore,
    /// How the editor treats the files that are too big.
    large_file_policy: large_file::LargeFilePolicy,
    /// The sentences of the interface.
    translator: i18n::Translator,
    /// The repository the open file belongs to.
    repository_root: Option<PathBuf>,
    /// The roots of the project.
    the_project: Vec<PathBuf>,
    /// Whether the file the editor started on mixes two line endings.
    ///
    /// A file that mixes them is kept as it is when it is saved, and the
    /// person is told: the lines of the file are not all the same, and that
    /// is not something to find out after saving.
    mixed_endings: bool,
}

/// What the person has said about the way the editor behaves.
///
/// The settings say how big the text is drawn, how the files are saved and
/// which keys the commands run on.
struct TheSettings {
    /// The columns of the window, and the tabs in them.
    groups: Groups,
    /// The commands of the editor.
    commands: CommandRegistry,
    /// How big the text of the document is drawn.
    zoom: Zoom,
    /// The last save or load error, shown in the status line.
    status: Option<String>,
    /// The index of the symbols of the project.
    symbol_index: Option<SymbolIndex>,
    /// The index of the meaning of the project.
    semantic_index: Option<mobius_workspace::semantic::SemanticIndex>,
    /// Whether the spaces at the end of a line are taken away.
    trim_trailing_whitespace: bool,
    /// How the files are indented.
    indent: Option<Indent>,
    /// Whether the indentation is read from the file itself.
    detect_indentation: bool,
    /// Which line ending a file is written with.
    eol: Eol,
    /// Which encoding the files are written in, when the person said so.
    encoding: Option<Encoding>,
    /// Whether a line break is put at the end of the file when it is saved.
    insert_final_newline: bool,
    /// Whether the empty lines at the end of the file are taken away when it
    /// is saved.
    trim_final_newlines: bool,
    /// Whether the file is formatted by the language server when it is saved.
    format_on_save: bool,
    /// Whether the line is formatted by the language server while it is typed.
    format_on_type: bool,
    /// When the editor saves a file by itself.
    auto_save_mode: auto_save::Mode,
    /// How long the editor waits before it saves a file by itself.
    auto_save_delay: Duration,
    /// The mode of the work that is not saved.
    hot_exit_mode: hot_exit::Mode,
    /// What the editor tells about how it is used.
    telemetry: telemetry::Telemetry,
    /// The keys of the person and of the project.
    changes: keybindings::Changes,
    /// What could not be read of the keys.
    keybinding_errors: Vec<String>,
    /// How many keys the files of the keys have changed.
    keybindings_changed: usize,
    /// The state of the machine.
    device_state: mobius_inference::Device,
    /// The model of the line completion.
    completion_backend: Option<Arc<dyn mobius_inference::completion::CompletionBackend>>,
    /// The settings of the person.
    user_settings: UserSettings,
    /// The secrets of the person.
    secrets: secrets::SecretStore,
    /// Where the size of the text is remembered.
    settings_path: Option<PathBuf>,
}

impl NativeApplication {
    /// Creates the application, opening `path` when one is given.
    pub fn new(path: Option<PathBuf>) -> Result<Self> {
        Self::build(path, None, None)
    }

    /// Creates the application in development mode.
    ///
    /// In development mode the editor writes what it says about itself into
    /// a file, and the developer panel shows that file, the commands of the
    /// editor and the state of the language server.
    ///
    /// The log belongs to this run: it is emptied when the editor starts.
    pub fn in_development_mode(path: Option<PathBuf>, log: PathBuf) -> Result<Self> {
        Self::build(path, None, Some(log))
    }

    /// Creates the application, with the language server to use when it is
    /// given.
    pub(crate) fn build(
        path: Option<PathBuf>,
        server_config: Option<ServerConfig>,
        dev_log: Option<PathBuf>,
    ) -> Result<Self> {
        let preparation = Self::the_preparation(path, server_config, dev_log)?;
        // The roots of the project are kept before the settings read them:
        // the backups of the work that is not saved are kept per project, and
        // the folder of the backups needs them.
        let project_roots = preparation.the_project.clone();
        let settings = Self::the_settings(
            preparation.user_settings,
            preparation.secrets,
            preparation.settings_path,
            preparation.the_project,
            preparation.project_root,
        );

        let mut application = NativeApplication {
            ui: ui_runtime::WindowUiState::default(),
            windows: Vec::new(),
            tabs_state: NativeApplication::the_tabs_state(preparation.tabs),

            dev_state: NativeApplication::the_dev_state(preparation.dev, preparation.dev_log),

            panels_state: NativeApplication::the_panels_state(),

            layout_state: NativeApplication::the_layout_state(),

            session_state: NativeApplication::the_session_state(project_roots),

            settings_state: NativeApplication::the_settings_state(
                settings.user_settings,
                settings.changes,
                settings.secrets,
                settings.trim_trailing_whitespace,
                settings.indent,
                settings.detect_indentation,
                settings.eol,
                settings.encoding,
                settings.insert_final_newline,
                settings.trim_final_newlines,
                settings.format_on_save,
                settings.format_on_type,
                settings.auto_save_mode,
                settings.auto_save_delay,
                settings.hot_exit_mode,
                preparation.large_file_policy,
                preparation.translator,
                settings.settings_path,
                settings.zoom,
                settings.telemetry,
            ),

            extensions_state: NativeApplication::the_extensions_state(),

            tasks_state: NativeApplication::the_tasks_state(),

            language_state: NativeApplication::the_language_state(preparation.server),

            search_state: NativeApplication::the_search_state(
                settings.symbol_index,
                settings.semantic_index,
            ),

            debug_state: NativeApplication::the_debug_state(),

            git_state: NativeApplication::the_git_state(),

            explorer_state: NativeApplication::the_explorer_state(preparation.tree),

            agent_state: NativeApplication::the_agent_state(settings.device_state),

            front_window: None,
            last_saved_session: None,
            last_saved_workbench_layout: None,
            last_saved_recent: None,
            explorer_loader: None,
            explorer_open: None,
            event_proxy: None,
            new_window_is_wanted: false,
            window: None,
            renderer: None,
            fault: fault::DeviceLoss::from_env(),
            input: TextInputState::default(),
            modifiers: ModifiersState::default(),
            workspace: preparation.workspace,
            status: settings.status,
            toasts: toast::Toasts::default(),
            cursor: None,
            clicks: Clicks::default(),
            window_focused: true,
            last_gpu_poll: None,
            caret_blink_epoch: std::time::Instant::now(),
            editor_carets_hidden: false,
            pinned_paths: Default::default(),
            find: None,
            panes: preparation.panes,
            groups: settings.groups,
            detector: preparation.detector,
            workspace_undo: workspace_undo::WorkspaceUndo::new(),
            commands: settings.commands,
            theme: theme::builtin::registry().default_theme().clone(),
            inline: inline::Inline::with_backend(settings.completion_backend),
            gpu_gate: gpu_gate::GpuGate::open(),
            gpu: None,
        };

        if preparation.mixed_endings {
            application.say_the_file_mixes_its_endings();
        }
        // The file the editor was started with is a file that was used: the
        // list of the files that were used begins with it. The panes were
        // made before the window existed, so nobody has told the list about
        // it yet.
        application.remember_the_tab_that_was_used(front_tab(&application.groups));
        Self::the_finishing(
            &mut application,
            preparation.repository_root,
            preparation.workspace_file_to_open,
            preparation.file_to_open,
            settings.keybindings_changed,
            settings.keybinding_errors,
        );
        Ok(application)
    }

    /// Prepares the editor: the file that was asked for is opened, the
    /// settings of the person are read and the language server is started.
    fn the_preparation(
        path: Option<PathBuf>,
        server_config: Option<ServerConfig>,
        dev_log: Option<PathBuf>,
    ) -> Result<ThePreparation> {
        // The log is opened before anything else happens, so that what
        // happens while the editor starts is in it too. It is also what the
        // `tracing` subscriber of this run writes its lines into.
        let dev_log = dev_log.map(|path| Arc::new(DevLog::open(path)));
        logging::install(dev_log.clone());
        let dev = dev_log.is_some();
        let mut workspace = Workspace::detached();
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
        let mut file_to_open = None;

        // The size of the text the person chose is remembered in a file of the
        // user, next to the file of the keys.
        //
        // The settings are read **before** the file is opened: how big a file
        // may be is one of them, and a file that is too big is opened
        // differently from the others.
        let settings_path = zoom::user_path();
        let user_settings = UserSettings::read(settings_path.clone());
        // Which encoding the files are written in. The setting of the person
        // is read **before** the file is opened, because a file that is read
        // with the wrong encoding is a file that cannot be read — and the
        // file that is opened at startup is the one that matters most.
        let encoding = app_settings::the_encoding_that_is_named(&user_settings);
        workspace.set_the_encoding(encoding);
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
        let repository_root = path.as_ref().and_then(|path| git::repository_root(path));
        // The project the file belongs to: the cache of that project is read
        // back before the window is there.
        let the_project = the_roots_of_the_project(path.as_deref());
        let mut mixed_endings = false;
        match path {
            Some(path) if workspace_file::is_workspace_file(&path) => {
                let tab = tabs.open_scratch("untitled");
                panes.push(EditorPane::scratch(tab, None));
                workspace_file_to_open = Some(path);
            }
            Some(path)
                if crate::app_session::is_supported_image(&path)
                    || crate::app_session::is_office_document(&path)
                    || crate::app_session::is_zip_archive(&path)
                    || (mobius_syntax::language_of_path(&path).is_none()
                        && !crate::app_session::is_common_text_file(&path)) =>
            {
                // Extensions are loaded only after the window exists. Defer
                // unknown names so an extension still gets a chance to claim
                // them; images and Word documents also need their own loader.
                let tab = tabs.open_scratch("untitled");
                panes.push(EditorPane::scratch(tab, None));
                file_to_open = Some(path);
            }
            Some(path) => {
                let opened = workspace.open(&path).map_err(|error| {
                    anyhow::anyhow!("could not open {}: {error}", path.display())
                })?;
                // The language of the file decides how the text is highlighted.
                let language = mobius_syntax::language_of_path(opened.path());
                mixed_endings = opened.mixed_endings();
                let tab = tabs.open(path.clone(), shell::title_of(&path));
                let mut pane = EditorPane::opened(tab, opened, language.clone());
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
                } else if let Some(language) = language.as_ref()
                    && let Some(config) = server_config
                        .clone()
                        .or_else(|| lsp::built_in_server_for(language))
                {
                    let root = lsp::workspace_root(&path);
                    match LspClient::start(&config, &root) {
                        Ok(client) => {
                            let uri = mobius_lsp::protocol::file_uri(&path);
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
                tree = path
                    .parent()
                    .map(|root| FileForest::single(root.to_path_buf()));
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

        Ok(ThePreparation {
            dev_log,
            dev,
            workspace,
            project_root,
            tabs,
            panes,
            server,
            detector,
            tree,
            workspace_file_to_open,
            file_to_open,
            settings_path,
            user_settings,
            secrets,
            large_file_policy,
            translator,
            repository_root,
            the_project,
            mixed_endings,
        })
    }

    /// Reads what the person has said: how big the text is drawn, how the
    /// files are saved, which keys the commands run on and what the machine
    /// can do.
    fn the_settings(
        user_settings: UserSettings,
        secrets: secrets::SecretStore,
        settings_path: Option<PathBuf>,
        the_project: Vec<PathBuf>,
        project_root: Option<PathBuf>,
    ) -> TheSettings {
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
        // Which line ending the files are written with, and what is done to
        // the end of the file when it is saved. A value that is not one of
        // the endings the editor has is said out loud, and the file keeps its
        // own ending: a setting that is written wrong must not silently
        // rewrite every file of the project.
        let eol = match user_settings.text(workspace_settings::EOL) {
            Some(text) => match Eol::parse(text) {
                Some(eol) => eol,
                None => {
                    settings_errors.push(format!(
                        "{}（{text}）不是 auto、\\n 或 \\r\\n，没有用上",
                        workspace_settings::EOL
                    ));
                    Eol::Auto
                }
            },
            None => Eol::Auto,
        };
        // Which encoding the files are written in. A name the editor does not
        // know is said out loud, and the files keep the encoding they say
        // themselves: a setting that is written wrong must not silently
        // rewrite every file of the project.
        let encoding = match user_settings.text(workspace_settings::ENCODING) {
            Some(text) if text.trim().eq_ignore_ascii_case("auto") => None,
            Some(text) => match Encoding::of_label(text) {
                Some(encoding) => Some(encoding),
                None => {
                    settings_errors.push(format!(
                        "{}（{text}）不是这个编辑器认识的编码，没有用上",
                        workspace_settings::ENCODING
                    ));
                    None
                }
            },
            None => None,
        };
        let insert_final_newline = user_settings
            .flag(workspace_settings::INSERT_FINAL_NEWLINE)
            .unwrap_or(false);
        let trim_final_newlines = user_settings
            .flag(workspace_settings::TRIM_FINAL_NEWLINES)
            .unwrap_or(false);
        // Whether the file is formatted by the server when it is saved.
        let format_on_save = user_settings
            .flag(settings::FORMAT_ON_SAVE)
            .unwrap_or(false); // Whether the line is formatted by the server while it is typed. It
        // is on unless the person says otherwise.
        let format_on_type = user_settings.flag(settings::FORMAT_ON_TYPE).unwrap_or(true);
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
        let conflict = commands.conflicts().first().map(|conflict| {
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

        TheSettings {
            groups,
            commands,
            zoom,
            status,
            symbol_index,
            semantic_index,
            trim_trailing_whitespace,
            indent,
            detect_indentation,
            eol,
            encoding,
            insert_final_newline,
            trim_final_newlines,
            format_on_save,
            format_on_type,
            auto_save_mode,
            auto_save_delay,
            hot_exit_mode,
            telemetry,
            changes,
            keybinding_errors,
            keybindings_changed,
            device_state,
            completion_backend,
            user_settings,
            secrets,
            settings_path,
        }
    }

    /// Finishes the startup: the crumbs, the branch, the theme, the
    /// workspace and the extensions are put in place.
    fn the_finishing(
        application: &mut NativeApplication,
        repository_root: Option<PathBuf>,
        workspace_file_to_open: Option<PathBuf>,
        file_to_open: Option<PathBuf>,
        keybindings_changed: usize,
        keybinding_errors: Vec<String>,
    ) {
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
        if let Some(id) = application
            .settings_state
            .user_settings
            .text(settings::COLOR_THEME)
            && !id.is_empty()
        {
            application.theme = application
                .extensions_state
                .theme_registry
                .by_id_or_first(id)
                .clone();
        }
        // A workspace that was named on the command line is opened now: the
        // window is there, so what went wrong can be said out loud.
        if let Some(path) = workspace_file_to_open {
            application.open_the_workspace(&path);
        }
        // The extensions are read once the project is known: the folder of the
        // project is one of the places they are looked for.
        application.load_extensions();
        if let Some(path) = file_to_open
            && application.open_file(&path)
        {
            // The scratch pane existed only so startup always had a valid
            // front pane while the special file waited for its loader.
            application.close_tab(0);
        }
        // A file of a language that an extension brought may have a language
        // server of its own. The extensions were not known when the file was
        // opened, so that server is started now.
        application.start_the_server_of_an_extension();

        // What happened while the editor started is in the log too: a run
        // that failed to start is the run one wants to read about most.
        if application.dev_state.dev_log.is_some() {
            let opened = match application.panes[front_tab(&application.groups)]
                .document
                .as_ref()
            {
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
                application.note(&format!("键位文件：{keybindings_changed} 条改动已生效"));
            }
            for error in &keybinding_errors {
                application.note(error);
            }
        }
    }

    pub fn run(mut self) -> Result<()> {
        // The host is started here: the extensions are known by now, and the
        // host has to be told which ones are on.
        self.start_extension_host();
        let event_loop = EventLoop::<AppEvent>::with_user_event()
            .build()
            .context("failed to create the native event loop")?;
        let event_proxy = event_loop.create_proxy();
        self.event_proxy = Some(event_proxy.clone());
        let syntax_event_proxy = event_proxy.clone();
        let syntax_wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = syntax_event_proxy.send_event(AppEvent::BackgroundReady);
        });
        for pane in &mut self.panes {
            pane.syntax.set_wake(syntax_wake.clone());
        }
        for entry in &mut self.windows {
            for pane in &mut entry.state.panes {
                pane.syntax.set_wake(syntax_wake.clone());
            }
        }
        let inline_event_proxy = event_proxy.clone();
        self.inline.set_wake(Arc::new(move || {
            let _ = inline_event_proxy.send_event(AppEvent::BackgroundReady);
        }));
        if let Some(server) = self.language_state.server.as_ref() {
            server.set_wake(Arc::new(move || {
                let _ = event_proxy.send_event(AppEvent::BackgroundReady);
            }));
        }
        event_loop
            .run_app(&mut self)
            .context("native event loop failed")
    }

    /// The editor's buffer.
    pub fn editor(&self) -> &Editor {
        &self.panes[front_tab(&self.groups)].editor
    }

    /// The editor's buffer, for the callers that edit it.
    pub fn editor_mut(&mut self) -> &mut Editor {
        &mut self.panes[front_tab(&self.groups)].editor
    }

    /// Tells the person that the editor fell over the last time it ran.
    ///
    /// The report of the fall is on the machine; the person is told where it
    /// is, because a report nobody knows about is a report that is never
    /// read.
    pub fn tell_about_the_last_crash(&mut self) {
        let Some(path) = crash_report::newest() else {
            return;
        };
        self.status = Some(format!("上一次编辑器崩了，报告在 {}", path.display()));
        self.note(&format!("上一次崩溃的报告：{}", path.display()));
    }

    /// Puts the work that was not saved back into the editor.
    ///
    /// This is what the entry point calls when the editor starts: the
    /// backups of the last run are read, and the text of the files that were
    /// being worked on is put back into the editor. The file on the disk is
    /// not touched — the person decides what to do with the text that came
    /// back, and saving it goes through the same road as every other save.
    ///
    /// Returns how many files were put back.
    pub fn restore_the_hot_exit(&mut self) -> usize {
        if self.settings_state.hot_exit_mode == hot_exit::Mode::Off {
            return 0;
        }
        // The backups are kept per project, in a folder of their own: the
        // work of the projects that were open in other windows stays there.
        if self.settings_state.hot_exit_folder.is_none() {
            self.settings_state.hot_exit_folder = hot_exit::folder();
        }
        let Some(folder) = self.the_folder_of_the_backups() else {
            return 0;
        };
        let mut restored = 0;
        let mut changed = 0;
        for backup in hot_exit::read_all(&folder) {
            // A file that is not on the disk any more is not put back: the
            // work was about a file that is gone.
            if !backup.path.is_file() {
                continue;
            }
            // A file that was changed behind the editor's back while the
            // work was in the backup is put back all the same, but the
            // person is told: what comes back is the text of that moment,
            // not the text that is on the disk now.
            if backup.mtime != 0 && hot_exit::mtime_of(&backup.path) != backup.mtime {
                changed += 1;
            }
            if self.index_of_the_file(&backup.path).is_none() && !self.open_file(&backup.path) {
                continue;
            }
            let Some(index) = self.index_of_the_file(&backup.path) else {
                continue;
            };
            let length = self.panes[index].editor.buffer().len();
            if self.panes[index]
                .editor
                .replace_ranges(vec![TextOffset(0)..length], &backup.text)
                .is_err()
            {
                continue;
            }
            restored += 1;
        }
        if restored > 0 {
            self.sync_dirty_flags();
            self.tell_server_about_the_change();
            self.status = Some(if changed > 0 {
                format!("从上次退出恢复了 {restored} 个文件（{changed} 个在磁盘上被改过）")
            } else {
                format!("从上次退出恢复了 {restored} 个文件")
            });
        }
        restored
    }

    /// Asks the language server what could come next at the caret.
    ///
    /// This is what the editor does when it is started with `--complete`, so
    /// that the list of completions can be looked at without a keyboard.
    pub fn open_completion(&mut self) {
        self.request_completion(lsp::CompletionTrigger::Invoked);
    }
}

/// The states of the parts of the editor.
///
/// Every state is made by a function of its own: the literal of the
/// application says what belongs to the state, and nothing else.
mod states {
    use super::*;

    impl NativeApplication {
        /// The tabs state of the editor.
        pub(super) fn the_tabs_state(tabs: TabBar) -> TabsState {
            let mut tab_state =
                mobius_ui::tab_state::TabState::new(tabs.tabs().iter().map(|tab| {
                    let mut state = mobius_ui::tab_state::Tab::new(tab.id);
                    state.dirty = tab.dirty;
                    state
                }));
            if let Some(active) = tabs.active().map(|tab| tab.id) {
                tab_state.activate(&active);
            }
            TabsState {
                tabs,
                tab_state,
                closed_tabs: Vec::new(),
                images: Default::default(),
                videos: Default::default(),
                tab_menu: None,
                app_menu: None,
                tab_drag: None,
                closing_all_tabs: false,
                closing_the_window: false,
                close_the_window_is_wanted: false,
            }
        }

        /// The dev state of the editor.
        pub(super) fn the_dev_state(dev: bool, dev_log: Option<Arc<DevLog>>) -> DevState {
            DevState {
                dev,
                dev_log,
                developer: None,
                logged_status: None,
                export_picture: None,
            }
        }

        /// The panels state of the editor.
        pub(super) fn the_panels_state() -> PanelsState {
            PanelsState {
                prompt: None,
                editor_menu: None,
                list_box: None,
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
            }
        }

        /// The layout state of the editor.
        pub(super) fn the_layout_state() -> LayoutState {
            LayoutState {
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
            }
        }

        /// The session state of the editor.
        pub(super) fn the_session_state(project_roots: Vec<PathBuf>) -> SessionState {
            SessionState {
                recent_projects: Vec::new(),
                recent: recent::Recent::default(),
                commit_messages: commit_messages::CommitMessages::default(),
                project_roots,
                restoring_window: false,
                last_remembered_state: String::new(),
                open_workspace: None,
                last_title: None,
                session_path: None,
                session_saving_failed: false,
                layout_written: std::cell::RefCell::new(None),
                window_made_at: None,
            }
        }

        /// The settings state of the editor.
        #[allow(clippy::too_many_arguments)]
        pub(super) fn the_settings_state(
            user_settings: UserSettings,
            changes: keybindings::Changes,
            secrets: secrets::SecretStore,
            trim_trailing_whitespace: bool,
            indent: Option<Indent>,
            detect_indentation: bool,
            eol: Eol,
            encoding: Option<Encoding>,
            insert_final_newline: bool,
            trim_final_newlines: bool,
            format_on_save: bool,
            format_on_type: bool,
            auto_save_mode: auto_save::Mode,
            auto_save_delay: Duration,
            hot_exit_mode: hot_exit::Mode,
            large_file_policy: large_file::LargeFilePolicy,
            translator: i18n::Translator,
            settings_path: Option<PathBuf>,
            zoom: Zoom,
            telemetry: telemetry::Telemetry,
        ) -> SettingsState {
            let font_family = user_settings
                .text(settings::FONT_FAMILY)
                .filter(|family| {
                    mobius_render::EDITOR_FONT_FAMILIES
                        .iter()
                        .any(|(value, _)| value == family)
                })
                .unwrap_or_default()
                .to_owned();
            SettingsState {
                settings_page: None,
                shortcuts_page: None,
                user_settings,
                user_keybindings: changes.bindings.clone(),
                secrets,
                policy: HighlightPolicy::default(),
                trim_trailing_whitespace,
                indent,
                detect_indentation,
                eol,
                encoding,
                insert_final_newline,
                trim_final_newlines,
                format_on_save,
                format_on_type,
                formatted_at: None,
                save_after_format: None,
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
                font_family,
                telemetry,
                telemetry_written_at: None,
            }
        }

        /// The extensions state of the editor.
        pub(super) fn the_extensions_state() -> ExtensionsState {
            ExtensionsState {
                extensions: Vec::new(),
                extension_folder: None,
                extension_store: extensions::Store::default(),
                extension_store_path: None,
                extension_errors: Vec::new(),
                extension_hosts: std::collections::BTreeMap::new(),
                extension_contrib: extension_contrib::Contributions::default(),
                registered_languages: Vec::new(),
                grammar_loader: app_extension_languages::GrammarLoader::new(),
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
            }
        }

        /// The tasks state of the editor.
        pub(super) fn the_tasks_state() -> TasksState {
            TasksState {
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
            }
        }

        /// The language state of the editor.
        pub(super) fn the_language_state(server: Option<LspClient>) -> LanguageState {
            LanguageState {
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
                hover_resting_at: None,
                hover_asked_at: None,
                hover_point: None,
                highlight_request: None,
                highlight_asked: None,
                outline_request: None,
                features_request: Vec::new(),
                features_asked_at: None,
                selection_request: None,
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
                cached_document_preview: None,
            }
        }

        /// The search state of the editor.
        pub(super) fn the_search_state(
            symbol_index: Option<SymbolIndex>,
            semantic_index: Option<mobius_workspace::semantic::SemanticIndex>,
        ) -> SearchState {
            SearchState {
                search: None,
                search_caret_drawn: false,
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
            }
        }

        /// The debug state of the editor.
        pub(super) fn the_debug_state() -> DebugSessionState {
            DebugSessionState {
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
            }
        }

        /// The git state of the editor.
        pub(super) fn the_git_state() -> GitState {
            GitState {
                git: None,
                git_box: None,
                git_clone_result: None,
                remote: Default::default(),
                panel_load: None,
                current_branch: None,
                source_control: None,
                commit_box: None,
                commit_box_is_an_amend: false,
                commit_box_history: None,
                commit_box_saved: None,
                waiting_for_the_message: false,
            }
        }

        /// The explorer state of the editor.
        pub(super) fn the_explorer_state(tree: Option<FileForest>) -> ExplorerState {
            ExplorerState {
                tree,
                folder_opened_explicitly: false,
                folder_picker: None,
                explorer_focus: false,
                explorer_deleted: Vec::new(),
                explorer_clipboard: None,
                explorer_drag: None,
                explorer_drag_state: Default::default(),
                explorer_drop_target: None,
                explorer_tree_state: mobius_ui::tree_state::TreeState::new([]),
                last_explorer_directory_click: None,
                explorer_refresh_at: None,
                directory_watch: mobius_workspace::dirwatch::DirectoryWatcher::new(),
                directory_watch_at: None,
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
            }
        }

        /// The agent state of the editor.
        pub(super) fn the_agent_state(device_state: mobius_inference::Device) -> AgentState {
            AgentState {
                agent: None,
                starting_agent: None,
                agent_error: None,
                agent_input: RenameBox::message("询问 AI"),
                agent_input_focused: false,
                agent_caret_drawn: false,
                agent_scroll: std::cell::Cell::new(None),
                agent_scroll_limit: std::cell::Cell::new(0.0),
                agent_history: None,
                agent_history_path: None,
                conversations: ConversationStore::default(),
                conversation_path: None,
                prompt_history: Vec::new(),
                prompt_history_cursor: None,
                pending_attachments: Vec::new(),
                agent_links: std::cell::RefCell::new(Vec::new()),
                agent_history_text: None,
                agent_panel_open: false,
                agent_turn: None,
                pending_material: Vec::new(),
                context_is_local_only: false,
                context_cache: context::Cache::new(),
                device_state,
                device_state_asked_at: None,
                endpoint: None,
            }
        }
    }
}
