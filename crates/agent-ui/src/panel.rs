//! The agent panel: the editor's own model of an agent session.
//!
//! The panel is what the UI draws. It holds the text the agent produced, the
//! tools it called, the permission it asked for and whether the turn is still
//! running. The transport lives in `mobius-agent-acp`; this module turns
//! its events into something the editor can render, and it is where the
//! approval flow and the Diff preview are built.
//!
//! Three things live here that the protocol does not carry:
//!
//! - **The context selection**: what the user chose to send with the prompt.
//!   It is the user's decision, so it lives in the editor and not in the
//!   session.
//! - **The diff review**: the hunks of a proposed change and what the user
//!   decided about each of them. The decision is made here, not by the
//!   agent.
//! - **The trace**: what happened during the session, in the order it
//!   happened, so a run can be read back afterwards.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use mobius_agent_acp::{
    PermissionOption, PermissionOutcome, SessionEvent, StopReason, ToolCallContent, ToolStatus,
    Usage,
};
use mobius_context::{ContextSnapshot, Piece, PieceKind};

/// The state of one tool call in the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolEntry {
    pub tool_call_id: String,
    pub title: String,
    pub status: ToolStatus,
    /// What kind of tool this is.
    pub kind: String,
}

/// A permission the agent is waiting for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingPermission {
    pub request_id: i64,
    pub tool_call_id: String,
    pub title: String,
    pub options: Vec<PermissionOption>,
}

impl PendingPermission {
    pub fn option_for(&self, kind: &str) -> Option<&str> {
        self.options
            .iter()
            .find(|option| option.kind == kind)
            .map(|option| option.option_id.as_str())
    }
}

/// One piece of context the user can send with the prompt.
///
/// The piece itself says what it is, where it comes from and why it is in
/// here; the item adds the one thing the panel owns, which is whether the
/// user chose to send it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextItem {
    /// A stable id, so the selection survives a redraw.
    pub id: String,
    /// The piece of context.
    pub piece: Piece,
    /// Whether the user chose to send it.
    pub selected: bool,
}

impl ContextItem {
    /// The label the panel shows for this item.
    pub fn label(&self) -> String {
        match self.piece.kind {
            PieceKind::FileBody => format!("文件开头 · {}", self.piece.path),
            PieceKind::VisibleRange => format!("光标附近 · {}", self.piece.path),
            PieceKind::Selection => format!("选区 · {}", self.piece.path),
            PieceKind::Diagnostics => format!("诊断 · {}", self.piece.path),
            PieceKind::NearbyFile => format!("邻近文件 · {}", self.piece.path),
            PieceKind::GitState => "git 状态".to_owned(),
            PieceKind::TerminalTail => "终端尾部".to_owned(),
            // The material of a question says what it is: the reason of the
            // piece is the name of the thing that is asked about.
            PieceKind::Material => self.piece.reason.clone(),
        }
    }

    /// How many bytes the item would send.
    pub fn bytes(&self) -> usize {
        self.piece.text.len()
    }

    /// The path the item belongs to.
    pub fn path(&self) -> &str {
        &self.piece.path
    }

    /// The text the item would send.
    pub fn text(&self) -> &str {
        &self.piece.text
    }
}

/// The id of a piece, so that the panel can remember what the user chose.
///
/// The id says what the piece is and which file it is about, and not which
/// lines it covers: the lines around the caret move as the person types, and
/// the choice the person made should not be lost every time they do.
fn the_id_of(piece: &Piece) -> String {
    format!("{}:{}", piece.kind.as_str(), piece.path)
}

/// Whether a piece is sent unless the person says otherwise.
///
/// The file that is open is what the question is about, so it goes along. The
/// files next door are there because they may help, and the person is the one
/// who says whether they do.
fn sent_by_default(piece: &Piece) -> bool {
    !matches!(piece.kind, PieceKind::NearbyFile)
}

/// What the user decided about one block of a proposed change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HunkDecision {
    /// Not decided yet.
    Pending,
    /// Approved.
    Approved,
    /// Rejected.
    Rejected,
}

/// One block of a proposed change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HunkEntry {
    /// The line the block starts at in the file, counting from one.
    pub line: usize,
    /// The lines the block adds.
    pub added: Vec<String>,
    /// The lines the block removes.
    pub removed: Vec<String>,
    /// What the user decided.
    pub decision: HunkDecision,
}

impl HunkEntry {
    /// A short description of the block, for the panel.
    pub fn summary(&self) -> String {
        format!("+{} -{}", self.added.len(), self.removed.len())
    }
}

/// A change the agent proposes, waiting for the user's decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffProposal {
    /// Snapshot hunks retain the original line endings.
    pub from_snapshot: bool,
    /// The path the change is about.
    pub path: String,
    /// The blocks of the change, in order.
    pub hunks: Vec<HunkEntry>,
    /// The version of the buffer the change was computed against.
    ///
    /// It is `None` when the agent did not say; the editor then assumes the
    /// change was computed against what is there now.
    pub base_version: Option<u64>,
    /// The text the change was computed against.
    pub base_text: Option<String>,
}

impl DiffProposal {
    /// How many blocks are approved.
    pub fn approved_count(&self) -> usize {
        self.hunks
            .iter()
            .filter(|hunk| hunk.decision == HunkDecision::Approved)
            .count()
    }

    /// How many blocks are rejected.
    pub fn rejected_count(&self) -> usize {
        self.hunks
            .iter()
            .filter(|hunk| hunk.decision == HunkDecision::Rejected)
            .count()
    }

    /// Whether every block has a decision.
    pub fn is_settled(&self) -> bool {
        self.hunks
            .iter()
            .all(|hunk| hunk.decision != HunkDecision::Pending)
    }
}

/// One entry of the session trace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceEntry {
    /// What kind of thing happened.
    pub kind: TraceKind,
    /// What happened, in words.
    pub detail: String,
    /// How long the turn had been running when this happened.
    ///
    /// It is `None` for the things that are not part of a turn: the ones
    /// that are recorded before the first question or after the last answer.
    pub at: Option<Duration>,
    /// Whether this entry is part of the audit.
    ///
    /// The audit is the list of the things that **changed** something: the
    /// approvals, the changes that were written into the buffer and the
    /// checks that ran. The rest of the trace is there to be read, not to be
    /// accounted for.
    pub audited: bool,
}

/// The kinds of thing the trace records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceKind {
    /// A turn started.
    Turn,
    /// The agent called a tool.
    Tool,
    /// The agent proposed a change.
    Change,
    /// The user approved or rejected something.
    Approval,
    /// A change was written into the buffer.
    Applied,
    /// A check ran.
    Check,
    /// The turn ended.
    Finished,
    /// The endpoint said how many tokens the turn used.
    Usage,
    /// The endpoint went away.
    Disconnected,
}

impl TraceKind {
    /// The word the panel shows for this kind.
    pub fn label(&self) -> &'static str {
        match self {
            TraceKind::Turn => "执行",
            TraceKind::Tool => "工具",
            TraceKind::Change => "变更",
            TraceKind::Approval => "审批",
            TraceKind::Applied => "应用",
            TraceKind::Check => "检查",
            TraceKind::Finished => "结束",
            TraceKind::Usage => "用量",
            TraceKind::Disconnected => "断开",
        }
    }

    /// Whether this kind of thing is part of the audit by itself.
    ///
    /// The audit is what a person has to be able to read back: what was
    /// approved, what was written and what was checked.
    fn audited_by_itself(&self) -> bool {
        matches!(
            self,
            TraceKind::Approval | TraceKind::Applied | TraceKind::Check
        )
    }
}

/// The editor's view of the agent session.
#[derive(Clone, Debug, Default)]
pub struct AgentPanel {
    /// The text the agent has produced so far.
    pub transcript: String,
    /// Completed turns kept for the visible conversation history.
    pub history: Vec<ConversationTurn>,
    /// The question of the turn currently on screen.
    pub current_prompt: String,
    /// The tools the agent called, in the order they appeared.
    pub tools: Vec<ToolEntry>,
    /// The permission the agent is waiting for, if any.
    ///
    /// Read it with [`AgentPanel::pending_permission`]: the request that is on
    /// screen is the front of a queue, and the queue is what makes two
    /// requests for two tool calls in one turn possible.
    pending_permission: Option<PendingPermission>,
    /// The permissions the agent asked for while another one was waiting.
    ///
    /// The agent may run tool calls in parallel, and each of them may ask. One
    /// slot would answer the last question and leave the first tool call
    /// waiting for ever.
    permission_queue: VecDeque<PendingPermission>,
    /// Whether a turn is running.
    pub running: bool,
    /// Why the last turn ended.
    pub last_stop_reason: Option<StopReason>,
    /// A problem that ended the session.
    pub error: Option<String>,
    /// The context the user chose to send.
    pub context: Vec<ContextItem>,
    /// The snapshot the context was taken from.
    ///
    /// It is the whole of what the editor decided to offer: the pieces, the
    /// budget they were cut to, the fingerprint of the prefix and whether the
    /// request may leave the machine.
    pub snapshot: Option<ContextSnapshot>,
    /// The changes waiting for the user's decision, in the order they came.
    pub pending_diffs: Vec<DiffProposal>,
    /// Latest read-only text preview for each tool and file in this turn.
    pub diff_previews: BTreeMap<(String, String), Vec<HunkEntry>>,
    snapshot_bases: BTreeMap<(String, String), String>,
    /// The unified diffs the agent sent, by path.
    ///
    /// The patch is kept as it arrived: it is what the blocks were read from,
    /// and it is what has to be applied to the buffer.
    pub patches: BTreeMap<String, String>,
    /// What happened, in the order it happened.
    pub trace: Vec<TraceEntry>,
    /// How many tokens the last turn used.
    ///
    /// It is `None` when the endpoint did not say: the panel says "未上报"
    /// then, and not a number of zero.
    pub usage: Option<Usage>,
    /// The tokens of all the turns of this session, added up.
    ///
    /// It is `None` when no turn has reported anything.
    pub total_usage: Option<Usage>,
    /// How long the current turn has been running.
    ///
    /// It is `None` when no turn is running.
    pub elapsed: Option<Duration>,
    /// When the current turn started, for the timeline.
    turn_started: Option<Instant>,
}

/// One completed exchange in the conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationTurn {
    pub prompt: String,
    pub response: String,
}

impl AgentPanel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records one thing that happened.
    ///
    /// The time of the thing and whether it is part of the audit are worked
    /// out here, so that every kind of thing is recorded the same way.
    fn record(&mut self, kind: TraceKind, detail: String) {
        let at = self.elapsed;
        let audited = kind.audited_by_itself();
        self.trace.push(TraceEntry {
            kind,
            detail,
            at,
            audited,
        });
    }

    /// The entries that are part of the audit.
    ///
    /// The audit is what has to be read back: what was approved, what was
    /// written into the buffer and what was checked.
    pub fn audit(&self) -> Vec<&TraceEntry> {
        self.trace.iter().filter(|entry| entry.audited).collect()
    }

    /// The entries of the timeline, newest last.
    ///
    /// The timeline is the whole trace: it is what happened, in the order it
    /// happened.
    pub fn timeline(&self) -> &[TraceEntry] {
        &self.trace
    }

    /// Works out how long the current turn has been running.
    ///
    /// The editor calls this once per frame: the clock of the panel is the
    /// clock of the turn, and the turn does not move on its own.
    pub fn refresh_the_clock(&mut self) {
        if let Some(started) = self.turn_started {
            self.elapsed = Some(started.elapsed());
        }
    }

    /// What the panel says about the tokens of the session.
    ///
    /// An endpoint that does not report the tokens is said to not report
    /// them: the panel does not show a zero, because a zero says the turn
    /// used nothing, which is not what happened.
    pub fn usage_summary(&self) -> String {
        match self.total_usage {
            None => "未上报".to_owned(),
            Some(usage) => usage.summary(),
        }
    }

    /// Applies one event from the agent.
    pub fn apply(&mut self, event: SessionEvent) {
        match event {
            SessionEvent::Message { text } => {
                self.transcript.push_str(&text);
                self.error = None;
            }
            SessionEvent::ToolCall {
                tool_call_id,
                title,
                status,
                kind,
                content,
            } => {
                match self
                    .tools
                    .iter_mut()
                    .find(|tool| tool.tool_call_id == tool_call_id)
                {
                    Some(existing) => {
                        existing.status = status;
                        if !title.is_empty() {
                            existing.title = title.clone();
                        }
                        if !kind.is_empty() {
                            existing.kind = kind.clone();
                        }
                    }
                    None => self.tools.push(ToolEntry {
                        tool_call_id: tool_call_id.clone(),
                        title: title.clone(),
                        status,
                        kind: kind.clone(),
                    }),
                }
                self.record(TraceKind::Tool, title.clone());
                // A change the agent proposes comes with the tool call that
                // proposes it.
                for item in content {
                    match item {
                        ToolCallContent::Diff { path, patch } => {
                            self.diff_previews
                                .remove(&(tool_call_id.clone(), path.clone()));
                            self.snapshot_bases
                                .remove(&(tool_call_id.clone(), path.clone()));
                            self.offer_diff(path, &patch);
                        }
                        ToolCallContent::DiffSnapshot {
                            path,
                            old_text,
                            new_text,
                        } => {
                            let key = (tool_call_id.clone(), path);
                            let changes = preview_hunks(&old_text, &new_text);
                            if changes.is_empty() {
                                self.diff_previews.remove(&key);
                                self.snapshot_bases.remove(&key);
                            } else {
                                self.snapshot_bases.insert(key.clone(), old_text);
                                self.diff_previews.insert(key, changes);
                            }
                        }
                        ToolCallContent::Text { .. } => {}
                    }
                }
                if status == ToolStatus::Failed {
                    self.diff_previews.retain(|(id, _), _| id != &tool_call_id);
                    self.snapshot_bases.retain(|(id, _), _| id != &tool_call_id);
                } else if status == ToolStatus::Completed {
                    self.finish_snapshot_previews(&tool_call_id);
                }
            }
            SessionEvent::PermissionRequested {
                request_id,
                request,
            } => {
                let pending = PendingPermission {
                    request_id,
                    tool_call_id: request.tool_call_id,
                    title: request.title,
                    options: request.options,
                };
                // A request that arrives while another one is on screen waits
                // its turn instead of replacing it: the first one still has
                // to be answered, or the tool call that asked it is stuck.
                match self.pending_permission {
                    Some(_) => self.permission_queue.push_back(pending),
                    None => self.pending_permission = Some(pending),
                }
            }
            SessionEvent::TurnCompleted { stop_reason } => {
                self.running = false;
                self.last_stop_reason = Some(stop_reason);
                // A turn that ends cannot still be waiting for a decision.
                self.pending_permission = None;
                self.permission_queue.clear();
                self.elapsed = None;
                self.record(TraceKind::Finished, stop_reason_label(stop_reason));
            }
            SessionEvent::Usage { usage } => {
                // The tokens of the last turn, and the sum of all of them.
                self.usage = Some(usage);
                self.total_usage = Some(match self.total_usage {
                    None => usage,
                    Some(previous) => Usage {
                        input: add(previous.input, usage.input),
                        output: add(previous.output, usage.output),
                        total: add(previous.total, usage.total),
                    },
                });
                self.record(TraceKind::Usage, usage.summary());
            }
            SessionEvent::Disconnected { reason } => {
                self.running = false;
                self.error = Some(reason.clone());
                // Nothing can be approved any more: the endpoint that would
                // have answered is gone.
                self.pending_permission = None;
                self.permission_queue.clear();
                self.elapsed = None;
                self.record(TraceKind::Disconnected, reason);
            }
        }
    }

    /// Starts a new turn, clearing the previous transcript.
    ///
    /// The trace is not cleared: what happened earlier in the session is still
    /// what happened, and a trace that forgets is not a trace.
    pub fn begin_turn(&mut self) {
        self.archive_current_turn();
        self.transcript.clear();
        self.tools.clear();
        self.diff_previews.clear();
        self.snapshot_bases.clear();
        self.pending_permission = None;
        self.permission_queue.clear();
        self.last_stop_reason = None;
        self.error = None;
        self.running = true;
        self.usage = None;
        self.turn_started = Some(Instant::now());
        self.elapsed = Some(Duration::ZERO);
        self.record(TraceKind::Turn, "开始新的一轮".to_owned());
    }

    /// Starts a turn and remembers the user's question beside its answer.
    pub fn begin_turn_with_prompt(&mut self, prompt: &str) {
        self.begin_turn();
        self.current_prompt = prompt.to_owned();
    }

    /// Moves the current exchange into history before another one starts.
    fn archive_current_turn(&mut self) {
        if self.current_prompt.is_empty() && self.transcript.is_empty() {
            return;
        }
        self.history.push(ConversationTurn {
            prompt: std::mem::take(&mut self.current_prompt),
            response: self.transcript.clone(),
        });
    }

    /// The permission the agent is waiting for, if any.
    ///
    /// The agent may have asked for more than one: they wait in the order they
    /// came, and the one that is answered first is the one that is on screen.
    pub fn pending_permission(&self) -> Option<&PendingPermission> {
        self.pending_permission.as_ref()
    }

    /// Drops the permission that was just answered and shows the next one.
    ///
    /// Call this after answering: a second request that arrived while the
    /// first one was on screen has been waiting for it.
    pub fn clear_pending_permission(&mut self) {
        self.pending_permission = self.permission_queue.pop_front();
    }

    /// The answer to the pending permission request, if there is one.
    pub fn pending_permission_answer(&self, option_id: &str) -> Option<PermissionOutcome> {
        self.pending_permission
            .as_ref()
            .map(|_| PermissionOutcome::selected(option_id))
    }

    /// Sets the context the user may choose from.
    ///
    /// The selection of the items that are already there is kept, so the
    /// panel does not forget what the user picked when the file list
    /// changes.
    pub fn set_context(&mut self, snapshot: ContextSnapshot) {
        let previous: BTreeMap<String, bool> = self
            .context
            .iter()
            .map(|item| (item.id.clone(), item.selected))
            .collect();
        self.context = snapshot
            .pieces
            .iter()
            .map(|piece| {
                let id = the_id_of(piece);
                let selected = previous
                    .get(&id)
                    .copied()
                    .unwrap_or_else(|| sent_by_default(piece));
                ContextItem {
                    id,
                    piece: piece.clone(),
                    selected,
                }
            })
            .collect();
        self.snapshot = Some(snapshot);
    }

    /// Adds pieces to the context the user may choose from.
    ///
    /// The material of a question goes in here: it is shown in the panel like
    /// the rest of the context, it is sent unless the person says otherwise,
    /// and it travels with the question it belongs to.
    pub fn add_context(&mut self, pieces: Vec<Piece>) {
        for piece in pieces {
            let id = the_id_of(&piece);
            if self.context.iter().any(|item| item.id == id) {
                continue;
            }
            self.context.push(ContextItem {
                id,
                piece,
                selected: true,
            });
        }
    }

    /// What the context of the last snapshot was, in a line a person reads.
    ///
    /// It says how much is going out and whether it may leave the machine:
    /// both are things the person has to be able to see before they send.
    pub fn context_summary(&self) -> String {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return String::new();
        };
        let mut summary = format!(
            "{} 块 · 约 {} token",
            snapshot.pieces.len(),
            snapshot.total_tokens()
        );
        if snapshot.local_only {
            summary.push_str(" · 仅本机");
        }
        summary
    }

    /// Chooses or unchooses a context item.
    pub fn toggle_context(&mut self, id: &str) {
        if let Some(item) = self.context.iter_mut().find(|item| item.id == id) {
            item.selected = !item.selected;
        }
    }

    /// The context the user chose to send.
    pub fn selected_context(&self) -> Vec<&ContextItem> {
        self.context.iter().filter(|item| item.selected).collect()
    }

    /// Records a proposed change and waits for the user's decision.
    pub fn offer_diff(&mut self, path: String, patch: &str) {
        // The protocol repeats a proposal as the tool call moves on, and the
        // same patch is the same change: it must not become a second proposal
        // that nobody can settle, with the old hunks left to be applied
        // against the new patch.
        if self.patches.get(&path).is_some_and(|known| known == patch) {
            return;
        }
        let hunks = parse_hunks(patch);
        if hunks.is_empty() {
            return;
        }
        self.record(
            TraceKind::Change,
            format!("{path} · {} 个变更块", hunks.len()),
        );
        self.patches.insert(path.clone(), patch.to_owned());
        let proposal = DiffProposal {
            from_snapshot: false,
            path: path.clone(),
            hunks,
            base_version: None,
            base_text: None,
        };
        // A newer patch for a file that already has one waiting replaces it:
        // there is one change waiting for a path, and it is the last one the
        // agent proposed.
        match self
            .pending_diffs
            .iter()
            .position(|existing| existing.path == path)
        {
            Some(index) => self.pending_diffs[index] = proposal,
            None => self.pending_diffs.push(proposal),
        }
    }

    fn finish_snapshot_previews(&mut self, tool_call_id: &str) {
        let keys: Vec<_> = self
            .diff_previews
            .keys()
            .filter(|(id, _)| id == tool_call_id)
            .cloned()
            .collect();
        for key in keys {
            let base_text = self.snapshot_bases.remove(&key);
            let Some(hunks) = self.diff_previews.remove(&key) else {
                continue;
            };
            let Some(base_text) = base_text else {
                continue;
            };
            let (_, path) = key;
            if self.diff_for(&path).is_some() {
                continue;
            }
            self.pending_diffs.push(DiffProposal {
                from_snapshot: true,
                path,
                hunks,
                base_version: None,
                base_text: Some(base_text),
            });
        }
    }

    /// The change waiting for a decision about the given path.
    ///
    /// A path that has no change waiting returns nothing: the user is never
    /// asked about a file the agent did not touch.
    pub fn diff_for(&self, path: &str) -> Option<&DiffProposal> {
        self.pending_diffs
            .iter()
            .find(|proposal| proposal.path == path)
    }

    /// The change waiting for a decision about the given path, for editing.
    pub fn diff_for_mut(&mut self, path: &str) -> Option<&mut DiffProposal> {
        self.pending_diffs
            .iter_mut()
            .find(|proposal| proposal.path == path)
    }

    /// Records the buffer version the proposal was computed against.
    pub fn set_diff_base(&mut self, path: &str, version: u64, text: String) {
        if let Some(proposal) = self.diff_for_mut(path) {
            proposal.base_version = Some(version);
            if !proposal.from_snapshot {
                proposal.base_text = Some(text);
            }
        }
    }

    /// Decides one block of the proposed change.
    pub fn decide_hunk(&mut self, path: &str, index: usize, decision: HunkDecision) {
        let Some(proposal) = self.diff_for_mut(path) else {
            return;
        };
        let Some(hunk) = proposal.hunks.get_mut(index) else {
            return;
        };
        hunk.decision = decision;
        self.record(
            TraceKind::Approval,
            format!("{} · 第 {} 块", path, index + 1),
        );
    }

    /// Decides every block of the proposed change.
    pub fn decide_all_hunks(&mut self, path: &str, decision: HunkDecision) {
        let Some(proposal) = self.diff_for_mut(path) else {
            return;
        };
        for hunk in &mut proposal.hunks {
            hunk.decision = decision;
        }
        let count = proposal.hunks.len();
        self.record(TraceKind::Approval, format!("{path} · 全部 {count} 块"));
    }

    /// The blocks the user approved for the given path.
    pub fn approved_hunks(&self, path: &str) -> BTreeSet<usize> {
        self.diff_for(path)
            .map(|proposal| {
                proposal
                    .hunks
                    .iter()
                    .enumerate()
                    .filter(|(_, hunk)| hunk.decision == HunkDecision::Approved)
                    .map(|(index, _)| index)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Forgets the change about the given path.
    pub fn take_diff(&mut self, path: &str) -> Option<DiffProposal> {
        let index = self
            .pending_diffs
            .iter()
            .position(|proposal| proposal.path == path)?;
        Some(self.pending_diffs.remove(index))
    }

    /// Records that a change was written into the buffer.
    pub fn record_applied(&mut self, detail: String) {
        self.record(TraceKind::Applied, detail);
    }

    /// Records that a check ran.
    pub fn record_check(&mut self, detail: String) {
        self.record(TraceKind::Check, detail);
    }
}

/// Adds two numbers, when both of them are there.
///
/// A number that is not known stays not known: adding to nothing would make
/// a sum that says more than it knows.
fn add(left: Option<u64>, right: Option<u64>) -> Option<u64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left + right),
        _ => None,
    }
}

/// What the panel says about the way a turn ended.
fn stop_reason_label(reason: StopReason) -> String {
    match reason {
        StopReason::EndTurn => "正常结束".to_owned(),
        StopReason::MaxTokens => "达到 token 上限".to_owned(),
        StopReason::MaxTurnRequests => "达到请求次数上限".to_owned(),
        StopReason::Refusal => "被拒绝".to_owned(),
        StopReason::Cancelled => "被取消".to_owned(),
        StopReason::Unknown => "原因不明".to_owned(),
    }
}

/// Reads the blocks of a unified diff.
///
/// The patch is parsed here rather than by the diff crate, because the panel
/// shows what the agent proposes without knowing what the buffer holds: the
/// buffer is only checked when the change is applied.
///
/// The header of a block says how many lines of the old and the new text it
/// covers, and those counts are what tells the body from the next file of the
/// patch. Without them a `--- a/other.rs` line that follows a block would be
/// read as a removed line, and the block would carry the header of another
/// file as part of its text.
fn parse_hunks(patch: &str) -> Vec<HunkEntry> {
    let mut hunks: Vec<HunkEntry> = Vec::new();
    let mut current: Option<HunkEntry> = None;
    let mut old_left = 0usize;
    let mut new_left = 0usize;

    for line in patch.lines() {
        if let Some(header) = line.strip_prefix("@@ ") {
            flush(&mut hunks, &mut current);
            let (line_number, old_lines, new_lines) = hunk_header(header);
            old_left = old_lines;
            new_left = new_lines;
            current = Some(HunkEntry {
                line: line_number,
                added: Vec::new(),
                removed: Vec::new(),
                decision: HunkDecision::Pending,
            });
            continue;
        }

        if old_left == 0 && new_left == 0 {
            // The block is complete, so a header now belongs to the file
            // after this one. The panel asks about one file: the rest of the
            // patch is not a change to it.
            if line.starts_with("diff --git ") || line.starts_with("--- ") {
                flush(&mut hunks, &mut current);
                if !hunks.is_empty() {
                    break;
                }
                continue;
            }
            if line.starts_with("+++ ") {
                continue;
            }
        }

        let Some(hunk) = current.as_mut() else {
            continue;
        };
        if let Some(rest) = line.strip_prefix('+') {
            hunk.added.push(rest.to_owned());
            new_left = new_left.saturating_sub(1);
        } else if let Some(rest) = line.strip_prefix('-') {
            hunk.removed.push(rest.to_owned());
            old_left = old_left.saturating_sub(1);
        } else if line.starts_with(' ') {
            // A line both texts have: it is not part of the change, but it is
            // part of the block, and it is counted.
            old_left = old_left.saturating_sub(1);
            new_left = new_left.saturating_sub(1);
        }
    }
    flush(&mut hunks, &mut current);

    hunks
        .into_iter()
        .filter(|hunk| !hunk.added.is_empty() || !hunk.removed.is_empty())
        .collect()
}

/// Records the block that is being read, if there is one.
fn flush(hunks: &mut Vec<HunkEntry>, current: &mut Option<HunkEntry>) {
    if let Some(hunk) = current.take() {
        hunks.push(hunk);
    }
}

/// The first line of a block, and how many lines of each side it covers.
fn hunk_header(header: &str) -> (usize, usize, usize) {
    let mut parts = header.split_whitespace();
    let old = parts.next().unwrap_or("").strip_prefix('-').unwrap_or("");
    let new = parts.next().unwrap_or("").strip_prefix('+').unwrap_or("");
    let (old_start, old_lines) = range_of(old);
    let (_, new_lines) = range_of(new);
    (old_start, old_lines, new_lines)
}

/// Reads a `<start>` or `<start>,<count>` range.
fn range_of(text: &str) -> (usize, usize) {
    let mut parts = text.split(',');
    let start = parts.next().and_then(|text| text.parse().ok()).unwrap_or(1);
    let count = parts.next().and_then(|text| text.parse().ok()).unwrap_or(1);
    (start, count)
}

fn preview_hunks(old: &str, new: &str) -> Vec<HunkEntry> {
    if old == new {
        return Vec::new();
    }
    let old: Vec<_> = old.split_inclusive('\n').collect();
    let new: Vec<_> = new.split_inclusive('\n').collect();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old_end = old.len() - suffix;
    let new_end = new.len() - suffix;
    let matches = if old_end - prefix + new_end - prefix <= 2_000 {
        mobius_diff::diff_lines(&old[prefix..old_end], &new[prefix..new_end]).unwrap_or_default()
    } else {
        Vec::new()
    };
    let (mut old_start, mut new_start) = (prefix, prefix);
    let mut changes = Vec::new();
    for (old_index, new_index) in matches
        .into_iter()
        .map(|(a, b)| (a + prefix, b + prefix))
        .chain(std::iter::once((old_end, new_end)))
    {
        if old_start != old_index || new_start != new_index {
            let display_lines =
                |lines: &[&str]| lines.iter().map(|line| (*line).to_owned()).collect();
            changes.push(HunkEntry {
                line: old_start + 1,
                added: display_lines(&new[new_start..new_index]),
                removed: display_lines(&old[old_start..old_index]),
                decision: HunkDecision::Pending,
            });
        }
        old_start = old_index + 1;
        new_start = new_index + 1;
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;
    use mobius_agent_acp::{PermissionOption, PermissionRequest};
    use mobius_context::Span;

    #[test]
    fn tool_snapshots_refresh_the_read_only_preview() {
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        let update = |new_text: &str, status| SessionEvent::ToolCall {
            tool_call_id: "edit-1".into(),
            title: "edit".into(),
            kind: "edit".into(),
            status,
            content: vec![ToolCallContent::DiffSnapshot {
                path: "demo.rs".into(),
                old_text: "keep\n旧内容\nend\n".into(),
                new_text: new_text.into(),
            }],
        };
        panel.apply(update("keep\n新\nend\n", ToolStatus::InProgress));
        panel.apply(update("keep\n新内容 🚀\nend\n", ToolStatus::InProgress));
        let changes = panel.diff_previews.values().next().unwrap();
        assert_eq!(panel.diff_previews.len(), 1);
        assert_eq!(changes[0].line, 2);
        assert_eq!(changes[0].added, ["新内容 🚀\n"]);
        assert_eq!(changes[0].removed, ["旧内容\n"]);
        assert!(panel.pending_diffs.is_empty());
        panel.apply(update("keep\n新内容 🚀\nend\n", ToolStatus::Failed));
        assert!(panel.diff_previews.is_empty());
        panel.apply(update("keep\n新内容 🚀\nend\n", ToolStatus::InProgress));
        let mut completed = update("", ToolStatus::Completed);
        if let SessionEvent::ToolCall { content, .. } = &mut completed {
            content.clear();
        }
        panel.apply(completed);
        assert!(panel.diff_previews.is_empty());
        panel.set_diff_base("demo.rs", 5, "user edit".into());
        let proposal = panel.diff_for("demo.rs").unwrap();
        assert!(proposal.from_snapshot);
        assert_eq!(proposal.base_text.as_deref(), Some("keep\n旧内容\nend\n"));
        assert_eq!(proposal.hunks[0].added, ["新内容 🚀\n"]);
    }

    #[test]
    fn collects_the_transcript_and_the_tools() {
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        panel.apply(SessionEvent::Message {
            text: "hello ".to_owned(),
        });
        panel.apply(SessionEvent::Message {
            text: "world".to_owned(),
        });
        panel.apply(SessionEvent::ToolCall {
            tool_call_id: "call-1".to_owned(),
            title: "read_file".to_owned(),
            status: ToolStatus::InProgress,
            kind: "read".to_owned(),
            content: Vec::new(),
        });
        panel.apply(SessionEvent::ToolCall {
            tool_call_id: "call-1".to_owned(),
            title: String::new(),
            status: ToolStatus::Completed,
            kind: String::new(),
            content: Vec::new(),
        });

        assert_eq!(panel.transcript, "hello world");
        assert_eq!(panel.tools.len(), 1);
        assert_eq!(panel.tools[0].status, ToolStatus::Completed);
        assert_eq!(panel.tools[0].title, "read_file");
        assert_eq!(panel.tools[0].kind, "read");
    }

    #[test]
    fn a_new_turn_keeps_the_previous_exchange_in_history() {
        let mut panel = AgentPanel::new();
        panel.begin_turn_with_prompt("first question");
        panel.apply(SessionEvent::Message {
            text: "first answer".to_owned(),
        });

        panel.begin_turn_with_prompt("second question");

        assert_eq!(panel.history.len(), 1);
        assert_eq!(panel.history[0].prompt, "first question");
        assert_eq!(panel.history[0].response, "first answer");
        assert_eq!(panel.current_prompt, "second question");
        assert!(panel.transcript.is_empty());
    }

    #[test]
    fn a_finished_turn_clears_the_pending_permission() {
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        panel.apply(SessionEvent::PermissionRequested {
            request_id: 7,
            request: PermissionRequest {
                session_id: "s".to_owned(),
                tool_call_id: "call-9".to_owned(),
                title: "apply_diff".to_owned(),
                options: vec![PermissionOption {
                    option_id: "allow".to_owned(),
                    name: "Allow".to_owned(),
                    kind: "allow_once".to_owned(),
                }],
            },
        });
        assert!(panel.pending_permission().is_some());

        panel.apply(SessionEvent::TurnCompleted {
            stop_reason: StopReason::EndTurn,
        });
        assert!(panel.pending_permission().is_none());
        assert!(!panel.running);
    }

    #[test]
    fn a_second_permission_request_waits_its_turn() {
        // Two tool calls run in parallel and each of them asks. Answering the
        // one on screen must not leave the other unanswered.
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        for (request_id, tool_call_id) in [(7, "call-1"), (8, "call-2")] {
            panel.apply(SessionEvent::PermissionRequested {
                request_id,
                request: PermissionRequest {
                    session_id: "s".to_owned(),
                    tool_call_id: tool_call_id.to_owned(),
                    title: "apply_diff".to_owned(),
                    options: vec![PermissionOption {
                        option_id: "allow".to_owned(),
                        name: "Allow".to_owned(),
                        kind: "allow_once".to_owned(),
                    }],
                },
            });
        }

        assert_eq!(
            panel.pending_permission().map(|pending| pending.request_id),
            Some(7),
            "the first request is the one on screen"
        );
        panel.clear_pending_permission();
        assert_eq!(
            panel.pending_permission().map(|pending| pending.request_id),
            Some(8),
            "the second request takes its turn"
        );
        panel.clear_pending_permission();
        assert!(panel.pending_permission().is_none());
    }

    #[test]
    fn a_disconnect_is_reported_and_stops_the_turn() {
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        panel.apply(SessionEvent::Disconnected {
            reason: "the agent endpoint closed its output".to_owned(),
        });
        assert!(!panel.running);
        assert!(panel.error.is_some());
    }

    #[test]
    fn a_proposal_that_is_sent_twice_is_asked_about_once() {
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        let patch = "--- a/f.txt\n+++ b/f.txt\n@@ -1,1 +1,1 @@\n-a\n+A\n";
        panel.offer_diff("f.txt".to_owned(), patch);
        panel.offer_diff("f.txt".to_owned(), patch);

        assert_eq!(
            panel.pending_diffs.len(),
            1,
            "the same change is one change"
        );

        // A newer patch for the same file replaces the one that is waiting:
        // the hunks that are applied are the hunks of the last patch.
        panel.offer_diff(
            "f.txt".to_owned(),
            "--- a/f.txt\n+++ b/f.txt\n@@ -2,1 +2,1 @@\n-b\n+B\n",
        );
        assert_eq!(panel.pending_diffs.len(), 1);
        assert_eq!(
            panel.patches.get("f.txt").map(String::as_str),
            Some("--- a/f.txt\n+++ b/f.txt\n@@ -2,1 +2,1 @@\n-b\n+B\n")
        );
        assert_eq!(
            panel.diff_for("f.txt").map(|diff| diff.hunks[0].line),
            Some(2)
        );
    }

    #[test]
    fn a_proposed_change_is_split_into_blocks() {
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        panel.apply(SessionEvent::ToolCall {
            tool_call_id: "call-2".to_owned(),
            title: "request_diff".to_owned(),
            status: ToolStatus::InProgress,
            kind: "edit".to_owned(),
            content: vec![ToolCallContent::Diff {
                path: "src/app.rs".to_owned(),
                patch: "@@ -10,2 +10,3 @@\n keep\n-old\n+new\n+extra\n@@ -40,1 +41,1 @@\n-x\n+y\n"
                    .to_owned(),
            }],
        });

        let proposal = panel.diff_for("src/app.rs").expect("the change is offered");
        assert_eq!(proposal.path, "src/app.rs");
        assert_eq!(proposal.hunks.len(), 2);
        assert_eq!(proposal.hunks[0].line, 10);
        assert_eq!(
            proposal.hunks[0].added,
            vec!["new".to_owned(), "extra".to_owned()]
        );
        assert_eq!(proposal.hunks[0].removed, vec!["old".to_owned()]);
        assert_eq!(proposal.hunks[1].line, 40);
    }

    #[test]
    fn a_file_the_agent_did_not_touch_has_no_change_waiting() {
        let mut panel = AgentPanel::new();
        panel.offer_diff("a.rs".to_owned(), "@@ -1,1 +1,2 @@\n a\n+b\n");
        assert!(panel.diff_for("b.rs").is_none());
    }

    #[test]
    fn two_files_keep_their_own_changes() {
        let mut panel = AgentPanel::new();
        panel.offer_diff("a.rs".to_owned(), "@@ -1,1 +1,2 @@\n a\n+b\n");
        panel.offer_diff("b.rs".to_owned(), "@@ -5,1 +5,2 @@\n c\n+d\n");
        panel.decide_hunk("a.rs", 0, HunkDecision::Approved);

        assert_eq!(panel.approved_hunks("a.rs"), BTreeSet::from([0usize]));
        assert!(panel.approved_hunks("b.rs").is_empty());
        assert_eq!(panel.pending_diffs.len(), 2);
    }

    #[test]
    fn blocks_are_approved_one_at_a_time() {
        let mut panel = AgentPanel::new();
        panel.offer_diff(
            "f.txt".to_owned(),
            "@@ -1,1 +1,2 @@\n a\n+b\n@@ -5,1 +6,1 @@\n c\n+d\n",
        );
        panel.decide_hunk("f.txt", 0, HunkDecision::Approved);
        panel.decide_hunk("f.txt", 1, HunkDecision::Rejected);

        let proposal = panel.diff_for("f.txt").expect("the change is offered");
        assert_eq!(proposal.approved_count(), 1);
        assert_eq!(proposal.rejected_count(), 1);
        assert!(proposal.is_settled());
        assert_eq!(panel.approved_hunks("f.txt"), BTreeSet::from([0usize]));
    }

    #[test]
    fn a_whole_file_can_be_approved_at_once() {
        let mut panel = AgentPanel::new();
        panel.offer_diff(
            "f.txt".to_owned(),
            "@@ -1,1 +1,2 @@\n a\n+b\n@@ -5,1 +6,1 @@\n c\n+d\n",
        );
        panel.decide_all_hunks("f.txt", HunkDecision::Approved);

        let proposal = panel.diff_for("f.txt").expect("the change is offered");
        assert_eq!(proposal.approved_count(), 2);
        assert_eq!(proposal.rejected_count(), 0);
    }

    #[test]
    fn a_whole_file_can_be_rejected_at_once() {
        let mut panel = AgentPanel::new();
        panel.offer_diff("f.txt".to_owned(), "@@ -1,1 +1,2 @@\n a\n+b\n");
        panel.decide_all_hunks("f.txt", HunkDecision::Rejected);

        let proposal = panel.diff_for("f.txt").expect("the change is offered");
        assert_eq!(proposal.approved_count(), 0);
        assert!(panel.approved_hunks("f.txt").is_empty());
    }

    #[test]
    fn the_context_keeps_what_the_user_chose() {
        let mut panel = AgentPanel::new();
        let piece = Piece::new(
            PieceKind::NearbyFile,
            "src/app.rs",
            Span::new(0, 1),
            "fn main() {}",
            "邻近文件",
        );
        // A file next door is not sent until the person says so.
        panel.set_context(ContextSnapshot::new(vec![piece.clone()]));
        assert!(panel.selected_context().is_empty());
        panel.toggle_context("nearby-file:src/app.rs");
        assert_eq!(panel.selected_context().len(), 1);

        // The list changes, the choice does not.
        panel.set_context(ContextSnapshot::new(vec![piece]));
        assert_eq!(panel.selected_context().len(), 1);
    }

    #[test]
    fn an_unchosen_context_item_is_not_sent() {
        let mut panel = AgentPanel::new();
        let piece = Piece::new(
            PieceKind::NearbyFile,
            "a.rs",
            Span::new(0, 1),
            "text",
            "邻近文件",
        );
        panel.set_context(ContextSnapshot::new(vec![piece]));
        assert!(panel.selected_context().is_empty());
    }

    #[test]
    fn the_file_that_is_open_is_sent_unless_the_person_says_otherwise() {
        let mut panel = AgentPanel::new();
        let piece = Piece::new(
            PieceKind::VisibleRange,
            "a.rs",
            Span::new(0, 1),
            "text",
            "光标附近",
        );
        panel.set_context(ContextSnapshot::new(vec![piece]));
        assert_eq!(panel.selected_context().len(), 1);
    }

    #[test]
    fn the_summary_says_how_much_is_going_out() {
        let mut panel = AgentPanel::new();
        let piece = Piece::new(
            PieceKind::VisibleRange,
            "a.rs",
            Span::new(0, 1),
            "abcd",
            "光标附近",
        );
        panel.set_context(ContextSnapshot::new(vec![piece]));
        assert_eq!(panel.context_summary(), "1 块 · 约 1 token");
    }

    #[test]
    fn the_summary_says_when_the_request_may_not_leave_the_machine() {
        let mut panel = AgentPanel::new();
        let piece = Piece::new(
            PieceKind::VisibleRange,
            "a.rs",
            Span::new(0, 1),
            "abcd",
            "附近",
        )
        .local();
        panel.set_context(ContextSnapshot::new(vec![piece]));
        assert!(panel.context_summary().contains("仅本机"));
    }

    #[test]
    fn a_block_does_not_swallow_the_header_of_the_next_file() {
        // The patch names two files. The panel was asked about the first one,
        // so its block is the change, and the second file's header is not a
        // removed line of it.
        let patch = "--- a/f1.txt\n+++ b/f1.txt\n@@ -1,1 +1,1 @@\n-a\n+A\n\
                     --- a/f2.txt\n+++ b/f2.txt\n@@ -1,1 +1,1 @@\n-b\n+B\n";
        let hunks = parse_hunks(patch);

        assert_eq!(hunks.len(), 1, "only the file the panel was asked about");
        assert_eq!(hunks[0].line, 1);
        assert_eq!(hunks[0].removed, vec!["a".to_owned()]);
        assert_eq!(hunks[0].added, vec!["A".to_owned()]);
    }

    #[test]
    fn a_removed_line_that_starts_with_two_dashes_is_not_a_header() {
        // The block says it covers two lines of the old text, so both lines
        // are its own, even the one that begins with `-- `.
        let patch =
            "--- a/f.txt\n+++ b/f.txt\n@@ -1,2 +1,1 @@\n-- old comment\n-let x = 1;\n+let x = 2;\n";
        let hunks = parse_hunks(patch);

        assert_eq!(hunks.len(), 1);
        assert_eq!(
            hunks[0].removed,
            vec!["- old comment".to_owned(), "let x = 1;".to_owned()]
        );
        assert_eq!(hunks[0].added, vec!["let x = 2;".to_owned()]);
    }

    #[test]
    fn the_trace_records_what_happened() {
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        panel.offer_diff("f.txt".to_owned(), "@@ -1,1 +1,2 @@\n a\n+b\n");
        panel.decide_hunk("f.txt", 0, HunkDecision::Approved);
        panel.record_applied("写入 1 个变更块，版本 4 → 5".to_owned());

        let kinds: Vec<TraceKind> = panel.trace.iter().map(|entry| entry.kind).collect();
        assert!(kinds.contains(&TraceKind::Turn));
        assert!(kinds.contains(&TraceKind::Change));
        assert!(kinds.contains(&TraceKind::Approval));
        assert!(kinds.contains(&TraceKind::Applied));
    }

    #[test]
    fn a_new_turn_does_not_erase_the_trace() {
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        panel.record_check("检查通过".to_owned());
        panel.begin_turn();
        assert!(
            panel
                .trace
                .iter()
                .any(|entry| entry.kind == TraceKind::Check)
        );
    }

    #[test]
    fn the_audit_is_the_part_of_the_trace_that_changed_something() {
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        panel.offer_diff("f.txt".to_owned(), "@@ -1,1 +1,2 @@\n a\n+b\n");
        panel.decide_hunk("f.txt", 0, HunkDecision::Approved);
        panel.record_applied("写入 1 个变更块".to_owned());
        panel.record_check("检查通过".to_owned());

        let audited: Vec<TraceKind> = panel.audit().iter().map(|entry| entry.kind).collect();
        assert!(audited.contains(&TraceKind::Approval));
        assert!(audited.contains(&TraceKind::Applied));
        assert!(audited.contains(&TraceKind::Check));
        // The turn itself is in the trace, but it did not change anything.
        assert!(!audited.contains(&TraceKind::Turn));
    }

    #[test]
    fn a_usage_that_is_reported_is_kept_and_added_up() {
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        panel.apply(SessionEvent::Usage {
            usage: Usage {
                input: Some(100),
                output: Some(20),
                total: Some(120),
            },
        });
        assert_eq!(panel.usage.unwrap().total, Some(120));
        assert_eq!(panel.total_usage.unwrap().input, Some(100));

        panel.begin_turn();
        panel.apply(SessionEvent::Usage {
            usage: Usage {
                input: Some(50),
                output: Some(10),
                total: Some(60),
            },
        });
        assert_eq!(panel.total_usage.unwrap().input, Some(150));
        assert_eq!(panel.total_usage.unwrap().total, Some(180));
    }

    #[test]
    fn an_endpoint_that_reports_no_tokens_says_so() {
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        assert!(panel.usage.is_none());
        assert_eq!(panel.usage_summary(), "未上报");
    }

    #[test]
    fn the_clock_of_the_turn_moves_on() {
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        assert!(panel.running);
        assert_eq!(panel.elapsed, Some(Duration::ZERO));
        std::thread::sleep(Duration::from_millis(5));
        panel.refresh_the_clock();
        assert!(panel.elapsed.unwrap() >= Duration::from_millis(4));
    }

    #[test]
    fn a_finished_turn_stops_the_clock() {
        let mut panel = AgentPanel::new();
        panel.begin_turn();
        panel.apply(SessionEvent::TurnCompleted {
            stop_reason: StopReason::EndTurn,
        });
        assert!(!panel.running);
        assert_eq!(panel.elapsed, None);
        assert!(
            panel
                .trace
                .iter()
                .any(|entry| entry.kind == TraceKind::Finished)
        );
    }
}
