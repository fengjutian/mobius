pub(crate) mod lsp {
    //! The language server of the open document.
    //!
    //! Which server runs for a file is a matter of the language, and the server
    //! is told about the document in the protocol's own terms: the places in a
    //! document are lines and columns counted in UTF-16 code units, not bytes.

    use std::ops::Range as TextRange;
    use std::path::{Path, PathBuf};

    use mobius_lsp::{
        ServerConfig, positions,
        protocol::{
            Diagnostic, DiagnosticSeverity, DocumentHighlight, Position, Range, TextChange,
            TextEdit,
        },
    };
    use mobius_syntax::{LanguageId, SymbolKind, registry};
    use mobius_text::{Buffer, BufferChange, TextOffset};

    use crate::editor_view::{DiagnosticAnnotation, Mark, MarkSeverity};
    use crate::extension_contrib;

    /// The reason the server is asked for completions.
    ///
    /// The editor says it so that the server knows why it is asked: a person who
    /// asked for the list is not the same as a person who typed a character the
    /// server named.
    pub use mobius_lsp::protocol::CompletionTrigger;

    #[derive(Clone, PartialEq, Eq)]
    struct HintRequest {
        uri: String,
        version: u64,
        first_line: usize,
    }

    type HintAnswer = std::sync::mpsc::Receiver<Result<serde_json::Value, mobius_lsp::LspError>>;

    #[derive(Default)]
    pub(crate) struct InlayHints {
        last_request: Option<HintRequest>,
        pending: Option<HintAnswer>,
    }

    impl InlayHints {
        pub(crate) fn poll(
            &mut self,
            server: Option<&mobius_lsp::Client>,
            uri: Option<&str>,
            buffer: &Buffer,
            view: &mut crate::editor_view::EditorView,
        ) -> bool {
            let supported = server.filter(|server| {
                server.is_running() && server.is_ready() && server.supports_inlay_hints()
            });
            let (Some(server), Some(uri)) = (supported, uri) else {
                self.last_request = None;
                self.pending = None;
                return view.set_inline_hints(buffer.version(), Vec::new());
            };
            let current = HintRequest {
                uri: uri.to_owned(),
                version: buffer.version(),
                first_line: view.view.first_line / 64 * 64,
            };
            let mut changed = false;
            if let Some(pending) = &self.pending {
                match pending.try_recv() {
                    Ok(Ok(value)) if self.last_request.as_ref() == Some(&current) => {
                        changed = view
                            .set_inline_hints(current.version, parse_inlay_hints(buffer, &value));
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => return false,
                    _ => {}
                }
                self.pending = None;
            }
            if self.last_request.as_ref() != Some(&current) {
                let start = buffer.line_range(current.first_line).start.0;
                let last_line = (current.first_line + 256).min(buffer.line_count() - 1);
                let end = buffer.line_range(last_line).end.0;
                let range = Range {
                    start: positions::position_at(buffer, start),
                    end: positions::position_at(buffer, end),
                };
                self.pending = server.request_inlay_hints(uri, range).ok();
                self.last_request = Some(current);
            }
            changed
        }
    }

    fn parse_inlay_hints(
        buffer: &Buffer,
        answer: &serde_json::Value,
    ) -> Vec<mobius_ui::InlineHint> {
        let Some(items) = answer.as_array() else {
            return Vec::new();
        };
        let mut hints = Vec::new();
        for item in items.iter().take(4096) {
            let Some(position) = item
                .get("position")
                .and_then(|value| serde_json::from_value::<Position>(value.clone()).ok())
            else {
                continue;
            };
            if position.line as usize >= buffer.line_count() {
                continue;
            }
            let Some(offset) = positions::offset_at(buffer, position) else {
                continue;
            };
            let Some(label) = item.get("label") else {
                continue;
            };
            let mut text: String = if let Some(label) = label.as_str() {
                label.chars().take(160).collect()
            } else if let Some(parts) = label.as_array() {
                parts
                    .iter()
                    .filter_map(|part| part.get("value").and_then(|value| value.as_str()))
                    .flat_map(str::chars)
                    .take(160)
                    .collect()
            } else {
                continue;
            };
            if text.trim().is_empty() || text.contains(['\n', '\r']) {
                continue;
            }
            if item["paddingLeft"].as_bool() == Some(true) {
                text.insert(0, ' ');
            }
            if item["paddingRight"].as_bool() == Some(true) {
                text.push(' ');
            }
            hints.push(mobius_ui::InlineHint { offset, text });
        }
        hints.sort_by_key(|hint| hint.offset);
        hints
    }

    #[cfg(test)]
    #[test]
    fn parses_inlay_labels_and_utf16_offsets() {
        let buffer = Buffer::new("🚀value\n");
        let answer = serde_json::json!([
            { "position": { "line": 0, "character": 2 }, "label": [{ "value": "value" }, { "value": ":" }], "paddingRight": true },
            { "position": { "line": 0, "character": 7 }, "label": ": String" },
            { "position": { "line": 9, "character": 0 }, "label": "outside" }
        ]);
        let hints = parse_inlay_hints(&buffer, &answer);
        assert_eq!(hints.len(), 2);
        assert_eq!((hints[0].offset, hints[0].text.as_str()), (4, "value: "));
        assert_eq!((hints[1].offset, hints[1].text.as_str()), (9, ": String"));
    }

    /// The language server of a language, if there is one.
    ///
    /// An extension can bring a server of its own: that one is asked first,
    /// because the extension knows its language better than the editor does.
    /// The servers the editor knows about are the fallback.
    ///
    /// The server of an extension is given **only** the variables it declared:
    /// the environment of the editor is not handed over as a whole, because the
    /// keys of the person are in there.
    pub fn server_for(
        contributions: &extension_contrib::Contributions,
        language: &LanguageId,
    ) -> Option<ServerConfig> {
        if let Some(server) = contributions.server_for(language.name()) {
            return Some(ServerConfig::with_env(
                server.program.display().to_string(),
                server.args.clone(),
                server.env.clone(),
            ));
        }
        built_in_server_for(language)
    }

    /// The language server the editor knows about.
    ///
    /// It is the fallback: a server an extension brings is asked first.
    pub fn built_in_server_for(language: &LanguageId) -> Option<ServerConfig> {
        match language.name() {
            "rust" => Some(ServerConfig::new("rust-analyzer", Vec::new())),
            "go" => Some(ServerConfig::new("gopls", Vec::new())),
            _ => None,
        }
    }

    /// The name the protocol uses for a language.
    ///
    /// It is the name the language is known by: the name of the languages of
    /// the editor, and the name an extension gives the language it brings.
    pub fn language_id(language: &LanguageId) -> &str {
        registry::protocol_name_of(language)
    }

    /// The directory the server should treat as the root of the workspace.
    ///
    /// It is the directory of the project the file belongs to: the folder that
    /// holds the manifest. A file that belongs to no project gets the folder it
    /// is in.
    pub fn workspace_root(path: &Path) -> PathBuf {
        let mut directory = path.parent().map(Path::to_path_buf).unwrap_or_default();
        loop {
            if directory.join("Cargo.toml").is_file()
                || directory.join("go.mod").is_file()
                || directory.join("package.json").is_file()
                || directory.join("pyproject.toml").is_file()
            {
                return directory;
            }
            if !directory.pop() {
                break;
            }
        }
        path.parent().map(Path::to_path_buf).unwrap_or_default()
    }

    /// The range of the line the given offset is on.
    ///
    /// The code operations of a server are asked about a place in the document,
    /// and the line of the caret is the place the user is working on.
    pub fn line_range(buffer: &Buffer, offset: usize) -> Range {
        let line = buffer.line_of_offset(offset);
        let text = buffer.line_text(line);
        let start = buffer.line_range(line).start.0;
        let end = start + text.len();
        Range {
            start: positions::position_at(buffer, start),
            end: positions::position_at(buffer, end),
        }
    }

    /// The changes the server is told about.
    ///
    /// One edit is told as a range and the text that goes there: the range is
    /// the one of the text *before* the edit, and the text that was there is
    /// known, so the place of the end of the range can be worked out.
    ///
    /// More than one edit moves the text in more than one place, and the places
    /// of the old text cannot be worked out after the fact, so the whole
    /// document goes.
    pub fn changes_for(buffer: &Buffer, change: &BufferChange) -> Vec<TextChange> {
        if change.edits.len() == 1 {
            let edit = &change.edits[0];
            let replaced = &change.replaced[0];
            let start = positions::position_at(buffer, edit.range.start.0);
            let end = positions::advance(start, replaced);
            return vec![TextChange::in_range(
                Range { start, end },
                edit.replacement.clone(),
            )];
        }
        vec![TextChange::whole(buffer.text())]
    }

    /// The things the server found wrong, in the editor's own words.
    ///
    /// The places the server gives are in its own units, so they are worked out
    /// against the text that is there now.
    pub fn marks_for(buffer: &Buffer, diagnostics: &[Diagnostic]) -> Vec<Mark> {
        diagnostics
            .iter()
            .filter_map(|diagnostic| {
                let start = positions::offset_at(buffer, diagnostic.range.start)?;
                let end = positions::offset_at(buffer, diagnostic.range.end)?;
                Some(Mark {
                    range: start..end,
                    severity: severity_of(diagnostic.severity),
                })
            })
            .collect()
    }

    pub fn annotations_for(
        buffer: &Buffer,
        diagnostics: &[Diagnostic],
    ) -> Vec<DiagnosticAnnotation> {
        diagnostics
            .iter()
            .filter_map(|diagnostic| {
                let start = positions::offset_at(buffer, diagnostic.range.start)?;
                let end = positions::offset_at(buffer, diagnostic.range.end)?;
                Some(DiagnosticAnnotation {
                    range: start..end,
                    severity: severity_of(diagnostic.severity),
                    message: diagnostic.message.clone(),
                })
            })
            .collect()
    }

    /// The places the server lit up, as ranges of the buffer.
    ///
    /// The places the server gives are in its own units, so they are worked out
    /// against the text that is there now. A place that is not in the document
    /// is left out: the answer is about another text.
    pub fn highlights_for(
        buffer: &Buffer,
        highlights: &[DocumentHighlight],
    ) -> Vec<TextRange<usize>> {
        highlights
            .iter()
            .filter_map(|highlight| {
                let start = positions::offset_at(buffer, highlight.range.start)?;
                let end = positions::offset_at(buffer, highlight.range.end)?;
                Some(start..end)
            })
            .collect()
    }

    /// The word the caret is in, as a range of the buffer.
    ///
    /// The word is the run of letters, digits and underscores around the caret.
    /// A caret that is not in a word has no word: there is nothing to ask about.
    pub fn the_word_at(buffer: &Buffer, caret: usize) -> Option<TextRange<usize>> {
        let line = buffer.line_of_offset(caret);
        let text = buffer.line_text(line);
        let start = buffer.line_range(line).start.0;
        let column = caret.saturating_sub(start).min(text.len());
        let bytes = text.as_bytes();
        let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
        let mut from = column;
        while from > 0 && is_word(bytes[from - 1]) {
            from -= 1;
        }
        let mut to = column;
        while to < bytes.len() && is_word(bytes[to]) {
            to += 1;
        }
        if from == to {
            return None;
        }
        Some(start + from..start + to)
    }

    /// What a symbol of the protocol is, in the editor's own words.
    ///
    /// The protocol knows more kinds than the editor does: a kind that is not
    /// here is a variable, which is the least that can be said about a name that
    /// is written somewhere.
    pub fn symbol_kind_of(kind: mobius_lsp::protocol::SymbolKind) -> SymbolKind {
        use mobius_lsp::protocol::SymbolKind as Kind;
        match kind {
            Kind::File | Kind::Module | Kind::Namespace | Kind::Package => SymbolKind::Module,
            Kind::Class => SymbolKind::Class,
            Kind::Method | Kind::Constructor | Kind::Event => SymbolKind::Method,
            Kind::Enum => SymbolKind::Enum,
            Kind::EnumMember => SymbolKind::Variant,
            Kind::Interface => SymbolKind::Interface,
            Kind::Struct => SymbolKind::Struct,
            Kind::Function => SymbolKind::Function,
            Kind::Constant => SymbolKind::Constant,
            Kind::TypeParameter => SymbolKind::Type,
            _ => SymbolKind::Variable,
        }
    }

    /// The edits of a formatting answer, as ranges of the buffer.
    ///
    /// The places the server gives are in its own units, so they are worked out
    /// against the text that is there now. A place that is not in the document
    /// means the answer is about a different text, and it is not applied at all:
    /// a formatting that lands in the wrong place is worse than no formatting.
    pub fn formatting_changes(
        buffer: &Buffer,
        edits: &[TextEdit],
    ) -> Option<Vec<(TextRange<TextOffset>, String)>> {
        changes_of(buffer, edits)
    }

    /// The edits of a rename answer, as ranges of the buffer.
    ///
    /// The places the server gives are in its own units, so they are worked out
    /// against the text that is there now. A place that is not in the document
    /// means the answer is about a different text, and it is not applied at all:
    /// a renaming that lands in the wrong place is worse than no renaming.
    pub fn rename_changes(
        buffer: &Buffer,
        edits: &[TextEdit],
    ) -> Option<Vec<(TextRange<TextOffset>, String)>> {
        changes_of(buffer, edits)
    }

    /// Whether two paths point at the same file.
    ///
    /// A language server says a file in its own spelling: the drive letter may
    /// be small and its colon may be written as `%3A`. The file is the same file
    /// all the same, and a file that is open has to be recognized as open: a
    /// file that is not recognized is written to the disk behind the back of the
    /// person who is editing it.
    ///
    /// Windows file names are not case sensitive, so a path that arrives with a
    /// different case still names the same file.
    pub fn same_file(left: &Path, right: &Path) -> bool {
        #[cfg(windows)]
        {
            left.to_string_lossy().replace('/', "\\").to_lowercase()
                == right.to_string_lossy().replace('/', "\\").to_lowercase()
        }
        #[cfg(not(windows))]
        {
            left == right
        }
    }

    /// The edits of an answer, as ranges of the buffer.
    fn changes_of(
        buffer: &Buffer,
        edits: &[TextEdit],
    ) -> Option<Vec<(TextRange<TextOffset>, String)>> {
        let lines = buffer.line_count();
        let mut changes = Vec::with_capacity(edits.len());
        for edit in edits {
            // A place that is in a line the file does not have is not a place in
            // the file: the answer is about another text.
            if edit.range.start.line as usize >= lines || edit.range.end.line as usize >= lines {
                return None;
            }
            let start = positions::offset_at(buffer, edit.range.start)?;
            let end = positions::offset_at(buffer, edit.range.end)?;
            changes.push((TextOffset(start)..TextOffset(end), edit.new_text.clone()));
        }
        Some(changes)
    }

    /// How bad a thing is, in the editor's own words.
    fn severity_of(severity: Option<DiagnosticSeverity>) -> MarkSeverity {
        match severity {
            Some(DiagnosticSeverity::Error) => MarkSeverity::Error,
            Some(DiagnosticSeverity::Warning) => MarkSeverity::Warning,
            Some(DiagnosticSeverity::Information) => MarkSeverity::Information,
            _ => MarkSeverity::Hint,
        }
    }

    /// The place of the caret, in the protocol's own words.
    pub fn position_of(buffer: &Buffer, offset: usize) -> Position {
        positions::position_at(buffer, offset)
    }

    /// The byte offset of a place the server named.
    ///
    /// The server counts in UTF-16 code units and the editor counts in bytes:
    /// this is where the two are put together again.
    pub fn offset_of(buffer: &Buffer, position: Position) -> Option<usize> {
        positions::offset_at(buffer, position)
    }

    /// Whether the server wants to hear about the character that was typed.
    ///
    /// The server says which characters it wants to hear about, and the editor
    /// asks about those and about nothing else: asking about a character the
    /// server does not care about would change the text of the document for
    /// nothing.
    ///
    /// The last character of the text is the one that counts: a text that came
    /// in at once (from an input method) ends with the character that was typed
    /// last.
    pub fn wants_on_type(triggers: &[String], typed: &str) -> bool {
        let Some(character) = typed.chars().last() else {
            return false;
        };
        triggers
            .iter()
            .any(|trigger| trigger.chars().eq(std::iter::once(character)))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use mobius_text::{TextEdit, TextOffset, Transaction};

        #[test]
        fn the_root_of_a_workspace_is_the_folder_with_the_manifest() {
            // The manifest has to be there for the walk to find it.
            let mut fixture = std::env::current_exe().expect("the test binary has a path");
            fixture.pop();
            if fixture.ends_with("deps") {
                fixture.pop();
            }
            let project = fixture.join("workspace-fixture").join("project");
            std::fs::create_dir_all(project.join("src")).expect("the fixture is made");
            std::fs::write(
                project.join("Cargo.toml"),
                "[package]\nname = \"fixture\"\n",
            )
            .expect("the manifest is written");

            let root = workspace_root(&project.join("src").join("main.rs"));
            assert_eq!(root, project);

            let _ = std::fs::remove_dir_all(fixture.join("workspace-fixture"));
        }

        #[test]
        fn one_edit_is_told_as_a_range() {
            let mut buffer = Buffer::new("fn main() {\n    let x = 1;\n}\n");
            let applied = buffer
                .apply(Transaction::new(
                    buffer.version(),
                    vec![TextEdit::new(TextOffset(12)..TextOffset(15), "let")],
                ))
                .unwrap();
            let changes = changes_for(&buffer, &applied.change);
            assert_eq!(changes.len(), 1);
            let range = changes[0].range.expect("the change has a range");
            assert_eq!(range.start, Position::new(1, 0));
            // The old text was "let", three characters on the second line.
            assert_eq!(range.end, Position::new(1, 3));
            assert_eq!(changes[0].text, "let");
        }

        #[test]
        fn more_than_one_edit_sends_the_whole_document() {
            let mut buffer = Buffer::new("fn main() {}\n");
            let applied = buffer
                .apply(Transaction::new(
                    buffer.version(),
                    vec![
                        TextEdit::new(TextOffset(0)..TextOffset(2), "let"),
                        TextEdit::new(TextOffset(3)..TextOffset(7), "let"),
                    ],
                ))
                .unwrap();
            let changes = changes_for(&buffer, &applied.change);
            assert_eq!(changes.len(), 1);
            assert_eq!(changes[0].text, buffer.text());
            // Without a range, the whole document is replaced.
            assert_eq!(changes[0].range, None);
        }

        #[test]
        fn a_diagnostic_becomes_a_mark_on_the_text() {
            let buffer = Buffer::new("fn main() {\n    let x = 1;\n}\n");
            let diagnostic = Diagnostic {
                range: Range {
                    start: Position::new(1, 4),
                    end: Position::new(1, 5),
                },
                severity: Some(DiagnosticSeverity::Error),
                message: "cannot find value `x`".to_owned(),
                source: Some("rustc".to_owned()),
                code: None,
                tags: None,
                related_information: None,
            };
            let marks = marks_for(&buffer, &[diagnostic]);
            assert_eq!(marks.len(), 1);
            assert_eq!(marks[0].range, 16..17);
            assert_eq!(marks[0].severity, MarkSeverity::Error);
        }

        #[test]
        fn a_diagnostic_becomes_an_inline_annotation() {
            let buffer = Buffer::new("let value = missing;\n");
            let diagnostic = Diagnostic {
                range: Range {
                    start: Position::new(0, 12),
                    end: Position::new(0, 19),
                },
                severity: Some(DiagnosticSeverity::Error),
                message: "cannot find value".to_owned(),
                source: Some("test".to_owned()),
                code: None,
                tags: None,
                related_information: None,
            };
            let annotations = annotations_for(&buffer, &[diagnostic]);
            assert_eq!(annotations.len(), 1);
            assert_eq!(annotations[0].range, 12..19);
            assert_eq!(annotations[0].message, "cannot find value");
            assert_eq!(annotations[0].severity, MarkSeverity::Error);
        }

        #[test]
        fn only_the_characters_the_server_wants_are_heard_about() {
            let triggers = vec!["}".to_owned(), ";".to_owned()];
            assert!(wants_on_type(&triggers, "}"));
            assert!(wants_on_type(&triggers, ";"));
            // A character the server did not ask about is not asked about.
            assert!(!wants_on_type(&triggers, "a"));
            // A server that says nothing is not asked about anything.
            assert!(!wants_on_type(&[], "}"));
            // Nothing typed is nothing to ask about.
            assert!(!wants_on_type(&triggers, ""));
        }

        #[test]
        fn the_last_character_of_a_text_is_the_one_that_counts() {
            let triggers = vec!["}".to_owned()];
            // A text that came in at once ends with the character that was typed
            // last.
            assert!(wants_on_type(&triggers, "abc}"));
            assert!(!wants_on_type(&triggers, "}abc"));
        }
    }
}

pub(crate) mod code_lens {
    //! The code lenses of the language server.
    //!
    //! A code lens is a line of text that belongs to a line of the code: the
    //! number of references of a function, the number of tests that cover it, a
    //! command that can be run from there. The server sends them, and the editor
    //! draws them next to the line they belong to.

    use mobius_lsp::Client;
    use mobius_text::Buffer;

    use crate::editor_view::EditorView;

    /// A lens: a line of text that belongs to a line of the code.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct CodeLens {
        /// The line of the document the lens belongs to.
        pub line: usize,
        /// The text of the lens.
        pub text: String,
    }

    /// Keeps the lenses that say something.
    ///
    /// A lens without a command says nothing, and a lens whose title is empty
    /// says nothing either: the server sends them along with the others, and
    /// they are not drawn.
    pub fn keep(lenses: Vec<(usize, String)>) -> Vec<CodeLens> {
        lenses
            .into_iter()
            .filter_map(|(line, text)| {
                let text = text.trim().to_owned();
                if text.is_empty() {
                    None
                } else {
                    Some(CodeLens { line, text })
                }
            })
            .collect()
    }

    /// Which file, and which text of that file, a request was made about.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Request {
        uri: String,
        version: u64,
    }

    /// The code lenses of the file that is open.
    pub(crate) struct CodeLenses {
        /// The request that is on its way, or that has been answered.
        asked: Option<Request>,
    }

    impl CodeLenses {
        pub(crate) fn new() -> Self {
            Self { asked: None }
        }

        /// Asks the server for the lenses of the file that is open, and puts the
        /// answer in the view.
        ///
        /// Returns whether the file on screen changed.
        pub(crate) fn poll(
            &mut self,
            server: Option<&Client>,
            uri: Option<&str>,
            buffer: &Buffer,
            view: &mut EditorView,
        ) -> bool {
            let mut changed = false;
            if let Some(server) = server {
                for answer in server.drain_code_lenses() {
                    let Some(asked) = self.asked.clone() else {
                        continue;
                    };
                    // The answer is about a file that is not the one on screen.
                    if Some(asked.uri.as_str()) != uri {
                        continue;
                    }
                    match answer {
                        Ok(lenses) => {
                            let lenses = keep(
                                lenses
                                    .iter()
                                    .filter_map(|lens| {
                                        let command = lens.command.as_ref()?;
                                        Some((
                                            lens.range.start.line as usize,
                                            command.title.clone(),
                                        ))
                                    })
                                    .collect(),
                            );
                            if view.set_code_lenses(buffer.version(), lenses) {
                                changed = true;
                            }
                        }
                        Err(error) => {
                            tracing::warn!("could not read the code lenses: {error}");
                        }
                    }
                }
            }

            let supported = server.filter(|server| {
                server.is_running() && server.is_ready() && server.supports_code_lens()
            });
            let (Some(server), Some(uri)) = (supported, uri) else {
                self.asked = None;
                return view.set_code_lenses(buffer.version(), Vec::new()) || changed;
            };
            let current = Request {
                uri: uri.to_owned(),
                version: buffer.version(),
            };
            if self.asked.as_ref() != Some(&current) {
                match server.request_code_lens(uri) {
                    Ok(_) => self.asked = Some(current),
                    Err(error) => {
                        tracing::warn!("could not ask the server for the code lenses: {error}");
                        self.asked = None;
                    }
                }
            }
            changed
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_lens_without_a_title_is_not_drawn() {
            let lenses = keep(vec![
                (3, "3 references".to_owned()),
                (7, "   ".to_owned()),
                (9, "run the test".to_owned()),
            ]);
            assert_eq!(lenses.len(), 2);
            assert_eq!(lenses[0].line, 3);
            assert_eq!(lenses[0].text, "3 references");
            assert_eq!(lenses[1].line, 9);
        }

        #[test]
        fn the_text_of_a_lens_is_trimmed() {
            let lenses = keep(vec![(0, "  12 references  ".to_owned())]);
            assert_eq!(lenses[0].text, "12 references");
        }
    }
}

pub(crate) mod signature_help {
    //! The signature help of the language server.
    //!
    //! When the caret is inside a call, the server can say what the call looks
    //! like: the name of the function, the parameters it takes and which of them
    //! the caret is on. The editor shows that as a tip next to the caret, the way
    //! the hover of a name is shown.

    use mobius_lsp::{Client, protocol::Position};
    use mobius_text::Buffer;

    /// One parameter of a signature.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Parameter {
        /// The text of the parameter, as the server writes it.
        pub label: String,
        /// What the server says about it.
        pub documentation: Option<String>,
    }

    /// One signature of a call.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Signature {
        /// The text of the signature, as the server writes it.
        pub label: String,
        /// The parameters of the signature.
        pub parameters: Vec<Parameter>,
        /// What the server says about the signature itself.
        pub documentation: Option<String>,
    }

    /// The signature that is in force.
    ///
    /// The server sends every signature of the call and says which one is the one
    /// being used. When it does not say, the first one is the one: that is the
    /// one the person is calling.
    pub fn choose(signatures: &[Signature], active: Option<usize>) -> Option<&Signature> {
        match active {
            Some(index) => signatures.get(index).or_else(|| signatures.first()),
            None => signatures.first(),
        }
    }

    /// The parameter the caret is on.
    ///
    /// The server counts the parameters from zero. A server that says nothing
    /// about the parameter means the editor does not know which one it is.
    pub fn parameter_of(signature: &Signature, active: Option<usize>) -> Option<&Parameter> {
        let index = active?;
        signature.parameters.get(index)
    }

    /// The text of the tip.
    ///
    /// The signature is the first line. The parameter the caret is on is the
    /// second, and what the server says about it is the third.
    pub fn tip(signature: &Signature, parameter: Option<&Parameter>) -> String {
        let mut lines = vec![signature.label.clone()];
        match parameter {
            Some(parameter) => {
                lines.push(parameter.label.clone());
                if let Some(documentation) = &parameter.documentation {
                    lines.push(documentation.clone());
                }
            }
            None => {
                if let Some(documentation) = &signature.documentation {
                    lines.push(documentation.clone());
                }
            }
        }
        lines.join("\n")
    }

    /// Which file, and which place in that file, a request was made about.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Place {
        uri: String,
        position: Position,
        version: u64,
    }

    /// The tip of the call the caret is in.
    pub(crate) struct SignatureHelp {
        /// The place the tip is about.
        place: Option<Place>,
        /// Whether a request is on its way.
        pending: bool,
        /// The text of the tip.
        text: Option<String>,
    }

    impl SignatureHelp {
        pub(crate) fn new() -> Self {
            Self {
                place: None,
                pending: false,
                text: None,
            }
        }

        /// The text of the tip, if there is one.
        pub(crate) fn text(&self) -> Option<&str> {
            self.text.as_deref()
        }

        /// Throws the tip away.
        pub(crate) fn clear(&mut self) {
            self.text = None;
            self.place = None;
            self.pending = false;
        }

        /// Asks the server what the call at the caret looks like.
        pub(crate) fn ask(
            &mut self,
            server: Option<&Client>,
            uri: Option<&str>,
            buffer: &Buffer,
            caret: usize,
        ) {
            let Some(server) = server.filter(|server| {
                server.is_running() && server.is_ready() && server.supports_signature_help()
            }) else {
                return;
            };
            let Some(uri) = uri else { return };
            let position = mobius_lsp::positions::position_at(buffer, caret);
            match server.request_signature_help(uri, position) {
                Ok(_) => {
                    self.place = Some(Place {
                        uri: uri.to_owned(),
                        position,
                        version: buffer.version(),
                    });
                    self.pending = true;
                }
                Err(error) => {
                    tracing::warn!("could not ask the server about the signature: {error}");
                    self.place = None;
                    self.pending = false;
                    self.text = None;
                }
            }
        }

        /// Picks up the answer of the server, and keeps the tip while the caret
        /// stays where it is.
        ///
        /// Returns whether the tip on screen changed.
        pub(crate) fn poll(
            &mut self,
            server: Option<&Client>,
            uri: Option<&str>,
            buffer: &Buffer,
            caret: usize,
        ) -> bool {
            let mut changed = false;
            if let Some(server) = server {
                for answer in server.drain_signature_helps() {
                    let Some(place) = self.place.clone() else {
                        continue;
                    };
                    // The answer is about another file, or about another place in
                    // this one: the person kept typing.
                    if Some(place.uri.as_str()) != uri || place.version != buffer.version() {
                        continue;
                    }
                    match answer {
                        Ok(help) => {
                            let signatures: Vec<Signature> = help
                                .signatures
                                .iter()
                                .map(|signature| Signature {
                                    label: signature.label.clone(),
                                    parameters: signature
                                        .parameters
                                        .iter()
                                        .map(|parameter| Parameter {
                                            label: parameter.label.clone(),
                                            documentation: parameter.documentation.clone(),
                                        })
                                        .collect(),
                                    documentation: signature.documentation.clone(),
                                })
                                .collect();
                            let text = choose(
                                &signatures,
                                help.active_signature.map(|index| index as usize),
                            )
                            .map(|signature| {
                                let parameter = parameter_of(
                                    signature,
                                    help.active_parameter.map(|index| index as usize),
                                );
                                tip(signature, parameter)
                            });
                            self.pending = false;
                            if self.text != text {
                                self.text = text;
                                changed = true;
                            }
                        }
                        Err(error) => {
                            tracing::warn!("could not read the signature help: {error}");
                            self.pending = false;
                        }
                    }
                }
            }

            // The tip is about the place the caret is at: when the caret moves
            // somewhere else, the tip is not about that place anymore.
            let moved = self.place.as_ref().is_some_and(|place| {
                place.position != mobius_lsp::positions::position_at(buffer, caret)
            });
            if moved {
                self.text = None;
                self.place = None;
                self.pending = false;
                changed = true;
            }
            changed
        }

        /// Whether a request is on its way.
        pub(crate) fn pending(&self) -> bool {
            self.pending
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn signature() -> Signature {
            Signature {
                label: "fn add(a: i32, b: i32) -> i32".to_owned(),
                parameters: vec![
                    Parameter {
                        label: "a: i32".to_owned(),
                        documentation: None,
                    },
                    Parameter {
                        label: "b: i32".to_owned(),
                        documentation: Some("the second one".to_owned()),
                    },
                ],
                documentation: Some("adds two numbers".to_owned()),
            }
        }

        #[test]
        fn the_signature_the_server_points_at_is_the_one_that_is_shown() {
            let signatures = vec![
                signature(),
                Signature {
                    label: "other".to_owned(),
                    ..signature()
                },
            ];
            assert_eq!(
                choose(&signatures, Some(1)).map(|one| one.label.as_str()),
                Some("other")
            );
            assert_eq!(
                choose(&signatures, None).map(|one| one.label.as_str()),
                Some(signatures[0].label.as_str())
            );
            // A server that points at a signature that is not there falls back to
            // the first one.
            assert_eq!(
                choose(&signatures, Some(9)).map(|one| one.label.as_str()),
                Some(signatures[0].label.as_str())
            );
        }

        #[test]
        fn the_parameter_the_caret_is_on_is_the_one_that_is_shown() {
            let signature = signature();
            assert_eq!(
                parameter_of(&signature, Some(1)).map(|one| one.label.as_str()),
                Some("b: i32")
            );
            assert!(parameter_of(&signature, None).is_none());
            assert!(parameter_of(&signature, Some(9)).is_none());
        }

        #[test]
        fn the_tip_says_the_signature_and_the_parameter() {
            let signature = signature();
            let text = tip(&signature, parameter_of(&signature, Some(1)));
            assert_eq!(
                text,
                "fn add(a: i32, b: i32) -> i32\nb: i32\nthe second one"
            );
        }

        #[test]
        fn a_tip_without_a_parameter_says_what_the_server_says_about_the_signature() {
            let signature = signature();
            let text = tip(&signature, None);
            assert_eq!(text, "fn add(a: i32, b: i32) -> i32\nadds two numbers");
        }
    }
}

pub(crate) mod semantic_tokens {
    //! The semantic tokens of the language server.
    //!
    //! The grammar of a language says that a word is a name. The language server
    //! says more: it knows whether the name is a function, a parameter or a
    //! field, even when the two look the same on the screen. The server sends
    //! that as a flat list of numbers, and this is where the numbers become the
    //! text of the document with a kind for each part of it.
    //!
    //! The colors themselves belong to the theme: a token is turned into one of
    //! the kinds the editor already has, and the theme says what each kind looks
    //! like. A kind the editor does not know is left alone, and the text keeps
    //! the color the grammar gave it.

    use std::ops::Range;

    use mobius_lsp::{Client, positions, protocol::Position};
    use mobius_syntax::HighlightKind;
    use mobius_text::Buffer;

    use crate::editor_view::EditorView;

    /// One piece of the text, with the kind the server gave it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SemanticToken {
        /// The byte range of the piece in the document.
        pub range: Range<usize>,
        /// What the server said the piece is.
        pub kind: HighlightKind,
        /// The ways the server marks the piece.
        ///
        /// The names are the ones of the legend of the server: `readonly`,
        /// `deprecated`, and the rest.
        pub modifiers: Vec<String>,
    }

    /// The kind of a token the server named, in the editor's own words.
    ///
    /// The server names the kinds the way the protocol names them. The editor has
    /// its own kinds, and the names that mean the same thing are put together.
    /// A name the editor does not know is not a reason to drop the token: it is
    /// a reason to leave the text the way the grammar colored it.
    pub fn kind_of(token_type: &str) -> Option<HighlightKind> {
        Some(match token_type {
            "namespace" | "module" => HighlightKind::Module,
            "type" | "class" | "enum" | "interface" | "struct" | "typeParameter" => {
                HighlightKind::Type
            }
            "parameter" | "variable" | "self" | "symbol" => HighlightKind::Variable,
            "property" => HighlightKind::Property,
            "enumMember" => HighlightKind::Constant,
            "function" | "method" | "event" => HighlightKind::Function,
            "macro" | "decorator" => HighlightKind::Attribute,
            "keyword" | "modifier" => HighlightKind::Keyword,
            "comment" => HighlightKind::Comment,
            "string" | "regexp" => HighlightKind::String,
            "number" => HighlightKind::Number,
            "operator" => HighlightKind::Operator,
            "label" => HighlightKind::Label,
            _ => return None,
        })
    }

    /// The kind of a token with the modifiers of the server taken into account.
    ///
    /// The modifiers say more about the token than its kind does: a variable
    /// that cannot change is a constant, and a name that is only there to be
    /// read is a comment. The editor has no other way to say that, so the kind
    /// is the one that fits.
    pub fn kind_with_the_modifiers(kind: HighlightKind, modifiers: &[String]) -> HighlightKind {
        for modifier in modifiers {
            match modifier.as_str() {
                "readonly" => return HighlightKind::Constant,
                "documentation" => return HighlightKind::Comment,
                _ => {}
            }
        }
        kind
    }

    /// The names of the modifiers the server marked a token with.
    ///
    /// The server sends the modifiers as a number: every bit of it is one of
    /// the modifiers of the legend, counted from the first one.
    pub fn the_modifiers_of(mask: u32, names: &[String]) -> Vec<String> {
        names
            .iter()
            .enumerate()
            .filter(|(index, _)| *index < 32 && mask & (1 << index) != 0)
            .map(|(_, name)| name.clone())
            .collect()
    }

    /// The tokens of the server, in the bytes of the document.
    ///
    /// The server sends the tokens as one flat list of numbers, five for each
    /// token: how many lines down the token is, how far to the right of the
    /// token before it it starts, how long it is, which kind it is and which
    /// modifiers it has. The places are in UTF-16 code units, like every other
    /// place of the protocol, so they are turned into bytes here.
    pub fn decode(
        buffer: &Buffer,
        token_types: &[String],
        token_modifiers: &[String],
        data: &[u32],
    ) -> Vec<SemanticToken> {
        let mut tokens = Vec::new();
        let mut line = 0u32;
        let mut character = 0u32;
        for group in data.chunks_exact(5) {
            let (delta_line, delta_start, length, token_type) =
                (group[0], group[1], group[2], group[3]);
            line += delta_line;
            // The place of a token is relative to the token before it: to the
            // start of the line when the token is on another line, and to the end
            // of the token before it when it is on the same line.
            if delta_line > 0 {
                character = delta_start;
            } else {
                character = character.saturating_add(delta_start);
            }
            let Some(kind) = token_types
                .get(token_type as usize)
                .and_then(|name| kind_of(name))
            else {
                continue;
            };
            if line as usize >= buffer.line_count() {
                break;
            }
            let start = positions::offset_at(buffer, Position::new(line, character));
            let end = positions::offset_at(
                buffer,
                Position::new(line, character.saturating_add(length)),
            );
            let (Some(start), Some(end)) = (start, end) else {
                continue;
            };
            if end <= start {
                continue;
            }
            let modifiers = the_modifiers_of(group[4], token_modifiers);
            tokens.push(SemanticToken {
                range: start..end,
                kind: kind_with_the_modifiers(kind, &modifiers),
                modifiers,
            });
        }
        tokens.sort_by_key(|token| token.range.start);
        tokens
    }

    /// Which file, and which text of that file, a request was made about.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Request {
        uri: String,
        version: u64,
    }

    /// The semantic tokens of the file that is open.
    ///
    /// The server is asked again when the text changes, because the tokens are
    /// about the text that was there when the question was asked.
    pub(crate) struct SemanticTokens {
        /// The request that is on its way, or that has been answered.
        asked: Option<Request>,
    }

    impl SemanticTokens {
        pub(crate) fn new() -> Self {
            Self { asked: None }
        }

        /// Asks the server for the tokens of the file that is open, and puts the
        /// answer in the view.
        ///
        /// Returns whether the file on screen changed.
        pub(crate) fn poll(
            &mut self,
            server: Option<&Client>,
            uri: Option<&str>,
            buffer: &Buffer,
            view: &mut EditorView,
        ) -> bool {
            let mut changed = false;
            if let Some(server) = server {
                for answer in server.drain_semantic_tokens() {
                    let Some(asked) = self.asked.clone() else {
                        continue;
                    };
                    // The answer is about a file that is not the one on screen.
                    if Some(asked.uri.as_str()) != uri {
                        continue;
                    }
                    match answer {
                        Ok(tokens) => {
                            let decoded = match server.semantic_tokens_legend() {
                                Some(legend) => decode(
                                    buffer,
                                    &legend.token_types,
                                    &legend.token_modifiers,
                                    &tokens.data,
                                ),
                                None => Vec::new(),
                            };
                            if view.set_semantic_tokens(buffer.version(), decoded) {
                                changed = true;
                            }
                        }
                        Err(error) => {
                            tracing::warn!("could not read the semantic tokens: {error}");
                        }
                    }
                }
            }

            let supported = server.filter(|server| {
                server.is_running() && server.is_ready() && server.supports_semantic_tokens()
            });
            let (Some(server), Some(uri)) = (supported, uri) else {
                self.asked = None;
                return view.set_semantic_tokens(buffer.version(), Vec::new()) || changed;
            };
            let current = Request {
                uri: uri.to_owned(),
                version: buffer.version(),
            };
            if self.asked.as_ref() != Some(&current) {
                match server.request_semantic_tokens(uri) {
                    Ok(_) => self.asked = Some(current),
                    Err(error) => {
                        tracing::warn!("could not ask the server for the semantic tokens: {error}");
                        self.asked = None;
                    }
                }
            }
            changed
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn legend() -> Vec<String> {
            ["namespace", "type", "function", "variable", "parameter"]
                .iter()
                .map(|name| (*name).to_owned())
                .collect()
        }

        /// The modifiers of the legend: the first one is `readonly`.
        fn the_modifiers() -> Vec<String> {
            ["readonly", "documentation", "deprecated"]
                .iter()
                .map(|name| (*name).to_owned())
                .collect()
        }

        #[test]
        fn the_kinds_of_the_protocol_become_the_kinds_of_the_editor() {
            assert_eq!(kind_of("function"), Some(HighlightKind::Function));
            assert_eq!(kind_of("typeParameter"), Some(HighlightKind::Type));
            assert_eq!(kind_of("enumMember"), Some(HighlightKind::Constant));
            assert_eq!(kind_of("namespace"), Some(HighlightKind::Module));
            // A name the editor does not know leaves the text alone.
            assert_eq!(kind_of("somethingNew"), None);
        }

        #[test]
        fn the_numbers_of_the_server_become_the_bytes_of_the_document() {
            let buffer = Buffer::new("fn main() {\n    let x = 1;\n}\n");
            // One token: the name `main` on the first line, four characters long,
            // of the kind `function` (the third of the legend).
            let tokens = decode(&buffer, &legend(), &the_modifiers(), &[0, 3, 4, 2, 0]);
            assert_eq!(tokens.len(), 1);
            assert_eq!(tokens[0].range, 3..7);
            assert_eq!(tokens[0].kind, HighlightKind::Function);
            assert!(tokens[0].modifiers.is_empty());
        }

        #[test]
        fn a_token_on_another_line_is_measured_from_the_start_of_that_line() {
            let buffer = Buffer::new("fn main() {\n    let x = 1;\n}\n");
            // The second token is on the second line, four characters to the
            // right: that is the `l` of `let`, which is twelve bytes into the
            // document.
            let tokens = decode(
                &buffer,
                &legend(),
                &the_modifiers(),
                &[0, 3, 4, 2, 0, 1, 4, 1, 3, 0],
            );
            assert_eq!(tokens.len(), 2);
            assert_eq!(tokens[1].range, 16..17);
            assert_eq!(tokens[1].kind, HighlightKind::Variable);
        }

        #[test]
        fn a_token_of_a_kind_the_editor_does_not_know_is_left_out() {
            let buffer = Buffer::new("let x = 1;\n");
            // The kind is the tenth of the legend, and the legend does not have
            // a tenth kind.
            let tokens = decode(&buffer, &legend(), &the_modifiers(), &[0, 4, 1, 9, 0]);
            assert!(tokens.is_empty());
        }

        #[test]
        fn a_token_outside_the_document_is_left_out() {
            let buffer = Buffer::new("let x = 1;\n");
            // The line is past the end of the document.
            let tokens = decode(&buffer, &legend(), &the_modifiers(), &[9, 0, 3, 2, 0]);
            assert!(tokens.is_empty());
        }

        #[test]
        fn the_modifiers_of_the_server_are_read_out_of_the_number() {
            // The first bit is the first modifier of the legend.
            assert_eq!(
                the_modifiers_of(0b001, &the_modifiers()),
                vec!["readonly".to_owned()]
            );
            assert_eq!(
                the_modifiers_of(0b101, &the_modifiers()),
                vec!["readonly".to_owned(), "deprecated".to_owned()]
            );
            assert!(the_modifiers_of(0, &the_modifiers()).is_empty());
        }

        #[test]
        fn a_token_that_cannot_change_is_a_constant() {
            let buffer = Buffer::new("let x = 1;\n");
            // The token is a variable (the fourth of the legend) and the first
            // modifier is `readonly`.
            let tokens = decode(&buffer, &legend(), &the_modifiers(), &[0, 4, 1, 3, 0b001]);
            assert_eq!(tokens.len(), 1);
            assert_eq!(tokens[0].kind, HighlightKind::Constant);
            assert_eq!(tokens[0].modifiers, vec!["readonly".to_owned()]);
        }

        #[test]
        fn a_name_that_is_only_there_to_be_read_is_a_comment() {
            let buffer = Buffer::new("let x = 1;\n");
            // The second modifier is `documentation`.
            let tokens = decode(&buffer, &legend(), &the_modifiers(), &[0, 4, 1, 3, 0b010]);
            assert_eq!(tokens[0].kind, HighlightKind::Comment);
        }

        #[test]
        fn a_modifier_the_editor_knows_nothing_about_leaves_the_kind_alone() {
            let buffer = Buffer::new("let x = 1;\n");
            // The third modifier is `deprecated`: the editor has no kind for it.
            let tokens = decode(&buffer, &legend(), &the_modifiers(), &[0, 4, 1, 3, 0b100]);
            assert_eq!(tokens[0].kind, HighlightKind::Variable);
            assert_eq!(tokens[0].modifiers, vec!["deprecated".to_owned()]);
        }
    }
}
