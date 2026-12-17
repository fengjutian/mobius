//! One open document, and everything that belongs to it.
//!
//! The editor used to have exactly one document: the text, the view of it and
//! the highlights were fields of the window. With more than one file open at a
//! time, all of that belongs to the *file*, not to the window — so it lives
//! here, and the window keeps a list of panes.
//!
//! A pane owns:
//!
//! - the text and its history (`Editor`),
//! - the file on disk, when there is one (`Document`),
//! - the scroll position and the layout of the text (`EditorView`),
//! - the highlighter, which runs on a thread of its own (`SyntaxWorker`),
//! - what the language server said about the document.

use std::ops::Range;

use mobius_editor_core::Editor;
use mobius_syntax::{BracketMatch, Foldable, Highlight, HighlightPolicy, LanguageId, SyntaxWorker};
use mobius_text::BufferVersion;
use mobius_workbench::TabId;
use mobius_workspace::Document;

use crate::breadcrumbs;
use crate::editor_view::{DiagnosticAnnotation, EditorView, Mark};
use crate::folding::Folds;
use crate::multicursor::ColumnSelection;

/// One open document.
pub struct EditorPane {
    /// The tab this pane belongs to.
    pub tab: TabId,
    /// The text of the document and the history of the changes to it.
    pub editor: Editor,
    /// The file on disk, when the document has one.
    pub document: Option<Document>,
    /// The scroll position and the layout of the text.
    pub view: EditorView,
    /// The highlighter, on a thread of its own.
    pub syntax: SyntaxWorker,
    /// The sizes at which the highlighter gives up.
    ///
    /// The policy is kept here as well as in the worker: the pane has to
    /// decide whether a file is too big *before* it copies the text over, and
    /// the worker has to decide again on its own thread. The two are always
    /// the same.
    pub policy: HighlightPolicy,
    /// The highlights of the last answer of the highlighter.
    pub highlights: Vec<Highlight>,
    /// Whether the document is too big to be highlighted.
    pub degraded: bool,
    /// What the language server found wrong in the document.
    pub marks: Vec<Mark>,
    /// Diagnostic messages shown at the end of their source lines.
    pub annotations: Vec<DiagnosticAnnotation>,
    /// How many of the marks are errors.
    pub errors: usize,
    /// How many of the marks are warnings.
    pub warnings: usize,
    /// The URI of the document.
    ///
    /// It is known from the moment the file is opened: whether a file is
    /// open is a question about the file, not about the language server.
    pub document_uri: Option<String>,
    /// The version the language server was told about.
    pub server_version: Option<u64>,
    /// The version and the range the highlighter was last asked about.
    ///
    /// The highlighter is asked again when the text or the visible part
    /// changed; a scroll is a new range, a keystroke is a new version.
    ///
    /// The third part of the key is the caret, and only when it is next to a
    /// bracket: a caret in the middle of a word has nothing to do with
    /// brackets, and asking about it would copy the whole document for
    /// nothing.
    pub asked: Option<(BufferVersion, Range<usize>, Option<usize>)>,
    /// The bracket next to the caret, and the one that goes with it.
    ///
    /// It is found on the highlighter's own thread, because the answer is a
    /// fact about the syntax tree. The mate of the bracket may be missing: a
    /// bracket that is alone in the text is a mistake, and the editor says so.
    pub bracket: Option<BracketMatch>,
    /// The regions of the document that are folded.
    ///
    /// The state of a fold belongs to the file: two columns show two files,
    /// and each of them folds its own.
    pub folds: Folds,
    /// The regions of the document that can be folded.
    ///
    /// They are found on the highlighter's own thread, because they are a
    /// fact about the syntax tree.
    pub foldables: Vec<Foldable>,
    /// The pieces of the path of this file.
    ///
    /// The path belongs to the file and not to the window: two columns show
    /// two files, and each of them has its own path above the text.
    pub crumbs: Vec<breadcrumbs::Crumb>,
    /// The symbols of the document, as the language server says them.
    ///
    /// They are what the row above the text shows after the path: the file,
    /// then the type, then the function. A server that does not say them
    /// leaves the row as the path.
    pub symbols: Vec<mobius_lsp::protocol::DocumentSymbol>,
    /// The line the symbols of the crumbs were worked out for.
    ///
    /// The caret moves with every key; the crumbs are worked out again only
    /// when the line under it changes.
    pub crumb_line: Option<usize>,
    /// The parts of the document the language server says can be folded.
    ///
    /// They are the lines of the parts, counted from zero. The parts the
    /// syntax tree gives and the ones the server gives are both foldable: a
    /// server that knows better than the tree adds to what the tree says.
    pub server_folds: Vec<(usize, usize)>,
    /// The places a document links to, as the server says them.
    pub links: Vec<mobius_lsp::protocol::DocumentLink>,
    /// The colours the document paints with, as the server says them.
    pub colors: Vec<mobius_lsp::protocol::ColorInformation>,
    /// The parts the caret was in when the server was asked.
    ///
    /// The first is the smallest part and the last is the whole document.
    /// They are kept with the version of the text they are about: a chain
    /// from an older text does not fit the text that is there now.
    pub selection_chain: Option<(u64, Vec<mobius_lsp::protocol::Range>)>,
    /// The colour the state line is showing for the place of the caret.
    ///
    /// A colour is said once, when the caret comes onto it: a line that says
    /// the same colour on every move is a line that stopped being read.
    pub shown_color: Option<(u8, u8, u8, u8)>,
    /// The box of text that is being selected, when there is one.
    ///
    /// A box is the same columns of several lines. It belongs to the file:
    /// the box of one file is not the box of another.
    pub column: Option<ColumnSelection>,
    /// Whether the box of text is being pulled by the mouse right now.
    ///
    /// The box itself stays after the mouse is let go — the person may go on
    /// with the keys — but the pull itself only lasts while the button is
    /// down.
    pub column_drag: bool,
    /// The places of the document that hold the same word as the one at the
    /// caret.
    ///
    /// The language server says which places those are. They belong to the
    /// file: two columns show two files, and each of them lights up its own
    /// word.
    pub occurrences: Vec<Range<usize>>,
    /// Whether the file is too big to be edited.
    ///
    /// A file that is too big for the editor to work on is opened read-only:
    /// the person can read it and search in it, but the editor does not let
    /// them change a file that it cannot really keep up with.
    pub read_only: bool,
    /// Whether the project keeps this file out.
    ///
    /// A file that `.gitignore` says is not part of the project is still
    /// shown and still edited, but it may not leave the machine: a snapshot
    /// of the context that holds one is marked as one that stays here.
    pub kept_out: bool,
}

impl EditorPane {
    /// A pane for a document that is not on disk yet.
    pub fn scratch(tab: TabId, language: Option<LanguageId>) -> Self {
        EditorPane {
            tab,
            editor: Editor::new(""),
            document: None,
            view: EditorView::new(),
            syntax: SyntaxWorker::new(language),
            policy: HighlightPolicy::default(),
            highlights: Vec::new(),
            degraded: false,
            marks: Vec::new(),
            annotations: Vec::new(),
            errors: 0,
            warnings: 0,
            document_uri: None,
            server_version: None,
            asked: None,
            bracket: None,
            folds: Folds::default(),
            foldables: Vec::new(),
            crumbs: Vec::new(),
            symbols: Vec::new(),
            crumb_line: None,
            server_folds: Vec::new(),
            links: Vec::new(),
            colors: Vec::new(),
            selection_chain: None,
            shown_color: None,
            column: None,
            column_drag: false,
            occurrences: Vec::new(),
            read_only: false,
            kept_out: false,
        }
    }

    /// A pane for a file that was opened.
    pub fn opened(tab: TabId, document: Document, language: Option<LanguageId>) -> Self {
        let editor = Editor::new(document.saved_text());
        Self::with_document(tab, document, editor, language)
    }

    pub(crate) fn with_document(
        tab: TabId,
        document: Document,
        editor: Editor,
        language: Option<LanguageId>,
    ) -> Self {
        // The document has its address from the start: the editor has to know
        // which files are open even when no language server is running.
        let document_uri = Some(mobius_lsp::protocol::file_uri(document.path()));
        let kept_out = crate::context::is_kept_out(document.path());
        EditorPane {
            tab,
            editor,
            document: Some(document),
            view: EditorView::new(),
            syntax: SyntaxWorker::new(language),
            policy: HighlightPolicy::default(),
            highlights: Vec::new(),
            degraded: false,
            marks: Vec::new(),
            annotations: Vec::new(),
            errors: 0,
            warnings: 0,
            document_uri,
            server_version: None,
            asked: None,
            bracket: None,
            folds: Folds::default(),
            foldables: Vec::new(),
            crumbs: Vec::new(),
            symbols: Vec::new(),
            crumb_line: None,
            server_folds: Vec::new(),
            links: Vec::new(),
            colors: Vec::new(),
            selection_chain: None,
            shown_color: None,
            column: None,
            column_drag: false,
            occurrences: Vec::new(),
            read_only: false,
            kept_out,
        }
    }

    /// Sets the sizes at which the highlighter gives up.
    ///
    /// The new limits are used by the pane and by the worker, so that the two
    /// never disagree about whether a file is too big.
    pub fn set_policy(&mut self, policy: HighlightPolicy) {
        if self.policy == policy {
            return;
        }
        self.policy = policy;
        self.syntax.set_policy(policy);
        // The highlighter is asked again about the text on screen. Without
        // this, a file that was too big stays uncoloured even after the limit
        // is raised: the pane remembers that it has already asked, and the
        // question it remembers is about the limit that was in force then.
        self.asked = None;
    }

    /// Sets the language that is highlighted, by its handle, with the
    /// queries of the extensions that are added to the ones of the language.
    ///
    /// The handle may name a language the editor was **not** built with: one
    /// an extension brought. Its grammar is the one of the extension, and it
    /// is loaded when the language is used for the first time.
    pub fn set_the_language_with_queries(
        &mut self,
        language: Option<LanguageId>,
        queries: &[String],
    ) {
        self.syntax.set_the_language_with_queries(language, queries);
    }

    /// Whether the document has changes that are not on disk yet.
    ///
    /// The answer is read from the text and the file, not remembered: a
    /// remembered flag is wrong the moment something else touches the buffer.
    /// The text is compared piece by piece, because this runs once per
    /// keystroke and copying the whole document to compare it is what makes a
    /// big file feel slow.
    pub fn is_dirty(&self) -> bool {
        if self.read_only {
            return false;
        }
        match self.document.as_ref() {
            Some(document) => !self.editor.buffer().equals(document.saved_text()),
            None => !self.editor.buffer().is_empty(),
        }
    }

    /// Tells the view which regions are folded.
    ///
    /// The view does not know about the folds: it is told, so that it can
    /// leave the lines of a folded region out and put the dot at the end of
    /// the first line of it.
    pub fn tell_the_view_about_the_folds(&mut self) {
        let folded = self.folds.folded_regions(self.editor.buffer());
        self.view.folded = folded;
    }
}
