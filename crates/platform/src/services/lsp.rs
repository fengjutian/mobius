//! The language server of the open document.
//!
//! Which server runs for a file is a matter of the language, and the server
//! is told about the document in the protocol's own terms: the places in a
//! document are lines and columns counted in UTF-16 code units, not bytes.

use std::ops::Range as TextRange;
use std::path::{Path, PathBuf};

use codeweaver_lsp::{
    ServerConfig, positions,
    protocol::{
        Diagnostic, DiagnosticSeverity, DocumentHighlight, Position, Range, TextChange, TextEdit,
    },
};
use codeweaver_syntax::{LanguageId, SymbolKind, registry};
use codeweaver_text::{Buffer, BufferChange, TextOffset};

use crate::editor_view::{DiagnosticAnnotation, Mark, MarkSeverity};
use crate::extension_contrib;

/// The reason the server is asked for completions.
///
/// The editor says it so that the server knows why it is asked: a person who
/// asked for the list is not the same as a person who typed a character the
/// server named.
pub use codeweaver_lsp::protocol::CompletionTrigger;

#[derive(Clone, PartialEq, Eq)]
struct HintRequest {
    uri: String,
    version: u64,
    first_line: usize,
}

type HintAnswer = std::sync::mpsc::Receiver<Result<serde_json::Value, codeweaver_lsp::LspError>>;

#[derive(Default)]
pub(crate) struct InlayHints {
    last_request: Option<HintRequest>,
    pending: Option<HintAnswer>,
}

impl InlayHints {
    pub(crate) fn poll(
        &mut self, server: Option<&codeweaver_lsp::Client>, uri: Option<&str>,
        buffer: &Buffer, view: &mut crate::editor_view::EditorView,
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
            uri: uri.to_owned(), version: buffer.version(), first_line: view.view.first_line / 64 * 64,
        };
        let mut changed = false;
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Ok(Ok(value)) if self.last_request.as_ref() == Some(&current) => {
                    changed = view.set_inline_hints(current.version, parse_inlay_hints(buffer, &value));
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
            let range = Range { start: positions::position_at(buffer, start), end: positions::position_at(buffer, end) };
            self.pending = server.request_inlay_hints(uri, range).ok();
            self.last_request = Some(current);
        }
        changed
    }
}

fn parse_inlay_hints(buffer: &Buffer, answer: &serde_json::Value) -> Vec<codeweaver_ui::InlineHint> {
    let Some(items) = answer.as_array() else { return Vec::new() };
    let mut hints = Vec::new();
    for item in items.iter().take(4096) {
        let Some(position) = item.get("position").and_then(|value| serde_json::from_value::<Position>(value.clone()).ok()) else { continue };
        if position.line as usize >= buffer.line_count() { continue; }
        let Some(offset) = positions::offset_at(buffer, position) else { continue };
        let Some(label) = item.get("label") else { continue };
        let mut text: String = if let Some(label) = label.as_str() {
            label.chars().take(160).collect()
        } else if let Some(parts) = label.as_array() {
            parts.iter().filter_map(|part| part.get("value").and_then(|value| value.as_str()))
                .flat_map(str::chars).take(160).collect()
        } else { continue };
        if text.trim().is_empty() || text.contains(['\n', '\r']) { continue; }
        if item["paddingLeft"].as_bool() == Some(true) { text.insert(0, ' '); }
        if item["paddingRight"].as_bool() == Some(true) { text.push(' '); }
        hints.push(codeweaver_ui::InlineHint { offset, text });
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

pub fn annotations_for(buffer: &Buffer, diagnostics: &[Diagnostic]) -> Vec<DiagnosticAnnotation> {
    diagnostics.iter().filter_map(|diagnostic| {
        let start = positions::offset_at(buffer, diagnostic.range.start)?;
        let end = positions::offset_at(buffer, diagnostic.range.end)?;
        Some(DiagnosticAnnotation {
            range: start..end,
            severity: severity_of(diagnostic.severity),
            message: diagnostic.message.clone(),
        })
    }).collect()
}

/// The places the server lit up, as ranges of the buffer.
///
/// The places the server gives are in its own units, so they are worked out
/// against the text that is there now. A place that is not in the document
/// is left out: the answer is about another text.
pub fn highlights_for(buffer: &Buffer, highlights: &[DocumentHighlight]) -> Vec<TextRange<usize>> {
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
pub fn symbol_kind_of(kind: codeweaver_lsp::protocol::SymbolKind) -> SymbolKind {
    use codeweaver_lsp::protocol::SymbolKind as Kind;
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
    use codeweaver_text::{TextEdit, TextOffset, Transaction};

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
            range: Range { start: Position::new(0, 12), end: Position::new(0, 19) },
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
