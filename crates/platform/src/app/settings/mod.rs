// The settings behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

/// The encoding that the settings of the person name, when they name one.
///
/// `auto`, and nothing at all, mean the same thing: the editor looks at the
/// file and works out what it is written in. A name that is not one the
/// editor knows is left alone — a file that is read with the wrong encoding
/// is a file that cannot be read, and a misspelled setting must not do that
/// quietly. The caller is the one that says the name out loud.
pub(crate) fn the_encoding_that_is_named(settings: &UserSettings) -> Option<Encoding> {
    let text = settings.text(workspace_settings::ENCODING)?;
    if text.trim().eq_ignore_ascii_case("auto") {
        return None;
    }
    Encoding::of_label(text)
}

impl NativeApplication {
    /// Sets the sizes at which the highlighter gives up.
    ///
    /// A file that is over the limit is not parsed and not coloured, but it
    /// is still edited, saved and searched. The policy applies to every file
    /// that is open, and to the files that are opened later.
    pub fn set_highlight_policy(&mut self, policy: HighlightPolicy) {
        self.settings_state.policy = policy;
        for pane in &mut self.panes {
            pane.set_policy(policy);
        }
    }

    /// Says where the keys of the person are remembered.
    ///
    /// A key that is changed in the editor is written into that file, so
    /// that the change is still there the next time the editor starts. It is
    /// the file of the user, next to the file of the settings.
    ///
    /// The entry point calls this: a test that changes a key says where the
    /// key is to be written, so that the keys of the person who runs the
    /// tests are left alone.
    pub fn set_keybindings_path(&mut self, path: Option<PathBuf>) {
        self.settings_state.keybindings_path = path;
    }

    /// Writes the buffer of a tab back to its file.
    pub(crate) fn save_tab(&mut self, tab: TabId) {
        let Some(index) = self.tabs_state.tabs.index_of(tab) else {
            return;
        };
        if self.panes[index].read_only {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("tabs.read_only")
                    .to_owned(),
            );
            return;
        }
        if self.panes[index].document.is_none() {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("status.dirty_tab")
                    .to_owned(),
            );
            return;
        }
        // The spaces at the end of the lines are taken away before the file is
        // written, and the buffer is changed as well: the screen says what
        // the file says, and one Ctrl+Z takes the change back.
        if self.settings_state.trim_trailing_whitespace
            && let Err(error) = self.panes[index].editor.trim_trailing_whitespace()
        {
            self.status = Some(
                self.settings_state
                    .translator
                    .t_with("status.save_failed", &[("error", &error.to_string())]),
            );
            return;
        }
        // The end of the file is put in the shape the person asked for, the
        // same way: the empty lines go first, and the one line break comes
        // after them, so that a file that ends with three empty lines ends
        // with one line break and not with two.
        if self.settings_state.trim_final_newlines
            && let Err(error) = self.panes[index].editor.trim_final_newlines()
        {
            self.status = Some(
                self.settings_state
                    .translator
                    .t_with("status.save_failed", &[("error", &error.to_string())]),
            );
            return;
        }
        if self.settings_state.insert_final_newline
            && let Err(error) = self.panes[index].editor.insert_final_newline()
        {
            self.status = Some(
                self.settings_state
                    .translator
                    .t_with("status.save_failed", &[("error", &error.to_string())]),
            );
            return;
        }
        // The formatting comes before the write, when the server will say how
        // the file is formatted: the file is written once, and what is written
        // is what the server said. A server that does not answer in time is
        // waited for only a moment: the file is saved as it is, and the
        // formatted text is written when the answer arrives.
        let mut not_formatted_because = None;
        if self.settings_state.format_on_save {
            if index == front_tab(&self.groups) {
                self.format_the_file_before_saving(index);
            } else {
                // The server follows the document that is in front and not
                // this one: the file is saved unformatted, and the person is
                // told why rather than left to wonder.
                not_formatted_because = Some("status.format_inactive_tab");
            }
        }
        let Some(mut document) = self.panes[index].document.take() else {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("status.dirty_tab")
                    .to_owned(),
            );
            return;
        };
        // Which ending the file is written with. A file that mixes two
        // endings is left as it is: rewriting it would change lines nobody
        // touched, and there is no honest way to say which of the two the
        // mixed lines belong to.
        let mut mixed = false;
        if document.mixed_endings() {
            mixed = true;
        } else {
            document.set_line_ending(self.settings_state.eol.line_ending(document.line_ending()));
        }
        let text = self.panes[index].editor.text();
        // The extensions that hear about saves are told before the file is
        // written: the text they are told about is the text that is written.
        let saving_path = document.path().to_path_buf();
        self.tell_the_extensions_about_the_save(true, &saving_path, Some(&text));
        match self.workspace.save(&mut document, &text) {
            Ok(()) => {
                self.tell_the_extensions_about_the_save(false, &saving_path, None);
                let translator = &self.settings_state.translator;
                let path = document.display_path();
                self.status = Some(match not_formatted_because {
                    Some(reason) => translator.t_with(
                        "status.saved_with_reason",
                        &[("path", &path), ("reason", translator.t(reason))],
                    ),
                    None => translator.t_with("status.saved", &[("path", &path)]),
                });
                if mixed && self.settings_state.eol != Eol::Auto {
                    let message = self
                        .settings_state
                        .translator
                        .t("status.mixed_eol")
                        .to_owned();
                    self.note(&message);
                }
                // The file is watched from its new state.
                self.detector.watch(document.path(), document.fingerprint());
                // The links and colours of the file may have changed with it:
                // they are asked about again for the file that is in front.
                if index == front_tab(&self.groups) {
                    self.request_the_features_of_the_document();
                }
                // The work is on the disk now: the backup of it is only in
                // the way.
                if let Some(folder) = self.the_folder_of_the_backups() {
                    let _ = hot_exit::remove(&folder, document.path());
                }
            }
            Err(error) => {
                // A file that cannot hold the text is not written, and the
                // person is told what to do about it: the encoding is a
                // setting, and the setting can be changed.
                self.status = Some(match &error {
                    mobius_workspace::WorkspaceError::CannotBeWritten { encoding, .. } => {
                        self.settings_state.translator.t_with(
                            "status.save_encoding_failed",
                            &[("encoding", encoding.name())],
                        )
                    }
                    _ => self
                        .settings_state
                        .translator
                        .t_with("status.save_failed", &[("error", &error.to_string())]),
                });
                tracing::error!("could not save the document: {error}");
                // The mistake is written down when the person allows it. The
                // name of the file is not: what went wrong is enough.
                self.settings_state
                    .telemetry
                    .record_error("file.save_failed");
                // The file changed behind the editor's back: the user is
                // asked what to do with it.
                if let mobius_workspace::WorkspaceError::ChangedOnDisk { path } = &error {
                    self.panels_state.prompt = Some(Prompt::ChangedOnDisk {
                        tab,
                        removed: false,
                    });
                    let _ = path;
                }
            }
        }
        self.panes[index].document = Some(document);
    }

    /// Saves the files that have to be saved, if it is time to save them.
    ///
    /// It is asked once a frame: the editor waits a while before it saves a
    /// file that was changed, and the wait is counted here.
    pub(crate) fn pump_auto_save(&mut self) -> bool {
        let now = Instant::now();
        // The moment the keyboard leaves the editor is the moment the file
        // is written, when that is how the person asked for it.
        let editor_has_the_keyboard = self.the_editor_has_the_keyboard();
        if editor_has_the_keyboard != self.settings_state.auto_save_editor_focused {
            self.settings_state.auto_save_editor_focused = editor_has_the_keyboard;
            if !editor_has_the_keyboard
                && self.settings_state.auto_save_mode == auto_save::Mode::OnFocusChange
            {
                return self.save_the_dirty_ones("status.editor_focus_lost");
            }
        }
        if self.settings_state.auto_save_mode != auto_save::Mode::AfterDelay {
            return false;
        }
        // The tabs that say they have changes are the candidates. The text
        // of a file is not compared with the disk ten times a second: a
        // hundred megabyte document is compared when it changes, not when
        // nothing happens.
        let dirty: Vec<TabId> = self
            .tabs_state
            .tabs
            .tabs()
            .iter()
            .filter(|tab| tab.dirty)
            .map(|tab| tab.id)
            .collect();
        let mut saved = false;
        for id in dirty {
            let Some(index) = self.tabs_state.tabs.index_of(id) else {
                continue;
            };
            // A tab that has no file behind it has nothing to be written
            // to: it waits for the person to say where it goes.
            if self.panes[index].document.is_none() {
                continue;
            }
            let version = self.panes[index].editor.version();
            self.settings_state.auto_save_timer.note(id, version, now);
            if !self.settings_state.auto_save_timer.quiet_for(
                id,
                version,
                now,
                self.settings_state.auto_save_delay,
            ) {
                continue;
            }
            // The clock starts again: a file that could not be written is
            // not written again and again, it is tried once per delay.
            self.settings_state
                .auto_save_timer
                .restart(id, version, now);
            self.save_tab(id);
            saved = true;
        }
        if saved {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("status.autosave_idle")
                    .to_owned(),
            );
        }
        saved
    }

    /// Where the work that is not saved is kept.
    ///
    /// The entry point sets this, and a test sets it to a folder of its own:
    /// a test that wrote to the folder of the person would leave its work
    /// behind in it.
    pub fn set_hot_exit_folder(&mut self, folder: PathBuf) {
        self.settings_state.hot_exit_folder = Some(folder);
    }

    /// The folder the backups of this window's project live in.
    ///
    /// The backups are kept per project: a window that opens one project does
    /// not put back the work of another. A window without a project keeps its
    /// work in the folder of the windows without a project.
    pub fn the_folder_of_the_backups(&self) -> Option<PathBuf> {
        let base = self
            .settings_state
            .hot_exit_folder
            .clone()
            .or_else(hot_exit::folder)?;
        Some(hot_exit::folder_for(
            &base,
            &self.session_state.project_roots,
        ))
    }

    /// Writes the work that is not saved into the folder of the backups.
    ///
    /// It is done every few seconds, and only when there is something to
    /// write: a file that is saved is not in the backups.
    pub(crate) fn pump_hot_exit(&mut self) -> bool {
        if self.settings_state.hot_exit_mode == hot_exit::Mode::Off {
            return false;
        }
        let Some(folder) = self.the_folder_of_the_backups() else {
            return false;
        };
        let now = Instant::now();
        if self
            .settings_state
            .hot_exit_written_at
            .is_some_and(|at| now.duration_since(at) < Duration::from_secs(5))
        {
            return false;
        }
        self.settings_state.hot_exit_written_at = Some(now);
        let mut written = false;
        for index in 0..self.panes.len() {
            let Some(document) = self.panes[index].document.as_ref() else {
                continue;
            };
            if !self.panes[index].is_dirty() {
                continue;
            }
            // A file that is too big is not backed up: writing it again
            // every few seconds is a cost nobody asked for.
            if document
                .path()
                .metadata()
                .map(|data| data.len())
                .unwrap_or(0)
                > hot_exit::MAX_BYTES
            {
                continue;
            }
            let path = document.path().to_path_buf();
            let text = self.panes[index].editor.text();
            match hot_exit::write(&folder, &path, &text, hot_exit::now()) {
                Ok(()) => written = true,
                Err(error) => self.note(&format!("备份写不进去：{error}")),
            }
        }
        written
    }

    /// Opens a workspace file.
    ///
    /// The file names the folders of the project, and the tree of files
    /// becomes the tree of those folders. What went wrong is said out loud: a
    /// workspace that cannot be read is not a project that silently has no
    /// files in it.
    pub(crate) fn open_the_workspace(&mut self, path: &Path) -> bool {
        match workspace_file::Workspace::open(path) {
            Ok(workspace) => {
                let roots = workspace
                    .roots
                    .iter()
                    .map(|root| (root.name.clone(), root.path.clone()))
                    .collect();
                self.explorer_state.tree = Some(FileForest::many(roots));
                self.open_the_folders_that_were_open();
                let missing: Vec<String> = workspace
                    .missing()
                    .iter()
                    .map(|root| root.name.clone())
                    .collect();
                let name = workspace.name.clone();
                let count = workspace.roots.len();
                self.session_state.open_workspace = Some(workspace);
                // The project the window is working on is the folders of the
                // workspace: the backups of the work that is not saved are
                // kept per project.
                self.session_state.project_roots = self
                    .session_state
                    .open_workspace
                    .as_ref()
                    .map(|workspace| {
                        workspace
                            .roots
                            .iter()
                            .map(|root| root.path.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                self.remember_current_project_roots();
                // The settings of the workspace are in force from now on: the
                // size of the text may be the size of the workspace.
                self.apply_the_settings_of_the_workspace();
                let mut said = format!("工作区 {name} 打开了 {count} 个文件夹");
                if !missing.is_empty() {
                    said.push_str(&format!("，其中的 {} 不在了", missing.join("、")));
                }
                if self.settings_state.settings_in_force.source != workspace_settings::Source::User
                {
                    said.push_str(&format!(
                        "，字号 {}（{}定的）",
                        self.settings_state.zoom.label(),
                        self.settings_state.settings_in_force.source.title()
                    ));
                }
                let fixed: Vec<&str> = self
                    .settings_state
                    .settings_in_force
                    .fixed_by_the_workspace
                    .iter()
                    .copied()
                    .filter(|key| *key != workspace_settings::FONT_SIZE)
                    .collect();
                if !fixed.is_empty() {
                    said.push_str(&format!("，工作区还定了 {}", fixed.join("、")));
                }
                for error in &self.settings_state.settings_in_force.errors {
                    said.push_str(&format!("，{error}"));
                }
                for key in &self.settings_state.settings_in_force.unknown {
                    said.push_str(&format!("，{key} 这个设置编辑器还不认"));
                }
                self.status = Some(said);
                self.save_session();
                true
            }
            Err(error) => {
                self.status = Some(format!("打不开工作区：{error}"));
                false
            }
        }
    }

    /// Draws the text at the size the window has.
    ///
    /// The size belongs to the window and not to a file: every file is drawn
    /// at the same size. The view of every file is told about it, so that a
    /// file that is opened later is drawn at the same size as the others.
    pub(crate) fn apply_the_zoom(&mut self) {
        let zoom = self.settings_state.zoom;
        for pane in &mut self.panes {
            pane.view.set_zoom(zoom);
        }
    }

    /// Draws the text bigger or smaller.
    ///
    /// The size is remembered in the file of the settings, so that the person
    /// does not have to make the text big again after every restart.
    ///
    /// What is changed is the size of the **user**. A workspace may have a
    /// size of its own, and then that one is in force: the size of the user is
    /// changed all the same, and what is drawn stays the size of the
    /// workspace. That is said out loud — a change that does not show up must
    /// not look like it did.
    pub(crate) fn set_zoom(&mut self, zoom: Zoom) {
        if zoom == self.settings_state.user_zoom {
            return;
        }
        self.settings_state.user_zoom = zoom;
        if let Err(error) = self.write_the_setting_of_the_user(settings::FONT_SIZE, zoom.pixels()) {
            self.status = Some(format!("字号没有记住：{error}"));
        }
        self.apply_the_settings_of_the_workspace();
    }

    /// Works out the settings that are in force and puts them in force.
    ///
    /// The settings of the workspace win over the settings of the folder, and
    /// the settings of the folder win over the settings of the user: a person
    /// who writes a setting down in a workspace file writes it down for that
    /// one project, and not for every project they open afterwards.
    pub(crate) fn apply_the_settings_of_the_workspace(&mut self) {
        let workspace = self
            .session_state
            .open_workspace
            .as_ref()
            .map(|workspace| workspace_settings::Settings::new(workspace.settings.clone()));
        // The settings of the folder are in the file of that folder, the way
        // VS Code keeps them.
        let (folder, mistakes) = match self.the_folder_of_the_settings() {
            Some(root) => workspace_settings::read_the_folder(&root),
            None => (None, Vec::new()),
        };
        let mut resolved = workspace_settings::resolve(
            self.settings_state.user_zoom,
            folder.as_ref(),
            workspace.as_ref(),
        );
        // The mistakes of the file of the folder are named as well: they are
        // the mistakes of the person too.
        resolved.errors.splice(0..0, mistakes);
        // The settings the workspace does not say are the ones of the person.
        // The workspace only has a say over the settings it says something
        // about.
        let user = &self.settings_state.user_settings;
        let format_on_save = resolved
            .format_on_save
            .unwrap_or_else(|| user.flag(settings::FORMAT_ON_SAVE).unwrap_or(false));
        let format_on_type = resolved
            .format_on_type
            .unwrap_or_else(|| user.flag(settings::FORMAT_ON_TYPE).unwrap_or(true));
        let trim_trailing_whitespace = resolved.trim_trailing_whitespace.unwrap_or_else(|| {
            user.flag(settings::TRIM_TRAILING_WHITESPACE)
                .unwrap_or(false)
        });
        let auto_save = resolved
            .auto_save
            .clone()
            .or_else(|| user.text(auto_save::MODE).map(str::to_owned));
        let auto_save_delay = resolved.auto_save_delay.unwrap_or_else(|| {
            user.number(auto_save::DELAY)
                .unwrap_or(auto_save::DEFAULT_DELAY as f64) as u64
        });
        let color_theme = resolved
            .color_theme
            .clone()
            .or_else(|| user.text(settings::COLOR_THEME).map(str::to_owned));
        // How the files are indented. The workspace says it when it says
        // something about it, and the person says it otherwise.
        let tab_size = resolved.tab_size.map(|size| size as usize).or_else(|| {
            user.number(settings::TAB_SIZE)
                .filter(|size| *size >= 1.0)
                .map(|size| size as usize)
        });
        let insert_spaces = resolved
            .insert_spaces
            .or(user.flag(settings::INSERT_SPACES));
        let detect_indentation = resolved
            .detect_indentation
            .or(user.flag(settings::DETECT_INDENTATION))
            .unwrap_or(true);
        // Which ending the files are written with, and what is done to the
        // end of a file when it is saved. A layer that says something wrong
        // is named: the editor keeps the user's value, and says so.
        let eol = resolved
            .eol
            .or_else(|| user.text(workspace_settings::EOL).and_then(Eol::parse))
            .unwrap_or(Eol::Auto);
        // Which encoding the files are written in. The workspace says it when
        // it says something about it, and the person says it otherwise. A
        // name that is not one the editor knows is named, and the layer below
        // is asked instead: a file that is read with the wrong encoding is a
        // file that cannot be read.
        let encoding = resolved
            .encoding
            .or_else(|| the_encoding_that_is_named(user));
        let insert_final_newline = resolved
            .insert_final_newline
            .or(user.flag(workspace_settings::INSERT_FINAL_NEWLINE))
            .unwrap_or(false);
        let trim_final_newlines = resolved
            .trim_final_newlines
            .or(user.flag(workspace_settings::TRIM_FINAL_NEWLINES))
            .unwrap_or(false);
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

        self.settings_state.format_on_save = format_on_save;
        self.settings_state.format_on_type = format_on_type;
        self.settings_state.trim_trailing_whitespace = trim_trailing_whitespace;
        self.settings_state.indent = indent;
        self.settings_state.detect_indentation = detect_indentation;
        self.settings_state.eol = eol;
        self.settings_state.encoding = encoding;
        // The workspace is told what the person said about the encoding, so
        // that the files that are opened from now on are read with it.
        self.workspace.set_the_encoding(encoding);
        self.settings_state.insert_final_newline = insert_final_newline;
        self.settings_state.trim_final_newlines = trim_final_newlines;
        self.settings_state.auto_save_mode = auto_save::Mode::parse(auto_save.as_deref());
        self.settings_state.auto_save_delay = Duration::from_millis(auto_save_delay);
        if let Some(id) = color_theme {
            self.theme = self
                .extensions_state
                .theme_registry
                .by_id_or_first(&id)
                .clone();
        }
        self.settings_state.settings_in_force = resolved;
        self.settings_state.zoom = self.settings_state.settings_in_force.zoom;
        self.apply_the_zoom();
    }

    /// Says what the size of the text is, and who says it.
    ///
    /// A size that the workspace or the folder has fixed cannot be changed
    /// here, and the person has to be told that: the size they changed is not
    /// the size that is on the screen.
    pub(crate) fn say_the_size(&mut self) {
        self.status = Some(
            if self.settings_state.settings_in_force.source != workspace_settings::Source::User {
                format!(
                    "{}把字号定成 {} 了，你的 {} 这里用不上",
                    self.settings_state.settings_in_force.source.title(),
                    self.settings_state.zoom.label(),
                    self.settings_state.user_zoom.label()
                )
            } else {
                format!("字号 {}", self.settings_state.zoom.label())
            },
        );
    }

    /// Opens the page of the settings.
    ///
    /// The page is a tab of its own, the way VS Code opens its settings: the
    /// file that was open before is still open behind it, and the page is
    /// closed like any other tab.
    pub(crate) fn open_settings(&mut self) {
        self.open_the_page(TabKind::Settings, "设置");
    }

    /// Opens the file of the settings of the person, as it is written down.
    ///
    /// The page of the settings is the way a person changes a setting; this
    /// is the way a person changes the **file**, with everything in it.
    pub(crate) fn open_the_settings_json_of_the_user(&mut self) {
        let Some(path) = self.settings_state.settings_path.clone() else {
            self.status = Some("这台机器上没有地方放设置文件".to_owned());
            return;
        };
        self.open_the_json_of_the_settings(path, "用户");
    }

    /// Opens the file of the settings of the folder, as it is written down.
    pub(crate) fn open_the_settings_json_of_the_folder(&mut self) {
        let Some(root) = self.the_folder_of_the_settings() else {
            self.status = Some("没有文件夹，没有文件夹的设置文件".to_owned());
            return;
        };
        let path = workspace_settings::folder_file(&root);
        self.open_the_json_of_the_settings(path, "文件夹");
    }

    /// Opens a file of settings, and makes it when it is not there.
    ///
    /// A file that is not there is made with an empty object in it: the
    /// person who opens it wants to write in it, and a file that cannot be
    /// opened cannot be written in either.
    pub(crate) fn open_the_json_of_the_settings(&mut self, path: PathBuf, what: &str) {
        if !path.exists() {
            if let Some(folder) = path.parent()
                && let Err(error) = std::fs::create_dir_all(folder)
            {
                self.status = Some(format!("{what}的设置文件夹建不出来：{error}"));
                return;
            }
            if let Err(error) = std::fs::write(&path, "{\n}\n") {
                self.status = Some(format!("{what}的设置文件建不出来：{error}"));
                return;
            }
        }
        self.open_the_text_of_the_file(&path, false);
    }

    /// Opens the page of the keys of the commands.
    ///
    /// The keys are not settings: they say how the editor is driven, not how
    /// it looks. VS Code keeps the two apart too, and so does this editor.
    pub(crate) fn open_shortcuts(&mut self) {
        self.open_the_page(TabKind::Shortcuts, "键盘快捷方式");
    }

    /// Opens a page of the editor, or brings the one that is open forward.
    pub(crate) fn open_the_page(&mut self, kind: TabKind, title: &str) {
        if let Some(index) = self.page_tab(kind) {
            self.groups.add(index);
            self.activate_tab(index);
            return;
        }
        let tab = self.tabs_state.tabs.open_page(title, kind);
        let index = self
            .tabs_state
            .tabs
            .index_of(tab)
            .expect("the page was just opened, so it is in the strip");
        self.panes.push(EditorPane::scratch(tab, None));
        // The page starts on the values the editor has now.
        let values = self.settings_values();
        match kind {
            TabKind::Settings => {
                // The secrets of the person are on the page too: their names
                // are shown, their values are not.
                let secrets: Vec<(String, bool)> = self
                    .settings_state
                    .secrets
                    .names()
                    .into_iter()
                    .map(|name| (name.to_owned(), true))
                    .collect();
                let mut catalog = settings::catalog_with_secrets(
                    &values,
                    &self.extensions_state.theme_registry,
                    &secrets,
                );
                // The settings the extensions bring are on the page too, in
                // their own kind. A setting the editor cannot change is said
                // out loud and is not put on the page.
                let brought = extension_host::settings_of(&self.extensions_state.extensions);
                let (rows, refusals) = settings::extension_settings(&brought.settings);
                catalog.extend(rows);
                for refusal in brought.refusals.iter().chain(refusals.iter()) {
                    self.note(refusal);
                }
                self.settings_state.settings_page = Some(SettingsPage::new_localized(
                    catalog,
                    &self.settings_state.translator,
                ));
            }
            TabKind::Shortcuts => {
                self.settings_state.shortcuts_page = Some(ShortcutsPage::new(self.command_rows()));
            }
            _ => {}
        }
        self.groups.add(index);
        self.activate_tab(index);
    }

    /// The values the editor has now, as the page of the settings shows them.
    pub(crate) fn settings_values(&self) -> settings::Values {
        settings::Values {
            font_size: self.settings_state.zoom.font_size() as f64,
            font_family: self.settings_state.font_family.clone(),
            max_lines: self.settings_state.policy.max_lines,
            max_bytes: self.settings_state.policy.max_bytes,
            trim_trailing_whitespace: self.settings_state.trim_trailing_whitespace,
            format_on_save: self.settings_state.format_on_save,
            format_on_type: self.settings_state.format_on_type,
            tab_size: self
                .settings_state
                .indent
                .map(|indent| indent.tab_size as f64)
                .unwrap_or(4.0),
            insert_spaces: self
                .settings_state
                .indent
                .map(|indent| indent.insert_spaces)
                .unwrap_or(true),
            detect_indentation: self.settings_state.detect_indentation,
            eol: self.settings_state.eol.id().to_owned(),
            encoding: self
                .settings_state
                .encoding
                .map(|encoding| encoding.label().to_owned())
                .unwrap_or_else(|| "auto".to_owned()),
            insert_final_newline: self.settings_state.insert_final_newline,
            trim_final_newlines: self.settings_state.trim_final_newlines,
            color_theme: self.theme.id.clone(),
            auto_save: self.settings_state.auto_save_mode.id().to_owned(),
            auto_save_delay: self.settings_state.auto_save_delay.as_millis() as f64,
            hot_exit: self.settings_state.hot_exit_mode.id().to_owned(),
            telemetry_level: self.settings_state.telemetry.level().id().to_owned(),
            large_file_mb: (self.settings_state.large_file_policy.max_bytes / (1024 * 1024)) as f64,
            large_file_lines: self.settings_state.large_file_policy.max_lines as f64,
            large_file_optimizations: self.settings_state.large_file_policy.enabled(),
            ui_language: self.settings_state.translator.locale().code().to_owned(),
            completion_url: self
                .settings_state
                .user_settings
                .text(ai_endpoints::COMPLETION_URL)
                .unwrap_or_default()
                .to_owned(),
            completion_model: self
                .settings_state
                .user_settings
                .text(ai_endpoints::COMPLETION_MODEL)
                .unwrap_or_default()
                .to_owned(),
            embedding_url: self
                .settings_state
                .user_settings
                .text(ai_endpoints::EMBEDDING_URL)
                .unwrap_or_default()
                .to_owned(),
            embedding_model: self
                .settings_state
                .user_settings
                .text(ai_endpoints::EMBEDDING_MODEL)
                .unwrap_or_default()
                .to_owned(),
        }
    }

    /// Handles the keys of the pages of the editor.
    ///
    /// Ctrl+, opens the settings and Ctrl+K the keys of the commands. A page
    /// takes every key while it is in front: what is typed is typed into the
    /// page, not into the document behind it.
    pub(crate) fn handle_page_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        // A page that waits for a key takes the key first: the chords of the
        // editor must not swallow the key a person is giving to a command.
        if self
            .settings_state
            .shortcuts_page
            .as_ref()
            .is_some_and(|page| page.recording())
        {
            self.handle_the_shortcuts_page(key);
            return true;
        }
        if self.modifiers.control_key() {
            if is_comma(key) {
                self.open_settings();
                return true;
            }
            if key_letter(key).is_some_and(|letter| letter.eq_ignore_ascii_case(&'k')) {
                self.open_shortcuts();
                return true;
            }
        }
        match self.page_in_front() {
            Some(TabKind::Welcome) => true,
            Some(TabKind::Video) => true,
            Some(TabKind::Settings) => {
                if self
                    .settings_state
                    .settings_page
                    .as_ref()
                    .is_some_and(|page| page.is_editing())
                    && self.the_key_is_the_paste_of_the_clipboard(key)
                {
                    self.paste_into_the_settings_box();
                    return true;
                }
                if self.is_a_chord_of_a_command(key) {
                    return false;
                }
                self.handle_the_settings_page(key, text);
                true
            }
            Some(TabKind::Shortcuts) => {
                if self.is_a_chord_of_a_command(key) {
                    return false;
                }
                self.handle_the_shortcuts_page(key);
                true
            }
            _ => false,
        }
    }

    /// Pastes plain text into the settings field that currently owns the
    /// keyboard. Secret fields keep this text only in their masked edit buffer
    /// until Enter commits it to the secret store.
    fn paste_into_the_settings_box(&mut self) {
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
        // A settings control is a single-line field. Dropping trailing line
        // endings also handles API keys copied from a terminal with a newline.
        let text = text.trim_end_matches(['\r', '\n']);
        let Some(page) = self.settings_state.settings_page.as_mut() else {
            return;
        };
        page.type_in_the_box(text);
        self.status = Some(format!("已粘贴 {} 个字符", text.chars().count()));
    }

    /// Whether the key is a chord that a command of the editor wants.
    ///
    /// A page in front takes the letters that are typed, but a chord belongs
    /// to the editor: Ctrl+W closes the tab even while the page is open, the
    /// way it closes it when the document is in front. A letter without a
    /// modifier is always the page's: the search box is written in.
    pub(crate) fn is_a_chord_of_a_command<T: AsRef<str>>(&self, key: &Key<T>) -> bool {
        if !(self.modifiers.control_key() || self.modifiers.alt_key()) {
            return false;
        }
        self.command_of_the_key(key).is_some()
    }

    /// Handles the keys of the page of the settings.
    pub(crate) fn handle_the_settings_page<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) {
        let Some(mut page) = self.settings_state.settings_page.take() else {
            return;
        };
        // The box that is being written in takes the keys first: what is
        // typed is typed into the box, and not into the search.
        if page.is_editing() {
            match key {
                Key::Named(NamedKey::Escape) => page.cancel_the_writing(),
                Key::Named(NamedKey::Backspace) => page.backspace_in_the_box(),
                Key::Named(NamedKey::Delete) => page.delete_in_the_box(),
                Key::Named(NamedKey::ArrowLeft) => {
                    page.move_in_the_box(mobius_ui::action::Direction::Left)
                }
                Key::Named(NamedKey::ArrowRight) => {
                    page.move_in_the_box(mobius_ui::action::Direction::Right)
                }
                Key::Named(NamedKey::Home) => {
                    page.move_in_the_box(mobius_ui::action::Direction::Start)
                }
                Key::Named(NamedKey::End) => {
                    page.move_in_the_box(mobius_ui::action::Direction::End)
                }
                Key::Named(NamedKey::Enter) => {
                    // The value of a secret goes into the store of the
                    // secrets, not into the file of the settings.
                    if let Some((name, value)) = page.keep_what_is_written_in_a_secret() {
                        self.put_a_secret(&name, &value);
                    } else if let Some((id, value)) = page.keep_what_is_written() {
                        self.put_the_setting(&id, &value);
                    }
                }
                _ => {
                    if let Some(text) = text {
                        page.type_in_the_box(text);
                    } else if let Some(letter) = key_letter(key) {
                        page.type_in_the_box(&letter.to_string());
                    }
                }
            }
            self.settings_state.settings_page = Some(page);
            return;
        }
        // The list of choices that is open takes the keys first.
        if page.open().is_some() {
            match key {
                Key::Named(NamedKey::Escape) => page.close_choices(),
                Key::Named(NamedKey::ArrowUp) => page.move_in_choices(-1),
                Key::Named(NamedKey::ArrowDown) => page.move_in_choices(1),
                Key::Named(NamedKey::Enter) => {
                    if let Some((id, value)) = page.pick_choice() {
                        self.put_the_setting(&id, &value);
                    }
                }
                _ => {}
            }
            self.settings_state.settings_page = Some(page);
            return;
        }
        match key {
            Key::Named(NamedKey::Escape) => page.clear_search(),
            Key::Named(NamedKey::Backspace) => page.backspace(),
            Key::Named(NamedKey::ArrowUp) => page.move_selection(-1),
            Key::Named(NamedKey::ArrowDown) => page.move_selection(1),
            Key::Named(NamedKey::ArrowLeft) => {
                if let Some((id, value)) = page.change_number(-1) {
                    self.put_the_setting(&id, &value);
                }
            }
            Key::Named(NamedKey::ArrowRight) => {
                if let Some((id, value)) = page.change_number(1) {
                    self.put_the_setting(&id, &value);
                }
            }
            Key::Named(NamedKey::Enter) => {
                // A setting that is a box of text is written in; a setting
                // that is a list of choices opens its list.
                if !page.begin_editing() {
                    page.open_choices();
                }
            }
            Key::Named(NamedKey::Space) => {
                if let Some((id, value)) = page.toggle_selected() {
                    self.put_the_setting(&id, &value);
                }
            }
            _ => {
                // The letters go into the search box: the list follows them.
                if let Some(text) = text {
                    page.type_text(text);
                } else if let Some(letter) = key_letter(key) {
                    page.type_text(&letter.to_string());
                }
            }
        }
        self.settings_state.settings_page = Some(page);
    }

    /// Handles the keys of the page of the keys.
    pub(crate) fn handle_the_shortcuts_page<T: AsRef<str>>(&mut self, key: &Key<T>) {
        let Some(mut page) = self.settings_state.shortcuts_page.take() else {
            return;
        };
        // While the page is waiting for a key, the next key is the answer: a
        // key that is given to a command is not a key of the page.
        if page.recording() {
            self.settings_state.shortcuts_page = Some(page);
            self.take_the_new_key(key);
            return;
        }
        match key {
            Key::Named(NamedKey::Escape) => page.clear_search(),
            Key::Named(NamedKey::ArrowUp) => page.move_selection(-1),
            Key::Named(NamedKey::ArrowDown) => page.move_selection(1),
            Key::Named(NamedKey::Enter) => {
                page.begin_recording();
                self.status = Some("按新的键，Esc 取消".to_owned());
            }
            Key::Named(NamedKey::Backspace) => page.backspace(),
            _ => {
                if let Some(letter) = key_letter(key) {
                    page.type_text(&letter.to_string());
                }
            }
        }
        self.settings_state.shortcuts_page = Some(page);
    }

    /// Gives the picked command the key that was just pressed.
    ///
    /// A key that cannot be read and a command that is not there are said out
    /// loud: the page does not close on a change it could not make. A key
    /// that two commands want is said out loud as well, but it is still the
    /// key of the command that was picked — the last one to ask wins, the way
    /// it does in a file.
    pub(crate) fn take_the_new_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        if matches!(key, Key::Named(NamedKey::Escape)) {
            if let Some(page) = self.settings_state.shortcuts_page.as_mut() {
                page.cancel_recording();
            }
            self.status = Some("没有改键位".to_owned());
            return true;
        }
        // A modifier on its own is not a key: the page keeps waiting for one
        // that is.
        let Some(text) = keybinding_text(self.modifiers, key) else {
            return true;
        };
        let Some(row) = self
            .settings_state
            .shortcuts_page
            .as_ref()
            .and_then(|page| page.selected())
            .cloned()
        else {
            return true;
        };
        let binding = match Keybinding::parse(&text) {
            Ok(binding) => binding,
            Err(said) => {
                self.status = Some(format!("{said}；这个键没有用上"));
                return true;
            }
        };
        let written = binding.text();
        if let Err(said) = self.commands.rebind(&row.command, binding) {
            self.status = Some(said);
            if let Some(page) = self.settings_state.shortcuts_page.as_mut() {
                page.cancel_recording();
            }
            return true;
        }
        let conflict = self
            .commands
            .conflicts()
            .into_iter()
            .find(|conflict| conflict.first == row.command || conflict.second == row.command);
        if let Some(page) = self.settings_state.shortcuts_page.as_mut() {
            page.set_key(&row.command, &written);
        }
        let mut status = match conflict {
            Some(conflict) => format!(
                "{} 和 {} 都要 {}：按下的这个键会先给排在前面的一条",
                conflict.first, conflict.second, written
            ),
            None => format!("{} 的键位改成 {written}", row.title),
        };
        // The key that was just given to the command is written down, so
        // that it is still there the next time the editor starts.
        status.push_str(&self.write_the_key_down(&row.command, &text));
        self.status = Some(status);
        true
    }

    /// Writes the key of a command into the file of the keys.
    ///
    /// The file of the user is the one that is written: the keys of a
    /// project belong to the project, and the person is the one who changed
    /// the key here.
    ///
    /// What is written is a line that says the command has that key, and the
    /// condition of the command when it has one that is written in words.
    /// The lines of the other commands are left alone.
    ///
    /// A file that cannot be written is **said out loud**: a change that is
    /// not written down is a change that is gone when the editor closes.
    /// The words that are returned say what happened, and they are said
    /// after what the editor did.
    pub(crate) fn write_the_key_down(&mut self, command: &str, key: &str) -> String {
        let Some(path) = self.settings_state.keybindings_path.clone() else {
            return "，但这次没有写进文件".to_owned();
        };
        let when = self
            .commands
            .get(command)
            .and_then(|command| match &command.when {
                When::Clause(clause) => Some(clause.text()),
                _ => None,
            });
        let binding = keybindings::Binding {
            key: key.to_owned(),
            command: command.to_owned(),
            when,
        };
        match keybindings::write_a_change(&path, &binding) {
            Ok(()) => {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                format!("，已写进 {name}")
            }
            Err(reason) => format!("，但没有写进文件：{reason}"),
        }
    }

    /// Puts a secret in the store of the secrets of the person.
    ///
    /// The value goes into the store and is written down at once: a secret
    /// that is only in the memory of the editor is gone when the editor
    /// closes, and the person believes it is kept.
    ///
    /// An empty value **takes the secret out**: that is how a secret is
    /// removed without a button of its own.
    pub(crate) fn put_a_secret(&mut self, name: &str, value: &str) {
        if value.is_empty() {
            // An empty value takes the secret out.
            match self.settings_state.secrets.remove(name) {
                Ok(taken) => {
                    self.status = Some(if taken {
                        format!("机密 {name} 拿掉了")
                    } else {
                        format!("本来就没有机密 {name}")
                    });
                }
                Err(reason) => {
                    self.status = Some(format!("机密 {name} 拿不掉：{reason}"));
                }
            }
            return;
        }
        match self.settings_state.secrets.put(name, value) {
            Ok(()) => {
                self.status = Some(format!("机密 {name} 记下了"));
                if matches!(
                    name,
                    agent::DEEPSEEK_KEY | agent::MINIMAX_KEY | agent::KIMI_KEY | agent::QWEN_KEY
                ) {
                    // A previous send may have left a missing-key message in
                    // the panel. The next send performs the full validation;
                    // the stale message must not survive a successful save.
                    self.agent_state.agent_error = None;
                    self.agent_state.agent = None;
                }
            }
            Err(reason) => {
                self.status = Some(format!("机密 {name} 记不下：{reason}"));
            }
        }
    }

    /// Puts a setting in force, and writes it down.
    ///
    /// The value is in force at once: a setting that has to be confirmed
    /// before it counts is a setting nobody changes.
    pub(crate) fn put_the_setting(&mut self, id: &str, value: &SettingValue) {
        let written = self.write_the_setting(id, value);
        if written.is_err() && self.settings_state.settings_path.is_some() {
            // The control was changed optimistically by the click. Put it
            // back before reloading the persisted scope so the UI cannot
            // claim that a failed write succeeded.
            if let Some(page) = self.settings_state.settings_page.as_mut() {
                page.reset_value(id);
            }
            return;
        }
        if let Some(page) = self.settings_state.settings_page.as_mut() {
            page.mark_saved(id);
        }
        if id == agent::PROVIDER
            && let SettingValue::Text(provider) = value
        {
            let model = match provider.as_str() {
                "deepseek" => "deepseek-flash",
                "minimax-cn" => "MiniMax-M3",
                "kimi" => "kimi-k2.5",
                "qwen" => "qwen3-coder-plus",
                _ => "",
            };
            let linked = [
                (agent::BASE_URL, SettingValue::Text(String::new())),
                (agent::MODEL, SettingValue::Text(model.to_owned())),
            ];
            let mut settings = UserSettings::read(self.settings_state.settings_path.clone());
            if let Err(error) = settings.set_all(
                linked
                    .iter()
                    .map(|(id, value)| ((*id).to_owned(), value.to_json())),
            ) {
                self.status = Some(error);
                return;
            }
            self.settings_state.user_settings = settings;
            for (linked_id, linked_value) in linked {
                if let Some(page) = self.settings_state.settings_page.as_mut() {
                    page.set_value(linked_id, &linked_value);
                    page.mark_saved(linked_id);
                }
            }
        }
        match id {
            settings::FONT_FAMILY => {
                if let SettingValue::Text(family) = value {
                    self.settings_state.font_family = family.clone();
                    if let Some(renderer) = self.renderer.as_mut() {
                        renderer.set_editor_font_family((!family.is_empty()).then_some(family));
                    }
                    for window in &mut self.windows {
                        if let Some(renderer) = window.renderer.as_mut() {
                            renderer.set_editor_font_family((!family.is_empty()).then_some(family));
                        }
                    }
                }
            }
            settings::FONT_SIZE => {
                if let Some(pixels) = value.number() {
                    self.set_zoom(Zoom::of(pixels as f32 / zoom::DEFAULT_FONT_SIZE * 100.0));
                }
            }
            settings::MAX_LINES => {
                let mut policy = self.settings_state.policy;
                if let Some(lines) = value.number() {
                    policy.max_lines = lines.max(1.0) as usize;
                }
                self.set_highlight_policy(policy);
            }
            settings::MAX_BYTES => {
                let mut policy = self.settings_state.policy;
                if let Some(bytes) = value.number() {
                    policy.max_bytes = bytes.max(1.0) as usize;
                }
                self.set_highlight_policy(policy);
            }
            settings::TRIM_TRAILING_WHITESPACE => {
                if let Some(flag) = value.flag() {
                    self.settings_state.trim_trailing_whitespace = flag;
                }
            }
            settings::FORMAT_ON_SAVE => {
                if let Some(flag) = value.flag() {
                    self.settings_state.format_on_save = flag;
                }
            }
            settings::FORMAT_ON_TYPE => {
                if let Some(flag) = value.flag() {
                    self.settings_state.format_on_type = flag;
                }
            }
            settings::TAB_SIZE => {
                if let Some(size) = value.number() {
                    let size = size.clamp(1.0, 16.0) as usize;
                    let mut indent = self.settings_state.indent.unwrap_or(Indent {
                        tab_size: size,
                        insert_spaces: true,
                    });
                    indent.tab_size = size;
                    self.settings_state.indent = Some(indent);
                }
            }
            settings::INSERT_SPACES => {
                if let Some(flag) = value.flag() {
                    let mut indent = self.settings_state.indent.unwrap_or_default();
                    indent.insert_spaces = flag;
                    self.settings_state.indent = Some(indent);
                }
            }
            settings::DETECT_INDENTATION => {
                if let Some(flag) = value.flag() {
                    self.settings_state.detect_indentation = flag;
                }
            }
            settings::EOL => {
                if let SettingValue::Text(text) = value
                    && let Some(eol) = Eol::parse(text)
                {
                    self.settings_state.eol = eol;
                    // The files that are open are written with the new ending
                    // the next time they are saved: the ending is a property
                    // of the file, and the document learns it when it is
                    // written.
                }
            }
            settings::ENCODING => {
                if let SettingValue::Text(text) = value {
                    // `auto` is not an encoding but the absence of one: the
                    // editor then looks at each file and works out what it is
                    // written in.
                    let encoding = if text.trim().eq_ignore_ascii_case("auto") {
                        None
                    } else {
                        Encoding::of_label(text)
                    };
                    if encoding.is_some() || text.trim().eq_ignore_ascii_case("auto") {
                        self.settings_state.encoding = encoding;
                        // The files that are opened from now on are read with
                        // it. The files that are already open keep the
                        // encoding they were read in: their text is already
                        // on the screen, and re-reading them would change
                        // what the person sees without being asked.
                        self.workspace.set_the_encoding(encoding);
                    }
                }
            }
            settings::INSERT_FINAL_NEWLINE => {
                if let Some(flag) = value.flag() {
                    self.settings_state.insert_final_newline = flag;
                }
            }
            settings::TRIM_FINAL_NEWLINES => {
                if let Some(flag) = value.flag() {
                    self.settings_state.trim_final_newlines = flag;
                }
            }
            settings::COLOR_THEME => {
                if let SettingValue::Text(id) = value {
                    // The theme of the window is changed at once: the person
                    // sees the theme they picked.
                    self.theme = self
                        .extensions_state
                        .theme_registry
                        .by_id_or_first(id)
                        .clone();
                }
            }
            settings::AUTO_SAVE => {
                if let SettingValue::Text(text) = value {
                    self.settings_state.auto_save_mode = auto_save::Mode::parse(Some(text));
                }
            }
            settings::AUTO_SAVE_DELAY => {
                if let Some(millis) = value.number() {
                    self.settings_state.auto_save_delay =
                        Duration::from_millis(millis.clamp(0.0, 600_000.0) as u64);
                }
            }
            settings::HOT_EXIT => {
                if let SettingValue::Text(text) = value {
                    self.settings_state.hot_exit_mode = hot_exit::Mode::parse(Some(text));
                }
            }
            settings::TELEMETRY_LEVEL => {
                if let SettingValue::Text(text) = value {
                    // The level takes effect at once: a person who turns the
                    // telemetry off does not want the rest of the session to
                    // be written down.
                    if let Some(level) = telemetry::Level::from_name(text) {
                        self.settings_state.telemetry.set_level(level);
                    }
                }
            }
            settings::LARGE_FILE_OPTIMIZATIONS => {}
            settings::LARGE_FILE_MB => {}
            settings::LARGE_FILE_LINES => {}
            _ => {}
        }
        // The page says what the setting is now, so that the person sees the
        // value that is in force.
        let now = self
            .settings_state
            .settings_page
            .as_ref()
            .and_then(|page| page.value_of(id))
            .map(|value| match value {
                SettingValue::Flag(flag) => {
                    if flag {
                        "开".to_owned()
                    } else {
                        "关".to_owned()
                    }
                }
                SettingValue::Number(number) => format!("{}", number.round() as i64),
                SettingValue::Text(text) => text,
            });
        if let Some(now) = now {
            self.status = Some(format!("{id}：{now}"));
        }
        if agent::is_endpoint_setting(id) {
            // Endpoint errors describe the configuration at the time a send
            // was attempted. A successful change invalidates that snapshot.
            self.agent_state.agent_error = None;
            self.agent_state.agent = None;
        }
        // The file of the settings is written again, so the sizes at which
        // the editor gives up on a file are read out of it once more.
        self.apply_the_large_file_policy();
        // Where the models are comes out of the file of the settings, so the
        // models are put in force after the file is written: a person who
        // wrote down where the model is wants to use it now, and not after a
        // restart.
        if is_an_endpoint_of_a_model(id) {
            self.apply_the_endpoints_of_the_models();
        }
    }

    /// Puts the models in force after the settings of the person changed.
    ///
    /// The model of the line completion is asked at once, and the person is
    /// told which model it is and where its data ends up: a model that is
    /// somewhere else is not the same thing as a model on this machine.
    pub(crate) fn apply_the_endpoints_of_the_models(&mut self) {
        let backend = ai_endpoints::the_completion_backend_on(
            &self.settings_state.user_settings,
            self.agent_state.device_state,
        );
        self.inline.set_backend(backend);
        // Where the work of the completion goes is written down with the work
        // ([ADR-0013] §6).
        self.inline
            .set_the_place_the_work_goes(ai_endpoints::the_place_of_the_completion(
                &self.settings_state.user_settings,
                self.agent_state.device_state,
            ));
        self.status = Some(format!(
            "行内补全：{}；语义索引：{}",
            ai_endpoints::the_name_of_the_completion_model(&self.settings_state.user_settings),
            ai_endpoints::the_name_of_the_embedding_model(&self.settings_state.user_settings)
        ));
    }

    /// Works out how big a file may be, and puts it in force.
    ///
    /// The sizes come from the file of the settings of the user. A file that
    /// is too big is opened read-only, and the language server is not started
    /// for it.
    pub(crate) fn apply_the_large_file_policy(&mut self) {
        let mut values = serde_json::Map::new();
        for key in self.settings_state.user_settings.keys() {
            if let Some(value) = self.settings_state.user_settings.get(key) {
                values.insert(key.to_owned(), value.clone());
            }
        }
        self.settings_state.large_file_policy =
            large_file::LargeFilePolicy::from_json(&serde_json::Value::Object(values));
    }

    /// Writes a setting into the file of the user.
    ///
    /// The file is read again before it is written: the settings the editor
    /// does not know have to stay, and the file may have been changed by
    /// another program since the editor read it.
    pub(crate) fn write_the_setting_of_the_user(
        &mut self,
        id: &str,
        value: impl Into<serde_json::Value>,
    ) -> Result<(), String> {
        let mut settings = UserSettings::read(self.settings_state.settings_path.clone());
        settings.set(id, value.into())?;
        // Only publish the new in-memory snapshot after it is durable. This
        // prevents the UI and Agent runtime from observing a value that will
        // disappear on restart.
        self.settings_state.user_settings = settings;
        Ok(())
    }

    /// Puts the values of the file of the scope into the page.
    ///
    /// The page shows the values of the scope that is being looked at: the
    /// values of the person, of the folder, or of the project. The values that
    /// the file does not say are left alone: they are the ones the editor
    /// has of its own.
    pub(crate) fn reload_the_settings_page(&mut self) {
        let scope = self
            .settings_state
            .settings_page
            .as_ref()
            .map(|page| page.scope())
            .unwrap_or(SettingScope::User);
        // The file of the folder is read once, and not once for every
        // setting: the file is on the disk, and the disk is slow.
        let folder = match scope {
            SettingScope::Folder => self
                .the_folder_of_the_settings()
                .and_then(|root| workspace_settings::read_the_folder(&root).0),
            _ => None,
        };
        let Some(page) = self.settings_state.settings_page.as_mut() else {
            return;
        };
        let ids: Vec<String> = page
            .settings()
            .iter()
            .map(|setting| setting.id.clone())
            .collect();
        for id in ids {
            if scope != SettingScope::User && agent::is_endpoint_setting(&id) {
                continue;
            }
            let written = match scope {
                SettingScope::User => self.settings_state.user_settings.get(&id).cloned(),
                SettingScope::Folder => folder.as_ref().and_then(|folder| {
                    folder
                        .get(&id)
                        .map(workspace_settings::the_value_with_its_kind)
                }),
                SettingScope::Workspace => self
                    .session_state
                    .open_workspace
                    .as_ref()
                    .and_then(|workspace| workspace.settings.get(&id))
                    // The values of a workspace file are all texts, so the
                    // kind is put back here: a number that is written down
                    // as a text is still a number.
                    .map(|value| workspace_settings::the_value_with_its_kind(value)),
            };
            let Some(written) = written else {
                continue;
            };
            let value = match written {
                serde_json::Value::Bool(flag) => SettingValue::Flag(flag),
                serde_json::Value::Number(number) => {
                    SettingValue::Number(number.as_f64().unwrap_or_default())
                }
                serde_json::Value::String(text) => SettingValue::Text(text),
                _ => continue,
            };
            // A value the setting cannot take is not taken: the setting keeps
            // the value it has.
            let takes = match page.setting(&id) {
                Some(setting) => matches!(
                    (setting.control.value(), &value),
                    (SettingValue::Flag(_), SettingValue::Flag(_))
                        | (SettingValue::Number(_), SettingValue::Number(_))
                        | (SettingValue::Text(_), SettingValue::Text(_))
                ),
                None => false,
            };
            if !takes {
                continue;
            }
            page.set_value(&id, &value);
            page.mark_saved(&id);
        }
    }

    /// Writes a setting down, in the file of the user, in the file of the
    /// folder, or in the file of the workspace.
    pub(crate) fn write_the_setting(
        &mut self,
        id: &str,
        value: &SettingValue,
    ) -> Result<(), String> {
        let scope = self
            .settings_state
            .settings_page
            .as_ref()
            .map(|page| page.scope())
            .unwrap_or(SettingScope::User);
        if scope != SettingScope::User && agent::is_endpoint_setting(id) {
            return Err("ACP 启动设置仅可在用户设置中修改。".to_owned());
        }
        let result = match scope {
            SettingScope::User => self.write_the_setting_of_the_user(id, value.to_json()),
            SettingScope::Folder => self.write_the_setting_of_the_folder(id, value),
            SettingScope::Workspace => self.write_the_setting_of_the_workspace(id, value),
        };
        if let Err(error) = &result {
            self.status = Some(error.clone());
        }
        if let Some(page) = self.settings_state.settings_page.as_mut() {
            page.set_error(id, result.as_ref().err().cloned());
        }
        result
    }

    /// Writes a setting into the file of the settings of the folder.
    ///
    /// The file is in the folder itself, in the `.vscode` folder of it: that
    /// is where VS Code keeps it, and that is where a person looks for it.
    pub(crate) fn write_the_setting_of_the_folder(
        &mut self,
        id: &str,
        value: &SettingValue,
    ) -> Result<(), String> {
        let Some(root) = self.the_folder_of_the_settings() else {
            return Err("没有文件夹，这个设置没有地方可写".to_owned());
        };
        workspace_settings::set_the_folder(&root, id, &value.to_json())
    }

    /// Handles a click in a page of the editor.
    pub(crate) fn press_the_page(&mut self, cursor: Point, place: &ColumnLayout, kind: TabKind) {
        let area = page_area(place);
        match kind {
            TabKind::Welcome => {
                match welcome::hit(area, cursor, self.session_state.recent_projects.len()) {
                    welcome::Action::NewFile => self.open_new_file(),
                    welcome::Action::OpenFolder => self.open_the_folder_box(),
                    welcome::Action::OpenRecent(index) => {
                        if let Some(path) = self.session_state.recent_projects.get(index).cloned() {
                            self.open_project_folder(&path);
                        }
                    }
                    welcome::Action::None => {}
                }
            }
            TabKind::Settings => {
                let Some(mut page) = self.settings_state.settings_page.take() else {
                    return;
                };
                let layout = settings::layout(area);
                let mut scope_changed = false;
                let mut pending_setting = None;
                let mut pending_secret = None;
                let hit = settings::hit(&page, &layout, cursor);
                // Text fields commit on blur. Without this, clicking another
                // field replaces the editing buffer and silently loses input.
                let stays_in_the_same_box = match hit {
                    settings::Hit::Control(row) => page.is_editing_row(row),
                    _ => false,
                };
                if page.is_editing() && !stays_in_the_same_box {
                    let untouched_existing_secret = page.the_text_being_written().is_empty()
                        && matches!(
                            page.selected_setting().map(|setting| &setting.control),
                            Some(settings::Control::Secret { is_set: true, .. })
                        );
                    if untouched_existing_secret {
                        // Focusing a saved secret intentionally starts with an
                        // empty masked editor. Merely leaving that field must
                        // not be interpreted as deleting the existing key;
                        // Enter still explicitly saves an empty value.
                        page.cancel_the_writing();
                    } else if let Some(secret) = page.keep_what_is_written_in_a_secret() {
                        pending_secret = Some(secret);
                    } else if let Some((id, value)) = page.keep_what_is_written() {
                        pending_setting = Some((id, value));
                    }
                }
                // Commit a blurred field before a scope click changes where
                // that field belongs. The page must be installed while the
                // write runs so `write_the_setting` can read the real scope.
                if pending_setting.is_some() || pending_secret.is_some() {
                    self.settings_state.settings_page = Some(page);
                    if let Some((name, value)) = pending_secret.take() {
                        self.put_a_secret(&name, &value);
                    }
                    if let Some((id, value)) = pending_setting.take() {
                        self.put_the_setting(&id, &value);
                    }
                    page = self.settings_state.settings_page.take().unwrap();
                }
                match hit {
                    settings::Hit::ScopeUser => {
                        page.set_scope(SettingScope::User);
                        scope_changed = true;
                    }
                    settings::Hit::ScopeFolder => {
                        page.set_scope(SettingScope::Folder);
                        scope_changed = true;
                    }
                    settings::Hit::ScopeWorkspace => {
                        page.set_scope(SettingScope::Workspace);
                        scope_changed = true;
                    }
                    settings::Hit::Category(index) => page.pick_category(Some(index)),
                    settings::Hit::Setting(index) => page.select(index),
                    settings::Hit::Control(index) => {
                        page.select(index);
                        // A switch is flipped at once; a text field takes the
                        // keyboard; a list of choices opens.
                        let is_a_switch = matches!(
                            page.selected_setting().map(|setting| &setting.control),
                            Some(settings::Control::Toggle { .. })
                        );
                        if is_a_switch {
                            if let Some((id, value)) = page.toggle_selected() {
                                pending_setting = Some((id, value));
                            }
                        } else if !page.begin_editing() {
                            page.open_choices();
                        }
                    }
                    settings::Hit::Choice(choice) => {
                        if let Some(open) = page.open() {
                            page.move_in_choices(choice as isize - open.choice as isize);
                            if let Some((id, value)) = page.pick_choice() {
                                pending_setting = Some((id, value));
                            }
                        }
                    }
                    settings::Hit::Search | settings::Hit::Nothing => {}
                }
                self.settings_state.settings_page = Some(page);
                if let Some((id, value)) = pending_setting {
                    self.put_the_setting(&id, &value);
                }
                if scope_changed {
                    self.reload_the_settings_page();
                }
            }
            TabKind::Shortcuts => {
                let Some(mut page) = self.settings_state.shortcuts_page.take() else {
                    return;
                };
                let layout = shortcuts::layout(area);
                if let shortcuts::Hit::Key(index) = shortcuts::hit(&page, &layout, cursor) {
                    page.move_selection(index as isize - page.selected_index() as isize);
                    page.begin_recording();
                    self.status = Some("按新的键，Esc 取消".to_owned());
                }
                self.settings_state.shortcuts_page = Some(page);
            }
            _ => {}
        }
    }

    pub(crate) fn vertical_wheel_lines(&self, delta: MouseScrollDelta, scale_factor: f64) -> f32 {
        match delta {
            MouseScrollDelta::LineDelta(_, y) => y * 3.0,
            MouseScrollDelta::PixelDelta(pixels) => {
                (pixels.y / (scale_factor * f64::from(self.settings_state.zoom.line_height())))
                    as f32
            }
        }
    }

    /// Whether the code around the caret may go where the completion
    /// endpoint is.
    pub(crate) fn the_completion_may_leave(&self) -> bool {
        let router = mobius_inference::Router::from_env_and(
            &ai_endpoints::the_configured_endpoints(&self.settings_state.user_settings),
        );
        self.the_completion_may_leave_with(&router)
    }

    /// Writes the name of the profile into the settings of the user.
    ///
    /// The key is the one VS Code uses, so that a settings file that
    /// works there works here too.
    pub(crate) fn remember_the_default_profile(&mut self, name: &str) {
        let key = terminal_profiles::Platform::the_machine().the_default_key();
        let value = serde_json::Value::String(name.to_owned());
        match self.settings_state.user_settings.set(&key, value) {
            Ok(()) => self.status = Some(format!("默认终端是「{name}」了")),
            Err(error) => self.status = Some(format!("写不进设置：{error}")),
        }
    }

    /// Writes the events to the file, once in a while.
    ///
    /// The window asks for this on every frame, so the events are only
    /// written when there are some and when the last time was a moment ago.
    /// A recorder that is turned off has no events to write and does
    /// nothing at all.
    pub(crate) fn write_the_telemetry(&mut self) {
        if !self.settings_state.telemetry.is_enabled()
            || self.settings_state.telemetry.pending().is_empty()
        {
            return;
        }
        let now = Instant::now();
        if self
            .settings_state
            .telemetry_written_at
            .is_some_and(|written| now.duration_since(written) < Duration::from_secs(30))
        {
            return;
        }
        self.settings_state.telemetry_written_at = Some(now);
        if let Err(error) = self.settings_state.telemetry.flush() {
            // The events that cannot be written are not worth interrupting the
            // person for: the editor is still working.
            self.note(&format!("遥测写不进去：{error}"));
        }
    }

    /// The indentation of the file in front.
    ///
    /// The person may have said how the files are indented, and then that is
    /// what the editor uses. When they have not said, the indentation is read
    /// from the file itself: a file that is indented with tabs is indented
    /// with tabs, and a file that is indented with two spaces is indented
    /// with two spaces.
    pub(crate) fn the_indentation_of_the_front_pane(&self) -> Indent {
        if let Some(indent) = self.settings_state.indent {
            return indent;
        }
        if self.settings_state.detect_indentation {
            return indent::detect(self.panes[front_tab(&self.groups)].editor.buffer());
        }
        Indent::default()
    }
}
