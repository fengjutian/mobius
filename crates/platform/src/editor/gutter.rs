//! The strip with the line numbers, on the left of the text.
//!
//! The numbers are the numbers of the **logical** lines of the document: a
//! line that wraps shows its number beside its first row. Counting screen rows
//! would say something different from what the status bar says about the
//! caret, and the person would not know which of the two is right.

use std::collections::BTreeMap;

use mobius_render::{FrameScene, Rect, TextFamily, TextStyle};
use mobius_text::Buffer;
use mobius_ui::{RowKind, TextMeasurer, VisualLine};

use crate::folding::{FoldArrow, arrow_at, arrow_rect};
use crate::icons::Icon;
use crate::theme::Palette;

/// The mark of a line that git knows has changed.
///
/// The mark is the change itself: it is defined where git is asked, and it
/// is used here to say what happened to the line.
pub use crate::git::LineChange as GitMark;

/// The space between the numbers and the text of the document.
const PADDING: f32 = 8.0;
/// How far the number is moved down, so that its bottom line is the bottom
/// line of the text.
const BASELINE_OFFSET: f32 = 3.0;
/// How wide the band of a line that git knows has changed is.
const GIT_BAND_WIDTH: f32 = 3.0;

/// One line number, and where it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct GutterLine {
    /// The number of the line, counting from one.
    pub number: usize,
    /// Whether this visual row starts the logical line.
    pub show_number: bool,
    /// Whether the caret is on this line.
    pub current: bool,
    /// Where the number is drawn.
    pub rect: Rect,
    /// The arrow that folds the region that starts on this line, if there is one.
    pub fold: Option<FoldArrow>,
    /// The mark of git, when git knows that this line has changed.
    pub git: Option<GitMark>,
}

/// The numbers of the lines that are on screen.
///
/// `visual` are the rows of the text that are on screen: a row of the text
/// is not always a line of the document. `current` is the line of the
/// document the caret is on, counting from zero. `line_height` is the height
/// of one line of the text: a number and the line it belongs to have to be
/// on the same row, and the text can be drawn bigger or smaller.
///
/// `arrows` are the regions that can be folded: the arrow is drawn next to
/// the first row of the line the region starts on.
pub fn lines(
    buffer: &Buffer,
    visual: &[VisualLine],
    gutter: Rect,
    current: usize,
    line_height: f32,
    arrows: &[FoldArrow],
) -> Vec<GutterLine> {
    if buffer.is_empty() {
        return Vec::new();
    }
    visual
        .iter()
        // A row that holds a code lens is not a row of the document: it has
        // no number of its own, and the number of the line below it stays on
        // the line itself.
        .filter(|row| row.kind == RowKind::Text)
        .map(|row| {
            let logical_line = buffer.line_of_offset(row.range.start);
            let first_row = row.range.start == buffer.line_range(logical_line).start.0;
            let number = logical_line + 1;
            GutterLine {
                number,
                show_number: first_row,
                current: number == current + 1,
                rect: Rect::new(
                    gutter.origin.x,
                    gutter.origin.y + row.y,
                    gutter.size.width,
                    line_height,
                ),
                fold: if first_row {
                    arrow_at(arrows, number - 1)
                } else {
                    None
                },
                git: None,
            }
        })
        .collect()
}

/// The numbers of the lines that are on screen, with the marks of git.
///
/// The numbers are the same ones `lines` gives: the marks of git are put on
/// them, so that the line that has changed can be seen without being told
/// about it in words.
///
/// `git` says what happened to a line, by the number of the line, counting
/// from one.
pub fn lines_with_git(
    buffer: &Buffer,
    visual: &[VisualLine],
    gutter: Rect,
    current: usize,
    line_height: f32,
    arrows: &[FoldArrow],
    git: &BTreeMap<usize, GitMark>,
) -> Vec<GutterLine> {
    lines(buffer, visual, gutter, current, line_height, arrows)
        .into_iter()
        .map(|mut line| {
            line.git = git.get(&line.number).copied();
            line
        })
        .collect()
}

/// Draws the numbers.
///
/// The numbers are right-aligned: the ones of a long line end where the ones
/// of a short line end, so that the eye can follow the column.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    scene: &mut FrameScene,
    viewport: Rect,
    gutter: Rect,
    numbers: &[GutterLine],
    font_size: f32,
    line_height: f32,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    for number in numbers {
        if number.current {
            // The line the caret is on is a little lighter: the person has to
            // find it without counting.
            //
            // The color behind the line the caret is on.
            scene.push_quad(number.rect, theme.window.editor_gutter_background, viewport);
        }
        // The band of a line that git knows has changed is on the left of
        // the numbers: it says what happened to the line in one color, and
        // the color is the one of the change itself.
        if let Some(mark) = number.git {
            let color = match mark {
                GitMark::Added => theme.window.git_added,
                GitMark::Modified => theme.window.git_modified,
                GitMark::Deleted => theme.window.git_deleted,
            };
            scene.push_quad(
                Rect::new(
                    gutter.origin.x,
                    number.rect.origin.y,
                    GIT_BAND_WIDTH,
                    line_height,
                ),
                color,
                viewport,
            );
        }
        // The arrow of the region that can be folded is on the left of the
        // numbers: it says that there is more text under that line.
        if let Some(fold) = number.fold {
            let y = number.rect.origin.y - gutter.origin.y;
            crate::icons::draw(
                scene,
                viewport,
                arrow_rect(gutter, y, line_height),
                if fold.folded {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronDown
                },
                // The color of the arrow that folds a region.
                theme.window.gutter_arrow_foreground,
            );
        }
        if !number.show_number {
            continue;
        }
        let text = number.number.to_string();
        let width = measurer.measure(&text, font_size).width;
        scene.push_text(
            text,
            Rect::new(
                gutter.max_x() - PADDING - width,
                number.rect.origin.y + BASELINE_OFFSET,
                width + 2.0,
                line_height,
            ),
            TextStyle {
                clip: viewport,
                // The color of the number of the line the caret is on, or the
                // color of a line number.
                color: if number.current {
                    theme.window.editor_line_number_active_foreground
                } else {
                    theme.window.editor_line_number_foreground
                },
                font_size,
                line_height,
                family: TextFamily::SansSerif,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mobius_ui::MonospaceMeasurer;

    /// The colors of the window, as the default theme gives them.
    fn theme() -> Palette {
        let window = crate::theme::Window::from_colors(&std::collections::BTreeMap::new());
        Palette {
            text: crate::theme::Text::from_colors(&std::collections::HashMap::new(), &window),
            window,
        }
    }

    /// The height of one line of the text.
    const LINE_HEIGHT: f32 = 22.0;
    /// The size the numbers are drawn at.
    const FONT_SIZE: f32 = 13.0;

    /// The gutter of a window that is 800 pixels wide.
    fn gutter() -> Rect {
        Rect::new(280.0, 34.0, 56.0, 400.0)
    }

    /// A buffer with three lines.
    fn buffer() -> Buffer {
        Buffer::new("one\ntwo\nthree")
    }

    /// The rows of the text that are on screen.
    fn rows(buffer: &Buffer) -> Vec<VisualLine> {
        let mut measurer = MonospaceMeasurer::new(8.0);
        mobius_ui::TextLayout::build(buffer, 0, 10, 400.0, 16.0, LINE_HEIGHT, &[], &mut measurer)
            .lines
    }
    #[test]
    fn every_line_of_the_document_has_a_number() {
        let buffer = buffer();
        let numbers = lines(&buffer, &rows(&buffer), gutter(), 0, LINE_HEIGHT, &[]);
        assert_eq!(
            numbers.iter().map(|line| line.number).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
    }

    #[test]
    fn wrapped_rows_keep_git_marks_without_repeating_the_line_number() {
        let buffer = Buffer::new("one two three four five\nend");
        let mut measurer = MonospaceMeasurer::new(8.0);
        let rows = mobius_ui::TextLayout::build(
            &buffer,
            0,
            10,
            40.0,
            16.0,
            LINE_HEIGHT,
            &[],
            &mut measurer,
        )
        .lines;
        let gutter = gutter();
        let git = BTreeMap::from([(1, GitMark::Added)]);
        let numbers = lines_with_git(&buffer, &rows, gutter, 0, LINE_HEIGHT, &[], &git);
        assert!(numbers[0].show_number);
        assert_eq!(numbers[1].number, 1);
        assert!(!numbers[1].show_number);
        assert_eq!(numbers[1].git, Some(GitMark::Added));
        assert!(!lines(&buffer, &rows[1..], gutter, 0, LINE_HEIGHT, &[])[0].show_number);

        let mut scene = FrameScene::default();
        draw(
            &mut scene,
            gutter,
            gutter,
            &numbers,
            FONT_SIZE,
            LINE_HEIGHT,
            &mut measurer,
            &theme(),
        );
        let labels: Vec<_> = scene
            .glyph_runs
            .iter()
            .map(|run| run.text.as_str())
            .collect();
        assert_eq!(labels, ["1", "2"]);
    }

    #[test]
    fn the_number_is_the_number_of_the_line_of_the_document() {
        let buffer = buffer();
        let rows = rows(&buffer);
        // The second row of the text is the second line of the document.
        assert_eq!(rows[1].range.start, 4);
        let numbers = lines(&buffer, &rows, gutter(), 0, LINE_HEIGHT, &[]);
        assert_eq!(numbers[1].number, 2);
    }

    #[test]
    fn the_line_of_the_caret_is_the_one_that_is_marked() {
        let buffer = buffer();
        let numbers = lines(&buffer, &rows(&buffer), gutter(), 1, LINE_HEIGHT, &[]);
        assert!(numbers[1].current);
        assert!(!numbers[0].current);
        assert!(!numbers[2].current);
    }

    #[test]
    fn the_numbers_are_on_the_rows_of_the_text() {
        let buffer = buffer();
        let rows = rows(&buffer);
        let numbers = lines(&buffer, &rows, gutter(), 0, LINE_HEIGHT, &[]);
        assert_eq!(numbers[0].rect.origin.y, gutter().origin.y);
        assert_eq!(numbers[1].rect.origin.y, gutter().origin.y + rows[1].y);
    }

    #[test]
    fn the_numbers_are_right_aligned() {
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(8.0);
        let numbers = vec![
            GutterLine {
                number: 9,
                show_number: true,
                current: false,
                rect: Rect::new(0.0, 0.0, 56.0, 22.0),
                fold: None,
                git: None,
            },
            GutterLine {
                number: 100,
                show_number: true,
                current: false,
                rect: Rect::new(0.0, 22.0, 56.0, 22.0),
                fold: None,
                git: None,
            },
        ];
        draw(
            &mut scene,
            Rect::new(0.0, 0.0, 800.0, 600.0),
            Rect::new(0.0, 0.0, 56.0, 400.0),
            &numbers,
            FONT_SIZE,
            LINE_HEIGHT,
            &mut measurer,
            &theme(),
        );
        assert_eq!(scene.glyph_runs.len(), 2);
        let one = scene.glyph_runs[0].bounds;
        let two = scene.glyph_runs[1].bounds;
        assert_eq!(
            one.max_x(),
            two.max_x(),
            "the numbers end in the same place"
        );
    }

    #[test]
    fn the_arrow_of_a_region_is_on_the_line_it_starts_on() {
        let buffer = buffer();
        let arrows = vec![FoldArrow {
            line: 1,
            folded: false,
        }];
        let numbers = lines(&buffer, &rows(&buffer), gutter(), 0, LINE_HEIGHT, &arrows);
        assert_eq!(numbers[1].fold, Some(arrows[0]));
        assert!(numbers[0].fold.is_none());
        assert!(numbers[2].fold.is_none());
    }

    #[test]
    fn the_arrow_of_a_folded_region_is_drawn() {
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(8.0);
        let numbers = vec![GutterLine {
            number: 1,
            show_number: true,
            current: false,
            rect: Rect::new(0.0, 0.0, 56.0, 22.0),
            fold: Some(FoldArrow {
                line: 0,
                folded: true,
            }),
            git: None,
        }];
        draw(
            &mut scene,
            Rect::new(0.0, 0.0, 800.0, 600.0),
            Rect::new(0.0, 0.0, 56.0, 400.0),
            &numbers,
            FONT_SIZE,
            LINE_HEIGHT,
            &mut measurer,
            &theme(),
        );
        assert!(
            scene
                .glyph_runs
                .iter()
                .any(|run| run.family == TextFamily::Icon),
            "the arrow of the region is drawn"
        );
    }

    /// A diff of one file, as `git diff --unified=0` gives it.
    fn diff(hunks: &str) -> String {
        format!(
            "diff --git a/a.txt b/a.txt
index 1111111..2222222 100644
--- a/a.txt
+++ b/a.txt
{hunks}"
        )
    }

    #[test]
    fn a_diff_of_nothing_has_no_changed_lines() {
        let changes = crate::git::changed_lines("");
        assert!(changes.added().is_empty());
        assert!(changes.deleted().is_empty());
        assert!(changes.modified().is_empty());
        assert!(changes.marks().is_empty());
    }

    #[test]
    fn the_lines_that_are_new_are_found() {
        let changes = crate::git::changed_lines(&diff(
            "@@ -10,0 +11,2 @@ fn main() {
+one
+two
",
        ));
        assert_eq!(changes.added(), vec![11..13]);
        assert!(changes.deleted().is_empty());
        assert!(changes.modified().is_empty());
    }

    #[test]
    fn the_lines_that_are_gone_are_found() {
        let changes = crate::git::changed_lines(&diff(
            "@@ -5,2 +4,0 @@ fn main() {
-old
-old
",
        ));
        assert_eq!(changes.deleted(), vec![5..7]);
        assert!(changes.added().is_empty());
        assert!(changes.modified().is_empty());
    }

    #[test]
    fn a_line_that_took_the_place_of_another_line_is_changed() {
        let changes = crate::git::changed_lines(&diff(
            "@@ -5,1 +5,1 @@ fn main() {
-old
+new
",
        ));
        assert_eq!(changes.modified(), vec![5..6]);
        assert_eq!(changes.deleted(), vec![5..6]);
        assert!(changes.added().is_empty());
    }

    #[test]
    fn every_piece_of_a_change_is_found() {
        let changes = crate::git::changed_lines(&diff(
            "@@ -1,0 +2,1 @@
+one
@@ -8,1 +9,1 @@
-old
+new
",
        ));
        assert_eq!(changes.added(), vec![2..3]);
        assert_eq!(changes.modified(), vec![9..10]);
    }

    #[test]
    fn the_header_without_a_count_is_read() {
        let changes = crate::git::changed_lines(&diff(
            "@@ -1 +1 @@
-old
+new
",
        ));
        assert_eq!(changes.modified(), vec![1..2]);
    }

    #[test]
    fn the_marks_of_the_lines_are_given() {
        let changes = crate::git::changed_lines(&diff(
            "@@ -1,0 +2,1 @@
+one
@@ -8,1 +9,1 @@
-old
+new
@@ -20,2 +21,0 @@
-gone
-gone
",
        ));
        let marks = changes.marks();
        assert_eq!(marks.get(&2), Some(&GitMark::Added));
        assert_eq!(marks.get(&9), Some(&GitMark::Modified));
        // The lines that are gone have no line of their own: the mark is on
        // the line above the place where they were taken away.
        assert_eq!(marks.get(&21), Some(&GitMark::Deleted));
    }

    #[test]
    fn the_mark_of_a_line_is_taken_from_the_map() {
        let buffer = buffer();
        let mut git = BTreeMap::new();
        git.insert(2usize, GitMark::Added);
        let numbers = lines_with_git(&buffer, &rows(&buffer), gutter(), 0, LINE_HEIGHT, &[], &git);
        assert_eq!(numbers[1].git, Some(GitMark::Added));
        assert!(numbers[0].git.is_none());
        assert!(numbers[2].git.is_none());
    }

    #[test]
    fn the_band_of_a_line_that_has_changed_is_drawn() {
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(8.0);
        let theme = theme();
        let numbers = vec![GutterLine {
            number: 1,
            show_number: true,
            current: false,
            rect: Rect::new(gutter().origin.x, gutter().origin.y, 56.0, LINE_HEIGHT),
            fold: None,
            git: Some(GitMark::Added),
        }];
        draw(
            &mut scene,
            Rect::new(0.0, 0.0, 800.0, 600.0),
            gutter(),
            &numbers,
            FONT_SIZE,
            LINE_HEIGHT,
            &mut measurer,
            &theme,
        );
        assert!(
            scene
                .quads
                .iter()
                .any(|quad| quad.color == theme.window.git_added),
            "the band of the line that was added is drawn"
        );
        assert!(
            scene.quads.iter().any(|quad| quad.bounds.size.width == 3.0),
            "the band is a narrow one"
        );
    }
}
