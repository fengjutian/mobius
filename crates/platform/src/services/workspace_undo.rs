//! Undo across files: one edit touches several files, one Ctrl+Z takes all of
//! them back.
//!
//! The editor's own undo stack is one stack per document, and one edit is one
//! step. An edit that spans files is different: a find and replace over the
//! workspace touches several files, and taking it back should also be a single
//! Ctrl+Z that puts **all** of them back.
//!
//! [`WorkspaceUndo`] is the stack that holds such cross-file edits. [`UndoGroup`]
//! is one cross-file edit (one undo unit), and every [`DocumentUndo`] inside it
//! is the record of one file.
//!
//! # The order of the entries in a group
//!
//! When one edit changes the files A and B, the rollback has to go in **the
//! reverse of the order the edit was applied in**: the file that was changed
//! last is taken back first. Cross-file changes often depend on that order (a
//! line written in one file may be a line number in another), and the offsets
//! do not line up when the order is wrong.
//!
//! [`UndoGroup`] takes care of that: the entries of a group are already sorted
//! in rollback order, and the caller applies them in the order
//! [`UndoGroup::steps`] gives.
//!
//! # This module does not touch the window
//!
//! The module only keeps the records; it does not own the buffers. Writing the
//! inverse transaction back into the document is the job of the caller
//! ([`UndoApplier`]). That way it can be unit tested and does not depend on the
//! state of the window.

use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use mobius_text::{Buffer, BufferVersion, TextEdit, TextOffset, Transaction};

/// The text of a file before and after one cross-file edit.
///
/// Edits inside a buffer do not need it: the buffer knows its own text, and the
/// inverse transaction is enough. Edits that reach the disk do need it — when
/// the file is not in the editor, these two texts are the only thing that says
/// which of them has to be written back. It also answers the question of
/// whether the record is still current: when the text of the file does not
/// match it, someone has touched the file since this edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileContent {
    /// The text before the edit.
    pub before: String,
    /// The text after the edit.
    pub after: String,
}

impl FileContent {
    /// The text before and after the edit.
    pub fn new(before: impl Into<String>, after: impl Into<String>) -> Self {
        Self {
            before: before.into(),
            after: after.into(),
        }
    }
}

/// The record one file leaves behind in a cross-file edit.
///
/// It keeps the books on both ends: the inverse transaction takes the file back
/// to how it was before this edit, the forward transaction makes this edit
/// again. Both are needed: an undo only needs the inverse transaction, a redo
/// needs the forward one, and the inverse transaction does not imply the forward
/// one (it only knows what it replaced, not what replaced it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentUndo {
    /// The path of this file in the editor.
    pub path: PathBuf,
    /// The inverse transaction that takes this edit back.
    pub inverse: Transaction,
    /// The edit itself: the forward transaction that makes this edit again.
    pub transaction: Transaction,
    /// The carets before the edit.
    pub carets_from: Vec<TextOffset>,
    /// The carets after the edit.
    pub carets_to: Vec<TextOffset>,
    /// The text of this file before and after the edit.
    ///
    /// Without it the record only covers files that live in a buffer: once the
    /// file is closed and opened again, the inverse transaction has nowhere to
    /// land.
    pub content: Option<FileContent>,
}

impl DocumentUndo {
    /// The record one file leaves behind in a cross-file edit.
    pub fn new(
        path: impl Into<PathBuf>,
        inverse: Transaction,
        transaction: Transaction,
        carets_from: Vec<TextOffset>,
        carets_to: Vec<TextOffset>,
    ) -> Self {
        Self {
            path: path.into(),
            inverse,
            transaction,
            carets_from,
            carets_to,
            content: None,
        }
    }

    /// A record that also carries the text before and after the edit.
    pub fn with_content(
        path: impl Into<PathBuf>,
        inverse: Transaction,
        transaction: Transaction,
        carets_from: Vec<TextOffset>,
        carets_to: Vec<TextOffset>,
        content: FileContent,
    ) -> Self {
        Self {
            path: path.into(),
            inverse,
            transaction,
            carets_from,
            carets_to,
            content: Some(content),
        }
    }
}

/// The state one undo unit is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupState {
    /// The edit is still in the document: the group carries the edit itself.
    Applied,
    /// The edit has been taken back: the group carries the inverse transaction.
    Undone,
}

/// A cross-file edit, which is one step of the workspace undo stack.
///
/// A group is one edit, no matter how many files it touches: when the user
/// presses Ctrl+Z once, every file of the group goes back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoGroup {
    /// The files of the group, in the order this time has to walk them.
    entries: Vec<Arc<DocumentUndo>>,
    /// The state this group is in.
    state: GroupState,
    /// How the editor looked when this group was done.
    mark: Option<UndoMark>,
}

impl UndoGroup {
    /// A cross-file edit.
    ///
    /// `entries` is in the order the edit was **applied** in: A, which was
    /// changed first, comes before B, which was changed later. Undoing turns
    /// that order around (see [`WorkspaceUndo::undo`]).
    pub fn new(entries: Vec<DocumentUndo>) -> Self {
        Self::with_mark(entries, None)
    }

    /// A cross-file edit, together with how the editor looked when it was done.
    ///
    /// The mark answers the question of which edit is the most recent one: when
    /// the user has changed something in a document after the bulk edit, Ctrl+Z
    /// should take that change back first, not this group. A group without a
    /// mark always counts as the most recent one.
    pub fn with_mark(entries: Vec<DocumentUndo>, mark: Option<UndoMark>) -> Self {
        Self {
            entries: entries.into_iter().map(Arc::new).collect(),
            state: GroupState::Applied,
            mark,
        }
    }

    /// How the editor looked when this group was done.
    pub fn mark(&self) -> Option<&UndoMark> {
        self.mark.as_ref()
    }

    /// The state this group is in.
    pub fn state(&self) -> GroupState {
        self.state
    }

    /// The files of the group, in the order this time has to walk them.
    pub fn entries(&self) -> &[Arc<DocumentUndo>] {
        &self.entries
    }

    /// How many files this edit touched.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// This edit touched no file at all.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The steps this group walks.
    ///
    /// The order is the order to walk: the group that an undo gets is in
    /// rollback order (the file changed last goes first), the group that a redo
    /// gets is in apply order (the file changed first goes first).
    ///
    /// The transaction follows the direction: on an undo it is the inverse
    /// transaction, on a redo the forward one. The carets are the carets the
    /// document should have once the step is done.
    pub fn steps(&self) -> impl Iterator<Item = DocumentStep<'_>> {
        let state = self.state;
        self.entries.iter().map(move |entry| match state {
            GroupState::Applied => DocumentStep {
                entry: entry.as_ref(),
                path: entry.path.as_path(),
                transaction: &entry.transaction,
                carets: &entry.carets_to,
                undoing: false,
            },
            GroupState::Undone => DocumentStep {
                entry: entry.as_ref(),
                path: entry.path.as_path(),
                transaction: &entry.inverse,
                carets: &entry.carets_from,
                undoing: true,
            },
        })
    }

    /// The other state of the same group: the entries are in the other order and
    /// the direction is reversed.
    ///
    /// Apply order and rollback order are each other's reverse, so reversing
    /// once is enough.
    fn flipped(&self) -> Self {
        let mut entries = self.entries.clone();
        entries.reverse();
        let state = match self.state {
            GroupState::Applied => GroupState::Undone,
            GroupState::Undone => GroupState::Applied,
        };
        Self {
            entries,
            state,
            mark: self.mark.clone(),
        }
    }
}

/// How the editor looked when a group of cross-file edits was done.
///
/// The undo stack has to know whether this group is the **most recent** edit:
/// when the user has changed something in a document after the bulk edit, Ctrl+Z
/// should take that change back first, not this group. The mark records the
/// undo stack depth of every open document at that moment — a depth that has
/// changed means someone touched the document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UndoMark {
    /// Every open document and its undo stack depth at that time.
    pub depths: Vec<(PathBuf, usize)>,
}

impl UndoMark {
    /// The depths of a group of documents.
    pub fn new(depths: Vec<(PathBuf, usize)>) -> Self {
        Self { depths }
    }

    /// The undo stack depth of this document at that time.
    ///
    /// A document that was not recorded is a newly opened one: its depth is
    /// zero.
    pub fn depth_of(&self, path: &Path) -> Option<usize> {
        self.depths
            .iter()
            .find(|(known, _)| known == path)
            .map(|(_, depth)| *depth)
    }
}

/// One step of a group: what has to be written back to one file.
#[derive(Clone, Copy, Debug)]
pub struct DocumentStep<'a> {
    /// The record this file left behind.
    ///
    /// The record holds both ends: the inverse transaction and the forward one,
    /// plus the text before and after the edit. Going back needs the inverse
    /// transaction, going forward needs the forward one, and to tell which of
    /// them is the one to use now, the record itself has to be in sight.
    pub entry: &'a DocumentUndo,
    /// This file.
    pub path: &'a Path,
    /// The transaction to apply.
    pub transaction: &'a Transaction,
    /// The carets this file should have once the step is done.
    pub carets: &'a [TextOffset],
    /// Whether this step takes the file back or makes the file again.
    pub undoing: bool,
}

/// Writes the transactions of a group back into the documents.
///
/// The workspace undo stack only keeps the records, the text lives in the
/// documents. Who writes a transaction back is up to the caller.
pub trait UndoApplier {
    /// Writes one step back into its document.
    ///
    /// `step.transaction` is the transaction this step applies (the inverse
    /// transaction on an undo, the forward one on a redo), `step.carets` are the
    /// carets the document should have once the step is done.
    fn apply(&mut self, step: &DocumentStep<'_>) -> Result<(), String>;
}

impl<F> UndoApplier for F
where
    F: FnMut(&DocumentStep<'_>) -> Result<(), String>,
{
    fn apply(&mut self, step: &DocumentStep<'_>) -> Result<(), String> {
        (*self)(step)
    }
}

/// The workspace level undo stack: every edit that touches more than one file
/// lives here.
///
/// One step of the stack is a whole cross-file edit, not a single step in a
/// single file. When the user presses Ctrl+Z once, every file of the group
/// goes back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceUndo {
    /// The edits that are still in the documents.
    undo: Vec<UndoGroup>,
    /// The edits that have been taken back and can be made again.
    redo: Vec<UndoGroup>,
}

impl WorkspaceUndo {
    /// An empty stack.
    pub fn new() -> Self {
        Self::default()
    }

    /// Pushes one undo unit.
    ///
    /// Pushing a new unit clears the redo stack: the text in the documents is
    /// not what the redo side thinks it is anymore, so that branch cannot be
    /// walked again. This is the same rule as the editor's own undo stack.
    pub fn push(&mut self, group: UndoGroup) {
        // A new change invalidates the redo branch.
        self.redo.clear();
        self.undo.push(group);
    }

    /// Takes the most recent cross-file edit and turns it into the "taken back"
    /// state.
    ///
    /// Every file of the group that comes out carries the inverse transaction,
    /// and the files are in **rollback order**: the file that was changed last
    /// goes back first. The caller applies them in the order
    /// [`UndoGroup::steps`] gives, and the whole group goes back.
    pub fn undo(&mut self) -> Option<UndoGroup> {
        let group = self.undo.pop()?;
        let undone = group.flipped();
        self.redo.push(undone.clone());
        Some(undone)
    }

    /// Takes the most recent edit that was taken back and turns it into the
    /// "made again" state.
    ///
    /// Every file of the group that comes out carries the forward transaction,
    /// and the files are in **apply order**.
    pub fn redo(&mut self) -> Option<UndoGroup> {
        let group = self.redo.pop()?;
        let applied = group.flipped();
        self.undo.push(applied.clone());
        Some(applied)
    }

    /// Takes the most recent cross-file edit back and writes every file.
    ///
    /// This is what one Ctrl+Z looks like for a cross-file edit: every file of
    /// the group is written back, none of them is left out.
    ///
    /// When a file cannot be written halfway through, the group is taken off the
    /// redo stack: an edit that is half taken back cannot be made again as it
    /// was, and forcing it would only make the files that are not taken back
    /// worse.
    pub fn undo_with<A: UndoApplier>(
        &mut self,
        applier: &mut A,
    ) -> Result<Option<UndoGroup>, String> {
        let Some(group) = self.undo() else {
            return Ok(None);
        };
        for step in group.steps() {
            if let Err(error) = applier.apply(&step) {
                self.redo.pop();
                return Err(error);
            }
        }
        Ok(Some(group))
    }

    /// Makes the most recent edit that was taken back again and writes every
    /// file.
    pub fn redo_with<A: UndoApplier>(
        &mut self,
        applier: &mut A,
    ) -> Result<Option<UndoGroup>, String> {
        let Some(group) = self.redo() else {
            return Ok(None);
        };
        for step in group.steps() {
            if let Err(error) = applier.apply(&step) {
                self.undo.pop();
                return Err(error);
            }
        }
        Ok(Some(group))
    }

    /// The group at the top of the stack, the one that has not been taken back.
    ///
    /// The caller uses it to tell which edit is the most recent one.
    pub fn peek(&self) -> Option<&UndoGroup> {
        self.undo.last()
    }

    /// Whether there is a cross-file edit to take back.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether there is a cross-file edit to make again.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// How many steps can still be taken back.
    pub fn depth(&self) -> usize {
        self.undo.len()
    }

    /// How many steps can still be made again.
    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }
}

/// One hit of a find and replace: which file, which place, what to put there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditMatch {
    /// The file the hit is in.
    pub path: PathBuf,
    /// The place of the hit in the file.
    pub range: Range<TextOffset>,
    /// What to put there.
    pub replacement: String,
}

impl EditMatch {
    /// One hit of a find and replace.
    pub fn new(
        path: impl Into<PathBuf>,
        range: Range<TextOffset>,
        replacement: impl Into<String>,
    ) -> Self {
        Self {
            path: path.into(),
            range,
            replacement: replacement.into(),
        }
    }
}

/// A plan of edits on one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEditPlan {
    /// This file.
    pub path: PathBuf,
    /// The edits, in the order they have to be applied in.
    pub edits: Vec<TextEdit>,
}

impl FileEditPlan {
    /// A plan of edits on one file.
    pub fn new(path: impl Into<PathBuf>, edits: Vec<TextEdit>) -> Self {
        Self {
            path: path.into(),
            edits,
        }
    }

    /// The transaction of these edits.
    ///
    /// `base_version` is the version of the file before the edits go in: a
    /// transaction that was computed against an old version is rejected by the
    /// buffer, instead of the document being damaged.
    pub fn transaction(&self, base_version: BufferVersion) -> Transaction {
        Transaction::new(base_version, self.edits.clone())
    }
}

/// An edit that touches more than one file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BulkEdit {
    /// The files this edit touches, in the order they are applied in.
    pub plans: Vec<FileEditPlan>,
}

impl BulkEdit {
    /// An edit that touches more than one file.
    pub fn new(plans: Vec<FileEditPlan>) -> Self {
        Self { plans }
    }

    /// Turns this edit into **one** undo unit.
    ///
    /// One BulkEdit takes one step of the workspace undo stack: that is where
    /// "one Ctrl+Z takes everything back" comes from — no matter how many files
    /// this edit touches, the stack only gets one step.
    ///
    /// The caller fills in the inverse transaction of every file: the module
    /// does not have the buffers of the individual files and cannot compute the
    /// inverse transaction — it holds the text that was replaced, and only the
    /// one who wrote the edits into the buffer has it. `entry` is asked once
    /// for every file, and the answer is the record of that file after the
    /// edit was applied; answering `None` means the file did not change in the
    /// end and does not go into this undo unit.
    ///
    /// The order of the group is the order of the plans: the file changed first
    /// goes back first (reversed when the group is taken back).
    pub fn into_undo_group<F>(self, entry: F) -> UndoGroup
    where
        F: FnMut(&FileEditPlan) -> Option<DocumentUndo>,
    {
        let entries = self.plans.iter().filter_map(entry).collect();
        UndoGroup::new(entries)
    }
}

/// Sorts a group of hits into a cross-file edit plan.
///
/// The hits of one file are sorted by place: a buffer transaction wants the
/// edits to be ordered and not to overlap, and edits out of order are rejected
/// by the buffer. The order of the files is the order in which the hits first
/// appear.
pub fn plan_bulk_edit(matches: &[EditMatch]) -> BulkEdit {
    let mut plans: Vec<FileEditPlan> = Vec::new();
    for hit in matches {
        let edit = TextEdit::new(hit.range.clone(), hit.replacement.clone());
        match plans.iter_mut().find(|plan| plan.path == hit.path) {
            Some(plan) => plan.edits.push(edit),
            None => plans.push(FileEditPlan::new(hit.path.clone(), vec![edit])),
        }
    }
    for plan in &mut plans {
        plan.edits
            .sort_by_key(|edit| (edit.range.start, edit.range.end));
    }
    BulkEdit::new(plans)
}

/// Plans a find and replace across files.
///
/// `files` are the files to search and their text. A file without a hit does
/// not go into the plan.
pub fn plan_replace(
    files: &[(PathBuf, String)],
    query: &str,
    replacement: &str,
    case_sensitive: bool,
) -> BulkEdit {
    let mut matches = Vec::new();
    for (path, text) in files {
        let buffer = Buffer::new(text.as_str());
        for range in buffer.find_all(query, case_sensitive) {
            matches.push(EditMatch::new(path.clone(), range, replacement));
        }
    }
    plan_bulk_edit(&matches)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records what is written back into the documents.
    #[derive(Default)]
    struct Recorder {
        steps: Vec<(PathBuf, Transaction, Vec<TextOffset>)>,
    }

    impl UndoApplier for Recorder {
        fn apply(&mut self, step: &DocumentStep<'_>) -> Result<(), String> {
            self.steps.push((
                step.path.to_path_buf(),
                step.transaction.clone(),
                step.carets.to_vec(),
            ));
            Ok(())
        }
    }

    fn transaction(replacement: &str) -> Transaction {
        Transaction::new(
            0,
            vec![TextEdit::new(TextOffset(0)..TextOffset(1), replacement)],
        )
    }

    /// A group that touches these files.
    fn group(paths: &[&str]) -> UndoGroup {
        UndoGroup::new(
            paths
                .iter()
                .map(|path| {
                    DocumentUndo::new(
                        PathBuf::from(path),
                        transaction("back"),
                        transaction("forward"),
                        vec![TextOffset(0)],
                        vec![TextOffset(1)],
                    )
                })
                .collect(),
        )
    }

    #[test]
    fn a_change_goes_back_and_comes_again() {
        let mut stack = WorkspaceUndo::new();
        let pushed = group(&["a.rs"]);
        stack.push(pushed.clone());

        assert!(stack.can_undo());
        assert_eq!(stack.depth(), 1);

        let undone = stack.undo().expect("there is a change to take back");
        assert_eq!(undone.state(), GroupState::Undone);
        assert!(stack.can_redo());
        assert_eq!(stack.redo_depth(), 1);

        let applied = stack.redo().expect("there is a change to make again");
        assert_eq!(applied.state(), GroupState::Applied);
        assert_eq!(
            applied, pushed,
            "the change comes back exactly as it went in"
        );
        assert_eq!(stack.depth(), 1);
        assert!(!stack.can_redo());
    }

    #[test]
    fn one_undo_takes_every_file_back() {
        let mut stack = WorkspaceUndo::new();
        stack.push(group(&["a.rs", "b.rs"]));

        let mut recorder = Recorder::default();
        let undone = stack
            .undo_with(&mut recorder)
            .expect("every file is written back")
            .expect("there is a change to take back");

        assert_eq!(
            recorder.steps.len(),
            2,
            "one undo writes every file of the change back"
        );
        assert_eq!(recorder.steps[0].0, PathBuf::from("b.rs"));
        assert_eq!(recorder.steps[1].0, PathBuf::from("a.rs"));
        assert_eq!(undone.state(), GroupState::Undone);
    }

    #[test]
    fn the_files_are_taken_back_in_the_reverse_order() {
        // A changed after B was changed, so B has to be taken back first:
        // the offsets of A were written against the text of B.
        let mut stack = WorkspaceUndo::new();
        stack.push(group(&["a.rs", "b.rs"]));

        let mut recorder = Recorder::default();
        stack
            .undo_with(&mut recorder)
            .expect("every file is written back");

        let order: Vec<_> = recorder
            .steps
            .iter()
            .map(|(path, _, _)| path.to_path_buf())
            .collect();
        assert_eq!(
            order,
            vec![PathBuf::from("b.rs"), PathBuf::from("a.rs")],
            "the file that was changed last is taken back first"
        );
    }

    #[test]
    fn a_rollback_writes_the_inverse_transaction() {
        let mut stack = WorkspaceUndo::new();
        stack.push(group(&["a.rs"]));

        let mut recorder = Recorder::default();
        stack
            .undo_with(&mut recorder)
            .expect("the file is written back");

        assert_eq!(
            recorder.steps[0].1,
            transaction("back"),
            "the rollback writes the inverse, not the change itself"
        );
        assert_eq!(
            recorder.steps[0].2,
            vec![TextOffset(0)],
            "the caret goes back to where it was before the change"
        );
    }

    #[test]
    fn a_redo_makes_the_change_again_in_the_order_it_was_made() {
        let mut stack = WorkspaceUndo::new();
        stack.push(group(&["a.rs", "b.rs"]));

        let mut recorder = Recorder::default();
        stack
            .undo_with(&mut recorder)
            .expect("every file is written back");
        recorder.steps.clear();

        let applied = stack
            .redo_with(&mut recorder)
            .expect("every file is written back again")
            .expect("there is a change to make again");

        assert_eq!(applied.state(), GroupState::Applied);
        let order: Vec<_> = recorder
            .steps
            .iter()
            .map(|(path, _, _)| path.to_path_buf())
            .collect();
        assert_eq!(
            order,
            vec![PathBuf::from("a.rs"), PathBuf::from("b.rs")],
            "the change is made again in the order it was made"
        );
        assert_eq!(
            recorder.steps[0].1,
            transaction("forward"),
            "the redo writes the change itself"
        );
    }

    #[test]
    fn a_new_change_drops_the_redo_branch() {
        let mut stack = WorkspaceUndo::new();
        stack.push(group(&["a.rs"]));
        stack.undo().expect("there is a change to take back");
        assert!(stack.can_redo());

        stack.push(group(&["b.rs"]));
        assert!(
            !stack.can_redo(),
            "a new change invalidates the redo branch"
        );
        assert_eq!(stack.depth(), 1);
    }

    #[test]
    fn an_empty_stack_has_nothing_to_take_back() {
        let mut stack = WorkspaceUndo::new();
        assert!(stack.undo().is_none());
        assert!(stack.redo().is_none());
        assert_eq!(stack.depth(), 0);
        assert_eq!(stack.redo_depth(), 0);
        assert!(!stack.can_undo());
        assert!(!stack.can_redo());

        let mut recorder = Recorder::default();
        assert!(
            stack
                .undo_with(&mut recorder)
                .expect("nothing to do")
                .is_none()
        );
        assert!(recorder.steps.is_empty());
    }

    #[test]
    fn a_bulk_edit_is_one_undo_unit() {
        let bulk = plan_bulk_edit(&[
            EditMatch::new("a.rs", TextOffset(0)..TextOffset(1), "x"),
            EditMatch::new("b.rs", TextOffset(2)..TextOffset(3), "y"),
            EditMatch::new("a.rs", TextOffset(4)..TextOffset(5), "z"),
        ]);

        let group = bulk.into_undo_group(|plan| {
            Some(DocumentUndo::new(
                plan.path.clone(),
                transaction("back"),
                transaction("forward"),
                vec![TextOffset(0)],
                vec![TextOffset(1)],
            ))
        });
        assert_eq!(group.len(), 2, "the change touched two files");

        let mut stack = WorkspaceUndo::new();
        stack.push(group);
        assert_eq!(
            stack.depth(),
            1,
            "a bulk edit is one step of the workspace undo stack"
        );

        let mut recorder = Recorder::default();
        stack
            .undo_with(&mut recorder)
            .expect("every file is written back");
        assert_eq!(recorder.steps.len(), 2);
        assert_eq!(stack.depth(), 0, "one undo took the whole change back");
    }

    #[test]
    fn the_plan_groups_the_hits_by_file() {
        let bulk = plan_bulk_edit(&[
            EditMatch::new("a.rs", TextOffset(4)..TextOffset(5), "z"),
            EditMatch::new("b.rs", TextOffset(2)..TextOffset(3), "y"),
            EditMatch::new("a.rs", TextOffset(0)..TextOffset(1), "x"),
        ]);

        assert_eq!(bulk.plans.len(), 2);
        assert_eq!(bulk.plans[0].path, PathBuf::from("a.rs"));
        assert_eq!(bulk.plans[1].path, PathBuf::from("b.rs"));
        assert_eq!(
            bulk.plans[0].edits[0].range,
            TextOffset(0)..TextOffset(1),
            "the edits of one file are in the order they have to be applied in"
        );
        assert_eq!(bulk.plans[0].edits[1].range, TextOffset(4)..TextOffset(5));
    }

    #[test]
    fn a_plan_carries_the_edits_of_its_file() {
        let bulk = plan_bulk_edit(&[EditMatch::new("a.rs", TextOffset(0)..TextOffset(1), "x")]);
        let transaction = bulk.plans[0].transaction(7);
        assert_eq!(transaction.base_version, 7);
        assert_eq!(transaction.edits.len(), 1);
        assert_eq!(transaction.edits[0].replacement, "x");
    }

    #[test]
    fn a_search_and_replace_over_several_files_is_planned() {
        let files = vec![
            (PathBuf::from("a.rs"), "one two one".to_owned()),
            (PathBuf::from("b.rs"), "nothing here".to_owned()),
            (PathBuf::from("c.rs"), "one one".to_owned()),
        ];
        let bulk = plan_replace(&files, "one", "1", true);

        assert_eq!(bulk.plans.len(), 2, "the file without a hit is left out");
        assert_eq!(bulk.plans[0].path, PathBuf::from("a.rs"));
        assert_eq!(bulk.plans[0].edits.len(), 2);
        assert_eq!(bulk.plans[1].path, PathBuf::from("c.rs"));
        assert_eq!(bulk.plans[1].edits.len(), 2);
    }
}
