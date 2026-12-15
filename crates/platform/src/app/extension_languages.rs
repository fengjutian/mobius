// The languages the extensions bring, and the grammars of them.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

/// The grammars of the languages of the extensions, and how they are loaded.
///
/// The grammar of an extension is a **Wasm module**: reading the file of it
/// and letting wasmtime compile it takes a moment, and doing that on the
/// thread that draws the picture would make the window wait for it. So it
/// is loaded on a thread of its own, and the window only asks whether it is
/// ready.
///
/// A grammar that cannot be loaded is **not** a failure of the file: the
/// file opens, and its text is read as plain text. The reason is said, and
/// the grammar is not tried again — the file is open, and trying again and
/// again would be work for nothing.
pub struct GrammarLoader {
    /// The languages whose grammar is being loaded now.
    loading: Vec<LanguageId>,
    /// The languages whose grammar could not be loaded.
    failed: Vec<LanguageId>,
    /// The languages whose grammar is settled: it is there, or there was
    /// none to load.
    settled: Vec<LanguageId>,
    /// The channel the threads answer on.
    sender: Option<std::sync::mpsc::Sender<(LanguageId, Result<(), String>)>>,
    /// The answers of the threads.
    answers: Option<std::sync::mpsc::Receiver<(LanguageId, Result<(), String>)>>,
    /// Wakes the owner after a grammar answer has been queued.
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl GrammarLoader {
    /// A loader that has not started anything yet.
    pub fn new() -> Self {
        GrammarLoader {
            loading: Vec::new(),
            failed: Vec::new(),
            settled: Vec::new(),
            sender: None,
            answers: None,
            wake: None,
        }
    }

    /// Installs the callback that wakes the owner when a grammar is ready.
    pub fn set_wake(&mut self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.wake = Some(wake);
    }

    /// Makes sure the grammar of a language is on its way.
    ///
    /// Nothing happens for a language of the editor: its grammar is in the
    /// binary. Nothing happens either for a language whose grammar is
    /// already there, or whose grammar could not be loaded once.
    pub fn load_in_the_background(&mut self, language: &LanguageId) {
        if self.loading.contains(language)
            || self.failed.contains(language)
            || self.settled.contains(language)
        {
            return;
        }
        let Some(info) = registry::info_of(language) else {
            return;
        };
        // The grammar of a language of the editor is in the binary, and a
        // grammar that is there is not loaded again.
        if info.extension.is_none() || info.grammar.is_some() {
            self.settled.push(language.clone());
            return;
        }
        let sender = match self.sender.as_ref() {
            Some(sender) => sender.clone(),
            None => {
                let (sender, answers) = std::sync::mpsc::channel();
                self.sender = Some(sender.clone());
                self.answers = Some(answers);
                sender
            }
        };
        self.loading.push(language.clone());
        let language = language.clone();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let outcome = registry::load_the_grammar(&language);
            let _ = sender.send((language, outcome));
            if let Some(wake) = wake {
                wake();
            }
        });
    }

    /// Takes the answers of the threads that are done.
    pub fn take_the_answers(&mut self) -> Vec<(LanguageId, Result<(), String>)> {
        let Some(answers) = self.answers.as_ref() else {
            return Vec::new();
        };
        let mut taken = Vec::new();
        while let Ok(answer) = answers.try_recv() {
            self.loading.retain(|other| other != &answer.0);
            match &answer.1 {
                Ok(()) => self.settled.push(answer.0.clone()),
                Err(_) => self.failed.push(answer.0.clone()),
            }
            taken.push(answer);
        }
        taken
    }

    /// Forgets the languages with those names.
    ///
    /// The extension that brought them is gone, or is read again: the grammar
    /// of a language that comes back is loaded again, and the one that could
    /// not be loaded is tried again with it.
    pub fn forget(&mut self, names: &[String]) {
        let forgotten = |language: &LanguageId| names.iter().any(|name| name == language.name());
        self.loading.retain(|language| !forgotten(language));
        self.failed.retain(|language| !forgotten(language));
        self.settled.retain(|language| !forgotten(language));
    }
}

impl NativeApplication {
    /// The language of a file, by its handle.
    ///
    /// The languages of the editor come first: an extension adds files, it
    /// does not take the files of the editor away. A file of a language that
    /// an extension brought is recognized by its extension, because the
    /// registry is where the languages of the extensions are remembered.
    pub(crate) fn the_language_id_of(&self, path: &Path) -> Option<LanguageId> {
        if let Some(language) = self.the_language_of(path) {
            return Some(language.id());
        }
        let extension = path.extension()?.to_str()?;
        registry::language_of_the_extension(extension)
    }

    /// The name of a language, the way a person reads it.
    ///
    /// It is the name of a language of the editor, or the name an extension
    /// gave the language it brought.
    pub(crate) fn the_label_of_the_language(&self, language: &LanguageId) -> String {
        if let Some(language) = Language::of_name(language.name()) {
            return language_label(Some(language)).to_owned();
        }
        registry::info_of(language)
            .map(|info| info.label.to_string())
            .unwrap_or_else(|| language.name().to_owned())
    }

    /// Puts the languages of the extensions into the registry.
    ///
    /// The registry is the one place that remembers the languages: a file is
    /// recognized by its extension through it. The languages that were put in
    /// there are taken out first — an extension that is switched off takes
    /// its languages with it, and the same name cannot be in there twice.
    ///
    /// A language the editor was built with is **not** registered again: the
    /// editor's own one is the one that is used, and the reason is said out
    /// loud, because an extension that asks for it should know why it did
    /// not get it.
    pub(crate) fn register_the_languages_of_the_extensions(&mut self) {
        let registered = std::mem::take(&mut self.extensions_state.registered_languages);
        for extension in &registered {
            registry::forget_an_extension(extension);
        }
        // The loader forgets the languages too: the grammar of a language
        // that comes back is loaded again.
        let names: Vec<String> = self
            .extensions_state
            .extension_contrib
            .languages
            .iter()
            .map(|language| language.id.clone())
            .collect();
        self.extensions_state.grammar_loader.forget(&names);
        let mut kept: Vec<String> = Vec::new();
        let mut refusals: Vec<String> = Vec::new();
        for language in &self.extensions_state.extension_contrib.languages {
            if language.language.is_some() {
                refusals.push(format!(
                    "扩展 {} 要注册的语言 {} 编辑器已经有了：内置的语言优先",
                    language.extension, language.id
                ));
                continue;
            }
            match registry::add_a_language(
                &language.id,
                &language.label,
                language.extensions.clone(),
                language.line_comment.clone(),
                language.block_comment.clone(),
                language.queries.clone(),
                Vec::new(),
                language.grammar.clone(),
                &language.extension,
            ) {
                Ok(_) => kept.push(language.extension.clone()),
                Err(reason) => refusals.push(format!(
                    "扩展 {} 要注册的语言 {} 没有登记上：{reason}",
                    language.extension, language.id
                )),
            }
        }
        kept.sort();
        kept.dedup();
        self.extensions_state.registered_languages = kept;
        self.extensions_state
            .extension_contrib
            .refusals
            .extend(refusals);
    }

    /// Gives the highlighter of every pane the language of its file.
    ///
    /// The language is a **handle**: it may be a language an extension
    /// brought. The queries of the extensions are added to the ones of the
    /// language, and the grammar of the language is loaded in the background
    /// when it is not there yet.
    pub(crate) fn give_the_languages_to_the_panes(&mut self) {
        let wanted: Vec<(usize, Option<LanguageId>, Vec<String>)> = self
            .panes
            .iter()
            .enumerate()
            .filter_map(|(index, pane)| {
                let document = pane.document.as_ref()?;
                let path = document.path();
                let language = self.the_language_id_of(path);
                let queries = self.the_queries_of(language.as_ref());
                Some((index, language, queries))
            })
            .collect();
        for (index, language, queries) in wanted {
            self.make_sure_the_grammar_is_loading(&language);
            self.panes[index].set_the_language_with_queries(language, &queries);
        }
    }

    /// Makes sure the grammar of a language is on its way.
    ///
    /// The grammar of an extension is a Wasm module, and reading it is slow:
    /// it is loaded on a thread of its own. The file opens either way — a
    /// language whose grammar is not there yet is read as plain text.
    pub(crate) fn make_sure_the_grammar_is_loading(&mut self, language: &Option<LanguageId>) {
        let Some(language) = language.as_ref() else {
            return;
        };
        if let Some(wake) = self.background_wake() {
            self.extensions_state.grammar_loader.set_wake(wake);
        }
        self.extensions_state
            .grammar_loader
            .load_in_the_background(language);
    }

    /// Picks up the answers of the threads that load the grammars.
    ///
    /// When a grammar is there, the highlighter is given the language again:
    /// the query and the tree of the text are built again, and the file has
    /// its colours. A grammar that could not be loaded is said out loud, and
    /// the file stays plain text — a file that cannot be coloured is still a
    /// file that can be read and edited.
    ///
    /// Returns whether the window has to be drawn again.
    pub(crate) fn pump_the_grammars(&mut self) -> bool {
        let answers = self.extensions_state.grammar_loader.take_the_answers();
        if answers.is_empty() {
            return false;
        }
        let mut loaded = Vec::new();
        for (language, outcome) in answers {
            match outcome {
                Ok(()) => loaded.push(language),
                Err(reason) => {
                    let said = format!("扩展的语言 {} 没有语法：{reason}", language.name());
                    self.status = Some(said.clone());
                    self.note(&said);
                }
            }
        }
        if !loaded.is_empty() {
            // The highlighter is given the language again: the grammar is
            // there now, so the query and the tree are built again.
            self.give_the_languages_to_the_panes();
        }
        true
    }
}
