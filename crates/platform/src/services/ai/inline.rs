//! The suggestion that stands at the caret.
//!
//! This is the part of the inline completion that belongs to the editor and
//! not to the model: when the model is asked, what is asked, when the answer
//! is thrown away, and what the keys do with the text that is on offer.
//!
//! The rules are the ones the editors that have this feature agree on:
//!
//! - the model is asked on a thread of its own, and the window never waits
//!   for it;
//! - the answer that comes after the budget of the editor is thrown away, and
//!   so is the answer about a text that has moved on since;
//! - the answer is a *suggestion*: it is drawn as ghost text at the caret,
//!   and it is only put into the document when a key says so;
//! - nothing happens when there is no model: the editor does not write code
//!   on its own, and it does not pretend to.
//!
//! The model itself is somewhere else: [ADR-0013] says that the place where
//! the model runs is not the business of the caller.
//!
//! [ADR-0013]: ../../../docs/adr/0013-inference-backend.md

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        mpsc::{Receiver, TryRecvError, channel},
    },
    time::{Duration, Instant},
};

use mobius_editor_core::Editor;
use mobius_inference::completion::{
    CompletionBackend, CompletionRequest, backend_from_env, budget_from_env, trim_to_the_block,
};
use mobius_render::Layer;
use mobius_text::{Buffer, BufferVersion, TextOffset};

use super::gpu_gate::GpuGate;

/// The GPU time of drawing one line of ghost text, in milliseconds.
///
/// It is the work the editor does when the answer becomes something the
/// person can see: the text is shaped and drawn. The number is the measured
/// cost of one line, and it is what the interactive layer is charged.
pub const GHOST_TEXT_COST_MS: f32 = 0.2;

/// How many lines before the caret go into the question.
///
/// The window is kept small on purpose: the model reads the whole prefix
/// again when the text before it has changed, and a long prefix is a long
/// wait.
pub const PREFIX_LINES: usize = 40;

/// How many lines after the caret go into the question.
///
/// The model has to know what is after the caret, or it writes what is
/// already written.
pub const SUFFIX_LINES: usize = 20;

/// How many lines the answer may have.
pub const MAX_LINES: usize = 20;

/// How many characters may be on the line after the caret.
///
/// When there is more of the line after the caret than this, the person is
/// changing what is written and not writing what comes next.
pub const MAX_AFTER: usize = 8;

/// How many tokens the answer may have.
pub const MAX_TOKENS: usize = 64;

/// How long the hands have to be still before the model is asked.
///
/// A question about a text that is still being written is of no use: the
/// answer is about a text that is gone by the time it comes. The window
/// wakes up every hundred milliseconds, so the question goes out with the
/// first wake-up after the hands are still.
pub const DEBOUNCE: Duration = Duration::from_millis(60);

/// The suggestion that is on offer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// The text that is on offer.
    pub text: String,
    /// The offset of the caret when the question was asked.
    pub offset: usize,
    /// The version of the text when the question was asked.
    pub version: BufferVersion,
    /// Which tab of the window it belongs to.
    pub tab: usize,
}

/// What the model said.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Said {
    /// A piece of the answer, as it arrived.
    Piece(String),
    /// The answer is over: the whole text, or the reason there is none.
    Done(Result<String, String>),
}

/// The answer of the model, with the place it was asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Answer {
    /// What the model said.
    said: Said,
    /// The offset of the caret when it was asked.
    offset: usize,
    /// The version of the text when it was asked.
    version: BufferVersion,
    /// Which tab of the window it was asked in.
    tab: usize,
    /// When the question was asked.
    asked_at: Instant,
    /// The indentation of the line of the caret.
    ///
    /// The answer is cut where it leaves the block of the line, and the
    /// indentation of that line is what says where the block ends.
    indent: usize,
}

/// The answer that is coming, piece by piece.
///
/// The pieces of one answer are put together: the ghost text grows while the
/// answer comes, and the first word is on offer long before the last one.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Coming {
    /// The text that has arrived so far.
    text: String,
    /// The offset of the caret when the question was asked.
    offset: usize,
    /// The version of the text when the question was asked.
    version: BufferVersion,
    /// Which tab of the window it was asked in.
    tab: usize,
    /// When the question was asked.
    asked_at: Instant,
    /// The indentation of the line of the caret.
    indent: usize,
}

/// The inline completion of the editor.
///
/// The model is asked on a thread of its own: the window keeps drawing
/// while the model thinks. The answer that comes late, or that is about a
/// text that has moved on, is thrown away.
pub struct Inline {
    /// The model that answers. There is none when no model was named.
    backend: Option<Arc<dyn CompletionBackend>>,
    /// The answer that is on its way.
    answer: Option<Receiver<Answer>>,
    /// The suggestion that is on offer.
    suggestion: Option<Suggestion>,
    /// The text the last question was about.
    ///
    /// The same text is not asked about twice: the answer would be the same
    /// answer.
    asked: Option<String>,
    /// The text that is waiting to be asked about, and when it stopped
    /// changing.
    pending: Option<(usize, Instant)>,
    /// How long the editor waits for an answer.
    budget: Duration,
    /// The door between the completion and the device.
    ///
    /// Drawing the ghost text is work of the interactive layer, and the layer
    /// has a share of the frame. When the frame has no room, the answer waits
    /// for the next one instead of making the frame late.
    gate: GpuGate,
    /// The answers that came and could not be shown yet.
    ///
    /// There can be more than one: the pieces of an answer come one after
    /// another, and the frame may have room for only some of them.
    waiting: VecDeque<Answer>,
    /// The answer that is coming, piece by piece.
    coming: Option<Coming>,
    /// Where the work of the completion goes: `local` or `remote`.
    ///
    /// It is the place of the route of the routing table
    /// ([ADR-0013] §2), and it is written down with the work
    /// ([ADR-0013] §6).
    place: &'static str,
    /// The work that was done, for the telemetry.
    ///
    /// The facts and nothing else: the kind of work, where it went, how many
    /// tokens it was, how long it took and whether it was called off.
    works: Vec<crate::telemetry::Work>,
    /// Wakes the owner after a completion piece has been queued.
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Default for Inline {
    fn default() -> Self {
        Self::new()
    }
}

impl Inline {
    /// Makes the inline completion of the editor.
    pub fn new() -> Self {
        Self::with_backend(backend_from_env().ok())
    }

    /// Makes the inline completion of the editor, with the model that answers.
    ///
    /// The model is a backend of [ADR-0013]: the caller does not know where
    /// it runs. A caller that has a model of its own puts it here.
    ///
    /// [ADR-0013]: ../../../docs/adr/0013-inference-backend.md
    pub fn with_backend(backend: Option<Arc<dyn CompletionBackend>>) -> Self {
        Self {
            backend,
            answer: None,
            suggestion: None,
            asked: None,
            pending: None,
            budget: budget_from_env(),
            gate: GpuGate::open(),
            waiting: VecDeque::new(),
            coming: None,
            place: "local",
            works: Vec::new(),
            wake: None,
        }
    }

    /// Installs the callback that wakes the owner when completion output arrives.
    pub fn set_wake(&mut self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.wake = Some(wake);
    }

    /// Says where the work of the completion goes.
    ///
    /// It is the place of the route: `local` when the model runs on this
    /// machine, `remote` when the code goes somewhere else.
    pub fn set_the_place_the_work_goes(&mut self, place: &'static str) {
        self.place = place;
    }

    /// The work that was done, and is not written down yet.
    ///
    /// The window takes them and writes them down: the service does not know
    /// whether the person allows the telemetry to be written.
    pub fn take_the_works(&mut self) -> Vec<crate::telemetry::Work> {
        std::mem::take(&mut self.works)
    }

    /// Puts the model that answers in place.
    ///
    /// The model is asked about the place the settings of the person say: a
    /// person who wrote down where the model is wants to use it now, and not
    /// after a restart.
    pub fn set_backend(&mut self, backend: Option<Arc<dyn CompletionBackend>>) {
        self.backend = backend;
    }

    /// Puts the door of the device in.
    ///
    /// The completion asks the scheduler of the device whether the frame has
    /// room for the ghost text; the answer that comes when it does not is
    /// kept and offered on a later frame.
    pub fn set_gate(&mut self, gate: GpuGate) {
        self.gate = gate;
    }

    /// Notes that the text has changed, so that the model is asked about it.
    ///
    /// The question does not go out at once: it goes out when the hands have
    /// been still for a moment. A question about a text that is still being
    /// written is of no use.
    pub fn note_the_change(&mut self, tab: usize) {
        self.pending = Some((tab, Instant::now()));
    }

    /// Whether there is a model to ask.
    pub fn is_ready(&self) -> bool {
        self.backend.is_some()
    }

    /// The name of the model that answers.
    pub fn backend_name(&self) -> Option<&str> {
        self.backend.as_ref().map(|backend| backend.name())
    }

    /// Asks the model what could come next at the caret.
    ///
    /// The question is asked on a thread of its own: the window keeps
    /// drawing while the model thinks. Returns whether the question was
    /// asked.
    pub fn ask(&mut self, tab: usize, editor: &Editor) -> bool {
        let Some(backend) = self.backend.clone() else {
            return false;
        };
        let buffer = editor.buffer();
        let caret = editor.caret().0;
        // A selection is not a place where something comes next: the person
        // is changing what is written.
        if editor
            .selections()
            .iter()
            .any(|selection| !selection.range(buffer).is_empty())
        {
            return false;
        }
        let Some(question) = question_of(buffer, caret) else {
            return false;
        };
        if self.asked.as_deref() == Some(question.prefix.as_str()) {
            return false;
        }
        let request = CompletionRequest {
            prefix: question.prefix.clone(),
            suffix: question.suffix.clone(),
            max_tokens: MAX_TOKENS,
            deadline: self.budget,
        };
        let indent = question.indent;
        let version = buffer.version();
        let offset = caret;
        let asked_at = Instant::now();
        let (sender, answers) = channel();
        let wake = self.wake.clone();
        // The thread is left to finish on its own: the window may be gone by
        // then, and the answer is dropped then.
        std::thread::spawn(move || {
            // The answer comes in pieces: every piece is sent as soon as it
            // is there, so that the ghost text grows while the model is
            // still writing.
            let mut pieces: Vec<String> = Vec::new();
            let result = backend.complete_in_pieces(&request, &mut |piece| {
                pieces.push(piece.to_owned());
                let _ = sender.send(Answer {
                    said: Said::Piece(piece.to_owned()),
                    offset,
                    version,
                    tab,
                    asked_at,
                    indent,
                });
                if let Some(wake) = wake.as_ref() {
                    wake();
                }
            });
            let text = match result {
                Ok(completion) => {
                    // The whole answer is the pieces that arrived: a server
                    // that streams says the same thing in pieces.
                    let whole = if pieces.is_empty() {
                        completion.text
                    } else {
                        pieces.concat()
                    };
                    Ok(trim_to_the_block(&whole, indent, MAX_LINES))
                }
                Err(error) => Err(error.to_string()),
            };
            let _ = sender.send(Answer {
                said: Said::Done(text),
                offset,
                version,
                tab,
                asked_at,
                indent,
            });
            if let Some(wake) = wake {
                wake();
            }
        });
        self.answer = Some(answers);
        self.asked = Some(question.prefix);
        // The suggestion that was on offer is about a text that has changed.
        self.suggestion = None;
        // The pieces of the answer that was before are not pieces of this one.
        self.coming = None;
        true
    }

    /// Whether an answer is on its way.
    ///
    /// The window wakes up more often while an answer is coming: the ghost
    /// text is written as the pieces arrive, and an answer that waits for
    /// the next wake-up is an answer the person sees late.
    pub fn is_waiting(&self) -> bool {
        self.answer.is_some()
    }

    /// Collects the answer of the model, if it has come.
    ///
    /// The question goes out from here as well: the window wakes up every
    /// hundred milliseconds, and the question goes out with the first
    /// wake-up after the hands have been still.
    ///
    /// Returns whether something changed, so that the window knows that it
    /// has to draw again.
    pub fn poll(&mut self, editor: &Editor) -> bool {
        let mut changed = false;
        // The question goes out when the hands have been still for a moment,
        // and only when no question is on its way: one question at a time.
        if self.answer.is_none()
            && let Some((tab, still_since)) = self.pending
            && still_since.elapsed() >= DEBOUNCE
        {
            self.pending = None;
            changed |= self.ask(tab, editor);
        }
        // An answer that came when the frame had no room for it is offered
        // again now: the ghost text is work of the interactive layer, and the
        // layer has a share of the frame.
        if let Some(answer) = self.waiting.pop_front() {
            if !self.gate.allows(Layer::Interactive, GHOST_TEXT_COST_MS) {
                self.waiting.push_front(answer);
                return changed;
            }
            changed |= self.offer(answer, editor);
            return changed;
        }
        let Some(answers) = self.answer.as_ref() else {
            return changed;
        };
        let answer = match answers.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return changed,
            Err(TryRecvError::Disconnected) => {
                self.answer = None;
                return changed;
            }
        };
        if !self.gate.allows(Layer::Interactive, GHOST_TEXT_COST_MS) {
            // The frame is full: the answer is kept and offered on a later
            // frame. The answer is not thrown away — it is worth less than
            // the frame it would make late, and that is all.
            self.waiting.push_back(answer);
            return changed;
        }
        changed | self.offer(answer, editor)
    }

    /// Offers the answer of the model, when it is still worth something.
    fn offer(&mut self, answer: Answer, editor: &Editor) -> bool {
        let buffer = editor.buffer();
        let caret = editor.caret().0;
        match answer.said {
            Said::Piece(piece) => {
                // A piece that is late is of no use: the person has moved on,
                // and the text it was written for is gone.
                if answer.asked_at.elapsed() > self.budget {
                    return true;
                }
                // The piece is of no use when the text has moved on since the
                // question. The question is asked again for the text that is
                // there now: one question at a time, and the last one is
                // about the text the person has finished with.
                if answer.version != buffer.version() {
                    self.asked = None;
                    self.pending = Some((answer.tab, Instant::now()));
                    self.coming = None;
                    return true;
                }
                // The piece is of no use when the caret is somewhere else.
                if answer.offset != caret {
                    return true;
                }
                // The pieces of one answer are put together: the ghost text
                // grows while the answer comes.
                let coming = self.coming.get_or_insert_with(|| Coming {
                    text: String::new(),
                    offset: answer.offset,
                    version: answer.version,
                    tab: answer.tab,
                    asked_at: answer.asked_at,
                    indent: answer.indent,
                });
                if coming.offset != answer.offset || coming.version != answer.version {
                    // A piece of another answer: the one that was coming is
                    // not the one that is coming now.
                    *coming = Coming {
                        text: String::new(),
                        offset: answer.offset,
                        version: answer.version,
                        tab: answer.tab,
                        asked_at: answer.asked_at,
                        indent: answer.indent,
                    };
                }
                coming.text.push_str(&piece);
                let text = trim_to_the_block(&coming.text, coming.indent, MAX_LINES);
                if text.trim().is_empty() {
                    return true;
                }
                self.suggestion = Some(Suggestion {
                    text,
                    offset: answer.offset,
                    version: answer.version,
                    tab: answer.tab,
                });
                true
            }
            Said::Done(result) => {
                // The answer is over: no more pieces are coming.
                self.answer = None;
                self.coming = None;
                let duration = answer.asked_at.elapsed().as_millis() as u64;
                match result {
                    Ok(text) => {
                        // The answer is of no use when it is late: the person
                        // has moved on, and the text it was written for is
                        // gone.
                        if answer.asked_at.elapsed() > self.budget {
                            self.remember_the_work(0, duration, true);
                            return true;
                        }
                        // The answer is of no use when the text has moved on
                        // since the question. The question is asked again for
                        // the text that is there now: one question at a time,
                        // and the last one is about the text the person has
                        // finished with.
                        if answer.version != buffer.version() {
                            // The text may be the same as it was: the
                            // question about it is asked again.
                            self.asked = None;
                            self.pending = Some((answer.tab, Instant::now()));
                            self.remember_the_work(
                                mobius_text::token_count(&text),
                                duration,
                                true,
                            );
                            return true;
                        }
                        // The answer is of no use when the caret is somewhere
                        // else.
                        if answer.offset != caret {
                            self.remember_the_work(
                                mobius_text::token_count(&text),
                                duration,
                                true,
                            );
                            return true;
                        }
                        if text.trim().is_empty() {
                            self.remember_the_work(0, duration, true);
                            return true;
                        }
                        self.remember_the_work(
                            mobius_text::token_count(&text),
                            duration,
                            false,
                        );
                        self.suggestion = Some(Suggestion {
                            text,
                            offset: answer.offset,
                            version: answer.version,
                            tab: answer.tab,
                        });
                    }
                    Err(error) => {
                        // A model that cannot be reached is not the business
                        // of the person who is typing: the editor says
                        // nothing.
                        self.remember_the_work(0, duration, true);
                        tracing::warn!("the model did not answer: {error}");
                    }
                }
                true
            }
        }
    }

    /// Writes down that a piece of work was done.
    ///
    /// What is written down is the facts of the work and nothing about what
    /// the work was about ([ADR-0013] §6).
    fn remember_the_work(&mut self, tokens: usize, duration_ms: u64, cancelled: bool) {
        let work = crate::telemetry::Work::new("completion", self.place)
            .worth(tokens)
            .took(duration_ms);
        self.works
            .push(if cancelled { work.called_off() } else { work });
    }

    /// The suggestion that is on offer.
    pub fn suggestion(&self) -> Option<&Suggestion> {
        self.suggestion.as_ref()
    }

    /// Whether the suggestion belongs to the tab that is on screen.
    pub fn is_for(&self, tab: usize) -> bool {
        self.suggestion
            .as_ref()
            .is_some_and(|suggestion| suggestion.tab == tab)
    }

    /// The text of the suggestion that is on offer, when it still belongs to
    /// the text that is there now.
    ///
    /// A suggestion that is about another text is of no use: it would stand
    /// at a place where it does not belong. The tab is part of that: another
    /// file may have the same caret in the same version of its text.
    pub fn ghost_text(&self, tab: usize, editor: &Editor) -> Option<&str> {
        let suggestion = self.suggestion.as_ref()?;
        if suggestion.tab != tab {
            return None;
        }
        if suggestion.offset != editor.caret().0 {
            return None;
        }
        if suggestion.version != editor.buffer().version() {
            return None;
        }
        Some(suggestion.text.as_str())
    }

    /// Puts the suggestion into the text.
    pub fn accept(&mut self, editor: &mut Editor) -> bool {
        self.take(editor, |text| text.to_owned())
    }

    /// Puts the first line of the suggestion into the text.
    pub fn accept_first_line(&mut self, editor: &mut Editor) -> bool {
        self.take(editor, |text| {
            text.lines()
                .next()
                .unwrap_or_default()
                .trim_end()
                .to_owned()
        })
    }

    /// Puts the next word of the suggestion into the text.
    pub fn accept_next_word(&mut self, editor: &mut Editor) -> bool {
        self.take(editor, next_word_of)
    }

    /// Throws the suggestion away.
    pub fn dismiss(&mut self) {
        self.suggestion = None;
        self.coming = None;
    }

    /// Takes the suggestion into the text, and takes the part of it that the
    /// key asks for.
    fn take(&mut self, editor: &mut Editor, pick: impl Fn(&str) -> String) -> bool {
        let Some(suggestion) = self.suggestion.take() else {
            return false;
        };
        if suggestion.offset != editor.caret().0 {
            return false;
        }
        let text = pick(&suggestion.text);
        if text.is_empty() {
            return false;
        }
        editor.insert(&text).is_ok()
    }
}

/// The question about the place of the caret.
///
/// The question is the text before the caret and the text after it. There is
/// no question when there is a lot of text after the caret on its own line:
/// the person is changing what is written there, not writing what comes
/// next.
fn question_of(buffer: &Buffer, caret: usize) -> Option<Question> {
    let caret = caret.min(buffer.len().0);
    let line = buffer.line_of_offset(caret);
    let range = buffer.line_range(line);
    let after = buffer.slice(TextOffset(caret)..range.end);
    if after.chars().count() > MAX_AFTER {
        return None;
    }
    let before = buffer.slice(range.start..TextOffset(caret));
    let indent = before
        .chars()
        .take_while(|character| *character == ' ' || *character == '\t')
        .count();
    let first = line.saturating_sub(PREFIX_LINES);
    let mut last = (line + SUFFIX_LINES).min(buffer.line_count().saturating_sub(1));
    // The last line of a document that ends with a line break is empty, and
    // there is nothing of it to send.
    if last > line && buffer.line_text(last).is_empty() {
        last -= 1;
    }
    let prefix = buffer.slice(buffer.line_range(first).start..TextOffset(caret));
    let suffix = buffer.slice(TextOffset(caret)..buffer.line_range(last).end);
    Some(Question {
        prefix,
        suffix,
        indent,
    })
}

/// The question that is asked.
struct Question {
    /// The text before the caret.
    prefix: String,
    /// The text after the caret.
    suffix: String,
    /// How many characters of white space the line of the caret begins with.
    indent: usize,
}

/// The word that comes first in the text.
///
/// The word is the run of letters and digits that the text begins with. The
/// white space before it is of no use: it is in the text already, or it
/// belongs to the line the caret is on. A text that begins with something
/// else — a bracket, a point — has that first character taken, so that the
/// key always does something.
fn next_word_of(text: &str) -> String {
    let trimmed = text.trim_start();
    let mut end = 0;
    for (index, character) in trimmed.char_indices() {
        if !character.is_alphanumeric() && character != '_' {
            break;
        }
        end = index + character.len_utf8();
    }
    if end == 0 {
        let first = trimmed.chars().next().map(|c| c.len_utf8()).unwrap_or(0);
        return trimmed[..first].to_owned();
    }
    trimmed[..end].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mobius_inference::completion::{Completion, CompletionError, CompletionRequest};

    fn editor_of(text: &str) -> Editor {
        let mut editor = Editor::new(text);
        editor.set_carets(&[TextOffset(text.len())]);
        editor
    }

    /// A model that always says the same thing.
    struct TheModel {
        answer: String,
    }

    impl CompletionBackend for TheModel {
        fn name(&self) -> &str {
            "测试模型"
        }

        fn complete(&self, _request: &CompletionRequest) -> Result<Completion, CompletionError> {
            Ok(Completion {
                text: self.answer.clone(),
            })
        }
    }

    /// A model that is of no use.
    struct SilentModel;

    impl CompletionBackend for SilentModel {
        fn name(&self) -> &str {
            "不说话的模型"
        }

        fn complete(&self, _request: &CompletionRequest) -> Result<Completion, CompletionError> {
            Err(CompletionError::Unreachable("没有回答".to_owned()))
        }
    }

    /// A model that answers in pieces, one piece after the other.
    struct TheStreamingModel {
        pieces: Vec<String>,
    }

    impl CompletionBackend for TheStreamingModel {
        fn name(&self) -> &str {
            "会说话的模型"
        }

        fn complete(&self, _request: &CompletionRequest) -> Result<Completion, CompletionError> {
            Ok(Completion {
                text: self.pieces.concat(),
            })
        }

        fn complete_in_pieces(
            &self,
            _request: &CompletionRequest,
            on_piece: &mut dyn FnMut(&str),
        ) -> Result<Completion, CompletionError> {
            for piece in &self.pieces {
                on_piece(piece);
            }
            Ok(Completion {
                text: self.pieces.concat(),
            })
        }
    }

    /// An inline completion that asks the model that says `answer`.
    fn inline_of(answer: &str) -> Inline {
        Inline::with_backend(Some(Arc::new(TheModel {
            answer: answer.to_owned(),
        })))
    }

    /// Waits for the answer of the model.
    fn wait_for_the_answer(inline: &mut Inline, editor: &Editor) -> bool {
        for _ in 0..400 {
            if inline.poll(editor) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    /// Waits for the work of the answer to be written down.
    ///
    /// The answer comes in pieces, and the work is written down when the
    /// answer is over: the wait is until the work is there.
    fn wait_for_the_work(inline: &mut Inline, editor: &Editor) -> Vec<crate::telemetry::Work> {
        for _ in 0..400 {
            inline.poll(editor);
            let works = inline.take_the_works();
            if !works.is_empty() {
                return works;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Vec::new()
    }

    #[test]
    fn the_answer_of_the_model_becomes_a_suggestion() {
        let mut inline = inline_of("42;");
        let mut editor = editor_of("let value = 1;\n");
        editor.set_carets(&[TextOffset(12)]);
        assert!(inline.ask(0, &editor));
        assert!(wait_for_the_answer(&mut inline, &editor));
        let suggestion = inline.suggestion().expect("there is a suggestion");
        assert_eq!(suggestion.text, "42;");
        assert_eq!(suggestion.offset, 12);
    }

    #[test]
    fn the_work_of_the_completion_is_written_down() {
        let mut inline = inline_of("42;");
        inline.set_the_place_the_work_goes("remote");
        let mut editor = editor_of("let value = 1;\n");
        editor.set_carets(&[TextOffset(12)]);
        assert!(inline.ask(0, &editor));
        let works = wait_for_the_work(&mut inline, &editor);
        assert_eq!(works.len(), 1, "the work of the completion is written down");
        let work = works[0];
        assert_eq!(work.task, "completion");
        assert_eq!(work.placement, "remote");
        assert!(work.tokens > 0, "the answer is worth tokens");
        assert!(!work.cancelled);
        // What is written down is the facts and nothing else.
        assert_eq!(work.to_event("ai.completion").details.len(), 5);
    }

    #[test]
    fn an_answer_that_is_of_no_use_is_written_down_as_called_off() {
        let mut inline = inline_of("42;");
        // The budget is a nanosecond: nothing can arrive in time.
        inline.budget = Duration::from_nanos(1);
        let mut editor = editor_of("let value = 1;\n");
        editor.set_carets(&[TextOffset(12)]);
        assert!(inline.ask(0, &editor));
        let works = wait_for_the_work(&mut inline, &editor);
        assert_eq!(works.len(), 1);
        assert!(works[0].cancelled, "the answer was of no use");
    }

    #[test]
    fn a_suggestion_is_put_into_the_text_when_it_is_taken() {
        let mut inline = inline_of("42;");
        let mut editor = editor_of("let value = 1;\n");
        editor.set_carets(&[TextOffset(12)]);
        assert!(inline.ask(0, &editor));
        assert!(wait_for_the_answer(&mut inline, &editor));
        assert!(inline.accept(&mut editor));
        assert_eq!(
            editor.buffer().slice(TextOffset(0)..TextOffset(15)),
            "let value = 42;"
        );
    }

    #[test]
    fn only_the_first_line_is_taken_when_the_first_line_is_asked_for() {
        let mut inline = inline_of("42;\n    let other = 2;");
        let mut editor = editor_of("let value = 1;\n");
        editor.set_carets(&[TextOffset(12)]);
        assert!(inline.ask(0, &editor));
        assert!(wait_for_the_answer(&mut inline, &editor));
        assert!(inline.accept_first_line(&mut editor));
        assert_eq!(
            editor.buffer().slice(TextOffset(0)..TextOffset(15)),
            "let value = 42;"
        );
    }

    #[test]
    fn only_the_next_word_is_taken_when_the_next_word_is_asked_for() {
        let mut inline = inline_of("value = 2;");
        let mut editor = editor_of("let ");
        editor.set_carets(&[TextOffset(4)]);
        assert!(inline.ask(0, &editor));
        assert!(wait_for_the_answer(&mut inline, &editor));
        assert!(inline.accept_next_word(&mut editor));
        assert_eq!(
            editor.buffer().slice(TextOffset(0)..TextOffset(9)),
            "let value"
        );
    }

    #[test]
    fn a_suggestion_that_is_thrown_away_is_not_put_into_the_text() {
        let mut inline = inline_of("42;");
        let mut editor = editor_of("let value = 1;\n");
        editor.set_carets(&[TextOffset(12)]);
        assert!(inline.ask(0, &editor));
        assert!(wait_for_the_answer(&mut inline, &editor));
        inline.dismiss();
        assert!(!inline.accept(&mut editor));
        assert_eq!(
            editor.buffer().slice(TextOffset(0)..TextOffset(14)),
            "let value = 1;"
        );
    }

    #[test]
    fn an_answer_about_a_text_that_has_moved_on_is_thrown_away() {
        let mut inline = inline_of("42;");
        let mut editor = editor_of("let value = 1;\n");
        editor.set_carets(&[TextOffset(12)]);
        assert!(inline.ask(0, &editor));
        // The text changes while the model is thinking.
        editor.insert("x").expect("the text is written");
        assert!(wait_for_the_answer(&mut inline, &editor));
        assert!(inline.suggestion().is_none(), "the answer is of no use");
    }

    #[test]
    fn an_answer_that_comes_too_late_is_thrown_away() {
        let mut inline = inline_of("42;");
        // The budget is a nanosecond: nothing can arrive in time.
        inline.budget = Duration::from_nanos(1);
        let mut editor = editor_of("let value = 1;\n");
        editor.set_carets(&[TextOffset(12)]);
        assert!(inline.ask(0, &editor));
        assert!(wait_for_the_answer(&mut inline, &editor));
        assert!(inline.suggestion().is_none(), "the answer is too late");
    }

    #[test]
    fn a_model_that_does_not_answer_leaves_no_suggestion() {
        let mut inline = Inline::with_backend(Some(Arc::new(SilentModel)));
        let mut editor = editor_of("let value = 1;\n");
        editor.set_carets(&[TextOffset(12)]);
        assert!(inline.ask(0, &editor));
        assert!(wait_for_the_answer(&mut inline, &editor));
        assert!(inline.suggestion().is_none());
    }

    #[test]
    fn the_same_text_is_not_asked_about_twice() {
        let mut inline = inline_of("42;");
        let mut editor = editor_of("let value = 1;\n");
        editor.set_carets(&[TextOffset(12)]);
        assert!(inline.ask(0, &editor));
        assert!(
            !inline.ask(0, &editor),
            "the same text is not asked about twice"
        );
    }

    #[test]
    fn the_ghost_text_grows_while_the_answer_comes() {
        let mut inline = Inline::with_backend(Some(Arc::new(TheStreamingModel {
            pieces: vec!["42".to_owned(), ";".to_owned()],
        })));
        let mut editor = editor_of("let value = 1;\n");
        editor.set_carets(&[TextOffset(12)]);
        assert!(inline.ask(0, &editor));
        let mut seen: Vec<String> = Vec::new();
        for _ in 0..400 {
            inline.poll(&editor);
            if let Some(suggestion) = inline.suggestion() {
                let text = suggestion.text.clone();
                if seen.last().map(|last| last != &text).unwrap_or(true) {
                    seen.push(text.clone());
                }
                if text == "42;" {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            seen.iter().any(|text| text == "42"),
            "the first piece is on offer before the whole answer is: {seen:?}"
        );
        assert_eq!(
            inline
                .suggestion()
                .map(|suggestion| suggestion.text.clone()),
            Some("42;".to_owned()),
            "the whole answer is on offer at the end"
        );
    }

    #[test]
    fn a_streamed_piece_wakes_the_owner_after_it_is_queued() {
        let mut inline = Inline::with_backend(Some(Arc::new(TheStreamingModel {
            pieces: vec!["42".to_owned()],
        })));
        let (sender, receiver) = std::sync::mpsc::channel();
        inline.set_wake(Arc::new(move || {
            let _ = sender.send(());
        }));
        let mut editor = editor_of("let value = 1;\n");
        editor.set_carets(&[TextOffset(12)]);

        assert!(inline.ask(0, &editor));

        receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("the completion wakes the owner");
        assert!(inline.poll(&editor), "the piece was queued before the wake");
    }

    #[test]
    fn a_piece_that_is_of_no_use_leaves_no_suggestion() {
        let mut inline = Inline::with_backend(Some(Arc::new(TheStreamingModel {
            pieces: vec!["42".to_owned()],
        })));
        // The budget is a nanosecond: nothing can arrive in time.
        inline.budget = Duration::from_nanos(1);
        let mut editor = editor_of("let value = 1;\n");
        editor.set_carets(&[TextOffset(12)]);
        assert!(inline.ask(0, &editor));
        assert!(wait_for_the_answer(&mut inline, &editor));
        assert!(inline.suggestion().is_none(), "the answer is too late");
    }

    #[test]
    fn the_question_goes_out_when_the_hands_are_still() {
        let mut inline = inline_of("42;");
        let mut editor = editor_of("let value = \n");
        editor.set_carets(&[TextOffset(12)]);
        inline.note_the_change(0);
        // The hands are still for a moment: the question goes out.
        std::thread::sleep(DEBOUNCE + Duration::from_millis(10));
        assert!(inline.poll(&editor));
        for _ in 0..400 {
            if inline.suggestion().is_some() {
                break;
            }
            inline.poll(&editor);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            inline
                .suggestion()
                .map(|suggestion| suggestion.text.clone()),
            Some("42;".to_owned())
        );
    }

    #[test]
    fn the_question_waits_for_the_hands_to_stop() {
        let mut inline = inline_of("42;");
        let editor = editor_of("let value = \n");
        inline.note_the_change(0);
        assert!(
            !inline.poll(&editor),
            "the question waits for the hands to stop"
        );
        assert!(inline.suggestion().is_none());
    }

    #[test]
    fn the_question_is_the_text_around_the_caret() {
        let buffer = Buffer::new("fn main() {\n    let value = 1;\n}\n");
        // The caret is after "va", in the middle of the word "value".
        let caret = 22;
        let question = question_of(&buffer, caret).expect("there is a question");
        assert_eq!(question.prefix, "fn main() {\n    let va");
        assert_eq!(question.suffix, "lue = 1;\n}");
        assert_eq!(question.indent, 4);
    }

    #[test]
    fn there_is_no_question_when_the_line_is_full_after_the_caret() {
        let buffer = Buffer::new("let value = something long;\n");
        // The caret is in front of "something long;": there is more of the
        // line after it than the rule allows.
        assert!(question_of(&buffer, 12).is_none());
    }

    #[test]
    fn the_question_holds_a_few_lines_only() {
        let mut text = String::new();
        for index in 0..100 {
            text.push_str(&format!("line {index}\n"));
        }
        let buffer = Buffer::new(&text);
        let caret = text.len() - 1;
        let question = question_of(&buffer, caret).expect("there is a question");
        let lines = question.prefix.lines().count();
        assert!(
            lines <= PREFIX_LINES + 1,
            "the prefix is not too long: {lines}"
        );
    }

    #[test]
    fn the_next_word_is_the_word_that_comes_first() {
        assert_eq!(next_word_of("value = 1;"), "value");
        assert_eq!(next_word_of("value"), "value");
    }

    #[test]
    fn a_text_that_begins_with_no_word_gives_its_first_character() {
        assert_eq!(next_word_of("= 1;"), "=");
    }

    #[test]
    fn the_next_word_skips_the_white_space_before_it() {
        assert_eq!(next_word_of("  value"), "value");
    }

    #[test]
    fn there_is_no_model_when_none_is_named() {
        // The machine of the test may have a model; the editor is only
        // checked when there is none.
        let mut inline = Inline::new();
        if !inline.is_ready() {
            let editor = editor_of("let value = 1;\n");
            assert!(!inline.ask(0, &editor));
            assert!(inline.suggestion().is_none());
        }
    }

    #[test]
    fn a_suggestion_that_is_thrown_away_is_not_on_offer() {
        let mut inline = Inline::new();
        inline.dismiss();
        assert!(inline.suggestion().is_none());
    }
}
