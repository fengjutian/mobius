//! The client for the Language Server Protocol.
//!
//! The client owns one child process — the language server. Requests are
//! written to its stdin, and a background thread reads its stdout, decoding
//! frames and dispatching them:
//!
//! - a response resolves the request that is waiting for it;
//! - `textDocument/publishDiagnostics` becomes an [`LspEvent::Diagnostics`];
//! - a request from the server is answered with an empty result, so the
//!   server carries on.
//!
//! The editor's event loop never blocks on the server: it drains
//! [`Client::drain_events`] once per frame, and the handshake happens in the
//! background too, so a server that takes a second to start does not freeze
//! the window.

pub use mobius_rpc_framing as framing;
pub mod positions;
pub mod protocol;

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread::JoinHandle,
};

use serde_json::{Value, json};

use crate::{
    framing::{FrameReader, Framing, serialize},
    protocol::{
        CodeAction, CodeLens, CompletionItem, CompletionList, CompletionTrigger, Diagnostic,
        DocumentHighlight, DocumentSymbol, Location, Position, Range, SemanticTokens,
        SemanticTokensLegend, ServerCommand, SignatureHelp, SymbolInformation, TextChange,
        TextDocumentIdentifier, TextDocumentItem, TextDocumentSyncKind, TextEdit,
        VersionedTextDocumentIdentifier, WorkspaceEdit,
    },
};

type Wake = Arc<dyn Fn() + Send + Sync>;
type WakeSlot = Arc<Mutex<Option<Wake>>>;

/// The version of the protocol the editor speaks.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// Something went wrong while talking to the server.
#[derive(Debug, thiserror::Error)]
pub enum LspError {
    #[error("could not start the language server: {0}")]
    Spawn(#[source] std::io::Error),
    #[error("could not write to the language server: {0}")]
    Write(#[source] std::io::Error),
    #[error("the language server closed its output")]
    Closed,
    #[error("the language server reported an error: {message}")]
    Remote { code: i64, message: String },
    #[error("the language server sent a malformed message: {0}")]
    Protocol(String),
}

/// What the server says, in the editor's own words.
#[derive(Clone, Debug, PartialEq)]
pub enum LspEvent {
    /// The server found things to say about a document.
    Diagnostics {
        uri: String,
        diagnostics: Vec<Diagnostic>,
    },
    /// The server said something.
    Message { text: String },
    /// The server went away.
    Disconnected { reason: String },
}

/// How to start the language server.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// The program to run.
    pub program: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// The environment the server is started with.
    ///
    /// These are the variables the server is **given**, and only them: the
    /// ones the extension that brought the server declared. The environment
    /// of the editor is not copied into it — the keys of the person are in
    /// there, and a language server is not the person.
    pub env: Vec<(String, String)>,
}

impl ServerConfig {
    pub fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        ServerConfig {
            program: program.into(),
            args,
            env: Vec::new(),
        }
    }

    /// A server that is given a few variables of its own.
    ///
    /// The variables are the ones the extension declared: nothing of the
    /// environment of the editor is added to them.
    pub fn with_env(
        program: impl Into<String>,
        args: Vec<String>,
        env: Vec<(String, String)>,
    ) -> Self {
        ServerConfig {
            program: program.into(),
            args,
            env,
        }
    }
}

/// A request that is waiting for its answer.
enum Pending {
    /// The answer goes back to the caller that asked for it.
    Answer(Sender<Result<Value, LspError>>),
    /// A completion is not a JSON-RPC result but a list of items, so it has
    /// its own way in.
    Completion(Sender<(i64, CompletionList)>),
    /// A formatting answer is a list of edits, and it has to be told apart
    /// from the answers of the other requests.
    Formatting(Sender<Result<Vec<TextEdit>, LspError>>),
    /// A rename answer says which files change, so it has its own way in.
    Rename(Sender<Result<WorkspaceEdit, LspError>>),
    /// The answer of an on-type formatting: a list of edits, like the answer of
    /// a formatting request.
    OnTypeFormatting(Sender<Result<Vec<TextEdit>, LspError>>),
    /// The answer of a prepare-rename: the range that can be renamed, or
    /// nothing at all when the place cannot be renamed.
    PrepareRename(Sender<Result<Option<Range>, LspError>>),
    /// The code actions the server offers, and the commands that go with them.
    CodeActions(Sender<Result<Vec<CodeAction>, LspError>>),
    /// The answer of a request that asks for the whole of one thing the
    /// server offers to do.
    ResolvedCodeAction(Sender<Result<CodeAction, LspError>>),
    /// The answer of a command the editor ran for the server.
    Command(Sender<Result<Value, LspError>>),
    /// The tokens the server paints in a document.
    SemanticTokens(Sender<Result<SemanticTokens, LspError>>),
    /// What the server says a call around the caret looks like.
    SignatureHelp(Sender<Result<SignatureHelp, LspError>>),
    /// The lenses the server offers above the code.
    CodeLenses(Sender<Result<Vec<CodeLens>, LspError>>),
    /// The answer of a request that asks for more about one item of a
    /// completion list.
    ResolvedItem(Sender<Result<CompletionItem, LspError>>),
    /// The symbols of a document.
    DocumentSymbols(Sender<Result<Vec<DocumentSymbol>, LspError>>),
    /// The symbols of the workspace.
    WorkspaceSymbols(Sender<Result<Vec<SymbolInformation>, LspError>>),
    /// The places the server points at.
    ///
    /// The question is carried with the answer: the four questions have the
    /// same shape and are not the same question.
    Places(
        PlaceQuery,
        Sender<(PlaceQuery, Result<Vec<Location>, LspError>)>,
    ),
    /// The places of a document that hold the same word.
    Highlights(Sender<Result<Vec<DocumentHighlight>, LspError>>),
    /// The answer of a request about a document that is a list of things.
    ///
    /// The question is carried with the answer: the links of a document, the
    /// parts that can be folded, the parts a place is in and the colours it
    /// paints with are four different answers.
    Document(
        DocumentQuery,
        Sender<(DocumentQuery, Result<Value, LspError>)>,
    ),
}

/// What the editor asked about a document.
///
/// The four answers have nothing in common but their shape: a list of things
/// about the document. The question is carried with the answer, so that the
/// editor knows what it is reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentQuery {
    /// Where the document links to.
    Links,
    /// Which parts of the document can be folded.
    FoldingRanges,
    /// Which parts of the document the places are in.
    SelectionRanges,
    /// Which colours the document paints with.
    Colors,
}

/// The document that was opened before the handshake was done.
///
/// The server has not seen the document yet, so the text that is kept here
/// is the text it gets when the handshake ends.
struct Waiting {
    uri: String,
    language_id: String,
    version: i64,
    text: String,
}

/// What the editor asked for when it asked for places.
///
/// The four questions have the same answer — a list of places — but they are
/// not the same question: where a thing is made is not where it is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceQuery {
    /// Where the thing under the caret is made.
    Definition,
    /// Where the type of the thing under the caret is made.
    TypeDefinition,
    /// Where the thing under the caret is carried out.
    Implementation,
    /// Where the thing under the caret is used.
    References,
}

/// What the server says it can do.
///
/// The server says this in its answer to the handshake. The window asks
/// about it before it asks the server to do anything: a server that cannot
/// do a thing should not be troubled with it.
#[derive(Clone, Debug)]
pub struct Abilities {
    /// Whether the server can put hints inside the lines of the code.
    pub inlay_hints: bool,
    /// How the server wants to be told about changes.
    pub sync_kind: TextDocumentSyncKind,
    /// The characters the server wants to hear about when a character is typed.
    pub on_type_triggers: Vec<String>,
    /// The characters that make the server offer its completions.
    ///
    /// The server names them in its answer to the handshake: a server of
    /// Rust names `.` and `:` and the letters. The editor asks the server as
    /// soon as one of them is typed, so that the list is there without the
    /// person having to ask for it.
    pub completion_triggers: Vec<String>,
    /// Whether the server can say whether a place can be renamed.
    pub prepare_rename: bool,
    /// The legend of the semantic tokens the server paints with.
    ///
    /// It is there when the server says it paints tokens and says what
    /// they are. A server that says only that it paints them says nothing
    /// that can be used.
    pub semantic_tokens: Option<SemanticTokensLegend>,
    /// Whether the server can say what a call looks like.
    pub signature_help: bool,
    /// Whether the server offers lenses above the code.
    pub code_lens: bool,
    /// Whether the server can say more about an item of a completion list.
    pub completion_resolve: bool,
    /// Whether the server can say more about a thing it offers to do.
    pub code_action_resolve: bool,
    /// Whether the server can list the symbols of a document.
    pub document_symbols: bool,
    /// Whether the server can look for symbols in the workspace.
    pub workspace_symbols: bool,
    /// Whether the server can say where a thing is made.
    pub definitions: bool,
    /// Whether the server can say where the type of a thing is made.
    pub type_definitions: bool,
    /// Whether the server can say where a thing is carried out.
    pub implementations: bool,
    /// Whether the server can say where a thing is used.
    pub references: bool,
    /// Whether the server can say which places of a document hold the same
    /// word.
    pub document_highlights: bool,
    /// Whether the server formats a whole document.
    pub formatting: bool,
    /// Whether the server points at the places a document links to.
    pub document_links: bool,
    /// Whether the server says which parts of a document can be folded.
    pub folding_ranges: bool,
    /// Whether the server says which part of a document the caret is in.
    pub selection_ranges: bool,
    /// Whether the server says which colours a document paints with.
    pub colors: bool,
}

impl Abilities {
    /// Whether the server paints the tokens of a document.
    ///
    /// The numbers of the tokens cannot be read without the legend of the
    /// server, so a server that says nothing about its kinds cannot be
    /// asked for its tokens.
    pub fn supports_semantic_tokens(&self) -> bool {
        self.semantic_tokens
            .as_ref()
            .is_some_and(|legend| !legend.token_types.is_empty())
    }

    /// Whether the server can say what a call looks like.
    pub fn supports_signature_help(&self) -> bool {
        self.signature_help
    }

    /// Whether the server offers lenses above the code.
    pub fn supports_code_lens(&self) -> bool {
        self.code_lens
    }

    /// Whether the server can say more about an item of a completion list.
    pub fn supports_completion_resolve(&self) -> bool {
        self.completion_resolve
    }

    /// Whether the server can say more about a thing it offers to do.
    pub fn supports_code_action_resolve(&self) -> bool {
        self.code_action_resolve
    }

    /// Whether the server can list the symbols of a document.
    pub fn supports_document_symbols(&self) -> bool {
        self.document_symbols
    }

    /// Whether the server can look for symbols in the workspace.
    pub fn supports_workspace_symbols(&self) -> bool {
        self.workspace_symbols
    }

    /// Whether the server can say where a thing is made.
    pub fn supports_definitions(&self) -> bool {
        self.definitions
    }

    /// Whether the server can say where the type of a thing is made.
    pub fn supports_type_definitions(&self) -> bool {
        self.type_definitions
    }

    /// Whether the server can say where a thing is carried out.
    pub fn supports_implementations(&self) -> bool {
        self.implementations
    }

    /// Whether the server can say where a thing is used.
    pub fn supports_references(&self) -> bool {
        self.references
    }

    /// Whether the server can say which places of a document hold the same
    /// word.
    pub fn supports_document_highlights(&self) -> bool {
        self.document_highlights
    }

    /// Whether the server formats a whole document.
    pub fn supports_formatting(&self) -> bool {
        self.formatting
    }

    /// Whether the server points at the places a document links to.
    pub fn supports_document_links(&self) -> bool {
        self.document_links
    }

    /// Whether the server says which parts of a document can be folded.
    pub fn supports_folding_ranges(&self) -> bool {
        self.folding_ranges
    }

    /// Whether the server says which part of a document the caret is in.
    pub fn supports_selection_ranges(&self) -> bool {
        self.selection_ranges
    }

    /// Whether the server says which colours a document paints with.
    pub fn supports_colors(&self) -> bool {
        self.colors
    }

    /// The legend of the semantic tokens the server paints with.
    pub fn semantic_tokens_legend(&self) -> Option<&SemanticTokensLegend> {
        self.semantic_tokens.as_ref()
    }

    /// Whether the server wants to hear about a character that was typed.
    ///
    /// The server names the characters in its answer to the handshake, and
    /// the editor asks about those and about nothing else.
    pub fn wants_the_character(&self, character: &str) -> bool {
        self.completion_triggers
            .iter()
            .any(|trigger| trigger == character)
    }
}

impl Default for Abilities {
    fn default() -> Self {
        Abilities {
            inlay_hints: false,
            sync_kind: TextDocumentSyncKind::Full,
            on_type_triggers: Vec::new(),
            completion_triggers: Vec::new(),
            prepare_rename: false,
            semantic_tokens: None,
            signature_help: false,
            code_lens: false,
            completion_resolve: false,
            code_action_resolve: false,
            document_symbols: false,
            workspace_symbols: false,
            definitions: false,
            type_definitions: false,
            implementations: false,
            references: false,
            document_highlights: false,
            formatting: false,
            document_links: false,
            folding_ranges: false,
            selection_ranges: false,
            colors: false,
        }
    }
}

/// A connection to a language server.
pub struct Client {
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    next_id: Arc<Mutex<i64>>,
    pending: Arc<Mutex<HashMap<i64, Pending>>>,
    events: Receiver<LspEvent>,
    completions: Receiver<(i64, CompletionList)>,
    /// Where the answer of a completion goes.
    completion_sender: Sender<(i64, CompletionList)>,
    responses: Receiver<Result<Value, LspError>>,
    /// Where the answer of an ordinary request goes.
    response_sender: Sender<Result<Value, LspError>>,
    formattings: Receiver<Result<Vec<TextEdit>, LspError>>,
    /// Where the answer of a formatting request goes.
    formatting_sender: Sender<Result<Vec<TextEdit>, LspError>>,
    renames: Receiver<Result<WorkspaceEdit, LspError>>,
    /// Where the answer of a rename request goes.
    rename_sender: Sender<Result<WorkspaceEdit, LspError>>,
    on_type_formattings: Receiver<Result<Vec<TextEdit>, LspError>>,
    /// Where the answer of an on-type formatting request goes.
    on_type_formatting_sender: Sender<Result<Vec<TextEdit>, LspError>>,
    prepare_renames: Receiver<Result<Option<Range>, LspError>>,
    /// Where the answer of a prepare-rename request goes.
    prepare_rename_sender: Sender<Result<Option<Range>, LspError>>,
    code_actions: Receiver<Result<Vec<CodeAction>, LspError>>,
    /// Where the answers of the code action requests go.
    code_action_sender: Sender<Result<Vec<CodeAction>, LspError>>,
    resolved_code_actions: Receiver<Result<CodeAction, LspError>>,
    /// Where the answers of the requests that ask for the whole of one thing
    /// the server offers to do go.
    resolved_code_action_sender: Sender<Result<CodeAction, LspError>>,
    commands: Receiver<Result<Value, LspError>>,
    /// Where the answers of the commands go.
    command_sender: Sender<Result<Value, LspError>>,
    semantic_tokens: Receiver<Result<SemanticTokens, LspError>>,
    /// Where the answers of the semantic token requests go.
    semantic_token_sender: Sender<Result<SemanticTokens, LspError>>,
    signature_helps: Receiver<Result<SignatureHelp, LspError>>,
    /// Where the answers of the signature help requests go.
    signature_help_sender: Sender<Result<SignatureHelp, LspError>>,
    code_lenses: Receiver<Result<Vec<CodeLens>, LspError>>,
    /// Where the answers of the code lens requests go.
    code_lens_sender: Sender<Result<Vec<CodeLens>, LspError>>,
    resolved_items: Receiver<Result<CompletionItem, LspError>>,
    /// Where the answers of the requests that ask for more about one item of
    /// a completion list go.
    resolved_item_sender: Sender<Result<CompletionItem, LspError>>,
    document_symbols: Receiver<Result<Vec<DocumentSymbol>, LspError>>,
    /// Where the answers of the document symbol requests go.
    document_symbol_sender: Sender<Result<Vec<DocumentSymbol>, LspError>>,
    workspace_symbols: Receiver<Result<Vec<SymbolInformation>, LspError>>,
    /// Where the answers of the workspace symbol requests go.
    workspace_symbol_sender: Sender<Result<Vec<SymbolInformation>, LspError>>,
    places: Receiver<(PlaceQuery, Result<Vec<Location>, LspError>)>,
    /// Where the answers of the requests that ask for places go.
    place_sender: Sender<(PlaceQuery, Result<Vec<Location>, LspError>)>,
    highlights: Receiver<Result<Vec<DocumentHighlight>, LspError>>,
    /// Where the answers of the document highlight requests go.
    highlight_sender: Sender<Result<Vec<DocumentHighlight>, LspError>>,
    documents: Receiver<(DocumentQuery, Result<Value, LspError>)>,
    /// Where the answers of the other requests about a document go.
    document_sender: Sender<(DocumentQuery, Result<Value, LspError>)>,
    running: Arc<AtomicBool>,
    /// Whether the handshake is done.
    ready: Arc<AtomicBool>,
    /// What the server said it can do when it was greeted.
    ///
    /// It is said once, when the server answers the handshake, and it is
    /// not said again: the server does not change its mind about it.
    abilities: Arc<OnceLock<Abilities>>,
    /// The document that was opened before the handshake was done.
    waiting: Arc<Mutex<Option<Waiting>>>,
    /// The last lines the server wrote to its error output.
    errors: Arc<Mutex<Vec<String>>>,
    /// Wakes the owner after the reader queues an answer or event.
    wake: WakeSlot,
    reader: Option<JoinHandle<()>>,
    child: Option<Child>,
}

impl Client {
    /// Starts the language server.
    ///
    /// The handshake runs in the background, so this returns as soon as the
    /// process is up. A document that is opened before the handshake is done
    /// is sent as soon as it is.
    pub fn start(config: &ServerConfig, root: &Path) -> Result<Self, LspError> {
        let mut command = Command::new(&config.program);
        command
            .args(&config.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // The server is given the variables it was declared with, and only
        // them: the environment of the editor is not handed over as a whole,
        // because the keys of the person are in there.
        for (key, value) in &config.env {
            command.env(key, value);
        }

        let mut child = command.spawn().map_err(LspError::Spawn)?;
        let stdin = Arc::new(Mutex::new(Some(
            child.stdin.take().expect("stdin was piped"),
        )));
        let stdout = child.stdout.take().expect("stdout was piped");
        let stderr = child.stderr.take().expect("stderr was piped");

        let (event_sender, events) = channel();
        let (completion_sender, completions) = channel();
        let (response_sender, responses) = channel();
        let (formatting_sender, formattings) = channel();
        let (rename_sender, renames) = channel();
        let (on_type_formatting_sender, on_type_formattings) = channel();
        let (prepare_rename_sender, prepare_renames) = channel();
        let (code_action_sender, code_actions) = channel();
        let (resolved_code_action_sender, resolved_code_actions) = channel();
        let (command_sender, commands) = channel();
        let (semantic_token_sender, semantic_tokens) = channel();
        let (signature_help_sender, signature_helps) = channel();
        let (code_lens_sender, code_lenses) = channel();
        let (resolved_item_sender, resolved_items) = channel();
        let (document_symbol_sender, document_symbols) = channel();
        let (workspace_symbol_sender, workspace_symbols) = channel();
        let (place_sender, places) = channel();
        let (highlight_sender, highlights) = channel();
        let (document_sender, documents) = channel();
        let client_completions = completion_sender.clone();
        let client_responses = response_sender.clone();
        let client_formattings = formatting_sender.clone();
        let client_renames = rename_sender.clone();
        let client_on_type_formattings = on_type_formatting_sender.clone();
        let client_prepare_renames = prepare_rename_sender.clone();
        let client_code_actions = code_action_sender.clone();
        let client_resolved_code_actions = resolved_code_action_sender.clone();
        let client_commands = command_sender.clone();
        let client_semantic_tokens = semantic_token_sender.clone();
        let client_signature_helps = signature_help_sender.clone();
        let client_code_lenses = code_lens_sender.clone();
        let client_resolved_items = resolved_item_sender.clone();
        let client_document_symbols = document_symbol_sender.clone();
        let client_workspace_symbols = workspace_symbol_sender.clone();
        let client_places = place_sender.clone();
        let client_highlights = highlight_sender.clone();
        let client_documents = document_sender.clone();
        let pending: Arc<Mutex<HashMap<i64, Pending>>> = Arc::new(Mutex::new(HashMap::new()));
        let next_id = Arc::new(Mutex::new(1));
        let running = Arc::new(AtomicBool::new(true));
        let ready = Arc::new(AtomicBool::new(false));
        let waiting: Arc<Mutex<Option<Waiting>>> = Arc::new(Mutex::new(None));
        let abilities: Arc<OnceLock<Abilities>> = Arc::new(OnceLock::new());
        let wake: WakeSlot = Arc::new(Mutex::new(None));

        // The server writes what it thinks about the program to its error
        // output. Nobody is watching it, but when the server dies that text
        // says why, so it is kept.
        let errors = Arc::new(Mutex::new(Vec::new()));
        std::thread::spawn({
            let errors = Arc::clone(&errors);
            move || read_errors(stderr, errors)
        });
        let reader = {
            let pending = Arc::clone(&pending);
            let running = Arc::clone(&running);
            let stdin = Arc::clone(&stdin);
            let errors = Arc::clone(&errors);
            let wake = Arc::clone(&wake);
            std::thread::spawn(move || {
                read_loop(stdout, stdin, pending, event_sender, running, errors, wake)
            })
        };

        // The handshake runs in its own thread: a server that needs a second
        // to start must not hold the window.
        std::thread::spawn({
            let stdin = Arc::clone(&stdin);
            let pending = Arc::clone(&pending);
            let next_id = Arc::clone(&next_id);
            let ready = Arc::clone(&ready);
            let waiting = Arc::clone(&waiting);
            let abilities = Arc::clone(&abilities);
            let root = root.to_path_buf();
            move || {
                handshake(
                    &stdin, &pending, &next_id, &ready, &waiting, &abilities, &root,
                )
            }
        });

        Ok(Client {
            stdin,
            next_id,
            pending,
            events,
            completions,
            completion_sender: client_completions,
            responses,
            response_sender: client_responses,
            formattings,
            formatting_sender: client_formattings,
            renames,
            rename_sender: client_renames,
            on_type_formattings,
            on_type_formatting_sender: client_on_type_formattings,
            prepare_renames,
            prepare_rename_sender: client_prepare_renames,
            code_actions,
            code_action_sender: client_code_actions,
            resolved_code_actions,
            resolved_code_action_sender: client_resolved_code_actions,
            commands,
            command_sender: client_commands,
            semantic_tokens,
            semantic_token_sender: client_semantic_tokens,
            signature_helps,
            signature_help_sender: client_signature_helps,
            code_lenses,
            code_lens_sender: client_code_lenses,
            resolved_items,
            resolved_item_sender: client_resolved_items,
            document_symbols,
            document_symbol_sender: client_document_symbols,
            workspace_symbols,
            workspace_symbol_sender: client_workspace_symbols,
            places,
            place_sender: client_places,
            highlights,
            highlight_sender: client_highlights,
            documents,
            document_sender: client_documents,
            running,
            ready,
            abilities,
            waiting,
            errors,
            wake,
            reader: Some(reader),
            child: Some(child),
        })
    }

    /// Sets the callback used to wake the owner when the reader queues data.
    ///
    /// Protocol data still travels through the existing drain methods; this
    /// callback only makes an event loop stop waiting.
    pub fn set_wake(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        *self.wake.lock().expect("the wake lock is not poisoned") = Some(wake);
    }

    /// The last lines the server wrote to its error output.
    ///
    /// A server that does not start says why on its error output, and this
    /// is where that text is.
    pub fn stderr_tail(&self) -> String {
        let errors = self.errors.lock().expect("the error lock is not poisoned");
        errors.join("\n")
    }

    /// Whether the server has finished its handshake.
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }

    /// Whether the server is still there.
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// How the server wants to be told about changes.
    pub fn sync_kind(&self) -> TextDocumentSyncKind {
        self.abilities().sync_kind
    }

    /// Whether a change has to be sent with the whole text of the document.
    ///
    /// A server that takes incremental changes wants the ranges that changed,
    /// and the caller can spare itself from copying the whole document for
    /// every keystroke. A server that has not answered the handshake yet gets
    /// nothing but the whole text, because there is no document on its side to
    /// put a range in.
    pub fn wants_the_whole_document(&self) -> bool {
        !self.is_ready() || !matches!(self.sync_kind(), TextDocumentSyncKind::Incremental)
    }

    /// Tells the server that a document was opened.
    pub fn did_open(
        &self,
        uri: &str,
        language_id: &str,
        version: i64,
        text: &str,
    ) -> Result<(), LspError> {
        if !self.is_ready() {
            // The handshake is not done yet; the document goes as soon as it
            // is, with the text it has then.
            let mut waiting = self
                .waiting
                .lock()
                .expect("the waiting lock is not poisoned");
            *waiting = Some(Waiting {
                uri: uri.to_owned(),
                language_id: language_id.to_owned(),
                version,
                text: text.to_owned(),
            });
            return Ok(());
        }
        self.notify(
            "textDocument/didOpen",
            json!({
                "textDocument": TextDocumentItem {
                    uri: uri.to_owned(),
                    language_id: language_id.to_owned(),
                    version,
                    text: text.to_owned(),
                },
            }),
        )
    }

    /// Tells the server that a document changed.
    ///
    /// `text` is the whole text of the document, and `changes` says what
    /// changed in it. A server that wants the whole document after every
    /// change gets `text`; a server that wants the range gets `changes`.
    pub fn did_change(
        &self,
        uri: &str,
        version: i64,
        text: &str,
        changes: &[TextChange],
    ) -> Result<(), LspError> {
        if !self.is_ready() {
            // The server has not seen the document yet, so it gets the whole
            // text when the handshake ends. The ranges of the changes are of
            // no use here: there is no text to put them in.
            let mut waiting = self
                .waiting
                .lock()
                .expect("the waiting lock is not poisoned");
            if let Some(document) = waiting.as_mut() {
                document.version = version;
                document.text = text.to_owned();
            }
            return Ok(());
        }

        let changes = match self.sync_kind() {
            // The server wants the ranges that changed. The caller worked
            // them out; when it could not, it sent the whole document.
            TextDocumentSyncKind::Incremental => changes.to_vec(),
            // The server wants the whole document, or did not say what it
            // wants: the whole document is right in both cases, because a
            // change without a range replaces the document.
            _ => vec![TextChange::whole(text)],
        };
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": VersionedTextDocumentIdentifier {
                    uri: uri.to_owned(),
                    version,
                },
                "contentChanges": changes,
            }),
        )
    }

    /// Tells the server that a document was closed.
    pub fn did_close(&self, uri: &str) -> Result<(), LspError> {
        self.notify(
            "textDocument/didClose",
            json!({
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
            }),
        )
    }

    /// Asks the server what could come next at a place in the document.
    ///
    /// The answer arrives later: it is in [`Client::drain_completions`].
    ///
    /// The `trigger` says why the server is asked: `Invoked` when the person
    /// asked for the list, `TriggerCharacter` when a character the server
    /// named was typed, and `TriggerForIncompleteCompletions` when the list
    /// is asked again because it was not complete.
    pub fn request_completion(
        &self,
        uri: &str,
        position: Position,
        trigger: CompletionTrigger,
    ) -> Result<i64, LspError> {
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(id, Pending::Completion(self.completion_sender.clone()));

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/completion",
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
                "position": position,
                "context": trigger.context(),
            },
        });
        self.write(&message)?;
        Ok(id)
    }

    /// Asks the server to format the document.
    ///
    /// The answer arrives later: it is in [`Client::drain_formattings`].
    pub fn request_formatting(
        &self,
        uri: &str,
        tab_size: u32,
        insert_spaces: bool,
    ) -> Result<(), LspError> {
        self.request_format(uri, tab_size, insert_spaces, None)
    }

    pub fn request_range_formatting(
        &self,
        uri: &str,
        range: protocol::Range,
        tab_size: u32,
        insert_spaces: bool,
    ) -> Result<(), LspError> {
        self.request_format(uri, tab_size, insert_spaces, Some(range))
    }

    fn request_format(
        &self,
        uri: &str,
        tab_size: u32,
        insert_spaces: bool,
        range: Option<protocol::Range>,
    ) -> Result<(), LspError> {
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(id, Pending::Formatting(self.formatting_sender.clone()));

        let mut message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/formatting",
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
                "options": {
                    "tabSize": tab_size,
                    "insertSpaces": insert_spaces,
                },
            },
        });
        if let Some(range) = range {
            message["method"] = json!("textDocument/rangeFormatting");
            message["params"]["range"] = json!(range);
        }
        self.write(&message)
    }

    /// Asks the server to rename the thing at a place in the document.
    ///
    /// The answer arrives later: it is in [`Client::drain_renames`].
    pub fn request_rename(
        &self,
        uri: &str,
        position: Position,
        new_name: &str,
    ) -> Result<(), LspError> {
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(id, Pending::Rename(self.rename_sender.clone()));

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/rename",
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
                "position": position,
                "newName": new_name,
            },
        });
        self.write(&message)
    }

    /// Asks the server to format the line after a character was typed.
    ///
    /// The answer arrives later: it is in [`Client::drain_on_type_formattings`].
    pub fn request_on_type_formatting(
        &self,
        uri: &str,
        position: Position,
        ch: &str,
        tab_size: u32,
        insert_spaces: bool,
    ) -> Result<(), LspError> {
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(
                id,
                Pending::OnTypeFormatting(self.on_type_formatting_sender.clone()),
            );

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/onTypeFormatting",
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
                "position": position,
                "ch": ch,
                "options": {
                    "tabSize": tab_size,
                    "insertSpaces": insert_spaces,
                },
            },
        });
        self.write(&message)
    }

    /// Asks the server whether the place of the caret can be renamed.
    ///
    /// The answer arrives later: it is in [`Client::drain_prepare_renames`].
    pub fn request_prepare_rename(&self, uri: &str, position: Position) -> Result<(), LspError> {
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(
                id,
                Pending::PrepareRename(self.prepare_rename_sender.clone()),
            );

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/prepareRename",
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
                "position": position,
            },
        });
        self.write(&message)
    }

    /// Asks the server what it offers to do about a place in the document.
    ///
    /// The answer arrives later: it is in [`Client::drain_code_actions`].
    ///
    /// The kinds are the kinds of things the person wants to hear about: a
    /// server is free to answer with the things of those kinds only. An
    /// empty list means that every kind is wanted.
    pub fn request_code_action(
        &self,
        uri: &str,
        range: Range,
        diagnostics: &[Diagnostic],
        only: &[&str],
    ) -> Result<(), LspError> {
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(id, Pending::CodeActions(self.code_action_sender.clone()));

        let mut context = json!({ "diagnostics": diagnostics });
        if !only.is_empty() {
            context["only"] = json!(only);
        }
        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/codeAction",
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
                "range": range,
                "context": context,
            },
        });
        self.write(&message)
    }

    /// Asks the server for the whole of one thing it offers to do.
    ///
    /// A server may offer a thing by its name only, and keep the changes it
    /// would make to itself. The answer arrives later: it is in
    /// [`Client::drain_resolved_code_actions`].
    pub fn request_code_action_resolve(&self, action: &CodeAction) -> Result<(), LspError> {
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(
                id,
                Pending::ResolvedCodeAction(self.resolved_code_action_sender.clone()),
            );

        let mut params = json!({ "title": action.title });
        if let Some(kind) = action.kind.as_ref() {
            params["kind"] = json!(kind);
        }
        // The word that says which thing is meant: the server keeps the
        // changes to itself and says them here.
        if let Some(data) = action.data.as_ref() {
            params["data"] = json!(data);
        }
        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "codeAction/resolve",
            "params": params,
        });
        self.write(&message)
    }

    /// Runs a command for the server.
    ///
    /// The answer arrives later: it is in [`Client::drain_commands`].
    pub fn execute_command(&self, name: &str, arguments: Vec<Value>) -> Result<(), LspError> {
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(id, Pending::Command(self.command_sender.clone()));

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "workspace/executeCommand",
            "params": {
                "command": name,
                "arguments": arguments,
            },
        });
        self.write(&message)
    }

    /// Asks the server something else.
    ///
    /// The answer arrives later: it is in [`Client::drain_responses`].
    pub fn request(&self, method: &str, params: Value) -> Result<(), LspError> {
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(id, Pending::Answer(self.response_sender.clone()));

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        self.write(&message)
    }

    pub fn supports_inlay_hints(&self) -> bool {
        self.abilities().inlay_hints
    }

    pub fn request_inlay_hints(
        &self,
        uri: &str,
        range: Range,
    ) -> Result<Receiver<Result<Value, LspError>>, LspError> {
        let id = self.next_id();
        let (sender, receiver) = channel();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(id, Pending::Answer(sender));
        if let Err(error) = self.write(&json!({
            "jsonrpc": "2.0", "id": id, "method": "textDocument/inlayHint",
            "params": { "textDocument": { "uri": uri }, "range": range },
        })) {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&id);
            return Err(error);
        }
        Ok(receiver)
    }

    /// Asks the server for the tokens it paints in a document.
    ///
    /// The answer arrives later: it is in [`Client::drain_semantic_tokens`].
    ///
    /// A server that paints no tokens is not asked: the numbers of the
    /// tokens cannot be read without the legend of the server, so the
    /// answer would be of no use.
    pub fn request_semantic_tokens(&self, uri: &str) -> Result<i64, LspError> {
        if !self.supports_semantic_tokens() {
            return Err(LspError::Protocol(
                "the server does not paint the tokens of a document".to_owned(),
            ));
        }
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(
                id,
                Pending::SemanticTokens(self.semantic_token_sender.clone()),
            );

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/semanticTokens/full",
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
            },
        });
        if let Err(error) = self.write(&message) {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&id);
            return Err(error);
        }
        Ok(id)
    }

    /// Asks the server what the call around a place in the document looks
    /// like.
    ///
    /// The answer arrives later: it is in [`Client::drain_signature_helps`].
    ///
    /// A server that says nothing about calls is not asked.
    pub fn request_signature_help(&self, uri: &str, position: Position) -> Result<i64, LspError> {
        if !self.supports_signature_help() {
            return Err(LspError::Protocol(
                "the server does not say what a call looks like".to_owned(),
            ));
        }
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(
                id,
                Pending::SignatureHelp(self.signature_help_sender.clone()),
            );

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/signatureHelp",
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
                "position": position,
            },
        });
        if let Err(error) = self.write(&message) {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&id);
            return Err(error);
        }
        Ok(id)
    }

    /// Asks the server for the lenses it offers above the code.
    ///
    /// The answer arrives later: it is in [`Client::drain_code_lenses`].
    ///
    /// A server that offers no lenses is not asked.
    pub fn request_code_lens(&self, uri: &str) -> Result<i64, LspError> {
        if !self.supports_code_lens() {
            return Err(LspError::Protocol(
                "the server does not offer lenses above the code".to_owned(),
            ));
        }
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(id, Pending::CodeLenses(self.code_lens_sender.clone()));

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/codeLens",
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
            },
        });
        if let Err(error) = self.write(&message) {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&id);
            return Err(error);
        }
        Ok(id)
    }

    /// Asks the server for more about one item of a completion list.
    ///
    /// The server sends the items of a list with a short text about them, and
    /// the whole text is only asked for when the person looks at the item.
    /// The answer arrives later: it is in [`Client::drain_resolved_items`].
    pub fn request_completion_resolve(
        &self,
        uri: &str,
        item: &CompletionItem,
    ) -> Result<i64, LspError> {
        if !self.supports_completion_resolve() {
            return Err(LspError::Protocol(
                "the server does not say more about an item of a completion list".to_owned(),
            ));
        }
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(id, Pending::ResolvedItem(self.resolved_item_sender.clone()));

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "completionItem/resolve",
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
                "item": item,
            },
        });
        if let Err(error) = self.write(&message) {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&id);
            return Err(error);
        }
        Ok(id)
    }

    /// Asks the server for the symbols of a document.
    ///
    /// The symbols are a tree: a class has the methods it has. The answer
    /// arrives later: it is in [`Client::drain_document_symbols`].
    pub fn request_document_symbol(&self, uri: &str) -> Result<i64, LspError> {
        if !self.supports_document_symbols() {
            return Err(LspError::Protocol(
                "the server does not list the symbols of a document".to_owned(),
            ));
        }
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(
                id,
                Pending::DocumentSymbols(self.document_symbol_sender.clone()),
            );

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/documentSymbol",
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
            },
        });
        if let Err(error) = self.write(&message) {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&id);
            return Err(error);
        }
        Ok(id)
    }

    /// Asks the server for the symbols of the workspace.
    ///
    /// The answer arrives later: it is in [`Client::drain_workspace_symbols`].
    pub fn request_workspace_symbol(&self, query: &str) -> Result<i64, LspError> {
        if !self.supports_workspace_symbols() {
            return Err(LspError::Protocol(
                "the server does not look for symbols in the workspace".to_owned(),
            ));
        }
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(
                id,
                Pending::WorkspaceSymbols(self.workspace_symbol_sender.clone()),
            );

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "workspace/symbol",
            "params": { "query": query },
        });
        if let Err(error) = self.write(&message) {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&id);
            return Err(error);
        }
        Ok(id)
    }

    /// Asks the server where the thing under the caret is made.
    ///
    /// The answer arrives later: it is in [`Client::drain_places`].
    pub fn request_definition(&self, uri: &str, position: Position) -> Result<i64, LspError> {
        if !self.supports_definitions() {
            return Err(LspError::Protocol(
                "the server does not say where a thing is made".to_owned(),
            ));
        }
        self.request_places(
            PlaceQuery::Definition,
            "textDocument/definition",
            uri,
            position,
        )
    }

    /// Asks the server where the type of the thing under the caret is made.
    pub fn request_type_definition(&self, uri: &str, position: Position) -> Result<i64, LspError> {
        if !self.supports_type_definitions() {
            return Err(LspError::Protocol(
                "the server does not say where the type of a thing is made".to_owned(),
            ));
        }
        self.request_places(
            PlaceQuery::TypeDefinition,
            "textDocument/typeDefinition",
            uri,
            position,
        )
    }

    /// Asks the server where the thing under the caret is carried out.
    pub fn request_implementation(&self, uri: &str, position: Position) -> Result<i64, LspError> {
        if !self.supports_implementations() {
            return Err(LspError::Protocol(
                "the server does not say where a thing is carried out".to_owned(),
            ));
        }
        self.request_places(
            PlaceQuery::Implementation,
            "textDocument/implementation",
            uri,
            position,
        )
    }

    /// Asks the server where the thing under the caret is used.
    ///
    /// `include_declaration` says whether the place the thing is made is one
    /// of the answers: a person who wants the uses does not want the place it
    /// was made.
    pub fn request_references(
        &self,
        uri: &str,
        position: Position,
        include_declaration: bool,
    ) -> Result<i64, LspError> {
        if !self.supports_references() {
            return Err(LspError::Protocol(
                "the server does not say where a thing is used".to_owned(),
            ));
        }
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(
                id,
                Pending::Places(PlaceQuery::References, self.place_sender.clone()),
            );

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/references",
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
                "position": position,
                "context": { "includeDeclaration": include_declaration },
            },
        });
        if let Err(error) = self.write(&message) {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&id);
            return Err(error);
        }
        Ok(id)
    }

    /// Asks the server which places of a document hold the same word.
    ///
    /// The answer arrives later: it is in [`Client::drain_highlights`].
    pub fn request_document_highlight(
        &self,
        uri: &str,
        position: Position,
    ) -> Result<i64, LspError> {
        if !self.supports_document_highlights() {
            return Err(LspError::Protocol(
                "the server does not say which places hold the same word".to_owned(),
            ));
        }
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(id, Pending::Highlights(self.highlight_sender.clone()));

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/documentHighlight",
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
                "position": position,
            },
        });
        if let Err(error) = self.write(&message) {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&id);
            return Err(error);
        }
        Ok(id)
    }

    /// Asks the server where the document links to.
    ///
    /// The answer arrives later: it is in [`Client::drain_documents`], as a
    /// [`DocumentQuery::Links`].
    pub fn request_document_links(&self, uri: &str) -> Result<i64, LspError> {
        if !self.supports_document_links() {
            return Err(LspError::Protocol(
                "the server does not say where the document links to".to_owned(),
            ));
        }
        self.request_document(
            DocumentQuery::Links,
            "textDocument/documentLink",
            json!({ "textDocument": TextDocumentIdentifier { uri: uri.to_owned() } }),
        )
    }

    /// Asks the server which parts of the document can be folded.
    pub fn request_folding_ranges(&self, uri: &str) -> Result<i64, LspError> {
        if !self.supports_folding_ranges() {
            return Err(LspError::Protocol(
                "the server does not say which parts can be folded".to_owned(),
            ));
        }
        self.request_document(
            DocumentQuery::FoldingRanges,
            "textDocument/foldingRange",
            json!({ "textDocument": TextDocumentIdentifier { uri: uri.to_owned() } }),
        )
    }

    /// Asks the server which parts of the document the places are in.
    ///
    /// The answer is a chain of ranges for every place, from the smallest
    /// thing to the largest.
    pub fn request_selection_ranges(
        &self,
        uri: &str,
        positions: &[Position],
    ) -> Result<i64, LspError> {
        if !self.supports_selection_ranges() {
            return Err(LspError::Protocol(
                "the server does not say which part a place is in".to_owned(),
            ));
        }
        let positions: Vec<Value> = positions
            .iter()
            .map(|position| json!({ "line": position.line, "character": position.character }))
            .collect();
        self.request_document(
            DocumentQuery::SelectionRanges,
            "textDocument/selectionRange",
            json!({
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
                "positions": positions,
            }),
        )
    }

    /// Asks the server which colours the document paints with.
    pub fn request_document_colors(&self, uri: &str) -> Result<i64, LspError> {
        if !self.supports_colors() {
            return Err(LspError::Protocol(
                "the server does not say which colours the document uses".to_owned(),
            ));
        }
        self.request_document(
            DocumentQuery::Colors,
            "textDocument/documentColor",
            json!({ "textDocument": TextDocumentIdentifier { uri: uri.to_owned() } }),
        )
    }

    /// Sends a request about a document, and says where the answer goes.
    fn request_document(
        &self,
        query: DocumentQuery,
        method: &str,
        params: Value,
    ) -> Result<i64, LspError> {
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(id, Pending::Document(query, self.document_sender.clone()));
        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        if let Err(error) = self.write(&message) {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&id);
            return Err(error);
        }
        Ok(id)
    }

    /// Asks the server about the places of things.
    ///
    /// The four questions have the same shape, so they share one way in.
    fn request_places(
        &self,
        query: PlaceQuery,
        method: &str,
        uri: &str,
        position: Position,
    ) -> Result<i64, LspError> {
        let id = self.next_id();
        self.pending
            .lock()
            .expect("the pending lock is not poisoned")
            .insert(id, Pending::Places(query, self.place_sender.clone()));

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": {
                "textDocument": TextDocumentIdentifier { uri: uri.to_owned() },
                "position": position,
            },
        });
        if let Err(error) = self.write(&message) {
            self.pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&id);
            return Err(error);
        }
        Ok(id)
    }

    /// The answers of the requests about a document that arrived since the
    /// last call.
    ///
    /// The answer is the raw value of the server: the four lists are read
    /// where they are used.
    pub fn drain_documents(&self) -> Vec<(DocumentQuery, Result<Value, LspError>)> {
        self.documents.try_iter().collect()
    }

    /// Returns every event that arrived since the last call.
    pub fn drain_events(&self) -> Vec<LspEvent> {
        self.events.try_iter().collect()
    }

    /// Returns the completions that arrived since the last call.
    pub fn drain_completions(&self) -> Vec<(i64, CompletionList)> {
        self.completions.try_iter().collect()
    }

    /// Returns the answers of the ordinary requests that arrived since the
    /// last call.
    ///
    /// The answers that came back as an error are left out: the caller asked
    /// for something, and there is nothing to show.
    pub fn drain_responses(&self) -> Vec<Value> {
        self.responses
            .try_iter()
            .filter_map(|answer| answer.ok())
            .collect()
    }

    /// Returns the answers of the formatting requests that arrived since the
    /// last call.
    pub fn drain_formattings(&self) -> Vec<Result<Vec<TextEdit>, LspError>> {
        self.formattings.try_iter().collect()
    }

    /// Returns the answers of the rename requests that arrived since the last
    /// call.
    pub fn drain_renames(&self) -> Vec<Result<WorkspaceEdit, LspError>> {
        self.renames.try_iter().collect()
    }

    /// Returns the answers of the on-type formatting requests that arrived
    /// since the last call.
    pub fn drain_on_type_formattings(&self) -> Vec<Result<Vec<TextEdit>, LspError>> {
        self.on_type_formattings.try_iter().collect()
    }

    /// Returns the answers of the prepare-rename requests that arrived since
    /// the last call.
    pub fn drain_prepare_renames(&self) -> Vec<Result<Option<Range>, LspError>> {
        self.prepare_renames.try_iter().collect()
    }

    /// Returns the answers of the document symbol requests that arrived since
    /// the last call.
    pub fn drain_document_symbols(&self) -> Vec<Result<Vec<DocumentSymbol>, LspError>> {
        self.document_symbols.try_iter().collect()
    }

    /// Returns the answers of the workspace symbol requests that arrived since
    /// the last call.
    pub fn drain_workspace_symbols(&self) -> Vec<Result<Vec<SymbolInformation>, LspError>> {
        self.workspace_symbols.try_iter().collect()
    }

    /// Returns the answers of the requests that ask for places.
    ///
    /// The question is carried with the answer: where a thing is made is not
    /// where it is used.
    pub fn drain_places(&self) -> Vec<(PlaceQuery, Result<Vec<Location>, LspError>)> {
        self.places.try_iter().collect()
    }

    /// Returns the answers of the document highlight requests that arrived
    /// since the last call.
    pub fn drain_highlights(&self) -> Vec<Result<Vec<DocumentHighlight>, LspError>> {
        self.highlights.try_iter().collect()
    }

    /// The characters the server wants to hear about when a character is typed.
    ///
    /// The list is empty when the server does not do this: the editor then
    /// does not ask it at all.
    pub fn on_type_triggers(&self) -> Vec<String> {
        self.abilities().on_type_triggers
    }

    /// The characters that make the server offer its completions.
    ///
    /// The list is empty when the server does not name any: the editor then
    /// asks for the completions only when the person asks for them.
    pub fn completion_trigger_characters(&self) -> Vec<String> {
        self.abilities().completion_triggers
    }

    /// Whether the server wants to hear about a character that was typed.
    pub fn wants_the_character(&self, character: &str) -> bool {
        self.abilities().wants_the_character(character)
    }

    /// Whether the server can say whether a place can be renamed.
    pub fn supports_prepare_rename(&self) -> bool {
        self.abilities().prepare_rename
    }

    /// Returns the answers of the code action requests that arrived since the
    /// last call.
    pub fn drain_code_actions(&self) -> Vec<Result<Vec<CodeAction>, LspError>> {
        self.code_actions.try_iter().collect()
    }

    /// Returns the answers of the requests that asked for the whole of one
    /// thing the server offers to do.
    pub fn drain_resolved_code_actions(&self) -> Vec<Result<CodeAction, LspError>> {
        self.resolved_code_actions.try_iter().collect()
    }

    /// Returns the answers of the commands that arrived since the last call.
    pub fn drain_commands(&self) -> Vec<Result<Value, LspError>> {
        self.commands.try_iter().collect()
    }

    /// Returns the answers of the semantic token requests that arrived since
    /// the last call.
    ///
    /// An answer that could not be read is an error and not an empty list:
    /// a file without tokens and an answer that is not the one that was
    /// asked for are two different things.
    pub fn drain_semantic_tokens(&self) -> Vec<Result<SemanticTokens, LspError>> {
        self.semantic_tokens.try_iter().collect()
    }

    /// Returns the answers of the signature help requests that arrived since
    /// the last call.
    pub fn drain_signature_helps(&self) -> Vec<Result<SignatureHelp, LspError>> {
        self.signature_helps.try_iter().collect()
    }

    /// Returns the answers of the code lens requests that arrived since the
    /// last call.
    pub fn drain_code_lenses(&self) -> Vec<Result<Vec<CodeLens>, LspError>> {
        self.code_lenses.try_iter().collect()
    }

    /// Returns the items that arrived since the last call, with the whole
    /// text about them.
    pub fn drain_resolved_items(&self) -> Vec<Result<CompletionItem, LspError>> {
        self.resolved_items.try_iter().collect()
    }

    /// What the server said it can do when it was greeted.
    ///
    /// A server that has not answered the handshake yet can do nothing.
    pub fn abilities(&self) -> Abilities {
        self.abilities.get().cloned().unwrap_or_default()
    }

    /// The legend of the semantic tokens the server paints with.
    ///
    /// The numbers of the tokens mean nothing without it, so the editor
    /// asks for the tokens only when the server has one.
    pub fn semantic_tokens_legend(&self) -> Option<&SemanticTokensLegend> {
        self.abilities.get()?.semantic_tokens.as_ref()
    }

    /// Whether the server paints the tokens of a document.
    pub fn supports_semantic_tokens(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_semantic_tokens())
    }

    /// Whether the server can say what a call looks like.
    pub fn supports_signature_help(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_signature_help())
    }

    /// Whether the server offers lenses above the code.
    pub fn supports_code_lens(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_code_lens())
    }

    /// Whether the server can say more about an item of a completion list.
    pub fn supports_completion_resolve(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_completion_resolve())
    }

    /// Whether the server can say more about a thing it offers to do.
    pub fn supports_code_action_resolve(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_code_action_resolve())
    }

    /// Whether the server can list the symbols of a document.
    pub fn supports_document_symbols(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_document_symbols())
    }

    /// Whether the server can look for symbols in the workspace.
    pub fn supports_workspace_symbols(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_workspace_symbols())
    }

    /// Whether the server can say where a thing is made.
    pub fn supports_definitions(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_definitions())
    }

    /// Whether the server can say where the type of a thing is made.
    pub fn supports_type_definitions(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_type_definitions())
    }

    /// Whether the server can say where a thing is carried out.
    pub fn supports_implementations(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_implementations())
    }

    /// Whether the server can say where a thing is used.
    pub fn supports_references(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_references())
    }

    /// Whether the server can say which places of a document hold the same
    /// word.
    pub fn supports_document_highlights(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_document_highlights())
    }

    /// Whether the server formats a whole document.
    pub fn supports_formatting(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_formatting())
    }

    /// Whether the server points at the places a document links to.
    pub fn supports_document_links(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_document_links())
    }

    /// Whether the server says which parts of a document can be folded.
    pub fn supports_folding_ranges(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_folding_ranges())
    }

    /// Whether the server says which part of a document the caret is in.
    pub fn supports_selection_ranges(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_selection_ranges())
    }

    /// Whether the server says which colours a document paints with.
    pub fn supports_colors(&self) -> bool {
        self.abilities
            .get()
            .is_some_and(|abilities| abilities.supports_colors())
    }

    /// The next id of a request.
    fn next_id(&self) -> i64 {
        let mut next = self
            .next_id
            .lock()
            .expect("the request id lock is not poisoned");
        let id = *next;
        *next += 1;
        id
    }

    /// Sends a notification.
    fn notify(&self, method: &str, params: Value) -> Result<(), LspError> {
        let message = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        self.write(&message)
    }

    fn write(&self, message: &Value) -> Result<(), LspError> {
        write_frame(&self.stdin, message)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        // Closing stdin lets the server shut down on its own.
        if let Ok(mut guard) = self.stdin.lock() {
            guard.take();
        }
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

/// Says hello to the server and waits for its answer.
fn handshake(
    stdin: &Arc<Mutex<Option<ChildStdin>>>,
    pending: &Arc<Mutex<HashMap<i64, Pending>>>,
    next_id: &Arc<Mutex<i64>>,
    ready: &Arc<AtomicBool>,
    waiting: &Arc<Mutex<Option<Waiting>>>,
    abilities: &Arc<OnceLock<Abilities>>,
    root: &Path,
) {
    let id = {
        let mut next = next_id.lock().expect("the request id lock is not poisoned");
        let id = *next;
        *next += 1;
        id
    };
    let (sender, receiver) = channel();
    pending
        .lock()
        .expect("the pending lock is not poisoned")
        .insert(id, Pending::Answer(sender));

    let root_uri = crate::protocol::file_uri(root);
    let message = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "initialize",
        "params": {
            "processId": std::process::id(),
            "clientInfo": { "name": "CodeWeaver" },
            "rootUri": root_uri,
            "capabilities": {
                "textDocument": {
                    "publishDiagnostics": { "relatedInformation": true },
                    "completion": { "completionItem": { "snippetSupport": true } },
                    "inlayHint": { "dynamicRegistration": false }
                },
                "workspace": { "workspaceFolders": true }
            }
        },
    });
    if write_frame(stdin, &message).is_err() {
        return;
    }

    // The answer comes back through the reader thread, which resolves the
    // request.
    let Ok(Ok(answer)) = receiver.recv() else {
        return;
    };

    // The server says how it wants to be told about changes, and what it can
    // do: the characters it wants to hear about when a character is typed,
    // and whether it can say whether a place can be renamed.
    if let Ok(result) = serde_json::from_value::<crate::protocol::InitializeResult>(answer) {
        let capabilities = result.capabilities;
        // The three things the server says it can do about the code itself
        // are the tokens it paints, the help it gives about a call, and the
        // lenses it offers above it.
        let read = Abilities {
            semantic_tokens: capabilities.semantic_tokens_legend(),
            signature_help: capabilities.supports_signature_help(),
            code_lens: capabilities.supports_code_lens(),
            completion_resolve: capabilities.supports_completion_resolve(),
            code_action_resolve: capabilities.supports_code_action_resolve(),
            document_symbols: capabilities.supports_document_symbols(),
            workspace_symbols: capabilities.supports_workspace_symbols(),
            definitions: capabilities.supports_definitions(),
            type_definitions: capabilities.supports_type_definitions(),
            implementations: capabilities.supports_implementations(),
            references: capabilities.supports_references(),
            document_highlights: capabilities.supports_document_highlights(),
            formatting: capabilities.supports_document_formatting(),
            document_links: capabilities.supports_document_links(),
            folding_ranges: capabilities.supports_folding_ranges(),
            selection_ranges: capabilities.supports_selection_ranges(),
            colors: capabilities.supports_colors(),
            sync_kind: capabilities.text_document_sync,
            inlay_hints: matches!(
                capabilities.inlay_hint_provider,
                Some(Value::Bool(true) | Value::Object(_))
            ),
            on_type_triggers: capabilities
                .document_on_type_formatting_provider
                .as_ref()
                .map(|options| options.triggers())
                .unwrap_or_default(),
            completion_triggers: capabilities.completion_trigger_characters(),
            prepare_rename: capabilities
                .rename_provider
                .as_ref()
                .and_then(|options| options.prepare_provider)
                .unwrap_or(false),
        };
        // The server says this once, and it does not say it again.
        let _ = abilities.set(read);
    }

    let _ = write_frame(
        stdin,
        &json!({
            "jsonrpc": "2.0",
            "method": "initialized",
            "params": {
                "workspaceFolders": [{
                    "uri": root_uri,
                    "name": root.file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_else(|| root.to_string_lossy().to_string()),
                }],
            },
        }),
    );
    ready.store(true, Ordering::SeqCst);

    // A document that was opened before the handshake was done goes now, with
    // the text it has then: the server has not seen any text before.
    let document = waiting
        .lock()
        .expect("the waiting lock is not poisoned")
        .take();
    if let Some(document) = document {
        let _ = write_frame(
            stdin,
            &json!({
                "jsonrpc": "2.0",
                "method": "textDocument/didOpen",
                "params": {
                    "textDocument": TextDocumentItem {
                        uri: document.uri,
                        language_id: document.language_id,
                        version: document.version,
                        text: document.text,
                    },
                },
            }),
        );
    }
}

/// Reads frames from the server until it closes its output.
fn read_loop(
    stdout: std::process::ChildStdout,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    pending: Arc<Mutex<HashMap<i64, Pending>>>,
    events: Sender<LspEvent>,
    running: Arc<AtomicBool>,
    errors: Arc<Mutex<Vec<String>>>,
    wake: WakeSlot,
) {
    let mut reader = BufReader::new(stdout);
    let mut frames = FrameReader::content_length();
    let mut chunk = [0u8; 8192];

    loop {
        let read = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(_) => break,
        };
        for frame in frames.push(&chunk[..read]) {
            dispatch(&frame, &stdin, &pending, &events);
            wake_owner(&wake);
        }
    }

    running.store(false, Ordering::SeqCst);
    // Fail every request that is still waiting, so callers do not hang.
    let mut pending = pending.lock().expect("the pending lock is not poisoned");
    for (_, entry) in pending.drain() {
        match entry {
            Pending::Answer(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::Formatting(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::Rename(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::OnTypeFormatting(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::PrepareRename(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::CodeActions(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::ResolvedCodeAction(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::Command(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::SemanticTokens(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::SignatureHelp(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::CodeLenses(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::ResolvedItem(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::DocumentSymbols(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::WorkspaceSymbols(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::Places(query, sender) => {
                let _ = sender.send((query, Err(LspError::Closed)));
            }
            Pending::Highlights(sender) => {
                let _ = sender.send(Err(LspError::Closed));
            }
            Pending::Document(query, sender) => {
                let _ = sender.send((query, Err(LspError::Closed)));
            }
            Pending::Completion(_) => {}
        }
    }
    let reason = {
        let errors = errors.lock().expect("the error lock is not poisoned");
        let tail = errors.join("\n");
        if tail.is_empty() {
            "the language server closed its output".to_owned()
        } else {
            format!("the language server closed its output:\n{tail}")
        }
    };
    let _ = events.send(LspEvent::Disconnected { reason });
    wake_owner(&wake);
}

fn wake_owner(wake: &WakeSlot) {
    let callback = wake.lock().expect("the wake lock is not poisoned").clone();
    if let Some(callback) = callback {
        callback();
    }
}

/// Keeps the last lines the server wrote to its error output.
fn read_errors(mut stderr: std::process::ChildStderr, errors: Arc<Mutex<Vec<String>>>) {
    let reader = BufReader::new(&mut stderr);
    for line in reader.lines().map_while(Result::ok) {
        let mut errors = errors.lock().expect("the error lock is not poisoned");
        errors.push(line);
        if errors.len() > 40 {
            errors.remove(0);
        }
    }
}

/// Handles one decoded frame.
fn dispatch(
    frame: &str,
    stdin: &Arc<Mutex<Option<ChildStdin>>>,
    pending: &Arc<Mutex<HashMap<i64, Pending>>>,
    events: &Sender<LspEvent>,
) {
    let Ok(message) = serde_json::from_str::<Value>(frame) else {
        let _ = events.send(LspEvent::Disconnected {
            reason: format!("the language server sent a malformed message: {frame}"),
        });
        return;
    };

    let id = message.get("id").and_then(|id| id.as_i64());
    let method = message.get("method").and_then(|method| method.as_str());

    match (id, method) {
        // A response to one of our requests.
        (Some(id), None) => {
            let entry = pending
                .lock()
                .expect("the pending lock is not poisoned")
                .remove(&id);
            let Some(entry) = entry else {
                return;
            };
            let outcome = if let Some(error) = message.get("error") {
                Err(LspError::Remote {
                    code: error
                        .get("code")
                        .and_then(|code| code.as_i64())
                        .unwrap_or(0),
                    message: error
                        .get("message")
                        .and_then(|message| message.as_str())
                        .unwrap_or("unknown error")
                        .to_owned(),
                })
            } else {
                Ok(message.get("result").cloned().unwrap_or(Value::Null))
            };
            // A completion is not a JSON-RPC result but a list of items, so
            // it goes into its own way in.
            match entry {
                Pending::Completion(completion) => {
                    if let Ok(value) = outcome {
                        let _ = completion.send((id, completion_list(value)));
                    }
                }
                Pending::Formatting(sender) => {
                    let _ = sender.send(outcome.and_then(text_edits));
                }
                Pending::Rename(sender) => {
                    let _ = sender.send(outcome.and_then(workspace_edit));
                }
                Pending::OnTypeFormatting(sender) => {
                    let _ = sender.send(outcome.and_then(text_edits));
                }
                Pending::PrepareRename(sender) => {
                    let _ = sender.send(outcome.map(crate::protocol::read_prepare_rename));
                }
                Pending::CodeActions(sender) => {
                    let _ = sender.send(outcome.and_then(code_actions));
                }
                Pending::ResolvedCodeAction(sender) => {
                    let _ = sender.send(outcome.and_then(one_code_action));
                }
                Pending::Command(sender) => {
                    let _ = sender.send(outcome);
                }
                Pending::SemanticTokens(sender) => {
                    let _ = sender.send(outcome.and_then(|value| {
                        crate::protocol::read_semantic_tokens(value).map_err(LspError::Protocol)
                    }));
                }
                Pending::SignatureHelp(sender) => {
                    let _ = sender.send(outcome.and_then(|value| {
                        crate::protocol::read_signature_help(value).map_err(LspError::Protocol)
                    }));
                }
                Pending::CodeLenses(sender) => {
                    let _ = sender.send(outcome.and_then(|value| {
                        crate::protocol::read_code_lenses(value).map_err(LspError::Protocol)
                    }));
                }
                Pending::ResolvedItem(sender) => {
                    let _ = sender.send(outcome.and_then(|value| {
                        serde_json::from_value(value)
                            .map_err(|error| LspError::Protocol(error.to_string()))
                    }));
                }
                Pending::DocumentSymbols(sender) => {
                    let _ = sender.send(outcome.and_then(|value| {
                        crate::protocol::read_document_symbols(value).map_err(LspError::Protocol)
                    }));
                }
                Pending::WorkspaceSymbols(sender) => {
                    let _ = sender.send(outcome.and_then(|value| {
                        crate::protocol::read_workspace_symbols(value).map_err(LspError::Protocol)
                    }));
                }
                Pending::Places(query, sender) => {
                    let _ = sender.send((
                        query,
                        outcome.and_then(|value| {
                            crate::protocol::read_locations(value).map_err(LspError::Protocol)
                        }),
                    ));
                }
                Pending::Highlights(sender) => {
                    let _ = sender.send(outcome.and_then(|value| {
                        crate::protocol::read_document_highlights(value).map_err(LspError::Protocol)
                    }));
                }
                Pending::Document(query, sender) => {
                    // The answer is read where it is used: the four lists are
                    // read into their own shapes there, and a list that cannot
                    // be read is said out loud there too.
                    let _ = sender.send((query, outcome));
                }
                Pending::Answer(sender) => {
                    let _ = sender.send(outcome);
                }
            }
        }
        // A request from the server. It gets an empty answer, so that the
        // server carries on with what it was doing.
        (Some(id), Some(_)) => {
            let answer = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": [],
            });
            let _ = write_frame(stdin, &answer);
        }
        // A notification.
        (None, Some(method)) => {
            if method == "textDocument/publishDiagnostics" {
                let Some(params) = message.get("params") else {
                    return;
                };
                let Some(uri) = params.get("uri").and_then(|uri| uri.as_str()) else {
                    return;
                };
                let diagnostics = params
                    .get("diagnostics")
                    .and_then(|items| serde_json::from_value(items.clone()).ok())
                    .unwrap_or_default();
                let _ = events.send(LspEvent::Diagnostics {
                    uri: uri.to_owned(),
                    diagnostics,
                });
            } else if method == "window/showMessage" {
                let text = message
                    .get("params")
                    .and_then(|params| params.get("message"))
                    .and_then(|message| message.as_str())
                    .unwrap_or_default();
                let _ = events.send(LspEvent::Message {
                    text: text.to_owned(),
                });
            }
        }
        (None, None) => {}
    }
}

/// Writes a frame to the server.
fn write_frame(stdin: &Arc<Mutex<Option<ChildStdin>>>, message: &Value) -> Result<(), LspError> {
    let text =
        serde_json::to_string(message).map_err(|error| LspError::Protocol(error.to_string()))?;
    let mut guard = stdin.lock().expect("the stdin lock is not poisoned");
    let stdin = guard.as_mut().ok_or(LspError::Closed)?;
    stdin
        .write_all(&serialize(&text, Framing::ContentLength))
        .and_then(|()| stdin.flush())
        .map_err(LspError::Write)
}

/// The answer of a completion request, in the editor's own shape.
///
/// The server may answer with a list or with an array of items.
fn completion_list(value: Value) -> CompletionList {
    if let Some(items) = value.get("items").and_then(|items| items.as_array()) {
        return CompletionList {
            is_incomplete: value
                .get("isIncomplete")
                .and_then(|value| value.as_bool())
                .unwrap_or(false),
            items: items
                .iter()
                .filter_map(|item| serde_json::from_value(item.clone()).ok())
                .collect(),
            // The list may say the same thing for all of its items instead
            // of saying it again and again.
            item_defaults: value
                .get("itemDefaults")
                .and_then(|defaults| serde_json::from_value(defaults.clone()).ok()),
        };
    }
    CompletionList {
        is_incomplete: false,
        items: serde_json::from_value(value).unwrap_or_default(),
        item_defaults: None,
    }
}

/// The answer of a formatting request, in the editor's own shape.
///
/// The server answers with a list of edits, or with nothing at all when the
/// document is already the way the server would lay it out. An answer that
/// cannot be read is an error, not an empty list: a file that was not
/// formatted and a file that was formatted into nothing are two different
/// things.
fn text_edits(value: Value) -> Result<Vec<TextEdit>, LspError> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    serde_json::from_value(value).map_err(|error| {
        LspError::Protocol(format!(
            "the server answered with edits that could not be read: {error}"
        ))
    })
}

/// The answer of a request that changes files, in the editor's own shape.
///
/// The two shapes of the answer are read in the protocol module, so that the
/// renaming and the code actions are understood in the same way.
fn workspace_edit(value: Value) -> Result<WorkspaceEdit, LspError> {
    crate::protocol::read_workspace_edit(value).map_err(LspError::Protocol)
}

/// The answer of a code action request, in the editor's own shape.
///
/// The server answers with a list of actions. An older server answers with a
/// list of commands instead: a command with a title is an action that has no
/// edit of its own, and it is understood as one.
fn code_actions(value: Value) -> Result<Vec<CodeAction>, LspError> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    let entries = value.as_array().ok_or_else(|| {
        LspError::Protocol(
            "the server answered with code actions that could not be read".to_owned(),
        )
    })?;
    let mut actions = Vec::with_capacity(entries.len());
    for entry in entries {
        let action = match serde_json::from_value::<CodeAction>(entry.clone()) {
            Ok(action) => action,
            Err(_) => {
                // The older shape: a title and the name of a command.
                let command: ServerCommand =
                    serde_json::from_value(entry.clone()).map_err(|error| {
                        LspError::Protocol(format!(
                            "the server answered with a code action that could not be read: {error}"
                        ))
                    })?;
                CodeAction {
                    title: command.title.clone(),
                    kind: None,
                    edit: None,
                    command: Some(command),
                    disabled: None,
                    data: None,
                }
            }
        };
        actions.push(action);
    }
    Ok(actions)
}

/// The server answers with the one thing it was asked to say more about.
///
/// An answer that is a list of one thing is the same thing: some servers
/// answer that way.
fn one_code_action(value: Value) -> Result<CodeAction, LspError> {
    if let Some(entries) = value.as_array() {
        let Some(first) = entries.first() else {
            return Err(LspError::Protocol(
                "the server answered with nothing about the thing it was asked about".to_owned(),
            ));
        };
        return serde_json::from_value::<CodeAction>(first.clone()).map_err(|error| {
            LspError::Protocol(format!(
                "the server answered with a code action that could not be read: {error}"
            ))
        });
    }
    serde_json::from_value::<CodeAction>(value).map_err(|error| {
        LspError::Protocol(format!(
            "the server answered with a code action that could not be read: {error}"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::InitializeResult;
    use std::sync::atomic::AtomicBool;

    /// The abilities of a server that says what it can do.
    fn abilities_of(capabilities: &str) -> Abilities {
        let answer = format!(r#"{{"capabilities":{capabilities}}}"#);
        let result: InitializeResult = serde_json::from_str(&answer).expect("the answer is read");
        Abilities {
            semantic_tokens: result.capabilities.semantic_tokens_legend(),
            signature_help: result.capabilities.supports_signature_help(),
            code_lens: result.capabilities.supports_code_lens(),
            code_action_resolve: result.capabilities.supports_code_action_resolve(),
            ..Abilities::default()
        }
    }

    #[test]
    fn queued_protocol_data_wakes_the_owner() {
        let woke = Arc::new(AtomicBool::new(false));
        let callback_woke = Arc::clone(&woke);
        let wake: WakeSlot = Arc::new(Mutex::new(Some(Arc::new(move || {
            callback_woke.store(true, Ordering::Release);
        }))));

        wake_owner(&wake);

        assert!(woke.load(Ordering::Acquire));
    }

    #[test]
    fn a_server_that_paints_tokens_is_asked_for_them() {
        let abilities = abilities_of(
            r#"{"semanticTokensProvider":{"legend":{"tokenTypes":["keyword"],"tokenModifiers":[]}}}"#,
        );
        assert!(abilities.supports_semantic_tokens());
        let legend = abilities
            .semantic_tokens_legend()
            .expect("the server says what it paints");
        assert_eq!(legend.token_types, vec!["keyword"]);
    }

    #[test]
    fn the_variables_of_a_server_are_kept() {
        let plain = ServerConfig::new("rust-analyzer", Vec::new());
        assert!(
            plain.env.is_empty(),
            "a server of the editor is given nothing of its own"
        );
        let declared = ServerConfig::with_env(
            "server.exe",
            vec!["--stdio".to_owned()],
            vec![("ONE_TOKEN".to_owned(), "abc".to_owned())],
        );
        assert_eq!(declared.program, "server.exe");
        assert_eq!(declared.args, vec!["--stdio".to_owned()]);
        assert_eq!(
            declared.env,
            vec![("ONE_TOKEN".to_owned(), "abc".to_owned())],
            "the server is given the variables it was declared with"
        );
    }

    #[test]
    fn a_server_that_paints_tokens_without_a_legend_is_not_asked_for_them() {
        // The numbers of the tokens cannot be read without the legend.
        let abilities = abilities_of(r#"{"semanticTokensProvider":true}"#);
        assert!(!abilities.supports_semantic_tokens());
    }

    #[test]
    fn a_server_that_says_nothing_is_asked_for_nothing() {
        let abilities = abilities_of("{}");
        assert!(!abilities.supports_semantic_tokens());
        assert!(!abilities.supports_signature_help());
        assert!(!abilities.supports_code_lens());
    }

    #[test]
    fn the_server_says_whether_it_gives_help_and_lenses() {
        let abilities = abilities_of(
            r#"{"signatureHelpProvider":true,"codeLensProvider":{"resolveProvider":false}}"#,
        );
        assert!(abilities.supports_signature_help());
        assert!(abilities.supports_code_lens());
    }

    #[test]
    fn the_server_says_whether_it_says_more_about_a_thing_it_offers() {
        let abilities = abilities_of(r#"{"codeActionProvider":{"resolveProvider":true}}"#);
        assert!(abilities.supports_code_action_resolve());
        let abilities = abilities_of(r#"{"codeActionProvider":true}"#);
        assert!(!abilities.supports_code_action_resolve());
    }

    #[test]
    fn a_thing_the_server_kept_to_itself_has_to_be_asked_for_again() {
        let action: CodeAction =
            serde_json::from_str(r#"{"title":"慢慢来","kind":"quickfix","data":{"id":7}}"#)
                .expect("the action is read");
        assert!(action.needs_resolving());
        let action: CodeAction =
            serde_json::from_str(r#"{"title":"马上做","kind":"quickfix"}"#).expect("read");
        assert!(!action.needs_resolving());
    }

    #[test]
    fn the_answer_about_one_thing_is_read_whether_it_comes_alone_or_in_a_list() {
        let action = one_code_action(serde_json::json!({
            "title": "慢慢来",
            "kind": "quickfix",
            "edit": { "changes": { "file:///a.rs": [] } }
        }))
        .expect("the answer is read");
        assert_eq!(action.title, "慢慢来");
        assert!(action.edit.is_some());

        let action = one_code_action(serde_json::json!([
            { "title": "慢慢来", "kind": "quickfix" }
        ]))
        .expect("the answer is read");
        assert_eq!(action.title, "慢慢来");
    }

    #[test]
    fn an_answer_that_is_nothing_is_an_error() {
        assert!(one_code_action(serde_json::json!([])).is_err());
    }
}
