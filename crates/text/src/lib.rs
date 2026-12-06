//! Text model for the CodeWeaver editor.
//!
//! [`Buffer`] is the single source of truth for a document's text. It is
//! backed by a [`ropey::Rope`] so that large files stay cheap to edit, and it
//! exposes:
//!
//! - an immutable [`BufferSnapshot`] for readers that need a stable view;
//! - versioned [`Transaction`]s so stale writes are rejected;
//! - [`Anchor`]s, which are re-resolved after every transaction so that
//!   long-lived references survive edits.

mod anchor;
pub mod search;
pub mod tokens;

pub use anchor::{Anchor, AnchorId, AnchorRange, Bias};
pub use search::{FindError, FindOptions};
pub use tokens::{TokenIndex, token_boundaries, token_count};

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

use ropey::Rope;
use thiserror::Error;

pub type BufferVersion = u64;

/// The number the next buffer gets.
///
/// Every buffer is given a number of its own, so that a caller can tell two
/// buffers apart even when they hold the same text.
static NEXT_BUFFER_ID: AtomicU64 = AtomicU64::new(1);

/// An identifier of a buffer.
///
/// Two buffers that were made separately have different identifiers, even when
/// they hold the same text. A caller that keeps something about a buffer — a
/// piece of text it has already read, for instance — needs to know whether it
/// is looking at the same buffer as before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BufferId(pub u64);

impl fmt::Display for BufferId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "buffer#{}", self.0)
    }
}

/// A byte offset into the buffer text.
///
/// Offsets are always UTF-8 boundary aligned; the buffer rejects any edit that
/// would split a scalar value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextOffset(pub usize);

impl TextOffset {
    pub fn as_usize(self) -> usize {
        self.0
    }
}

/// A single replacement inside a transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub range: Range<TextOffset>,
    pub replacement: String,
}

impl TextEdit {
    pub fn new(range: Range<TextOffset>, replacement: impl Into<String>) -> Self {
        Self {
            range,
            replacement: replacement.into(),
        }
    }
}

/// A versioned, atomic set of edits.
///
/// The base version is checked against the buffer when the transaction is
/// applied, so a transaction computed against an outdated view of the text is
/// rejected instead of silently corrupting the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transaction {
    pub base_version: BufferVersion,
    pub edits: Vec<TextEdit>,
}

impl Transaction {
    pub fn new(base_version: BufferVersion, edits: Vec<TextEdit>) -> Self {
        Self {
            base_version,
            edits,
        }
    }
}

/// An immutable view of the buffer at a specific version.
///
/// The snapshot shares the rope with the buffer it was taken from, so taking
/// one runs in O(1) time and no text is copied. The text only has to be
/// materialised when a caller asks for it with [`BufferSnapshot::text`].
#[derive(Clone, Debug)]
pub struct BufferSnapshot {
    rope: Rope,
    version: BufferVersion,
}

impl BufferSnapshot {
    /// The whole text of the snapshot.
    ///
    /// This copies the document, so it is the wrong call for anything that
    /// runs per frame. Use [`BufferSnapshot::slice`] to read a region.
    pub fn text(&self) -> String {
        self.rope.to_string()
    }
    pub fn version(&self) -> BufferVersion {
        self.version
    }
    /// The text in a byte range, without copying the rest of the document.
    pub fn slice(&self, range: Range<TextOffset>) -> String {
        let len = self.rope.len_bytes();
        let start = self.char_index(range.start.0.min(len));
        let end = self.char_index(range.end.0.min(len)).max(start);
        self.rope.slice(start..end).to_string()
    }
    pub fn len(&self) -> TextOffset {
        TextOffset(self.rope.len_bytes())
    }
    pub fn is_empty(&self) -> bool {
        self.rope.len_bytes() == 0
    }
    pub fn line_count(&self) -> usize {
        self.rope.len_lines()
    }
    fn char_index(&self, byte_offset: usize) -> usize {
        self.rope.byte_to_char(byte_offset)
    }
}

/// The outcome of applying a transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedTransaction {
    /// The transaction that undoes the applied one.
    pub inverse: Transaction,
    /// The buffer version after the transaction was applied.
    pub version: BufferVersion,
    /// What the transaction changed.
    pub change: BufferChange,
}

/// A change that was applied to a buffer.
///
/// It holds the edits that were applied and the text that they replaced.
/// The replaced text is what a parser needs to know how the text moved: a
/// parser only ever sees the text that is there now, so without it there is
/// no way to tell where the old text was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BufferChange {
    /// The edits that were applied, in the order they were applied.
    pub edits: Vec<TextEdit>,
    /// The text that each edit replaced, in the same order.
    pub replaced: Vec<String>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ApplyError {
    #[error("transaction is based on version {actual}, but the buffer is at {expected}")]
    StaleVersion {
        expected: BufferVersion,
        actual: BufferVersion,
    },
    #[error("edit range {start}..{end} is outside the {len}-byte buffer")]
    OutOfBounds {
        start: usize,
        end: usize,
        len: usize,
    },
    #[error("edit range {start}..{end} does not fall on UTF-8 boundaries")]
    InvalidBoundary { start: usize, end: usize },
    #[error("edits overlap or are not sorted")]
    OverlappingEdits,
}

/// One change in the life of a buffer.
///
/// It says which byte ranges were written and how much the text after each of
/// them moved. That is enough to tell a reader who remembers a range at an
/// older version whether the text in that range is still the same text.
///
/// The ranges are the ones the edit had **before** the change was applied:
/// that is the only coordinate space in which all the edits of one transaction
/// can be written down, because they do not move each other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The version the buffer is at after this change.
    pub version: BufferVersion,
    /// The ranges that were written, in the coordinates of the version before.
    pub ranges: Vec<Range<usize>>,
    /// How much the text after each of those ranges moved, in bytes.
    pub deltas: Vec<isize>,
}

/// The text buffer.
#[derive(Clone, Debug)]
pub struct Buffer {
    rope: Rope,
    version: BufferVersion,
    /// The number that tells this buffer from another one.
    id: BufferId,
    /// Anchor table: anchor id -> current state.
    anchors: BTreeMap<AnchorId, anchor::AnchorState>,
    next_anchor_id: u64,
    /// The changes that were applied, oldest first.
    ///
    /// The log is bounded: a reader who remembers a version older than the log
    /// cannot be told what happened, and it is told so rather than given a
    /// wrong answer.
    changes: Vec<Change>,
}

impl Default for Buffer {
    fn default() -> Self {
        Self::new(String::new())
    }
}

impl Buffer {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            rope: Rope::from_str(&text.into()),
            version: 0,
            id: BufferId(NEXT_BUFFER_ID.fetch_add(1, Ordering::Relaxed)),
            anchors: BTreeMap::new(),
            next_anchor_id: 0,
            changes: Vec::new(),
        }
    }

    /// The number that tells this buffer from another one.
    pub fn id(&self) -> BufferId {
        self.id
    }

    /// The full text of the buffer.
    ///
    /// This materialises the whole document; prefer [`Buffer::slice`] when only
    /// a region is needed.
    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    /// Shares the current text for background readers without copying anchors.
    pub fn text_reader(&self) -> Self {
        Self {
            rope: self.rope.clone(),
            version: self.version,
            id: self.id,
            ..Self::default()
        }
    }

    /// Whether the buffer holds exactly `text`.
    ///
    /// The comparison runs over the pieces the rope is made of, so asking a
    /// hundred megabyte document whether it still is what was saved does not
    /// copy it first.
    pub fn equals(&self, text: &str) -> bool {
        if self.rope.len_bytes() != text.len() {
            return false;
        }
        let mut rest = text;
        for chunk in self.rope.chunks() {
            let (head, tail) = rest.split_at(chunk.len());
            if head != chunk {
                return false;
            }
            rest = tail;
        }
        rest.is_empty()
    }

    /// The text in a byte range.
    pub fn slice(&self, range: Range<TextOffset>) -> String {
        self.rope
            .slice(self.char_index(range.start.0)..self.char_index(range.end.0))
            .to_string()
    }

    /// The text from `offset` to the end of the buffer.
    ///
    /// The text is handed out in the pieces the rope is made of, so a caller
    /// that reads the whole document does not have to copy it into one
    /// string. The piece starts at `offset`; the bytes of the rope that come
    /// before it are not returned.
    pub fn slice_from(&self, offset: usize) -> &[u8] {
        let len = self.rope.len_bytes();
        if offset >= len {
            return &[];
        }
        let (chunk, chunk_start, _, _) = self.rope.chunk_at_byte(offset);
        match chunk.get(offset - chunk_start..) {
            Some(tail) => tail.as_bytes(),
            // The offset is in the middle of a character. A parser never asks
            // for such an offset, so this only keeps the slicing safe.
            None => chunk.as_bytes(),
        }
    }

    /// Total length in bytes.
    pub fn len(&self) -> TextOffset {
        TextOffset(self.rope.len_bytes())
    }

    pub fn is_empty(&self) -> bool {
        self.rope.len_bytes() == 0
    }

    /// Number of lines in the buffer.
    pub fn line_count(&self) -> usize {
        self.rope.len_lines()
    }

    /// The byte range of a line, without its line break.
    ///
    /// The last line of a document that ends with a newline is empty, which
    /// matches how an editor shows the cursor on the line after the last one.
    pub fn line_range(&self, line: usize) -> Range<TextOffset> {
        let line = line.min(self.rope.len_lines().saturating_sub(1));
        let start_char = self.rope.line_to_char(line);
        let end_char = self.rope.line_to_char(line + 1);
        // The line break belongs to the line, but not to its text. The last
        // line of a document without a trailing newline has no break, and
        // dropping a character there would lose text.
        let end_char = if end_char > start_char && self.rope.char(end_char - 1) == '\n' {
            end_char - 1
        } else {
            end_char
        };
        TextOffset(self.rope.char_to_byte(start_char))..TextOffset(self.rope.char_to_byte(end_char))
    }

    /// The text of a line, without its line break.
    pub fn line_text(&self, line: usize) -> String {
        let range = self.line_range(line);
        self.slice(range)
    }

    /// The text of the line that contains `offset`, from the line start up to
    /// `offset`.
    ///
    /// This is what an edit needs to look at what is to the left of the caret
    /// — indentation, the character before it — without copying the document
    /// the way `slice(0..offset)` would.
    pub fn line_prefix(&self, offset: TextOffset) -> String {
        let offset = offset.0.min(self.rope.len_bytes());
        let line = self.line_of_offset(offset);
        let start = self.rope.line_to_byte(line);
        self.slice(TextOffset(start)..TextOffset(offset))
    }

    /// The text of the line that contains `offset`, without its line break.
    pub fn line_text_at(&self, offset: TextOffset) -> String {
        let line = self.line_of_offset(offset.0);
        self.line_text(line)
    }

    /// The scalar that ends at or before `offset`.
    ///
    /// An offset inside a multi-byte scalar is treated as the start of that
    /// scalar, so the result is the scalar before it. Reading a character this
    /// way runs in O(log n) and copies nothing.
    pub fn char_before(&self, offset: TextOffset) -> Option<char> {
        let offset = offset.0.min(self.rope.len_bytes());
        let char_index = self.char_index(offset);
        (char_index > 0).then(|| self.rope.char(char_index - 1))
    }

    /// The scalar that starts at or after `offset`.
    ///
    /// An offset inside a multi-byte scalar is treated as the start of that
    /// scalar, so the result is that scalar.
    pub fn char_after(&self, offset: TextOffset) -> Option<char> {
        let offset = offset.0.min(self.rope.len_bytes());
        let char_index = self.char_index(offset);
        (char_index < self.rope.len_chars()).then(|| self.rope.char(char_index))
    }

    /// The index of the line that contains `offset`.
    ///
    /// An offset that points at a line break belongs to the line the break
    /// ends, not to the empty line that follows it.
    pub fn line_of_offset(&self, offset: usize) -> usize {
        let offset = offset.min(self.rope.len_bytes());
        let char_index = self.char_index(offset);
        self.rope.char_to_line(char_index)
    }

    /// The byte ranges of every occurrence of `query` in the text.
    ///
    /// The search runs over the rope's chunks, so the text is never copied
    /// whole — a hundred megabyte document is searched the same way a small
    /// one is. A match that reaches over the border between two chunks is
    /// still found.
    ///
    /// The search is case insensitive unless `case_sensitive` says otherwise,
    /// and the case folding only looks at ASCII letters, so a match is always
    /// as long as the text that was searched for.
    pub fn find_all(&self, query: &str, case_sensitive: bool) -> Vec<Range<TextOffset>> {
        find_all_in_chunks(self.rope.chunks().map(str::as_bytes), query, case_sensitive)
    }

    pub fn version(&self) -> BufferVersion {
        self.version
    }

    /// An immutable view of the current text.
    ///
    /// The snapshot shares the rope, so this is O(1): no text is copied and
    /// the snapshot stays valid however the buffer changes afterwards.
    pub fn snapshot(&self) -> BufferSnapshot {
        BufferSnapshot {
            rope: self.rope.clone(),
            version: self.version,
        }
    }

    /// Creates an anchor that tracks `offset` across later edits.
    ///
    /// `bias` decides which side of an insertion at the same position the
    /// anchor ends up on.
    pub fn anchor(&mut self, offset: TextOffset, bias: Bias) -> Anchor {
        let id = AnchorId(self.next_anchor_id);
        self.next_anchor_id += 1;
        let offset = TextOffset(offset.0.min(self.rope.len_bytes()));
        self.anchors
            .insert(id, anchor::AnchorState { offset, bias });
        Anchor { id, bias }
    }

    /// Resolves an anchor to its current byte offset.
    ///
    /// Returns `None` if the anchor does not belong to this buffer.
    pub fn resolve_anchor(&self, anchor: &Anchor) -> Option<TextOffset> {
        self.anchors.get(&anchor.id).map(|state| state.offset)
    }

    /// Removes an anchor from the table.
    pub fn release_anchor(&mut self, anchor: &Anchor) {
        self.anchors.remove(&anchor.id);
    }

    /// Number of live anchors.
    pub fn anchor_count(&self) -> usize {
        self.anchors.len()
    }

    /// Applies a transaction to the buffer.
    ///
    /// The transaction's base version must match the buffer's current version.
    /// This is the path external writers take — LSP edits, Agent patches,
    /// formatting — so that a write computed against an outdated view of the
    /// text is rejected instead of corrupting the document.
    pub fn apply(&mut self, transaction: Transaction) -> Result<AppliedTransaction, ApplyError> {
        if transaction.base_version != self.version {
            return Err(ApplyError::StaleVersion {
                expected: self.version,
                actual: transaction.base_version,
            });
        }
        self.apply_edits(transaction)
    }

    /// Replays a transaction that this buffer recorded in its own history.
    ///
    /// History replay skips the base-version check, because the inverse of an
    /// edit is expressed in the coordinate space of the state that edit
    /// produced, while the buffer's version counter keeps advancing as the
    /// history is walked backwards and forwards.
    ///
    /// This is safe only while the recorded edits still describe the current
    /// text, which holds when the history is walked in strict LIFO order and
    /// every write to the buffer is recorded in that same history. Callers
    /// must not use this path for writes that come from outside the editor.
    pub fn replay(&mut self, transaction: Transaction) -> Result<AppliedTransaction, ApplyError> {
        self.apply_edits(transaction)
    }

    fn apply_edits(&mut self, transaction: Transaction) -> Result<AppliedTransaction, ApplyError> {
        self.validate_edits(&transaction.edits)?;

        // Compute the inverse against the pre-edit text, then apply the edits
        // back to front so earlier offsets stay valid.
        let mut inverse_edits = Vec::with_capacity(transaction.edits.len());
        let mut shift: isize = 0;
        for edit in &transaction.edits {
            let old = self
                .rope
                .slice(self.char_index(edit.range.start.0)..self.char_index(edit.range.end.0))
                .to_string();
            let new_start = edit
                .range
                .start
                .0
                .checked_add_signed(shift)
                .expect("validated offset");
            inverse_edits.push(TextEdit::new(
                TextOffset(new_start)..TextOffset(new_start + edit.replacement.len()),
                old,
            ));
            shift +=
                edit.replacement.len() as isize - (edit.range.end.0 - edit.range.start.0) as isize;
        }

        for edit in transaction.edits.iter().rev() {
            let start_char = self.char_index(edit.range.start.0);
            let end_char = self.char_index(edit.range.end.0);
            self.rope.remove(start_char..end_char);
            if !edit.replacement.is_empty() {
                self.rope.insert(start_char, &edit.replacement);
            }
        }

        // The inverse holds the text that each edit replaced, in the same
        // order, so it is also what the change reports.
        let replaced: Vec<String> = inverse_edits
            .iter()
            .map(|edit| edit.replacement.clone())
            .collect();

        for state in self.anchors.values_mut() {
            for edit in transaction.edits.iter().rev() {
                state.apply_edit(edit.range.start.0..edit.range.end.0, edit.replacement.len());
            }
        }

        self.version += 1;
        self.remember_the_change(&transaction.edits);
        Ok(AppliedTransaction {
            inverse: Transaction::new(self.version, inverse_edits),
            version: self.version,
            change: BufferChange {
                edits: transaction.edits,
                replaced,
            },
        })
    }

    /// Writes down what a change did, so that a reader who remembers an older
    /// version can be told whether the text they care about changed.
    fn remember_the_change(&mut self, edits: &[TextEdit]) {
        let ranges: Vec<Range<usize>> = edits
            .iter()
            .map(|edit| edit.range.start.0..edit.range.end.0)
            .collect();
        let deltas: Vec<isize> = edits
            .iter()
            .map(|edit| {
                edit.replacement.len() as isize - (edit.range.end.0 - edit.range.start.0) as isize
            })
            .collect();
        self.changes.push(Change {
            version: self.version,
            ranges,
            deltas,
        });
        if self.changes.len() > CHANGE_LOG_LIMIT {
            let overflow = self.changes.len() - CHANGE_LOG_LIMIT;
            self.changes.drain(0..overflow);
        }
    }

    /// Where a range that was at `version` is now.
    ///
    /// The range is the one the caller remembers: the byte range it had at
    /// `version`. The answer is where that same text is now, which is not the
    /// same numbers when the text in front of it moved.
    ///
    /// The answer is `None` when the text in the range was written to since
    /// `version`: what is there now is a different text, and a range that
    /// points at a different text is worth nothing.
    ///
    /// A version older than the log cannot be answered either: the log does
    /// not say what happened back then, and saying that nothing changed would
    /// be a lie.
    pub fn moved_range(
        &self,
        version: BufferVersion,
        range: Range<TextOffset>,
    ) -> Option<Range<TextOffset>> {
        if version > self.version {
            return None;
        }
        if version == self.version {
            return Some(range);
        }
        let oldest = self.changes.first()?.version;
        if version + 1 < oldest {
            // The log does not reach back to the version the caller remembers.
            return None;
        }
        let mut start = range.start.0;
        let mut end = range.end.0.max(range.start.0);
        for change in self
            .changes
            .iter()
            .filter(|change| change.version > version)
        {
            // The edits of one transaction are written down in the coordinates
            // of the version before it; each of them moves the ones after it.
            let mut shift: isize = 0;
            for (written, delta) in change.ranges.iter().zip(change.deltas.iter()) {
                let from = (written.start as isize + shift) as usize;
                let to = (written.end as isize + shift) as usize;
                let replacement_len = (to - from) as isize + delta;
                match step_over(start, end, from, to, replacement_len) {
                    Some((new_start, new_end)) => {
                        start = new_start;
                        end = new_end;
                    }
                    None => return None,
                }
                shift += delta;
            }
        }
        Some(TextOffset(start)..TextOffset(end))
    }

    /// Whether the text in a range is still the text it was at `version`.
    ///
    /// This is the question the context builder asks before it reads a piece of
    /// a file again: a piece whose text did not change is still the piece it
    /// was, and reading it again would be work for nothing.
    pub fn untouched_since(&self, version: BufferVersion, range: Range<TextOffset>) -> bool {
        self.moved_range(version, range).is_some()
    }

    fn validate_edits(&self, edits: &[TextEdit]) -> Result<(), ApplyError> {
        let mut previous_end = 0;
        for (index, edit) in edits.iter().enumerate() {
            let start = edit.range.start.0;
            let end = edit.range.end.0;
            if start > end || end > self.rope.len_bytes() {
                return Err(ApplyError::OutOfBounds {
                    start,
                    end,
                    len: self.rope.len_bytes(),
                });
            }
            if !self.is_char_boundary(start) || !self.is_char_boundary(end) {
                return Err(ApplyError::InvalidBoundary { start, end });
            }
            if index > 0 && start < previous_end {
                return Err(ApplyError::OverlappingEdits);
            }
            previous_end = end;
        }
        Ok(())
    }

    /// Whether `offset` sits on a UTF-8 scalar boundary.
    pub fn is_char_boundary(&self, offset: usize) -> bool {
        if offset == 0 || offset == self.rope.len_bytes() {
            return true;
        }
        // `ropey` maps a byte inside a multi-byte scalar to the scalar that
        // contains it, so a round trip through the char index tells us
        // whether the byte was a boundary.
        self.char_to_byte(self.char_index(offset)) == offset
    }

    /// Converts a byte offset into a char index.
    fn char_index(&self, byte_offset: usize) -> usize {
        self.rope.byte_to_char(byte_offset)
    }

    /// Converts a char index into a byte offset.
    fn char_to_byte(&self, char_index: usize) -> usize {
        self.rope.char_to_byte(char_index)
    }

    /// The byte offset of the character boundary before `offset`.
    ///
    /// Returns `offset` unchanged when it is already at the start of the text.
    pub fn prev_char_boundary(&self, offset: TextOffset) -> TextOffset {
        if offset.0 == 0 {
            return offset;
        }
        let char_index = self.char_index(offset.0);
        if char_index == 0 {
            return TextOffset(0);
        }
        TextOffset(self.char_to_byte(char_index - 1))
    }

    /// The byte offset of the character boundary after `offset`.
    ///
    /// Returns the end of the text when `offset` is already at the end.
    pub fn next_char_boundary(&self, offset: TextOffset) -> TextOffset {
        if offset.0 >= self.rope.len_bytes() {
            return TextOffset(self.rope.len_bytes());
        }
        let char_index = self.char_index(offset.0);
        TextOffset(self.char_to_byte(char_index + 1))
    }
}

/// How many changes a buffer remembers.
///
/// The log is there to answer one question — "did the text in this range
/// change?" — and the answer is only useful for the recent past: a reader
/// that remembers a version older than the log is told that it cannot know,
/// which is the truth.
const CHANGE_LOG_LIMIT: usize = 128;

/// Where a range is after a write.
///
/// The write replaced the bytes `from..to` with `replacement_len` bytes. The
/// answer is the range in the coordinates after the write, or `None` when the
/// write touched the range: the text in it is then a different text, and
/// pointing at it would be a lie.
fn step_over(
    start: usize,
    end: usize,
    from: usize,
    to: usize,
    replacement_len: isize,
) -> Option<(usize, usize)> {
    let removed = to - from;
    if removed == 0 {
        // A pure insertion. It either lands in front of the range, behind it,
        // or inside it.
        if from < start {
            return Some((
                (start as isize + replacement_len) as usize,
                (end as isize + replacement_len) as usize,
            ));
        }
        if from >= end {
            // Behind the range: the text of the range is where it was.
            return Some((start, end));
        }
        // Inside the range, or exactly at its start: the range now holds text
        // that was not there before.
        return None;
    }
    if to <= start {
        // The write is in front of the range: the range moves with the text.
        let delta = replacement_len - removed as isize;
        return Some((
            (start as isize + delta) as usize,
            (end as isize + delta) as usize,
        ));
    }
    if from >= end {
        // The write is behind the range: the text of the range did not move.
        return Some((start, end));
    }
    // The write is inside the range.
    None
}

/// Folds the case of ASCII letters, so a search can ignore it.
///
/// Only ASCII letters are folded: folding the case of other letters can
/// change how many bytes they take, and then a match would not be the length
/// of the text that was searched for.
fn fold(bytes: &[u8], case_sensitive: bool) -> Vec<u8> {
    if case_sensitive {
        bytes.to_vec()
    } else {
        bytes.iter().map(|byte| byte.to_ascii_lowercase()).collect()
    }
}

/// The byte ranges of every occurrence of `query` in a sequence of chunks.
///
/// The chunks are the pieces the text is stored in, and they are searched
/// without ever holding the whole text in memory. A match that reaches over
/// the border between two chunks is still found, because the window keeps the
/// tail of the previous chunk.
///
/// Matches do not overlap: the next match starts where the last one ended.
/// A replacement that was computed from overlapping matches would write the
/// same text twice.
fn find_all_in_chunks<'a>(
    chunks: impl Iterator<Item = &'a [u8]>,
    query: &str,
    case_sensitive: bool,
) -> Vec<Range<TextOffset>> {
    let needle = fold(query.as_bytes(), case_sensitive);
    if needle.is_empty() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    // The window holds the bytes that are searched: the tail of the previous
    // chunk plus the chunk that is being scanned.
    let mut window: Vec<u8> = Vec::new();
    // The document offset of the first byte in the window.
    let mut window_start = 0usize;
    // The offset the next match may start at, so matches do not overlap.
    let mut search_from = 0usize;
    for chunk in chunks {
        // The chunk starts where the window ends.
        let chunk_start = window_start + window.len();
        if case_sensitive {
            window.extend_from_slice(chunk);
        } else {
            window.extend(chunk.iter().map(|byte| byte.to_ascii_lowercase()));
        }
        let chunk_end = chunk_start + chunk.len();

        let mut from = 0usize;
        while let Some(at) = find_bytes(&window[from..], &needle) {
            let start = from + at;
            let end = start + needle.len();
            let match_start = window_start + start;
            let match_end = match_start + needle.len();
            if match_end > chunk_end {
                // The match reaches into the next chunk: it is found there.
                break;
            }
            if match_start >= search_from {
                matches.push(TextOffset(match_start)..TextOffset(match_end));
                search_from = match_end;
            }
            from = end;
        }

        // Keep the tail of the window for the next chunk.
        let keep = needle.len() - 1;
        if window.len() > keep {
            let drop = window.len() - keep;
            window.drain(..drop);
            window_start += drop;
        }
    }
    matches
}

/// Where `needle` is in `haystack`.
fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_edits_generate_a_working_inverse() {
        let mut buffer = Buffer::new("A中文Z");
        let applied = buffer
            .apply(Transaction::new(
                0,
                vec![TextEdit::new(TextOffset(1)..TextOffset(7), "Rust")],
            ))
            .unwrap();
        assert_eq!(buffer.text(), "ARustZ");
        buffer.apply(applied.inverse).unwrap();
        assert_eq!(buffer.text(), "A中文Z");
    }

    #[test]
    fn rejects_offsets_inside_a_unicode_scalar() {
        let mut buffer = Buffer::new("中文");
        let error = buffer
            .apply(Transaction::new(
                0,
                vec![TextEdit::new(TextOffset(1)..TextOffset(2), "x")],
            ))
            .unwrap_err();
        assert!(matches!(error, ApplyError::InvalidBoundary { .. }));
    }

    #[test]
    fn rejects_a_stale_transaction() {
        let mut buffer = Buffer::new("abc");
        buffer
            .apply(Transaction::new(
                0,
                vec![TextEdit::new(TextOffset(3)..TextOffset(3), "d")],
            ))
            .unwrap();
        assert!(matches!(
            buffer.apply(Transaction::new(0, vec![])),
            Err(ApplyError::StaleVersion { .. })
        ));
    }

    #[test]
    fn anchor_follows_insertions_before_it() {
        let mut buffer = Buffer::new("world");
        let anchor = buffer.anchor(TextOffset(0), Bias::Right);
        buffer
            .apply(Transaction::new(
                0,
                vec![TextEdit::new(TextOffset(0)..TextOffset(0), "hello ")],
            ))
            .unwrap();
        assert_eq!(buffer.resolve_anchor(&anchor), Some(TextOffset(6)));
    }

    #[test]
    fn bias_decides_which_side_of_an_insertion_an_anchor_lands_on() {
        let mut buffer = Buffer::new("world");
        let left = buffer.anchor(TextOffset(0), Bias::Left);
        let right = buffer.anchor(TextOffset(0), Bias::Right);
        buffer
            .apply(Transaction::new(
                0,
                vec![TextEdit::new(TextOffset(0)..TextOffset(0), "hello ")],
            ))
            .unwrap();
        assert_eq!(buffer.resolve_anchor(&left), Some(TextOffset(0)));
        assert_eq!(buffer.resolve_anchor(&right), Some(TextOffset(6)));
    }

    #[test]
    fn anchor_collapses_to_the_start_of_a_deleted_range() {
        let mut buffer = Buffer::new("hello world");
        let anchor = buffer.anchor(TextOffset(8), Bias::Right);
        buffer
            .apply(Transaction::new(
                0,
                vec![TextEdit::new(TextOffset(6)..TextOffset(11), "there")],
            ))
            .unwrap();
        assert_eq!(buffer.resolve_anchor(&anchor), Some(TextOffset(6)));
    }

    #[test]
    fn anchor_survives_an_edit_behind_it() {
        let mut buffer = Buffer::new("0123456789");
        let anchor = buffer.anchor(TextOffset(8), Bias::Right);
        buffer
            .apply(Transaction::new(
                0,
                vec![TextEdit::new(TextOffset(0)..TextOffset(2), "xx")],
            ))
            .unwrap();
        assert_eq!(buffer.resolve_anchor(&anchor), Some(TextOffset(8)));
    }

    #[test]
    fn snapshot_stays_valid_after_further_edits() {
        let mut buffer = Buffer::new("first");
        let snapshot = buffer.snapshot();
        buffer
            .apply(Transaction::new(
                0,
                vec![TextEdit::new(TextOffset(0)..TextOffset(0), "second ")],
            ))
            .unwrap();
        assert_eq!(snapshot.text(), "first");
        assert_eq!(snapshot.version(), 0);
        assert_eq!(buffer.text(), "second first");
    }

    #[test]
    fn equals_compares_the_whole_text() {
        let buffer = Buffer::new("one two\nthree");
        assert!(buffer.equals("one two\nthree"));
        assert!(!buffer.equals("one two\nthre"));
        assert!(!buffer.equals("one two\nthree\n"));
        assert!(!buffer.equals("one two\nTHREE"));
        assert!(Buffer::new("").equals(""));
    }

    #[test]
    fn rope_preserves_large_text() {
        let mut buffer = Buffer::new("a".repeat(100_000));
        assert_eq!(buffer.len(), TextOffset(100_000));
        assert_eq!(buffer.line_count(), 1);
        buffer
            .apply(Transaction::new(
                0,
                vec![TextEdit::new(
                    TextOffset(50_000)..TextOffset(50_000),
                    "middle",
                )],
            ))
            .unwrap();
        assert_eq!(buffer.len(), TextOffset(100_006));
        assert_eq!(
            &buffer.slice(TextOffset(49_995)..TextOffset(50_012)),
            "aaaaamiddleaaaaaa"
        );
    }

    #[test]
    fn lines_are_addressed_by_index() {
        let buffer = Buffer::new("first\nsecond\nthird\n");
        assert_eq!(buffer.line_count(), 4);
        assert_eq!(buffer.line_text(0), "first");
        assert_eq!(buffer.line_text(1), "second");
        assert_eq!(buffer.line_text(2), "third");
        // A document that ends with a newline has an empty last line.
        assert_eq!(buffer.line_text(3), "");
        assert_eq!(buffer.line_range(1), TextOffset(6)..TextOffset(12));
    }

    #[test]
    fn a_document_without_a_trailing_newline_has_no_empty_last_line() {
        let buffer = Buffer::new("only\nline");
        assert_eq!(buffer.line_count(), 2);
        assert_eq!(buffer.line_text(1), "line");
    }

    #[test]
    fn a_line_prefix_stops_at_the_offset() {
        let buffer = Buffer::new("first\n  second\nthird");
        assert_eq!(buffer.line_prefix(TextOffset(0)), "");
        assert_eq!(buffer.line_prefix(TextOffset(8)), "  ");
        assert_eq!(buffer.line_prefix(TextOffset(13)), "  secon");
        // The line break belongs to the line it ends, so a caret sitting on it
        // sees the line's text, not the empty line after it.
        assert_eq!(buffer.line_prefix(TextOffset(5)), "first");
        assert_eq!(buffer.line_prefix(TextOffset(14)), "  second");
    }

    #[test]
    fn a_line_prefix_does_not_copy_the_document() {
        // Reading the caret's line has to stay independent of document size;
        // the assertion that matters is that the prefix is the line, never the
        // text before the line.
        let mut text = String::new();
        for _ in 0..10_000 {
            text.push_str("line with content\n");
        }
        text.push_str("    tail");
        let buffer = Buffer::new(text);
        let end = buffer.len();
        assert_eq!(buffer.line_prefix(end), "    tail");
    }

    #[test]
    fn a_wide_character_line_keeps_its_prefix() {
        let buffer = Buffer::new("中文行\nabc");
        assert_eq!(buffer.line_prefix(TextOffset(9)), "中文行");
        assert_eq!(buffer.line_text_at(TextOffset(9)), "中文行");
        assert_eq!(buffer.line_text_at(TextOffset(10)), "abc");
    }

    #[test]
    fn characters_around_an_offset_are_the_ones_touching_it() {
        let buffer = Buffer::new("a中b");
        assert_eq!(buffer.char_before(TextOffset(0)), None);
        assert_eq!(buffer.char_after(TextOffset(0)), Some('a'));
        assert_eq!(buffer.char_before(TextOffset(1)), Some('a'));
        assert_eq!(buffer.char_after(TextOffset(1)), Some('中'));
        assert_eq!(buffer.char_before(TextOffset(4)), Some('中'));
        assert_eq!(buffer.char_after(TextOffset(4)), Some('b'));
        assert_eq!(buffer.char_before(TextOffset(5)), Some('b'));
        assert_eq!(buffer.char_after(TextOffset(5)), None);
        // A caret past the end is clamped to the end.
        assert_eq!(buffer.char_after(TextOffset(99)), None);
        assert_eq!(buffer.char_before(TextOffset(99)), Some('b'));
    }

    #[test]
    fn a_snapshot_shares_the_text_it_was_taken_from() {
        let mut buffer = Buffer::new("first\nsecond");
        let snapshot = buffer.snapshot();
        assert_eq!(snapshot.line_count(), 2);
        assert_eq!(snapshot.len(), TextOffset(12));
        assert_eq!(snapshot.slice(TextOffset(0)..TextOffset(5)), "first");
        assert_eq!(snapshot.slice(TextOffset(6)..TextOffset(12)), "second");
        buffer
            .apply(Transaction::new(
                0,
                vec![TextEdit::new(TextOffset(0)..TextOffset(0), "x")],
            ))
            .unwrap();
        // The snapshot is unaffected by later edits.
        assert_eq!(snapshot.text(), "first\nsecond");
        assert_eq!(snapshot.version(), 0);
    }

    #[test]
    fn an_empty_document_has_one_empty_line() {
        let buffer = Buffer::new("");
        assert_eq!(buffer.line_count(), 1);
        assert_eq!(buffer.line_text(0), "");
        assert_eq!(buffer.line_range(0), TextOffset(0)..TextOffset(0));
    }

    #[test]
    fn unicode_lines_keep_their_boundaries() {
        let buffer = Buffer::new("中文\nline\n");
        assert_eq!(buffer.line_count(), 3);
        assert_eq!(buffer.line_text(0), "中文");
        assert_eq!(buffer.line_range(0), TextOffset(0)..TextOffset(6));
    }

    #[test]
    fn an_offset_finds_the_line_it_is_on() {
        let buffer = Buffer::new("first\n中文\n");
        assert_eq!(buffer.line_of_offset(0), 0);
        assert_eq!(buffer.line_of_offset(4), 0);
        // The line break belongs to the line it ends.
        assert_eq!(buffer.line_of_offset(5), 0);
        assert_eq!(buffer.line_of_offset(6), 1);
        assert_eq!(buffer.line_of_offset(11), 1);
        assert_eq!(buffer.line_of_offset(12), 1);
        // The end of the text is the empty line after the last break.
        assert_eq!(buffer.line_of_offset(13), 2);
    }

    #[test]
    fn a_search_finds_every_occurrence() {
        let buffer = Buffer::new("one two one two one");
        let matches = buffer.find_all("one", true);
        assert_eq!(matches.len(), 3);
        assert_eq!(matches[0], TextOffset(0)..TextOffset(3));
        assert_eq!(matches[1], TextOffset(8)..TextOffset(11));
        assert_eq!(matches[2], TextOffset(16)..TextOffset(19));
    }

    #[test]
    fn a_search_ignores_the_case_by_default() {
        let buffer = Buffer::new("One ONE one");
        let matches = buffer.find_all("one", false);
        assert_eq!(matches.len(), 3);
        assert_eq!(matches[0], TextOffset(0)..TextOffset(3));
        assert_eq!(matches[1], TextOffset(4)..TextOffset(7));
        assert_eq!(matches[2], TextOffset(8)..TextOffset(11));
    }

    #[test]
    fn a_case_sensitive_search_only_finds_the_same_case() {
        let buffer = Buffer::new("One ONE one");
        let matches = buffer.find_all("one", true);
        assert_eq!(matches, vec![TextOffset(8)..TextOffset(11)]);
    }

    #[test]
    fn an_empty_query_matches_nothing() {
        let buffer = Buffer::new("anything");
        assert!(buffer.find_all("", false).is_empty());
        assert!(buffer.find_all("", true).is_empty());
    }

    #[test]
    fn a_search_that_finds_nothing_returns_no_matches() {
        let buffer = Buffer::new("first\nsecond");
        assert!(buffer.find_all("zzz", true).is_empty());
    }

    #[test]
    fn a_match_that_reaches_over_a_line_break_is_found() {
        let buffer = Buffer::new("first\nsecond");
        let matches = buffer.find_all("\nse", true);
        assert_eq!(matches, vec![TextOffset(5)..TextOffset(8)]);
    }

    #[test]
    fn matches_do_not_overlap() {
        // A replacement computed from overlapping matches would write the
        // same text twice, so the next match starts where the last one ended.
        let buffer = Buffer::new("aaaa");
        let matches = buffer.find_all("aa", true);
        assert_eq!(
            matches,
            vec![TextOffset(0)..TextOffset(2), TextOffset(2)..TextOffset(4)]
        );
    }

    #[test]
    fn a_match_that_reaches_over_a_chunk_border_is_found() {
        // The chunks are the pieces the text is stored in.
        let chunks: Vec<&[u8]> = vec![b"one tw", b"o one"];
        let matches = find_all_in_chunks(chunks.into_iter(), "two", true);
        assert_eq!(matches, vec![TextOffset(4)..TextOffset(7)]);
    }

    #[test]
    fn a_match_that_starts_in_the_tail_of_a_chunk_is_found() {
        let chunks: Vec<&[u8]> = vec![b"xxa", b"bc"];
        let matches = find_all_in_chunks(chunks.into_iter(), "ab", true);
        assert_eq!(matches, vec![TextOffset(2)..TextOffset(4)]);
    }

    #[test]
    fn a_case_insensitive_search_reaches_over_a_chunk_border() {
        let chunks: Vec<&[u8]> = vec![b"xxA", b"bc"];
        let matches = find_all_in_chunks(chunks.into_iter(), "ab", false);
        assert_eq!(matches, vec![TextOffset(2)..TextOffset(4)]);
    }

    #[test]
    fn a_search_over_many_chunks_finds_every_occurrence() {
        let chunks: Vec<&[u8]> = vec![b"ab", b"ab", b"ab", b"ab"];
        let matches = find_all_in_chunks(chunks.into_iter(), "ab", true);
        assert_eq!(
            matches,
            vec![
                TextOffset(0)..TextOffset(2),
                TextOffset(2)..TextOffset(4),
                TextOffset(4)..TextOffset(6),
                TextOffset(6)..TextOffset(8),
            ]
        );
    }

    #[test]
    fn a_range_that_was_not_written_to_is_still_where_it_was() {
        let mut buffer = Buffer::new("hello world");
        let range = TextOffset(6)..TextOffset(11);
        buffer
            .apply(Transaction::new(
                0,
                vec![TextEdit::new(TextOffset(0)..TextOffset(0), "oh ")],
            ))
            .unwrap();
        // The write was in front of the range, so the text of the range moved.
        assert_eq!(
            buffer.moved_range(0, range.clone()),
            Some(TextOffset(9)..TextOffset(14))
        );
        assert!(buffer.untouched_since(0, range));
    }

    #[test]
    fn a_range_that_was_written_to_has_no_honest_place() {
        let mut buffer = Buffer::new("hello world");
        let range = TextOffset(0)..TextOffset(5);
        buffer
            .apply(Transaction::new(
                0,
                vec![TextEdit::new(TextOffset(2)..TextOffset(4), "i")],
            ))
            .unwrap();
        assert_eq!(buffer.moved_range(0, range.clone()), None);
        assert!(!buffer.untouched_since(0, range));
    }

    #[test]
    fn a_write_behind_a_range_leaves_it_where_it_was() {
        let mut buffer = Buffer::new("hello world");
        let range = TextOffset(0)..TextOffset(5);
        buffer
            .apply(Transaction::new(
                0,
                vec![TextEdit::new(TextOffset(6)..TextOffset(6), "big ")],
            ))
            .unwrap();
        assert_eq!(
            buffer.moved_range(0, range.clone()),
            Some(TextOffset(0)..TextOffset(5))
        );
        assert!(buffer.untouched_since(0, range));
    }

    #[test]
    fn a_range_at_the_version_of_the_buffer_is_where_it_is() {
        let buffer = Buffer::new("hello world");
        let range = TextOffset(0)..TextOffset(5);
        assert_eq!(
            buffer.moved_range(buffer.version(), range.clone()),
            Some(range.clone())
        );
        assert!(buffer.untouched_since(buffer.version(), range));
    }

    #[test]
    fn a_version_the_log_does_not_reach_cannot_be_answered() {
        let mut buffer = Buffer::new("hello world");
        let range = TextOffset(0)..TextOffset(5);
        for index in 0..CHANGE_LOG_LIMIT + 2 {
            buffer
                .apply(Transaction::new(
                    index as u64,
                    vec![TextEdit::new(TextOffset(0)..TextOffset(0), "x")],
                ))
                .unwrap();
        }
        // The first version is older than the log: the buffer cannot say what
        // happened, and it says so instead of guessing.
        assert_eq!(buffer.moved_range(0, range.clone()), None);
        assert!(!buffer.untouched_since(0, range));
    }

    #[test]
    fn two_buffers_are_not_the_same_buffer() {
        let one = Buffer::new("same text");
        let another = Buffer::new("same text");
        assert_ne!(one.id(), another.id());
        assert_eq!(one.id(), one.text_reader().id());
    }
}
