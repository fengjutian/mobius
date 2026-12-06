//! What the editor offers the agent as context.
//!
//! The context of a request is a snapshot ([ADR-0014]): a set of typed,
//! bounded pieces with a budget, a prefix fingerprint and a privacy mark.
//! This module builds that snapshot out of what the editor knows — the file
//! that is open, the part of it that is selected, the other files that are
//! open and what the language server said about them — so that every
//! feature that asks the model something sends the same material.
//!
//! Two kinds of file are kept out:
//!
//! - **secrets**: a file called `.env` or `credentials` holds things that
//!   must not leave the machine just because a file happened to be open next
//!   to the one the user is working on. Such a file is never offered.
//! - **files the project keeps out**: a file that `.gitignore` says is not
//!   part of the project is offered, but the snapshot that holds it is
//!   marked as one that may not leave the machine.
//!
//! [ADR-0014]: ../../../docs/adr/0014-context-builder.md

use std::ops::Range;
use std::path::Path;

use codeweaver_context::{BudgetPolicy, ContextSnapshot, Piece, PieceKind, Span};
use codeweaver_editor_core::Editor;
use codeweaver_text::{Buffer, BufferId, BufferVersion, TextOffset, token_count};
use codeweaver_workspace::ignore::IgnoreRules;

/// How many lines before the caret are worth sending.
const LINES_BEFORE: usize = 40;
/// How many lines after the caret are worth sending.
const LINES_AFTER: usize = 20;
/// How many lines at the top of the file are worth sending.
const HEAD_LINES: usize = 40;
/// How many lines of another file that is open are worth sending.
const NEARBY_LINES: usize = 20;
/// How many diagnostics are worth sending.
pub const DIAGNOSTIC_LINES: usize = 20;

/// How many pieces the cache keeps.
///
/// The cache holds the pieces of the files that are open: a few of them for
/// each file. When more come than that, the oldest are dropped: a piece that
/// is not kept is read again, which is what happened before the cache existed.
const CACHE_LIMIT: usize = 32;

/// The pieces of text that have already been read.
///
/// The cache is the answer to "the window is cut again and everything is read
/// again" ([ADR-0014] §4). A piece whose text did not change is taken from
/// here: the text is not read out of the file again, and it is not counted
/// again either.
#[derive(Clone, Debug, Default)]
pub struct Cache {
    entries: Vec<Entry>,
}

/// One piece of text that has been read.
#[derive(Clone, Debug)]
struct Entry {
    /// Which buffer it was read from.
    buffer: BufferId,
    /// What kind of piece it was.
    kind: PieceKind,
    /// The version of the buffer it was read at.
    version: BufferVersion,
    /// The byte range it covered, in the coordinates of that version.
    range: Range<TextOffset>,
    /// The text that was read.
    text: String,
    /// How many tokens the text is worth.
    tokens: usize,
}

impl Cache {
    /// A cache that knows nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// The text of a piece that is still the same, and what it is worth.
    ///
    /// It is `None` when the piece has to be read again: it was never read,
    /// it came from another buffer, or the text in it changed.
    fn take(
        &self,
        buffer: &Buffer,
        kind: PieceKind,
        wanted: Range<TextOffset>,
    ) -> Option<(String, usize)> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.buffer == buffer.id() && entry.kind == kind)?;
        // The buffer says whether the text of the range is still the text it
        // was; when it is, the range itself may have moved.
        let moved = buffer.moved_range(entry.version, entry.range.clone())?;
        if moved != wanted {
            return None;
        }
        Some((entry.text.clone(), entry.tokens))
    }

    /// Writes down what was read, so that it can be taken again.
    fn put(
        &mut self,
        buffer: &Buffer,
        kind: PieceKind,
        range: Range<TextOffset>,
        text: String,
        tokens: usize,
    ) {
        let entry = Entry {
            buffer: buffer.id(),
            kind,
            version: buffer.version(),
            range,
            text,
            tokens,
        };
        match self
            .entries
            .iter_mut()
            .find(|other| other.buffer == entry.buffer && other.kind == entry.kind)
        {
            Some(slot) => *slot = entry,
            None => {
                self.entries.push(entry);
                if self.entries.len() > CACHE_LIMIT {
                    self.entries.remove(0);
                }
            }
        }
    }
}

/// The text of a range of a buffer, and how many tokens it is worth.
///
/// The text of a piece that did not change is not read again: the cache keeps
/// what was read, where it was read from and what the buffer looked like then.
fn the_text_of(
    buffer: &Buffer,
    kind: PieceKind,
    bytes: Range<TextOffset>,
    cache: &mut Cache,
) -> (String, usize) {
    if let Some(hit) = cache.take(buffer, kind, bytes.clone()) {
        return hit;
    }
    let text = buffer.slice(bytes.clone());
    let tokens = token_count(&text);
    cache.put(buffer, kind, bytes, text.clone(), tokens);
    (text, tokens)
}

/// One file that is open, as the builder sees it.
pub struct OpenFile<'a> {
    /// The path the agent is told about.
    pub path: &'a str,
    /// The text of the file.
    pub editor: &'a Editor,
    /// Whether the project keeps this file out.
    pub kept_out: bool,
}

/// The name of a file that holds something secret.
fn is_secret(path: &str) -> bool {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    if name == ".env" || name.starts_with(".env.") {
        return true;
    }
    if name.starts_with("credential") || name.starts_with("secret") {
        return true;
    }
    if name.ends_with(".pem") || name.ends_with(".key") {
        return true;
    }
    if name.starts_with("id_rsa") || name.starts_with("id_ed25519") {
        return true;
    }
    name == ".npmrc" || name == ".pypirc"
}

/// Whether the project keeps this file out.
///
/// The rules of every `.gitignore` between the root of the project and the
/// file are read, the way git reads them: a pattern of a directory applies
/// to what is below it, and the last rule that matches wins.
pub fn is_kept_out(path: &Path) -> bool {
    let Some(directory) = path.parent() else {
        return false;
    };
    let mut rules = IgnoreRules::new();
    let mut current = directory.to_path_buf();
    loop {
        rules.read(&current);
        if current.join(".git").exists() {
            break;
        }
        if !current.pop() {
            break;
        }
    }
    rules.is_ignored(path, false)
}

/// Builds the snapshot of the context of a request.
///
/// `current` is the file the user is working on, `others` are the files that
/// are open next to it, and `diagnostics` is what the language server said
/// about the file that is open.
///
/// The pieces are cut down to the budget before the snapshot is made, so the
/// snapshot holds what is going to be sent and nothing else.
///
/// The `cache` is what makes the second snapshot cheap: the text of a piece
/// that did not change is taken from there instead of being read again
/// ([ADR-0014] §4).
///
/// The `mask` is what hides the values of the secrets of the person: a value
/// that is in the store of the secrets is replaced by the name of the secret
/// it belongs to. **Nothing else is touched**—a value the editor does not
/// know is left alone, because guessing what it is would be worse than
/// leaving it be.
pub fn build_snapshot(
    current: Option<&OpenFile<'_>>,
    others: &[OpenFile<'_>],
    diagnostics: &[String],
    policy: &BudgetPolicy,
    cache: &mut Cache,
    mask: &dyn Fn(&str) -> String,
) -> ContextSnapshot {
    let mut pieces: Vec<Piece> = Vec::new();
    if let Some(file) = current {
        pieces.extend(pieces_of_the_current_file(file, diagnostics, cache));
    }
    for file in others {
        if is_secret(file.path) {
            continue;
        }
        pieces.extend(pieces_of_a_file_next_door(file, cache));
    }
    // A piece with nothing in it says nothing: an empty file has no lines
    // around the caret and no top to send.
    pieces.retain(|piece| !piece.text.is_empty());
    // The values of the secrets are hidden **after** the pieces are cut, so
    // that every piece is covered: the file that is being worked on, the
    // files next to it, and what the language server said.
    for piece in &mut pieces {
        piece.text = mask(&piece.text);
    }
    ContextSnapshot::new(codeweaver_context::trim(pieces, policy))
}

/// The pieces of the file the user is working on.
///
/// The order is the order the prompt is put together in: the top of the file
/// first, because it is the part that does not move while the person types
/// and the part a backend can keep; the window around the caret next, and the
/// diagnostics last, because they are the part that moves the most.
fn pieces_of_the_current_file(
    file: &OpenFile<'_>,
    diagnostics: &[String],
    cache: &mut Cache,
) -> Vec<Piece> {
    if is_secret(file.path) {
        return Vec::new();
    }
    let buffer = file.editor.buffer();
    let caret = file.editor.caret();
    let caret_line = buffer.line_of_offset(caret.0);
    let first = caret_line.saturating_sub(LINES_BEFORE);
    let count = LINES_BEFORE + LINES_AFTER + 1;
    let mut pieces: Vec<Piece> = Vec::new();

    // The top of the file: the imports and the conventions. It stops where
    // the window around the caret begins, so that no line is sent twice.
    let head_end = HEAD_LINES.min(first);
    if head_end > 0 {
        let (span, bytes) = the_part_of(buffer, 0, head_end);
        let (text, tokens) = the_text_of(buffer, PieceKind::FileBody, bytes, cache);
        let mut head = Piece::new(
            PieceKind::FileBody,
            file.path,
            span,
            text,
            "文件开头：导入与约定",
        )
        .stable()
        .at(caret_line as u32)
        .worth(tokens);
        if file.kept_out {
            head = head.local();
        }
        pieces.push(head);
    }

    // The window around the caret.
    let (span, bytes) = the_part_of(buffer, first, count);
    let from = buffer.line_range(first).start;
    let (text, tokens) = the_text_of(buffer, PieceKind::VisibleRange, bytes, cache);
    let mut window = Piece::new(
        PieceKind::VisibleRange,
        file.path,
        span,
        text,
        format!("光标附近：第 {} 行", caret_line + 1),
    )
    .at(0)
    .caret_at(caret.0.saturating_sub(from.0))
    .worth(tokens);
    if file.kept_out {
        window = window.local();
    }
    pieces.push(window);

    // The selection, when the window does not already carry it.
    let range = file.editor.selection().range(buffer);
    if !range.is_empty() {
        let start_line = buffer.line_of_offset(range.start.0);
        let end_line = buffer.line_of_offset(range.end.0);
        let carried = start_line >= first && end_line < first + count;
        if !carried {
            let (text, tokens) = the_text_of(buffer, PieceKind::Selection, range.clone(), cache);
            let mut selection = Piece::new(
                PieceKind::Selection,
                file.path,
                Span::new(start_line, end_line + 1),
                text,
                "选中的部分",
            )
            .at(0)
            .worth(tokens);
            if file.kept_out {
                selection = selection.local();
            }
            pieces.push(selection);
        }
    }

    // What the language server said.
    if !diagnostics.is_empty() {
        let lines: Vec<&str> = diagnostics
            .iter()
            .take(DIAGNOSTIC_LINES)
            .map(|line| line.as_str())
            .collect();
        let mut piece = Piece::new(
            PieceKind::Diagnostics,
            file.path,
            Span::new(0, 0),
            lines.join("\n"),
            "语言服务器的问题",
        )
        .at(0);
        if file.kept_out {
            piece = piece.local();
        }
        pieces.push(piece);
    }

    pieces
}

/// The pieces of a file that is open next to the one being worked on.
///
/// Only the top of it is sent: the rest of it is there for the person to ask
/// about, not for the model to read.
fn pieces_of_a_file_next_door(file: &OpenFile<'_>, cache: &mut Cache) -> Vec<Piece> {
    let buffer = file.editor.buffer();
    let (span, bytes) = the_part_of(buffer, 0, NEARBY_LINES);
    let (text, tokens) = the_text_of(buffer, PieceKind::NearbyFile, bytes, cache);
    let mut piece = Piece::new(
        PieceKind::NearbyFile,
        file.path,
        span,
        text,
        "另一个打开的文件",
    )
    .at(buffer.line_count() as u32)
    .worth(tokens);
    if file.kept_out {
        piece = piece.local();
    }
    vec![piece]
}

/// The lines of a file that a piece covers, and the bytes they take.
///
/// The lines are counted from zero, and the range is the lines that were
/// taken: the piece says which part of the file it is.
fn the_part_of(buffer: &Buffer, first: usize, count: usize) -> (Span, Range<TextOffset>) {
    let total = buffer.line_count();
    if total == 0 {
        return (Span::new(0, 0), TextOffset(0)..TextOffset(0));
    }
    let start = first.min(total - 1);
    let end = (first + count).min(total);
    if end <= start {
        return (Span::new(start, start), TextOffset(0)..TextOffset(0));
    }
    let from = buffer.line_range(start).start;
    let to = buffer.line_range(end - 1).end;
    (Span::new(start, end), from..to)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn an_editor(text: &str) -> Editor {
        Editor::new(text)
    }

    fn a_file<'a>(path: &'a str, editor: &'a Editor) -> OpenFile<'a> {
        OpenFile {
            path,
            editor,
            kept_out: false,
        }
    }

    #[test]
    fn a_secret_file_is_never_offered() {
        for path in [
            ".env",
            ".env.local",
            "credentials.json",
            "secrets.yml",
            "server.pem",
            "private.key",
            "id_rsa",
            ".npmrc",
            ".pypirc",
        ] {
            let editor = an_editor("secret");
            let file = a_file(path, &editor);
            let other = a_file(path, &editor);
            let snapshot = build_snapshot(
                Some(&file),
                &[other],
                &[],
                &BudgetPolicy::default(),
                &mut Cache::new(),
                &|text| text.to_owned(),
            );
            assert!(snapshot.is_empty(), "{path} was offered");
        }
    }

    #[test]
    fn a_file_that_only_looks_secret_is_offered() {
        let editor = an_editor("code");
        let file = a_file("src/environment.rs", &editor);
        let snapshot = build_snapshot(
            Some(&file),
            &[],
            &[],
            &BudgetPolicy::default(),
            &mut Cache::new(),
            &|text| text.to_owned(),
        );
        assert!(!snapshot.is_empty());
    }

    #[test]
    fn the_window_around_the_caret_is_bounded() {
        let text = (0..500)
            .map(|line| format!("line {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let editor = an_editor(&text);
        let file = a_file("src/app.rs", &editor);
        let snapshot = build_snapshot(
            Some(&file),
            &[],
            &[],
            &BudgetPolicy::default(),
            &mut Cache::new(),
            &|text| text.to_owned(),
        );
        let window = snapshot
            .pieces
            .iter()
            .find(|piece| piece.kind == PieceKind::VisibleRange)
            .expect("the window is there");
        assert_eq!(window.span.lines(), 61);
        assert!(!window.text.contains("line 200"));
    }

    #[test]
    fn the_top_of_the_file_comes_first_and_is_the_stable_prefix() {
        let text = (0..500)
            .map(|line| format!("line {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut editor = an_editor(&text);
        editor.set_carets(&[codeweaver_text::TextOffset(4_000)]);
        let file = a_file("src/app.rs", &editor);
        let snapshot = build_snapshot(
            Some(&file),
            &[],
            &[],
            &BudgetPolicy::default(),
            &mut Cache::new(),
            &|text| text.to_owned(),
        );
        assert_eq!(snapshot.pieces[0].kind, PieceKind::FileBody);
        assert!(snapshot.pieces[0].stable);
        assert_eq!(snapshot.prefix().len(), 1);
        assert!(!snapshot.prefix_id.is_empty());
    }

    #[test]
    fn the_prefix_is_the_same_while_the_caret_moves() {
        let text = (0..500)
            .map(|line| format!("line {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut editor = an_editor(&text);
        editor.set_carets(&[codeweaver_text::TextOffset(4_000)]);
        let one = {
            let file = a_file("src/app.rs", &editor);
            build_snapshot(
                Some(&file),
                &[],
                &[],
                &BudgetPolicy::default(),
                &mut Cache::new(),
                &|text| text.to_owned(),            )
        };
        editor.set_carets(&[codeweaver_text::TextOffset(4_100)]);
        let file = a_file("src/app.rs", &editor);
        let another = build_snapshot(
            Some(&file),
            &[],
            &[],
            &BudgetPolicy::default(),
            &mut Cache::new(),
            &|text| text.to_owned(),
        );
        assert_eq!(one.prefix_id, another.prefix_id);
    }

    #[test]
    fn a_file_the_project_keeps_out_marks_the_snapshot() {
        let editor = an_editor("code");
        let file = OpenFile {
            path: "notes.md",
            editor: &editor,
            kept_out: true,
        };
        let snapshot = build_snapshot(
            Some(&file),
            &[],
            &[],
            &BudgetPolicy::default(),
            &mut Cache::new(),
            &|text| text.to_owned(),
        );
        assert!(snapshot.local_only);
    }

    #[test]
    fn a_file_the_project_keeps_out_is_still_offered() {
        let editor = an_editor("code");
        let file = OpenFile {
            path: "notes.md",
            editor: &editor,
            kept_out: true,
        };
        let snapshot = build_snapshot(
            Some(&file),
            &[],
            &[],
            &BudgetPolicy::default(),
            &mut Cache::new(),
            &|text| text.to_owned(),
        );
        assert_eq!(snapshot.pieces.len(), 1);
    }

    #[test]
    fn the_diagnostics_are_offered_as_a_piece_of_their_own() {
        let editor = an_editor("code");
        let file = a_file("src/app.rs", &editor);
        let snapshot = build_snapshot(
            Some(&file),
            &[],
            &["第 3 行：缺少一个分号".to_owned()],
            &BudgetPolicy::default(),
            &mut Cache::new(),
            &|text| text.to_owned(),
        );
        let piece = snapshot
            .pieces
            .iter()
            .find(|piece| piece.kind == PieceKind::Diagnostics)
            .expect("the diagnostics are there");
        assert!(piece.text.contains("分号"));
    }

    #[test]
    fn the_file_next_door_is_offered_but_not_the_whole_of_it() {
        let text = (0..500)
            .map(|line| format!("line {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let editor = an_editor(&text);
        let other = a_file("src/other.rs", &editor);
        let current = an_editor("code");
        let file = a_file("src/app.rs", &current);
        let snapshot = build_snapshot(
            Some(&file),
            &[other],
            &[],
            &BudgetPolicy::default(),
            &mut Cache::new(),
            &|text| text.to_owned(),
        );
        let piece = snapshot
            .pieces
            .iter()
            .find(|piece| piece.kind == PieceKind::NearbyFile)
            .expect("the file next door is there");
        assert_eq!(piece.span.lines(), 20);
    }

    #[test]
    fn a_file_the_gitignore_keeps_out_is_found() {
        let root = crate::testing::scratch_dir("context-kept-out");
        std::fs::write(root.join(".gitignore"), "notes.md\n").unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        assert!(is_kept_out(&root.join("notes.md")));
        assert!(!is_kept_out(&root.join("other.md")));
    }

    #[test]
    fn a_piece_that_did_not_change_is_taken_from_the_cache() {
        let buffer = Buffer::new("hello world");
        let mut cache = Cache::new();
        let bytes = TextOffset(0)..TextOffset(5);
        let (text, tokens) = the_text_of(&buffer, PieceKind::FileBody, bytes.clone(), &mut cache);
        assert_eq!(text, "hello");
        // "hello" is five characters: two tokens by the count of the index.
        assert_eq!(tokens, 2);
        let hit = cache
            .take(&buffer, PieceKind::FileBody, bytes)
            .expect("the piece is still there");
        assert_eq!(hit.0, "hello");
        assert_eq!(hit.1, 2);
    }

    #[test]
    fn a_piece_whose_text_changed_is_read_again() {
        let mut buffer = Buffer::new("hello world");
        let mut cache = Cache::new();
        let bytes = TextOffset(0)..TextOffset(5);
        the_text_of(&buffer, PieceKind::FileBody, bytes.clone(), &mut cache);
        buffer
            .apply(codeweaver_text::Transaction::new(
                0,
                vec![codeweaver_text::TextEdit::new(
                    TextOffset(1)..TextOffset(2),
                    "i",
                )],
            ))
            .unwrap();
        assert!(cache.take(&buffer, PieceKind::FileBody, bytes).is_none());
    }

    #[test]
    fn a_piece_that_moved_with_the_text_is_still_the_same_piece() {
        let mut buffer = Buffer::new("hello world");
        let mut cache = Cache::new();
        let bytes = TextOffset(6)..TextOffset(11);
        the_text_of(&buffer, PieceKind::FileBody, bytes, &mut cache);
        // The write is in front of the range: the text of the range moved, but
        // it is the same text.
        buffer
            .apply(codeweaver_text::Transaction::new(
                0,
                vec![codeweaver_text::TextEdit::new(
                    TextOffset(0)..TextOffset(0),
                    "oh ",
                )],
            ))
            .unwrap();
        let hit = cache
            .take(&buffer, PieceKind::FileBody, TextOffset(9)..TextOffset(14))
            .expect("the piece is still there");
        assert_eq!(hit.0, "world");
    }

    #[test]
    fn the_cache_keeps_the_pieces_of_two_files_apart() {
        let one = Buffer::new("hello");
        let another = Buffer::new("world");
        let mut cache = Cache::new();
        the_text_of(
            &one,
            PieceKind::FileBody,
            TextOffset(0)..TextOffset(5),
            &mut cache,
        );
        // The piece of the other file was never read, so the cache does not
        // have it and does not pretend to.
        assert!(
            cache
                .take(&another, PieceKind::FileBody, TextOffset(0)..TextOffset(5))
                .is_none()
        );
        assert!(
            cache
                .take(&one, PieceKind::FileBody, TextOffset(0)..TextOffset(5))
                .is_some()
        );
    }

    #[test]
    fn the_second_snapshot_is_the_same_as_the_first_one() {
        let text = (0..500)
            .map(|line| format!("line {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut editor = an_editor(&text);
        editor.set_carets(&[codeweaver_text::TextOffset(4_000)]);
        let file = a_file("src/app.rs", &editor);
        let mut cache = Cache::new();
        let one = build_snapshot(
            Some(&file),
            &[],
            &[],
            &BudgetPolicy::default(),
            &mut cache,
            &|text| text.to_owned(),
        );
        let another = build_snapshot(
            Some(&file),
            &[],
            &[],
            &BudgetPolicy::default(),
            &mut cache,
            &|text| text.to_owned(),
        );
        assert_eq!(one.prefix_id, another.prefix_id);
        assert_eq!(one.total_tokens(), another.total_tokens());
        assert_eq!(one.pieces.len(), another.pieces.len());
    }
}
