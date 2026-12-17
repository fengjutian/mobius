// The commands behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;
use crate::app_modal::Keyboard;

impl NativeApplication {
    /// The commands of the editor, as the page of the keys shows them.
    pub(crate) fn command_rows(&self) -> Vec<shortcuts::Row> {
        self.commands
            .all()
            .iter()
            .map(|command| shortcuts::Row {
                command: command.id.clone(),
                title: command.title.clone(),
                category: command.category.clone(),
                key: command.key_text().unwrap_or_default(),
            })
            .collect()
    }

    /// What the commands may ask about.
    ///
    /// The editor tells the registry what is true right now; the registry
    /// says which commands that lets it run.
    pub(crate) fn command_context(&self) -> CommandContext {
        let pane = &self.panes[front_tab(&self.groups)];
        let has_name_at_caret =
            rename::word_at_caret(pane.editor.buffer(), pane.editor.caret().0).is_some();
        let has_repository = self.the_repository_of_the_open_file().is_some();
        CommandContext {
            has_file: pane.document.is_some(),
            has_name_at_caret,
            has_repository,
            has_workspace: self.session_state.open_workspace.is_some(),
        }
    }

    /// The context keys of the editor right now.
    ///
    /// A `when` clause is read from these keys: the state of the editor,
    /// written as names a person can read. The names are the ones VS Code
    /// uses, so that a keybinding file written for it works here too.
    ///
    /// A key that is not in the table is false: a command that asks about
    /// something the editor cannot say does not run. So only the keys the
    /// editor can answer **truthfully** are here.
    pub(crate) fn command_context_keys(&self, context: &CommandContext) -> when::ContextKeys {
        let mut keys = when::ContextKeys::new();
        let front = front_tab(&self.groups);
        let pane = &self.panes[front];

        // Where the keyboard is right now. One place says it, so that the
        // keys of the editor and the keys of the commands cannot disagree.
        let the_keyboard = self.the_keyboard();
        let the_editor_has_it = matches!(the_keyboard, Keyboard::Text | Keyboard::Document);
        // The bar of the find takes the keyboard away from the text, but the
        // editor still has it: that is the difference between `editorFocus`
        // and `editorTextFocus`.
        let the_text_has_it = matches!(the_keyboard, Keyboard::Text);
        let a_box_has_it = matches!(the_keyboard, Keyboard::Modal(_)) || self.find.is_some();
        keys.set_bool("editorTextFocus", the_text_has_it);
        keys.set_bool("editorFocus", the_editor_has_it);
        keys.set_bool("textInputFocus", the_text_has_it || a_box_has_it);
        keys.set_bool("inputFocus", a_box_has_it);
        keys.set_bool("terminalFocus", self.tasks_state.terminal_has_focus);
        keys.set_bool(
            "panelFocus",
            self.tasks_state.terminal_has_focus || self.console_receives_input(),
        );
        keys.set_bool("explorerFocus", self.explorer_state.explorer_focus);
        keys.set_bool("explorerViewletFocus", self.explorer_state.explorer_focus);
        keys.set_bool("sidebarFocus", self.explorer_state.explorer_focus);
        keys.set_bool("viewFocus", self.explorer_state.explorer_focus);
        keys.set_bool(
            "explorerHasSelection",
            !self
                .explorer_state
                .explorer_tree_state
                .selected()
                .is_empty(),
        );

        // The state of the editor.
        keys.set_bool("hasFile", pane.document.is_some());
        keys.set_bool("editorReadonly", pane.read_only);
        keys.set_bool(
            "editorHasSelection",
            pane.editor
                .selections()
                .iter()
                .any(|selection| !selection.is_empty(pane.editor.buffer())),
        );
        keys.set_bool(
            "editorHasMultipleSelections",
            pane.editor.selections().len() > 1,
        );
        // Whether there is something to take back and something to make again.
        // The menu of Edit and the panel of the commands read these two keys,
        // so that an entry that cannot be used is said to be unusable.
        let can_undo = pane.editor.can_undo()
            || (self.the_workspace_change_is_the_newest() && self.workspace_undo.can_undo());
        let can_redo = pane.editor.can_redo() || self.workspace_undo.can_redo();
        keys.set_bool("editorUndo", can_undo);
        keys.set_bool("canUndo", can_undo);
        keys.set_bool("editorRedo", can_redo);
        keys.set_bool("canRedo", can_redo);
        // Whether there is an editor at all, and whether the file in front has
        // changes that are not on the disk yet.
        keys.set_bool(
            "editorIsOpen",
            self.panes.iter().any(|pane| pane.document.is_some()),
        );
        keys.set_bool(
            "editorIsDirty",
            self.tabs_state
                .tabs
                .tab(pane.tab)
                .is_some_and(|tab| tab.dirty),
        );
        // The list of the server is on screen, or a snippet is being filled in.
        keys.set_bool(
            "editorSuggestWidgetVisible",
            self.language_state.completion.is_some(),
        );
        keys.set_bool("inSnippetMode", self.language_state.snippet.is_some());
        // The keys the editor has of its own: the Tab key indents, the Alt
        // key adds a cursor, and there is no selection of columns.
        keys.set_bool("editorTabMovesFocus", false);
        keys.set_text("editorMultiCursorModifier", "alt");
        keys.set_bool("editorColumnSelection", false);

        // The file that is open.
        if let Some(document) = pane.document.as_ref() {
            let path = document.path();
            keys.set_text("resourceScheme", "file");
            keys.set_text("resourcePath", &the_path_as_text(path));
            if let Some(name) = path.file_name() {
                keys.set_text("resourceFilename", &name.to_string_lossy());
            }
            if let Some(name) = path.file_stem() {
                keys.set_text("resourceBasename", &name.to_string_lossy());
            }
            if let Some(extension) = path.extension() {
                keys.set_text(
                    "resourceExtname",
                    &format!(".{}", extension.to_string_lossy()),
                );
            }
            if let Some(folder) = path.parent() {
                keys.set_text("resourceDirname", &folder.to_string_lossy());
            }
            if let Some(language) = self.the_language_id_of(path) {
                let language = lsp::language_id(&language);
                keys.set_text("resourceLangId", language);
                keys.set_text("editorLangId", language);
            }
        }

        // The workspace: how many folders it names.
        keys.set_bool("hasWorkspace", self.session_state.open_workspace.is_some());
        if let Some(workspace) = self.session_state.open_workspace.as_ref() {
            keys.set_text("workspaceFolderCount", &workspace.roots.len().to_string());
        }

        // The file is in a repository: the changes of it can be shown.
        if context.has_repository {
            keys.set_bool("gitRepository", true);
            keys.set_text("scmProvider", "git");
        }

        // The machine the editor runs on, and the terminal that may be there.
        keys.set_bool("isWindows", cfg!(target_os = "windows"));
        keys.set_bool("isLinux", cfg!(target_os = "linux"));
        keys.set_bool("isMac", cfg!(target_os = "macos"));
        keys.set_bool(
            "terminalHasBeenCreated",
            !self.tasks_state.terminals.is_empty(),
        );
        keys
    }

    /// The command whose key was pressed, if there is one.
    ///
    /// The key route does not know the commands one by one: it asks the
    /// registry which command wants this key.
    pub(crate) fn command_of_the_key<T: AsRef<str>>(&self, key: &Key<T>) -> Option<String> {
        let pressed = commands::PressedKey {
            letter: key_letter(key),
            name: key_name(key),
            ctrl: self.modifiers.control_key(),
            alt: self.modifiers.alt_key(),
            shift: self.modifiers.shift_key(),
            cmd: false,
        };
        let context = self.command_context();
        let keys = self.command_context_keys(&context);
        // The key can mean more than one thing: F2 renames a name in the text
        // and a file in the tree, and Ctrl+C copies the selection of the text
        // and the files of the tree. The command that asks for the tree is
        // taken first while the tree has the keyboard; while it does not, that
        // command lets the key go, and the command that is always there has it.
        let mut fallback = None;
        for command in self.commands.matching(&pressed) {
            if matches!(command.when, commands::When::ExplorerFocus) {
                if self.commands.is_enabled_with(&command.id, &context, &keys) {
                    return Some(command.id.clone());
                }
            } else if fallback.is_none() {
                fallback = Some(command.id.clone());
            }
        }
        fallback
    }

    /// Dispatches the command whose key was pressed.
    pub(crate) fn dispatch_the_command_of_the_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
    ) -> app_action::DispatchOutcome {
        // A panel that is open takes every key: the key does not belong to
        // the editor then.
        if self.a_modal_is_open() {
            return app_action::DispatchOutcome::ignored();
        }
        let Some(id) = self.command_of_the_key(key) else {
            return app_action::DispatchOutcome::ignored();
        };
        self.dispatch_action(
            app_action::Action::command(id),
            app_action::DispatchContext::new(app_action::DispatchSource::Keybinding),
        )
    }

    /// Test compatibility for assertions that only care whether a key ran.
    #[cfg(test)]
    pub(crate) fn run_the_command_of_the_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        self.dispatch_the_command_of_the_key(key).handled
    }

    /// Dispatches a logical UI action through the shared command path.
    pub(crate) fn dispatch_action(
        &mut self,
        action: app_action::Action,
        dispatch: app_action::DispatchContext,
    ) -> app_action::DispatchOutcome {
        match action {
            app_action::Action::Command(id) => self.dispatch_command(&id, dispatch),
        }
    }

    /// Runs the command with that id.
    ///
    /// The panel of the commands and the keys both come here: a command is
    /// run the same way either way.
    #[cfg(test)]
    pub(crate) fn run_named_command(&mut self, id: &str) -> bool {
        self.dispatch_action(
            app_action::Action::command(id),
            app_action::DispatchContext::new(app_action::DispatchSource::Programmatic),
        )
        .handled
    }

    fn dispatch_command(
        &mut self,
        id: &str,
        dispatch: app_action::DispatchContext,
    ) -> app_action::DispatchOutcome {
        let context = self.command_context();
        let keys = self.command_context_keys(&context);
        if !self.commands.is_enabled_with(id, &context, &keys) {
            self.status = Some(
                match self.commands.get(id).map(|command| command.when.clone()) {
                    Some(When::HasFile) => "没有打开的文件，这条命令用不了".to_owned(),
                    Some(When::HasNameAtCaret) => "光标处没有名字，这条命令用不了".to_owned(),
                    Some(When::HasRepository) => "这个文件不在仓库里，这条命令用不了".to_owned(),
                    Some(When::HasWorkspace) => "还没有工作区，先打开一个工作区文件".to_owned(),
                    Some(When::ExplorerFocus) => "先把键盘交给资源管理器".to_owned(),
                    Some(When::EditorTextFocus) => "先把键盘交给文本，这条命令用不了".to_owned(),
                    Some(When::Clause(clause)) => {
                        format!("条件「{}」现在不成立，这条命令用不了", clause.text())
                    }
                    _ => format!("命令 {id} 现在用不了"),
                },
            );
            return app_action::DispatchOutcome::ignored();
        }
        if self.run_the_command_with_source(id, dispatch.source) {
            app_action::DispatchOutcome::handled(app_invalidation::Invalidation::Layout)
        } else {
            app_action::DispatchOutcome::ignored()
        }
    }
    /// Runs a command that is allowed to run.
    ///
    /// The condition of the command is not asked again here: a button of a
    /// message is an offer that the person took, and a command that is
    /// offered is run. The command itself still says so when it cannot do
    /// what it promises.
    pub(crate) fn run_the_command(&mut self, id: &str) -> bool {
        self.run_the_command_with_source(id, app_action::DispatchSource::Programmatic)
    }

    fn run_the_command_with_source(
        &mut self,
        id: &str,
        source: app_action::DispatchSource,
    ) -> bool {
        // The command that ran is written down when the person allows it.
        self.settings_state.telemetry.record(
            telemetry::Event::new("command.run", telemetry::Kind::Usage)
                .with("command", id)
                .with("source", source.telemetry_name()),
        );
        // The command is one of the commands that were used lately: the panel
        // puts it first the next time it is opened with nothing written.
        self.remember_the_command(id);
        // The commands are in families: each family knows the commands of
        // its own. The first family that knows the command runs it.
        if self.run_a_command_of_the_workbench(id) {
            return true;
        }
        if self.run_a_command_of_the_files(id) {
            return true;
        }
        if self.run_a_command_of_the_text(id) {
            return true;
        }
        if self.run_a_command_of_the_repository(id) {
            return true;
        }
        if self.run_a_command_of_the_debugger(id) {
            return true;
        }
        if self.run_a_command_of_the_tools(id) {
            return true;
        }
        // A command of an extension is run by the host: it is not the
        // editor that does it.
        if self.run_an_extension_command(id) {
            return true;
        }
        self.status = Some(format!("命令 {id} 还不知道怎么跑"));
        false
    }

    /// Runs the commands of the workbench: the panels, the tabs, the way
    /// the window looks and the messages of the person.
    fn run_a_command_of_the_workbench(&mut self, id: &str) -> bool {
        match id {
            "workbench.commandPalette" => {
                // The command of the panel opens the panel again.
                self.open_palette();
            }
            "workbench.quickOpen" => self.open_quick_open(),
            "workbench.newWindow" => {
                // The window is made by the event loop: the command only
                // asks for one.
                self.new_window_is_wanted = true;
                self.status = Some("正在打开一个新窗口".to_owned());
            }
            "workbench.developerPanel" => self.open_developer_panel(),
            "view.activityBar" => self.focus_the_activity_bar(),
            "view.focusSidebar" => self.focus_the_sidebar(),
            "view.focusFirstGroup" => self.focus_the_first_column(),
            "view.toggleSidebar" => {
                if self.layout_state.sidebar.is_open() {
                    self.layout_state.sidebar.hide();
                    self.status = Some("侧边栏收起来了".to_owned());
                } else {
                    self.layout_state
                        .sidebar
                        .show(self.layout_state.sidebar.section.clone());
                    self.status = Some("侧边栏打开了".to_owned());
                }
                self.save_session();
            }
            "workbench.settings" => self.open_settings(),
            "workbench.keybindings" => self.open_shortcuts(),
            "workbench.openSettingsJson" => self.open_the_settings_json_of_the_user(),
            "workbench.openWorkspaceSettingsJson" => self.open_the_settings_json_of_the_workspace(),
            "workbench.openFolderSettingsJson" => self.open_the_settings_json_of_the_folder(),
            "view.zoomIn" => {
                // The size of the user is the one that is changed: the size
                // that is on the screen may be the size of the workspace.
                self.set_zoom(self.settings_state.user_zoom.bigger());
                self.say_the_size();
            }
            "view.zoomOut" => {
                self.set_zoom(self.settings_state.user_zoom.smaller());
                self.say_the_size();
            }
            "view.zoomReset" => {
                self.set_zoom(self.settings_state.user_zoom.reset());
                self.say_the_size();
            }
            "view.splitRight" => self.split_right(),
            "view.splitDown" => self.split_down(),
            "workbench.moveTabLeft" => self.move_the_tab_to_the_next_column(false),
            "workbench.moveTabRight" => self.move_the_tab_to_the_next_column(true),
            "workbench.save" => {
                if let Some(tab) = self.tabs_state.tabs.active().map(|tab| tab.id) {
                    // A document that has no file behind it yet asks where it
                    // goes when it is saved: the box that asks is the same
                    // one the "save as" opens.
                    if self.the_tab_is_an_untitled_document(tab) {
                        self.open_the_save_as_box(tab);
                    } else {
                        self.save_tab(tab);
                        self.sync_dirty_flags();
                    }
                }
            }
            "workbench.saveAs" => {
                if let Some(tab) = self.tabs_state.tabs.active().map(|tab| tab.id) {
                    self.open_the_save_as_box(tab);
                }
            }
            "workbench.closeTab" => self.request_close(front_tab(&self.groups)),
            "workbench.newFile" => self.open_new_file(),
            "workbench.nextTab" => self.go_to_the_next_tab(),
            "workbench.previousTab" => self.go_to_the_previous_tab(),
            "workbench.switchToRecentEditor" => self.switch_to_the_editor_used_before(),
            "workbench.switchToLeastRecentEditor" => self.switch_to_the_editor_used_longest_ago(),
            "workbench.reopenClosedTab" => self.reopen_closed_tab(),
            "workbench.saveAll" => self.save_all_tabs(),
            "workbench.closeSaved" => self.close_tabs_in_bulk(true),
            "workbench.closeAll" => self.close_tabs_in_bulk(false),
            "window.exportPicture" => self.ask_for_the_picture_of_the_window(),
            "navigation.back" => self.navigate_back(),
            "navigation.forward" => self.navigate_forward(),
            "view.toggleBottomPanel" => self.toggle_bottom_panel(),
            "view.zenMode" => {
                self.layout_state.zen_mode = !self.layout_state.zen_mode;
                self.take_the_keyboard_from_the_terminal();
                self.agent_state.agent_input_focused = false;
                self.layout_state.activity_focus = false;
                self.save_session();
            }
            "view.centeredLayout" => {
                self.layout_state.centered_layout = !self.layout_state.centered_layout;
                self.save_session();
            }
            "view.fullscreen" => {
                self.layout_state.fullscreen = !self.layout_state.fullscreen;
                if let Some(window) = &self.window {
                    window.set_fullscreen(
                        self.layout_state
                            .fullscreen
                            .then_some(Fullscreen::Borderless(None)),
                    );
                }
                self.save_session();
            }
            "view.problemsPanel" => self.select_bottom_tab(BottomTab::Problems),
            "view.outputPanel" => self.select_bottom_tab(BottomTab::Output),
            "notifications.showList" => self.open_the_list_of_the_messages(),
            "notifications.hideList" => self.close_the_list_of_the_messages(),
            "notifications.toggleList" => self.toggle_the_list_of_the_messages(),
            "notifications.clearAll" => {
                self.toasts.clear();
                self.status = Some("消息都清掉了".to_owned());
            }
            "notifications.toggleDoNotDisturbMode" => {
                self.toasts.toggle_do_not_disturb();
                self.status = Some(self.the_said_of_the_quiet_mode());
            }
            "view.agentPanel" => self.toggle_agent_panel(),
            _ => return false,
        }
        true
    }

    /// Runs the commands of the files: the workspace and the tree of the
    /// explorer.
    fn run_a_command_of_the_files(&mut self, id: &str) -> bool {
        match id {
            "workspace.save" => self.save_the_workspace(),
            "workspace.openFolder" => self.open_the_folder_box(),
            "workspace.addFolder" => self.open_the_add_folder_box(),
            "workspace.removeFolder" => self.open_the_remove_root_box(),
            "workspace.gotoSymbol" => self.open_symbol_panel(),
            // The two lists of the File menu: the files that were opened
            // lately, and the encodings a file can be read with.
            "file.openRecent" => self.open_the_recent_files_box(),
            "file.reopenWithEncoding" => self.open_the_encoding_box(),
            "explorer.toggleFilter" => self.toggle_the_filter_of_the_tree(),
            "explorer.refresh" => self.refresh_explorer(),
            "explorer.collapseAll" => self.collapse_explorer(),
            "explorer.newFile" => self.open_explorer_edit("newFile"),
            "explorer.newFolder" => self.open_explorer_edit("newFolder"),
            "explorer.copy" => self.remember_explorer_clipboard(false),
            "explorer.selectAll" => self.select_every_row_of_the_tree(),
            "explorer.cut" => self.remember_explorer_clipboard(true),
            "explorer.paste" => self.paste_explorer_clipboard(),
            "explorer.reveal" => self.reveal_current_file(),
            "explorer.copyPath" => self.copy_explorer_path(),
            "explorer.copyRelativePath" => self.copy_the_relative_path(),
            "explorer.revealInOs" => self.reveal_the_picked_path_in_the_file_manager(),
            "explorer.openInTerminal" => self.open_the_terminal_at_the_picked_path(),
            "explorer.undoDelete" => self.put_the_deleted_back(),
            "explorer.rename" => self.open_explorer_edit("rename"),
            "explorer.delete" => self.open_explorer_edit("delete"),
            _ => return false,
        }
        true
    }

    /// Runs the commands of the text: the document itself and the search
    /// in the files.
    fn run_a_command_of_the_text(&mut self, id: &str) -> bool {
        let pane = &self.panes[front_tab(&self.groups)];
        if pane.read_only
            && pane.document.is_none()
            && matches!(
                id,
                "editor.format"
                    | "editor.cut"
                    | "editor.paste"
                    | "editor.undo"
                    | "editor.redo"
                    | "editor.indent"
                    | "editor.outdent"
                    | "editor.toggleComment"
                    | "editor.toggleBlockComment"
                    | "editor.moveLineUp"
                    | "editor.moveLineDown"
                    | "editor.copyLineUp"
                    | "editor.copyLineDown"
                    | "editor.joinLines"
                    | "editor.sortLines"
                    | "editor.deleteLines"
                    | "editor.insertLineAbove"
                    | "editor.insertLineBelow"
                    | "editor.rename"
                    | "editor.quickFix"
                    | "editor.refactor"
                    | "editor.codeAction"
                    | "editor.action.insertSnippet"
            )
        {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("git.remote.read_only")
                    .to_owned(),
            );
            return true;
        }
        match id {
            "editor.format" => self.request_format(),
            "editor.copy" => self.copy_the_selection(),
            "editor.cut" => self.cut_the_selection(),
            "editor.paste" => self.paste_the_clipboard(),
            "editor.undo" => {
                // Undo is a command like any other: the menu of Edit, the
                // panel of the commands and the key all come to here.
                if let Err(error) = self.undo_the_last_change() {
                    self.status = Some(format!("撤销失败：{error}"));
                } else {
                    self.sync_dirty_flags();
                }
            }
            "editor.redo" => {
                if let Err(error) = self.redo_the_last_change() {
                    self.status = Some(format!("重做失败：{error}"));
                } else {
                    self.sync_dirty_flags();
                }
            }
            "editor.cursorUndo" => self.undo_the_cursor(),
            "editor.indent" => self.indent_the_lines(),
            "editor.outdent" => self.outdent_the_lines(),
            "editor.toggleComment" => self.toggle_the_comment(),
            "editor.toggleBlockComment" => self.toggle_the_block_comment(),
            "editor.moveLineUp" => self.move_the_lines(true),
            "editor.moveLineDown" => self.move_the_lines(false),
            "editor.copyLineUp" => self.copy_the_lines(true),
            "editor.copyLineDown" => self.copy_the_lines(false),
            "editor.joinLines" => self.join_the_lines(),
            "editor.sortLines" => self.sort_the_lines(),
            "editor.deleteLines" => self.delete_the_lines(),
            "editor.insertCursorAbove" => self.add_a_cursor_vertically(-1),
            "editor.insertCursorBelow" => self.add_a_cursor_vertically(1),
            // The three commands that VS Code gives the keys of the lines to.
            "editor.insertLineBelow" => self.insert_a_line_below(),
            "editor.insertLineAbove" => self.insert_a_line_above(),
            "editor.insertCursorAtEndOfEachLine" => self.add_a_cursor_at_the_end_of_every_line(),
            "editor.gotoLine" => self.open_the_box_of_the_line(),
            "editor.selectAll" => self.select_the_whole_document(),
            "editor.selectLine" => self.select_the_whole_line(),
            // The two keys of the code actions. The quick fix asks the server
            // for the small things it can do about the line under the caret,
            // the refactoring for the bigger ones that change the code
            // around it. VS Code keeps them apart, and so does this.
            "editor.quickFix" => self.request_the_quick_fix(),
            "editor.refactor" => self.request_the_refactor(),
            // The list of the snippets of the language of the file. The
            // person picks one of them, and it goes into the document.
            "editor.action.insertSnippet" => self.open_the_list_of_every_snippet(),
            "editor.openWith" => self.open_the_file_with_another_program(),
            "editor.expandSelection" => self.grow_the_selection(),
            "editor.shrinkSelection" => self.shrink_the_selection(),
            "editor.documentPreview" => self.toggle_the_document_preview(),
            "editor.explainSelection" => self.ask_about_the_selection(),
            "editor.rename" => self.open_rename_box(),
            "editor.codeAction" => self.request_code_action(),
            "editor.gotoDefinition" => self.request_navigation(NavigationRequest::Definition),
            "editor.gotoTypeDefinition" => {
                self.request_navigation(NavigationRequest::TypeDefinition)
            }
            "editor.gotoImplementation" => {
                self.request_navigation(NavigationRequest::Implementation)
            }
            "editor.findReferences" => self.request_navigation(NavigationRequest::References),
            "editor.showOutline" => self.request_the_outline(),
            "workbench.showAccessibilityView" => self.show_the_accessibility_view(),
            "editor.showHover" => self.request_hover(),
            "editor.signatureHelp" => self.request_signature_help(),
            "editor.find" => self.open_find(false),
            "editor.columnSelectDown" => {
                self.column_select(multicursor::Direction::Down);
            }
            "editor.columnSelectUp" => {
                self.column_select(multicursor::Direction::Up);
            }
            "editor.columnSelectRight" => {
                self.column_select(multicursor::Direction::Right);
            }
            "editor.columnSelectLeft" => {
                self.column_select(multicursor::Direction::Left);
            }
            "editor.addWordCursor" => {
                self.add_the_next_word();
            }
            "editor.changeAll" => {
                self.select_all_the_places_the_word_is_in();
            }
            "editor.deleteWordLeft" => {
                self.delete_the_word_on_the_left();
            }
            "editor.deleteWordRight" => {
                self.delete_the_word_on_the_right();
            }
            "editor.nextProblem" => {
                self.goto_the_next_problem();
            }
            "editor.previousProblem" => {
                self.goto_the_previous_problem();
            }
            "editor.foldAll" => self.fold_every_region(),
            "editor.unfoldAll" => self.open_every_region(),
            "editor.toggleFold" => self.toggle_the_region_at_the_caret(),
            "search.findInFiles" => self.open_search_panel(false),
            "search.replaceInFiles" => self.open_search_panel(true),
            "search.refresh" => self.refresh_search_results(),
            "search.clearResults" => self.clear_search_results(),
            "search.collapseAll" => self.collapse_all_search_results(),
            _ => return false,
        }
        true
    }

    /// Runs the commands of the repository: the changes and the branches.
    fn run_a_command_of_the_repository(&mut self, id: &str) -> bool {
        match id {
            "git.reviewChanges" => self.ask_about_the_changes(),
            "git.generateCommitMessage" => self.ask_for_the_commit_message(),
            "git.showChanges" => self.open_git_panel(),
            "git.refreshSidebar" => self.refresh_source_control_sidebar(),
            "git.stageAllSidebar" => self.stage_all_from_source_control_sidebar(),
            "git.unstageAllSidebar" => self.unstage_all_from_source_control_sidebar(),
            "git.commitSidebar" => self.open_source_control_commit_input(),
            "git.showBranches" => self.open_the_git_panel(GitView::Branches),
            "git.fetch" => self.fetch_from_the_command(),
            "git.clone" => self.ask_repository_clone(),
            "git.openRemote" => self.ask_remote_repository(),
            "git.closeRemote" => self.close_remote_repository(),
            "git.pull" => self.update_from_the_command(),
            "git.push" => self.ask_to_push_from_the_command(),
            _ => return false,
        }
        true
    }

    /// Runs the commands of the debugger.
    fn run_a_command_of_the_debugger(&mut self, id: &str) -> bool {
        match id {
            "debug.explainStop" => self.ask_about_the_debug_stop(),
            "debug.toggleBreakpoint" => self.toggle_breakpoint(),
            "debug.start" => self.start_debug_session(),
            "debug.stop" => self.stop_debug_session(),
            // The continuing on its own: the F5 key says it too, but the
            // command is there for the panel of the commands.
            "debug.continue" => self.continue_debug(),
            // The three steps of the program. The keys are the ones of the
            // table: F8 goes over the call, F11 into it, Shift+F11 out of it.
            "debug.stepOver" => self.step_debug(DebugStep::Over),
            "debug.stepInto" => self.step_debug(DebugStep::In),
            "debug.stepOut" => self.step_debug(DebugStep::Out),
            "debug.evaluate" => self.ask_for_an_expression(),
            "debug.console" => self.open_console(),
            "debug.pick" => self.open_launch_picker(),
            "debug.restart" => self.restart_the_debug_session(),
            _ => return false,
        }
        true
    }

    /// Runs the commands of the tools: the terminal, the tasks, the
    /// extensions and the agent.
    fn run_a_command_of_the_tools(&mut self, id: &str) -> bool {
        match id {
            "terminal.suggestFix" => self.ask_about_the_terminal(),
            "terminal.toggle" => self.open_terminal(),
            "terminal.close" => self.close_terminal(),
            "terminal.new" => self.new_terminal(),
            "terminal.selectProfile" => self.open_the_profile_picker(),
            "terminal.runCommand" => {
                self.panels_state.command_box = Some(CommandBox::new());
                self.status = Some("写命令，回车就跑，Esc 取消".to_owned());
            }
            "task.build" => self.start_build_task(),
            "task.run" => self.open_the_task_picker(),
            "task.test" => self.start_the_task_of_the_group(false),
            "extension.install" => self.open_the_install_extension_box(),
            "extension.uninstall" => self.open_the_uninstall_extension_box(),
            "extension.market" => {
                self.open_the_market_box();
            }
            "extension.reload" => {
                self.reload_the_extensions();
                let count = self.extensions_state.extensions.len();
                self.status = Some(format!(
                    "扩展重载了：{count} 个{}",
                    self.extension_host_note()
                ));
            }
            "agent.startTurn" => self.focus_agent_input(),
            "agent.showHistory" => self.show_the_agent_history(),
            "agent.showConversations" => self.show_agent_conversations(),
            "agent.newConversation" => {
                self.new_agent_conversation("新对话");
            }
            "agent.nextConversation" => {
                self.select_next_agent_conversation();
            }
            "agent.renameConversation" => {
                self.rename_active_agent_conversation_from_input();
            }
            "agent.deleteConversation" => {
                self.delete_active_agent_conversation();
            }
            "agent.cycleMode" => {
                let mode = self.cycle_agent_mode();
                self.status = Some(format!("AI 模式：{}", mode.label()));
            }
            "agent.regenerate" => {
                self.regenerate_last_agent_answer();
            }
            "agent.copyAnswer" => {
                self.copy_last_agent_answer();
            }
            _ => return false,
        }
        true
    }

    /// Handles the keys of the box that asks for a command.
    ///
    /// The box is opened by the command `terminal.runCommand` — the key it
    /// had, Ctrl+Shift+U, belongs to the panel of the output now, the way it
    /// does in VS Code. While it is open it takes every key: a command that is
    /// typed into the document is not a command.
    pub(crate) fn handle_command_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut box_) = self.panels_state.command_box.take() else {
            // The box is not open: the command route opens it.
            return false;
        };

        // Whether the box stays open.
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("取消了命令".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::Enter) => {
                keep = false;
                self.run_command(box_.text());
            }
            Key::Named(NamedKey::ArrowUp) => {
                if let Some(previous) = box_.previous(&self.search_state.command_history) {
                    box_.set_text(&previous);
                }
            }
            Key::Named(NamedKey::ArrowDown) => {
                if let Some(next) = box_.next(&self.search_state.command_history) {
                    box_.set_text(&next);
                }
            }
            _ => {
                box_.handle_key(key, text, self.modifiers.control_key());
            }
        }
        if keep {
            self.panels_state.command_box = Some(box_);
        }
        true
    }

    /// Runs the command that was written.
    ///
    /// The command runs in the folder of the project the open file belongs
    /// to, and its output goes into the panel of the task.
    pub(crate) fn run_command(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            self.status = Some("命令不能是空的".to_owned());
            return;
        }
        let (program, args) = match task::split_command(line) {
            Ok(parts) => parts,
            Err(error) => {
                self.status = Some(format!("命令写错了：{error}"));
                return;
            }
        };
        // The command joins the history, whether it worked or not: what was
        // typed is what is worth repeating.
        self.search_state.command_history.push(line.to_owned());
        if self.search_state.command_history.len() > 50 {
            self.search_state.command_history.remove(0);
        }
        let Some(path) = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            self.status = Some("这个文件不属于任何工程，不知道在哪儿跑这个命令".to_owned());
            return;
        };
        if let Some(task) = self.tasks_state.task.as_ref()
            && task.is_running()
        {
            self.status = Some("已经有任务在跑了".to_owned());
            return;
        }

        let root = lsp::workspace_root(&path);
        let title = format!("{program} {}", args.join(" "));
        // The secrets of the person are given to the task: a build that needs
        // a token reads it from the environment instead of from a file that
        // git can see.
        let environment = self.settings_state.secrets.environment();
        match Task::start_with_environment(&program, &args, &root, &environment) {
            Ok(mut task) => {
                if let Some(wake) = self.background_wake() {
                    task.set_wake(wake);
                }
                self.tasks_state.task = Some(task);
                self.tasks_state.task_output = TaskOutput::default();
                self.tasks_state.task_title = title.clone();
                self.tasks_state.task_panel = true;
                self.select_bottom_tab(BottomTab::Output);
                self.status = Some(format!("正在跑：{title}"));
            }
            Err(error) => {
                tracing::warn!("could not start the task: {error}");
                self.status = Some(format!("命令起不来：{error}"));
            }
        }
    }
}
