//! The highlighter on a thread of its own.
//!
//! Parsing a document is the one thing the editor does that grows with the
//! size of the file. Doing it on the thread that draws the picture means a
//! keystroke in a big file waits for a parse 鈥?the caret stops moving, the
//! window stops responding, and the person typing thinks the editor crashed.
//!
//! So the parse happens here, on a thread of its own. The window asks for the
//! highlights of the text that is on screen and keeps drawing while the answer
//! is being made.
//!
//! Two rules make this safe:
//!
//! - **The answer belongs to a version of the text.** A result that arrives
//!   after the text has changed again is dropped: drawing the highlights of an
//!   older text would put colours on the wrong words.
//! - **Only the newest request matters.** A person who types faster than the
//!   highlighter works must not leave a backlog of parses behind; the worker
//!   takes the newest request and forgets the ones in between.

use std::{
    ops::Range,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use mobius_text::{Buffer, BufferVersion};

use crate::{BracketMatch, Foldable, Highlight, HighlightPolicy, LanguageId, Syntax};

/// What the window asks the highlighter for.
enum Job {
    /// Changes the callback that wakes the UI after an answer is queued.
    SetWake(Wake),
    /// Changes the language that is highlighted, with the queries of the
    /// extensions that are added to the ones of the language.
    ///
    /// The language is a **handle**: it may name a language the editor was
    /// not built with, one an extension brought.
    SetLanguage(Option<LanguageId>, Vec<String>),
    /// Changes the sizes at which the highlighter gives up.
    SetPolicy(HighlightPolicy),
    /// Asks for the highlights of a range of the text.
    Highlight {
        version: BufferVersion,
        text: Box<dyn FnOnce() -> String + Send>,
        range: Range<usize>,
        lines: usize,
        /// Where the caret is, so that the bracket next to it can be found.
        caret: usize,
        generation: u64,
    },
}

type Wake = Arc<dyn Fn() + Send + Sync>;

/// The answer of the highlighter.
#[derive(Clone, Debug)]
pub struct Outcome {
    /// The version of the text the highlights belong to.
    pub version: BufferVersion,
    /// The range the highlights cover.
    pub range: Range<usize>,
    /// Which request this is the answer to.
    pub generation: u64,
    /// The highlights themselves.
    pub highlights: Vec<Highlight>,
    /// The document was too big to be highlighted.
    pub degraded: bool,
    /// The bracket next to the caret, and the one that goes with it.
    ///
    /// There is none when the caret is not next to a bracket, and none when
    /// the document has no grammar to be read with. The mate of the bracket
    /// may be missing: a bracket that is alone in the text is a mistake, and
    /// the editor says so.
    pub bracket: Option<BracketMatch>,
    /// The regions of the text that can be folded.
    ///
    /// They are the regions that start on a line that is on screen: a region
    /// that starts off the screen has no arrow next to it.
    pub foldables: Vec<Foldable>,
}

/// Runs the highlighter on a thread of its own.
pub struct SyntaxWorker {
    channels: Option<(Sender<Job>, Receiver<Outcome>)>,
    without_grammar: Option<Outcome>,
    policy: HighlightPolicy,
    /// The language that is highlighted.
    ///
    /// It is the handle of the language, and it may be one an extension
    /// brought: the editor was not built with it.
    the_language: Option<LanguageId>,
    /// Whether the language had a grammar the last time it was set.
    ///
    /// A language an extension brought has no grammar until it is loaded:
    /// the highlighter has to be told about it again when the grammar
    /// arrives, even though the language itself did not change.
    has_grammar: bool,
    /// The queries of the extensions that are added to the ones of the
    /// language.
    extra_queries: Vec<String>,
    /// The number of the request that was sent last.
    generation: u64,
    /// The number of the request that was answered last.
    finished: u64,
    /// Wakes the owner after the worker puts an answer in its channel.
    wake: Option<Wake>,
}

impl SyntaxWorker {
    /// Creates a highlighter. Its thread starts with the first request.
    pub fn new(language: Option<LanguageId>) -> Self {
        SyntaxWorker {
            channels: None,
            without_grammar: None,
            policy: HighlightPolicy::default(),
            the_language: language.clone(),
            has_grammar: language
                .as_ref()
                .and_then(crate::registry::grammar_of)
                .is_some(),
            extra_queries: Vec::new(),
            generation: 0,
            finished: 0,
            wake: None,
        }
    }

    /// Sets the callback used to wake the owner when an answer is ready.
    ///
    /// Results still travel through `poll`; the callback carries no data and
    /// may be coalesced by the owner's event loop.
    pub fn set_wake(&mut self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.wake = Some(wake.clone());
        if let Some((requests, _)) = &self.channels {
            let _ = requests.send(Job::SetWake(wake));
        }
    }

    /// The language that is highlighted, if any.
    ///
    /// It is the handle of the language, and it may name a language the
    /// editor was not built with.
    pub fn the_language(&self) -> Option<&LanguageId> {
        self.the_language.as_ref()
    }

    /// The language that is highlighted, if any.
    ///
    /// It is the handle of the language, and it may name a language the
    /// editor was not built with: one an extension brought.
    pub fn language(&self) -> Option<&LanguageId> {
        self.the_language.as_ref()
    }

    /// Changes the language that is highlighted.
    ///
    /// The new language is used from the next request on; the tree of the old
    /// language is dropped with it.
    pub fn set_language(&mut self, language: Option<LanguageId>) {
        self.set_the_language(language);
    }

    /// Changes the language that is highlighted, with the queries of the
    /// extensions that are added to the ones of the language.
    ///
    /// The captures of an extension are **added** to the ones of the
    /// language: an extension colours more of the language, and does not take
    /// the colour of what is already there away.
    pub fn set_language_with_queries(
        &mut self,
        language: Option<LanguageId>,
        extra_queries: &[String],
    ) {
        self.set_the_language_with_queries(language, extra_queries);
    }

    /// Changes the language that is highlighted, by its handle.
    ///
    /// This is the way a language an extension brought is set: the handle
    /// may name a language the editor was **not** built with.
    pub fn set_the_language(&mut self, language: Option<LanguageId>) {
        self.set_the_language_with_queries(language, &[]);
    }

    /// Changes the language that is highlighted, by its handle, with the
    /// queries of the extensions that are added to the ones of the language.
    pub fn set_the_language_with_queries(
        &mut self,
        language: Option<LanguageId>,
        extra_queries: &[String],
    ) {
        // The grammar of the language is asked for here too: a language an
        // extension brought has none until it is loaded, and the highlighter
        // has to be told about it again when the grammar arrives.
        let has_grammar = language
            .as_ref()
            .and_then(crate::registry::grammar_of)
            .is_some();
        if self.the_language == language
            && self.extra_queries == extra_queries
            && self.has_grammar == has_grammar
        {
            return;
        }
        self.the_language = language.clone();
        self.has_grammar = has_grammar;
        self.extra_queries = extra_queries.to_vec();
        // A failed send means the thread is gone; there is nothing to tell.
        if let Some((requests, _)) = &self.channels {
            let _ = requests.send(Job::SetLanguage(language, self.extra_queries.clone()));
        }
    }

    /// Changes the sizes at which the highlighter gives up.
    ///
    /// The new limits are used from the next request on.
    pub fn set_policy(&mut self, policy: HighlightPolicy) {
        self.policy = policy;
        if let Some((requests, _)) = &self.channels {
            let _ = requests.send(Job::SetPolicy(policy));
        }
    }

    /// Asks for the highlights of a range of the text.
    ///
    /// The text is a copy of the document: the buffer stays on the thread that
    /// draws the picture, and the highlighter gets what it needs to parse.
    ///
    /// The caret is where the person is typing. The highlighter uses it to
    /// find the bracket that goes with the one next to it.
    pub fn request(
        &mut self,
        version: BufferVersion,
        text: String,
        range: Range<usize>,
        lines: usize,
        caret: usize,
    ) {
        let bytes = text.len();
        self.queue_highlight(version, Box::new(move || text), range, bytes, lines, caret);
    }

    /// Shares the rope until the worker needs contiguous text.
    pub fn request_buffer(&mut self, buffer: &Buffer, range: Range<usize>, caret: usize) {
        let reader = buffer.text_reader();
        self.queue_highlight(
            buffer.version(),
            Box::new(move || reader.text()),
            range,
            buffer.len().0,
            buffer.line_count(),
            caret,
        );
    }

    fn queue_highlight(
        &mut self,
        version: BufferVersion,
        text: Box<dyn FnOnce() -> String + Send>,
        range: Range<usize>,
        bytes: usize,
        lines: usize,
        caret: usize,
    ) {
        self.generation += 1;
        self.without_grammar = None;
        if !self.has_grammar {
            self.channels = None;
            self.without_grammar = Some(Outcome {
                version,
                range,
                generation: self.generation,
                highlights: Vec::new(),
                degraded: !self.policy.allows(bytes, lines),
                bracket: None,
                foldables: Vec::new(),
            });
            return;
        }
        if self.channels.is_none() {
            let (requests, queue) = channel::<Job>();
            let (sink, results) = channel::<Outcome>();
            let language = self.the_language.clone();
            let queries = self.extra_queries.clone();
            let policy = self.policy;
            let wake = self.wake.clone();
            thread::Builder::new()
                .name("mobius-syntax".to_owned())
                .spawn(move || run(queue, sink, language, &queries, policy, wake))
                .expect("the highlighter thread can be started");
            self.channels = Some((requests, results));
        }
        let (requests, _) = self.channels.as_ref().expect("highlighter channels");
        let _ = requests.send(Job::Highlight {
            version,
            text,
            range,
            lines,
            caret,
            generation: self.generation,
        });
    }

    /// The answer of the highlighter, if there is one.
    ///
    /// Only the newest answer is returned: an answer for an older request is
    /// worth nothing, because the text it belongs to is gone.
    pub fn poll(&mut self) -> Option<Outcome> {
        if let Some(outcome) = self.without_grammar.take() {
            self.finished = outcome.generation;
            return Some(outcome);
        }
        let (_, results) = self.channels.as_ref()?;
        let mut newest: Option<Outcome> = None;
        while let Ok(outcome) = results.try_recv() {
            if newest
                .as_ref()
                .map(|current| outcome.generation > current.generation)
                .unwrap_or(true)
            {
                newest = Some(outcome);
            }
        }
        let outcome = newest?;
        self.finished = self.finished.max(outcome.generation);
        Some(outcome)
    }

    /// Whether a request is still waiting for its answer.
    pub fn is_busy(&self) -> bool {
        self.generation > self.finished
    }
}

/// The loop of the highlighter thread.
fn run(
    requests: Receiver<Job>,
    results: std::sync::mpsc::Sender<Outcome>,
    language: Option<LanguageId>,
    queries: &[String],
    policy: HighlightPolicy,
    mut wake: Option<Wake>,
) {
    let mut syntax = Syntax::new();
    syntax.set_the_language(language, queries);
    syntax.set_policy(policy);
    while let Ok(first) = requests.recv() {
        // Only the newest *highlight* matters. A backlog of parses would make
        // the highlighter answer questions nobody is waiting for any more.
        //
        // The other jobs are not merged away: a job that changes the language
        // or the limits has to happen, and it has to happen in the order it
        // was asked for — a highlight that was asked for before the language
        // changed is parsed with the language that was in force then.
        let mut pending = vec![first];
        while let Ok(newer) = requests.try_recv() {
            pending.push(newer);
        }
        let newest = pending
            .iter()
            .rposition(|job| matches!(job, Job::Highlight { .. }));
        let mut outcome: Option<Outcome> = None;
        for (index, job) in pending.into_iter().enumerate() {
            match job {
                Job::SetWake(new_wake) => wake = Some(new_wake),
                Job::SetLanguage(language, queries) => {
                    syntax.set_the_language(language, &queries);
                }
                Job::SetPolicy(policy) => syntax.set_policy(policy),
                Job::Highlight {
                    version,
                    text,
                    range,
                    lines,
                    caret,
                    generation,
                } => {
                    if Some(index) != newest {
                        // An older request: the answer would be about a text
                        // that is gone.
                        continue;
                    }
                    let text = text();
                    syntax.parse_text(&text, version, lines);
                    let degraded = syntax.is_degraded();
                    let highlights = if degraded {
                        Vec::new()
                    } else {
                        syntax.highlights_of_text(&text, range.clone()).to_vec()
                    };
                    // The bracket next to the caret is found in the tree that
                    // was just parsed. The tree is kept when the text did not
                    // change, so a caret that moved is answered without
                    // parsing again.
                    let bracket = if degraded {
                        None
                    } else {
                        syntax.bracket_at_the_caret(&text, caret)
                    };
                    // The regions that can be folded come from the same tree:
                    // a region is a node that spans more than one line.
                    let foldables = if degraded {
                        Vec::new()
                    } else {
                        syntax.foldables_of_text(&text, range.clone())
                    };
                    outcome = Some(Outcome {
                        version,
                        range,
                        generation,
                        highlights,
                        degraded,
                        bracket,
                        foldables,
                    });
                }
            }
        }
        if let Some(outcome) = outcome {
            if results.send(outcome).is_err() {
                // Nobody is listening any more.
                break;
            }
            if let Some(wake) = wake.as_ref() {
                wake();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HighlightKind;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    /// The handle of the language of that name.
    fn lang(name: &str) -> LanguageId {
        crate::registry::language_of(name).unwrap_or_else(|| panic!("{name} is a language"))
    }

    /// Waits for the answer of the highlighter.
    fn wait_for(worker: &mut SyntaxWorker) -> Outcome {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(outcome) = worker.poll() {
                return outcome;
            }
            assert!(
                Instant::now() < deadline,
                "the highlighter did not answer in time"
            );
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn an_unused_worker_and_plain_text_need_no_thread() {
        let mut worker = SyntaxWorker::new(Some(lang("rust")));
        assert!(worker.channels.is_none());
        worker.set_language(None);
        worker.request(1, "plain text".to_owned(), 0..10, 1, 0);
        assert!(worker.channels.is_none());
        let outcome = worker.poll().expect("plain text has an immediate answer");
        assert!(outcome.highlights.is_empty());
        assert!(!worker.is_busy());
    }

    #[test]
    fn the_worker_answers_with_the_highlights_of_the_text() {
        let mut worker = SyntaxWorker::new(Some(lang("rust")));
        let text = "fn main() {}\n".to_owned();
        worker.request(1, text.clone(), 0..text.len(), 1, 0);

        let outcome = wait_for(&mut worker);
        assert_eq!(outcome.version, 1);
        assert!(!outcome.degraded);
        assert!(
            outcome
                .highlights
                .iter()
                .any(|highlight| highlight.kind == HighlightKind::Keyword),
            "the keyword of the text is missing: {:?}",
            outcome.highlights
        );
    }

    #[test]
    fn an_answer_wakes_the_owner() {
        let woke = Arc::new(AtomicBool::new(false));
        let worker_woke = Arc::clone(&woke);
        let mut worker = SyntaxWorker::new(Some(lang("rust")));
        worker.set_wake(Arc::new(move || {
            worker_woke.store(true, Ordering::Release);
        }));
        worker.request(1, "fn main() {}".to_owned(), 0..12, 1, 0);

        let _ = wait_for(&mut worker);
        assert!(woke.load(Ordering::Acquire));
    }

    #[test]
    fn a_document_that_is_too_big_is_reported_as_degraded() {
        let mut worker = SyntaxWorker::new(Some(lang("rust")));
        worker.set_policy(HighlightPolicy {
            max_bytes: 10,
            max_lines: 10,
        });
        let text = "fn main() {}\n".to_owned();
        worker.request(1, text.clone(), 0..text.len(), 1, 0);

        let outcome = wait_for(&mut worker);
        assert!(
            outcome.degraded,
            "a big document has to be reported as degraded"
        );
        assert!(outcome.highlights.is_empty());
    }

    #[test]
    fn the_newest_request_is_the_one_that_is_answered() {
        let mut worker = SyntaxWorker::new(Some(lang("rust")));
        for version in 1..=4u64 {
            let text = format!("fn main() {{}}\n// {version}\n");
            worker.request(version, text.clone(), 0..text.len(), 2, 0);
        }

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut last = None;
        while Instant::now() < deadline && last != Some(4) {
            if let Some(outcome) = worker.poll() {
                last = Some(outcome.version);
            }
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(last, Some(4), "the newest request must be answered");
        assert!(!worker.is_busy());
    }

    #[test]
    fn a_worker_that_is_dropped_does_not_keep_the_thread_alive() {
        let mut worker = SyntaxWorker::new(Some(lang("rust")));
        let text = "fn main() {}\n".to_owned();
        worker.request(1, text.clone(), 0..text.len(), 1, 0);
        drop(worker);
        // Nothing is listening any more; the thread ends on its own.
    }

    #[test]
    fn the_worker_finds_the_bracket_next_to_the_caret() {
        let mut worker = SyntaxWorker::new(Some(lang("rust")));
        let text = "fn main() {\n    foo(1);\n}\n".to_owned();
        let caret = text.find("foo(").unwrap() + 4;
        worker.request(1, text.clone(), 0..text.len(), 4, caret);

        let outcome = wait_for(&mut worker);
        let bracket = outcome.bracket.expect("a bracket is found");
        let mate = bracket.mate.expect("the bracket has a mate");
        assert_eq!(&text[mate], ")");
    }

    #[test]
    fn the_worker_says_when_a_bracket_is_alone() {
        let mut worker = SyntaxWorker::new(Some(lang("rust")));
        let text = "fn main() {\n".to_owned();
        let caret = text.find('{').unwrap() + 1;
        worker.request(1, text.clone(), 0..text.len(), 1, caret);

        let outcome = wait_for(&mut worker);
        let bracket = outcome.bracket.expect("a bracket is found");
        assert_eq!(bracket.mate, None, "the bracket has no mate");
    }

    #[test]
    fn the_worker_finds_no_bracket_when_the_caret_is_elsewhere() {
        let mut worker = SyntaxWorker::new(Some(lang("rust")));
        let text = "fn main() {\n    foo(1);\n}\n".to_owned();
        worker.request(1, text.clone(), 0..text.len(), 4, 3);

        let outcome = wait_for(&mut worker);
        assert!(
            outcome.bracket.is_none(),
            "a caret that is not next to a bracket has no bracket"
        );
    }
}
