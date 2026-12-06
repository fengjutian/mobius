//! What the editor gives an agent: a snapshot, not a string.
//!
//! [ADR-0014] says that the context of a request is a snapshot with a
//! version, a prefix fingerprint and pieces that are typed, bounded and
//! explained — not a text that is put together on the spot. This crate holds
//! that snapshot: the types, the budget that says how much of it is spent on
//! what, and the fingerprint that tells a backend whether the stable part of
//! the prompt is the same as it was last time.
//!
//! The crate knows nothing about buffers, windows or agents: text goes in and
//! a snapshot comes out, so the rules can be tested without an editor.
//!
//! Three rules hold everywhere in here:
//!
//! - **bounded**: every piece carries the range it covers, so there is no way
//!   to put a whole repository into a request;
//! - **explained**: every piece says where it came from and why it is in
//!   here, so the request can be read back;
//! - **immutable**: a snapshot is made once and does not change afterwards, so
//!   it can be sent while the file it was taken from keeps moving.
//!
//! [ADR-0014]: ../../../docs/adr/0014-context-builder.md

use std::sync::atomic::{AtomicU64, Ordering};

use codeweaver_text::{TokenIndex, token_count};
use serde::{Deserialize, Serialize};

/// The number the next snapshot gets.
///
/// Every snapshot is given a number of its own, so that two snapshots can be
/// told apart and a caller can say whether the one it holds is the latest.
static NEXT_VERSION: AtomicU64 = AtomicU64::new(1);

/// What a piece of a snapshot is.
///
/// The kinds are the ones [ADR-0014] names: every feature that asks the model
/// something adds its own kind here instead of writing a prompt of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PieceKind {
    /// The top of a file: the imports and the conventions.
    FileBody,
    /// The lines around the caret.
    VisibleRange,
    /// The part of the file the user selected.
    Selection,
    /// What the language server complained about.
    Diagnostics,
    /// Another file that is open.
    NearbyFile,
    /// What git says about the working tree.
    GitState,
    /// The tail of the terminal.
    TerminalTail,
    /// The material of a question.
    ///
    /// The features that ask the model something about the place — the
    /// selection, the changes, the commit message, the debug stop, the
    /// terminal — all send their material in a piece of this kind. It is one
    /// kind for all of them, so that a new feature does not bring a new
    /// vocabulary with it.
    Material,
}

impl PieceKind {
    /// The name of the kind, for the audit and for the tests.
    pub fn as_str(&self) -> &'static str {
        match self {
            PieceKind::FileBody => "file-body",
            PieceKind::VisibleRange => "visible-range",
            PieceKind::Selection => "selection",
            PieceKind::Diagnostics => "diagnostics",
            PieceKind::NearbyFile => "nearby-file",
            PieceKind::GitState => "git-state",
            PieceKind::TerminalTail => "terminal-tail",
            PieceKind::Material => "material",
        }
    }

    /// The budget the piece is paid from.
    pub fn category(&self) -> Category {
        match self {
            PieceKind::FileBody | PieceKind::Selection => Category::Structure,
            PieceKind::VisibleRange => Category::Cursor,
            PieceKind::Diagnostics | PieceKind::TerminalTail => Category::Diagnostics,
            PieceKind::NearbyFile => Category::Nearby,
            PieceKind::GitState => Category::History,
            // The material of a question is the question: it is what the
            // person is asking about, and it is paid from the share of the
            // structure.
            PieceKind::Material => Category::Structure,
        }
    }
}

/// The five budgets a snapshot spends.
///
/// The shares are the ones [ADR-0014] gives: the lines around the caret get
/// the most, because a completion is about the caret; the history gets the
/// least, because it is the easiest thing to leave out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Category {
    /// The lines around the caret.
    Cursor,
    /// The selection and the shape of the current file.
    Structure,
    /// The diagnostics and the tail of the terminal.
    Diagnostics,
    /// The files next door.
    Nearby,
    /// The history and the state of git.
    History,
}

impl Category {
    /// Every category, in the order the budget is handed out.
    pub const ALL: [Category; 5] = [
        Category::Cursor,
        Category::Structure,
        Category::Diagnostics,
        Category::Nearby,
        Category::History,
    ];
}

/// A bounded range of a file: the lines a piece covers.
///
/// The lines are counted from zero, and the end is the line after the last
/// one, so that a span of no lines is one where the end is not past the
/// start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    /// The first line of the piece.
    pub start: usize,
    /// The line after the last one.
    pub end: usize,
}

impl Span {
    /// A span of the lines from `start` up to `end`.
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// How many lines the span covers.
    pub fn lines(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// Whether the span covers no lines at all.
    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
}

/// One piece of a snapshot.
///
/// A piece is bounded, explained and immutable. It says what it is, where it
/// came from, which lines it covers, why it is in the request and whether it
/// may leave the machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    /// What it is.
    pub kind: PieceKind,
    /// The file it comes from.
    pub path: String,
    /// The lines it covers.
    pub span: Span,
    /// The text, already materialised.
    pub text: String,
    /// Why it is in here, for the person and for the audit.
    pub reason: String,
    /// Whether the text may not leave the machine.
    pub local_only: bool,
    /// Whether it belongs to the stable prefix of the prompt.
    ///
    /// The stable pieces are the ones that do not change while the person
    /// types: the top of the file, the imports, the conventions. They are
    /// put in front, so that the beginning of the prompt stays the same and
    /// a backend can keep what it has already computed for it.
    pub stable: bool,
    /// How far the piece is from the caret, in lines.
    ///
    /// The pieces that are further away are dropped first when the budget is
    /// tight. A piece of another file has no line distance to the caret, so
    /// it is given the number of lines of that file: the longer the file,
    /// the further away it is.
    pub distance: u32,
    /// Where the caret is in the text, in bytes.
    ///
    /// It is what the budget keeps when a piece has to be cut down: the part
    /// around the caret is worth more than the part at either end.
    pub caret_at: Option<usize>,
    /// Whether the text was cut down to fit the budget.
    pub truncated: bool,
    /// How many tokens the text is worth, when it is already known.
    ///
    /// It is `None` when nobody has counted the text yet; the budget counts
    /// it when it needs the number. A piece whose text was taken from a cache
    /// brings its number with it, so that the same text is not counted twice
    /// ([ADR-0014] §4).
    #[serde(default)]
    pub tokens: Option<usize>,
}

impl Piece {
    /// A piece of the given kind, with the text it carries.
    pub fn new(
        kind: PieceKind,
        path: impl Into<String>,
        span: Span,
        text: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            path: path.into(),
            span,
            text: text.into(),
            reason: reason.into(),
            local_only: false,
            stable: false,
            distance: 0,
            caret_at: None,
            truncated: false,
            tokens: None,
        }
    }

    /// The budget the piece is paid from.
    pub fn category(&self) -> Category {
        self.kind.category()
    }

    /// How many tokens the piece is worth.
    ///
    /// The count is the one of the token index of the text crate: a word is
    /// worth a token for every four characters, a wide character is worth one
    /// of its own, and a run of white space is worth one however long it is.
    /// It is not the number the model counts — the model counts with its own
    /// vocabulary — but it is the same every time, which is what a budget
    /// needs.
    ///
    /// A piece that already knows its number is not counted again: that is
    /// what the field of the count is for.
    pub fn tokens(&self) -> usize {
        match self.tokens {
            Some(tokens) => tokens,
            None => token_count(&self.text),
        }
    }

    /// Says how many tokens the text is worth.
    ///
    /// It is for the caller that already knows the number: the one that read
    /// the text from a cache and counted it then.
    pub fn worth(mut self, tokens: usize) -> Self {
        self.tokens = Some(tokens);
        self
    }

    /// Marks the piece as one that may not leave the machine.
    pub fn local(mut self) -> Self {
        self.local_only = true;
        self
    }

    /// Marks the piece as part of the stable prefix.
    pub fn stable(mut self) -> Self {
        self.stable = true;
        self
    }

    /// Says how far the piece is from the caret.
    pub fn at(mut self, distance: u32) -> Self {
        self.distance = distance;
        self
    }

    /// Says where the caret is in the text of the piece.
    pub fn caret_at(mut self, offset: usize) -> Self {
        self.caret_at = Some(offset);
        self
    }
}

/// How much of a snapshot each kind of piece may take.
///
/// The shares are percentages of the whole budget. They are a policy and not
/// a rule: the caller may change them, and the snapshot only has to say which
/// policy it was built with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetPolicy {
    /// The whole budget, in tokens.
    pub total_tokens: usize,
    /// The share the lines around the caret may take.
    pub cursor_percent: u32,
    /// The share the selection and the shape of the file may take.
    pub structure_percent: u32,
    /// The share the diagnostics and the terminal may take.
    pub diagnostics_percent: u32,
    /// The share the files next door may take.
    pub nearby_percent: u32,
    /// The share the history and the state of git may take.
    pub history_percent: u32,
}

impl Default for BudgetPolicy {
    fn default() -> Self {
        Self {
            total_tokens: 8_000,
            cursor_percent: 40,
            structure_percent: 20,
            diagnostics_percent: 15,
            nearby_percent: 15,
            history_percent: 10,
        }
    }
}

impl BudgetPolicy {
    /// The tokens a category may take.
    pub fn tokens_for(&self, category: Category) -> usize {
        let percent = match category {
            Category::Cursor => self.cursor_percent,
            Category::Structure => self.structure_percent,
            Category::Diagnostics => self.diagnostics_percent,
            Category::Nearby => self.nearby_percent,
            Category::History => self.history_percent,
        };
        self.total_tokens * percent as usize / 100
    }
}

/// A snapshot of the context of a request.
///
/// It is made once and does not change afterwards: the file it was taken from
/// may keep moving while the request is on its way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextSnapshot {
    /// The number of this snapshot.
    pub version: u64,
    /// The fingerprint of the stable prefix.
    ///
    /// It is empty when the snapshot has no stable piece at all.
    pub prefix_id: String,
    /// The pieces, in the order they are sent: the stable ones come first.
    pub pieces: Vec<Piece>,
    /// Whether the snapshot may not leave the machine.
    ///
    /// It is set by the one who built the snapshot, and the router reads it
    /// instead of guessing for itself.
    pub local_only: bool,
}

impl ContextSnapshot {
    /// Builds a snapshot out of pieces.
    ///
    /// The version is the number of this snapshot, the fingerprint is worked
    /// out from the stable pieces at the front, and the privacy mark is the
    /// mark of the pieces that may not leave the machine.
    pub fn new(pieces: Vec<Piece>) -> Self {
        let prefix_id = prefix_id(&pieces);
        let local_only = pieces.iter().any(|piece| piece.local_only);
        Self {
            version: NEXT_VERSION.fetch_add(1, Ordering::Relaxed),
            prefix_id,
            pieces,
            local_only,
        }
    }

    /// How many tokens the whole snapshot is worth.
    pub fn total_tokens(&self) -> usize {
        self.pieces.iter().map(Piece::tokens).sum()
    }

    /// How many tokens the pieces of one kind are worth.
    pub fn tokens_of(&self, kind: PieceKind) -> usize {
        self.pieces
            .iter()
            .filter(|piece| piece.kind == kind)
            .map(Piece::tokens)
            .sum()
    }

    /// Whether the snapshot holds nothing at all.
    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    /// The pieces that make up the stable prefix.
    ///
    /// The prefix is the run of stable pieces at the front: the first piece
    /// that is not stable ends it.
    pub fn prefix(&self) -> &[Piece] {
        let end = self
            .pieces
            .iter()
            .position(|piece| !piece.stable)
            .unwrap_or(self.pieces.len());
        &self.pieces[..end]
    }

    /// The snapshot as a piece of JSON.
    ///
    /// The snapshot is written down so that it can be read back: the request
    /// that was sent, and why it was made, are a fact about the machine and
    /// not a story that has to be remembered.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// A snapshot that was written down.
    ///
    /// It is `None` when the text is not a snapshot: a broken record is
    /// better than one that is read as if it were whole.
    pub fn from_json(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

/// The fingerprint of the stable prefix of a snapshot.
///
/// The prefix is the run of pieces at the front that are marked stable: the
/// top of the file, the imports, the conventions. While the fingerprint stays
/// the same, the beginning of the prompt is the same, and a backend can keep
/// what it has already computed for it.
pub fn prefix_id(pieces: &[Piece]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut any = false;
    for piece in pieces {
        if !piece.stable {
            break;
        }
        any = true;
        hash = hash_of(piece.kind.as_str().as_bytes(), hash);
        hash = hash_of(piece.path.as_bytes(), hash);
        hash = hash_of(
            format!("{}..{}", piece.span.start, piece.span.end).as_bytes(),
            hash,
        );
        hash = hash_of(piece.text.as_bytes(), hash);
    }
    if !any {
        return String::new();
    }
    format!("{hash:016x}")
}

/// Cuts the pieces down to what the policy allows.
///
/// Every category has its own share of the budget. Inside a category the
/// pieces that are further from the caret are dropped first, and a piece that
/// is too big on its own is cut down rather than dropped: the lines around
/// the caret are the reason the snapshot exists.
pub fn trim(mut pieces: Vec<Piece>, policy: &BudgetPolicy) -> Vec<Piece> {
    let mut kept: Vec<(usize, Piece)> = Vec::new();
    for category in Category::ALL {
        let budget = policy.tokens_for(category);
        let mut used = 0usize;
        let mut order: Vec<usize> = pieces
            .iter()
            .enumerate()
            .filter(|(_, piece)| piece.category() == category)
            .map(|(index, _)| index)
            .collect();
        // The pieces that are nearer the caret come first, and the order they
        // were given in settles a tie.
        order.sort_by_key(|index| (pieces[*index].distance, *index));
        for index in order {
            let piece = &mut pieces[index];
            let tokens = piece.tokens();
            if used + tokens <= budget {
                used += tokens;
                kept.push((index, piece.clone()));
                continue;
            }
            let room = budget.saturating_sub(used);
            if room >= MINIMUM_PIECE_TOKENS {
                cut_to_fit(piece, room);
                kept.push((index, piece.clone()));
            }
            // The category has no room left, so the rest of it is dropped.
            break;
        }
    }
    kept.sort_by_key(|(index, _)| *index);
    kept.into_iter().map(|(_, piece)| piece).collect()
}

/// The smallest a cut-down piece may be.
///
/// A piece that is cut down to nothing is not worth sending: it costs the
/// same as nothing and says nothing at all.
const MINIMUM_PIECE_TOKENS: usize = 16;

/// The mark that says a piece was cut down.
const MARKER: &str = "…（截断）";

/// What the marker costs.
///
/// The marker is "…（截断）": an ellipsis and four wide characters, which is
/// five tokens by the count of the token index. The test below holds this
/// number to the count, so that a change of the marker does not quietly make
/// the pieces bigger than the budget they were cut to.
const MARKER_TOKENS: usize = 5;

/// Cuts the text of a piece down to what fits in `tokens`.
///
/// The part around the caret is kept when the piece says where the caret is;
/// otherwise the beginning of the text is kept. The cut is at a boundary of a
/// token, so what is left is whole tokens and not half of one.
fn cut_to_fit(piece: &mut Piece, tokens: usize) {
    let room = tokens.saturating_sub(MARKER_TOKENS);
    let text = match piece.caret_at {
        Some(caret) => {
            let caret = caret.min(piece.text.len());
            let caret = (0..=caret)
                .rev()
                .find(|offset| piece.text.is_char_boundary(*offset))
                .unwrap_or(0);
            let before = room * 2 / 3;
            let after = room - before;
            let head = &piece.text[..caret];
            let tail = &piece.text[caret..];
            format!(
                "{}{MARKER}{}",
                TokenIndex::of(head).tail_within(head, before),
                TokenIndex::of(tail).head_within(tail, after)
            )
        }
        None => {
            let whole = &piece.text;
            format!("{}{MARKER}", TokenIndex::of(whole).head_within(whole, room))
        }
    };
    piece.text = text;
    piece.truncated = true;
    // The text is not the text that was counted, so the count is gone.
    piece.tokens = None;
}

/// The hash of some bytes, folded into the hash that came before.
fn hash_of(bytes: &[u8], seed: u64) -> u64 {
    let mut hash = seed;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_piece(text: &str) -> Piece {
        Piece::new(
            PieceKind::VisibleRange,
            "src/app.rs",
            Span::new(0, 10),
            text,
            "光标附近",
        )
    }

    #[test]
    fn a_snapshot_gets_a_number_of_its_own() {
        let one = ContextSnapshot::new(vec![a_piece("a")]);
        let another = ContextSnapshot::new(vec![a_piece("a")]);
        assert!(another.version > one.version);
    }

    #[test]
    fn the_fingerprint_is_the_same_when_the_prefix_is_the_same() {
        let one = ContextSnapshot::new(vec![a_piece("a").stable(), a_piece("b")]);
        let another = ContextSnapshot::new(vec![a_piece("a").stable(), a_piece("c")]);
        assert_eq!(one.prefix_id, another.prefix_id);
    }

    #[test]
    fn the_fingerprint_changes_when_the_prefix_changes() {
        let one = ContextSnapshot::new(vec![a_piece("a").stable()]);
        let another = ContextSnapshot::new(vec![a_piece("b").stable()]);
        assert_ne!(one.prefix_id, another.prefix_id);
    }

    #[test]
    fn a_snapshot_without_a_stable_piece_has_no_fingerprint() {
        let snapshot = ContextSnapshot::new(vec![a_piece("a")]);
        assert!(snapshot.prefix_id.is_empty());
        assert!(snapshot.prefix().is_empty());
    }

    #[test]
    fn the_prefix_stops_at_the_first_piece_that_is_not_stable() {
        let snapshot = ContextSnapshot::new(vec![
            a_piece("a").stable(),
            a_piece("b").stable(),
            a_piece("c"),
            a_piece("d").stable(),
        ]);
        assert_eq!(snapshot.prefix().len(), 2);
    }

    #[test]
    fn a_piece_that_may_not_leave_marks_the_whole_snapshot() {
        let snapshot = ContextSnapshot::new(vec![a_piece("a"), a_piece("b").local()]);
        assert!(snapshot.local_only);
    }

    #[test]
    fn a_snapshot_is_written_down_and_read_back() {
        let snapshot = ContextSnapshot::new(vec![a_piece("hello").stable()]);
        let text = snapshot.to_json();
        assert_eq!(ContextSnapshot::from_json(&text), Some(snapshot));
    }

    #[test]
    fn a_broken_record_is_not_read_as_a_snapshot() {
        assert_eq!(ContextSnapshot::from_json("not a snapshot"), None);
    }

    #[test]
    fn the_tokens_of_ordinary_text_are_counted_in_four_characters() {
        assert_eq!(token_count("abcd"), 1);
        assert_eq!(token_count("abcde"), 2);
        assert_eq!(token_count(""), 0);
    }

    #[test]
    fn a_wide_character_is_worth_a_token_of_its_own() {
        assert_eq!(token_count("中文"), 2);
        assert_eq!(token_count("a中"), 2);
    }

    #[test]
    fn the_marker_costs_what_is_said_of_it() {
        assert_eq!(token_count(MARKER), MARKER_TOKENS);
    }

    #[test]
    fn the_budget_is_split_the_way_the_policy_says() {
        let policy = BudgetPolicy::default();
        assert_eq!(policy.tokens_for(Category::Cursor), 3_200);
        assert_eq!(policy.tokens_for(Category::Structure), 1_600);
        assert_eq!(policy.tokens_for(Category::Diagnostics), 1_200);
        assert_eq!(policy.tokens_for(Category::Nearby), 1_200);
        assert_eq!(policy.tokens_for(Category::History), 800);
    }

    #[test]
    fn a_snapshot_that_fits_is_left_alone() {
        let pieces = vec![a_piece("a little text")];
        let trimmed = trim(pieces.clone(), &BudgetPolicy::default());
        assert_eq!(trimmed, pieces);
    }

    #[test]
    fn a_piece_that_is_too_big_is_cut_down_and_kept() {
        let pieces = vec![a_piece(&"a".repeat(20_000))];
        let trimmed = trim(pieces, &BudgetPolicy::default());
        assert_eq!(trimmed.len(), 1);
        assert!(trimmed[0].truncated);
        assert!(trimmed[0].tokens() <= 3_200);
    }

    #[test]
    fn the_pieces_that_are_further_from_the_caret_are_dropped_first() {
        let near = Piece::new(
            PieceKind::VisibleRange,
            "a.rs",
            Span::new(0, 1),
            "near",
            "近",
        )
        .at(0);
        let far = Piece::new(
            PieceKind::VisibleRange,
            "a.rs",
            Span::new(1, 2),
            "far",
            "远",
        )
        .at(9);
        let policy = BudgetPolicy {
            total_tokens: 100,
            cursor_percent: 1,
            structure_percent: 80,
            diagnostics_percent: 5,
            nearby_percent: 5,
            history_percent: 0,
        };
        let trimmed = trim(vec![near, far], &policy);
        assert_eq!(trimmed.len(), 1);
        assert_eq!(trimmed[0].text, "near");
    }

    #[test]
    fn a_piece_that_is_cut_down_keeps_the_part_around_the_caret() {
        let text = format!("{}caret{}", "a".repeat(20_000), "b".repeat(20_000));
        let piece = Piece::new(PieceKind::VisibleRange, "a.rs", Span::new(0, 1), text, "近")
            .caret_at(20_000);
        let trimmed = trim(vec![piece], &BudgetPolicy::default());
        let piece = &trimmed[0];
        assert!(piece.truncated);
        assert!(piece.text.contains("caret"));
    }

    #[test]
    fn the_order_of_the_pieces_is_kept() {
        let head = Piece::new(PieceKind::FileBody, "a.rs", Span::new(0, 1), "head", "头").stable();
        let window = Piece::new(
            PieceKind::VisibleRange,
            "a.rs",
            Span::new(1, 2),
            "win",
            "窗",
        );
        let trimmed = trim(vec![head, window], &BudgetPolicy::default());
        assert_eq!(trimmed[0].kind, PieceKind::FileBody);
        assert_eq!(trimmed[1].kind, PieceKind::VisibleRange);
    }
}
