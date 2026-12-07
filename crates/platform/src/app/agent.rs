// The agent behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// Sets how the agent endpoint is started.
    ///
    /// Without this, the endpoint is taken from the environment. Setting it
    /// explicitly lets a caller point the editor at a different endpoint
    /// without touching the process environment.
    pub fn set_endpoint(&mut self, settings: EndpointSettings) {
        self.agent_state.endpoint = Some(settings);
    }

    /// Reads back what the agent did in the runs before this one.
    ///
    /// The history is a file of its own: the endpoint may be gone, but what
    /// it did is still there to be read. A file that is not there is the
    /// first run, and there is nothing to put back.
    pub fn resume_the_agent_history(&mut self) {
        let Some(path) = agent_history::user_path() else {
            return;
        };
        self.agent_state.agent_history_path = Some(path.clone());
        let history = agent_history::read(&path);
        if history.executions.is_empty() {
            return;
        }
        let count = history.executions.len();
        self.agent_state.agent_history = Some(history);
        self.status = Some(format!("恢复了 {count} 次 Agent 执行记录"));
    }

    /// The history of the agent, when it was read back.
    pub fn agent_history(&self) -> Option<&agent_history::History> {
        self.agent_state.agent_history.as_ref()
    }

    /// Shows what the agent did in the runs before this one.
    ///
    /// The history is read back when the editor starts, and it is shown when
    /// the person asks for it: a list that is always on screen is a list
    /// nobody reads.
    pub(crate) fn show_the_agent_history(&mut self) {
        let Some(history) = self.agent_state.agent_history.clone() else {
            self.status = Some("没有可看的执行记录".to_owned());
            return;
        };
        if history.executions.is_empty() {
            self.status = Some("没有可看的执行记录".to_owned());
            return;
        }
        // The text goes into the panel of the agent, so it is shown where the
        // rest of the conversation is.
        let mut body = String::from("执行历史\n");
        for execution in history.newest_first() {
            body.push_str(&format!(
                "\n{} · {}\n{}",
                execution.started_at,
                if execution.stop_reason.is_empty() {
                    "结束原因不明".to_owned()
                } else {
                    execution.stop_reason.clone()
                },
                if execution.prompt.is_empty() {
                    "（没有记录问题）".to_owned()
                } else {
                    execution.prompt.clone()
                }
            ));
            if !execution.answer.is_empty() {
                body.push_str(&format!("\n回答：{}", execution.answer));
            }
            if let Some(usage) = execution.usage {
                let mut parts = Vec::new();
                if let Some(input) = usage.input {
                    parts.push(format!("输入 {input}"));
                }
                if let Some(output) = usage.output {
                    parts.push(format!("输出 {output}"));
                }
                if let Some(total) = usage.total {
                    parts.push(format!("共 {total}"));
                }
                if !parts.is_empty() {
                    body.push_str(&format!("\ntokens {}", parts.join(" · ")));
                }
            }
            if !execution.timeline.is_empty() {
                body.push_str("\n轨迹");
                for entry in &execution.timeline {
                    body.push_str(&format!("\n[{}] {}", entry.kind, entry.detail));
                }
            }
        }
        self.agent_state.agent_history_text = Some(body);
        if !self.agent_state.agent_panel_open {
            self.toggle_agent_panel();
        }
        self.status = Some(format!(
            "显示了 {} 次执行记录",
            history.executions.len()
        ));
    }

    /// Remembers one execution of the agent.
    ///
    /// It is called when a turn ends: the turn is finished, so what it did
    /// is a fact and can be written down.
    pub fn remember_the_execution(&mut self, execution: agent_history::Execution) {
        let Some(path) = self.agent_state.agent_history_path.clone() else {
            return;
        };
        let mut history = self.agent_state.agent_history.take().unwrap_or_default();
        history.push(execution);
        let written = agent_history::write(&path, &history);
        self.agent_state.agent_history = Some(history);
        if let Err(said) = written {
            self.note(&format!("执行记录写不进去：{said}"));
        }
    }

    /// The agent's transcript so far.
    pub fn agent_transcript(&self) -> String {
        self.agent_state.agent
            .as_ref()
            .map(|session| session.panel().transcript.clone())
            .unwrap_or_default()
    }

    /// Collects the agent's output. Returns `true` when something arrived.
    pub fn pump_agent(&mut self) -> bool {
        // Whether the turn was running before the events came in: a turn
        // that has just ended is a turn that can be written down.
        let was_running = self.agent_state.agent
            .as_ref()
            .map(|session| session.is_running())
            .unwrap_or(false);
        let arrived = match self.agent_state.agent.as_mut() {
            Some(session) => {
                // The clock of the turn moves on its own, so it is worked out
                // every time the panel is looked at.
                session.panel_mut().refresh_the_clock();
                session.pump()
            }
            None => false,
        };
        if arrived {
            self.note_new_diff();
        }
        if was_running {
            self.remember_the_finished_turn();
            self.remember_the_work_of_the_question();
            self.take_the_generated_message();
        }
        arrived
    }

    /// Writes down what a question of the agent was worth.
    ///
    /// It is called when the turn ends. The facts and nothing else: the kind
    /// of work, where it went, how many tokens it was, how long it took and
    /// whether it was called off ([ADR-0013] §6).
    pub(crate) fn remember_the_work_of_the_question(&mut self) {
        let Some(turn) = self.agent_state.agent_turn.take() else {
            return;
        };
        let (tokens, cancelled) = match self.agent_state.agent.as_ref() {
            Some(session) => {
                let panel = session.panel();
                // The number the endpoint gave is the real one; the count of
                // the editor is what there is when the endpoint said nothing.
                let tokens = panel
                    .usage
                    .and_then(|usage| usage.total)
                    .map(|total| total as usize)
                    .unwrap_or(turn.tokens);
                // A turn that ended without an answer was called off.
                (tokens, panel.transcript.trim().is_empty())
            }
            None => (turn.tokens, true),
        };
        let work = telemetry::Work::new("question", ai_endpoints::the_place_of_the_questions())
            .worth(tokens)
            .took(turn.started_at.elapsed().as_millis() as u64);
        let work = if cancelled { work.called_off() } else { work };
        self.settings_state.telemetry.record(work.to_event("ai.question"));
    }

    /// Writes down what a turn of the agent did.
    ///
    /// It is called when the turn ends. The turn is over, so what it did is a
    /// fact, and the fact is worth keeping: the endpoint may go away, and
    /// what it did should not go with it.
    pub(crate) fn remember_the_finished_turn(&mut self) {
        let Some(session) = self.agent_state.agent.as_ref() else {
            return;
        };
        if session.is_running() {
            return;
        }
        let panel = session.panel();
        if panel.transcript.is_empty() && panel.current_prompt.is_empty() {
            return;
        }
        let execution = agent_history::Execution {
            started_at: session.started_at_text(),
            prompt: panel.current_prompt.clone(),
            answer: panel.transcript.clone(),
            stop_reason: panel
                .last_stop_reason
                .map(|reason| format!("{reason:?}"))
                .unwrap_or_default(),
            usage: panel.usage.map(|usage| agent_history::Usage {
                input: usage.input,
                output: usage.output,
                total: usage.total,
            }),
            timeline: panel
                .timeline()
                .iter()
                .map(|entry| agent_history::TimelineEntry {
                    kind: format!("{:?}", entry.kind),
                    detail: entry.detail.clone(),
                    at: entry.at.map(|at| at.as_millis() as u64),
                })
                .collect(),
        };
        self.remember_the_execution(execution);
    }

    /// The unified diff the agent sent for a path.
    pub(crate) fn patch_for(&self, path: &str) -> Option<String> {
        let session = self.agent_state.agent.as_ref()?;
        session.panel().patches.get(path).cloned()
    }

    /// Rebuilds the list of context the user can pick from.
    ///
    /// The list is rebuilt whenever the state it describes changes: a tab
    /// was opened, the selection moved, the file that is open changed.
    ///
    /// What the list holds is a snapshot ([ADR-0014]): the pieces are
    /// bounded, they say why they are in there, and they are cut down to the
    /// budget before they are offered. The file that is open is read around
    /// the caret and not from the top to the bottom.
    pub fn refresh_agent_context(&mut self) {
        if self.agent_state.agent.is_none() {
            return;
        }
        let front = front_tab(&self.groups);
        let mut files: Vec<(String, &Editor, bool)> = Vec::new();
        if let Some(pane) = self.panes.get(front)
            && let Some(document) = pane.document.as_ref()
        {
            files.push((document.display_path(), &pane.editor, pane.kept_out));
        }
        for (index, pane) in self.panes.iter().enumerate() {
            if index == front {
                continue;
            }
            let Some(document) = pane.document.as_ref() else {
                continue;
            };
            files.push((document.display_path(), &pane.editor, pane.kept_out));
        }
        let current = files
            .first()
            .map(|(path, editor, kept_out)| context::OpenFile {
                path,
                editor,
                kept_out: *kept_out,
            });
        let others: Vec<context::OpenFile<'_>> = files
            .iter()
            .skip(1)
            .map(|(path, editor, kept_out)| context::OpenFile {
                path,
                editor,
                kept_out: *kept_out,
            })
            .collect();
        let diagnostics = self
            .panes
            .get(front)
            .and_then(|pane| pane.document_uri.as_ref())
            .and_then(|uri| self.language_state.diagnostics.get(uri))
            .map(|list| {
                list.iter()
                    .take(context::DIAGNOSTIC_LINES)
                    .map(|diagnostic| {
                        format!(
                            "第 {} 行：{}",
                            diagnostic.range.start.line as usize + 1,
                            diagnostic.message
                        )
                    })
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default();

        let snapshot = context::build_snapshot(
            current.as_ref(),
            &others,
            &diagnostics,
            &codeweaver_context::BudgetPolicy::default(),
            &mut self.agent_state.context_cache,
            &|text| self.settings_state.secrets.mask(text),
        );
        // The mark of the snapshot is kept: the routing table reads it when
        // the context is about to be sent ([ADR-0014] §5).
        self.agent_state.context_is_local_only = snapshot.local_only;
        let material = self.agent_state.pending_material.clone();
        let Some(session) = self.agent_state.agent.as_mut() else {
            return;
        };
        session.panel_mut().set_context(snapshot);
        // The material of the question that is being asked is part of the
        // context: it is shown in the panel and it travels with the question.
        if !material.is_empty() {
            session.panel_mut().add_context(material);
        }
    }

    /// Chooses or unchooses one piece of context.
    pub fn toggle_agent_context(&mut self, index: usize) {
        let Some(session) = self.agent_state.agent.as_mut() else {
            return;
        };
        let id = session
            .panel()
            .context
            .get(index)
            .map(|item| item.id.clone());
        if let Some(id) = id {
            session.panel_mut().toggle_context(&id);
        }
    }

    /// The change the agent proposed for the file that is open.
    ///
    /// The agent names a file the way it sees it — relative to the project,
    /// with forward slashes — while the editor knows it by the path it opened
    /// it with. The two names are put together here, so that a change
    /// proposed for `src/app.rs` is found for the file the editor has open.
    pub(crate) fn open_proposal(&self) -> Option<String> {
        let open = self.open_path()?;
        let paths = self.open_paths();
        let session = self.agent_state.agent.as_ref()?;
        let proposed: Vec<String> = session
            .panel()
            .pending_diffs
            .iter()
            .map(|proposal| proposal.path.clone())
            .collect();
        paths::proposal_for_open_file(&proposed, &open, &paths)
    }

    /// Decides about one block of the proposed change.
    ///
    /// Returns whether there was a change to decide about: a key that means
    /// nothing when no change is waiting is left to the editor.
    pub(crate) fn decide_hunk(&mut self, index: usize, decision: HunkDecision) -> bool {
        let Some(path) = self.open_proposal() else {
            return false;
        };
        let Some(session) = self.agent_state.agent.as_mut() else {
            return false;
        };
        let Some(proposal) = session.panel().diff_for(&path) else {
            return false;
        };
        if index >= proposal.hunks.len() {
            return false;
        }
        session.panel_mut().decide_hunk(&path, index, decision);
        true
    }

    /// Decides about every block of the proposed change.
    pub(crate) fn decide_whole_file(&mut self, decision: HunkDecision) -> bool {
        let Some(path) = self.open_proposal() else {
            return false;
        };
        let Some(session) = self.agent_state.agent.as_mut() else {
            return false;
        };
        if session.panel().diff_for(&path).is_none() {
            return false;
        }
        session.panel_mut().decide_all_hunks(&path, decision);
        true
    }

    /// Handles the keys that drive the agent.
    ///
    /// Returns `true` when the key belonged to the agent, so the caller does
    /// not also feed it to the editor.
    pub(crate) fn handle_agent_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        let control = self.modifiers.control_key();
        let alt = self.modifiers.alt_key();
        if !control && !alt {
            return false;
        }

        // Ctrl+Alt+Enter writes the approved blocks into the buffer.
        if control && alt && matches!(key, Key::Named(NamedKey::Enter)) {
            if self.panels_state.pending_diff.is_some() {
                self.apply_pending_diff();
                return true;
            }
            return false;
        }

        let Some(letter) = key_letter(key) else {
            return false;
        };
        let letter = letter.to_ascii_lowercase();

        // Ctrl+Alt+A allows the pending permission, Ctrl+Alt+N denies it.
        //
        // A permission and a proposed change never wait at the same time: the
        // agent asks for permission before it proposes anything, and the
        // answer to a permission is the one thing it is waiting for. So the
        // same two keys serve both, and the one that is actually waiting
        // gets them.
        if control && alt {
            let waiting_for_permission = self.agent_state.agent
                .as_ref()
                .and_then(|session| session.panel().pending_permission())
                .is_some();
            if waiting_for_permission {
                let option = match letter {
                    'a' => Some("allow"),
                    'n' => Some("reject"),
                    _ => None,
                };
                if let (Some(option), Some(session)) = (option, self.agent_state.agent.as_mut()) {
                    if let Err(error) = session.answer_permission(option) {
                        tracing::warn!("could not answer the permission request: {error}");
                    }
                    return true;
                }
                return false;
            }
        }

        // The keys that decide about a proposed change. They only act when
        // there is a change waiting for the open file; a key that means
        // nothing is left to the editor.
        if control && alt {
            // Ctrl+Alt+1..9 pick the block the next keys act on.
            let handled = match letter {
                '1'..='9' => {
                    let index = letter.to_digit(10).unwrap_or(1) as usize - 1;
                    self.select_hunk(index)
                }
                // Ctrl+Alt+0 approves the whole file, Ctrl+Alt+Q rejects it.
                '0' => self.decide_whole_file(HunkDecision::Approved),
                'q' => self.decide_whole_file(HunkDecision::Rejected),
                // Ctrl+Alt+C picks the next piece of context in and out.
                'c' => self.cycle_agent_context(),
                // Ctrl+Alt+K keeps the buffer's side of a conflict,
                // Ctrl+Alt+J takes the agent's.
                'k' => self.settle_conflict(codeweaver_diff::Choice::Ours),
                'j' => self.settle_conflict(codeweaver_diff::Choice::Theirs),
                // Ctrl+Alt+A approves the picked block, Ctrl+Alt+N rejects
                // it. The same two keys answer a permission request, because
                // approving a change and allowing a tool feel the same to
                // the hand.
                'a' => self.decide_selected_hunk(HunkDecision::Approved),
                'n' => self.decide_selected_hunk(HunkDecision::Rejected),
                _ => false,
            };
            if handled {
                return true;
            }
        }

        if !control {
            return false;
        }

        match letter {
            // Ctrl+. cancels the running turn.
            '.' => {
                if let Some(session) = self.agent_state.agent.as_mut()
                    && let Err(error) = session.cancel()
                {
                    tracing::warn!("could not cancel the turn: {error}");
                }
                true
            }
            _ => false,
        }
    }

    /// Whether the code around the caret may go where the completion
    /// endpoint is.
    pub(crate) fn the_completion_may_leave_with(&self, router: &codeweaver_inference::Router) -> bool {
        if !self.the_front_file_is_kept_out() {
            return true;
        }
        router
            .choose(
                codeweaver_inference::Task::Completion,
                codeweaver_inference::Privacy::LocalOnly,
                self.agent_state.device_state,
            )
            .is_ok()
    }

    pub(crate) fn agent_endpoint(&self) -> Result<EndpointSettings, String> {
        if let Some(endpoint) = &self.agent_state.endpoint {
            return Ok(endpoint.clone());
        }
        EndpointSettings::from_user_settings(&self.settings_state.user_settings)?
            .or_else(EndpointSettings::from_env)
            .ok_or_else(|| "请在设置 → 用户 → AI 中填写 ACP 启动命令和启动参数。".to_owned())
    }

    /// Shows or hides the panel of the agent.
    pub(crate) fn toggle_agent_panel(&mut self) {
        self.agent_state.agent_panel_open = !self.agent_state.agent_panel_open;
        self.agent_state.agent_input_focused = self.agent_state.agent_panel_open;
        // The panel shows what is going to be sent, so the list is made when
        // the panel opens and not only when a prompt is sent.
        if self.agent_state.agent_panel_open {
            self.refresh_agent_context();
        }
        self.status = Some(if self.agent_state.agent_panel_open {
            let ready = if self.agent_state.agent.is_some() {
                Ok(())
            } else {
                self.agent_endpoint().map(|_| ())
            };
            match ready {
                Ok(()) => "AI 对话已打开，输入问题后按 Enter 发送".to_owned(),
                Err(error) => error,
            }
        } else {
            "Agent 面板收起了".to_owned()
        });
        self.save_session();
    }

    /// Starts an agent turn with the editor's current text as the prompt.
    ///
    /// The text the user chose as context travels with the prompt as
    /// separate blocks, so the agent knows which is the request and which is
    /// the material.
    pub fn start_agent_turn(&mut self) {
        // A turn of the agent is a thing to watch: the panel opens itself so
        // that what the agent says is not said to a closed panel.
        self.agent_state.agent_panel_open = true;
        let prompt = self.panes[front_tab(&self.groups)].editor.text();
        self.start_agent_turn_with_prompt(prompt);
    }

    /// Starts an agent turn with a question written by the user.
    pub(crate) fn start_agent_turn_with_prompt(&mut self, prompt: String) -> bool {
        self.agent_state.agent_panel_open = true;
        // The answer of this turn is not the message of a commit: the box
        // that asks for one is not waiting for it.
        self.git_state.waiting_for_the_message = false;
        if prompt.trim().is_empty() {
            self.agent_state.agent_error = Some("请输入问题后再发送".to_owned());
            return false;
        }

        if self.agent_state.agent.is_none() {
            if self.agent_state.starting_agent.is_some() {
                // The session is coming up. The question waits for it, and a
                // newer question replaces the one that was waiting.
                if let Some(starting) = self.agent_state.starting_agent.as_mut() {
                    starting.question = Some(prompt);
                    starting.submitted_draft = None;
                }
                self.status = Some("agent 正在启动…".to_owned());
                return false;
            }
            let mut settings = match self.agent_endpoint() {
                Ok(settings) => settings,
                Err(error) => {
                    self.agent_state.agent_error = Some(error);
                    return false;
                }
            };
            // The agent works in the directory of the open file, so its
            // context is the file the user is actually looking at.
            if !self.settings_state.user_settings.text(agent::CWD).is_some_and(|cwd| !cwd.trim().is_empty())
                && let Some(document) = self.panes[front_tab(&self.groups)].document.as_ref()
                && let Some(directory) = document.path().parent()
            {
                settings.cwd = directory.to_path_buf();
            }
            // The endpoint is started on a thread of its own: a program that
            // has to start a runtime is a wait the window cannot take.
            let (sender, result) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(AgentSession::start(&settings).map_err(|error| error.to_string()));
            });
            self.agent_state.starting_agent = Some(StartingAgent {
                submitted_draft: None,
                result,
                question: Some(prompt),
            });
            self.agent_state.agent_error = None;
            self.status = Some("agent 正在启动…".to_owned());
            return false;
        }

        self.send_agent_prompt(&prompt)
    }

    pub(crate) fn send_agent_prompt(&mut self, prompt: &str) -> bool {
        // The files the user may send travel with the question, and the list
        // is up to date before it is read.
        self.refresh_agent_context();
        if self.agent_state.agent.is_none() {
            return false;
        }
        // The door of the privacy: a context that is marked "only this
        // machine" does not go to an endpoint that is somewhere else.
        if !self.the_context_may_leave() {
            return false;
        }
        let context = self.chosen_context();
        let Some(session) = self.agent_state.agent.as_mut() else {
            return false;
        };
        match session.start_prompt_with_context(prompt, &context) {
            Ok(()) => {
                // The material has gone out with the question: it is not
                // added to the next one.
                self.agent_state.pending_material.clear();
                self.agent_state.agent_error = None;
                // The question is on its way: what it was worth and when it
                // went out are kept, so that the work can be written down
                // when the turn ends ([ADR-0013] §6).
                let tokens: usize = context.iter().map(|item| item.piece.tokens()).sum();
                self.agent_state.agent_turn = Some(AgentTurn {
                    started_at: Instant::now(),
                    tokens: tokens + codeweaver_text::token_count(prompt),
                });
                true
            }
            Err(error) => {
                self.agent_state.agent_error = Some(format!("发送失败：{error}"));
                self.status = self.agent_state.agent_error.clone();
                false
            }
        }
    }

    /// Whether the context may go where the agent endpoint is.
    ///
    /// The table is the one the environment asks for.
    pub(crate) fn the_context_may_leave(&mut self) -> bool {
        let router = codeweaver_inference::Router::from_env();
        self.the_context_may_leave_with(&router)
    }

    /// Whether the context may go where the agent endpoint is.
    ///
    /// The mark on the snapshot decides ([ADR-0014] §5), and the routing table
    /// knows where the endpoint is ([ADR-0013] §2). A context that is marked
    /// "only this machine" and an endpoint that is somewhere else do not go
    /// together: the question is not sent, and the person is told why.
    ///
    /// The agent endpoint is a program on this machine, but the model behind
    /// it may not be: the editor cannot see that, so the endpoint counts as
    /// "somewhere else" until the user says it is local
    /// (`CODEWEAVER_AGENT_LOCAL=1`).
    pub(crate) fn the_context_may_leave_with(&mut self, router: &codeweaver_inference::Router) -> bool {
        let marked = self.agent_state.context_is_local_only
            || self.agent_state.pending_material.iter().any(|piece| piece.local_only);
        if !marked {
            return true;
        }
        match router.route_for(
            codeweaver_inference::Task::Question,
            codeweaver_inference::Privacy::LocalOnly,
        ) {
            Ok(_) => true,
            Err(error) => {
                self.status = Some(format!(
                    "这份上下文标记为仅本机，没有发出去：{error}。\
                     如果那个端点确实在本机，设 {} = 1。",
                    codeweaver_inference::router::AGENT_LOCAL
                ));
                false
            }
        }
    }

    /// Asks the agent one question about something of the editor.
    ///
    /// This is the **one action** of the five features: the selection, the
    /// changes, the commit message, the debug stop and the terminal all ask
    /// their question this way, and the answer lands in the panel of the
    /// agent. The material of the question travels with it as a piece of the
    /// context, so that the model can tell the request from the material.
    pub(crate) fn ask_the_agent_about(&mut self, question: ai_ask::Question) -> bool {
        self.agent_state.agent_panel_open = true;
        self.agent_state.pending_material = question.pieces();
        // The material comes from the place the question is about. When that
        // place is a file the project keeps out, the material may not leave
        // the machine either ([ADR-0014] §5).
        if self.the_front_file_is_kept_out() {
            for piece in &mut self.agent_state.pending_material {
                if !piece.local_only {
                    *piece = piece.clone().local();
                }
            }
        }
        // The values of the secrets of the person are hidden here, before the
        // material is shown in the panel: what the person reads in the panel
        // is what the model will get.
        for piece in &mut self.agent_state.pending_material {
            piece.text = self.settings_state.secrets.mask(&piece.text);
        }
        let asked = self.start_agent_turn_with_prompt(question.question.clone());
        if !asked {
            // The agent is not there yet: the question waits for it, and the
            // material waits with it.
            let said = self.agent_state.agent_error
                .clone()
                .unwrap_or_else(|| "agent 正在启动…".to_owned());
            self.status = Some(format!("{}：{said}", question.title));
        }
        asked
    }

    /// Asks the agent to look at the changes of the working tree.
    pub(crate) fn ask_about_the_changes(&mut self) {
        let Some(diff) = self.the_diff_of_the_working_tree() else {
            self.refuse("这个工程里没有改动");
            return;
        };
        let question = ai_ask::about_the_changes(&diff);
        self.ask_the_agent_about(question);
    }

    /// The context the user chose to send with the question.
    pub(crate) fn chosen_context(&self) -> Vec<ContextItem> {
        self.agent_state.agent
            .as_ref()
            .map(|session| {
                session
                    .panel()
                    .selected_context()
                    .into_iter()
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Picks up the agent session that was being started, if it is ready.
    ///
    /// The session is opened on a thread, so the window does not wait for the
    /// endpoint. The answer is looked for between frames, the way the agent's
    /// own output is.
    pub(crate) fn pump_agent_start(&mut self) -> bool {
        let Some(starting) = self.agent_state.starting_agent.as_ref() else {
            return false;
        };
        match starting.result.try_recv() {
            Ok(result) => {
                let starting = self.agent_state.starting_agent.take().expect("the start was checked");
                match result {
                    Ok(session) => {
                        self.agent_state.agent = Some(session);
                        self.agent_state.agent_error = None;
                        self.status = Some("agent 已就绪".to_owned());
                        // The panel can now show what is going to be sent: the
                        // session is what holds the context.
                        self.refresh_agent_context();
                        if let Some(prompt) = starting.question
                            && self.send_agent_prompt(&prompt)
                            && starting.submitted_draft.as_deref() == Some(self.agent_state.agent_input.text())
                        {
                            self.agent_state.agent_input.set_text("");
                        }
                    }
                    Err(reason) => {
                        self.agent_state.agent_error =
                            Some(format!("the agent endpoint did not start: {reason}"));
                        self.status = self.agent_state.agent_error.clone();
                    }
                }
                true
            }
            Err(TryRecvError::Empty) => false,
            // The thread that was starting the session is gone without an
            // answer: it cannot have started one.
            Err(TryRecvError::Disconnected) => {
                self.agent_state.starting_agent = None;
                self.agent_state.agent_error = Some("the agent endpoint did not answer".to_owned());
                self.status = self.agent_state.agent_error.clone();
                true
            }
        }
    }

    /// Gives the keyboard to the visible AI conversation input.
    pub(crate) fn focus_agent_input(&mut self) {
        self.layout_state.activity_focus = false;
        self.take_the_keyboard_from_the_terminal();
        self.agent_state.agent_panel_open = true;
        self.agent_state.agent_input_focused = true;
        self.status = Some("AI 对话输入框已聚焦；Enter 发送，Esc 返回编辑器".to_owned());
    }

    pub(crate) fn submit_agent_input(&mut self) {
        let draft = self.agent_state.agent_input.text().to_owned();
        let prompt = draft.trim();
        if self.start_agent_turn_with_prompt(prompt.to_owned()) {
            self.agent_state.agent_input.set_text("");
        } else if !prompt.is_empty() && let Some(starting) = self.agent_state.starting_agent.as_mut() {
            starting.submitted_draft = Some(draft);
        }
    }

    /// Handles text editing and submission in the AI conversation input.
    pub(crate) fn handle_agent_input_key<T: AsRef<str>>(&mut self, key: &Key<T>, text: Option<&str>) -> bool {
        if !self.agent_state.agent_panel_open || !self.agent_state.agent_input_focused {
            return false;
        }
        match key {
            Key::Named(NamedKey::Escape) => {
                self.agent_state.agent_input_focused = false;
                self.status = Some("键盘已返回编辑器".to_owned());
            }
            Key::Named(NamedKey::Enter) => self.submit_agent_input(),
            Key::Named(NamedKey::Backspace) => self.agent_state.agent_input.backspace(),
            Key::Named(NamedKey::Delete) => self.agent_state.agent_input.delete(),
            Key::Named(NamedKey::ArrowLeft) => self.agent_state.agent_input.left(),
            Key::Named(NamedKey::ArrowRight) => self.agent_state.agent_input.right(),
            _ if !self.modifiers.control_key()
                && let Some(text) = text
                && !text.chars().any(char::is_control) => self.agent_state.agent_input.type_text(text),
            _ => {}
        }
        true
    }

    /// Asks the machine how it is, so that the routing table can decide.
    ///
    /// The machine is asked every half minute and not on every keystroke:
    /// the driver is asked over the system, and that is not free. What it
    /// says is what the routing table of [ADR-0013] §2 reads.
    pub(crate) fn refresh_the_state_of_the_machine_if_it_is_time(&mut self) {
        let now = Instant::now();
        if self.agent_state.device_state_asked_at
            .is_some_and(|asked| now.duration_since(asked) < Duration::from_secs(30))
        {
            return;
        }
        self.agent_state.device_state_asked_at = Some(now);
        self.agent_state.device_state = device::the_state_of_the_machine();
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

        // Where the keyboard is right now.
        let a_page_is_in_front = matches!(
            self.page_in_front(),
            Some(TabKind::Welcome | TabKind::Settings | TabKind::Shortcuts)
        );
        let the_editor_has_it = !self.agent_state.agent_input_focused
            && !self.layout_state.activity_focus
            && !self.tasks_state.terminal_has_focus
            && !self.console_receives_input()
            && !self.explorer_state.explorer_focus
            && !self.a_modal_is_open()
            && !a_page_is_in_front;
        // The bar of the find takes the keyboard away from the text, but the
        // editor still has it: that is the difference between `editorFocus`
        // and `editorTextFocus`.
        let the_text_has_it = the_editor_has_it && self.find.is_none() && self.panels_state.prompt.is_none();
        let a_box_has_it = self.a_modal_is_open() || self.find.is_some();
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
        keys.set_bool("explorerHasSelection", !self.explorer_state.explorer_selection.is_empty());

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
            self.tabs_state.tabs.tab(pane.tab).is_some_and(|tab| tab.dirty),
        );
        // The list of the server is on screen, or a snippet is being filled in.
        keys.set_bool("editorSuggestWidgetVisible", self.language_state.completion.is_some());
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
                keys.set_text("resourceExtname", &format!(".{}", extension.to_string_lossy()));
            }
            if let Some(folder) = path.parent() {
                keys.set_text("resourceDirname", &folder.to_string_lossy());
            }
            if let Some(language) = self.the_language_of(path) {
                let language = lsp::language_id(language);
                keys.set_text("resourceLangId", language);
                keys.set_text("editorLangId", language);
            }
        }

        // The workspace: how many folders it names.
        keys.set_bool("hasWorkspace", self.session_state.open_workspace.is_some());
        if let Some(workspace) = self.session_state.open_workspace.as_ref() {
            keys.set_text(
                "workspaceFolderCount",
                &workspace.roots.len().to_string(),
            );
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
        keys.set_bool("terminalHasBeenCreated", !self.tasks_state.terminals.is_empty());
        keys
    }

    /// The answer of the editor to a question of one host.
    ///
    /// Three kinds of question, and they are kept apart:
    ///
    /// * **The gate.** A method that belongs to a permission the extension
    ///   did not ask for is refused. The extension says what it needs in its
    ///   manifest, and the editor gives it nothing more than that.
    /// * **The things the editor does.** Starting a process and going to the
    ///   network are things the editor does, because the editor is the one
    ///   that holds the process and the one that knows what the person
    ///   allowed.
    /// * **The things the editor knows.** The roots of the workspace, the
    ///   text of a file, the file that is open now.
    pub(crate) fn the_answer_of_the_host(
        &mut self,
        extension: &str,
        id: u64,
        method: &str,
        params: &serde_json::Value,
    ) -> TheAnswer {
        if let Some(permission) = codeweaver_extensions::permission_of_method(method)
            && !self.extension_asks_for(extension, permission.name)
        {
            return TheAnswer::Ready(Err(format!(
                "扩展 {extension} 没有要 {} 这个权限（{}）",
                permission.name, permission.summary
            )));
        }
        match method {
            "process/spawn" => {
                return TheAnswer::Ready(self.spawn_a_process_of_an_extension(extension, params));
            }
            "network/http" => {
                return self.ask_the_network_for_an_extension(extension, id, params);
            }
            _ => {}
        }
        if extension_host::is_a_change(method) {
            return TheAnswer::Ready(self.apply_the_change(method, params));
        }
        let roots = self.the_roots_to_search();
        let workspace = &self.workspace;
        let read = |path: &Path| -> Result<String, String> {
            workspace
                .open(path)
                .map(|document| document.saved_text().to_owned())
                .map_err(|error| format!("读不了 {}：{error}", path.display()))
        };
        let active = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| (document.path(), document.saved_text()));
        TheAnswer::Ready(extension_host::answer_of(
            &extension_host::Answers {
                roots: &roots,
                read: &read,
                active,
            },
            method,
            params,
        ))
    }

    /// Does what the host of the extensions asks the editor to do.
    ///
    /// The change to the text is **one transaction**: the user undoes the
    /// whole of it with one undo, the way the undo of a formatting works.
    pub(crate) fn apply_the_change(
        &mut self,
        method: &str,
        params: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        match method {
            "editor/replaceSelection" => {
                let text = params
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                let index = front_tab(&self.groups);
                if self.panes[index].document.is_none() {
                    return Err("没有打开的文件，改不了".to_owned());
                }
                extension_host::replace_selection(&mut self.panes[index].editor, text)?;
                // The tab now says that it has changes that are not on disk,
                // and the server has to hear about the new text: its answers
                // are about the text that is on screen.
                self.sync_dirty_flags();
                self.tell_server_about_the_change();
                Ok(serde_json::json!({ "ok": true }))
            }
            "editor/setSelection" => {
                let line = params
                    .get("line")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or_default() as usize;
                let column = params
                    .get("column")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or_default() as usize;
                let index = front_tab(&self.groups);
                if self.panes[index].document.is_none() {
                    return Err("没有打开的文件".to_owned());
                }
                extension_host::set_selection(&mut self.panes[index].editor, line, column)?;
                Ok(serde_json::json!({ "ok": true }))
            }
            "workspace/writeFile" => {
                let path = params
                    .get("path")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                let text = params
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                self.write_a_file_for_the_host(Path::new(path), text)?;
                Ok(serde_json::json!({ "ok": true }))
            }
            "workspace/editFile" => {
                let path = params
                    .get("path")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                let edits = extension_host::edits_from(params)?;
                self.edit_a_file_for_the_host(Path::new(path), &edits)?;
                Ok(serde_json::json!({ "ok": true }))
            }
            "view/setItems" => {
                self.set_the_items_of_a_view(params)?;
                Ok(serde_json::json!({ "ok": true }))
            }
            other => Err(format!("编辑器没有这个方法：{other}")),
        }
    }
}