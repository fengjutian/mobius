pub(crate) mod compare {
    //! The comparison of the file on disk with the text in the editor.
    //!
    //! A file that was changed on disk while it was open cannot be saved without
    //! a decision, and the decision needs both versions side by side. This is
    //! that side-by-side view: the file on the left, the buffer on the right,
    //! and the lines that are not the same marked.
    //!
    //! The comparison is a pure calculation: the two texts go in and the rows
    //! come out. The drawing is done by the window, which knows where the box
    //! goes.

    use mobius_render::{FrameScene, Rect, TextFamily, TextStyle};

    use crate::theme::Palette;

    /// One row of the comparison.
    ///
    /// A row has a line on the left, a line on the right, or both. A line that
    /// is only on one side is a line that the other side does not have.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Difference {
        /// The line of the file on disk, counting from one.
        pub disk_line: Option<usize>,
        /// The line of the buffer, counting from one.
        pub buffer_line: Option<usize>,
        /// The text of the file on disk.
        pub disk: String,
        /// The text of the buffer.
        pub buffer: String,
    }

    impl Difference {
        /// Whether the two sides hold the same text.
        pub fn is_the_same(&self) -> bool {
            self.disk_line.is_some() && self.buffer_line.is_some() && self.disk == self.buffer
        }
    }

    /// The two texts, row by row.
    ///
    /// The lines that are the same are kept, so that the rows of the two texts
    /// stand next to each other; a line that only one of them has gets a row of
    /// its own.
    pub fn the_differences(disk: &str, buffer: &str) -> Vec<Difference> {
        let disk_lines: Vec<&str> = disk.lines().collect();
        let buffer_lines: Vec<&str> = buffer.lines().collect();
        // The two texts that share nothing cannot be lined up: the whole file is
        // one row then.
        let matches = mobius_diff::diff_lines(&disk_lines, &buffer_lines).unwrap_or_default();
        let mut rows = Vec::new();
        let mut disk_index = 0usize;
        let mut buffer_index = 0usize;
        for (disk_at, buffer_at) in matches {
            // The lines before the pair that matches are not in the other text.
            while disk_index < disk_at || buffer_index < buffer_at {
                let has_disk = disk_index < disk_at;
                let has_buffer = buffer_index < buffer_at;
                rows.push(Difference {
                    disk_line: has_disk.then_some(disk_index + 1),
                    buffer_line: has_buffer.then_some(buffer_index + 1),
                    disk: if has_disk {
                        disk_lines[disk_index].to_owned()
                    } else {
                        String::new()
                    },
                    buffer: if has_buffer {
                        buffer_lines[buffer_index].to_owned()
                    } else {
                        String::new()
                    },
                });
                disk_index += 1;
                buffer_index += 1;
            }
            // The pair that matches is the same on both sides.
            rows.push(Difference {
                disk_line: Some(disk_at + 1),
                buffer_line: Some(buffer_at + 1),
                disk: disk_lines[disk_at].to_owned(),
                buffer: buffer_lines[buffer_at].to_owned(),
            });
            disk_index = disk_at + 1;
            buffer_index = buffer_at + 1;
        }
        // What is left at the end is not in the other text either.
        while disk_index < disk_lines.len() || buffer_index < buffer_lines.len() {
            let has_disk = disk_index < disk_lines.len();
            let has_buffer = buffer_index < buffer_lines.len();
            rows.push(Difference {
                disk_line: has_disk.then_some(disk_index + 1),
                buffer_line: has_buffer.then_some(buffer_index + 1),
                disk: if has_disk {
                    disk_lines[disk_index].to_owned()
                } else {
                    String::new()
                },
                buffer: if has_buffer {
                    buffer_lines[buffer_index].to_owned()
                } else {
                    String::new()
                },
            });
            disk_index += 1;
            buffer_index += 1;
        }
        rows
    }

    /// The rows where the two sides are not the same.
    ///
    /// The rows that are the same are of no use to the person who is looking at
    /// the comparison: they are looking for the place where the two texts differ.
    pub fn the_changed(rows: &[Difference]) -> Vec<&Difference> {
        rows.iter().filter(|row| !row.is_the_same()).collect()
    }

    /// How many rows are not the same.
    pub fn how_many_changed(rows: &[Difference]) -> usize {
        rows.iter().filter(|row| !row.is_the_same()).count()
    }

    /// The width of the box of the comparison.
    const WIDTH: f32 = 760.0;
    /// The height of one row of the comparison.
    const LINE_HEIGHT: f32 = 18.0;
    /// The padding around the rows.
    const PADDING: f32 = 8.0;
    /// The height of the head of the box.
    const HEAD: f32 = 26.0;
    /// How many rows are shown at once.
    const VISIBLE: usize = 20;

    /// Draws the comparison.
    ///
    /// The box floats over the editor: the person is looking at the two versions
    /// of the file, not at the file.
    pub fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        body: Rect,
        path: &str,
        rows: &[Difference],
        theme: &Palette,
    ) {
        let changed = the_changed(rows);
        if changed.is_empty() {
            return;
        }
        let shown = changed.len().min(VISIBLE);
        let height =
            (HEAD + PADDING * 2.0 + shown as f32 * LINE_HEIGHT).min(body.size.height - 20.0);
        let width = WIDTH.min(body.size.width - 20.0);
        let x = body.origin.x + (body.size.width - width) / 2.0;
        let y = body.origin.y + (body.size.height - height) / 2.0;
        let box_ = Rect::new(x.max(body.origin.x), y.max(body.origin.y), width, height);

        // The ground of the box.
        scene.push_overlay_quad(box_, theme.window.widget_background, viewport);
        // The line along the top of the box.
        scene.push_overlay_quad(
            Rect::new(box_.origin.x, box_.origin.y, box_.size.width, 1.0),
            theme.window.widget_border,
            viewport,
        );
        // The head says which file is compared with which.
        let head = format!("比较：{path}（左边是磁盘上的，右边是编辑器里的）");
        scene.push_overlay_text(
            head,
            Rect::new(
                box_.origin.x + PADDING,
                box_.origin.y + 4.0,
                box_.size.width - PADDING * 2.0,
                HEAD,
            ),
            TextStyle {
                clip: box_,
                color: theme.window.list_foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );

        let half = (box_.size.width - PADDING * 2.0) / 2.0;
        for (row, difference) in changed.iter().take(shown).enumerate() {
            let top = box_.origin.y + HEAD + row as f32 * LINE_HEIGHT;
            // The number of the line says where the text came from.
            let number = match (difference.disk_line, difference.buffer_line) {
                (Some(disk), Some(buffer)) => format!("{disk} / {buffer}"),
                (Some(disk), None) => format!("{disk} / —"),
                (None, Some(buffer)) => format!("— / {buffer}"),
                (None, None) => "— / —".to_owned(),
            };
            scene.push_overlay_text(
                number,
                Rect::new(box_.origin.x + PADDING, top, 70.0, LINE_HEIGHT),
                TextStyle {
                    clip: box_,
                    color: theme.window.text_quiet,
                    font_size: 12.0,
                    line_height: LINE_HEIGHT,
                    family: TextFamily::Monospace,
                },
            );
            // The text of the file on disk.
            scene.push_overlay_text(
                difference.disk.clone(),
                Rect::new(
                    box_.origin.x + PADDING + 76.0,
                    top,
                    half - 76.0,
                    LINE_HEIGHT,
                ),
                TextStyle {
                    clip: box_,
                    color: theme.window.diff_removed_foreground,
                    font_size: 13.0,
                    line_height: LINE_HEIGHT,
                    family: TextFamily::Monospace,
                },
            );
            // The text of the buffer.
            scene.push_overlay_text(
                difference.buffer.clone(),
                Rect::new(box_.origin.x + PADDING + half, top, half, LINE_HEIGHT),
                TextStyle {
                    clip: box_,
                    color: theme.window.diff_added_foreground,
                    font_size: 13.0,
                    line_height: LINE_HEIGHT,
                    family: TextFamily::Monospace,
                },
            );
        }
        if changed.len() > shown {
            let more = format!("还有 {} 行不一样", changed.len() - shown);
            scene.push_overlay_text(
                more,
                Rect::new(
                    box_.origin.x + PADDING,
                    box_.origin.y + box_.size.height - LINE_HEIGHT,
                    box_.size.width - PADDING * 2.0,
                    LINE_HEIGHT,
                ),
                TextStyle {
                    clip: box_,
                    color: theme.window.text_quiet,
                    font_size: 12.0,
                    line_height: LINE_HEIGHT,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn two_texts_that_are_the_same_have_no_difference() {
            let rows = the_differences("one\ntwo\n", "one\ntwo\n");
            assert_eq!(rows.len(), 2);
            assert!(rows.iter().all(|row| row.is_the_same()));
            assert_eq!(how_many_changed(&rows), 0);
        }

        #[test]
        fn a_line_that_is_only_in_the_buffer_gets_a_row_of_its_own() {
            let rows = the_differences("one\ntwo\n", "one\ntwo\nthree\n");
            assert_eq!(rows.len(), 3);
            let last = &rows[2];
            assert_eq!(last.disk_line, None);
            assert_eq!(last.buffer_line, Some(3));
            assert_eq!(last.buffer, "three");
            assert_eq!(how_many_changed(&rows), 1);
        }

        #[test]
        fn a_line_that_is_only_on_the_disk_gets_a_row_of_its_own() {
            let rows = the_differences("one\ntwo\nthree\n", "one\ntwo\n");
            let last = &rows[2];
            assert_eq!(last.disk_line, Some(3));
            assert_eq!(last.buffer_line, None);
            assert_eq!(last.disk, "three");
        }

        #[test]
        fn a_line_that_is_different_is_shown_on_both_sides() {
            let rows = the_differences("one\ntwo\n", "one\nTWO\n");
            assert_eq!(rows.len(), 2);
            let changed = the_changed(&rows);
            assert_eq!(changed.len(), 1);
            assert_eq!(changed[0].disk, "two");
            assert_eq!(changed[0].buffer, "TWO");
            assert_eq!(changed[0].disk_line, Some(2));
            assert_eq!(changed[0].buffer_line, Some(2));
        }

        #[test]
        fn the_line_numbers_say_where_the_text_came_from() {
            let rows = the_differences("one\ntwo\nthree\n", "one\nTWO\nthree\n");
            let changed = the_changed(&rows);
            assert_eq!(changed.len(), 1);
            assert_eq!(changed[0].disk_line, Some(2));
            assert_eq!(changed[0].buffer_line, Some(2));
        }

        #[test]
        fn two_texts_that_share_nothing_are_one_row() {
            let rows = the_differences("one\n", "two\n");
            // The lines cannot be lined up: every line of one side has a row of
            // its own.
            assert!(rows.iter().all(|row| !row.is_the_same()));
            assert_eq!(how_many_changed(&rows), rows.len());
        }

        #[test]
        fn an_empty_file_and_a_full_one_are_different() {
            let rows = the_differences("", "one\n");
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].disk_line, None);
            assert_eq!(rows[0].buffer, "one");
        }
    }
}

pub(crate) mod diff_review {
    //! Applying an approved change to a buffer.
    //!
    //! The agent proposes a change as a unified diff. The user approves the
    //! blocks they want. This module turns that into text and puts it into the
    //! buffer — but only when the text the change was computed against is still
    //! the text that is there.
    //!
    //! When it is not, the change and the buffer have to be merged rather than
    //! one of them overwriting the other. The merge follows diff3: a region only
    //! one side changed is taken from that side, and a region both sides changed
    //! differently is a conflict the user settles.

    use std::collections::BTreeSet;

    use mobius_agent_ui::DiffProposal;
    use mobius_diff::{self, Choice, Merge};

    /// What happened when a change was applied.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ApplyOutcome {
        /// The change was written into the buffer.
        Applied {
            /// The text the buffer should hold now.
            text: String,
            /// How many blocks were written.
            hunks: usize,
            /// How many lines the buffer grew by.
            added: usize,
            /// How many lines the buffer lost.
            removed: usize,
            /// The version of the buffer before the change.
            from_version: u64,
            /// The version of the buffer after the change.
            to_version: u64,
        },
        /// The change does not fit the text that is there.
        ///
        /// The text was not changed: a change that does not fit is not applied
        /// somewhere else either.
        DoesNotFit {
            /// Which block did not fit.
            hunk: usize,
            /// The line the block starts at.
            line: usize,
            /// What the block expected to find there.
            expected: String,
            /// What is actually there.
            found: String,
        },
        /// The buffer moved on and the two changes disagree.
        ///
        /// The text was not changed. The conflicts are what the user has to
        /// settle before the change can be applied.
        Conflict {
            /// The conflict itself.
            merge: Merge,
        },
    }

    /// Applies the approved blocks of a proposal to the buffer's text.
    ///
    /// `base_text` is the text the proposal was computed against and
    /// `base_version` the version of the buffer at that time. `current_text` and
    /// `current_version` are what the buffer holds now.
    ///
    /// The version is the thing that decides the path: the same version means
    /// the change still fits, a different version means the two have to be
    /// merged.
    pub fn apply_proposal(
        proposal: &DiffProposal,
        patch: &str,
        base_text: &str,
        base_version: u64,
        current_text: &str,
        current_version: u64,
        approved: &BTreeSet<usize>,
    ) -> ApplyOutcome {
        if proposal.from_snapshot {
            return apply_snapshot(proposal, base_text, current_text, current_version, approved);
        }
        let Some(file) = mobius_diff::parse_unified(patch)
            .into_iter()
            .find(|file| mobius_diff::same_file(&file.path, &proposal.path))
        else {
            return ApplyOutcome::DoesNotFit {
                hunk: 0,
                line: 1,
                expected: proposal.path.clone(),
                found: String::new(),
            };
        };

        // The change is computed against the base, so that is what it is applied
        // to. The result is then merged into what the buffer holds now.
        let hunks: Vec<mobius_diff::Hunk> = file
            .hunks
            .iter()
            .enumerate()
            .filter(|(index, _)| approved.contains(index))
            .map(|(_, hunk)| hunk.clone())
            .collect();
        // The blocks were already picked, so all of the ones that are left are
        // the ones to apply.
        let all = hunks.iter().enumerate().map(|(index, _)| index).collect();
        let proposed = match mobius_diff::apply_hunks(base_text, &hunks, &all) {
            Ok(text) => text,
            Err(mobius_diff::ApplyError::Stale {
                hunk,
                line,
                expected,
                found,
            }) => {
                return ApplyOutcome::DoesNotFit {
                    hunk,
                    line,
                    expected,
                    found,
                };
            }
            Err(mobius_diff::ApplyError::Empty { hunk }) => {
                return ApplyOutcome::DoesNotFit {
                    hunk,
                    line: 1,
                    expected: String::new(),
                    found: String::new(),
                };
            }
        };

        let added = file.added_lines();
        let removed = file.removed_lines();

        if base_version == current_version {
            // Nothing moved: the change is the new text.
            return ApplyOutcome::Applied {
                text: proposed,
                hunks: approved.len(),
                added,
                removed,
                from_version: base_version,
                to_version: current_version,
            };
        }

        // The buffer moved on. The base is what both sides started from, the
        // current text is what the user has now, and the proposed text is what
        // the agent wanted.
        //
        // The merge decides on its own whether the two can be combined: a region
        // only one side changed is taken from that side, and a region both sides
        // changed differently is a conflict. The change not fitting the current
        // text is exactly what a conflict looks like, so it is not refused here.
        //
        // Two texts that share nothing cannot be aligned, so there is nothing to
        // merge them on. That is the one case where the change is refused
        // instead of being merged.
        if !can_align(base_text, current_text) {
            return ApplyOutcome::DoesNotFit {
                hunk: 0,
                line: 1,
                expected: "the text the change was made against".to_owned(),
                found: "text that shares nothing with it".to_owned(),
            };
        }

        let merge = mobius_diff::merge_three_way(base_text, current_text, &proposed);
        if merge.has_conflicts() {
            return ApplyOutcome::Conflict { merge };
        }

        ApplyOutcome::Applied {
            text: merge.render(&[]),
            hunks: approved.len(),
            added,
            removed,
            from_version: current_version,
            to_version: current_version,
        }
    }

    fn apply_snapshot(
        proposal: &DiffProposal,
        base: &str,
        current: &str,
        version: u64,
        approved: &BTreeSet<usize>,
    ) -> ApplyOutcome {
        if base != current {
            return ApplyOutcome::DoesNotFit {
                hunk: 0,
                line: proposal.hunks.first().map_or(1, |hunk| hunk.line),
                expected: "Agent 编辑前的文件内容".into(),
                found: "文件内容已变化，请重新生成改动".into(),
            };
        }
        let lines: Vec<_> = base.split_inclusive('\n').collect();
        let mut text = String::with_capacity(base.len());
        let (mut cursor, mut added, mut removed) = (0, 0, 0);
        for (index, hunk) in proposal.hunks.iter().enumerate() {
            if !approved.contains(&index) {
                continue;
            }
            let start = hunk.line.saturating_sub(1);
            let end = start.saturating_add(hunk.removed.len());
            if start < cursor || end > lines.len() || lines[start..end] != hunk.removed {
                return ApplyOutcome::DoesNotFit {
                    hunk: index,
                    line: hunk.line,
                    expected: hunk.removed.concat(),
                    found: lines.get(start..end).unwrap_or_default().concat(),
                };
            }
            for line in &lines[cursor..start] {
                text.push_str(line);
            }
            for line in &hunk.added {
                text.push_str(line);
            }
            cursor = end;
            added += hunk.added.len();
            removed += hunk.removed.len();
        }
        for line in &lines[cursor..] {
            text.push_str(line);
        }
        ApplyOutcome::Applied {
            text,
            hunks: approved.len(),
            added,
            removed,
            from_version: version,
            to_version: version,
        }
    }

    /// Whether the two texts can be aligned at all.
    ///
    /// Two texts that share nothing cannot be merged: there is no point to merge
    /// them on, and pretending otherwise would produce a text that is neither
    /// side's. Sharing one line is enough to align on.
    pub fn can_align(base: &str, current: &str) -> bool {
        let base_lines: Vec<&str> = base.lines().collect();
        let current_lines: Vec<&str> = current.lines().collect();
        match mobius_diff::diff_lines(&base_lines, &current_lines) {
            Some(matches) => !matches.is_empty(),
            None => false,
        }
    }

    /// The text the merged change produces.
    ///
    /// It is only called once the conflicts are settled; a merge with conflicts
    /// left in it is not a text to write into a buffer.
    pub fn merged_text(merge: &Merge, choices: &[Choice]) -> String {
        merge.render(choices)
    }

    /// How many blocks the user has to settle.
    pub fn conflict_count(merge: &Merge) -> usize {
        merge.conflicts.len()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use mobius_agent_ui::{DiffProposal, HunkEntry};

        #[test]
        fn snapshot_applies_only_approved_blocks_and_preserves_line_endings() {
            let mut proposal = proposal("f.txt", 2);
            proposal.from_snapshot = true;
            proposal.hunks[0].removed = vec!["old\r\n".into()];
            proposal.hunks[0].added = vec!["new\r\n".into()];
            proposal.hunks[1].removed = vec!["end\r\n".into()];
            proposal.hunks[1].added = vec!["end".into()];
            let base = "old\r\nend\r\n";
            let approved = BTreeSet::from([1]);
            let outcome = apply_proposal(&proposal, "", base, 1, base, 2, &approved);
            assert!(
                matches!(outcome, ApplyOutcome::Applied { text, hunks: 1, .. } if text == "old\r\nend")
            );
            let outcome =
                apply_proposal(&proposal, "", base, 1, "user edit\r\nend\r\n", 1, &approved);
            assert!(matches!(outcome, ApplyOutcome::DoesNotFit { .. }));
        }

        fn proposal(path: &str, hunks: usize) -> DiffProposal {
            DiffProposal {
                from_snapshot: false,
                path: path.to_owned(),
                hunks: (0..hunks)
                    .map(|index| HunkEntry {
                        line: index + 1,
                        added: vec!["new".to_owned()],
                        removed: vec!["old".to_owned()],
                        decision: mobius_agent_ui::HunkDecision::Approved,
                    })
                    .collect(),
                base_version: Some(1),
                base_text: None,
            }
        }

        const PATCH: &str = "--- a/f.txt\n+++ b/f.txt\n@@ -1,1 +1,2 @@\n keep\n-old\n+new\n";

        #[test]
        fn a_change_that_fits_is_applied() {
            let approved = BTreeSet::from([0usize]);
            let outcome = apply_proposal(
                &proposal("f.txt", 1),
                PATCH,
                "keep\nold\n",
                1,
                "keep\nold\n",
                1,
                &approved,
            );
            match outcome {
                ApplyOutcome::Applied {
                    text,
                    hunks,
                    added,
                    removed,
                    from_version,
                    to_version,
                } => {
                    assert_eq!(text, "keep\nnew\n");
                    assert_eq!(hunks, 1);
                    assert_eq!(added, 1);
                    assert_eq!(removed, 1);
                    assert_eq!(from_version, 1);
                    assert_eq!(to_version, 1);
                }
                other => panic!("the wrong outcome: {other:?}"),
            }
        }

        #[test]
        fn a_rejected_block_does_not_reach_the_buffer() {
            let approved = BTreeSet::new();
            let outcome = apply_proposal(
                &proposal("f.txt", 1),
                PATCH,
                "keep\nold\n",
                1,
                "keep\nold\n",
                1,
                &approved,
            );
            match outcome {
                ApplyOutcome::Applied { text, hunks, .. } => {
                    assert_eq!(text, "keep\nold\n");
                    assert_eq!(hunks, 0);
                }
                other => panic!("the wrong outcome: {other:?}"),
            }
        }

        #[test]
        fn only_the_approved_block_is_applied() {
            let patch =
                "--- a/f.txt\n+++ b/f.txt\n@@ -1,1 +1,2 @@\n a\n+A\n@@ -3,1 +4,2 @@\n c\n+C\n";
            let approved = BTreeSet::from([0usize]);
            let outcome = apply_proposal(
                &proposal("f.txt", 2),
                patch,
                "a\nb\nc\n",
                1,
                "a\nb\nc\n",
                1,
                &approved,
            );
            match outcome {
                ApplyOutcome::Applied { text, hunks, .. } => {
                    assert_eq!(text, "a\nA\nb\nc\n");
                    assert_eq!(hunks, 1);
                }
                other => panic!("the wrong outcome: {other:?}"),
            }
        }

        #[test]
        fn a_change_that_does_not_fit_is_refused() {
            let approved = BTreeSet::from([0usize]);
            let outcome = apply_proposal(
                &proposal("f.txt", 1),
                PATCH,
                "keep\nold\n",
                1,
                "something else\n",
                2,
                &approved,
            );
            match outcome {
                ApplyOutcome::DoesNotFit { line, .. } => assert_eq!(line, 1),
                other => panic!("the wrong outcome: {other:?}"),
            }
        }

        #[test]
        fn a_change_against_a_moved_buffer_becomes_a_conflict() {
            let approved = BTreeSet::from([0usize]);
            // The buffer changed the very line the agent wanted to change.
            let outcome = apply_proposal(
                &proposal("f.txt", 1),
                PATCH,
                "keep\nold\n",
                1,
                "keep\nMINE\n",
                2,
                &approved,
            );
            match outcome {
                ApplyOutcome::Conflict { merge } => {
                    assert!(merge.has_conflicts());
                    assert_eq!(merge.conflicts.len(), 1);
                }
                other => panic!("the wrong outcome: {other:?}"),
            }
        }

        #[test]
        fn a_change_against_a_moved_buffer_merges_when_they_do_not_overlap() {
            let approved = BTreeSet::from([0usize]);
            // The agent changes the first line; the user changes the last one.
            // An unchanged line between them keeps the two apart.
            let patch = "--- a/f.txt\n+++ b/f.txt\n@@ -1,1 +1,2 @@\n keep\n+AGENT\n@@ -3,1 +4,1 @@\n tail\n";
            let outcome = apply_proposal(
                &proposal("f.txt", 2),
                patch,
                "keep\nmiddle\ntail\n",
                1,
                "keep\nmiddle\nMINE\n",
                2,
                &approved,
            );
            match outcome {
                ApplyOutcome::Applied { text, .. } => {
                    assert_eq!(text, "keep\nAGENT\nmiddle\nMINE\n");
                }
                other => panic!("the wrong outcome: {other:?}"),
            }
        }

        #[test]
        fn a_change_that_touches_the_same_line_as_the_buffer_is_a_conflict() {
            let approved = BTreeSet::from([0usize]);
            let outcome = apply_proposal(
                &proposal("f.txt", 1),
                PATCH,
                "keep\nold\n",
                1,
                "keep\nMINE\n",
                2,
                &approved,
            );
            match outcome {
                ApplyOutcome::Conflict { merge } => {
                    assert!(merge.has_conflicts());
                    assert_eq!(merge.conflicts.len(), 1);
                }
                other => panic!("the wrong outcome: {other:?}"),
            }
        }

        #[test]
        fn a_conflict_is_settled_by_the_choice() {
            let approved = BTreeSet::from([0usize]);
            let outcome = apply_proposal(
                &proposal("f.txt", 1),
                PATCH,
                "keep\nold\n",
                1,
                "keep\nMINE\n",
                2,
                &approved,
            );
            let ApplyOutcome::Conflict { merge } = outcome else {
                panic!("there was no conflict");
            };
            assert_eq!(conflict_count(&merge), 1);
            assert_eq!(merged_text(&merge, &[Choice::Ours]), "keep\nMINE\n");
            assert_eq!(merged_text(&merge, &[Choice::Theirs]), "keep\nnew\n");
        }
    }
}
