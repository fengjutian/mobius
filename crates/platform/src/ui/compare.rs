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

use codeweaver_render::{FrameScene, Rect, TextFamily, TextStyle};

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
    let matches = codeweaver_diff::diff_lines(&disk_lines, &buffer_lines).unwrap_or_default();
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
    let height = (HEAD + PADDING * 2.0 + shown as f32 * LINE_HEIGHT).min(body.size.height - 20.0);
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
            Rect::new(box_.origin.x + PADDING + 76.0, top, half - 76.0, LINE_HEIGHT),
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
