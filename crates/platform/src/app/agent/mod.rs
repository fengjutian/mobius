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
        let conversation_path = agent_conversations::beside(&path);
        self.agent_state.conversations = agent_conversations::read(&conversation_path);
        self.agent_state.conversation_path = Some(conversation_path);
        let history = agent_history::read(&path);
        if history.executions.is_empty() {
            return;
        }
        let count = history.executions.len();
        self.agent_state.agent_history = Some(history);
        self.status = Some(format!("恢复了 {count} 次 Agent 执行记录"));
    }

    fn save_agent_conversations(&mut self) {
        let Some(path) = self.agent_state.conversation_path.clone() else {
            return;
        };
        if let Err(error) = agent_conversations::write(&path, &self.agent_state.conversations) {
            self.note(&error);
        }
    }

    /// Starts a separate conversation without destroying the previous one.
    pub fn new_agent_conversation(&mut self, title: &str) -> u64 {
        let id = self
            .agent_state
            .conversations
            .create(if title.trim().is_empty() {
                "新对话"
            } else {
                title.trim()
            });
        self.agent_state.agent = None;
        self.agent_state.agent_history_text = None;
        self.agent_state.agent_scroll.set(None);
        self.save_agent_conversations();
        id
    }

    pub fn select_agent_conversation(&mut self, id: u64) -> bool {
        let selected = self.agent_state.conversations.select(id);
        if selected {
            self.agent_state.agent = None;
            self.agent_state.agent_history_text = None;
            self.save_agent_conversations();
        }
        selected
    }

    pub fn rename_agent_conversation(&mut self, id: u64, title: &str) -> bool {
        let changed = self.agent_state.conversations.rename(id, title.trim());
        if changed {
            self.save_agent_conversations();
        }
        changed
    }

    pub fn delete_agent_conversation(&mut self, id: u64) -> bool {
        let changed = self.agent_state.conversations.delete(id);
        if changed {
            self.agent_state.agent = None;
            self.save_agent_conversations();
        }
        changed
    }

    pub fn select_next_agent_conversation(&mut self) -> bool {
        let items = &self.agent_state.conversations.conversations;
        if items.is_empty() {
            return false;
        }
        let current = self
            .agent_state
            .conversations
            .active_id
            .and_then(|id| items.iter().position(|item| item.id == id))
            .unwrap_or(0);
        let id = items[(current + 1) % items.len()].id;
        self.select_agent_conversation(id)
    }

    pub fn rename_active_agent_conversation_from_input(&mut self) -> bool {
        let title = self.agent_state.agent_input.text().trim().to_owned();
        let Some(id) = self.agent_state.conversations.active_id else {
            return false;
        };
        if title.is_empty() {
            self.status = Some("先在输入框写新名称".to_owned());
            return false;
        }
        let changed = self.rename_agent_conversation(id, &title);
        if changed {
            self.agent_state.agent_input.set_text("");
        }
        changed
    }

    pub fn delete_active_agent_conversation(&mut self) -> bool {
        self.agent_state
            .conversations
            .active_id
            .is_some_and(|id| self.delete_agent_conversation(id))
    }

    pub fn cycle_agent_mode(&mut self) -> ConversationMode {
        if self.agent_state.conversations.active().is_none() {
            self.new_agent_conversation("新对话");
        }
        let conversation = self
            .agent_state
            .conversations
            .active_mut()
            .expect("the conversation was created");
        conversation.mode = conversation.mode.next();
        let mode = conversation.mode;
        self.save_agent_conversations();
        mode
    }

    pub fn set_agent_model(&mut self, provider: &str, model: &str) -> bool {
        if provider.trim().is_empty() || model.trim().is_empty() {
            return false;
        }
        if self.agent_state.conversations.active().is_none() {
            self.new_agent_conversation("新对话");
        }
        let conversation = self.agent_state.conversations.active_mut().unwrap();
        conversation.provider = provider.trim().to_owned();
        conversation.model = model.trim().to_owned();
        self.save_agent_conversations();
        // A running ACP process owns its provider configuration. Start a new
        // process lazily for the next turn so the per-conversation choice is real.
        self.agent_state.agent = None;
        true
    }

    pub fn attach_to_agent_prompt(&mut self, attachment: Attachment) {
        self.agent_state.pending_attachments.push(attachment);
    }

    pub fn attach_file_to_agent_prompt(&mut self, path: &Path) -> bool {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        let mime = match path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            _ => "text/plain",
        }
        .to_owned();
        let text = if mime.starts_with("text/") {
            match self.workspace.open(path) {
                Ok(document) => document.saved_text().to_owned(),
                Err(error) => {
                    self.status = Some(error.to_string());
                    return false;
                }
            }
        } else {
            String::new()
        };
        self.attach_to_agent_prompt(Attachment {
            name,
            uri: path.to_string_lossy().to_string(),
            mime,
            text,
        });
        self.status = Some(format!("已附加 {}", path.display()));
        true
    }

    fn attach_mentions_in(&mut self, prompt: &str) {
        let open_path = self.open_path().map(PathBuf::from);
        let root = the_roots_of_the_project(open_path.as_deref())
            .into_iter()
            .next();
        let Some(root) = root else {
            return;
        };
        let mentions: Vec<PathBuf> = prompt
            .split_whitespace()
            .filter_map(|word| word.strip_prefix('@'))
            .filter(|name| !name.is_empty())
            .map(|name| root.join(name.trim_matches(['`', ',', ';'])))
            .collect();
        for path in mentions {
            let _ = self.attach_file_to_agent_prompt(&path);
        }
    }

    pub fn show_agent_conversations(&mut self) {
        let mut body = String::from("对话\n");
        for conversation in self.agent_state.conversations.conversations.iter().rev() {
            let active = if Some(conversation.id) == self.agent_state.conversations.active_id {
                "●"
            } else {
                " "
            };
            body.push_str(&format!(
                "\n{active} {} · {} · {} 条消息",
                conversation.title,
                conversation.mode.label(),
                conversation.messages.len()
            ));
        }
        self.agent_state.agent_history_text = Some(body);
        self.agent_state.agent_panel_open = true;
    }

    pub fn copy_last_agent_answer(&mut self) -> bool {
        let answer = self
            .agent_state
            .conversations
            .active()
            .and_then(|conversation| {
                conversation
                    .active_messages()
                    .into_iter()
                    .rev()
                    .find(|message| message.role == MessageRole::Assistant)
            })
            .map(|message| message.text.clone());
        let Some(answer) = answer else {
            return false;
        };
        match clipboard::set_text(&answer) {
            Ok(()) => {
                self.status = Some("已复制回答".to_owned());
                true
            }
            Err(error) => {
                self.status = Some(error);
                false
            }
        }
    }

    pub fn rate_last_agent_answer(&mut self, helpful: bool) -> bool {
        let id = self
            .agent_state
            .conversations
            .active()
            .and_then(|conversation| {
                conversation
                    .active_messages()
                    .into_iter()
                    .rev()
                    .find(|message| message.role == MessageRole::Assistant)
            })
            .map(|message| message.id);
        let Some(id) = id else {
            return false;
        };
        let changed = self
            .agent_state
            .conversations
            .active_mut()
            .is_some_and(|conversation| {
                conversation.set_feedback(
                    id,
                    if helpful {
                        Feedback::Helpful
                    } else {
                        Feedback::NotHelpful
                    },
                )
            });
        if changed {
            self.save_agent_conversations();
        }
        changed
    }

    pub fn regenerate_last_agent_answer(&mut self) -> bool {
        let prompt = {
            let Some(conversation) = self.agent_state.conversations.active_mut() else {
                return false;
            };
            let Some(answer) = conversation
                .active_messages()
                .into_iter()
                .rev()
                .find(|message| message.role == MessageRole::Assistant)
                .map(|message| message.id)
            else {
                return false;
            };
            let Some(question_id) = conversation.regenerate_from(answer) else {
                return false;
            };
            conversation
                .messages
                .iter()
                .find(|message| message.id == question_id && message.role == MessageRole::User)
                .map(|message| message.text.clone())
        };
        let Some(prompt) = prompt else {
            return false;
        };
        self.save_agent_conversations();
        self.start_agent_turn_with_prompt(prompt)
    }

    /// Persists a test/diagnostic result and feeds a failure back into the
    /// running conversation so the Agent can iterate on evidence, not prose.
    pub fn record_agent_validation(&mut self, command: &str, success: bool, summary: &str) {
        if self.agent_state.conversations.active().is_none() {
            self.new_agent_conversation("验证");
        }
        self.agent_state
            .conversations
            .active_mut()
            .unwrap()
            .record_validation(command, success, summary);
        if let Some(session) = self.agent_state.agent.as_mut() {
            session.panel_mut().record_check(format!(
                "{} · {} · {}",
                if success { "通过" } else { "失败" },
                command,
                summary
            ));
        }
        self.save_agent_conversations();
        if !success {
            let feedback = format!(
                "验证失败。命令：{command}\n结果：{summary}\n请根据这个结构化反馈修复，并再次给出验证步骤。"
            );
            let _ = self.start_agent_turn_with_prompt(feedback);
        }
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
        self.status = Some(format!("显示了 {} 次执行记录", history.executions.len()));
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
        self.agent_state
            .agent
            .as_ref()
            .map(|session| session.panel().transcript.clone())
            .unwrap_or_default()
    }

    /// Collects the agent's output. Returns `true` when something arrived.
    pub fn pump_agent(&mut self) -> bool {
        // Whether the turn was running before the events came in: a turn
        // that has just ended is a turn that can be written down.
        let was_running = self
            .agent_state
            .agent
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
        self.settings_state
            .telemetry
            .record(work.to_event("ai.question"));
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
        let answer = execution.answer.clone();
        self.remember_the_execution(execution);
        if !answer.is_empty() {
            if self.agent_state.conversations.active().is_none() {
                self.new_agent_conversation("恢复的对话");
            }
            self.agent_state
                .conversations
                .active_mut()
                .unwrap()
                .push(MessageRole::Assistant, answer);
            self.save_agent_conversations();
        }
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
            &mobius_context::BudgetPolicy::default(),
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
            let approved_files = self.agent_state.agent.as_ref().map_or(0, |session| {
                session
                    .panel()
                    .pending_diffs
                    .iter()
                    .filter(|proposal| !session.panel().approved_hunks(&proposal.path).is_empty())
                    .count()
            });
            if approved_files > 1 {
                return self.apply_all_agent_diffs();
            }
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
            let waiting_for_permission = self
                .agent_state
                .agent
                .as_ref()
                .and_then(|session| session.panel().pending_permission())
                .is_some();
            if waiting_for_permission {
                return match letter {
                    'a' => self.answer_agent_permission(true),
                    'n' => self.answer_agent_permission(false),
                    _ => false,
                };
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
                'm' => {
                    let mode = self.cycle_agent_mode();
                    self.status = Some(format!("AI 模式：{}", mode.label()));
                    true
                }
                'h' => {
                    self.show_agent_conversations();
                    true
                }
                'x' => {
                    self.new_agent_conversation("新对话");
                    true
                }
                'r' => self.regenerate_last_agent_answer(),
                'y' => self.copy_last_agent_answer(),
                'u' => self.rate_last_agent_answer(true),
                'd' => self.rate_last_agent_answer(false),
                // Ctrl+Alt+K keeps the buffer's side of a conflict,
                // Ctrl+Alt+J takes the agent's.
                'k' => self.settle_conflict(mobius_diff::Choice::Ours),
                'j' => self.settle_conflict(mobius_diff::Choice::Theirs),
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
                self.cancel_agent_turn();
                true
            }
            _ => false,
        }
    }

    pub(crate) fn answer_agent_permission(&mut self, allow: bool) -> bool {
        let Some(session) = self.agent_state.agent.as_mut() else {
            return false;
        };
        if session.panel().pending_permission().is_none() {
            return false;
        }
        if let Err(error) = session.answer_permission(allow) {
            self.status = Some(error);
        }
        true
    }

    pub(crate) fn cancel_agent_turn(&mut self) {
        if let Some(session) = self.agent_state.agent.as_mut()
            && let Err(error) = session.cancel()
        {
            self.status = Some(error);
        }
    }

    pub(crate) fn open_agent_settings(&mut self) {
        self.agent_state.agent_input_focused = false;
        self.open_settings();
        if let Some(page) = &mut self.settings_state.settings_page {
            let ai = page
                .categories()
                .iter()
                .position(|(id, _)| id == "ai_advanced");
            page.clear_search();
            page.pick_category(ai);
        }
    }

    /// Whether the code around the caret may go where the completion
    /// endpoint is.
    pub(crate) fn the_completion_may_leave_with(&self, router: &mobius_inference::Router) -> bool {
        if !self.the_front_file_is_kept_out() {
            return true;
        }
        router
            .choose(
                mobius_inference::Task::Completion,
                mobius_inference::Privacy::LocalOnly,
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
            .or_else(EndpointSettings::discover_bundled)
            .ok_or_else(|| {
                "没有找到 ACP 运行时。请在设置 → 用户 → AI Advanced 中选择启动命令和启动参数。"
                    .to_owned()
            })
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
            if self
                .settings_state
                .user_settings
                .text(agent::CWD)
                .is_none_or(|cwd| cwd.trim().is_empty())
                && let Some(document) = self.panes[front_tab(&self.groups)].document.as_ref()
                && let Some(directory) = document.path().parent()
            {
                settings.cwd = directory.to_path_buf();
            }
            // The endpoint is started on a thread of its own: a program that
            // has to start a runtime is a wait the window cannot take.
            let env = match self.chat_provider_environment() {
                Ok(env) => env,
                Err(error) => {
                    self.agent_state.agent_error = Some(error);
                    return false;
                }
            };
            let (sender, result) = std::sync::mpsc::channel();
            let event_proxy = self.event_proxy.clone();
            std::thread::spawn(move || {
                if sender
                    .send(AgentSession::start_with_env(&settings, env))
                    .is_ok()
                    && let Some(event_proxy) = event_proxy
                {
                    let _ = event_proxy.send_event(AppEvent::BackgroundReady);
                }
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

    fn chat_provider_environment(&self) -> Result<Vec<(String, String)>, String> {
        let setting = |id| {
            self.settings_state
                .user_settings
                .text(id)
                .map(str::trim)
                .filter(|value| !value.is_empty())
        };
        let selected = self.agent_state.conversations.active();
        let provider = selected
            .filter(|item| !item.provider.is_empty())
            .map(|item| item.provider.as_str())
            .or_else(|| setting(agent::PROVIDER));
        let Some(provider) = provider else {
            return Ok(Vec::new());
        };
        let (secret, variable) = match provider {
            "deepseek" => (agent::DEEPSEEK_KEY, "DEEPSEEK_API_KEY"),
            "minimax-cn" => (agent::MINIMAX_KEY, "MINIMAX_CN_API_KEY"),
            "kimi" => (agent::KIMI_KEY, "MOONSHOT_API_KEY"),
            "qwen" => (agent::QWEN_KEY, "DASHSCOPE_API_KEY"),
            _ => ("", "OPENAI_API_KEY"),
        };
        let configured_model = selected
            .filter(|item| !item.model.is_empty())
            .map(|item| item.model.as_str())
            .or_else(|| setting(agent::MODEL));
        let model = configured_model.unwrap_or(match provider {
            "deepseek" => "deepseek-flash",
            "minimax-cn" => "MiniMax-M3",
            "kimi" => "kimi-k2.5",
            "qwen" => "qwen3-coder-plus",
            _ => return Err("不支持这个 AI 对话供应商。".to_owned()),
        });
        let mut env = vec![
            (
                "CODEWEAVER_ACP_RUNTIME_ID".to_owned(),
                "pi-local".to_owned(),
            ),
            ("PI_PROVIDER".to_owned(), provider.to_owned()),
            ("PI_MODEL".to_owned(), model.to_owned()),
            (
                "PI_BASE_URL".to_owned(),
                setting(agent::BASE_URL).unwrap_or_default().to_owned(),
            ),
        ];
        if !secret.is_empty()
            && let Some(key) = self.settings_state.secrets.get(secret)
        {
            env.push((variable.to_owned(), key.trim().to_owned()));
        } else if std::env::var(variable)
            .ok()
            .is_none_or(|key| key.trim().is_empty())
        {
            return Err("请在设置 → 用户 → AI 中填写对应供应商的 API Key。".to_owned());
        }
        Ok(env)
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
        if self.agent_state.conversations.active().is_none() {
            let title: String = prompt
                .lines()
                .next()
                .unwrap_or("新对话")
                .chars()
                .take(48)
                .collect();
            self.new_agent_conversation(&title);
        }
        let mode = self
            .agent_state
            .conversations
            .active()
            .map(|item| item.mode)
            .unwrap_or_default();
        let instruction = match mode {
            ConversationMode::Ask => "[Ask 模式：只分析和回答，不调用写入工具，不修改工作区]\n",
            ConversationMode::Plan => "[Plan 模式：输出结构化计划与验证步骤，等待确认后再修改]\n",
            ConversationMode::Agent => "",
        };
        let mut effective_prompt = format!("{instruction}{prompt}");
        for attachment in &self.agent_state.pending_attachments {
            effective_prompt.push_str(&format!(
                "\n\n[附件 {} · {}]\n{}",
                attachment.name, attachment.uri, attachment.text
            ));
        }
        let Some(session) = self.agent_state.agent.as_mut() else {
            return false;
        };
        match session.start_prompt_with_context(&effective_prompt, &context) {
            Ok(()) => {
                // The material has gone out with the question: it is not
                // added to the next one.
                self.agent_state.pending_material.clear();
                let attachments = std::mem::take(&mut self.agent_state.pending_attachments);
                let conversation = self.agent_state.conversations.active_mut().unwrap();
                conversation.provider = self
                    .settings_state
                    .user_settings
                    .text(agent::PROVIDER)
                    .unwrap_or_default()
                    .to_owned();
                conversation.model = self
                    .settings_state
                    .user_settings
                    .text(agent::MODEL)
                    .unwrap_or_default()
                    .to_owned();
                let message_id = conversation.push(MessageRole::User, prompt);
                if let Some(message) = conversation
                    .messages
                    .iter_mut()
                    .find(|message| message.id == message_id)
                {
                    message.attachments = attachments;
                }
                self.save_agent_conversations();
                self.agent_state.agent_error = None;
                // The question is on its way: what it was worth and when it
                // went out are kept, so that the work can be written down
                // when the turn ends ([ADR-0013] §6).
                let tokens: usize = context.iter().map(|item| item.piece.tokens()).sum();
                self.agent_state.agent_turn = Some(AgentTurn {
                    started_at: Instant::now(),
                    tokens: tokens + mobius_text::token_count(prompt),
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
        let router = mobius_inference::Router::from_env();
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
    pub(crate) fn the_context_may_leave_with(&mut self, router: &mobius_inference::Router) -> bool {
        let marked = self.agent_state.context_is_local_only
            || self
                .agent_state
                .pending_material
                .iter()
                .any(|piece| piece.local_only);
        if !marked {
            return true;
        }
        match router.route_for(
            mobius_inference::Task::Question,
            mobius_inference::Privacy::LocalOnly,
        ) {
            Ok(_) => true,
            Err(error) => {
                self.status = Some(format!(
                    "这份上下文标记为仅本机，没有发出去：{error}。\
                     如果那个端点确实在本机，设 {} = 1。",
                    mobius_inference::router::AGENT_LOCAL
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
            let said = self
                .agent_state
                .agent_error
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
        self.agent_state
            .agent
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
                let starting = self
                    .agent_state
                    .starting_agent
                    .take()
                    .expect("the start was checked");
                match result {
                    Ok(session) => {
                        if let Some(event_proxy) = self.event_proxy.clone() {
                            session.set_wake(Arc::new(move || {
                                let _ = event_proxy.send_event(AppEvent::BackgroundReady);
                            }));
                        }
                        self.agent_state.agent = Some(session);
                        self.agent_state.agent_error = None;
                        self.status = Some("agent 已就绪".to_owned());
                        // The panel can now show what is going to be sent: the
                        // session is what holds the context.
                        self.refresh_agent_context();
                        if let Some(prompt) = starting.question
                            && self.send_agent_prompt(&prompt)
                            && starting.submitted_draft.as_deref()
                                == Some(self.agent_state.agent_input.text())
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
        if !prompt.is_empty() {
            self.attach_mentions_in(prompt);
            if self
                .agent_state
                .prompt_history
                .last()
                .is_none_or(|last| last != prompt)
            {
                self.agent_state.prompt_history.push(prompt.to_owned());
            }
            self.agent_state.prompt_history_cursor = None;
            self.agent_state.agent_history_text = None;
            self.agent_state.agent_scroll.set(None);
        }
        if self.start_agent_turn_with_prompt(prompt.to_owned()) {
            self.agent_state.agent_input.set_text("");
        } else if !prompt.is_empty()
            && let Some(starting) = self.agent_state.starting_agent.as_mut()
        {
            starting.submitted_draft = Some(draft);
        }
    }

    /// Handles text editing and submission in the AI conversation input.
    pub(crate) fn handle_agent_input_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        if !self.agent_state.agent_panel_open || !self.agent_state.agent_input_focused {
            return false;
        }
        match key {
            Key::Named(NamedKey::Escape) => {
                self.agent_state.agent_input_focused = false;
                self.status = Some("键盘已返回编辑器".to_owned());
            }
            Key::Named(NamedKey::Enter) if self.modifiers.shift_key() => {
                self.agent_state.agent_input.type_text("\n");
            }
            Key::Named(NamedKey::Enter) => self.submit_agent_input(),
            Key::Named(NamedKey::ArrowUp) => self.walk_agent_prompt_history(false),
            Key::Named(NamedKey::ArrowDown) => self.walk_agent_prompt_history(true),
            Key::Named(NamedKey::Backspace) => self.agent_state.agent_input.backspace(),
            Key::Named(NamedKey::Delete) => self.agent_state.agent_input.delete(),
            Key::Named(NamedKey::ArrowLeft) => self.agent_state.agent_input.left(),
            Key::Named(NamedKey::ArrowRight) => self.agent_state.agent_input.right(),
            _ if !self.modifiers.control_key()
                && let Some(text) = text
                && !text.chars().any(char::is_control) =>
            {
                self.agent_state.agent_input.type_text(text)
            }
            _ => {}
        }
        true
    }

    fn walk_agent_prompt_history(&mut self, newer: bool) {
        let len = self.agent_state.prompt_history.len();
        if len == 0 {
            return;
        }
        let index = match (self.agent_state.prompt_history_cursor, newer) {
            (None, false) => len - 1,
            (None, true) => return,
            (Some(index), false) => index.saturating_sub(1),
            (Some(index), true) if index + 1 < len => index + 1,
            (Some(_), true) => {
                self.agent_state.prompt_history_cursor = None;
                self.agent_state.agent_input.set_text("");
                return;
            }
        };
        self.agent_state.prompt_history_cursor = Some(index);
        self.agent_state
            .agent_input
            .set_text(&self.agent_state.prompt_history[index]);
    }

    /// Asks the machine how it is, so that the routing table can decide.
    ///
    /// The machine is asked every half minute and not on every keystroke:
    /// the driver is asked over the system, and that is not free. What it
    /// says is what the routing table of [ADR-0013] §2 reads.
    pub(crate) fn refresh_the_state_of_the_machine_if_it_is_time(&mut self) {
        let now = Instant::now();
        if self
            .agent_state
            .device_state_asked_at
            .is_some_and(|asked| now.duration_since(asked) < Duration::from_secs(30))
        {
            return;
        }
        self.agent_state.device_state_asked_at = Some(now);
        self.agent_state.device_state = device::the_state_of_the_machine();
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
        if let Some(permission) = mobius_extensions::permission_of_method(method)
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
