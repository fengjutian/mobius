// The language behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

/// 服务器被问的是哪几种事情。
///
/// 服务器可以只答某几种：请求里写着的那份名单（协议里的 `only`）写的是人
/// 想问的东西。快速修复和重构是两个问题——分开问，单子里就只有人想看的那
/// 些事情，不用在一堆重构里翻那个小小的修复。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TheKindOfAction {
    /// 服务器关于这个地方能做的所有事情。
    Everything,
    /// 把一处小毛病修好的那个小动作。
    QuickFix,
    /// 把代码的样子改一改的那个大动作。
    Refactor,
}

impl TheKindOfAction {
    /// 写进请求里的那份名单。
    ///
    /// 名单原样进了请求：服务器答的就是这些种类的事情，别的事情它可以不说。
    pub(crate) fn the_kinds(&self) -> &'static [&'static str] {
        match self {
            TheKindOfAction::Everything => &THE_KINDS,
            TheKindOfAction::QuickFix => &THE_QUICK_FIX_KINDS,
            TheKindOfAction::Refactor => &THE_REFACTOR_KINDS,
        }
    }

    /// 这件事在人嘴里叫什么。
    ///
    /// 状态栏里说的就是它：没有服务器的时候，人要知道是快速修复做不了，还
    /// 是重构做不了。
    pub(crate) fn the_name(&self) -> &'static str {
        match self {
            TheKindOfAction::Everything => "代码操作",
            TheKindOfAction::QuickFix => "快速修复",
            TheKindOfAction::Refactor => "重构",
        }
    }
}

impl NativeApplication {
    /// How long the window waits before it wakes up again.
    ///
    /// A completion that is on its way is worth waking up for: the ghost text
    /// is written as the pieces of the answer arrive, and an answer that
    /// waits for the next wake-up is an answer the person sees late.
    pub(crate) fn how_long_to_wait(&self) -> Duration {
        if self.inline.is_waiting()
            || self.explorer_open.is_some()
            || self
                .tabs_state
                .videos
                .values()
                .any(|video| video.player.playing())
        {
            Duration::from_millis(16)
        } else if !self.window_focused {
            Duration::from_millis(250)
        } else {
            Duration::from_millis(100)
        }
    }

    /// Creates the application with a language server of the caller's
    /// choosing.
    ///
    /// Without this, the server of the language of the file is used: the
    /// editor knows `rust-analyzer` and `gopls`, but nothing else.
    pub fn with_language_server(path: Option<PathBuf>, server: ServerConfig) -> Result<Self> {
        Self::build(path, Some(server), None)
    }

    /// Creates the application in development mode, with a language server of
    /// the caller's choosing.
    pub fn in_development_mode_with_language_server(
        path: Option<PathBuf>,
        server: ServerConfig,
        log: PathBuf,
    ) -> Result<Self> {
        Self::build(path, Some(server), Some(log))
    }

    /// Tells the language server about the document that is on screen.
    pub(crate) fn tell_server_about_the_new_document(&mut self) {
        let Some(server) = self.language_state.server.as_ref() else {
            return;
        };
        let Some(path) = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            let pane = &mut self.panes[front_tab(&self.groups)];
            pane.document_uri = None;
            pane.server_version = None;
            return;
        };
        let Some(language) = self.the_language_id_of(&path) else {
            return;
        };
        let pane = &mut self.panes[front_tab(&self.groups)];
        let uri = mobius_lsp::protocol::file_uri(&path);
        let version = pane.editor.version();
        let text = pane.editor.text();
        pane.document_uri = Some(uri.clone());
        pane.server_version = Some(version);
        self.language_state.server_generation += 1;
        let generation = self.language_state.server_generation;
        let _ = server.did_open(&uri, lsp::language_id(&language), generation, &text);
        // The row above the text says where in the file the caret is: the
        // symbols are asked for before the person asks for anything.
        self.request_the_symbols_for_the_crumbs();
        self.request_the_features_of_the_document();
    }

    /// Starts the language server of the file that is on screen, when an
    /// extension brought one.
    ///
    /// The extensions are read **after** the file of the command line is
    /// opened, so the server of a language that an extension brings is not
    /// known at that moment. It is started here instead.
    ///
    /// Only a server of an extension is started: the servers the editor
    /// knows about are started when the file is opened.
    pub(crate) fn start_the_server_of_an_extension(&mut self) {
        if self.language_state.server.is_some() {
            return;
        }
        let tab = front_tab(&self.groups);
        let Some(path) = self.panes[tab]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            return;
        };
        let Some(language) = self.the_language_id_of(&path) else {
            return;
        };
        let Some(server) = self
            .extensions_state
            .extension_contrib
            .server_for(language.name())
        else {
            return;
        };
        let Some(config) = lsp::server_for(&self.extensions_state.extension_contrib, &language)
        else {
            return;
        };
        let root = lsp::workspace_root(&path);
        match LspClient::start(&config, &root) {
            Ok(client) => {
                if let Some(event_proxy) = self.event_proxy.clone() {
                    client.set_wake(Arc::new(move || {
                        let _ = event_proxy.send_event(AppEvent::BackgroundReady);
                    }));
                }
                let uri = mobius_lsp::protocol::file_uri(&path);
                let text = self.panes[tab].editor.text();
                let _ = client.did_open(&uri, lsp::language_id(&language), 1, &text);
                self.panes[tab].document_uri = Some(uri);
                self.language_state.server = Some(client);
                self.status = Some(format!("语言服务器 {} 起来了", server.label));
            }
            Err(error) => {
                let said = format!("语言服务器 {} 起不来：{error}", server.label);
                self.status = Some(said.clone());
                self.note(&said);
            }
        }
    }

    pub(crate) fn jump_to_place(&mut self, place: NavigationPlace, remember: bool) {
        if remember
            && let Some(current) = self.current_navigation_place()
            && current != place
        {
            self.language_state.navigation_back.push(current);
            self.language_state.navigation_forward.clear();
        }
        self.open_file(&place.path);
        self.go_to_line(place.line);
    }

    pub(crate) fn navigate_back(&mut self) {
        let Some(place) = self.language_state.navigation_back.pop() else {
            self.status = Some("没有更早的导航位置".to_owned());
            return;
        };
        if let Some(current) = self.current_navigation_place() {
            self.language_state.navigation_forward.push(current);
        }
        self.jump_to_place(place, false);
        self.status = Some("已返回上一个位置".to_owned());
    }

    pub(crate) fn navigate_forward(&mut self) {
        let Some(place) = self.language_state.navigation_forward.pop() else {
            self.status = Some("没有更后的导航位置".to_owned());
            return;
        };
        if let Some(current) = self.current_navigation_place() {
            self.language_state.navigation_back.push(current);
        }
        self.jump_to_place(place, false);
        self.status = Some("已前进到下一个位置".to_owned());
    }

    /// 跳到光标之后最近的那条问题。
    ///
    /// 走的是 VS Code `editor.action.marker.next` 的路子（F8）：光标落到那条
    /// 问题的范围上，那一段被选中，人一眼就知道服务器说的是哪一处，不用自
    /// 己去数是第几个波浪线。
    ///
    /// 光标所在的那条问题也算「下一个」——它到光标这里还没有结束。后面再没
    /// 有问题了就把话说清楚，让人知道这一次没有跳。
    ///
    /// 返回有没有跳到。
    pub(crate) fn goto_the_next_problem(&mut self) -> bool {
        self.goto_the_problem(true)
    }

    /// 跳到光标之前最近的那条问题。
    ///
    /// 走的是 VS Code `editor.action.marker.prev` 的路子（Shift+F8）：方向跟
    /// 「下一个」是反的，回着看代码的人按的就是这个键。
    ///
    /// 前面再没有问题了就同样把话说清楚。
    ///
    /// 返回有没有跳到。
    pub(crate) fn goto_the_previous_problem(&mut self) -> bool {
        self.goto_the_problem(false)
    }

    /// 跳到一个方向上的那条问题。
    ///
    /// 方向是键给出来的：「下一个」是光标后面最近的那条，「上一个」是光标
    /// 前面最近的那条。两条路走的是同一个办法——先把问题按它在文件里的位
    /// 置排好，再从光标那里往一个方向上找第一条。
    ///
    /// 服务器给的是行和列，编辑器数的是字节，换算在 `lsp::offset_of` 里做，
    /// 和别处问服务器的那些地方用的是同一个换算。
    fn goto_the_problem(&mut self, forwards: bool) -> bool {
        let Some(uri) = self.uri_of_the_open_file() else {
            self.status = Some("没有打开的文件".to_owned());
            return false;
        };
        let caret = self.panes[front_tab(&self.groups)].editor.caret().0;
        let problems = self.the_problems_of_the_file(&uri);
        // 「下一个」是还没有结束的那一条里最早的一条，「上一个」是已经在光标
        // 之前结束的那一条里最晚的一条。跳完以后光标落在那条问题的末尾，
        // 再按同一个键就跳到它后面去了。
        let found = if forwards {
            problems.iter().find(|(_, end, _)| *end > caret)
        } else {
            problems.iter().rev().find(|(_, end, _)| *end < caret)
        };
        let Some((start, end, line)) = found.copied() else {
            self.status = Some(if forwards {
                "没有下一个问题了".to_owned()
            } else {
                "没有上一个问题了".to_owned()
            });
            return false;
        };
        // 问题的那一段被选中：光标落在里面，服务器说的是哪一处就看得见。
        self.panes[front_tab(&self.groups)]
            .editor
            .select_range(TextOffset(start), TextOffset(end));
        self.status = Some(format!(
            "跳到{}问题：第 {line} 行",
            if forwards { "下一个" } else { "上一个" }
        ));
        true
    }

    /// 这个文件的问题，按它们在文件里的位置排好。
    ///
    /// 服务器给的地方是行和列，编辑器数的是字节：换算在 `lsp::offset_of` 里
    /// 做，和别处问服务器的那些地方用的是同一个换算。
    ///
    /// 排好序是有用的：服务器可以按任何顺序说这些问题，而人是要按文件里的
    /// 顺序一条一条走过去的。
    ///
    /// 地方不在这个文件里的问题不算数——那是别的文件的事。
    fn the_problems_of_the_file(&self, uri: &str) -> Vec<(usize, usize, usize)> {
        let pane = &self.panes[front_tab(&self.groups)];
        let buffer = pane.editor.buffer();
        let lines = buffer.line_count();
        let mut problems = Vec::new();
        for diagnostic in self
            .language_state
            .diagnostics
            .get(uri)
            .into_iter()
            .flatten()
        {
            if diagnostic.range.start.line as usize >= lines
                || diagnostic.range.end.line as usize >= lines
            {
                continue;
            }
            let Some(start) = lsp::offset_of(buffer, diagnostic.range.start) else {
                continue;
            };
            let Some(end) = lsp::offset_of(buffer, diagnostic.range.end) else {
                continue;
            };
            problems.push((start, end, diagnostic.range.start.line as usize + 1));
        }
        problems.sort_by_key(|(start, end, _)| (*start, *end));
        problems
    }

    /// Collects what the language server has said.
    ///
    /// The server talks on its own thread, so its answers are collected once
    /// per frame - the same way the agent's output is. Returns whether
    /// something the user can see changed.
    pub(crate) fn pump_lsp(&mut self) -> bool {
        let pane = &mut self.panes[front_tab(&self.groups)];
        let hints_changed = self.language_state.inlay_hints.poll(
            self.language_state.server.as_ref(),
            pane.document_uri.as_deref(),
            pane.editor.buffer(),
            &mut pane.view,
        );
        let semantic_changed = self.language_state.semantic_tokens.poll(
            self.language_state.server.as_ref(),
            pane.document_uri.as_deref(),
            pane.editor.buffer(),
            &mut pane.view,
        );
        let lenses_changed = self.language_state.code_lenses.poll(
            self.language_state.server.as_ref(),
            pane.document_uri.as_deref(),
            pane.editor.buffer(),
            &mut pane.view,
        );
        let caret = pane.editor.caret().0;
        let signature_changed = self.language_state.signature_help.poll(
            self.language_state.server.as_ref(),
            pane.document_uri.as_deref(),
            pane.editor.buffer(),
            caret,
        );
        let events = match self.language_state.server.as_ref() {
            Some(server) => server.drain_events(),
            None => {
                return hints_changed || semantic_changed || lenses_changed || signature_changed;
            }
        };
        let lists = match self.language_state.server.as_ref() {
            Some(server) => server.drain_completions(),
            None => Vec::new(),
        };
        let resolved = match self.language_state.server.as_ref() {
            Some(server) => server.drain_resolved_items(),
            None => Vec::new(),
        };
        let resolved_actions = match self.language_state.server.as_ref() {
            Some(server) => server.drain_resolved_code_actions(),
            None => Vec::new(),
        };
        let locations = match self.language_state.server.as_ref() {
            Some(server) => server.drain_responses(),
            None => Vec::new(),
        };
        // The four questions about a place share one channel: the answer
        // carries the question it answers.
        let places = match self.language_state.server.as_ref() {
            Some(server) => server.drain_places(),
            None => Vec::new(),
        };
        let highlights = match self.language_state.server.as_ref() {
            Some(server) => server.drain_highlights(),
            None => Vec::new(),
        };
        let document_symbols = match self.language_state.server.as_ref() {
            Some(server) => server.drain_document_symbols(),
            None => Vec::new(),
        };
        let workspace_symbols = match self.language_state.server.as_ref() {
            Some(server) => server.drain_workspace_symbols(),
            None => Vec::new(),
        };
        let mut changed = hints_changed || semantic_changed || lenses_changed || signature_changed;
        changed |= self.handle_the_lsp_events(events);
        changed |= self.handle_the_completion_lists(lists);
        changed |= self.handle_the_resolved_items(resolved);
        changed |= self.handle_the_resolved_code_actions(resolved_actions);
        changed |= self.handle_the_hover_answers(locations);
        changed |= self.handle_the_navigation_answers(places);
        changed |= self.handle_the_highlights(highlights);
        changed |= self.handle_the_document_symbols(document_symbols);
        changed |= self.handle_the_workspace_symbols(workspace_symbols);
        // The answers about the links, the folds and the colours of the
        // document are put where they belong.
        changed |= self.pump_the_document_answers();
        // The word at the caret is looked at again: the caret may have moved
        // while the answer was on its way.
        if self.ask_about_the_word_at_the_caret() {
            changed = true;
        }

        // The formatting answers are put into the buffer. The edits of one
        // answer are one change of the document.
        let formattings = match self.language_state.server.as_ref() {
            Some(server) => server.drain_formattings(),
            None => Vec::new(),
        };
        changed |= self.handle_the_formatting_answers(formattings);

        // The rename answers are put into the buffers. The edits of one file
        // are one change of that file.
        let renames = match self.language_state.server.as_ref() {
            Some(server) => server.drain_renames(),
            None => Vec::new(),
        };
        changed |= self.handle_the_rename_answers(renames);

        // The answers of the on-type formatting are put into the buffer. The
        // edits of one answer are one change of the document.
        let on_type = match self.language_state.server.as_ref() {
            Some(server) => server.drain_on_type_formattings(),
            None => Vec::new(),
        };
        changed |= self.handle_the_on_type_answers(on_type);

        // The prepare-rename answers say whether the place of the caret can
        // be renamed, and which part of it is the thing to rename.
        let prepared = match self.language_state.server.as_ref() {
            Some(server) => server.drain_prepare_renames(),
            None => Vec::new(),
        };
        changed |= self.handle_the_prepared_rename_answers(prepared);

        // The code actions the server offers open the list of the things it
        // can do about the place of the caret. Nothing is changed before the
        // user has picked one.
        let answers = match self.language_state.server.as_ref() {
            Some(server) => server.drain_code_actions(),
            None => Vec::new(),
        };
        changed |= self.handle_the_code_action_answers(answers);

        // The answers of the commands that were run for the server.
        let commands = match self.language_state.server.as_ref() {
            Some(server) => server.drain_commands(),
            None => Vec::new(),
        };
        changed |= self.handle_the_command_answers(commands);
        changed
    }

    /// Handles what the server said about the document on screen.
    ///
    /// The events of the server are the answers it gives on its own: the
    /// diagnostics of a document, the fact that it went away, and the
    /// messages it wants to say.
    pub(crate) fn handle_the_lsp_events(&mut self, events: Vec<LspEvent>) -> bool {
        let mut changed = false;
        for event in events {
            match event {
                LspEvent::Diagnostics { uri, diagnostics } => {
                    if diagnostics.is_empty() {
                        self.language_state.diagnostics.remove(&uri);
                    } else {
                        self.language_state
                            .diagnostics
                            .insert(uri.clone(), diagnostics.clone());
                    }
                    // The server may talk about other documents; only the one
                    // on screen is drawn.
                    if Some(uri.as_str())
                        != self.panes[front_tab(&self.groups)].document_uri.as_deref()
                    {
                        continue;
                    }
                    let marks = lsp::marks_for(
                        self.panes[front_tab(&self.groups)].editor.buffer(),
                        &diagnostics,
                    );
                    let annotations = lsp::annotations_for(
                        self.panes[front_tab(&self.groups)].editor.buffer(),
                        &diagnostics,
                    );
                    self.panes[front_tab(&self.groups)].errors = marks
                        .iter()
                        .filter(|mark| mark.severity == MarkSeverity::Error)
                        .count();
                    self.panes[front_tab(&self.groups)].warnings = marks
                        .iter()
                        .filter(|mark| mark.severity == MarkSeverity::Warning)
                        .count();
                    self.panes[front_tab(&self.groups)].marks = marks;
                    self.panes[front_tab(&self.groups)].annotations = annotations;
                    changed = true;
                }
                LspEvent::Disconnected { reason } => {
                    tracing::warn!("the language server went away: {reason}");
                    self.status = Some(format!("语言服务器断开了：{reason}"));
                    self.language_state.server = None;
                    self.language_state.completion = None;
                    self.language_state.completion_request = None;
                    self.language_state.completion_origin = None;
                    self.panes[front_tab(&self.groups)].marks.clear();
                    self.panes[front_tab(&self.groups)].annotations.clear();
                    changed = true;
                }
                LspEvent::Message { text } => {
                    self.status = Some(text);
                    changed = true;
                }
            }
        }
        changed
    }

    /// Handles the lists of completions the server offered.
    ///
    /// The completions the server offered, with the ones that do not
    /// match the word in front of the caret left out.
    pub(crate) fn handle_the_completion_lists(
        &mut self,
        lists: Vec<(i64, mobius_lsp::protocol::CompletionList)>,
    ) -> bool {
        let mut changed = false;
        for (id, list) in lists {
            if self
                .language_state
                .completion_request
                .as_ref()
                .is_none_or(|(pending, _)| *pending != id)
            {
                continue;
            }
            let (_, origin) = self
                .language_state
                .completion_request
                .take()
                .expect("matching request");
            if self.completion_target().as_ref() != Some(&origin) {
                continue;
            }
            let caret = self.panes[front_tab(&self.groups)].editor.caret().0;
            let prefix =
                completion::word_before(self.panes[front_tab(&self.groups)].editor.buffer(), caret);
            // The snippets of the extensions are **one list** with the ones
            // of the server: a snippet and a suggestion of the server are
            // both things that could come next at the caret.
            //
            // The list of the server may say the same thing for all of its
            // items instead of saying it again and again: the defaults of
            // the list are filled in here.
            let commit_characters = list.the_commit_characters();
            let mut offered = list.the_items();
            offered.extend(self.the_snippet_items());
            let items = completion::matching(offered, &prefix);
            let start =
                completion::word_start(self.panes[front_tab(&self.groups)].editor.buffer(), caret);
            if let Some(popup) =
                CompletionPopup::with_commit_characters(items, start, commit_characters)
            {
                self.language_state.completion = Some(popup);
                self.language_state.completion_origin = Some(origin);
                // The list of the server and the suggestion of the model are
                // two answers to the same question: only one of them is on
                // screen at a time.
                self.inline.dismiss();
                // The list is a new one: the items of the old one were asked
                // about, and these are not.
                self.language_state.completion_asked.clear();
                self.ask_to_resolve_the_picked_completion();
                changed = true;
            }
        }
        changed
    }

    /// Handles the whole text about the items the person looked at.
    pub(crate) fn handle_the_resolved_items(
        &mut self,
        resolved: Vec<Result<mobius_lsp::protocol::CompletionItem, mobius_lsp::LspError>>,
    ) -> bool {
        let mut changed = false;
        for answer in resolved {
            let Ok(item) = answer else {
                continue;
            };
            let label = item.label.clone();
            let Some(popup) = self.language_state.completion.as_mut() else {
                continue;
            };
            if popup.resolve(&label, item) {
                changed = true;
            }
        }
        changed
    }

    /// Handles the code actions the server has finished with.
    ///
    /// The whole of the thing the server offered: it is done now.
    pub(crate) fn handle_the_resolved_code_actions(
        &mut self,
        resolved_actions: Vec<Result<CodeAction, mobius_lsp::LspError>>,
    ) -> bool {
        let mut changed = false;
        for answer in resolved_actions {
            let Ok(action) = answer else {
                continue;
            };
            if action.is_disabled() {
                self.status = Some(format!(
                    "做不了：{}",
                    action.the_reason().unwrap_or("服务器没有说为什么")
                ));
                continue;
            }
            self.put_the_code_action_into_the_files(&action);
            changed = true;
        }
        changed
    }

    /// Handles the answers of the question about the word at the caret.
    pub(crate) fn handle_the_hover_answers(&mut self, locations: Vec<serde_json::Value>) -> bool {
        let mut changed = false;
        for answer in locations {
            if self.language_state.hover_pending {
                self.receive_hover_answer(answer);
            }
            changed = true;
        }
        changed
    }

    /// Handles the answers of the questions about the places of the text.
    pub(crate) fn handle_the_navigation_answers(
        &mut self,
        places: Vec<(
            mobius_lsp::PlaceQuery,
            Result<Vec<mobius_lsp::protocol::Location>, mobius_lsp::LspError>,
        )>,
    ) -> bool {
        let mut changed = false;
        for (query, answer) in places {
            self.receive_navigation_answer(query, answer);
            changed = true;
        }
        changed
    }

    /// Handles the places the server lit up.
    pub(crate) fn handle_the_highlights(
        &mut self,
        highlights: Vec<Result<Vec<mobius_lsp::protocol::DocumentHighlight>, mobius_lsp::LspError>>,
    ) -> bool {
        let mut changed = false;
        for answer in highlights {
            if self.receive_the_highlights(answer) {
                changed = true;
            }
        }
        changed
    }

    /// Handles the symbols of the open document.
    pub(crate) fn handle_the_document_symbols(
        &mut self,
        document_symbols: Vec<
            Result<Vec<mobius_lsp::protocol::DocumentSymbol>, mobius_lsp::LspError>,
        >,
    ) -> bool {
        let mut changed = false;
        for answer in document_symbols {
            if self.receive_the_document_symbols(answer) {
                changed = true;
            }
        }
        changed
    }

    /// Handles the symbols of the workspace.
    pub(crate) fn handle_the_workspace_symbols(
        &mut self,
        workspace_symbols: Vec<
            Result<Vec<mobius_lsp::protocol::SymbolInformation>, mobius_lsp::LspError>,
        >,
    ) -> bool {
        let mut changed = false;
        for answer in workspace_symbols {
            if self.receive_the_workspace_symbols(answer) {
                changed = true;
            }
        }
        changed
    }

    /// Handles the formatting answers.
    ///
    /// The formatting answers are put into the buffer. The edits of one
    /// answer are one change of the document.
    pub(crate) fn handle_the_formatting_answers(
        &mut self,
        formattings: Vec<Result<Vec<TextEdit>, mobius_lsp::LspError>>,
    ) -> bool {
        let mut changed = false;
        for answer in formattings {
            match answer {
                Ok(edits) => {
                    // The answer is only about the text that was there when
                    // it was asked for. A text that changed in the meantime
                    // is a different text, and the edits do not fit it.
                    if let Some(sent_at) = self.language_state.formatting.take()
                        && self.apply_formatting(edits, sent_at)
                    {
                        changed = true;
                    }
                }
                Err(error) => {
                    self.language_state.formatting = None;
                    tracing::warn!("could not format the file: {error}");
                    self.status = Some(format!("格式化失败：{error}"));
                    changed = true;
                }
            }
            // The formatting was asked for because the file was saved: the
            // formatted text is written to the disk now. The tab that was
            // saved is the one that is written, not the one in front: the
            // person may have moved on while the server was working.
            if let Some(tab) = self.settings_state.save_after_format.take() {
                if self.tabs_state.tabs.index_of(tab).is_some() {
                    self.save_tab(tab);
                }
                changed = true;
            }
        }
        changed
    }

    /// Handles the rename answers.
    ///
    /// The rename answers are put into the buffers. The edits of one file
    /// are one change of that file.
    pub(crate) fn handle_the_rename_answers(
        &mut self,
        renames: Vec<Result<WorkspaceEdit, mobius_lsp::LspError>>,
    ) -> bool {
        let mut changed = false;
        for answer in renames {
            match answer {
                Ok(edit) => {
                    // The answer is only about the text that was there when
                    // it was asked for. A text that changed in the meantime
                    // is a different text, and the edits do not fit it.
                    let Some(request) = self.language_state.renaming.take() else {
                        continue;
                    };
                    if self.apply_rename(edit, &request) {
                        changed = true;
                    }
                }
                Err(error) => {
                    self.language_state.renaming = None;
                    tracing::warn!("could not rename: {error}");
                    self.status = Some(format!("重命名失败：{error}"));
                    changed = true;
                }
            }
        }
        changed
    }

    /// Handles the answers of the on-type formatting.
    ///
    /// The answers of the on-type formatting are put into the buffer. The
    /// edits of one answer are one change of the document.
    pub(crate) fn handle_the_on_type_answers(
        &mut self,
        on_type: Vec<Result<Vec<TextEdit>, mobius_lsp::LspError>>,
    ) -> bool {
        let mut changed = false;
        for answer in on_type {
            match answer {
                Ok(edits) => {
                    // The answer is only about the text that was there when
                    // it was asked for. A text that changed in the meantime
                    // is a different text, and the edits do not fit it.
                    let Some(sent_at) = self.language_state.on_type_formatting.take() else {
                        continue;
                    };
                    if self.apply_on_type_formatting(edits, sent_at) {
                        changed = true;
                    }
                }
                Err(error) => {
                    self.language_state.on_type_formatting = None;
                    tracing::warn!("could not format on type: {error}");
                    // The server does not do this. It is said once, and the
                    // server is not asked again.
                    self.language_state.on_type_off = true;
                    self.status = Some(format!("这个语言服务器不支持打完就格式化：{error}"));
                    changed = true;
                }
            }
        }
        changed
    }

    /// Handles the prepare-rename answers.
    ///
    /// The prepare-rename answers say whether the place of the caret can
    /// be renamed, and which part of it is the thing to rename.
    pub(crate) fn handle_the_prepared_rename_answers(
        &mut self,
        prepared: Vec<Result<Option<mobius_lsp::protocol::Range>, mobius_lsp::LspError>>,
    ) -> bool {
        let mut changed = false;
        for answer in prepared {
            let Some(request) = self.language_state.preparing_rename.take() else {
                continue;
            };
            if request.version != self.panes[front_tab(&self.groups)].editor.version() {
                self.status = Some("文件在问的时候变了，没有重命名".to_owned());
                changed = true;
                continue;
            }
            if self.panes[front_tab(&self.groups)].document_uri.as_deref()
                != Some(request.uri.as_str())
            {
                // The question was about another file: the answer does not
                // belong to what is on screen.
                self.status = Some("问的不是现在这个文件，没有重命名".to_owned());
                changed = true;
                continue;
            }
            match answer {
                Ok(Some(range)) => {
                    // The server says which range is the thing to rename.
                    let name = {
                        let buffer = self.panes[front_tab(&self.groups)].editor.buffer();
                        match (
                            lsp::offset_of(buffer, range.start),
                            lsp::offset_of(buffer, range.end),
                        ) {
                            (Some(start), Some(end)) if start < end => Some((
                                start,
                                buffer.slice(TextOffset(start)..TextOffset(end)).to_owned(),
                            )),
                            _ => None,
                        }
                    };
                    match name {
                        Some((start, name)) => {
                            self.panels_state.rename_box = Some(RenameBox::new(name, start));
                            self.take_the_keyboard_from_the_terminal();
                            self.status = Some("输入新名字，回车确认，Esc 取消".to_owned());
                        }
                        None => {
                            self.status = Some("这里不能重命名".to_owned());
                        }
                    }
                    changed = true;
                }
                Ok(None) => {
                    self.status = Some("这里不能重命名".to_owned());
                    changed = true;
                }
                Err(error) => {
                    tracing::warn!(
                        "could not ask the server whether the place can be renamed: {error}"
                    );
                    // The editor falls back to what it can do by itself, and
                    // the reason the server could not be asked is said.
                    self.open_the_rename_box_at_the_caret(Some(&format!(
                        "问服务器能不能重命名失败：{error}；按本地判断"
                    )));
                    changed = true;
                }
            }
        }
        changed
    }

    /// Handles the code actions the server offers.
    ///
    /// The code actions the server offers open the list of the things it
    /// can do about the place of the caret. Nothing is changed before the
    /// user has picked one.
    pub(crate) fn handle_the_code_action_answers(
        &mut self,
        answers: Vec<Result<Vec<CodeAction>, mobius_lsp::LspError>>,
    ) -> bool {
        let mut changed = false;
        for answer in answers {
            match answer {
                Ok(actions) => {
                    if actions.is_empty() {
                        self.status = Some("这里没有可以做的操作".to_owned());
                    } else if let Some(popup) = ActionPopup::new(actions) {
                        let count = popup.len();
                        self.language_state.actions = Some(popup);
                        self.status =
                            Some(format!("有 {count} 个操作，上下键挑，回车确认，Esc 取消"));
                    }
                    changed = true;
                }
                Err(error) => {
                    tracing::warn!("could not get the code actions: {error}");
                    self.status = Some(format!("代码操作失败：{error}"));
                    changed = true;
                }
            }
        }
        changed
    }

    /// Handles the answers of the commands that were run for the server.
    pub(crate) fn handle_the_command_answers(
        &mut self,
        commands: Vec<Result<serde_json::Value, mobius_lsp::LspError>>,
    ) -> bool {
        let mut changed = false;
        for answer in commands {
            match answer {
                Ok(_) => {
                    self.status = Some("服务器把命令做完了".to_owned());
                    changed = true;
                }
                Err(error) => {
                    tracing::warn!("the command of the server failed: {error}");
                    self.status = Some(format!("命令没跑起来：{error}"));
                    changed = true;
                }
            }
        }
        changed
    }

    /// Tells the language server what the text of one tab looks like now.
    pub(crate) fn tell_server_about_the_change_of(&mut self, pane: usize) {
        let Some(uri) = self.panes[pane].document_uri.clone() else {
            return;
        };
        let Some(change) = self.panes[pane].editor.last_change() else {
            return;
        };
        let version = self.panes[pane].editor.buffer().version();
        if self.panes[pane].server_version == Some(version) {
            // The server already knows about this text.
            return;
        }
        let changes = lsp::changes_for(self.panes[pane].editor.buffer(), change);
        // A server that takes incremental changes never looks at the text,
        // and copying the whole document for every keystroke is what makes a
        // big file feel slow.
        let text = if self
            .language_state
            .server
            .as_ref()
            .is_none_or(|server| server.wants_the_whole_document())
        {
            self.panes[pane].editor.text()
        } else {
            String::new()
        };
        self.panes[pane].server_version = Some(version);
        self.language_state.server_generation += 1;
        let generation = self.language_state.server_generation;
        if let Some(server) = self.language_state.server.as_ref()
            && let Err(error) = server.did_change(&uri, generation, &text, &changes)
        {
            tracing::warn!("could not tell the language server about the change: {error}");
        }
    }

    /// Walks through the places of the snippet that is being filled in.
    ///
    /// The tab key goes to the next place and the shift+tab key to the one
    /// before it. The place the caret goes to is picked, so that what is
    /// typed stands in it instead of in front of it.
    ///
    /// The places that share a number are picked **together**: what is typed
    /// stands in all of them, the way VS Code fills in a `$1` that is written
    /// twice.
    pub(crate) fn handle_snippet_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        if !matches!(key, Key::Named(NamedKey::Tab)) || self.language_state.snippet.is_none() {
            return false;
        }
        let backwards = self.modifiers.shift_key();
        let mut session = self
            .language_state
            .snippet
            .take()
            .expect("the snippet is being filled in");
        let was_at_the_end = session.is_at_the_end();
        let place = if backwards {
            session.previous()
        } else {
            session.next()
        };
        // The walk is over when the last step is reached.
        let finished = !backwards && !was_at_the_end && session.is_at_the_end();
        self.language_state.snippet = Some(session);
        self.note_the_place_in_the_snippet();
        let Some(places) = place else {
            return true;
        };
        let editor = &mut self.panes[front_tab(&self.groups)].editor;
        let ranges: Vec<(TextOffset, TextOffset)> = places
            .iter()
            .map(|(start, end)| (TextOffset(*start), TextOffset(*end)))
            .collect();
        editor.select_ranges(&ranges);
        if finished {
            // The snippet is done, and the tab key is the tab key of the text
            // again.
            self.language_state.snippet = None;
            self.status = Some("片段填完了，Tab 又是缩进了".to_owned());
        }
        true
    }

    /// Says in the status bar where in the snippet the caret is.
    ///
    /// A person filling in a snippet wants to know how many places are
    /// left: the tab key walks through them, and the place that is being
    /// filled in is the one that is picked.
    pub(crate) fn note_the_place_in_the_snippet(&mut self) {
        let Some(session) = self.language_state.snippet.as_ref() else {
            return;
        };
        let total = session.the_number_of_steps();
        let here = session.current() + 1;
        self.status = Some(format!(
            "片段 {here}/{total} · Tab 去下一个，Shift+Tab 回上一个"
        ));
    }

    /// Keeps the places of the snippet where the text moved them to.
    ///
    /// The edits of the change say what the text did: every place moves by
    /// the edits that stand before it, and the place that an edit went into
    /// grows with the text that was put there.
    pub(crate) fn keep_the_snippet_in_place(&mut self, before: BufferVersion) {
        let Some(session) = self.language_state.snippet.as_mut() else {
            return;
        };
        let editor = &mut self.panes[front_tab(&self.groups)].editor;
        if editor.buffer().version() == before {
            // The text did not change: the places stay where they are.
            return;
        }
        let Some(change) = editor.last_change() else {
            return;
        };
        session.shift_through(&change.edits);
    }

    /// Handles the keys that the language server takes.
    ///
    /// The list of completions takes the keys that move inside it, and
    /// Ctrl+Space asks the server what could come next.
    pub(crate) fn handle_lsp_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        // The places of a snippet are filled in with the tab key.
        if self.handle_snippet_key(key) {
            return true;
        }
        if self.language_state.hover.is_some() && matches!(key, Key::Named(NamedKey::Escape)) {
            self.language_state.hover = None;
            return true;
        }
        if self.language_state.signature_help.text().is_some()
            && matches!(key, Key::Named(NamedKey::Escape))
        {
            self.language_state.signature_help.clear();
            return true;
        }
        if self.language_state.completion.is_some()
            && self.language_state.completion_origin != self.completion_target()
        {
            self.language_state.completion = None;
            self.language_state.completion_origin = None;
        }
        if self.language_state.completion.is_some() {
            let mut completion = self
                .language_state
                .completion
                .take()
                .expect("the list is open");
            match key {
                Key::Named(NamedKey::Escape) => {
                    // The list closes and the editor takes the keyboard back.
                    return true;
                }
                Key::Named(NamedKey::ArrowDown) => {
                    completion.select_next();
                    self.language_state.completion = Some(completion);
                    self.ask_to_resolve_the_picked_completion();
                    return true;
                }
                Key::Named(NamedKey::ArrowUp) => {
                    completion.select_previous();
                    self.language_state.completion = Some(completion);
                    self.ask_to_resolve_the_picked_completion();
                    return true;
                }
                Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Tab) => {
                    self.take_the_completion(completion);
                    return true;
                }
                Key::Character(character)
                    if !self.modifiers.control_key()
                        && !self.modifiers.alt_key()
                        && !character.as_ref().chars().any(char::is_control)
                        && completion.ends_with_text(character.as_ref()) =>
                {
                    // The character ends the item that is picked: the item
                    // goes into the document, and the character is typed
                    // after it.
                    self.take_the_completion(completion);
                    // The character still belongs to the document.
                    return false;
                }
                _ => {
                    // The key was not one of the list: the list closes and
                    // the key goes on to the editor.
                }
            }
        }

        // The suggestion at the caret takes the tab key and the escape key.
        if self.handle_inline_key(key) {
            return true;
        }

        // The tab key puts a snippet into the document when the word in front
        // of the caret is the prefix of one. This is what VS Code does, and it
        // is why the tab key of the text is only the indentation when the word
        // that was typed is not the prefix of a snippet.
        if matches!(key, Key::Named(NamedKey::Tab)) && self.expand_the_snippet_of_the_prefix() {
            return true;
        }

        // Ctrl+Space asks the server what could come next.
        if self.modifiers.control_key() && is_space(key) {
            self.request_completion(lsp::CompletionTrigger::Invoked);
            return true;
        }
        false
    }

    /// Puts the item that is picked into the document.
    ///
    /// The list of the completions closes, and the places of a snippet, when
    /// the item was one, are filled in with the tab key afterwards.
    pub(crate) fn take_the_completion(&mut self, completion: CompletionPopup) {
        let editor = &mut self.panes[front_tab(&self.groups)].editor;
        match completion.apply(editor) {
            // A snippet has places in it that the person fills in, and the
            // tab key walks through them.
            Ok(session) => {
                self.language_state.snippet = session;
                self.note_the_place_in_the_snippet();
            }
            Err(error) => {
                self.status = Some(format!("无法插入补全：{error}"));
                self.language_state.snippet = None;
            }
        }
    }

    /// Takes the item that is picked when the text that is typed ends it.
    ///
    /// A server that says that a dot ends the item means that the dot takes
    /// the item into the document: the item goes in first, and the text is
    /// typed after it. This is the way the text of an input method ends an
    /// item as well.
    pub(crate) fn take_the_completion_of_the_commit_character(&mut self, text: &str) -> bool {
        let Some(completion) = self.language_state.completion.as_ref() else {
            return false;
        };
        if !completion.ends_with_text(text) {
            return false;
        }
        let completion = self
            .language_state
            .completion
            .take()
            .expect("the list is open");
        self.take_the_completion(completion);
        true
    }

    /// Handles the keys that the suggestion at the caret takes.
    ///
    /// The tab key takes the whole suggestion, shift+tab takes the first
    /// line of it, ctrl+right takes the next word of it, and the escape key
    /// throws it away. The keys do nothing when there is no suggestion.
    pub(crate) fn handle_inline_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        let tab = front_tab(&self.groups);
        if !self.inline.is_for(tab) {
            return false;
        }
        // The list of the language server and the places of a snippet take
        // the tab key before the suggestion does: they are of the person who
        // is typing, and the suggestion is only a guess.
        if self.language_state.completion.is_some() || self.language_state.snippet.is_some() {
            return false;
        }
        let backwards = self.modifiers.shift_key();
        match key {
            Key::Named(NamedKey::Tab) => {
                // The state line says which model wrote the text that was
                // taken: the person has to know that a model was there.
                let name = self.inline.backend_name().unwrap_or("模型").to_owned();
                let lines = self
                    .inline
                    .suggestion()
                    .map(|suggestion| suggestion.text.lines().count())
                    .unwrap_or(0);
                let editor = &mut self.panes[tab].editor;
                let taken = if backwards {
                    self.inline.accept_first_line(editor)
                } else {
                    self.inline.accept(editor)
                };
                if taken {
                    self.status = Some(format!("已接受行内补全（{name}，{lines} 行）"));
                    // The text is changed: the model is asked about the text
                    // that is there now.
                    self.inline.note_the_change(tab);
                }
                taken
            }
            Key::Named(NamedKey::Escape) => {
                self.inline.dismiss();
                true
            }
            Key::Named(NamedKey::ArrowRight) if self.modifiers.control_key() => {
                let editor = &mut self.panes[tab].editor;
                self.inline.accept_next_word(editor)
            }
            _ => false,
        }
    }

    /// Asks the model what could come next at the caret.
    ///
    /// The question does not go out at once: it goes out when the hands have
    /// been still for a moment. A question about a text that is still being
    /// written is of no use.
    pub(crate) fn ask_for_inline_completion(&mut self) {
        if !self.inline.is_ready() {
            return;
        }
        let tab = front_tab(&self.groups);
        self.inline.note_the_change(tab);
    }

    /// Collects the answer of the model, if it has come.
    ///
    /// The model talks on a thread of its own, so its answer is collected
    /// once the window wakes up — the same way the answer of the language
    /// server is. Returns whether something the user can see changed.
    pub(crate) fn pump_inline(&mut self) -> bool {
        // The same door as the agent's: a file the project keeps out does not
        // go to an endpoint that is somewhere else ([ADR-0014] §5). Nothing is
        // said about it: the interactive layer never interrupts a person who
        // is typing ([ADR-0013] §5).
        if !self.the_completion_may_leave() {
            return false;
        }
        let editor = &self.panes[front_tab(&self.groups)].editor;
        let changed = self.inline.poll(editor);
        // What the work of the completion was, is written down now: the
        // facts and nothing else ([ADR-0013] §6).
        for work in self.inline.take_the_works() {
            self.settings_state
                .telemetry
                .record(work.to_event("ai.completion"));
        }
        changed
    }

    pub(crate) fn request_completion(&mut self, trigger: lsp::CompletionTrigger) {
        self.language_state.completion = None;
        self.language_state.completion_origin = None;
        self.language_state.completion_request = None;
        let Some(origin) = self.completion_target() else {
            return;
        };
        let position = lsp::position_of(self.panes[origin.tab].editor.buffer(), origin.caret);
        let outcome = self
            .language_state
            .server
            .as_ref()
            .map(|server| server.request_completion(&origin.uri, position, trigger));
        match outcome {
            Some(Ok(id)) => self.language_state.completion_request = Some((id, origin)),
            Some(Err(error)) => {
                tracing::warn!("could not ask the server for completions: {error}");
                self.status = Some(format!("补全请求失败：{error}"));
            }
            None => {
                self.status = Some("没有语言服务器".to_owned());
                // There is no server, but the **snippets of the extensions**
                // are a list of their own: they do not need a server to be
                // offered.
                self.open_the_list_of_the_snippets(origin);
            }
        }
    }

    /// The items the file that is open is offered.
    ///
    /// They are **snippets**: texts with places in them that the person fills
    /// in. Two kinds of them are on offer: the ones that come with the editor
    /// — the ones VS Code ships — and the ones the extensions bring. They are
    /// one list with the ones of the language server, so that a snippet and a
    /// suggestion of the server are both in the same place.
    pub(crate) fn the_snippet_items(&self) -> Vec<mobius_lsp::protocol::CompletionItem> {
        let Some(language) = self.the_language_of_the_open_file() else {
            return Vec::new();
        };
        let mut items = crate::services::snippets::items_of(language.name());
        items.extend(
            self.extensions_state
                .extension_contrib
                .items_of(language.name()),
        );
        items
    }

    /// The language of the file that is open.
    ///
    /// It is nothing when there is no file, or when the file is of a language
    /// the editor does not know.
    fn the_language_of_the_open_file(&self) -> Option<LanguageId> {
        let tab = front_tab(&self.groups);
        let document = self.panes[tab].document.as_ref()?;
        self.the_language_id_of(document.path())
    }

    /// The configuration of the language of the file that is open.
    ///
    /// It is nothing when there is no file, or when the language of the file
    /// has no configuration: the editor then does what it does without one.
    pub(crate) fn the_configuration_of_the_front_pane(
        &self,
    ) -> Option<&'static crate::services::language_configuration::LanguageConfiguration> {
        let language = self.the_language_of_the_open_file()?;
        crate::services::language_configuration::configuration_of(language.name())
    }

    /// Opens the list of the snippets of the extensions.
    pub(crate) fn open_the_list_of_the_snippets(&mut self, origin: CompletionOrigin) {
        let snippets = self.the_snippet_items();
        if snippets.is_empty() {
            return;
        }
        let caret = self.panes[origin.tab].editor.caret().0;
        let prefix = completion::word_before(self.panes[origin.tab].editor.buffer(), caret);
        let items = completion::matching(snippets, &prefix);
        let start = completion::word_start(self.panes[origin.tab].editor.buffer(), caret);
        if let Some(popup) = CompletionPopup::new(items, start) {
            self.language_state.completion = Some(popup);
            self.language_state.completion_origin = Some(origin);
            self.language_state.completion_asked.clear();
            self.inline.dismiss();
        }
    }

    /// Opens the list of **every** snippet of the language of the file.
    ///
    /// This is what the command that inserts a snippet opens: the person is
    /// looking for a snippet, and the list is the way to find it. Nothing is
    /// filtered out by the word in front of the caret, and the templates of a
    /// whole file are in the list as well: they are snippets without a
    /// prefix, and they would never come out of a list of completions.
    pub(crate) fn open_the_list_of_every_snippet(&mut self) {
        let Some(origin) = self.completion_target() else {
            self.status = Some("没有打开的文件".to_owned());
            return;
        };
        let Some(language) = self.the_language_of_the_open_file() else {
            self.status = Some("这个文件没有语言".to_owned());
            return;
        };
        let mut items = crate::services::snippets::items_of(language.name());
        items.extend(crate::services::snippets::templates_of(language.name()));
        items.extend(
            self.extensions_state
                .extension_contrib
                .items_of(language.name()),
        );
        if items.is_empty() {
            self.status = Some("这个语言没有片段".to_owned());
            return;
        }
        let caret = self.panes[origin.tab].editor.caret().0;
        let start = completion::word_start(self.panes[origin.tab].editor.buffer(), caret);
        if let Some(popup) = CompletionPopup::new(items, start) {
            self.language_state.completion = Some(popup);
            self.language_state.completion_origin = Some(origin);
            self.language_state.completion_asked.clear();
            self.inline.dismiss();
        }
    }

    /// Puts a snippet into the document when the word in front of the caret is
    /// the prefix of one.
    ///
    /// This is what the tab key does in VS Code: the word that was typed is
    /// the prefix of a snippet, and the snippet goes into the document instead
    /// of the word. The places of the snippet are filled in with the tab key
    /// afterwards, the way they are for a snippet that was picked from the
    /// list of completions.
    ///
    /// Returns whether a snippet went into the document.
    pub(crate) fn expand_the_snippet_of_the_prefix(&mut self) -> bool {
        // A panel that is on the screen takes the keyboard: what is typed
        // while it is open is not typed into the document behind it.
        if !self.the_text_may_receive_the_key() {
            return false;
        }
        // A file that is read-only is not changed: not by the tab key, and
        // not by a snippet.
        if self.the_front_file_is_read_only() {
            return false;
        }
        let Some(language) = self.the_language_of_the_open_file() else {
            return false;
        };
        let snippets = crate::services::snippets::snippets_of(language.name());
        let tab = front_tab(&self.groups);
        let caret = self.panes[tab].editor.caret().0;
        // The text in front of the caret, on the line the caret is on: a
        // prefix is on one line.
        let buffer = self.panes[tab].editor.buffer();
        let line = buffer.line_of_offset(caret);
        let from = buffer.line_range(line).start.0;
        let text = buffer.slice(TextOffset(from)..TextOffset(caret));
        let Some((snippet, prefix)) = crate::services::snippets::the_snippet_of(&text, snippets)
        else {
            return false;
        };
        let Some(body) = snippet.body.as_deref() else {
            return false;
        };
        // The word that was typed is the word the snippet takes the place of.
        let start = caret - prefix.len();
        let outcome = completion::insert_snippet(&mut self.panes[tab].editor, start, caret, body);
        match outcome {
            Ok(session) => {
                self.language_state.snippet = session;
                self.note_the_place_in_the_snippet();
                true
            }
            Err(error) => {
                self.status = Some(format!("无法插入片段：{error}"));
                false
            }
        }
    }

    /// Asks the language server for a definition or all references at the caret.
    pub(crate) fn request_navigation(&mut self, request: NavigationRequest) {
        if self.language_state.navigation_request.is_some() || self.language_state.hover_pending {
            self.status = Some("上一个导航请求还没有返回".to_owned());
            return;
        }
        let Some(uri) = self.uri_of_the_open_file() else {
            self.status = Some("没有打开的文件".to_owned());
            return;
        };
        let position = lsp::position_of(
            self.panes[front_tab(&self.groups)].editor.buffer(),
            self.panes[front_tab(&self.groups)].editor.caret().0,
        );
        let Some(server) = self.language_state.server.as_ref() else {
            self.status = Some("没有语言服务器，无法导航".to_owned());
            return;
        };
        // The server is only asked about what it said it can do. A question
        // it cannot answer comes back as a refusal, and the person is left
        // looking at a message that says nothing.
        let answer = match request {
            NavigationRequest::Definition => server.request_definition(&uri, position),
            NavigationRequest::TypeDefinition => server.request_type_definition(&uri, position),
            NavigationRequest::Implementation => server.request_implementation(&uri, position),
            NavigationRequest::References => server.request_references(&uri, position, true),
        };
        match answer {
            Ok(_) => {
                self.language_state.navigation_request = Some(request);
                self.status = Some(format!("正在{}…", request.name()));
            }
            Err(error) => self.status = Some(format!("语言服务器请求失败：{error}")),
        }
    }

    /// Asks the server which places of the document hold the same word as
    /// the one at the caret.
    ///
    /// The question is asked again only when the word changed: asking about
    /// the same word twice would give the same answer twice.
    pub(crate) fn ask_about_the_word_at_the_caret(&mut self) -> bool {
        let Some(server) = self.language_state.server.as_ref() else {
            return false;
        };
        if !server.supports_document_highlights() {
            return false;
        }
        let Some(uri) = self.uri_of_the_open_file() else {
            return false;
        };
        let word = {
            let pane = &self.panes[front_tab(&self.groups)];
            lsp::the_word_at(pane.editor.buffer(), pane.editor.caret().0)
        };
        let Some(word) = word else {
            // There is no word at the caret, so there is nothing to light up.
            self.language_state.highlight_asked = None;
            self.language_state.highlight_request = None;
            let pane = &mut self.panes[front_tab(&self.groups)];
            if pane.occurrences.is_empty() {
                return false;
            }
            pane.occurrences.clear();
            return true;
        };
        if self.language_state.highlight_asked.as_ref() == Some(&(uri.clone(), word.clone())) {
            // The word was already asked about.
            return false;
        }
        if self.language_state.highlight_request.is_some() {
            // A question is on its way. The caret is looked at again when the
            // answer comes.
            return false;
        }
        let position = {
            let pane = &self.panes[front_tab(&self.groups)];
            lsp::position_of(pane.editor.buffer(), word.start)
        };
        let answer = server.request_document_highlight(&uri, position);
        if answer.is_ok() {
            self.language_state.highlight_asked = Some((uri.clone(), word.clone()));
            self.language_state.highlight_request = Some((uri, word));
        }
        false
    }

    /// Asks the server for the symbols of the open document.
    pub(crate) fn request_the_outline(&mut self) {
        let Some(uri) = self.uri_of_the_open_file() else {
            self.status = Some("没有打开的文件".to_owned());
            return;
        };
        let Some(server) = self.language_state.server.as_ref() else {
            self.status = Some("没有语言服务器，看不到大纲".to_owned());
            return;
        };
        if !server.supports_document_symbols() {
            self.status = Some("这个语言服务器不说文档里有哪些符号".to_owned());
            return;
        }
        let answer = server.request_document_symbol(&uri);
        match answer {
            Ok(_) => {
                self.language_state.outline_request = Some(OutlineRequest {
                    uri,
                    tab: Some(self.panes[front_tab(&self.groups)].tab),
                    panel: true,
                });
                self.status = Some("正在找文档的大纲…".to_owned());
            }
            Err(error) => self.status = Some(format!("语言服务器请求失败：{error}")),
        }
    }

    /// Asks the server for the symbols the row above the text shows.
    ///
    /// The symbols are the same ones the outline shows; they are asked for
    /// quietly, so that the row says where in the file the caret is without
    /// the person asking for the outline. A server that says nothing about
    /// them leaves the row as the path of the file.
    pub(crate) fn request_the_symbols_for_the_crumbs(&mut self) {
        let Some(uri) = self.panes[front_tab(&self.groups)].document_uri.clone() else {
            return;
        };
        let Some(server) = self.language_state.server.as_ref() else {
            return;
        };
        if !server.supports_document_symbols() {
            return;
        }
        // One question is enough: an answer that is on its way brings the
        // symbols the row needs too.
        if self
            .language_state
            .outline_request
            .as_ref()
            .is_some_and(|request| request.uri == uri)
        {
            return;
        }
        if server.request_document_symbol(&uri).is_ok() {
            self.language_state.outline_request = Some(OutlineRequest {
                uri,
                tab: Some(self.panes[front_tab(&self.groups)].tab),
                panel: false,
            });
        }
    }

    /// Shows the symbols of the open document.
    pub(crate) fn receive_the_document_symbols(
        &mut self,
        answer: Result<Vec<mobius_lsp::protocol::DocumentSymbol>, mobius_lsp::LspError>,
    ) -> bool {
        let Some(request) = self.language_state.outline_request.take() else {
            return false;
        };
        let Ok(symbols) = answer else {
            if request.panel {
                self.status = Some("语言服务器没有说出文档的大纲".to_owned());
            }
            return false;
        };
        let Some(path) = mobius_lsp::protocol::uri_to_path(&request.uri) else {
            return false;
        };
        // The symbols belong to the file the row above the text is about: they
        // are kept in its pane, and the row is worked out again.
        let mut kept = false;
        if let Some(tab) = request.tab
            && let Some(index) = self.tabs_state.tabs.index_of(tab)
            && self.panes.get(index).is_some_and(|pane| {
                pane.document
                    .as_ref()
                    .is_some_and(|document| document.path() == path)
            })
        {
            self.panes[index].symbols = symbols.clone();
            self.panes[index].crumb_line = None;
            self.refresh_crumbs_of(index);
            if index == front_tab(&self.groups)
                && let Some(picker) = self.search_state.quick_open.as_mut()
                && picker.mode() == quick_open::Mode::Symbols
            {
                picker.set_symbols(outline_entries(&path, &symbols));
            }
            kept = true;
        }
        if !request.panel {
            return kept;
        }
        let entries = outline_entries(&path, &symbols);
        let count = entries.len();
        self.take_the_keyboard_from_the_terminal();
        self.search_state.symbol_panel = Some(SymbolPanel::with_symbols(
            Vec::new(),
            entries,
            "大纲",
            Source::Outline,
            PlaceStyle::Line,
        ));
        self.status = Some(format!("文档里有 {count} 个符号"));
        true
    }

    /// Asks the server for the symbols of the workspace that match a name.
    pub(crate) fn request_the_workspace_symbols(&mut self, query: &str) {
        let Some(server) = self.language_state.server.as_ref() else {
            return;
        };
        if !server.supports_workspace_symbols() {
            return;
        }
        if self.language_state.workspace_symbol_request.is_some() {
            // One question is on its way. The name that was typed since then
            // is asked about when the answer comes.
            return;
        }
        let answer = server.request_workspace_symbol(query);
        match answer {
            Ok(_) => {
                self.language_state.workspace_symbol_request = Some(query.to_owned());
                self.language_state.workspace_symbol_asked = Some(query.to_owned());
            }
            Err(error) => self.status = Some(format!("语言服务器请求失败：{error}")),
        }
    }

    /// Puts the symbols of the workspace into the panel.
    pub(crate) fn receive_the_workspace_symbols(
        &mut self,
        answer: Result<Vec<mobius_lsp::protocol::SymbolInformation>, mobius_lsp::LspError>,
    ) -> bool {
        let Some(query) = self.language_state.workspace_symbol_request.take() else {
            return false;
        };
        let Ok(symbols) = answer else {
            self.status = Some("语言服务器没有回答".to_owned());
            return false;
        };
        // The answer belongs to the name that was asked about. A name that
        // was typed since then means that another answer is on its way.
        if self.language_state.workspace_symbol_asked.as_deref() != Some(query.as_str()) {
            return false;
        }
        let entries: Vec<SymbolEntry> = symbols
            .into_iter()
            .filter_map(|symbol| {
                let path = mobius_lsp::protocol::uri_to_path(&symbol.location.uri)?;
                Some(SymbolEntry {
                    path,
                    name: match symbol.container_name.as_ref() {
                        Some(container) => format!("{} · {}", symbol.name, container),
                        None => symbol.name.clone(),
                    },
                    kind: lsp::symbol_kind_of(symbol.kind),
                    line: symbol.location.range.start.line as usize + 1,
                    column: symbol.location.range.start.character as usize + 1,
                    depth: 0,
                })
            })
            .collect();
        let Some(panel) = self.search_state.symbol_panel.as_mut() else {
            return false;
        };
        panel.set_symbols(entries);
        // The status of the panel is the status of the window: the bar at
        // the bottom says what the list of the symbols holds, and the answer
        // of the server is part of that list.
        self.status = Some(panel.status().to_owned());
        // The name that is in the box may have grown while the answer was on
        // its way. The answer is about the old name, so the new one is asked
        // about now.
        let typed = panel.text().trim().to_owned();
        if !typed.is_empty() && typed != query {
            self.request_the_workspace_symbols(&typed);
        }
        true
    }

    /// Asks the server what is under the caret.
    ///
    /// The answer is drawn beside the caret: the person asked for it, so it
    /// is about the place the caret is in.
    pub(crate) fn request_hover(&mut self) {
        let caret = self.panes[front_tab(&self.groups)].editor.caret().0;
        self.request_the_hover_at(caret, None);
    }

    /// Asks the server what is under a place of the text.
    ///
    /// The place is a byte in the text. The point says where the answer is to
    /// be drawn: the pointer that asked for it, when it was the pointer that
    /// asked, and the caret when it was the key.
    pub(crate) fn request_the_hover_at(&mut self, offset: usize, point: Option<Point>) {
        if self.language_state.navigation_request.is_some() || self.language_state.hover_pending {
            self.status = Some("上一个语言请求还没有返回".to_owned());
            return;
        }
        let Some(uri) = self.uri_of_the_open_file() else {
            self.status = Some("没有打开的文件".to_owned());
            return;
        };
        let position =
            lsp::position_of(self.panes[front_tab(&self.groups)].editor.buffer(), offset);
        let Some(server) = self.language_state.server.as_ref() else {
            self.status = Some("没有语言服务器，无法显示悬浮提示".to_owned());
            return;
        };
        let params = serde_json::json!({ "textDocument": { "uri": uri }, "position": position });
        match server.request("textDocument/hover", params) {
            Ok(()) => {
                self.language_state.hover_pending = true;
                self.language_state.hover = None;
                self.language_state.hover_point = point;
            }
            Err(error) => self.status = Some(format!("语言服务器请求失败：{error}")),
        }
    }

    /// Asks the server what the call at the caret looks like.
    pub(crate) fn request_signature_help(&mut self) {
        let pane = &self.panes[front_tab(&self.groups)];
        let caret = pane.editor.caret().0;
        let uri = pane.document_uri.clone();
        self.language_state.signature_help.ask(
            self.language_state.server.as_ref(),
            uri.as_deref(),
            pane.editor.buffer(),
            caret,
        );
    }

    /// Asks the server what the call the caret is in looks like, after a
    /// character was typed.
    ///
    /// The tip appears when the person opens a call or moves on to the next
    /// parameter of it: those are the two moments at which the call changes.
    /// A character that changes nothing about the call is not asked about.
    pub(crate) fn signature_help_on_type(&mut self, typed: &str) {
        if !typed.ends_with('(') && !typed.ends_with(',') {
            return;
        }
        if self.language_state.signature_help.pending() {
            // A request is on its way. Asking again would only give a second
            // answer for a call that has already changed.
            return;
        }
        self.request_signature_help();
    }

    pub(crate) fn receive_hover_answer(&mut self, answer: serde_json::Value) {
        self.language_state.hover_pending = false;
        let contents = answer.get("contents").unwrap_or(&answer);
        self.language_state.hover = hover_text(contents).filter(|text| !text.trim().is_empty());
        if self.language_state.hover.is_none() {
            self.status = Some("这里没有悬浮提示".to_owned());
        }
    }

    /// Asks the server to format the file that is open.
    ///
    /// The answer comes later: it is put into the buffer by
    /// [`Self::apply_formatting`], when the window collects what the server
    /// has to say.
    pub(crate) fn request_format(&mut self) {
        if self.language_state.formatting.is_some() {
            // A request is already on its way. Asking again would make the
            // server work twice for one press of the key.
            return;
        }
        let Some(uri) = self.panes[front_tab(&self.groups)].document_uri.clone() else {
            self.status = Some("这个文件没有语言服务器，格式化不了".to_owned());
            return;
        };
        let editor = &self.panes[front_tab(&self.groups)].editor;
        let buffer = editor.buffer();
        let selection = editor.selection().range(buffer);
        let outcome = self.language_state.server.as_ref().map(|server| {
            if selection.is_empty() {
                server.request_formatting(&uri, 4, true)
            } else {
                server.request_range_formatting(
                    &uri,
                    mobius_lsp::protocol::Range {
                        start: lsp::position_of(buffer, selection.start.0),
                        end: lsp::position_of(buffer, selection.end.0),
                    },
                    4,
                    true,
                )
            }
        });
        match outcome {
            Some(Ok(())) => {
                // The version is the version of the text the request is
                // about: an answer that comes back for a text that has
                // changed since then does not fit the text that is there
                // now.
                self.language_state.formatting =
                    Some(self.panes[front_tab(&self.groups)].editor.version());
                self.status = Some("正在格式化…".to_owned());
            }
            Some(Err(error)) => {
                tracing::warn!("could not ask the server to format the file: {error}");
                self.status = Some(format!("格式化请求失败：{error}"));
            }
            None => self.status = Some("没有语言服务器，格式化不了".to_owned()),
        }
    }

    /// Puts the edits of a formatting answer into the buffer.
    ///
    /// The edits are one change of the document: they go in as one
    /// transaction, so one undo takes the whole formatting back.
    ///
    /// `sent_at` is the version of the text the request was made about: an
    /// answer for a text that has changed since then does not fit the text
    /// that is there now, and it is not put in.
    ///
    /// Returns whether the text changed.
    pub(crate) fn apply_formatting(&mut self, edits: Vec<TextEdit>, sent_at: u64) -> bool {
        if sent_at != self.panes[front_tab(&self.groups)].editor.version() {
            self.status = Some("文件在格式化期间变了，格式化结果没有用上".to_owned());
            return false;
        }
        let Some(changes) =
            lsp::formatting_changes(self.panes[front_tab(&self.groups)].editor.buffer(), &edits)
        else {
            self.status = Some("格式化结果对不上这个文件，没有改".to_owned());
            return false;
        };
        if changes.is_empty() {
            self.status = Some("这个文件已经排好了版".to_owned());
            // The text is formatted: the server says there is nothing to
            // change. It is not asked again until the text changes, or it
            // would keep saying the same thing and the file would keep being
            // written.
            self.settings_state.formatted_at =
                Some(self.panes[front_tab(&self.groups)].editor.version());
            return false;
        }
        if let Err(error) = self.panes[front_tab(&self.groups)]
            .editor
            .replace_edits(changes)
        {
            tracing::warn!("could not put the formatting in: {error}");
            self.status = Some(format!("格式化结果写不进去：{error}"));
            return false;
        }
        // The text is formatted now: it is not formatted again until it
        // changes.
        self.settings_state.formatted_at =
            Some(self.panes[front_tab(&self.groups)].editor.version());
        // The tab now says that it has changes that are not on disk, and the
        // server has to hear about the new text: its answers are about the
        // text that is on screen and not about the text as the file was
        // opened.
        self.sync_dirty_flags();
        self.tell_server_about_the_change();
        self.status = Some("已格式化".to_owned());
        true
    }

    /// How long a save waits for the server to say how the file is formatted.
    ///
    /// The formatting belongs **before** the write: a file that is written
    /// and then formatted and written again is written twice, and a file that
    /// is read in between is read in a shape nobody asked for. The wait is
    /// bounded because a save that waits for a server that will never answer
    /// is a save that never happens: after this long the file is written as it
    /// is, and the answer is put in when it comes.
    const THE_WAIT_FOR_THE_FORMATTING: Duration = Duration::from_millis(300);

    /// Formats a file before it is written, when the server will say how.
    ///
    /// Returns whether the text was changed. The answer is asked for and
    /// collected here, so the write that follows sees the formatted text:
    /// the file is written once, and what is written is what the server said.
    ///
    /// When the answer does not come in time, the tab is remembered in
    /// [`SettingsState::save_after_format`] and the file is written as it is.
    pub(crate) fn format_the_file_before_saving(&mut self, index: usize) -> bool {
        // The server only follows the document that is in front: a file in a
        // tab behind it has not been told to the server at all.
        if index != front_tab(&self.groups) {
            return false;
        }
        if self.panes[index].document_uri.is_none() {
            return false;
        }
        let supports = self
            .language_state
            .server
            .as_ref()
            .is_some_and(|server| server.supports_formatting());
        if !supports {
            return false;
        }
        let version = self.panes[index].editor.version();
        // A file that has just been formatted is not formatted again: the
        // server would say the same thing twice, and the second answer would
        // be a change of the text that nobody asked for.
        if self.settings_state.formatted_at == Some(version) {
            return false;
        }
        if !self.request_the_whole_document_format() {
            return false;
        }
        let deadline = Instant::now() + Self::THE_WAIT_FOR_THE_FORMATTING;
        loop {
            let answers = self
                .language_state
                .server
                .as_ref()
                .map(|server| server.drain_formattings())
                .unwrap_or_default();
            if !answers.is_empty() {
                let changed = self.handle_the_formatting_answers(answers);
                return changed;
            }
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        // The answer did not come: the file is written as it is now, and it
        // is written again when the answer arrives. The tab is named so that
        // the answer goes to the file that was saved.
        if let Some(tab) = self.tabs_state.tabs.tabs().get(index).map(|tab| tab.id) {
            self.settings_state.save_after_format = Some(tab);
        }
        false
    }

    /// Asks the server about the links, the folds and the colours of the
    /// document that is in front.
    ///
    /// The three answers are about the whole document, so the question is
    /// asked when the document is opened and after it is saved: a document
    /// that is being typed into is a document whose links and colours are
    /// about to be different again. The ask is kept from being repeated while
    /// one is on its way and for a moment after the last one.
    pub(crate) fn request_the_features_of_the_document(&mut self) {
        if !self.language_state.features_request.is_empty() {
            return;
        }
        if self
            .language_state
            .features_asked_at
            .is_some_and(|at| at.elapsed() < Duration::from_millis(500))
        {
            return;
        }
        let index = front_tab(&self.groups);
        let Some(uri) = self.panes[index].document_uri.clone() else {
            return;
        };
        let Some(server) = self.language_state.server.as_ref() else {
            return;
        };
        let tab = self.panes[index].tab;
        let mut asked = Vec::new();
        // The answers of the four requests come on one road; the query says
        // which one it is.
        if server.supports_document_links() && server.request_document_links(&uri).is_ok() {
            asked.push(mobius_lsp::DocumentQuery::Links);
        }
        if server.supports_folding_ranges() && server.request_folding_ranges(&uri).is_ok() {
            asked.push(mobius_lsp::DocumentQuery::FoldingRanges);
        }
        if server.supports_colors() && server.request_document_colors(&uri).is_ok() {
            asked.push(mobius_lsp::DocumentQuery::Colors);
        }
        if asked.is_empty() {
            return;
        }
        self.language_state.features_asked_at = Some(Instant::now());
        for query in asked {
            self.language_state
                .features_request
                .push((query, uri.clone(), tab));
        }
    }

    /// Takes the answers about the document that arrived.
    ///
    /// Returns whether something on screen changed.
    pub(crate) fn pump_the_document_answers(&mut self) -> bool {
        let answers = self
            .language_state
            .server
            .as_ref()
            .map(|server| server.drain_documents())
            .unwrap_or_default();
        let mut changed = false;
        for (query, answer) in answers {
            changed |= self.take_the_document_answer(query, answer);
        }
        changed
    }

    /// Puts one answer about the document where it belongs.
    fn take_the_document_answer(
        &mut self,
        query: mobius_lsp::DocumentQuery,
        answer: Result<serde_json::Value, mobius_lsp::LspError>,
    ) -> bool {
        use mobius_lsp::DocumentQuery;
        // The answer belongs to the oldest request that asked the same
        // question: the requests are answered in the order they are sent.
        let Some(position) = self
            .language_state
            .features_request
            .iter()
            .position(|(asked, _, _)| *asked == query)
        else {
            return false;
        };
        let (_, uri, tab) = self.language_state.features_request.remove(position);
        let Ok(value) = answer else {
            return false;
        };
        let Some(index) = self.tabs_state.tabs.index_of(tab) else {
            return false;
        };
        let still_the_same = self
            .panes
            .get(index)
            .is_some_and(|pane| pane.document_uri.as_deref() == Some(uri.as_str()));
        if !still_the_same {
            return false;
        }
        match query {
            DocumentQuery::Links => {
                let Ok(links) = mobius_lsp::protocol::read_document_links(value) else {
                    return false;
                };
                self.panes[index].links = links;
                true
            }
            DocumentQuery::FoldingRanges => {
                let Ok(ranges) = mobius_lsp::protocol::read_folding_ranges(value) else {
                    return false;
                };
                let after: Vec<(usize, usize)> = ranges
                    .iter()
                    .map(|range| (range.start_line as usize, range.end_line as usize))
                    .collect();
                let before = std::mem::take(&mut self.panes[index].server_folds);
                // The regions that came from the server the last time are
                // taken out before the new ones go in: an arrow that is not
                // there any more must not stay.
                self.panes[index].foldables.retain(|foldable| {
                    !before
                        .iter()
                        .any(|(start, end)| foldable.line == *start && foldable.end_line == *end)
                });
                self.panes[index].server_folds = after.clone();
                self.add_the_server_folds(index);
                true
            }
            DocumentQuery::Colors => {
                let Ok(colors) = mobius_lsp::protocol::read_color_information(value) else {
                    return false;
                };
                self.panes[index].colors = colors;
                true
            }
            DocumentQuery::SelectionRanges => {
                let Ok(ranges) = mobius_lsp::protocol::read_selection_ranges(value) else {
                    return false;
                };
                let Some(chain) = ranges.into_iter().next() else {
                    return false;
                };
                let version = self.panes[index].editor.version();
                self.panes[index].selection_chain = Some((version, chain.chain()));
                true
            }
        }
    }

    /// Says which colour the caret is on, when it is on one.
    ///
    /// The colour is written the way VS Code writes it, so that it can be
    /// read back into a document. It is said once, when the caret comes onto
    /// the colour: the same line on every move is a line nobody reads.
    ///
    /// Returns whether the state line changed.
    pub(crate) fn pump_the_color_under_the_caret(&mut self) -> bool {
        let index = front_tab(&self.groups);
        if self.panes[index].colors.is_empty() {
            if self.panes[index].shown_color.take().is_some() {
                return false;
            }
            return false;
        }
        let caret = self.panes[index].editor.caret().0;
        let found = {
            let buffer = self.panes[index].editor.buffer();
            self.panes[index].colors.iter().find_map(|information| {
                let start = lsp::offset_of(buffer, information.range.start)?;
                let end = lsp::offset_of(buffer, information.range.end)?;
                (caret >= start && caret <= end).then(|| information.color.channels())
            })
        };
        if found == self.panes[index].shown_color {
            return false;
        }
        self.panes[index].shown_color = found;
        let Some((red, green, blue, alpha)) = found else {
            return false;
        };
        self.status = Some(if alpha == 255 {
            format!("颜色 #{red:02x}{green:02x}{blue:02x}")
        } else {
            format!(
                "颜色 #{red:02x}{green:02x}{blue:02x}{alpha:02x}（不透明度 {}%）",
                (u32::from(alpha) * 100 / 255)
            )
        });
        true
    }

    /// Adds the regions the server says can be folded to the ones the syntax
    /// tree gives.
    ///
    /// A region the server gives that the tree gives too is one region: the
    /// arrow is not drawn twice.
    pub(crate) fn add_the_server_folds(&mut self, index: usize) {
        let pane = &mut self.panes[index];
        let server_folds = pane.server_folds.clone();
        if server_folds.is_empty() {
            return;
        }
        let buffer = pane.editor.buffer();
        let mut extra = Vec::new();
        for (start, end) in server_folds {
            if end <= start || end >= buffer.line_count() {
                continue;
            }
            if pane
                .foldables
                .iter()
                .any(|foldable| foldable.line == start && foldable.end_line == end)
            {
                continue;
            }
            let first = buffer.line_range(start);
            let last = buffer.line_range(end);
            extra.push(Foldable {
                origin: first.start.0,
                line: start,
                end_line: end,
                start: first.end.0,
                end: last.end.0,
            });
        }
        pane.foldables.extend(extra);
    }

    /// The chain of parts the caret is in, asking the server when it has not
    /// said them for this text yet.
    ///
    /// Returns `None` when the server does not do this, or does not answer in
    /// time: the selection is then grown by the syntax tree, the way it was
    /// before.
    pub(crate) fn the_chain_of_the_caret(&mut self) -> Option<Vec<mobius_lsp::protocol::Range>> {
        let index = front_tab(&self.groups);
        let version = self.panes[index].editor.version();
        if let Some((asked_at, chain)) = self.panes[index].selection_chain.as_ref()
            && *asked_at == version
        {
            return Some(chain.clone());
        }
        let uri = self.panes[index].document_uri.clone()?;
        let supports = self
            .language_state
            .server
            .as_ref()
            .is_some_and(|server| server.supports_selection_ranges());
        if !supports {
            return None;
        }
        if self.language_state.selection_request.is_some() {
            return None;
        }
        let caret = self.panes[index].editor.caret().0;
        let position = lsp::position_of(self.panes[index].editor.buffer(), caret);
        let asked = self
            .language_state
            .server
            .as_ref()
            .map(|server| server.request_selection_ranges(&uri, &[position]));
        if !matches!(asked, Some(Ok(_))) {
            return None;
        }
        self.language_state.selection_request = Some((uri, version));
        // The answer is waited for a short while: a selection that grows
        // after the person stopped asking is a selection that grew for no
        // reason.
        let deadline = Instant::now() + Duration::from_millis(120);
        while Instant::now() < deadline {
            self.pump_the_document_answers();
            if let Some((asked_at, chain)) = self.panes[index].selection_chain.as_ref()
                && *asked_at == version
            {
                self.language_state.selection_request = None;
                return Some(chain.clone());
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        self.language_state.selection_request = None;
        None
    }

    /// Asks the server to format the whole of the document that is in front.
    ///
    /// The selection is not part of the question: a save formats the file, not
    /// the part of it that happens to be selected.
    fn request_the_whole_document_format(&mut self) -> bool {
        if self.language_state.formatting.is_some() {
            // One request is already on its way: waiting for it is enough.
            return true;
        }
        let Some(uri) = self.panes[front_tab(&self.groups)].document_uri.clone() else {
            return false;
        };
        let version = self.panes[front_tab(&self.groups)].editor.version();
        let outcome = self
            .language_state
            .server
            .as_ref()
            .map(|server| server.request_formatting(&uri, 4, true));
        match outcome {
            Some(Ok(())) => {
                self.language_state.formatting = Some(version);
                true
            }
            Some(Err(error)) => {
                tracing::warn!("could not ask the server to format the file: {error}");
                false
            }
            None => false,
        }
    }

    /// Asks the server to format the line, when a character was typed that the
    /// server wants to hear about.
    ///
    /// The server says which characters it wants to hear about, and the
    /// editor asks about those and about nothing else: guessing would change
    /// the text of the document for nothing. A server that does not do this
    /// is asked once, and after that it is not asked again.
    pub(crate) fn format_on_type(&mut self, typed: &str) {
        if !self.settings_state.format_on_type {
            // The person turned it off: the server is not asked at all.
            return;
        }
        if self.language_state.on_type_off {
            return;
        }
        if self.language_state.on_type_formatting.is_some() {
            // A request is on its way. Its answer is about a text that has
            // changed since it was asked, and it will not be put in, so
            // asking again would only give a second answer that is not used
            // either.
            return;
        }
        let Some(character) = typed.chars().last() else {
            return;
        };
        let Some(uri) = self.panes[front_tab(&self.groups)].document_uri.clone() else {
            // A file with no server has nothing to ask.
            return;
        };
        let outcome = self.language_state.server.as_ref().map(|server| {
            if !lsp::wants_on_type(&server.on_type_triggers(), typed) {
                return None;
            }
            let caret = self.panes[front_tab(&self.groups)].editor.caret().0;
            let position =
                lsp::position_of(self.panes[front_tab(&self.groups)].editor.buffer(), caret);
            Some(server.request_on_type_formatting(&uri, position, &character.to_string(), 4, true))
        });
        let Some(Some(result)) = outcome else {
            return;
        };
        match result {
            Ok(()) => {
                // The version is the version of the text the request is
                // about: an answer that comes back for a text that has
                // changed since then does not fit the text that is there now.
                self.language_state.on_type_formatting =
                    Some(self.panes[front_tab(&self.groups)].editor.version());
            }
            Err(error) => {
                tracing::warn!("could not ask the server to format on type: {error}");
                // The server does not do this. It is said once, and the
                // server is not asked again.
                self.language_state.on_type_off = true;
                self.status = Some(format!("这个语言服务器不支持打完就格式化：{error}"));
            }
        }
    }

    /// Puts the edits of an on-type formatting into the buffer.
    ///
    /// The edits are one change of the document: they go in as one
    /// transaction, so one undo takes the whole thing back. Nothing is said
    /// when it works: the person is typing, and the text changing is the
    /// answer.
    ///
    /// `sent_at` is the version of the text the request was made about: an
    /// answer for a text that has changed since then does not fit the text
    /// that is there now, and it is not put in. That is not a mistake: the
    /// person simply kept typing.
    pub(crate) fn apply_on_type_formatting(&mut self, edits: Vec<TextEdit>, sent_at: u64) -> bool {
        if sent_at != self.panes[front_tab(&self.groups)].editor.version() {
            return false;
        }
        let Some(changes) =
            lsp::formatting_changes(self.panes[front_tab(&self.groups)].editor.buffer(), &edits)
        else {
            self.status = Some("打完就格式化的结果对不上这个文件，没有改".to_owned());
            return false;
        };
        if changes.is_empty() {
            return false;
        }
        if let Err(error) = self.panes[front_tab(&self.groups)]
            .editor
            .replace_edits(changes)
        {
            tracing::warn!("could not put the on-type formatting in: {error}");
            self.status = Some(format!("打完就格式化的结果写不进去：{error}"));
            return false;
        }
        self.sync_dirty_flags();
        self.tell_server_about_the_change();
        true
    }

    /// Handles the key that asks the language server what it offers to do
    /// about the place of the caret.
    ///
    /// Alt+Enter opens the list of the things the server offers, the way it
    /// does in the other editors. Ctrl+. is not used for it: that key
    /// cancels the turn of the agent.
    pub(crate) fn handle_action_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        if self.language_state.actions.is_some() {
            let mut actions = self
                .language_state
                .actions
                .take()
                .expect("the list is open");
            match key {
                Key::Named(NamedKey::Escape) => {
                    // The list closes and the editor takes the keyboard back.
                    self.status = Some("取消了代码操作".to_owned());
                    self.language_state.action_target = None;
                    return true;
                }
                Key::Named(NamedKey::ArrowDown) => {
                    actions.select_next();
                    self.language_state.actions = Some(actions);
                    return true;
                }
                Key::Named(NamedKey::ArrowUp) => {
                    actions.select_previous();
                    self.language_state.actions = Some(actions);
                    return true;
                }
                Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Tab) => {
                    self.apply_code_action(&actions);
                    return true;
                }
                _ => {
                    // The key was not one of the list: the list closes and
                    // the key goes on to the editor.
                }
            }
        }

        // Alt+Enter asks the server what it offers to do about the place of
        // the caret. Ctrl+Alt+Enter is the key that writes the approved
        // blocks of a proposed change into the buffer, so the control key
        // makes it another key: a change that is approved but never written
        // is not approved at all.
        if self.modifiers.alt_key() && !self.modifiers.control_key() && is_enter(key) {
            self.request_code_action();
            return true;
        }
        false
    }

    /// Asks the server what it offers to do about the place of the caret.
    ///
    /// The answer comes later: the window collects it and opens the list of
    /// the things the server offers.
    ///
    /// This is the question that is not split: every kind of the things the
    /// server has to say is asked for, and the list holds all of them.
    pub(crate) fn request_code_action(&mut self) {
        self.request_the_code_actions_of(TheKindOfAction::Everything);
    }

    /// Asks the server for the quick fixes of the place of the caret.
    ///
    /// A quick fix is the small repair of one mistake: "add the missing
    /// import", "change this type". VS Code asks for it with Ctrl+..
    ///
    /// It is asked for on its own, apart from the refactorings: the list the
    /// person picks from then holds only the quick fixes, and not the bigger
    /// things that change the code around it.
    pub(crate) fn request_the_quick_fix(&mut self) {
        self.request_the_code_actions_of(TheKindOfAction::QuickFix);
    }

    /// Asks the server for the refactorings of the place of the caret.
    ///
    /// A refactoring is the bigger change of the shape of the code: "pull
    /// this into a function", "rename this everywhere". VS Code asks for it
    /// with Ctrl+Shift+R.
    ///
    /// It is asked for on its own, apart from the quick fixes, for the same
    /// reason: the list holds what was asked for and nothing else.
    pub(crate) fn request_the_refactor(&mut self) {
        self.request_the_code_actions_of(TheKindOfAction::Refactor);
    }

    /// Asks the server what it offers to do about the place of the caret,
    /// and asks only for one kind of the things.
    ///
    /// The three ways in are one way: the kinds are the list that goes into
    /// the request (the `only` of the protocol), and a server is free to
    /// answer with the things of those kinds only.
    fn request_the_code_actions_of(&mut self, kind: TheKindOfAction) {
        let Some(uri) = self.panes[front_tab(&self.groups)].document_uri.clone() else {
            self.status = Some(format!("这个文件没有语言服务器，{}不了", kind.the_name()));
            return;
        };
        let caret = self.panes[front_tab(&self.groups)].editor.caret().0;
        let range = lsp::line_range(self.panes[front_tab(&self.groups)].editor.buffer(), caret);
        let diagnostics: Vec<_> = self
            .language_state
            .diagnostics
            .get(&uri)
            .into_iter()
            .flatten()
            .filter(|diagnostic| {
                diagnostic.range.start.line <= range.start.line
                    && diagnostic.range.end.line >= range.start.line
            })
            .cloned()
            .collect();
        let outcome =
            self.language_state.server.as_ref().map(|server| {
                server.request_code_action(&uri, range, &diagnostics, kind.the_kinds())
            });
        match outcome {
            Some(Ok(())) => {
                // 这些操作是关于哪个文件的，和那个文件当时是第几版：单子上的
                // 东西可能过很久才被选中。
                self.language_state.action_target =
                    Some((uri, self.panes[front_tab(&self.groups)].editor.version()));
                self.status = Some("正在问服务器这里能做什么…".to_owned());
            }
            Some(Err(error)) => {
                tracing::warn!("could not ask the server for code actions: {error}");
                self.status = Some(format!("{}请求失败：{error}", kind.the_name()));
            }
            None => self.status = Some(format!("没有语言服务器，{}不了", kind.the_name())),
        }
    }

    /// Does the thing the user picked from the list.
    pub(crate) fn apply_code_action(&mut self, actions: &ActionPopup) {
        let Some(action) = actions.selected_action() else {
            return;
        };
        self.do_the_code_action(action);
    }

    /// Does the thing the server offered.
    ///
    /// The server may keep the changes to itself and offer the thing by its
    /// name only: the whole thing is asked for again first.
    pub(crate) fn do_the_code_action(&mut self, action: &CodeAction) {
        // A thing the server cannot do is not done: the reason it gave is
        // said instead.
        if action.is_disabled() {
            self.status = Some(format!(
                "做不了：{}",
                action.the_reason().unwrap_or("服务器没有说为什么")
            ));
            return;
        }
        if action.needs_resolving() {
            self.ask_the_server_for_the_whole_action(action);
            return;
        }
        self.put_the_code_action_into_the_files(action);
    }

    /// Asks the server to say the whole of one thing it offered.
    ///
    /// The answer comes later: the window collects it and does the thing.
    pub(crate) fn ask_the_server_for_the_whole_action(&mut self, action: &CodeAction) {
        let outcome = self
            .language_state
            .server
            .as_ref()
            .map(|server| server.request_code_action_resolve(action));
        match outcome {
            Some(Ok(())) => {
                self.status = Some(format!("正在问服务器怎么做：{}", action.title));
            }
            Some(Err(error)) => {
                tracing::warn!("could not ask the server to say more about a code action: {error}");
                self.status = Some(format!("代码操作没问清楚：{error}"));
            }
            None => self.status = Some("没有语言服务器，这个操作做不了".to_owned()),
        }
    }

    /// Puts the changes of a code action into the files.
    ///
    /// A code action either brings edits of its own or runs a command; the
    /// first is put into the files, the second is given to the server.
    pub(crate) fn put_the_code_action_into_the_files(&mut self, action: &CodeAction) {
        let title = action.title.clone();
        if let Some(edit) = action.edit.as_ref() {
            // The operations belong to the file they were asked about, not to
            // the tab that happens to be on screen.
            let (uri, version) = match self.language_state.action_target.clone() {
                Some(target) => target,
                None => (
                    self.panes[front_tab(&self.groups)]
                        .document_uri
                        .clone()
                        .unwrap_or_default(),
                    self.panes[front_tab(&self.groups)].editor.version(),
                ),
            };
            let outcome = self.apply_workspace_edit(edit, &uri, version, "代码操作");
            match outcome.reason {
                Some(reason) => self.status = Some(reason),
                None => {
                    let mut message = format!("做了：{title}");
                    if outcome.files > 1 {
                        message.push_str(&format!("（改了 {} 个文件", outcome.files));
                        if outcome.written > 0 {
                            message.push_str(&format!(
                                "，其中 {} 个不在编辑器里，已写入磁盘",
                                outcome.written
                            ));
                        }
                        message.push('）');
                    }
                    self.status = Some(message);
                }
            }
            return;
        }
        if let Some(command) = action.command.as_ref() {
            let outcome =
                self.language_state.server.as_ref().map(|server| {
                    server.execute_command(&command.command, command.arguments.clone())
                });
            match outcome {
                Some(Ok(())) => self.status = Some(format!("让服务器去做：{title}")),
                Some(Err(error)) => {
                    tracing::warn!("could not run the command of the server: {error}");
                    self.status = Some(format!("命令没跑起来：{error}"));
                }
                None => self.status = Some("没有语言服务器，这个操作做不了".to_owned()),
            }
            return;
        }
        self.status = Some(format!("这个操作编辑器做不了：{title}"));
    }

    /// Asks the server to rename the thing at the caret.
    ///
    /// The answer comes later: it is put into the buffers by
    /// [`Self::apply_rename`], when the window collects what the server has
    /// to say.
    pub(crate) fn request_rename(&mut self, rename: &RenameBox) {
        let new_name = rename.text().to_owned();
        if new_name.is_empty() {
            self.status = Some("新名字不能是空的".to_owned());
            return;
        }
        if rename.is_unchanged() {
            self.status = Some("名字没有变，没有重命名".to_owned());
            return;
        }
        let Some(uri) = self.panes[front_tab(&self.groups)].document_uri.clone() else {
            self.status = Some("这个文件没有语言服务器，重命名不了".to_owned());
            return;
        };
        let position = lsp::position_of(
            self.panes[front_tab(&self.groups)].editor.buffer(),
            rename.start(),
        );
        let outcome = self
            .language_state
            .server
            .as_ref()
            .map(|server| server.request_rename(&uri, position, &new_name));
        match outcome {
            Some(Ok(())) => {
                // The version is the version of the text the request is
                // about: an answer that comes back for a text that has
                // changed since then does not fit the text that is there
                // now.
                self.language_state.renaming = Some(RenameRequest {
                    uri,
                    version: self.panes[front_tab(&self.groups)].editor.version(),
                    new_name,
                    old_name: rename.original().to_owned(),
                });
                self.status = Some("正在重命名…".to_owned());
            }
            Some(Err(error)) => {
                tracing::warn!("could not ask the server to rename: {error}");
                self.status = Some(format!("重命名请求失败：{error}"));
            }
            None => self.status = Some("没有语言服务器，重命名不了".to_owned()),
        }
    }

    /// Looks at what a rename is about to change, and waits for the user.
    ///
    /// Nothing is changed until the user says yes: the answer of the server
    /// may touch many places in many files, and that is not something that
    /// happens because a key was pressed.
    ///
    /// Returns whether there is something to wait for.
    pub(crate) fn apply_rename(&mut self, edit: WorkspaceEdit, request: &RenameRequest) -> bool {
        if request.version != self.panes[front_tab(&self.groups)].editor.version() {
            self.status = Some("文件在重命名期间变了，重命名的结果没有用上".to_owned());
            return false;
        }
        let summary = rename::summary_of(&edit);
        if summary.places == 0 {
            self.status = Some(format!("没有地方要改成 {}", request.new_name));
            return false;
        }
        let said = summary.say(&request.old_name, &request.new_name);
        // The places that change in the file that is open are worked out now:
        // the preview is a difference, not a number of places.
        let changes = {
            let pane = &self.panes[front_tab(&self.groups)];
            match pane.document_uri.clone() {
                Some(uri) => rename::changes_of(pane.editor.buffer(), &edit, &uri),
                None => Vec::new(),
            }
        };
        self.language_state.rename_preview = Some(RenamePreview {
            edit,
            request: request.clone(),
            summary,
            changes,
        });
        self.status = Some(format!("{said}。回车才改，Esc 取消"));
        true
    }

    /// Handles the keys while a rename waits for the user to say yes.
    ///
    /// The rename takes every key: nothing may happen behind it that the
    /// user cannot see.
    pub(crate) fn handle_rename_preview_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        if self.language_state.rename_preview.is_none() {
            return false;
        }
        match key {
            Key::Named(NamedKey::Enter) => {
                let Some(preview) = self.language_state.rename_preview.take() else {
                    return true;
                };
                self.apply_the_renaming(preview);
            }
            Key::Named(NamedKey::Escape) => {
                self.language_state.rename_preview = None;
                self.status = Some("取消了重命名".to_owned());
            }
            _ => {
                self.status = Some("回车才改，Esc 取消".to_owned());
            }
        }
        true
    }

    /// Asks the server for the whole text about the item that is picked.
    ///
    /// The server sends the items of a list with a short text about them, and
    /// the whole text is only asked for when the person looks at the item. An
    /// item is only asked about once.
    pub(crate) fn ask_to_resolve_the_picked_completion(&mut self) {
        let item = self
            .language_state
            .completion
            .as_ref()
            .and_then(|popup| popup.selected_item().cloned());
        let Some(item) = item else {
            return;
        };
        if item.documentation.is_some() {
            return;
        }
        if self.language_state.completion_asked.contains(&item.label) {
            return;
        }
        let Some(uri) = self.uri_of_the_open_file() else {
            return;
        };
        let asked = match self.language_state.server.as_ref() {
            Some(server) => server.request_completion_resolve(&uri, &item).is_ok(),
            None => false,
        };
        if asked {
            self.language_state.completion_asked.push(item.label);
        }
    }

    /// Asks the server for its completions when a character that the server
    /// named was typed.
    ///
    /// The server says which characters it wants to hear about — a dot, a
    /// colon — and the editor asks as soon as one of them is typed. Without
    /// this the list is only there when the person presses Ctrl+Space, and
    /// the hand that is typing has to learn another key.
    pub(crate) fn completion_on_type(&mut self, typed: &str) {
        let Some(character) = typed.chars().last() else {
            return;
        };
        let wanted = self
            .language_state
            .server
            .as_ref()
            .is_some_and(|server| server.wants_the_character(&character.to_string()));
        if !wanted {
            return;
        }
        self.request_completion(lsp::CompletionTrigger::TriggerCharacter(character));
    }

    pub(crate) fn diagnostic_rows(&self) -> Vec<SideBarRow> {
        if self.language_state.diagnostics.is_empty() {
            if self.tasks_state.problems.is_empty() {
                return vec![sidebar::Row::text("没有问题", "语言服务器尚未报告诊断")];
            }
            let from_tasks = self.the_rows_of_the_problems_of_the_tasks();
            if from_tasks.is_empty() {
                // There **are** problems, the filter just hid them all.
                return vec![sidebar::Row::text(
                    "没有匹配的问题",
                    "筛选条件把它们都挡掉了",
                )];
            }
            return from_tasks;
        }
        // The filter narrows the diagnostics down before they are grouped: a
        // file whose problems are all filtered out is not a file in the list.
        let kept = self.layout_state.problem_filter.filter(
            self.language_state.diagnostics.iter(),
            |diagnostic: &mobius_lsp::protocol::Diagnostic| diagnostic.message.as_str(),
        );
        let mut rows = Vec::new();
        if kept.is_empty() {
            rows.push(sidebar::Row::text(
                "没有匹配的问题",
                "筛选条件把它们都挡掉了",
            ));
        } else {
            let mut groups: Vec<_> = kept.iter().collect();
            groups.sort_by_key(|(left, _)| *left);
            for (uri, diagnostics) in groups {
                let path = mobius_lsp::protocol::uri_to_path(uri);
                let title = path
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .and_then(|name| name.to_str())
                    .unwrap_or(uri);
                rows.push(sidebar::Row::text(title, diagnostics.len().to_string()));
                for diagnostic in diagnostics {
                    let line = diagnostic.range.start.line as usize + 1;
                    let mut detail = format!("第 {line} 行");
                    // The server may say that the thing is old, or that it is not
                    // needed: the person has to know that.
                    for tag in diagnostic.tags.iter().flatten() {
                        let name = match tag {
                            1 => "不需要",
                            2 => "已废弃",
                            _ => continue,
                        };
                        detail.push_str(&format!(" · {name}"));
                    }
                    let mut row = sidebar::Row::text(diagnostic.message.clone(), detail);
                    row.depth = 1;
                    if let Some(path) = &path {
                        row.action = SideBarAction::OpenFileAt {
                            path: path.clone(),
                            line,
                        };
                    }
                    rows.push(row);
                    // The places that belong to the problem are rows of their
                    // own: they are places the person can go to.
                    for related in diagnostic.related_information.iter().flatten() {
                        let related_path = mobius_lsp::protocol::uri_to_path(&related.location.uri);
                        let related_line = related.location.range.start.line as usize + 1;
                        let name = related_path
                            .as_ref()
                            .and_then(|path| path.file_name())
                            .and_then(|name| name.to_str())
                            .unwrap_or(&related.location.uri)
                            .to_owned();
                        let mut row = sidebar::Row::text(
                            related.message.clone(),
                            format!("{name} 第 {related_line} 行"),
                        );
                        row.depth = 2;
                        if let Some(path) = &related_path {
                            row.action = SideBarAction::OpenFileAt {
                                path: path.clone(),
                                line: related_line,
                            };
                        }
                        rows.push(row);
                    }
                }
            }
        }
        // The problems that a task found are problems too: they are in the
        // same panel, and they are places the person can go to.
        rows.extend(self.the_rows_of_the_problems_of_the_tasks());
        rows
    }

    /// Starts the work of making the index of the project in vectors.
    ///
    /// The work is done on a thread of its own: it reads the whole project
    /// and asks the backend for a vector of every block of it, and that
    /// takes long enough that the window must not wait for it. The files
    /// that did not change keep the vectors they had, so the work is done
    /// once and then only for what moved.
    ///
    /// The index of a whole project is the heavy work of the editor, and it
    /// is done **in a program of its own** ([ADR-0013] §3): a batch of
    /// embeddings holds the graphics card for seconds, and a driver that
    /// crashes must not take the unsaved work with it. When the program
    /// cannot be started, the index is built in the editor after all, and the
    /// person is told that it was.
    pub(crate) fn start_the_semantic_index(&mut self) {
        let roots = self.the_roots_to_search();
        if roots.is_empty() {
            return;
        }
        let shared = self.search_state.semantic_index.clone();
        // The file the index is written to. It is known here and not in the
        // thread, because the thread does not have the window.
        let path = self.the_path_of_the_semantic_index();
        // The index is background work: the thread asks the scheduler of the
        // device before it reads another file, and waits when the frame has
        // no room for it.
        let gate = self.gpu_gate.clone();
        // The model of the vectors is worked out before the thread starts: the
        // thread does not have the settings of the person.
        let backend = ai_endpoints::the_embedding_backend_on(
            &self.settings_state.user_settings,
            self.agent_state.device_state,
        );
        // Where the vectors come from, in the words of the program that is
        // started: the address of the endpoint and the model to ask for.
        let endpoint = ai_endpoints::the_endpoint_of_the_semantic_index(
            &self.settings_state.user_settings,
            self.agent_state.device_state,
        );
        // The file the program of the index writes down, and the editor reads
        // back.
        let building = index_process::the_file_of_the_building_index(path.as_deref());
        let wake = self.background_wake();
        std::thread::spawn(move || {
            let started_at = Instant::now();
            let mut guard = shared.lock();
            // An index of another project is of no use here: the project the
            // panel searches is the one the index is made of. The same goes
            // for an index of another model.
            let stale = guard
                .as_ref()
                .map(|index| {
                    index.roots() != roots.as_slice()
                        || (backend.dimensions() > 0 && index.dimensions() != backend.dimensions())
                })
                .unwrap_or(true);
            let mut ask = || {
                gate.wait_for(
                    mobius_render::Layer::Background,
                    crate::search::INDEX_FILE_COST_MS,
                );
                true
            };
            // Why the index could not be built the way it should have been.
            let mut problem: Option<String> = None;
            if stale {
                // The index is built in a program of its own. When that does
                // not work, it is built here after all: an index that is
                // built late is better than no index at all.
                let built = index_process::build_the_index_in_another_process(
                    &roots,
                    &endpoint.address,
                    &endpoint.model,
                    &building,
                )
                .and_then(|()| {
                    mobius_workspace::semantic::SemanticIndex::load_from(&building)
                        .map_err(|error| format!("索引读不回来：{error}"))
                });
                match built {
                    Ok(index) => *guard = Some(index),
                    Err(reason) => {
                        // The reason is kept and said at the end: the reason
                        // why the index could not be written down is more
                        // important than the reason why it was built here.
                        problem = Some(format!("语义索引是在编辑器里建的（{reason}）"));
                        *guard = Some(mobius_workspace::semantic::SemanticIndex::build_with_gate(
                            &roots,
                            backend.as_ref(),
                            &mut ask,
                        ));
                    }
                }
            } else if let Some(index) = guard.as_mut() {
                index.refresh_with_gate(&roots, backend.as_ref(), &mut ask);
            }
            // The index is written down: the next run of the editor does not
            // have to read the whole project again. It is written here, on
            // this thread, because writing it on the thread of the window
            // would make the window wait for a file of a few megabytes.
            if let Some(path) = path
                && let Some(index) = guard.as_ref()
                && let Err(error) = index.save_to(&path)
                && problem.is_none()
            {
                problem = Some(format!("语义索引没有写下来：{error}"));
            }
            // What the work was, and how long it took: the facts and nothing
            // else ([ADR-0013] §6).
            let tokens = guard.as_ref().map(|index| index.tokens()).unwrap_or(0);
            shared.say_the_work(
                telemetry::Work::new("embedding", endpoint.place)
                    .worth(tokens)
                    .took(started_at.elapsed().as_millis() as u64),
            );
            shared.say_the_problem(problem);
            drop(guard);
            if let Some(wake) = wake {
                wake();
            }
        });
    }

    /// The file the index of the meaning is written to.
    ///
    /// It is in the folder of the cache of the project it belongs to: every
    /// project has a cache of its own, so opening another project does not
    /// throw this one away.
    pub(crate) fn the_path_of_the_semantic_index(&self) -> Option<PathBuf> {
        let settings = self.settings_state.settings_path.as_ref()?;
        let roots = self.the_roots_to_search();
        let folder = mobius_workspace::cache::the_folder_of(settings, &roots)?;
        Some(folder.join(mobius_workspace::semantic::THE_FILE))
    }
}
