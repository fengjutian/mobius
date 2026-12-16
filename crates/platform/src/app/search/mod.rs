// The search behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    pub(crate) fn refresh_search_results(&mut self) {
        if let Some(search) = self.search_state.search.as_mut() {
            search.start_search();
        } else {
            self.open_search_panel(false);
        }
    }

    pub(crate) fn clear_search_results(&mut self) {
        if let Some(search) = self.search_state.search.as_mut() {
            search.clear_results();
        }
        self.search_state.search_hits.clear();
        self.search_state.collapsed_search_files.clear();
    }

    pub(crate) fn collapse_all_search_results(&mut self) {
        self.search_state.collapsed_search_files = self
            .search_state
            .search_hits
            .iter()
            .map(|hit| hit.path.clone())
            .collect();
    }

    pub(crate) fn receive_navigation_answer(
        &mut self,
        query: mobius_lsp::PlaceQuery,
        answer: Result<Vec<mobius_lsp::protocol::Location>, mobius_lsp::LspError>,
    ) {
        let Some(request) = self.language_state.navigation_request.take() else {
            return;
        };
        // The answer carries the question it answers. An answer to another
        // question is about another place, and it is left alone.
        if request.query() != query {
            return;
        }
        let locations = match answer {
            Ok(locations) => locations,
            Err(error) => {
                self.status = Some(format!("语言服务器没有回答：{error}"));
                return;
            }
        };
        if locations.is_empty() {
            self.status = Some(match request {
                NavigationRequest::Definition => "没有找到定义".to_owned(),
                NavigationRequest::TypeDefinition => "没有找到类型定义".to_owned(),
                NavigationRequest::Implementation => "没有找到实现".to_owned(),
                NavigationRequest::References => "没有找到引用".to_owned(),
            });
            return;
        }
        if request != NavigationRequest::References {
            let location = &locations[0];
            if let Some(path) = mobius_lsp::protocol::uri_to_path(&location.uri) {
                self.jump_to_place(
                    NavigationPlace {
                        path: path.clone(),
                        line: location.range.start.line as usize + 1,
                    },
                    true,
                );
                self.status = Some(format!("{}：{}", request.arrived(), path.display()));
            }
            return;
        }
        self.search_state.search_hits = locations
            .into_iter()
            .filter_map(|location| {
                Some(mobius_workspace::search::SearchHit {
                    path: mobius_lsp::protocol::uri_to_path(&location.uri)?,
                    line: location.range.start.line as usize + 1,
                    text: "引用".to_owned(),
                    end_line: None,
                    score: None,
                })
            })
            .collect();
        self.layout_state
            .sidebar
            .show(Section::Builtin(Activity::Search));
        self.status = Some(format!(
            "找到 {} 处引用",
            self.search_state.search_hits.len()
        ));
    }

    /// Opens the find bar when the user asks for it.
    ///
    /// Ctrl+H finds and replaces in the file that is open. Ctrl+F is the
    /// key of a command, and the command route opens the bar.
    pub(crate) fn handle_find_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        if !self.modifiers.control_key() {
            return false;
        }
        let Key::Character(character) = key else {
            return false;
        };
        let letter = character
            .as_ref()
            .chars()
            .next()
            .map(|letter| letter.to_ascii_lowercase());
        match letter {
            Some('h') => {
                self.open_find(true);
                true
            }
            _ => false,
        }
    }

    /// Gives a key to the find bar while it is open.
    ///
    /// Returns `true` when the key belonged to the find bar. The bar is taken
    /// out of the application while it is handled, so that it can be closed.
    pub(crate) fn handle_find_bar_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut find) = self.find.take() else {
            return false;
        };

        let mut handled = true;
        // Whether the bar stays open.
        let mut keep = true;
        // Alt+C turns the case sensitivity on and off, Alt+W the whole word
        // rule and Alt+R the regular expression.
        //
        // The key may have no name on a layout with a Chinese input method,
        // so the letter is taken from the virtual key code. Nothing else is
        // written into the bar while Alt is held.
        if self.modifiers.alt_key()
            && let Some(letter) = key_letter(key)
        {
            let editor = &self.panes[front_tab(&self.groups)].editor;
            if letter.eq_ignore_ascii_case(&'c') {
                find.toggle_case_sensitive(editor);
            } else if letter.eq_ignore_ascii_case(&'w') {
                find.toggle_whole_word(editor);
            } else if letter.eq_ignore_ascii_case(&'r') {
                find.toggle_regex(editor);
            }
            let count = find.match_count();
            self.status = Some(format!("{count} 处匹配"));
            if keep {
                self.find = Some(find);
            }
            return true;
        }
        match key {
            Key::Named(NamedKey::Escape) => {
                // The bar closes and the editor takes the keyboard back.
                keep = false;
            }
            Key::Named(NamedKey::Enter) => {
                if self.modifiers.control_key() && self.modifiers.alt_key() {
                    let count = find.replace_all(&mut self.panes[front_tab(&self.groups)].editor);
                    self.status = Some(format!("替换了 {count} 处"));
                } else if self.modifiers.alt_key() {
                    let count =
                        find.select_all_matches(&mut self.panes[front_tab(&self.groups)].editor);
                    self.status = Some(format!("选中了 {count} 处"));
                } else if self.modifiers.shift_key() {
                    find.previous_match();
                } else if find.field() == FindField::Replacement {
                    // The person is writing the text that replaces what was
                    // found: enter replaces the match that is current. The
                    // search runs again afterwards, so the bar is already at
                    // the next match.
                    if find.replace_current(&mut self.panes[front_tab(&self.groups)].editor) {
                        self.status = Some("替换了一处".to_owned());
                    } else {
                        self.status = Some("没有可替换的地方".to_owned());
                    }
                } else {
                    find.next_match();
                }
            }
            Key::Named(NamedKey::Tab) => find.toggle_field(),
            Key::Named(NamedKey::Backspace) => {
                find.backspace(
                    &self.panes[front_tab(&self.groups)].editor,
                    self.modifiers.control_key(),
                )
            }
            Key::Named(NamedKey::Delete) => find.delete(
                &self.panes[front_tab(&self.groups)].editor,
                self.modifiers.control_key(),
            ),
            Key::Named(NamedKey::ArrowLeft) => find.edit(
                &self.panes[front_tab(&self.groups)].editor,
                mobius_ui::action::Direction::Left,
                self.modifiers.shift_key(),
                self.modifiers.control_key(),
            ),
            Key::Named(NamedKey::ArrowRight) => find.edit(
                &self.panes[front_tab(&self.groups)].editor,
                mobius_ui::action::Direction::Right,
                self.modifiers.shift_key(),
                self.modifiers.control_key(),
            ),
            Key::Named(NamedKey::Home) => find.edit(
                &self.panes[front_tab(&self.groups)].editor,
                mobius_ui::action::Direction::Start,
                self.modifiers.shift_key(),
                false,
            ),
            Key::Named(NamedKey::End) => find.edit(
                &self.panes[front_tab(&self.groups)].editor,
                mobius_ui::action::Direction::End,
                self.modifiers.shift_key(),
                false,
            ),
            Key::Named(NamedKey::Space) => {
                find.type_text(&self.panes[front_tab(&self.groups)].editor, " ")
            }
            Key::Character(letter) if self.modifiers.control_key() => {
                // The paste of the clipboard: the text goes into the field
                // the person is writing into, and not into the document
                // behind the bar.
                if letter.as_ref().eq_ignore_ascii_case("v") {
                    self.paste_into_the_find_bar(&mut find);
                } else if letter.as_ref().eq_ignore_ascii_case("a") {
                    find.select_all();
                } else {
                    handled = false;
                }
            }
            Key::Character(character) if !self.modifiers.control_key() => {
                let character = character.as_ref();
                if character.chars().any(char::is_control) {
                    // The key did not produce text of its own; the text of
                    // the event is what the user typed.
                    if let Some(typed) = text.filter(|typed| !typed.chars().any(char::is_control)) {
                        find.type_text(&self.panes[front_tab(&self.groups)].editor, typed);
                    } else {
                        handled = false;
                    }
                } else {
                    find.type_text(&self.panes[front_tab(&self.groups)].editor, character);
                }
            }
            _ => {
                handled = false;
            }
        }
        if keep {
            self.find = Some(find);
        } else {
            self.restore_focus_from_control();
        }
        handled
    }

    /// Whether the key asks for the text of the clipboard to be pasted.
    ///
    /// The letter is taken from the virtual key code as well: a machine with
    /// a Chinese input method does not name the keys that are pressed with
    /// Ctrl, so the key arrives without a name.
    pub(crate) fn the_key_is_the_paste_of_the_clipboard<T: AsRef<str>>(
        &self,
        key: &Key<T>,
    ) -> bool {
        self.modifiers.control_key()
            && !self.modifiers.alt_key()
            && !self.modifiers.shift_key()
            && key_letter(key).is_some_and(|letter| letter.eq_ignore_ascii_case(&'v'))
    }

    /// Whether the find bar takes the key before the commands of the editor.
    ///
    /// The paste of the clipboard is a command of the editor, and the command
    /// would put the text into the document behind the bar. The bar has the
    /// keyboard while it is open, so it is asked first.
    ///
    /// A panel that is open is asked before the bar: the panel is on top of
    /// the window, and the bar is behind it.
    pub(crate) fn the_find_bar_takes_the_key_first<T: AsRef<str>>(&self, key: &Key<T>) -> bool {
        self.find.is_some()
            && !self.a_modal_is_open()
            && self.the_key_is_the_paste_of_the_clipboard(key)
    }

    /// Puts the text of the clipboard into the field of the find bar.
    ///
    /// The text goes into the field the person is writing into: the document
    /// behind the bar is not what they meant.
    fn paste_into_the_find_bar(&mut self, find: &mut FindBar) {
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
        // Windows writes the line breaks of the clipboard the way Windows
        // writes them; the text of the query uses one line break.
        let text = text.replace("\r\n", "\n");
        find.type_text(&self.panes[front_tab(&self.groups)].editor, &text);
        self.status = Some(format!("粘贴了 {} 个字", text.chars().count()));
    }

    /// Opens the find bar and searches for what the editor has selected.
    pub(crate) fn open_find(&mut self, replacing: bool) {
        let was_open = self.find.is_some();
        let replacing = replacing && !self.the_front_file_is_read_only();
        let mut find = self.find.take().unwrap_or_default();
        find.open(&mut self.panes[front_tab(&self.groups)].editor, replacing);
        if !was_open {
            self.focus_control(ui_runtime::focus_id::FIND_INPUT);
        }
        self.find = Some(find);
    }

    /// Turns one of the rules of the search on and off.
    ///
    /// The rules are the same ones the search panel of the side bar has, so
    /// that the two ways of finding text in a project do not disagree about
    /// what a match is.
    pub(crate) fn toggle_the_rule_of_the_search(&mut self, rule: FindRule) {
        let Some(mut find) = self.find.take() else {
            return;
        };
        let editor = &self.panes[front_tab(&self.groups)].editor;
        match rule {
            FindRule::Case => find.toggle_case_sensitive(editor),
            FindRule::WholeWord => find.toggle_whole_word(editor),
            FindRule::Regex => find.toggle_regex(editor),
        }
        self.status = Some(format!("{} 处匹配", find.match_count()));
        self.find = Some(find);
    }

    /// Opens the find bar and searches for the given text.
    ///
    /// This is what the editor does when it is started with a search, so the
    /// find bar can be looked at without a keyboard.
    pub fn open_find_with(&mut self, query: &str) {
        let was_open = self.find.is_some();
        let mut find = self.find.take().unwrap_or_default();
        find.open(&mut self.panes[front_tab(&self.groups)].editor, false);
        find.type_text(&self.panes[front_tab(&self.groups)].editor, query);
        if !was_open {
            self.focus_control(ui_runtime::focus_id::FIND_INPUT);
        }
        self.find = Some(find);
    }

    /// Handles the keys of the panel that lists the commands.
    ///
    /// Ctrl+Shift+P opens it, the way VS Code opens its own. While the panel
    /// is open it takes every key: a command that is typed into the document
    /// is not a command.
    pub(crate) fn handle_palette_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut palette) = self.search_state.palette.take() else {
            // The panel is not open: Ctrl+Shift+P opens it.
            // A panel that takes every key does not open over another one.
            if self.a_modal_is_open() {
                return false;
            }
            if !(self.modifiers.control_key() && self.modifiers.shift_key()) {
                return false;
            }
            let Some(letter) = key_letter(key) else {
                return false;
            };
            if !letter.eq_ignore_ascii_case(&'p') {
                return false;
            }
            self.open_palette();
            return true;
        };

        let command = palette.handle_key(key, text, self.modifiers.control_key());
        match command {
            PaletteCommand::None => {}
            PaletteCommand::Close => {
                self.ui
                    .overlays
                    .close(&ui_runtime::UiOverlayId::COMMAND_PALETTE);
                self.restore_focus_from_control();
                self.status = Some("关掉了命令面板".to_owned());
                return true;
            }
            PaletteCommand::Run(id) => {
                self.ui
                    .overlays
                    .close(&ui_runtime::UiOverlayId::COMMAND_PALETTE);
                self.restore_focus_from_control();
                // The panel goes away when the command runs: the command may
                // open a panel of its own.
                self.dispatch_action(
                    app_action::Action::command(id),
                    app_action::DispatchContext::new(app_action::DispatchSource::CommandPalette),
                );
                return true;
            }
        }
        self.search_state.palette = Some(palette);
        true
    }

    /// Handles the keys of the panel that finds text in the files.
    ///
    /// Ctrl+Shift+F opens the panel. While the panel is open it takes every
    /// key: a word that is typed into the document behind it is not a word
    /// the person is looking for.
    pub(crate) fn handle_search_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        if self.search_state.replace_review.is_some() {
            return self.handle_replace_review(key);
        }
        let Some(mut panel) = self.search_state.search.take() else {
            // The panel is not open: Ctrl+Shift+F opens it, and Ctrl+Shift+H
            // opens it to replace as well as to find.
            // A panel that takes every key does not open over another one.
            if self.a_modal_is_open() {
                return false;
            }
            if !(self.modifiers.control_key() && self.modifiers.shift_key()) {
                return false;
            }
            let Some(letter) = key_letter(key) else {
                return false;
            };
            if letter.eq_ignore_ascii_case(&'f') {
                self.open_search_panel(false);
                return true;
            }
            if letter.eq_ignore_ascii_case(&'h') {
                self.open_search_panel(true);
                return true;
            }
            return false;
        };

        if matches!(key, Key::Named(NamedKey::Enter)) && panel.has_no_roots() {
            let roots = self.the_roots_to_search();
            if roots.is_empty() {
                self.status = Some(
                    self.settings_state
                        .translator
                        .t("panel.sidebar.open_search")
                        .to_owned(),
                );
                self.search_state.search = Some(panel);
                return true;
            }
            panel.set_initial_roots(roots);
        }
        match panel.handle_key(
            key,
            text,
            self.modifiers.control_key(),
            self.modifiers.alt_key(),
        ) {
            SearchCommand::None => {}
            SearchCommand::Close => {
                self.status = Some("关掉了查找面板".to_owned());
                // The panel goes away and is not put back.
                return true;
            }
            SearchCommand::Open(hit) => {
                let root = panel.root_of(&hit.path).map(Path::to_path_buf);
                self.open_search_hit(&hit, root.as_deref());
                return true;
            }
            SearchCommand::ReplaceAll {
                needle,
                replacement,
            } => {
                if panel.is_semantic() {
                    // There is nothing to replace: a search by meaning finds
                    // blocks that read like what was asked for, and they are
                    // not the text that was written.
                    self.status = Some("按意思找出来的结果不能直接替换".to_owned());
                    self.search_state.search = Some(panel);
                    return true;
                }
                self.begin_replace_review(&panel, &needle, &replacement);
                self.search_state.search = Some(panel);
                return true;
            }
        }
        // The text that was in the box is kept: the person who searches
        // twice does not have to type the same word twice.
        self.search_state.search_needle = panel.needle().to_owned();
        // The kinds of file may have taken some of the places out of the
        // list: the side bar shows the places that are shown.
        if panel.has_searched() {
            self.search_state.search_hits = panel.hits().to_vec();
        }
        self.search_state.search = Some(panel);
        true
    }

    /// Opens the panel that finds text in the files of the project.
    ///
    /// The files that are searched are the ones of the project the open file
    /// belongs to: the folder that holds the manifest of the project. A
    /// workspace that is open names more than one folder, and the search looks
    /// in all of them.
    ///
    /// With `replacing` the panel has a box for the text that takes the
    /// place of what is found: it replaces as well as it finds.
    pub(crate) fn search_caret_visible(&self) -> bool {
        self.window_focused
            && self.layout_state.sidebar.selected() == Some(&Section::Builtin(Activity::Search))
            && self.the_modal() == crate::app_modal::Modal::Search
            && self
                .search_state
                .search
                .as_ref()
                .is_some_and(|panel| panel.focus() != search::SearchFocus::Results)
            && self.caret_blink_epoch.elapsed().as_millis() % 1000 < 500
    }

    pub(crate) fn open_search_panel(&mut self, replacing: bool) {
        self.caret_blink_epoch = std::time::Instant::now();
        let roots = self.the_roots_to_search();
        self.layout_state
            .sidebar
            .show(Section::Builtin(Activity::Search));
        let needs_folder = roots.is_empty();
        let needle = self.search_state.search_needle.clone();
        // A workspace that names more than one folder is searched in all of
        // them, and the person is told so.
        let where_ = if roots.len() > 1 {
            format!("在 {} 个文件夹里找：", roots.len())
        } else {
            String::new()
        };
        self.take_the_keyboard_from_the_terminal();
        self.agent_state.agent_input_focused = false;
        let mut panel = if replacing {
            SearchPanel::with_replace(roots, &needle)
        } else {
            SearchPanel::new(roots, &needle)
        };
        // The index of the files is shared with the window: a search that is
        // started again reads the files that changed and leaves the rest
        // alone.
        panel.share_the_index(Arc::clone(&self.search_state.search_index));
        // The index in vectors is shared for the same reason, and it is made
        // in the background: it takes a vector for every block of every file
        // of the project.
        panel.share_the_semantic_index(self.search_state.semantic_index.clone());
        // The door of the device: the index is background work, and it asks
        // the scheduler before it reads another file.
        panel.set_gate(self.gpu_gate.clone());
        if let Some(wake) = self.background_wake() {
            panel.set_wake(wake);
        }
        // Where the model of the vectors is: the endpoints of the person come
        // first.
        panel.set_the_configured_endpoints(ai_endpoints::the_configured_endpoints(
            &self.settings_state.user_settings,
        ));
        self.search_state.search = Some(panel);
        self.start_the_semantic_index();
        self.status = Some(if needs_folder {
            self.settings_state
                .translator
                .t("panel.sidebar.open_search")
                .to_owned()
        } else if replacing {
            format!("{where_}写要找的文字，回车开始找；Tab 换到替换那一栏")
        } else {
            format!("{where_}写要找的文字，回车开始找")
        });
    }

    /// Handles the keys of the panel that lists the symbols.
    ///
    /// Ctrl+T opens the panel. While the panel is open it takes every
    /// key: nothing may happen behind it that the user cannot see.
    pub(crate) fn handle_symbol_panel_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut panel) = self.search_state.symbol_panel.take() else {
            // The panel is not open: Ctrl+T opens it.
            // A panel that takes every key does not open over another one.
            if self.a_modal_is_open() {
                return false;
            }
            // Only the bare Ctrl+T opens the panel: Ctrl+Shift+T brings back
            // a tab that was closed, and that key must not be caught here.
            if !self.modifiers.control_key()
                || self.modifiers.shift_key()
                || self.modifiers.alt_key()
            {
                return false;
            }
            let Some(letter) = key_letter(key) else {
                return false;
            };
            if letter.eq_ignore_ascii_case(&'t') {
                self.open_symbol_panel();
                return true;
            }
            return false;
        };

        match panel.handle_key(key, text, self.modifiers.control_key()) {
            SymbolCommand::None => {}
            SymbolCommand::Close => {
                self.status = Some("关掉了符号面板".to_owned());
                // The panel goes away and is not put back.
                return true;
            }
            SymbolCommand::Open(entry) => {
                let place = panel.place_of(&entry);
                self.open_symbol_entry(&entry, &place);
                return true;
            }
        }
        // The panel says how many symbols there are and how many of them
        // pass the filter: that is what the person is looking at.
        self.status = Some(panel.status().to_owned());
        // When the server is the one that looks for the symbols, the name
        // that was typed is the question it is asked.
        if panel.asks_the_server() {
            let query = panel.text().trim().to_owned();
            if !query.is_empty() {
                self.request_the_workspace_symbols(&query);
            }
        }
        self.search_state.symbol_panel = Some(panel);
        true
    }

    /// Opens the panel that lists the symbols of the project.
    ///
    /// The folders that are looked in are the ones the search looks in: the
    /// folders of the workspace that is open, or the folder of the open file.
    pub(crate) fn open_symbol_panel(&mut self) {
        let roots = self.the_roots_to_search();
        if roots.is_empty() {
            self.status = Some("没有打开的文件，不知道在哪儿找".to_owned());
            return;
        }
        let where_ = if roots.len() > 1 {
            format!("在 {} 个文件夹里找：", roots.len())
        } else {
            String::new()
        };
        self.take_the_keyboard_from_the_terminal();
        // The server may know the symbols of the project better than the
        // index does: it knows what the code says, not only what it looks
        // like.
        let from_the_server = self
            .language_state
            .server
            .as_ref()
            .is_some_and(|server| server.supports_workspace_symbols());
        let wake = self.background_wake();
        self.search_state.symbol_panel = Some(if from_the_server {
            match wake.clone() {
                Some(wake) => SymbolPanel::from_the_server_with_wake(roots.clone(), wake),
                None => SymbolPanel::from_the_server(roots.clone()),
            }
        } else if let Some(index) = self.search_state.symbol_index.take() {
            // The index of the last look is still there: it is refreshed
            // instead of being built again, and only the files that changed
            // are read.
            match wake.clone() {
                Some(wake) => SymbolPanel::with_index_and_wake(roots, index, wake),
                None => SymbolPanel::with_index(roots, index),
            }
        } else {
            match wake {
                Some(wake) => SymbolPanel::new_with_wake(roots, wake),
                None => SymbolPanel::new(roots),
            }
        });
        self.status = Some(format!(
            "{where_}写要找的符号的名字，↑↓ 挑一个，回车打开；{}",
            symbol_panel::HINT
        ));
    }

    pub(crate) fn handle_quick_open_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut panel) = self.search_state.quick_open.take() else {
            return false;
        };
        let was = panel.mode();
        let outcome = panel.handle(key, text, self.modifiers.control_key());
        match outcome {
            QuickOpenCommand::None => {
                // The `:` in the box asks for a line of the file that is open.
                // The lines are read here: the picker knows nothing about the
                // file, only about the numbers.
                if panel.mode() == quick_open::Mode::Line && !panel.has_the_lines() {
                    panel.set_the_lines(self.the_lines_of_the_open_file());
                }
                if panel.mode() == quick_open::Mode::Symbols && panel.mode() != was {
                    let pane = &self.panes[front_tab(&self.groups)];
                    if let Some(document) = &pane.document {
                        panel.set_symbols(outline_entries(document.path(), &pane.symbols));
                        self.request_the_symbols_for_the_crumbs();
                    }
                }
                // The first character of the box says what the list shows, and
                // the person is told what to write in it.
                if panel.mode() != was {
                    self.status = Some(match panel.mode() {
                        quick_open::Mode::Commands => "写下命令的名字，回车就跑".to_owned(),
                        quick_open::Mode::Line => "写下行的号，回车就跳过去".to_owned(),
                        quick_open::Mode::Files => "输入文件名过滤，回车就打开".to_owned(),
                        quick_open::Mode::Symbols => "输入符号名称，回车跳到所在行".to_owned(),
                    });
                }
                self.search_state.quick_open = Some(panel);
            }
            QuickOpenCommand::Close => {
                self.restore_focus_from_control();
                self.status = Some("快速打开已关闭".to_owned());
            }
            QuickOpenCommand::Open(path) => {
                self.restore_focus_from_control();
                self.open_file(&path);
                self.status = Some(format!("已打开 {}", path.display()));
            }
            QuickOpenCommand::Run(id) => {
                self.restore_focus_from_control();
                // The picker goes away when the command runs: the command may
                // open a panel of its own.
                self.dispatch_action(
                    app_action::Action::command(id),
                    app_action::DispatchContext::new(app_action::DispatchSource::QuickOpen),
                );
                return true;
            }
            QuickOpenCommand::GoTo { line, column } => {
                self.restore_focus_from_control();
                self.go_to_the_line(line, column);
            }
        }
        true
    }

    /// Handles a click while the picker of the files is open.
    ///
    /// The picker is over the document: a click on a row opens that file, and
    /// a click anywhere else closes the picker. Either way the click is eaten,
    /// so a click that missed a row does not move the caret in the text that
    /// happens to be under the picker.
    pub(crate) fn press_quick_open(&mut self, cursor: Point, size: Size) {
        let Some(panel) = self.search_state.quick_open.take() else {
            return;
        };
        let viewport = Rect::new(0.0, 0.0, size.width, size.height);
        let layout = self.window_layout(size);
        let body = layout
            .columns
            .get(self.groups.active())
            .map(|column| column.body)
            .unwrap_or(viewport);
        if let Some(row) = quick_open::row_at(viewport, body, &panel, cursor) {
            match panel.command_at(row) {
                QuickOpenCommand::Open(path) => {
                    self.restore_focus_from_control();
                    self.open_file(&path);
                    self.status = Some(format!("已打开 {}", path.display()));
                    return;
                }
                QuickOpenCommand::Run(id) => {
                    self.restore_focus_from_control();
                    self.dispatch_action(
                        app_action::Action::command(id),
                        app_action::DispatchContext::new(app_action::DispatchSource::QuickOpen),
                    );
                    return;
                }
                QuickOpenCommand::GoTo { line, column } => {
                    self.restore_focus_from_control();
                    self.go_to_the_line(line, column);
                    return;
                }
                QuickOpenCommand::None | QuickOpenCommand::Close => {}
            }
        }
        if quick_open::contains(viewport, body, &panel, cursor) {
            // The box itself was clicked: it is not the document.
            self.search_state.quick_open = Some(panel);
        } else {
            self.restore_focus_from_control();
            self.status = Some("快速打开已关闭".to_owned());
        }
    }

    /// Collects the index of the symbols, if it has come.
    ///
    /// The index is built on a thread of its own, so the window has to wake
    /// up to hear what it found.
    pub(crate) fn pump_symbol_panel(&mut self) -> bool {
        let Some(panel) = self.search_state.symbol_panel.as_mut() else {
            return false;
        };
        let arrived = panel.pump();
        if arrived {
            // The index is cloned before the panel is let go: keeping it
            // needs the whole application, and the panel is still borrowed.
            let status = panel.status().to_owned();
            let index = panel.index().clone();
            self.status = Some(status);
            // The index is kept and written down: the next look for symbols
            // reads only the files that changed, and the next start of the
            // editor does not begin from nothing.
            self.remember_the_symbol_index(index);
        }
        arrived
    }

    /// Keeps the index of the symbols and writes it down.
    ///
    /// The index is worth more than one look: the files that did not change
    /// are not read again. A file that cannot be written is not a reason to
    /// lose the index: it stays in the memory until the editor is closed.
    pub(crate) fn remember_the_symbol_index(&mut self, index: SymbolIndex) {
        if let Some(path) = self.the_path_of_the_symbol_index()
            && let Err(error) = index.save_to(&path)
        {
            self.status = Some(format!("符号索引没有写下来：{error}"));
        }
        self.search_state.symbol_index = Some(index);
    }

    /// The file the index of the symbols is written to.
    ///
    /// It is in the folder of the cache of the project it belongs to: every
    /// project has a cache of its own, so opening another project does not
    /// throw this one away.
    pub(crate) fn the_path_of_the_symbol_index(&self) -> Option<PathBuf> {
        let settings = self.settings_state.settings_path.as_ref()?;
        let roots = self.the_roots_to_search();
        let folder = mobius_workspace::cache::the_folder_of(settings, &roots)?;
        Some(folder.join(mobius_workspace::index::THE_FILE))
    }

    /// Replaces everything that was found with something else.
    ///
    /// The files that are open in the editor change in their buffers, as one
    /// transaction each: the undo takes them back. The files that are not
    /// open go to disk, and the undo does not take them back — the same
    /// trade-off the renaming of the language server makes.
    ///
    /// The places are found again in the text as it is now: a file that
    /// changed since the search is left alone, rather than changed in the
    /// wrong place.
    ///
    /// Returns how many files were changed, how many places were replaced,
    /// and how many files were left alone.
    pub(crate) fn begin_replace_review(
        &mut self,
        panel: &SearchPanel,
        needle: &str,
        replacement: &str,
    ) {
        let mut seen = std::collections::HashSet::new();
        let mut files = Vec::new();
        let mut skipped = 0;
        let mut review_bytes = 0;
        let mut review_edits = 0;
        for hit in panel.hits() {
            if !seen.insert(&hit.path) {
                continue;
            }
            let original = if let Some(index) = self.open_pane_for_search_path(&hit.path) {
                self.panes[index].editor.text()
            } else if let Ok(document) = self.workspace.open(&hit.path) {
                document.saved_text().to_owned()
            } else {
                skipped += 1;
                continue;
            };
            match mobius_workspace::search::replacement_edits(
                &original,
                needle,
                replacement,
                panel.is_case_sensitive(),
                panel.is_whole_word(),
                panel.is_regex(),
            ) {
                Ok(mut edits) => {
                    edits.retain(|(range, replacement)| &original[range.clone()] != replacement);
                    if !edits.is_empty() {
                        let bytes = original.len()
                            + edits
                                .iter()
                                .map(|(_, replacement)| replacement.len())
                                .sum::<usize>();
                        if review_bytes + bytes > 64 * 1024 * 1024
                            || review_edits + edits.len() > 20_000
                        {
                            skipped += 1;
                            continue;
                        }
                        review_bytes += bytes;
                        review_edits += edits.len();
                        files.push(ReplaceFileReview {
                            path: hit.path.clone(),
                            original,
                            edits,
                            accepted: Vec::new(),
                        });
                    }
                }
                Err(error) => {
                    self.note(&format!("无法预览 {}：{error}", hit.path.display()));
                    skipped += 1;
                }
            }
        }
        if files.is_empty() {
            self.status = Some(format!("没有可替换的内容，跳过 {skipped} 个文件"));
        } else {
            self.search_state.replace_review = Some(ReplaceReview {
                files,
                file: 0,
                edit: 0,
                skipped,
            });
        }
    }

    pub(crate) fn handle_replace_review<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        let Some(mut review) = self.search_state.replace_review.take() else {
            return false;
        };
        if matches!(key, Key::Named(NamedKey::Escape)) {
            self.status = Some("已取消替换，没有写入文件".to_owned());
            return true;
        }
        let confirm = matches!(key, Key::Named(NamedKey::Enter));
        let skip = matches!(key, Key::Named(NamedKey::ArrowRight));
        if review.file == review.files.len() && confirm {
            self.apply_replace_review(review);
            return true;
        }
        if review.file < review.files.len() && (confirm || skip) {
            let file = &mut review.files[review.file];
            if confirm {
                file.accepted.push(review.edit);
            }
            review.edit += 1;
            if review.edit == file.edits.len() {
                review.file += 1;
                review.edit = 0;
            }
        }
        self.search_state.replace_review = Some(review);
        true
    }

    pub(crate) fn apply_replace_review(&mut self, review: ReplaceReview) {
        let (mut applied, mut skipped) = (0, review.skipped);
        let mut entries: Vec<workspace_undo::DocumentUndo> = Vec::new();
        for file in review
            .files
            .into_iter()
            .filter(|file| !file.accepted.is_empty())
        {
            let changes: Vec<_> = file
                .accepted
                .iter()
                .map(|index| {
                    let (range, replacement) = &file.edits[*index];
                    (
                        TextOffset(range.start)..TextOffset(range.end),
                        replacement.clone(),
                    )
                })
                .collect();
            match self.apply_one_bulk_edit(&file.path, &file.original, changes) {
                Ok(Some(entry)) => {
                    applied += file.accepted.len();
                    entries.push(entry);
                }
                Ok(None) => skipped += 1,
                Err(error) => {
                    skipped += 1;
                    self.note(&format!("未替换 {}：{error}", file.path.display()));
                }
            }
        }
        self.sync_dirty_flags();
        for index in 0..self.panes.len() {
            self.tell_server_about_the_change_of(index);
        }
        if let Some(search) = self.search_state.search.as_mut() {
            search.start_search();
        }
        if entries.is_empty() {
            self.status = Some(format!(
                "已替换 {applied} 处，跳过 {skipped} 个无法写入或已变化的文件"
            ));
            return;
        }
        // The files are one change of the workspace: they go into the undo
        // stack of the workspace as one step, so that one Ctrl+Z takes
        // every one of them back.
        let mark = self.the_mark_of_the_open_documents();
        let files = entries.len();
        self.workspace_undo
            .push(workspace_undo::UndoGroup::with_mark(entries, Some(mark)));
        self.status = Some(format!(
            "已替换 {applied} 处，涉及 {files} 个文件（跳过 {skipped} 个），按 Ctrl+Z 可以全部退回"
        ));
    }

    pub(crate) fn open_pane_for_search_path(&self, path: &Path) -> Option<usize> {
        let canonical = path.canonicalize().ok();
        self.panes.iter().position(|pane| {
            pane.document.as_ref().is_some_and(|document| {
                document.path() == path
                    || canonical.as_ref().is_some_and(|absolute| {
                        document
                            .path()
                            .canonicalize()
                            .is_ok_and(|opened| &opened == absolute)
                    })
            })
        })
    }

    /// Collects the answer of the search, if it has come.
    ///
    /// The search runs on a thread of its own, so the window has to wake up
    /// to hear what it found.
    pub(crate) fn pump_search(&mut self) -> bool {
        let mut changed = false;
        // What happened to the index of the meaning is said out loud: an
        // index that could not be written down is an index the next run of
        // the editor has to make again.
        if let Some(problem) = self.search_state.semantic_index.take_the_problem() {
            self.status = Some(problem);
            changed = true;
        }
        // The facts of the work of the index are written down: the kind of
        // work, where it went, how many tokens it was, how long it took
        // ([ADR-0013] §6).
        for work in self.search_state.semantic_index.take_the_works() {
            self.settings_state
                .telemetry
                .record(work.to_event("ai.embedding"));
        }
        let Some(panel) = self.search_state.search.as_mut() else {
            return changed;
        };
        let arrived = panel.pump();
        if arrived {
            // The places that were found are kept: the panel of the search
            // can be closed, and the side bar still shows what was found.
            self.search_state.search_hits = panel.hits().to_vec();
        }
        changed || arrived
    }
}
