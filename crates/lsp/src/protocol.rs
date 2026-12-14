//! The parts of the Language Server Protocol the editor speaks.
//!
//! The protocol is big; the editor only needs a slice of it. Everything that
//! is not in this file is simply not understood: a message the editor does
//! not know is answered with an empty result, and the server carries on.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;

/// A place in a document: a line and a column.
///
/// The column counts **UTF-16 code units**, which is what the protocol says
/// unless the server asks for another encoding. A character outside the
/// basic plane counts as two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}

impl Position {
    pub fn new(line: u32, character: u32) -> Self {
        Position { line, character }
    }
}

/// A range in a document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

/// One edit of the text of a document.
///
/// The server answers a formatting request with a list of these: each one
/// replaces a range with a text, and the whole list is one change of the
/// document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEdit {
    /// The part of the document that is replaced.
    pub range: Range,
    /// The text that takes its place.
    #[serde(rename = "newText")]
    pub new_text: String,
}

/// The changes of a rename: the edits of every file that changes.
///
/// The protocol has two ways of saying it, and a server may use either:
/// `changes` is a map from the URI of a file to its edits, `documentChanges`
/// is a list of the files that change. A server that says both says the same
/// thing twice.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceEdit {
    /// The edits of each file, by its URI.
    pub changes: std::collections::BTreeMap<String, Vec<TextEdit>>,
    /// The edits of each file, one entry per file.
    pub document_changes: Vec<TextDocumentEdit>,
    /// The changes that are about files rather than about text: renaming a
    /// file, making one, removing one.
    ///
    /// The editor does not do them yet, and a change that leaves a file
    /// behind is worse than no change at all, so they are kept here to be
    /// refused instead of being half-applied.
    pub resource_operations: Vec<String>,
}

impl WorkspaceEdit {
    /// The edits of one file.
    ///
    /// The list wins when both are there: a server that says both says the
    /// same thing twice, and the list is the newer of the two.
    pub fn edits_of(&self, uri: &str) -> Vec<TextEdit> {
        if let Some(change) = self
            .document_changes
            .iter()
            .find(|change| change.text_document.uri == uri)
        {
            return change.edits.clone();
        }
        self.changes.get(uri).cloned().unwrap_or_default()
    }

    /// The files that change, in a fixed order.
    pub fn files(&self) -> Vec<String> {
        let mut files: Vec<String> = self.changes.keys().cloned().collect();
        for change in &self.document_changes {
            if !files.contains(&change.text_document.uri) {
                files.push(change.text_document.uri.clone());
            }
        }
        files
    }

    /// Whether the change touches no file at all.
    pub fn is_empty(&self) -> bool {
        self.files().is_empty()
    }
}

impl<'de> Deserialize<'de> for WorkspaceEdit {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        read_workspace_edit(value).map_err(serde::de::Error::custom)
    }
}

/// Reads the answer of a request that changes files.
///
/// The two shapes of the answer are understood, and a change that is about a
/// file rather than about text is kept aside: the editor does not do those
/// yet, and a change that leaves a file behind is worse than no change.
pub fn read_workspace_edit(value: serde_json::Value) -> Result<WorkspaceEdit, String> {
    let mut edit = WorkspaceEdit::default();
    if value.is_null() {
        return Ok(edit);
    }
    let Some(object) = value.as_object() else {
        return Err("the server answered with a change that could not be read".to_owned());
    };

    if let Some(changes) = object.get("changes") {
        edit.changes = serde_json::from_value(changes.clone()).map_err(|error| {
            format!("the server answered with changes that could not be read: {error}")
        })?;
    }
    if let Some(document_changes) = object.get("documentChanges") {
        let entries = document_changes
            .as_array()
            .ok_or_else(|| "the document changes are not a list".to_owned())?;
        for entry in entries {
            if let Some(kind) = entry.get("kind").and_then(|kind| kind.as_str()) {
                // A change that is about a file rather than about text.
                edit.resource_operations.push(kind.to_owned());
                continue;
            }
            let document = entry
                .get("textDocument")
                .ok_or_else(|| "a change of the rename has no document".to_owned())?;
            let uri = document
                .get("uri")
                .and_then(|uri| uri.as_str())
                .ok_or_else(|| "a change of the rename has no file".to_owned())?;
            let version = document
                .get("version")
                .and_then(|version| version.as_i64())
                .unwrap_or(0);
            let edits = match entry.get("edits") {
                Some(edits) => {
                    serde_json::from_value::<Vec<TextEdit>>(edits.clone()).map_err(|error| {
                        format!("the server answered with edits that could not be read: {error}")
                    })?
                }
                None => Vec::new(),
            };
            edit.document_changes.push(TextDocumentEdit {
                text_document: VersionedTextDocumentIdentifier {
                    uri: uri.to_owned(),
                    version,
                },
                edits,
            });
        }
    }
    Ok(edit)
}

/// The edits of one file, with the version of the text they fit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextDocumentEdit {
    /// The file that changes, and the version of its text.
    #[serde(rename = "textDocument")]
    pub text_document: VersionedTextDocumentIdentifier,
    /// The edits of the file.
    #[serde(default)]
    pub edits: Vec<TextEdit>,
}

/// One thing the server offers to do about a place in the document.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CodeAction {
    /// The title of the action, as it is shown to the user.
    pub title: String,
    /// What kind of action it is: a quick fix, a refactoring, a source
    /// action.
    #[serde(default, rename = "kind")]
    pub kind: Option<String>,
    /// The changes the action makes, when it makes changes of its own.
    #[serde(default)]
    pub edit: Option<WorkspaceEdit>,
    /// The command the action runs, when it runs one.
    #[serde(default, deserialize_with = "read_command")]
    pub command: Option<ServerCommand>,
    /// Why the action cannot be done.
    ///
    /// A server that offers an action it cannot do says so here, and the
    /// person sees why instead of pressing a key that does nothing.
    #[serde(default)]
    pub disabled: Option<Disabled>,
    /// What the server needs to be asked again before the action can be
    /// done.
    ///
    /// A server may answer with the name of an action and nothing else,
    /// and keep the changes it would make to itself. The client then asks
    /// the server for the whole action again, and this is the word that
    /// says which action it means.
    #[serde(default)]
    pub data: Option<serde_json::Value>,
}

/// Why an action cannot be done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disabled {
    /// The reason the server gives.
    pub reason: String,
}

impl CodeAction {
    /// Whether the action cannot be done.
    pub fn is_disabled(&self) -> bool {
        self.disabled.is_some()
    }

    /// Why the action cannot be done.
    pub fn the_reason(&self) -> Option<&str> {
        self.disabled
            .as_ref()
            .map(|disabled| disabled.reason.as_str())
    }

    /// Whether the action has to be asked for again before it can be done.
    ///
    /// The server kept the changes to itself and left a word that says
    /// which action it means: the client asks for the whole action again.
    pub fn needs_resolving(&self) -> bool {
        self.data.is_some() && self.edit.is_none()
    }
}

/// Reads the command of a code action.
///
/// The newer shape is an object with the name of the command and its
/// arguments; the older one is only the name. Both are understood.
fn read_command<'de, D>(deserializer: D) -> Result<Option<ServerCommand>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    if value.is_null() {
        return Ok(None);
    }
    if let Some(name) = value.as_str() {
        return Ok(Some(ServerCommand {
            title: String::new(),
            command: name.to_owned(),
            arguments: Vec::new(),
        }));
    }
    serde_json::from_value(value)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

/// A command the server wants the client to run.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ServerCommand {
    /// The title of the command.
    #[serde(default)]
    pub title: String,
    /// The name of the command.
    pub command: String,
    /// The arguments of the command.
    #[serde(default)]
    pub arguments: Vec<serde_json::Value>,
}

/// How bad a diagnostic is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "u8", into = "u8")]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Information,
    Hint,
}

impl From<u8> for DiagnosticSeverity {
    fn from(value: u8) -> Self {
        match value {
            1 => DiagnosticSeverity::Error,
            2 => DiagnosticSeverity::Warning,
            3 => DiagnosticSeverity::Information,
            _ => DiagnosticSeverity::Hint,
        }
    }
}

impl From<DiagnosticSeverity> for u8 {
    fn from(value: DiagnosticSeverity) -> Self {
        match value {
            DiagnosticSeverity::Error => 1,
            DiagnosticSeverity::Warning => 2,
            DiagnosticSeverity::Information => 3,
            DiagnosticSeverity::Hint => 4,
        }
    }
}

/// Something the server found wrong, or worth saying.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub range: Range,
    #[serde(default)]
    pub severity: Option<DiagnosticSeverity>,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub source: Option<String>,
    /// The number the server gives the problem, so that a person can look it
    /// up.
    #[serde(default)]
    pub code: Option<serde_json::Value>,
    /// What the server says about the problem itself.
    ///
    /// `1` means that the thing is deprecated and `2` that it is not needed.
    /// The numbers are the ones the protocol uses.
    #[serde(default)]
    pub tags: Option<Vec<u32>>,
    /// The places that belong to the problem: the other place of the same
    /// mistake, for instance.
    #[serde(default, rename = "relatedInformation")]
    pub related_information: Option<Vec<DiagnosticRelatedInformation>>,
}

/// One of the places that belong to a problem.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticRelatedInformation {
    /// The place in the document.
    pub location: Location,
    /// What the server says about that place.
    #[serde(default)]
    pub message: String,
}

/// A place in a document returned by definition and references requests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub uri: String,
    pub range: Range,
}

/// What kind of thing a symbol is.
///
/// The numbers are the ones the protocol uses. A kind this editor does not
/// know is [`SymbolKind::Other`]: the name of the symbol is still worth
/// showing even when the kind is not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "u8", into = "u8")]
#[derive(Default)]
pub enum SymbolKind {
    File,
    Module,
    Namespace,
    Package,
    Class,
    Method,
    Property,
    Field,
    Constructor,
    Enum,
    Interface,
    Function,
    Variable,
    Constant,
    String,
    Number,
    Boolean,
    Array,
    Object,
    Key,
    Null,
    EnumMember,
    Struct,
    Event,
    Operator,
    TypeParameter,
    /// A kind this editor does not know.
    #[default]
    Other,
}

impl From<u8> for SymbolKind {
    fn from(value: u8) -> Self {
        match value {
            1 => SymbolKind::File,
            2 => SymbolKind::Module,
            3 => SymbolKind::Namespace,
            4 => SymbolKind::Package,
            5 => SymbolKind::Class,
            6 => SymbolKind::Method,
            7 => SymbolKind::Property,
            8 => SymbolKind::Field,
            9 => SymbolKind::Constructor,
            10 => SymbolKind::Enum,
            11 => SymbolKind::Interface,
            12 => SymbolKind::Function,
            13 => SymbolKind::Variable,
            14 => SymbolKind::Constant,
            15 => SymbolKind::String,
            16 => SymbolKind::Number,
            17 => SymbolKind::Boolean,
            18 => SymbolKind::Array,
            19 => SymbolKind::Object,
            20 => SymbolKind::Key,
            21 => SymbolKind::Null,
            22 => SymbolKind::EnumMember,
            23 => SymbolKind::Struct,
            24 => SymbolKind::Event,
            25 => SymbolKind::Operator,
            26 => SymbolKind::TypeParameter,
            _ => SymbolKind::Other,
        }
    }
}

impl From<SymbolKind> for u8 {
    fn from(kind: SymbolKind) -> Self {
        match kind {
            SymbolKind::File => 1,
            SymbolKind::Module => 2,
            SymbolKind::Namespace => 3,
            SymbolKind::Package => 4,
            SymbolKind::Class => 5,
            SymbolKind::Method => 6,
            SymbolKind::Property => 7,
            SymbolKind::Field => 8,
            SymbolKind::Constructor => 9,
            SymbolKind::Enum => 10,
            SymbolKind::Interface => 11,
            SymbolKind::Function => 12,
            SymbolKind::Variable => 13,
            SymbolKind::Constant => 14,
            SymbolKind::String => 15,
            SymbolKind::Number => 16,
            SymbolKind::Boolean => 17,
            SymbolKind::Array => 18,
            SymbolKind::Object => 19,
            SymbolKind::Key => 20,
            SymbolKind::Null => 21,
            SymbolKind::EnumMember => 22,
            SymbolKind::Struct => 23,
            SymbolKind::Event => 24,
            SymbolKind::Operator => 25,
            SymbolKind::TypeParameter => 26,
            // The protocol has no kind for "the editor does not know": the
            // number is only used when the editor sends a symbol back, and it
            // never does.
            SymbolKind::Other => 0,
        }
    }
}

/// Why a place in a document is lit up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "u8", into = "u8")]
#[derive(Default)]
pub enum DocumentHighlightKind {
    /// The place the word is written.
    Text,
    /// The place the word is read.
    Read,
    /// The place the word is written and it is the word itself.
    Write,
    /// A kind this editor does not know.
    #[default]
    Other,
}

impl From<u8> for DocumentHighlightKind {
    fn from(value: u8) -> Self {
        match value {
            1 => DocumentHighlightKind::Text,
            2 => DocumentHighlightKind::Read,
            3 => DocumentHighlightKind::Write,
            _ => DocumentHighlightKind::Other,
        }
    }
}

impl From<DocumentHighlightKind> for u8 {
    fn from(kind: DocumentHighlightKind) -> Self {
        match kind {
            DocumentHighlightKind::Text => 1,
            DocumentHighlightKind::Read => 2,
            DocumentHighlightKind::Write => 3,
            DocumentHighlightKind::Other => 0,
        }
    }
}

/// A symbol in a document: a function, a class, a type.
///
/// The symbols are a **tree**: a class has the methods it has, and those
/// methods are its children.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentSymbol {
    /// The name of the symbol.
    pub name: String,
    /// What the symbol looks like, in the words of the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What kind of thing the symbol is.
    #[serde(default)]
    pub kind: SymbolKind,
    /// The whole place of the symbol.
    pub range: Range,
    /// The place of the name of the symbol.
    #[serde(rename = "selectionRange")]
    pub selection_range: Range,
    /// The symbols inside this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<DocumentSymbol>,
}

/// A symbol of the workspace, with the place it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolInformation {
    /// The name of the symbol.
    pub name: String,
    /// What kind of thing the symbol is.
    #[serde(default)]
    pub kind: SymbolKind,
    /// Where the symbol is.
    pub location: Location,
    /// The symbol this one is inside of.
    #[serde(
        default,
        rename = "containerName",
        skip_serializing_if = "Option::is_none"
    )]
    pub container_name: Option<String>,
}

/// A place in a document that is lit up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentHighlight {
    /// The place that is lit up.
    pub range: Range,
    /// Why it is lit up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<DocumentHighlightKind>,
}

/// A place a document links to.
///
/// The link is a range of the text and the place it points at. A server may
/// answer with the place already filled in, or with nothing — and then the
/// editor asks it again when the person presses the link
/// (`documentLink/resolve`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentLink {
    /// The part of the document that is the link.
    pub range: Range,
    /// Where it points, when the server says it now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// What the link says about itself when the pointer is over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// A part of a document that can be folded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldingRange {
    /// The first line of the part, counted from zero.
    #[serde(default, rename = "startLine")]
    pub start_line: u32,
    /// The last line of the part, counted from zero.
    #[serde(default, rename = "endLine")]
    pub end_line: u32,
    /// What kind of part it is: `comment`, `region`, `imports`…
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// The part of a document a place is in, and the parts that hold that part.
///
/// The ranges are nested: the first one is the smallest thing the place is
/// in, and every parent is a larger thing. That is what "expand the
/// selection" walks through.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionRange {
    /// The part of the document.
    pub range: Range,
    /// The larger part that holds this one, when the server says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Box<SelectionRange>>,
}

impl SelectionRange {
    /// The ranges of the chain, from the smallest to the largest.
    pub fn chain(&self) -> Vec<Range> {
        let mut ranges = vec![self.range];
        let mut parent = self.parent.as_deref();
        while let Some(range) = parent {
            ranges.push(range.range);
            parent = range.parent.as_deref();
        }
        ranges
    }
}

/// A colour, as the protocol writes it: four numbers between 0 and 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    #[serde(default = "the_alpha_by_default")]
    pub alpha: f32,
}

fn the_alpha_by_default() -> f32 {
    1.0
}

impl Color {
    /// The colour as 8-bit channels, the way the editor draws it.
    pub fn channels(&self) -> (u8, u8, u8, u8) {
        let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        (
            channel(self.red),
            channel(self.green),
            channel(self.blue),
            channel(self.alpha),
        )
    }
}

/// A colour a document paints with, and where it says so.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorInformation {
    /// The part of the document that holds the colour.
    pub range: Range,
    /// The colour itself.
    pub color: Color,
}

/// A document the server knows about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextDocumentIdentifier {
    pub uri: String,
}

/// A document the server knows about, with the version of its text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionedTextDocumentIdentifier {
    pub uri: String,
    pub version: i64,
}

/// A document that is opened in the editor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextDocumentItem {
    pub uri: String,
    pub language_id: String,
    pub version: i64,
    pub text: String,
}

/// A change to a document: the text of a range was replaced.
///
/// The range is optional. Without it, the whole document is replaced by the
/// text, which is what the protocol calls *full* synchronisation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<Range>,
    pub text: String,
}

impl TextChange {
    /// The text of a range was replaced by other text.
    pub fn in_range(range: Range, text: impl Into<String>) -> Self {
        TextChange {
            range: Some(range),
            text: text.into(),
        }
    }

    /// The whole document was replaced by other text.
    pub fn whole(text: impl Into<String>) -> Self {
        TextChange {
            range: None,
            text: text.into(),
        }
    }
}

/// How the server wants to be told about changes to a document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextDocumentSyncKind {
    /// The server does not want to be told about changes at all.
    #[default]
    None,
    /// The client sends the whole document after every change.
    Full,
    /// The client sends the range that changed.
    Incremental,
}

/// Why the server is asked for its completions.
///
/// The server wants to know: a list that the person asked for and a list
/// that a character brought up are not the same list, and a server that
/// filters differently for the two answers differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionTrigger {
    /// The person asked for the list.
    Invoked,
    /// A character that the server named was typed.
    TriggerCharacter(char),
    /// The list is asked again because it was not complete.
    TriggerForIncompleteCompletions,
}

impl CompletionTrigger {
    /// The context the server is told about.
    pub fn context(&self) -> serde_json::Value {
        match self {
            CompletionTrigger::Invoked => json!({ "triggerKind": 1 }),
            CompletionTrigger::TriggerCharacter(character) => json!({
                "triggerKind": 2,
                "triggerCharacter": character.to_string(),
            }),
            CompletionTrigger::TriggerForIncompleteCompletions => json!({ "triggerKind": 3 }),
        }
    }
}

/// One entry of a completion list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompletionItem {
    pub label: String,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub documentation: Option<serde_json::Value>,
    #[serde(default)]
    pub kind: Option<i32>,
    #[serde(default, rename = "insertText", alias = "insert_text")]
    pub insert_text: Option<String>,
    #[serde(default, rename = "insertTextFormat", alias = "insert_text_format")]
    pub insert_text_format: Option<u32>,
    #[serde(default, rename = "textEdit")]
    pub text_edit: Option<CompletionTextEdit>,
    #[serde(default, rename = "sortText", alias = "sort_text")]
    pub sort_text: Option<String>,
    #[serde(default, rename = "filterText", alias = "filter_text")]
    pub filter_text: Option<String>,
    /// The characters that end the item when they are typed.
    ///
    /// A server that offers `.` as a commit character says that typing a dot
    /// after the item takes it into the document.
    #[serde(default, rename = "commitCharacters", alias = "commit_characters")]
    pub commit_characters: Option<Vec<String>>,
    /// Whether the item is the one that is picked when the list opens.
    #[serde(default)]
    pub preselect: Option<bool>,
    /// The other places of the document that the item changes.
    ///
    /// This is how a completion brings an import along with it.
    #[serde(
        default,
        rename = "additionalTextEdits",
        alias = "additional_text_edits"
    )]
    pub additional_text_edits: Option<Vec<CompletionTextEdit>>,
}

impl CompletionItem {
    /// The characters that end the item when they are typed.
    pub fn commit_characters(&self) -> &[String] {
        self.commit_characters.as_deref().unwrap_or(&[])
    }

    /// Whether the item says which characters end it.
    ///
    /// An item that says nothing leaves the question to the list it is in:
    /// the list may say the characters for all of its items. An item that
    /// says an empty list says that nothing ends it.
    pub fn says_the_commit_characters(&self) -> bool {
        self.commit_characters.is_some()
    }

    /// The item with the things that the list says for all of its items.
    ///
    /// A list of a thousand items does not say the same thing a thousand
    /// times: it says it once in its defaults, and every item that does
    /// not say it itself has it.
    pub fn with_the_defaults(&self, defaults: &CompletionItemDefaults) -> CompletionItem {
        let mut item = self.clone();
        if item.commit_characters.is_none() {
            item.commit_characters = defaults.commit_characters.clone();
        }
        if item.insert_text_format.is_none() {
            item.insert_text_format = defaults.insert_text_format;
        }
        if item.filter_text.is_none() {
            item.filter_text = defaults.filter_text.clone();
        }
        // The range of the edit: the list may say it for all of its items.
        if item.text_edit.is_none()
            && let Some(range) = defaults.edit_range.as_ref()
        {
            item.text_edit = Some(CompletionTextEdit {
                new_text: item.insert_text().to_owned(),
                range: *range,
            });
        }
        item
    }

    /// Whether the item is the one that is picked when the list opens.
    pub fn is_preselected(&self) -> bool {
        self.preselect.unwrap_or(false)
    }

    /// The text that goes into the document when the item is picked.
    pub fn insert_text(&self) -> &str {
        self.insert_text.as_deref().unwrap_or(&self.label)
    }

    /// The text the list is sorted and filtered by.
    ///
    /// The text the server says for filtering is used; when it says
    /// nothing, the name of the item is used. The text it says for
    /// sorting is not used here: it says which item is the one that is
    /// wanted, not which items are worth showing.
    pub fn filter_text(&self) -> &str {
        self.filter_text.as_deref().unwrap_or(&self.label)
    }

    /// Documentation in either the plain-string or MarkupContent shape.
    pub fn documentation_text(&self) -> Option<&str> {
        match self.documentation.as_ref()? {
            serde_json::Value::String(text) => Some(text),
            serde_json::Value::Object(object) => object.get("value")?.as_str(),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompletionTextEdit {
    #[serde(rename = "newText")]
    pub new_text: String,
    #[serde(alias = "insert")]
    pub range: Range,
}

/// The answer to a completion request.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CompletionList {
    #[serde(default)]
    pub is_incomplete: bool,
    #[serde(default)]
    pub items: Vec<CompletionItem>,
    /// The things that are the same for every item of the list.
    ///
    /// A server that offers a thousand items does not say the same thing a
    /// thousand times: it says it once here, and every item that does not say
    /// it itself has it.
    #[serde(default, rename = "itemDefaults", alias = "item_defaults")]
    pub item_defaults: Option<CompletionItemDefaults>,
}

/// The things that are the same for every item of a list of completions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CompletionItemDefaults {
    /// The characters that end an item when they are typed.
    #[serde(default, rename = "commitCharacters", alias = "commit_characters")]
    pub commit_characters: Option<Vec<String>>,
    /// The text that every item of the list gets.
    #[serde(default, rename = "editRange", alias = "edit_range")]
    pub edit_range: Option<Range>,
    /// The text that goes in when an item of the list is taken.
    #[serde(default, rename = "insertTextFormat", alias = "insert_text_format")]
    pub insert_text_format: Option<u32>,
    /// The text the list is sorted and filtered by.
    #[serde(default, rename = "filterText", alias = "filter_text")]
    pub filter_text: Option<String>,
}

impl CompletionList {
    /// The characters that end an item of the list when they are typed.
    ///
    /// The list says them once for all of its items, and an item may say them
    /// for itself: the ones of the item come first.
    pub fn the_commit_characters(&self) -> Vec<String> {
        self.item_defaults
            .as_ref()
            .and_then(|defaults| defaults.commit_characters.clone())
            .unwrap_or_default()
    }

    /// The items of the list, with the things that are the same for all of
    /// them filled in.
    ///
    /// The defaults of the list are a short way of saying the same thing
    /// for every item: an item that says it itself keeps what it says.
    pub fn the_items(&self) -> Vec<CompletionItem> {
        match self.item_defaults.as_ref() {
            Some(defaults) => self
                .items
                .iter()
                .map(|item| item.with_the_defaults(defaults))
                .collect(),
            None => self.items.clone(),
        }
    }
}

/// The kinds of token the server paints, and the ways it marks them.
///
/// The server says this in its answer to the handshake. The numbers of the
/// tokens mean nothing without it: they say which kind of token a token is
/// by counting from the start of the list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticTokensLegend {
    /// The kinds of token the server paints.
    #[serde(default)]
    pub token_types: Vec<String>,
    /// The ways the server marks its tokens.
    #[serde(default)]
    pub token_modifiers: Vec<String>,
}

/// Reads the legend of the semantic tokens the server offers.
///
/// The protocol has two ways of saying it: `true` — the server paints
/// tokens and says nothing about them — or an object that holds the legend
/// together with the other things the server wants to be told. Only the
/// second one says what the numbers of the tokens mean, so only the second
/// one is of use here.
pub fn read_semantic_tokens_legend(value: &serde_json::Value) -> Option<SemanticTokensLegend> {
    let legend = value.get("legend")?;
    Some(SemanticTokensLegend {
        token_types: read_names(legend.get("tokenTypes")),
        token_modifiers: read_names(legend.get("tokenModifiers")),
    })
}

/// Reads a list of names out of the answer of the server.
///
/// A list that is not there is an empty list: a server that says nothing
/// about its kinds has none to say.
fn read_names(value: Option<&serde_json::Value>) -> Vec<String> {
    value
        .and_then(|value| value.as_array())
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The tokens of a document.
///
/// The tokens are a list of numbers, five for each token: how far down the
/// document it is from the token before it, how far right it is, how long
/// it is, which kind of token it is and which marks it has.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SemanticTokens {
    /// The numbers of the tokens.
    pub data: Vec<u32>,
}

impl<'de> Deserialize<'de> for SemanticTokens {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        read_semantic_tokens(value).map_err(serde::de::Error::custom)
    }
}

/// Reads the tokens of a document.
///
/// The answer is a list of numbers. An answer that is not a list of numbers
/// is an error and not an empty list: a file without tokens and an answer
/// that could not be read are two different things.
pub fn read_semantic_tokens(value: serde_json::Value) -> Result<SemanticTokens, String> {
    let Some(object) = value.as_object() else {
        return Err("the server answered with semantic tokens that could not be read".to_owned());
    };
    let Some(data) = object.get("data") else {
        return Err("the server answered with semantic tokens that have no data".to_owned());
    };
    let Some(entries) = data.as_array() else {
        return Err("the semantic tokens of the server are not a list of numbers".to_owned());
    };
    let mut numbers = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(number) = entry.as_u64() else {
            return Err("the semantic tokens of the server are not a list of numbers".to_owned());
        };
        let Ok(number) = u32::try_from(number) else {
            return Err("a semantic token of the server does not fit in a number".to_owned());
        };
        numbers.push(number);
    }
    Ok(SemanticTokens { data: numbers })
}

/// The answer of a signature help request.
///
/// It says what the call around the caret looks like: which signatures the
/// server offers, which one of them is being written, and which of its
/// arguments the caret is in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SignatureHelp {
    /// The signatures the server offers.
    pub signatures: Vec<SignatureInformation>,
    /// The signature that is being written.
    #[serde(rename = "activeSignature")]
    pub active_signature: Option<u32>,
    /// The argument of that signature the caret is in.
    #[serde(rename = "activeParameter")]
    pub active_parameter: Option<u32>,
}

/// One signature the server offers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SignatureInformation {
    /// The text of the signature, the way it is written in the code.
    pub label: String,
    /// What the signature means, in plain text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub documentation: Option<String>,
    /// The arguments of the signature.
    pub parameters: Vec<ParameterInformation>,
}

/// One argument of a signature.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ParameterInformation {
    /// The text of the argument, the way it is written in the signature.
    pub label: String,
    /// What the argument means, in plain text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub documentation: Option<String>,
}

impl<'de> Deserialize<'de> for SignatureHelp {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        read_signature_help(value).map_err(serde::de::Error::custom)
    }
}

impl<'de> Deserialize<'de> for SignatureInformation {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        read_signature_information(&value).map_err(serde::de::Error::custom)
    }
}

impl<'de> Deserialize<'de> for ParameterInformation {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        read_parameter_information(&value, "").map_err(serde::de::Error::custom)
    }
}

/// Reads the signature help of the server.
///
/// The answer says which signatures the server offers and which one of them
/// is being written. An answer that is not an object at all is an error:
/// the caller asked about a call and got something else.
pub fn read_signature_help(value: serde_json::Value) -> Result<SignatureHelp, String> {
    if value.is_null() {
        // The server says there is no call around the caret: that is an
        // answer, and not a failure.
        return Ok(SignatureHelp::default());
    }
    let Some(object) = value.as_object() else {
        return Err("the server answered with signature help that could not be read".to_owned());
    };
    let mut signatures = Vec::new();
    match object.get("signatures") {
        Some(serde_json::Value::Array(entries)) => {
            for entry in entries {
                signatures.push(read_signature_information(entry)?);
            }
        }
        Some(serde_json::Value::Null) | None => {}
        Some(_) => return Err("the signatures of the server are not a list".to_owned()),
    }
    Ok(SignatureHelp {
        signatures,
        active_signature: read_index(object.get("activeSignature")),
        active_parameter: read_index(object.get("activeParameter")),
    })
}

/// Reads one signature the server offers.
fn read_signature_information(value: &serde_json::Value) -> Result<SignatureInformation, String> {
    let Some(object) = value.as_object() else {
        return Err("the server answered with a signature that could not be read".to_owned());
    };
    let Some(label) = object.get("label").and_then(|label| label.as_str()) else {
        return Err("the server answered with a signature that has no label".to_owned());
    };
    let mut parameters = Vec::new();
    match object.get("parameters") {
        Some(serde_json::Value::Array(entries)) => {
            for entry in entries {
                parameters.push(read_parameter_information(entry, label)?);
            }
        }
        Some(serde_json::Value::Null) | None => {}
        Some(_) => return Err("the parameters of a signature are not a list".to_owned()),
    }
    Ok(SignatureInformation {
        label: label.to_owned(),
        documentation: read_documentation(object.get("documentation")),
        parameters,
    })
}

/// Reads one argument of a signature.
///
/// The protocol says the label of an argument in two ways: as the text of
/// the argument, or as the two places of the label of the signature that
/// the argument is written in. The second way is turned into the text of
/// the argument; when the places cannot be found, the numbers themselves
/// are kept, so that nothing is lost.
fn read_parameter_information(
    value: &serde_json::Value,
    signature: &str,
) -> Result<ParameterInformation, String> {
    let Some(object) = value.as_object() else {
        return Err("the server answered with a parameter that could not be read".to_owned());
    };
    Ok(ParameterInformation {
        label: read_parameter_label(object.get("label"), signature),
        documentation: read_documentation(object.get("documentation")),
    })
}

/// Reads the label of an argument.
fn read_parameter_label(value: Option<&serde_json::Value>, signature: &str) -> String {
    let Some(value) = value else {
        return String::new();
    };
    if let Some(text) = value.as_str() {
        return text.to_owned();
    }
    let Some(entries) = value.as_array() else {
        return value.to_string();
    };
    if entries.len() == 2
        && let (Some(start), Some(end)) = (entries[0].as_u64(), entries[1].as_u64())
    {
        return match slice_utf16(signature, start as u32, end as u32) {
            Some(text) => text.to_owned(),
            None => format!("({start}..{end})"),
        };
    }
    value.to_string()
}

/// Cuts a piece out of the label of a signature.
///
/// The places are counted in UTF-16 code units, the way the protocol
/// counts. A place that is not on the edge of a character is not a place
/// in the text, and nothing is cut out.
fn slice_utf16(text: &str, start: u32, end: u32) -> Option<&str> {
    if end < start {
        return None;
    }
    let start = byte_of_utf16(text, start)?;
    let end = byte_of_utf16(text, end)?;
    text.get(start..end)
}

/// The byte offset of a place that is counted in UTF-16 code units.
fn byte_of_utf16(text: &str, offset: u32) -> Option<usize> {
    let mut units = 0u32;
    for (index, character) in text.char_indices() {
        if units == offset {
            return Some(index);
        }
        units += character.len_utf16() as u32;
        if units > offset {
            // The place is in the middle of a character, and a character
            // cannot be cut in half.
            return None;
        }
    }
    if units == offset {
        return Some(text.len());
    }
    None
}

/// Reads the documentation of a signature or of an argument.
///
/// The protocol has three ways of saying it: a plain text, an object that
/// holds the text and says how it is written, and a list of those. All
/// three are read as plain text. Documentation that cannot be read is not
/// an error: a signature without documentation is still a signature.
fn read_documentation(value: Option<&serde_json::Value>) -> Option<String> {
    let value = value?;
    match value {
        serde_json::Value::String(text) => Some(text.clone()),
        serde_json::Value::Object(object) => object
            .get("value")
            .and_then(|value| value.as_str())
            .map(str::to_owned),
        serde_json::Value::Array(entries) => {
            let parts: Vec<String> = entries
                .iter()
                .filter_map(|entry| read_documentation(Some(entry)))
                .collect();
            (!parts.is_empty()).then(|| parts.join("\n"))
        }
        _ => None,
    }
}

/// Reads the number that says which one of something is meant.
fn read_index(value: Option<&serde_json::Value>) -> Option<u32> {
    value
        .and_then(|value| value.as_u64())
        .and_then(|number| u32::try_from(number).ok())
}

/// A lens above the code: a thing the server offers to do with the code
/// under it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CodeLens {
    /// The code the lens is about.
    pub range: Range,
    /// The command that runs the lens, when the lens has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<Command>,
}

/// A command the server wants the editor to run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Command {
    /// The title of the command, as it is shown to the user.
    pub title: String,
    /// The name of the command.
    pub command: String,
    /// The arguments of the command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Vec<serde_json::Value>>,
}

impl<'de> Deserialize<'de> for CodeLens {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        read_code_lens(&value).map_err(serde::de::Error::custom)
    }
}

impl<'de> Deserialize<'de> for Command {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        read_lens_command(&value).map_err(serde::de::Error::custom)
    }
}

/// Reads the lenses of a document.
///
/// The answer is a list of lenses. A server that has none to offer answers
/// with nothing at all, and that is an answer and not a failure.
pub fn read_code_lenses(value: serde_json::Value) -> Result<Vec<CodeLens>, String> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    let Some(entries) = value.as_array() else {
        return Err("the server answered with code lenses that could not be read".to_owned());
    };
    let mut lenses = Vec::with_capacity(entries.len());
    for entry in entries {
        lenses.push(read_code_lens(entry)?);
    }
    Ok(lenses)
}

/// The answer of a request that asks for places is a list of places.
///
/// A server that has nothing to say answers with nothing at all, and that is
/// an answer and not a failure. A server that has exactly one place may
/// answer with that place alone instead of a list of one.
pub fn read_locations(value: serde_json::Value) -> Result<Vec<Location>, String> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    if let Some(entries) = value.as_array() {
        let mut places = Vec::with_capacity(entries.len());
        for entry in entries {
            places.push(read_location(entry)?);
        }
        return Ok(places);
    }
    Ok(vec![read_location(&value)?])
}

/// Reads one place.
fn read_location(value: &serde_json::Value) -> Result<Location, String> {
    let Some(object) = value.as_object() else {
        return Err("the server answered with a place that could not be read".to_owned());
    };
    // A link points at a thing with two ranges: the whole of it and the name
    // of it. The name is the place a person wants to land on.
    if let Some(uri) = object.get("targetUri").and_then(|uri| uri.as_str()) {
        let Some(range) = object
            .get("targetSelectionRange")
            .or_else(|| object.get("targetRange"))
        else {
            return Err("the server answered with a link that has no place".to_owned());
        };
        let range: Range = serde_json::from_value(range.clone()).map_err(|error| {
            format!("the server answered with a link that has no place: {error}")
        })?;
        return Ok(Location {
            uri: uri.to_owned(),
            range,
        });
    }
    let Some(uri) = object.get("uri").and_then(|uri| uri.as_str()) else {
        return Err("the server answered with a place that has no file".to_owned());
    };
    let Some(range) = object.get("range") else {
        return Err("the server answered with a place that has no range".to_owned());
    };
    let range: Range = serde_json::from_value(range.clone())
        .map_err(|error| format!("the server answered with a place that has no range: {error}"))?;
    Ok(Location {
        uri: uri.to_owned(),
        range,
    })
}

/// The answer of a request that asks for the symbols of a document.
///
/// The symbols are a tree: a class has the methods it has.
pub fn read_document_symbols(value: serde_json::Value) -> Result<Vec<DocumentSymbol>, String> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    let Some(entries) = value.as_array() else {
        return Err("the server answered with symbols that could not be read".to_owned());
    };
    let mut symbols = Vec::with_capacity(entries.len());
    for entry in entries {
        symbols.push(read_document_symbol(entry)?);
    }
    Ok(symbols)
}

/// Reads one symbol of a document.
///
/// A server may answer with the flat shape instead of the tree: the place of
/// the symbol is then the place of its name, and it has no children.
fn read_document_symbol(value: &serde_json::Value) -> Result<DocumentSymbol, String> {
    let Some(object) = value.as_object() else {
        return Err("the server answered with a symbol that could not be read".to_owned());
    };
    if let Some(location) = object.get("location") {
        let location: Location = serde_json::from_value(location.clone()).map_err(|error| {
            format!("the server answered with a symbol that has no place: {error}")
        })?;
        let name = object
            .get("name")
            .and_then(|name| name.as_str())
            .unwrap_or_default()
            .to_owned();
        let kind = object
            .get("kind")
            .and_then(|kind| kind.as_u64())
            .unwrap_or_default();
        return Ok(DocumentSymbol {
            name,
            detail: None,
            kind: SymbolKind::from(kind as u8),
            range: location.range,
            selection_range: location.range,
            children: Vec::new(),
        });
    }
    serde_json::from_value(value.clone()).map_err(|error| {
        format!("the server answered with a symbol that could not be read: {error}")
    })
}

/// The answer of a request that asks for the symbols of the workspace.
pub fn read_workspace_symbols(value: serde_json::Value) -> Result<Vec<SymbolInformation>, String> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    let Some(entries) = value.as_array() else {
        return Err("the server answered with symbols that could not be read".to_owned());
    };
    let mut symbols = Vec::with_capacity(entries.len());
    for entry in entries {
        symbols.push(serde_json::from_value(entry.clone()).map_err(|error| {
            format!("the server answered with a symbol that could not be read: {error}")
        })?);
    }
    Ok(symbols)
}

/// Reads the links of a document.
pub fn read_document_links(value: serde_json::Value) -> Result<Vec<DocumentLink>, String> {
    let Some(entries) = as_a_list_or_nothing(&value, "links")? else {
        return Ok(Vec::new());
    };
    let mut links = Vec::with_capacity(entries.len());
    for entry in entries {
        let link: DocumentLink = serde_json::from_value(entry).map_err(|error| {
            format!("the server answered with a link that could not be read: {error}")
        })?;
        links.push(link);
    }
    Ok(links)
}

/// Reads the parts of a document that can be folded.
pub fn read_folding_ranges(value: serde_json::Value) -> Result<Vec<FoldingRange>, String> {
    let Some(entries) = as_a_list_or_nothing(&value, "folding ranges")? else {
        return Ok(Vec::new());
    };
    let mut ranges = Vec::with_capacity(entries.len());
    for entry in entries {
        let range: FoldingRange = serde_json::from_value(entry).map_err(|error| {
            format!("the server answered with a folding range that could not be read: {error}")
        })?;
        // A range that ends before it starts says nothing: the editor cannot
        // fold a part that runs backwards.
        if range.end_line < range.start_line {
            continue;
        }
        ranges.push(range);
    }
    Ok(ranges)
}

/// Reads the chains of parts the places of a document are in.
pub fn read_selection_ranges(value: serde_json::Value) -> Result<Vec<SelectionRange>, String> {
    let Some(entries) = as_a_list_or_nothing(&value, "selection ranges")? else {
        return Ok(Vec::new());
    };
    let mut ranges = Vec::with_capacity(entries.len());
    for entry in entries {
        let range: SelectionRange = serde_json::from_value(entry).map_err(|error| {
            format!("the server answered with a selection range that could not be read: {error}")
        })?;
        ranges.push(range);
    }
    Ok(ranges)
}

/// Reads the colours a document paints with.
pub fn read_color_information(value: serde_json::Value) -> Result<Vec<ColorInformation>, String> {
    let Some(entries) = as_a_list_or_nothing(&value, "colours")? else {
        return Ok(Vec::new());
    };
    let mut colours = Vec::with_capacity(entries.len());
    for entry in entries {
        let colour: ColorInformation = serde_json::from_value(entry).map_err(|error| {
            format!("the server answered with a colour that could not be read: {error}")
        })?;
        colours.push(colour);
    }
    Ok(colours)
}

/// The list a server answered with, or nothing when it said nothing.
///
/// `null` is how a server says that it has nothing to say; anything that is
/// not a list is an answer that cannot be used, and the reason says what was
/// being read.
fn as_a_list_or_nothing(
    value: &serde_json::Value,
    what: &str,
) -> Result<Option<Vec<serde_json::Value>>, String> {
    if value.is_null() {
        return Ok(None);
    }
    match value.as_array() {
        Some(entries) => Ok(Some(entries.clone())),
        None => Err(format!(
            "the server answered with {what} that could not be read"
        )),
    }
}

/// Reads the places of a document that hold the same word.
pub fn read_document_highlights(
    value: serde_json::Value,
) -> Result<Vec<DocumentHighlight>, String> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    let Some(entries) = value.as_array() else {
        return Err("the server answered with places that could not be read".to_owned());
    };
    let mut highlights = Vec::with_capacity(entries.len());
    for entry in entries {
        let highlight: DocumentHighlight =
            serde_json::from_value(entry.clone()).map_err(|error| {
                format!("the server answered with places that could not be read: {error}")
            })?;
        highlights.push(highlight);
    }
    Ok(highlights)
}

/// Reads one lens.
fn read_code_lens(value: &serde_json::Value) -> Result<CodeLens, String> {
    let Some(object) = value.as_object() else {
        return Err("the server answered with a code lens that could not be read".to_owned());
    };
    let Some(range) = object.get("range") else {
        return Err("the server answered with a code lens that has no range".to_owned());
    };
    let range: Range = serde_json::from_value(range.clone())
        .map_err(|error| format!("the range of a code lens could not be read: {error}"))?;
    let command = match object.get("command") {
        Some(serde_json::Value::Null) | None => None,
        Some(command) => Some(read_lens_command(command)?),
    };
    Ok(CodeLens { range, command })
}

/// Reads the command of a lens.
fn read_lens_command(value: &serde_json::Value) -> Result<Command, String> {
    let Some(object) = value.as_object() else {
        return Err("the command of a code lens could not be read".to_owned());
    };
    let Some(command) = object.get("command").and_then(|command| command.as_str()) else {
        return Err("the command of a code lens has no name".to_owned());
    };
    let arguments = match object.get("arguments") {
        Some(serde_json::Value::Array(entries)) => Some(entries.clone()),
        Some(serde_json::Value::Null) | None => None,
        Some(_) => return Err("the arguments of a command are not a list".to_owned()),
    };
    Ok(Command {
        title: object
            .get("title")
            .and_then(|title| title.as_str())
            .unwrap_or_default()
            .to_owned(),
        command: command.to_owned(),
        arguments,
    })
}

/// The characters the server wants to hear about when a character is typed.
///
/// The server says which ones they are. The editor does not guess: a wrong
/// guess changes the text of the document for nothing, and the server is the
/// only one that knows what it wants to do with a character.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnTypeFormattingOptions {
    /// The first character the server wants to hear about.
    #[serde(default, rename = "firstTriggerCharacter")]
    pub first_trigger_character: Option<String>,
    /// The other characters the server wants to hear about.
    #[serde(default, rename = "moreTriggerCharacter")]
    pub more_trigger_characters: Vec<String>,
}

impl OnTypeFormattingOptions {
    /// Every character the server wants to hear about.
    pub fn triggers(&self) -> Vec<String> {
        let mut all = Vec::new();
        if let Some(first) = self.first_trigger_character.as_ref() {
            all.push(first.clone());
        }
        all.extend(self.more_trigger_characters.iter().cloned());
        all
    }
}

/// What the server says about renaming.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameProviderOptions {
    /// Whether the server can say whether a place can be renamed.
    #[serde(default, rename = "prepareProvider")]
    pub prepare_provider: Option<bool>,
}

/// What the server says about renaming.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerCapabilities {
    #[serde(default, rename = "inlayHintProvider")]
    pub inlay_hint_provider: Option<serde_json::Value>,
    /// Whether the server can complete code.
    #[serde(default, rename = "completionProvider")]
    pub completion_provider: Option<serde_json::Value>,
    /// What the server says about the things it offers to do about a place.
    #[serde(default, rename = "codeActionProvider")]
    pub code_action_provider: Option<serde_json::Value>,
    /// How the server wants to be told about changes to a document.
    #[serde(
        default,
        rename = "textDocumentSync",
        deserialize_with = "read_sync_kind"
    )]
    pub text_document_sync: TextDocumentSyncKind,
    /// The characters the server wants to hear about when a character is typed.
    #[serde(default, rename = "documentOnTypeFormattingProvider")]
    pub document_on_type_formatting_provider: Option<OnTypeFormattingOptions>,
    /// What the server says about renaming.
    #[serde(
        default,
        rename = "renameProvider",
        deserialize_with = "read_rename_provider"
    )]
    pub rename_provider: Option<RenameProviderOptions>,
    /// What the server says about the tokens it paints.
    #[serde(default, rename = "semanticTokensProvider")]
    pub semantic_tokens_provider: Option<serde_json::Value>,
    /// What the server says about the help it gives about a call.
    #[serde(default, rename = "signatureHelpProvider")]
    pub signature_help_provider: Option<serde_json::Value>,
    /// What the server says about the lenses it offers.
    #[serde(default, rename = "codeLensProvider")]
    pub code_lens_provider: Option<serde_json::Value>,
    /// What the server says about the symbols of a document.
    #[serde(default, rename = "documentSymbolProvider")]
    pub document_symbol_provider: Option<serde_json::Value>,
    /// What the server says about the symbols of the workspace.
    #[serde(default, rename = "workspaceSymbolProvider")]
    pub workspace_symbol_provider: Option<serde_json::Value>,
    /// What the server says about where a thing is defined.
    #[serde(default, rename = "definitionProvider")]
    pub definition_provider: Option<serde_json::Value>,
    /// What the server says about where the type of a thing is defined.
    #[serde(default, rename = "typeDefinitionProvider")]
    pub type_definition_provider: Option<serde_json::Value>,
    /// What the server says about where a thing is implemented.
    #[serde(default, rename = "implementationProvider")]
    pub implementation_provider: Option<serde_json::Value>,
    /// What the server says about where a thing is used.
    #[serde(default, rename = "referencesProvider")]
    pub references_provider: Option<serde_json::Value>,
    /// What the server says about the places in a document that are the same
    /// word.
    #[serde(default, rename = "documentHighlightProvider")]
    pub document_highlight_provider: Option<serde_json::Value>,
    /// Whether the server formats a whole document.
    #[serde(default, rename = "documentFormattingProvider")]
    pub document_formatting_provider: Option<serde_json::Value>,
    /// Whether the server points at the places a document links to.
    #[serde(default, rename = "documentLinkProvider")]
    pub document_link_provider: Option<serde_json::Value>,
    /// Whether the server says which parts of a document can be folded.
    #[serde(default, rename = "foldingRangeProvider")]
    pub folding_range_provider: Option<serde_json::Value>,
    /// Whether the server says which part of a document the caret is in.
    #[serde(default, rename = "selectionRangeProvider")]
    pub selection_range_provider: Option<serde_json::Value>,
    /// Whether the server says which colours a document paints with.
    #[serde(default, rename = "colorProvider")]
    pub color_provider: Option<serde_json::Value>,
}

impl ServerCapabilities {
    /// Whether the server can list the symbols of a document.
    pub fn supports_document_symbols(&self) -> bool {
        self.document_symbol_provider.is_some()
    }

    /// Whether the server can look for symbols in the workspace.
    pub fn supports_workspace_symbols(&self) -> bool {
        self.workspace_symbol_provider.is_some()
    }

    /// Whether the server can say where a thing is defined.
    pub fn supports_definitions(&self) -> bool {
        self.definition_provider.is_some()
    }

    /// Whether the server can say where the type of a thing is defined.
    pub fn supports_type_definitions(&self) -> bool {
        self.type_definition_provider.is_some()
    }

    /// Whether the server can say where a thing is implemented.
    pub fn supports_implementations(&self) -> bool {
        self.implementation_provider.is_some()
    }

    /// Whether the server can say where a thing is used.
    pub fn supports_references(&self) -> bool {
        self.references_provider.is_some()
    }

    /// Whether the server can say which places of a document hold the same
    /// word.
    pub fn supports_document_highlights(&self) -> bool {
        self.document_highlight_provider.is_some()
    }

    /// Whether the server formats a whole document.
    ///
    /// The server may say it with `true` or with an object of options; both
    /// mean that it does the work.
    pub fn supports_document_formatting(&self) -> bool {
        says_yes(self.document_formatting_provider.as_ref())
    }

    /// Whether the server points at the places a document links to.
    pub fn supports_document_links(&self) -> bool {
        says_yes(self.document_link_provider.as_ref())
    }

    /// Whether the server says which parts of a document can be folded.
    pub fn supports_folding_ranges(&self) -> bool {
        says_yes(self.folding_range_provider.as_ref())
    }

    /// Whether the server says which part of a document the caret is in.
    pub fn supports_selection_ranges(&self) -> bool {
        says_yes(self.selection_range_provider.as_ref())
    }

    /// Whether the server says which colours a document paints with.
    pub fn supports_colors(&self) -> bool {
        says_yes(self.color_provider.as_ref())
    }

    /// The legend of the semantic tokens the server paints with.
    ///
    /// A server that paints tokens says so in one of two ways: `true` —
    /// and nothing about what its numbers mean — or an object with a
    /// legend. Only the legend can be used: without it the numbers of the
    /// tokens cannot be read.
    pub fn semantic_tokens_legend(&self) -> Option<SemanticTokensLegend> {
        self.semantic_tokens_provider
            .as_ref()
            .and_then(read_semantic_tokens_legend)
    }

    /// Whether the server can say what a call looks like.
    pub fn supports_signature_help(&self) -> bool {
        says_yes(self.signature_help_provider.as_ref())
    }

    /// Whether the server offers lenses above the code.
    pub fn supports_code_lens(&self) -> bool {
        says_yes(self.code_lens_provider.as_ref())
    }

    /// Whether the server can say more about an item of a completion list.
    ///
    /// The server says it in the options of the completions it offers:
    /// `resolveProvider` says that the whole text about an item comes when
    /// the item is looked at.
    pub fn supports_completion_resolve(&self) -> bool {
        self.completion_provider
            .as_ref()
            .and_then(|provider| provider.get("resolveProvider"))
            .and_then(|resolve| resolve.as_bool())
            .unwrap_or(false)
    }

    /// Whether the server can say more about a thing it offers to do.
    ///
    /// The server says it in the options of the things it offers:
    /// `resolveProvider` says that the whole thing comes when the person
    /// picks it.
    pub fn supports_code_action_resolve(&self) -> bool {
        self.code_action_provider
            .as_ref()
            .and_then(|provider| provider.get("resolveProvider"))
            .and_then(|resolve| resolve.as_bool())
            .unwrap_or(false)
    }

    /// The characters that make the server offer its completions.
    ///
    /// The server says which characters it wants to hear about: a server of
    /// Rust wants to hear about `.` and `:` and about the letters. The editor
    /// asks the server as soon as one of those characters is typed.
    pub fn completion_trigger_characters(&self) -> Vec<String> {
        self.completion_provider
            .as_ref()
            .and_then(|provider| provider.get("triggerCharacters"))
            .and_then(|characters| characters.as_array())
            .map(|characters| {
                characters
                    .iter()
                    .filter_map(|character| character.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Whether the server says that it can do a thing.
///
/// The protocol says a thing in two ways: `true` — the server can do it,
/// and nothing else — or an object that holds the options together. Both
/// say the same thing, and a server that says nothing cannot do it.
fn says_yes(value: Option<&serde_json::Value>) -> bool {
    matches!(
        value,
        Some(serde_json::Value::Bool(true)) | Some(serde_json::Value::Object(_))
    )
}

/// Reads what the server says about renaming.
///
/// The protocol has two ways of saying it: `true` — the server renames, and
/// nothing else — or an object that holds the options together. A server
/// that says only `true` cannot be asked whether a place can be renamed.
fn read_rename_provider<'de, D>(deserializer: D) -> Result<Option<RenameProviderOptions>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value {
        serde_json::Value::Bool(_) => Some(RenameProviderOptions::default()),
        serde_json::Value::Object(fields) => {
            serde_json::from_value(serde_json::Value::Object(fields)).ok()
        }
        _ => None,
    })
}

/// Reads the answer of a `prepareRename` request.
///
/// The protocol has three ways of saying it: a range, a range with the name
/// to put in the box, or **nothing at all** — which means the place cannot be
/// renamed. The range is what the editor wants; the name is a nicety.
pub fn read_prepare_rename(value: serde_json::Value) -> Option<Range> {
    match value {
        serde_json::Value::Null => None,
        serde_json::Value::Object(fields) => {
            if let Some(range) = fields.get("range") {
                return serde_json::from_value(range.clone()).ok();
            }
            serde_json::from_value(serde_json::Value::Object(fields)).ok()
        }
        _ => None,
    }
}

/// The answer to the `initialize` request.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InitializeResult {
    #[serde(default)]
    pub capabilities: ServerCapabilities,
}

/// Reads how the server wants to be told about changes.
///
/// The capability is either the kind itself or an object that holds it
/// together with the other things the server wants to be told.
fn read_sync_kind<'de, D>(deserializer: D) -> Result<TextDocumentSyncKind, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    let kind = match &value {
        serde_json::Value::Number(number) => number.as_i64(),
        serde_json::Value::Object(fields) => {
            fields.get("change").and_then(|change| change.as_i64())
        }
        _ => None,
    };
    Ok(match kind {
        Some(1) => TextDocumentSyncKind::Full,
        Some(2) => TextDocumentSyncKind::Incremental,
        _ => TextDocumentSyncKind::None,
    })
}

/// The path of a file, as the protocol writes it.
///
/// The protocol uses a `file://` URI: on Windows the drive letter follows the
/// host name (`file:///C:/Users/...`), and the characters that are not allowed
/// in a URI are written as `%XX`.
pub fn file_uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut uri = String::from("file://");
    if !text.starts_with('/') {
        // A drive letter: the path is absolute, but it does not start with a
        // slash, and the URI needs one.
        uri.push('/');
    }
    uri.push_str(&encode_uri(&text));
    uri
}

/// The path of the file a `file://` URI stands for.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // The host is empty for a local file; a host that is not empty is a
    // remote file, which the editor does not open.
    if !rest.starts_with('/') {
        return None;
    }
    // The characters are written out first: a server may write the colon of
    // a drive letter as %3A, and the text is a drive letter only once it is
    // written out. A server that says the file in its own spelling would
    // otherwise be talking about a file the editor does not know.
    let rest = write_the_escapes_out(rest)?;
    // The path begins with the root: `file:///work/main.rs` is the path
    // `/work/main.rs`. A Windows path begins with a drive letter, which the
    // URI writes after the root slash: `file:///C:/code`. That slash is not
    // part of the path.
    let rest = match rest.strip_prefix('/') {
        Some(rest) if is_drive_letter(rest) => rest.to_owned(),
        _ => rest,
    };
    Some(PathBuf::from(rest))
}

/// The characters of a URI that are written as `%XX`, written out.
fn write_the_escapes_out(text: &str) -> Option<String> {
    let mut bytes: Vec<u8> = Vec::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '%' {
            let hex: String = chars.by_ref().take(2).collect();
            if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                bytes.push(byte);
                continue;
            }
            // Not an escape after all: the percent sign belongs to the path.
            bytes.push(b'%');
            bytes.extend(hex.as_bytes());
            continue;
        }
        let mut encoded = [0u8; 4];
        bytes.extend(character.encode_utf8(&mut encoded).as_bytes());
    }
    String::from_utf8(bytes).ok()
}

/// Whether the text begins with a drive letter, like `C:`.
fn is_drive_letter(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Writes the characters that a URI does not allow as `%XX`.
fn encode_uri(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            // A colon is allowed in a path: it is what a Windows drive
            // letter is made of.
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                encoded.push(byte as char);
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_links_of_a_document_are_read() {
        let links = read_document_links(serde_json::json!([
            { "range": { "start": { "line": 0, "character": 4 }, "end": { "line": 0, "character": 9 } },
              "target": "https://example.org" },
            { "range": { "start": { "line": 1, "character": 0 }, "end": { "line": 1, "character": 3 } } }
        ]))
        .expect("the links are read");
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].target.as_deref(), Some("https://example.org"));
        assert!(links[1].target.is_none(), "a link may be resolved later");
    }

    #[test]
    fn a_server_that_says_nothing_about_links_says_nothing() {
        assert_eq!(
            read_document_links(serde_json::Value::Null).expect("nothing is not an error"),
            Vec::new()
        );
        assert!(read_document_links(serde_json::json!("nope")).is_err());
    }

    #[test]
    fn the_folding_ranges_of_a_document_are_read() {
        let ranges = read_folding_ranges(serde_json::json!([
            { "startLine": 0, "endLine": 4, "kind": "region" },
            { "startLine": 5, "endLine": 2 }
        ]))
        .expect("the ranges are read");
        assert_eq!(ranges.len(), 1, "a range that runs backwards says nothing");
        assert_eq!(ranges[0].start_line, 0);
        assert_eq!(ranges[0].end_line, 4);
        assert_eq!(ranges[0].kind.as_deref(), Some("region"));
    }

    #[test]
    fn the_parts_a_place_is_in_are_a_chain() {
        let ranges = read_selection_ranges(serde_json::json!([
            { "range": { "start": { "line": 3, "character": 0 }, "end": { "line": 3, "character": 4 } },
              "parent": { "range": { "start": { "line": 2, "character": 0 }, "end": { "line": 4, "character": 0 } },
                "parent": { "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 9, "character": 0 } } } } }
        ]))
        .expect("the ranges are read");
        let chain = ranges[0].chain();
        assert_eq!(chain.len(), 3);
        assert_eq!(chain[0].start.line, 3, "the smallest part comes first");
        assert_eq!(chain[2].end.line, 9, "the largest part comes last");
    }

    #[test]
    fn the_colours_of_a_document_are_read() {
        let colours = read_color_information(serde_json::json!([
            { "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 7 } },
              "color": { "red": 1.0, "green": 0.5, "blue": 0.0 } }
        ]))
        .expect("the colours are read");
        assert_eq!(colours.len(), 1);
        assert_eq!(colours[0].color.channels(), (255, 128, 0, 255));
    }

    #[test]
    fn a_capability_that_says_yes_is_a_capability() {
        let capabilities: ServerCapabilities = serde_json::from_str(
            r#"{"documentFormattingProvider":true,
                "documentLinkProvider":{"resolveProvider":true},
                "foldingRangeProvider":true,
                "selectionRangeProvider":{},
                "colorProvider":false}"#,
        )
        .expect("the capabilities are read");
        assert!(capabilities.supports_document_formatting());
        assert!(capabilities.supports_document_links());
        assert!(capabilities.supports_folding_ranges());
        assert!(capabilities.supports_selection_ranges());
        assert!(
            !capabilities.supports_colors(),
            "a server that says no does not do it"
        );
    }

    #[test]
    fn a_path_becomes_a_uri() {
        assert_eq!(
            file_uri(Path::new("C:/Users/ferris/main.rs")),
            "file:///C:/Users/ferris/main.rs"
        );
    }

    #[test]
    fn a_uri_becomes_a_path() {
        assert_eq!(
            uri_to_path("file:///C:/Users/ferris/main.rs"),
            Some(PathBuf::from("C:/Users/ferris/main.rs"))
        );
    }

    #[test]
    fn a_uri_with_an_escaped_drive_letter_becomes_a_path() {
        // A server says a Windows path in the spelling of the web: the
        // drive letter is small and its colon is written as %3A. The file is
        // the same file, and the editor has to know it.
        assert_eq!(
            uri_to_path("file:///c%3A/Users/ferris/main.rs"),
            Some(PathBuf::from("c:/Users/ferris/main.rs"))
        );
    }

    #[test]
    fn a_uri_with_spaces_becomes_a_path_with_spaces() {
        assert_eq!(
            uri_to_path("file:///C:/my%20code/main.rs"),
            Some(PathBuf::from("C:/my code/main.rs"))
        );
    }

    #[test]
    fn a_path_with_spaces_becomes_a_uri_with_escapes() {
        assert_eq!(
            file_uri(Path::new("C:/my code/main.rs")),
            "file:///C:/my%20code/main.rs"
        );
    }

    #[test]
    fn a_uri_that_is_not_a_file_is_refused() {
        assert_eq!(uri_to_path("https://example.com/main.rs"), None);
    }

    #[test]
    fn the_sync_kind_is_read_from_the_answer_of_the_server() {
        // The server may say the kind itself or hold it in an object with
        // the other things it wants to be told.
        let plain: InitializeResult =
            serde_json::from_str(r#"{"capabilities":{"textDocumentSync":2}}"#).unwrap();
        assert_eq!(
            plain.capabilities.text_document_sync,
            TextDocumentSyncKind::Incremental
        );

        let full: InitializeResult =
            serde_json::from_str(r#"{"capabilities":{"textDocumentSync":1}}"#).unwrap();
        assert_eq!(
            full.capabilities.text_document_sync,
            TextDocumentSyncKind::Full
        );

        let options: InitializeResult = serde_json::from_str(
            r#"{"capabilities":{"textDocumentSync":{"openClose":true,"change":2}}}"#,
        )
        .unwrap();
        assert_eq!(
            options.capabilities.text_document_sync,
            TextDocumentSyncKind::Incremental
        );

        // A server that says nothing is asked for the whole document.
        let quiet: InitializeResult = serde_json::from_str(r#"{"capabilities":{}}"#).unwrap();
        assert_eq!(
            quiet.capabilities.text_document_sync,
            TextDocumentSyncKind::None
        );
    }

    #[test]
    fn the_characters_the_server_wants_to_hear_about_are_read() {
        let result: InitializeResult = serde_json::from_str(
            r#"{"capabilities":{"documentOnTypeFormattingProvider":{
                "firstTriggerCharacter":"}",
                "moreTriggerCharacter":[";","\n"]
            }}}"#,
        )
        .unwrap();
        let options = result
            .capabilities
            .document_on_type_formatting_provider
            .expect("the server says what it wants to hear about");
        assert_eq!(options.triggers(), vec!["}", ";", "\n"]);
    }

    #[test]
    fn a_server_that_does_not_say_about_characters_has_no_triggers() {
        let result: InitializeResult = serde_json::from_str(r#"{"capabilities":{}}"#).unwrap();
        assert!(
            result
                .capabilities
                .document_on_type_formatting_provider
                .is_none(),
            "there is nothing to listen to"
        );
    }

    #[test]
    fn a_server_that_can_prepare_a_rename_says_so() {
        let result: InitializeResult =
            serde_json::from_str(r#"{"capabilities":{"renameProvider":{"prepareProvider":true}}}"#)
                .unwrap();
        let provider = result
            .capabilities
            .rename_provider
            .expect("the server says what it does about renaming");
        assert_eq!(provider.prepare_provider, Some(true));
    }

    #[test]
    fn a_server_that_only_renames_cannot_prepare() {
        let result: InitializeResult =
            serde_json::from_str(r#"{"capabilities":{"renameProvider":true}}"#).unwrap();
        // The server said it renames, and nothing about preparing: the
        // editor falls back to what it can do by itself.
        assert!(
            result.capabilities.rename_provider.is_none()
                || result
                    .capabilities
                    .rename_provider
                    .as_ref()
                    .and_then(|provider| provider.prepare_provider)
                    .is_none(),
            "there is no preparing"
        );
    }

    #[test]
    fn a_range_is_the_answer_of_a_prepared_rename() {
        let range = read_prepare_rename(serde_json::json!({
            "start": { "line": 3, "character": 5 },
            "end": { "line": 3, "character": 9 },
        }));
        let range = range.expect("there is a range");
        assert_eq!(range.start, Position::new(3, 5));
        assert_eq!(range.end, Position::new(3, 9));
    }

    #[test]
    fn a_range_with_a_name_is_the_answer_of_a_prepared_rename() {
        let range = read_prepare_rename(serde_json::json!({
            "range": {
                "start": { "line": 1, "character": 2 },
                "end": { "line": 1, "character": 6 },
            },
            "placeholder": "name",
        }));
        let range = range.expect("there is a range");
        assert_eq!(range.start, Position::new(1, 2));
        assert_eq!(range.end, Position::new(1, 6));
    }

    #[test]
    fn nothing_means_the_place_cannot_be_renamed() {
        assert!(read_prepare_rename(serde_json::Value::Null).is_none());
        assert!(read_prepare_rename(serde_json::json!({})).is_none());
    }

    #[test]
    fn a_server_that_paints_tokens_says_which_ones() {
        let result: InitializeResult = serde_json::from_str(
            r#"{"capabilities":{"semanticTokensProvider":{"legend":{
                "tokenTypes":["keyword","function"],
                "tokenModifiers":["declaration"]
            },"full":true}}}"#,
        )
        .unwrap();
        let legend = result
            .capabilities
            .semantic_tokens_legend()
            .expect("the server says what it paints");
        assert_eq!(legend.token_types, vec!["keyword", "function"]);
        assert_eq!(legend.token_modifiers, vec!["declaration"]);
    }

    #[test]
    fn a_server_that_paints_tokens_without_a_legend_says_nothing_useful() {
        let result: InitializeResult =
            serde_json::from_str(r#"{"capabilities":{"semanticTokensProvider":true}}"#).unwrap();
        assert!(result.capabilities.semantic_tokens_legend().is_none());
    }

    #[test]
    fn a_server_that_says_nothing_about_tokens_paints_none() {
        let result: InitializeResult = serde_json::from_str(r#"{"capabilities":{}}"#).unwrap();
        assert!(result.capabilities.semantic_tokens_legend().is_none());
    }

    #[test]
    fn a_legend_without_kinds_is_read_as_an_empty_list() {
        let result: InitializeResult =
            serde_json::from_str(r#"{"capabilities":{"semanticTokensProvider":{"legend":{}}}}"#)
                .unwrap();
        let legend = result
            .capabilities
            .semantic_tokens_legend()
            .expect("there is a legend");
        assert!(legend.token_types.is_empty());
        assert!(legend.token_modifiers.is_empty());
    }

    #[test]
    fn the_server_says_whether_it_gives_help_about_a_call() {
        let plain: InitializeResult =
            serde_json::from_str(r#"{"capabilities":{"signatureHelpProvider":true}}"#).unwrap();
        assert!(plain.capabilities.supports_signature_help());

        let options: InitializeResult = serde_json::from_str(
            r#"{"capabilities":{"signatureHelpProvider":{"triggerCharacters":["("]}}}"#,
        )
        .unwrap();
        assert!(options.capabilities.supports_signature_help());

        let quiet: InitializeResult = serde_json::from_str(r#"{"capabilities":{}}"#).unwrap();
        assert!(!quiet.capabilities.supports_signature_help());
    }

    #[test]
    fn the_server_says_whether_it_offers_lenses() {
        let plain: InitializeResult =
            serde_json::from_str(r#"{"capabilities":{"codeLensProvider":true}}"#).unwrap();
        assert!(plain.capabilities.supports_code_lens());

        let options: InitializeResult = serde_json::from_str(
            r#"{"capabilities":{"codeLensProvider":{"resolveProvider":false}}}"#,
        )
        .unwrap();
        assert!(options.capabilities.supports_code_lens());

        let quiet: InitializeResult = serde_json::from_str(r#"{"capabilities":{}}"#).unwrap();
        assert!(!quiet.capabilities.supports_code_lens());
    }

    #[test]
    fn the_numbers_of_the_tokens_are_read() {
        let tokens = read_semantic_tokens(serde_json::json!({
            "data": [0, 0, 2, 0, 0, 0, 3, 4, 1, 1]
        }))
        .expect("the tokens are read");
        assert_eq!(tokens.data, vec![0, 0, 2, 0, 0, 0, 3, 4, 1, 1]);
    }

    #[test]
    fn an_answer_that_is_not_a_list_of_numbers_is_an_error() {
        // A file without tokens and an answer that could not be read are
        // two different things.
        assert!(read_semantic_tokens(serde_json::json!({ "data": "many" })).is_err());
        assert!(read_semantic_tokens(serde_json::json!({ "data": [0, "one"] })).is_err());
        assert!(read_semantic_tokens(serde_json::json!({})).is_err());
        assert!(read_semantic_tokens(serde_json::Value::Null).is_err());
    }

    #[test]
    fn the_documentation_of_a_signature_is_read_in_its_three_shapes() {
        let plain = read_signature_help(serde_json::json!({
            "signatures": [{ "label": "fn main()", "documentation": "The entry point." }]
        }))
        .expect("the help is read");
        assert_eq!(
            plain.signatures[0].documentation.as_deref(),
            Some("The entry point.")
        );

        let markup = read_signature_help(serde_json::json!({
            "signatures": [{
                "label": "fn main()",
                "documentation": { "kind": "markdown", "value": "The entry point." }
            }]
        }))
        .expect("the help is read");
        assert_eq!(
            markup.signatures[0].documentation.as_deref(),
            Some("The entry point.")
        );

        let both = read_signature_help(serde_json::json!({
            "signatures": [{
                "label": "fn main()",
                "documentation": ["The entry point.", { "kind": "markdown", "value": "It starts here." }]
            }]
        }))
        .expect("the help is read");
        assert_eq!(
            both.signatures[0].documentation.as_deref(),
            Some("The entry point.\nIt starts here.")
        );

        // Documentation that cannot be read is not an error.
        let none = read_signature_help(serde_json::json!({
            "signatures": [{ "label": "fn main()", "documentation": 42 }]
        }))
        .expect("the help is read");
        assert!(none.signatures[0].documentation.is_none());
    }

    #[test]
    fn the_label_of_an_argument_is_read_in_its_two_shapes() {
        let help = read_signature_help(serde_json::json!({
            "signatures": [{
                "label": "fn main(a: i32, b: &str)",
                "parameters": [{ "label": "a: i32" }, { "label": [16, 23] }]
            }]
        }))
        .expect("the help is read");
        let parameters = &help.signatures[0].parameters;
        assert_eq!(parameters.len(), 2);
        assert_eq!(parameters[0].label, "a: i32");
        // The second one is the piece of the label that it points at.
        assert_eq!(parameters[1].label, "b: &str");
    }

    #[test]
    fn an_argument_whose_place_cannot_be_found_keeps_its_numbers() {
        let help = read_signature_help(serde_json::json!({
            "signatures": [{
                "label": "fn main()",
                "parameters": [{ "label": [40, 50] }]
            }]
        }))
        .expect("the help is read");
        assert_eq!(help.signatures[0].parameters[0].label, "(40..50)");
    }

    #[test]
    fn a_server_that_says_there_is_no_call_answers_with_nothing() {
        let help = read_signature_help(serde_json::Value::Null).expect("there is no call");
        assert!(help.signatures.is_empty());
        assert!(help.active_signature.is_none());
    }

    #[test]
    fn an_answer_that_is_not_signature_help_is_an_error() {
        assert!(read_signature_help(serde_json::json!([])).is_err());
        assert!(read_signature_help(serde_json::json!({ "signatures": "none" })).is_err());
        assert!(
            read_signature_help(
                serde_json::json!({ "signatures": [{ "documentation": "no label" }] })
            )
            .is_err()
        );
    }

    #[test]
    fn the_command_of_a_lens_is_read() {
        let lenses = read_code_lenses(serde_json::json!([{
            "range": {
                "start": { "line": 0, "character": 0 },
                "end": { "line": 0, "character": 12 }
            },
            "command": {
                "title": "Run the tests",
                "command": "cargo.test",
                "arguments": ["--all"]
            }
        }]))
        .expect("the lenses are read");
        assert_eq!(lenses.len(), 1);
        assert_eq!(lenses[0].range.end, Position::new(0, 12));
        let command = lenses[0].command.as_ref().expect("the lens has a command");
        assert_eq!(command.title, "Run the tests");
        assert_eq!(command.command, "cargo.test");
        assert_eq!(command.arguments.as_ref().map(Vec::len), Some(1));
    }

    #[test]
    fn a_lens_without_a_command_is_a_lens() {
        let lenses = read_code_lenses(serde_json::json!([{
            "range": {
                "start": { "line": 0, "character": 0 },
                "end": { "line": 0, "character": 3 }
            },
            "command": null
        }]))
        .expect("the lenses are read");
        assert_eq!(lenses.len(), 1);
        assert!(lenses[0].command.is_none());
    }

    #[test]
    fn a_server_with_no_lenses_answers_with_nothing() {
        let lenses = read_code_lenses(serde_json::Value::Null).expect("there are no lenses");
        assert!(lenses.is_empty());
    }

    #[test]
    fn an_answer_that_is_not_a_list_of_lenses_is_an_error() {
        assert!(read_code_lenses(serde_json::json!({ "lens": true })).is_err());
        // A lens without a range is a lens that cannot be shown.
        assert!(read_code_lenses(serde_json::json!([{ "command": { "title": "x" } }])).is_err());
    }

    #[test]
    fn the_server_says_which_characters_make_it_offer_its_completions() {
        let answer: InitializeResult = serde_json::from_str(
            r#"{"capabilities":{"completionProvider":{"triggerCharacters":[".",":"]}}}"#,
        )
        .unwrap();
        assert_eq!(
            answer.capabilities.completion_trigger_characters(),
            vec![".".to_owned(), ":".to_owned()]
        );

        // A server that says nothing about it is not asked about it.
        let quiet: InitializeResult =
            serde_json::from_str(r#"{"capabilities":{"completionProvider":true}}"#).unwrap();
        assert!(
            quiet
                .capabilities
                .completion_trigger_characters()
                .is_empty()
        );
    }

    #[test]
    fn the_context_of_a_completion_says_why_the_server_is_asked() {
        assert_eq!(CompletionTrigger::Invoked.context()["triggerKind"], 1);
        let character = CompletionTrigger::TriggerCharacter('.').context();
        assert_eq!(character["triggerKind"], 2);
        assert_eq!(character["triggerCharacter"], ".");
        assert_eq!(
            CompletionTrigger::TriggerForIncompleteCompletions.context()["triggerKind"],
            3
        );
    }

    #[test]
    fn a_problem_keeps_its_tags_and_the_places_that_belong_to_it() {
        let diagnostic: Diagnostic = serde_json::from_str(
            r#"{
                "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 1 } },
                "message": "old name",
                "tags": [1],
                "relatedInformation": [
                    {
                        "location": {
                            "uri": "file:///tmp/main.rs",
                            "range": { "start": { "line": 2, "character": 0 }, "end": { "line": 2, "character": 1 } }
                        },
                        "message": "here too"
                    }
                ]
            }"#,
        )
        .unwrap();
        assert_eq!(diagnostic.tags, Some(vec![1]));
        let related = diagnostic
            .related_information
            .expect("the places that belong to the problem");
        assert_eq!(related.len(), 1);
        assert_eq!(related[0].message, "here too");
    }

    #[test]
    fn an_item_of_a_completion_keeps_its_commit_characters_and_its_own_edits() {
        let item: CompletionItem = serde_json::from_str(
            r#"{
                "label": "alpha",
                "commitCharacters": [".", "("],
                "preselect": true,
                "additionalTextEdits": [
                    {
                        "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
                        "newText": "use alpha::Beta;\n"
                    }
                ]
            }"#,
        )
        .unwrap();
        assert_eq!(item.commit_characters(), [".", "("]);
        assert!(item.is_preselected());
        let edits = item
            .additional_text_edits
            .expect("the other places of the document");
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].new_text, "use alpha::Beta;\n");
    }

    #[test]
    fn the_defaults_of_a_list_are_filled_in_for_its_items() {
        let list: CompletionList = serde_json::from_str(
            r#"{
                "isIncomplete": false,
                "itemDefaults": {
                    "commitCharacters": [".", "("],
                    "insertTextFormat": 1,
                    "filterText": "shared"
                },
                "items": [
                    { "label": "alpha" },
                    { "label": "beta", "commitCharacters": [";"], "filterText": "own" }
                ]
            }"#,
        )
        .unwrap();
        assert_eq!(list.the_commit_characters(), [".", "("]);
        let items = list.the_items();
        // An item that says nothing has what the list says.
        assert_eq!(items[0].commit_characters(), [".", "("]);
        assert_eq!(items[0].filter_text(), "shared");
        assert!(items[0].says_the_commit_characters());
        // An item that says it itself keeps what it says.
        assert_eq!(items[1].commit_characters(), [";"]);
        assert_eq!(items[1].filter_text(), "own");
    }

    #[test]
    fn an_item_that_says_nothing_about_its_commit_characters_leaves_the_question_to_the_list() {
        let item: CompletionItem = serde_json::from_str(r#"{ "label": "alpha" }"#).unwrap();
        assert!(!item.says_the_commit_characters());
        assert!(item.commit_characters().is_empty());
    }

    #[test]
    fn the_range_of_the_edit_may_be_the_same_for_all_the_items_of_a_list() {
        let list: CompletionList = serde_json::from_str(
            r#"{
                "itemDefaults": {
                    "editRange": {
                        "start": { "line": 0, "character": 4 },
                        "end": { "line": 0, "character": 8 }
                    }
                },
                "items": [ { "label": "alpha", "insertText": "alphabet" } ]
            }"#,
        )
        .unwrap();
        let items = list.the_items();
        let edit = items[0].text_edit.as_ref().expect("the range of the edit");
        assert_eq!(edit.new_text, "alphabet");
        assert_eq!(edit.range.start, Position::new(0, 4));
        assert_eq!(edit.range.end, Position::new(0, 8));
    }
}
