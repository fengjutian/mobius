//! The text layout: which characters are where on screen.
//!
//! The layout turns a buffer into the visual lines that fit in a viewport.
//! A logical line (one line of the file) becomes one or more *visual* lines
//! when it is longer than the viewport is wide.
//!
//! The layout is built for a viewport, not for the whole document: measuring
//! a hundred megabytes to draw forty lines would be absurd.

use std::ops::Range;

use mobius_text::{Buffer, TextOffset};

use crate::measure::{LineMetrics, TextMeasurer};

/// Which visible row owns an offset shared by two soft-wrapped rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WrapAffinity {
    #[default]
    Upstream,
    Downstream,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisualPosition {
    pub offset: usize,
    pub affinity: WrapAffinity,
}

/// One visual line: a piece of a logical line that fits the viewport width.
#[derive(Clone, Debug, PartialEq)]
pub struct VisualLine {
    pub hints: Vec<PositionedHint>,
    /// The byte range of this visual line in the document.
    pub range: Range<usize>,
    /// The text of the visual line.
    pub text: String,
    /// The x offset of every byte boundary, relative to the line's start.
    pub boundaries: Vec<f32>,
    /// Where this row starts in the logical line, in pixels.
    ///
    /// A wrapped row is a piece of the logical line. Its glyphs can be drawn
    /// from the shape of the whole line when the run is moved left by this
    /// much: the shape does not have to be made again for the piece.
    pub source_x: f32,
    /// The y offset of the line, in pixels from the top of the layout.
    pub y: f32,
    /// What this row holds.
    pub kind: RowKind,
}

/// What a row of the layout holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowKind {
    /// A row of the text of the document.
    #[default]
    Text,
    /// A row of text that belongs **above** a line of the document.
    ///
    /// A code lens is one of these: it says something about the line below it,
    /// and it is not part of the text of the document. It takes a row of its
    /// own and pushes the line below it down, the way VS Code draws it.
    ///
    /// The caret never comes to rest on such a row: it is not text, and a
    /// caret between two characters of a lens would be a caret in the middle
    /// of nothing.
    Decoration,
}

/// A row of text that belongs above a line of the document.
///
/// The row is drawn above the line it belongs to, and the line is pushed
/// down: the text of the document never moves over it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoration {
    /// The line of the document the row sits above, counting from zero.
    pub line: usize,
    /// The text of the row.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineHint {
    pub offset: usize,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PositionedHint {
    pub offset: usize,
    pub text: String,
    pub x: f32,
    pub width: f32,
}

impl VisualLine {
    /// The x offset of a byte offset within this line.
    pub fn offset_at(&self, byte_offset: usize) -> f32 {
        if let Some(hint) = self.hints.iter().find(|hint| hint.offset == byte_offset) {
            return hint.x;
        }
        let index = byte_offset.saturating_sub(self.range.start);
        self.boundaries
            .get(index)
            .copied()
            .unwrap_or_else(|| self.boundaries.last().copied().unwrap_or(0.0))
    }

    pub fn text_offset_at(&self, offset: usize) -> f32 {
        self.offset_at(offset)
            + self
                .hints
                .iter()
                .filter(|hint| hint.offset == offset)
                .map(|hint| hint.width)
                .sum::<f32>()
    }

    /// The byte offsets of the line's characters, in order.
    fn char_boundaries(&self) -> Vec<usize> {
        let mut offsets = vec![self.range.start];
        offsets.extend(
            self.text
                .char_indices()
                .skip(1)
                .map(|(index, _)| self.range.start + index),
        );
        offsets.push(self.range.end);
        offsets
    }
}

/// The visual lines of a viewport.
#[derive(Clone, Debug, Default)]
pub struct TextLayout {
    /// The visual lines, top to bottom.
    pub lines: Vec<VisualLine>,
    /// The height of one line.
    pub line_height: f32,
    /// The font size the lines were measured at.
    pub font_size: f32,
}

impl TextLayout {
    /// Builds the layout of the viewport.
    ///
    /// `first_line` is the first logical line to show, `max_lines` how many
    /// visual lines fit, and `width` how wide they may be.
    ///
    /// `hidden_lines` are the logical lines that are not shown at all: the
    /// lines of a region that is folded away. They are counted from zero and
    /// they are in the order of the document.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        buffer: &Buffer,
        first_line: usize,
        max_lines: usize,
        width: f32,
        font_size: f32,
        line_height: f32,
        hidden_lines: &[usize],
        measurer: &mut dyn TextMeasurer,
    ) -> Self {
        Self::build_with_hints(
            buffer,
            first_line,
            max_lines,
            width,
            font_size,
            line_height,
            hidden_lines,
            &[],
            measurer,
        )
    }

    /// Builds the viewport with virtual text ordered by document byte offset.
    #[allow(clippy::too_many_arguments)]
    pub fn build_with_hints(
        buffer: &Buffer,
        first_line: usize,
        max_lines: usize,
        width: f32,
        font_size: f32,
        line_height: f32,
        hidden_lines: &[usize],
        hints: &[InlineHint],
        measurer: &mut dyn TextMeasurer,
    ) -> Self {
        Self::build_with_hints_and_decorations(
            buffer,
            first_line,
            max_lines,
            width,
            font_size,
            line_height,
            hidden_lines,
            hints,
            &[],
            measurer,
        )
    }

    /// Builds the viewport with virtual text and rows of their own.
    ///
    /// The decorations are the rows that sit **above** a line of the document:
    /// a code lens is one of them. Each of them takes a row of the layout for
    /// itself, and the line it belongs to is pushed down.
    ///
    /// The rows of a decoration are not part of the document: the caret does
    /// not come to rest on them, and a click on one goes to the line below.
    #[allow(clippy::too_many_arguments)]
    pub fn build_with_hints_and_decorations(
        buffer: &Buffer,
        first_line: usize,
        max_lines: usize,
        width: f32,
        font_size: f32,
        line_height: f32,
        hidden_lines: &[usize],
        hints: &[InlineHint],
        decorations: &[Decoration],
        measurer: &mut dyn TextMeasurer,
    ) -> Self {
        let mut layout = TextLayout {
            lines: Vec::new(),
            line_height,
            font_size,
        };
        if max_lines == 0 || width <= 0.0 {
            return layout;
        }

        let total_lines = buffer.line_count();
        let mut logical_line = first_line.min(total_lines.saturating_sub(1));
        let mut hidden = hidden_lines.iter().peekable();

        while layout.lines.len() < max_lines && logical_line < total_lines {
            // The lines of a folded region are not drawn: the line above them
            // says that they are there.
            while hidden.peek().is_some_and(|line| **line < logical_line) {
                hidden.next();
            }
            if hidden.peek().is_some_and(|line| **line == logical_line) {
                hidden.next();
                logical_line += 1;
                continue;
            }

            let remaining = max_lines - layout.lines.len();
            let (rows, _) = lay_out_line(
                buffer,
                logical_line,
                width,
                font_size,
                line_height,
                hints,
                decorations,
                remaining,
                measurer,
            );
            for mut row in rows {
                if layout.lines.len() >= max_lines {
                    break;
                }
                row.y = layout.lines.len() as f32 * line_height;
                layout.lines.push(row);
            }
            logical_line += 1;
        }

        layout
    }

    /// The total height of the layout.
    pub fn height(&self) -> f32 {
        self.lines.len() as f32 * self.line_height
    }

    /// The visual line that contains a byte offset.
    pub fn line_of(&self, offset: usize) -> Option<&VisualLine> {
        self.lines.get(self.line_index_of(offset)?)
    }

    /// The index of the visual line that contains a byte offset.
    pub fn line_index_of(&self, offset: usize) -> Option<usize> {
        self.row_of(VisualPosition {
            offset,
            affinity: WrapAffinity::Upstream,
        })
    }

    pub fn row_of(&self, position: VisualPosition) -> Option<usize> {
        let contains = |line: &VisualLine| {
            // A row that is not part of the document never holds the caret:
            // it is a row of a code lens, and a caret in the middle of a lens
            // would be a caret in the middle of nothing.
            line.kind == RowKind::Text
                && (line.range.contains(&position.offset) || line.range.end == position.offset)
        };
        match position.affinity {
            WrapAffinity::Upstream => self.lines.iter().position(contains),
            WrapAffinity::Downstream => self.lines.iter().rposition(contains),
        }
    }

    pub fn point_of(&self, position: VisualPosition) -> Option<(f32, f32)> {
        let row = &self.lines[self.row_of(position)?];
        Some((row.offset_at(position.offset), row.y))
    }

    /// The point of a byte offset, relative to the layout's top left corner.
    ///
    /// Returns `None` when the offset is outside the layout — for example
    /// when the document was edited and the offset no longer exists.
    pub fn offset_point(&self, offset: usize) -> Option<(f32, f32)> {
        let line = self.line_of(offset)?;
        Some((line.offset_at(offset), line.y))
    }

    /// Moves to another displayed row at the closest character to the starting x.
    pub fn offset_on_adjacent_row(&self, offset: usize, rows: isize) -> Option<usize> {
        let position = VisualPosition {
            offset,
            affinity: WrapAffinity::Upstream,
        };
        Some(
            self.position_on_adjacent_row(position, rows, self.point_of(position)?.0)?
                .offset,
        )
    }

    pub fn position_on_adjacent_row(
        &self,
        position: VisualPosition,
        rows: isize,
        x: f32,
    ) -> Option<VisualPosition> {
        self.position_at_row(self.row_of(position)?.checked_add_signed(rows)?, x)
    }

    /// The byte offset at a point, relative to the layout's top left corner.
    ///
    /// The offset snaps to the nearest character boundary, the way a click
    /// between two characters picks the closer one.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<usize> {
        Some(self.hit_position(x, y)?.offset)
    }

    pub fn hit_position(&self, x: f32, y: f32) -> Option<VisualPosition> {
        if self.lines.is_empty() {
            return None;
        }

        let line_index = ((y / self.line_height).floor() as isize)
            .clamp(0, self.lines.len() as isize - 1) as usize;
        self.position_at_row(line_index, x)
    }

    fn position_at_row(&self, index: usize, x: f32) -> Option<VisualPosition> {
        let line = self.lines.get(index)?;
        if line.kind == RowKind::Decoration {
            // The row is not part of the document: a click on it goes to the
            // line it belongs to, and the caret stands at the start of it.
            return Some(VisualPosition {
                offset: line.range.start,
                affinity: WrapAffinity::Downstream,
            });
        }
        let offset = Self::nearest_offset(line, x);
        let affinity = if offset == line.range.start {
            WrapAffinity::Downstream
        } else {
            WrapAffinity::Upstream
        };
        Some(VisualPosition { offset, affinity })
    }

    fn nearest_offset(line: &VisualLine, x: f32) -> usize {
        if let Some(hint) = line
            .hints
            .iter()
            .find(|hint| x >= hint.x && x < hint.x + hint.width)
        {
            return hint.offset;
        }
        // The character boundaries of the line, with their x offsets.
        let boundaries = line.char_boundaries();
        let mut best = boundaries[0];
        let mut best_distance = f32::INFINITY;
        for offset in boundaries {
            let distance = (line.offset_at(offset) - x).abs();
            // A click exactly between two characters goes to the later one,
            // so the caret never ends up on the wrong side of a glyph.
            if distance <= best_distance {
                best_distance = distance;
                best = offset;
            }
        }
        best
    }
}

/// Lays out one logical line into the rows it takes.
///
/// The rows have their `y` counted from the top of the line, so a caller can
/// stack them in a viewport. The second value says whether the whole line was
/// laid out: a line cut short by `max_rows` is not complete, and a caller
/// that keeps the rows for later has to lay the line out again.
///
/// The caller skips folded lines before asking: this lays out a line that is
/// part of the viewport.
#[allow(clippy::too_many_arguments)]
pub fn lay_out_line(
    buffer: &Buffer,
    logical_line: usize,
    width: f32,
    font_size: f32,
    line_height: f32,
    hints: &[InlineHint],
    decorations: &[Decoration],
    max_rows: usize,
    measurer: &mut dyn TextMeasurer,
) -> (Vec<VisualLine>, bool) {
    let mut rows: Vec<VisualLine> = Vec::new();
    if max_rows == 0 {
        return (rows, false);
    }
    let line_range = buffer.line_range(logical_line);

    // The rows that belong above this line are laid out first: the line is
    // pushed down by them.
    for decoration in decorations.iter().filter(|one| one.line == logical_line) {
        if rows.len() >= max_rows {
            return (rows, false);
        }
        rows.push(VisualLine {
            hints: Vec::new(),
            // The row is not part of the document: its range is empty, and it
            // sits at the start of the line it belongs to.
            range: line_range.start.0..line_range.start.0,
            text: decoration.text.clone(),
            boundaries: vec![0.0],
            source_x: 0.0,
            y: rows.len() as f32 * line_height,
            kind: RowKind::Decoration,
        });
    }
    if rows.len() >= max_rows {
        return (rows, false);
    }

    let remaining = max_rows - rows.len();
    let mut budget = 16 * 1024;
    let (text, mut metrics) = loop {
        let end = line_range
            .start
            .0
            .saturating_add(budget)
            .min(line_range.end.0);
        let text = buffer.slice(line_range.start..TextOffset(end));
        let metrics = measurer.measure_line(&text, font_size, line_height);
        if end == line_range.end.0
            || wrap(&text, &metrics, width, remaining)
                .last()
                .is_some_and(|(segment, _)| segment.end < text.len())
        {
            break (text, metrics);
        }
        budget = budget.saturating_mul(2);
    };
    let start = hints.partition_point(|hint| hint.offset < line_range.start.0);
    let end = hints.partition_point(|hint| hint.offset <= line_range.start.0 + text.len());
    let mut positioned = Vec::new();
    let mut added_width = 0.0;
    let mut shifts = if start == end {
        Vec::new()
    } else {
        vec![0.0; text.len() + 1]
    };
    for hint in &hints[start..end] {
        let relative = hint.offset - line_range.start.0;
        if !text.is_char_boundary(relative) {
            continue;
        }
        let hint_width = measurer.measure(&hint.text, font_size).width;
        positioned.push(PositionedHint {
            offset: hint.offset,
            text: hint.text.clone(),
            x: metrics.offset_at(relative) + added_width,
            width: hint_width,
        });
        // Keep an interior hint on the same wrapped row as the next character.
        shifts[(relative + 1).min(text.len())] += hint_width;
        added_width += hint_width;
    }
    let mut shift = 0.0;
    for (boundary, amount) in metrics.boundaries.iter_mut().zip(shifts) {
        shift += amount;
        *boundary += shift;
    }
    metrics.width += added_width;

    let segments = wrap(&text, &metrics, width, remaining);
    let complete = segments
        .last()
        .is_some_and(|(segment, _)| segment.end >= text.len());
    for (segment, bounds) in segments {
        let start = line_range.start.0 + segment.start;
        let end = line_range.start.0 + segment.end;
        let origin = if segment.is_empty() {
            0.0
        } else {
            metrics.offset_at(segment.start)
        };
        let hints = positioned
            .iter()
            .filter(|hint| {
                (start..end).contains(&hint.offset)
                    || (hint.offset == end && end == line_range.end.0)
            })
            .cloned()
            .map(|mut hint| {
                hint.x -= origin;
                hint
            })
            .collect();
        rows.push(VisualLine {
            hints,
            range: start..end,
            text: text[segment.clone()].to_owned(),
            boundaries: bounds,
            source_x: origin,
            y: rows.len() as f32 * line_height,
            kind: RowKind::Text,
        });
    }
    (rows, complete)
}

/// Splits a logical line into the pieces that fit the width.
///
/// Returns the byte ranges of the pieces, together with the x offsets of
/// their byte boundaries relative to the piece's own start.
fn wrap(
    text: &str,
    metrics: &LineMetrics,
    width: f32,
    max_rows: usize,
) -> Vec<(Range<usize>, Vec<f32>)> {
    if text.is_empty() {
        return vec![(0..0, vec![0.0])];
    }
    if metrics.width <= width {
        return vec![(0..text.len(), metrics.boundaries.clone())];
    }

    let mut pieces = Vec::new();
    let mut segment_start = 0usize;

    // Walk the characters, cutting whenever the next one would not fit.
    for (index, character) in text.char_indices() {
        let end = index + character.len_utf8();
        // The width is measured from the start of the piece, not from the
        // start of the line: a piece always begins at the left edge.
        let used = metrics.offset_at(end) - metrics.offset_at(segment_start);
        if used > width && index > segment_start {
            pieces.push((
                segment_start..index,
                relative(&metrics.boundaries, segment_start, index),
            ));
            if pieces.len() == max_rows {
                return pieces;
            }
            segment_start = index;
        }
    }
    pieces.push((
        segment_start..text.len(),
        relative(&metrics.boundaries, segment_start, text.len()),
    ));

    pieces
}

/// The x offsets of the byte boundaries `start..=end`, relative to `start`.
fn relative(boundaries: &[f32], start: usize, end: usize) -> Vec<f32> {
    let base = boundaries.get(start).copied().unwrap_or(0.0);
    boundaries[start..=end]
        .iter()
        .map(|offset| offset - base)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measure::MonospaceMeasurer;

    /// Counts what the layout asks the measurer for.
    ///
    /// This is the deterministic part of "the layout is built for a viewport":
    /// the number of calls and the bytes measured depend on what is in view,
    /// not on how big the document is, and they do not depend on machine speed.
    struct CountingMeasurer {
        advance: f32,
        calls: usize,
        bytes: usize,
    }

    impl CountingMeasurer {
        fn new(advance: f32) -> Self {
            CountingMeasurer {
                advance,
                calls: 0,
                bytes: 0,
            }
        }
    }

    impl TextMeasurer for CountingMeasurer {
        fn measure(&mut self, text: &str, font_size: f32) -> LineMetrics {
            self.calls += 1;
            self.bytes += text.len();
            MonospaceMeasurer::new(self.advance).measure(text, font_size)
        }
    }

    fn lines(count: usize) -> String {
        let mut text = String::new();
        for index in 0..count {
            text.push_str(&format!("line {index} of the document\n"));
        }
        text
    }

    #[test]
    fn the_layout_measures_only_the_visible_lines() {
        let visible = 40;
        let width = 100_000.0;

        let small_buffer = Buffer::new(lines(100));
        let mut small = CountingMeasurer::new(10.0);
        let small_layout = TextLayout::build(
            &small_buffer,
            0,
            visible,
            width,
            16.0,
            20.0,
            &[],
            &mut small,
        );

        let huge_buffer = Buffer::new(lines(100_000));
        let mut huge = CountingMeasurer::new(10.0);
        let huge_layout = TextLayout::build(
            &huge_buffer,
            0,
            visible,
            width,
            16.0,
            20.0,
            &[],
            &mut huge,
        );

        assert_eq!(small_layout.lines.len(), visible);
        assert_eq!(huge_layout.lines.len(), visible);
        assert_eq!(
            small.calls, huge.calls,
            "the measurer is asked once per visible line, not once per line of the file"
        );
        assert_eq!(small.calls, visible);
        assert_eq!(
            small.bytes, huge.bytes,
            "the bytes measured do not grow with the file"
        );
    }

    #[test]
    fn a_long_line_is_measured_only_up_to_the_layout_window() {
        let width = 200.0;
        let visible = 10;

        let text = "x".repeat(1_000_000);
        let buffer = Buffer::new(text.as_str());
        let mut measurer = CountingMeasurer::new(10.0);
        let layout =
            TextLayout::build(&buffer, 0, visible, width, 16.0, 20.0, &[], &mut measurer);

        assert_eq!(layout.lines.len(), visible);
        assert!(
            measurer.bytes <= 16 * 1024,
            "the whole line must not be measured: {} bytes where the window is 16 KiB",
            measurer.bytes
        );
        assert_eq!(measurer.calls, 1, "the line is measured in one bounded window");
    }

    fn layout_of(text: &str, width: f32, max_lines: usize) -> TextLayout {
        let buffer = Buffer::new(text);
        let mut measurer = MonospaceMeasurer::new(10.0);
        TextLayout::build(&buffer, 0, max_lines, width, 16.0, 20.0, &[], &mut measurer)
    }

    #[test]
    fn the_lines_that_are_folded_are_not_drawn() {
        let buffer = Buffer::new("one\ntwo\nthree\nfour\n");
        let mut measurer = MonospaceMeasurer::new(10.0);
        let layout = TextLayout::build(&buffer, 0, 10, 1000.0, 16.0, 20.0, &[1], &mut measurer);
        let texts: Vec<&str> = layout.lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(texts, vec!["one", "three", "four", ""]);
    }

    #[test]
    fn clicking_and_moving_use_the_same_wrapped_rows_after_a_fold() {
        let buffer = Buffer::new("abcd\nhidden\nef\n");
        let mut measurer = MonospaceMeasurer::new(10.0);
        let layout = TextLayout::build(&buffer, 0, 10, 20.0, 16.0, 20.0, &[1], &mut measurer);
        assert_eq!(layout.hit_test(10.0, 0.0), Some(1));
        assert_eq!(layout.offset_on_adjacent_row(1, 1), Some(3));
        assert_eq!(
            layout.offset_on_adjacent_row(3, 1),
            layout.hit_test(10.0, 40.0)
        );
        assert_eq!(layout.hit_test(10.0, 40.0), Some(13));
    }

    #[test]
    fn inline_hints_take_space_and_click_back_to_the_document_offset() {
        let buffer = Buffer::new("abcd\n");
        let mut measurer = MonospaceMeasurer::new(10.0);
        let hints = [InlineHint {
            offset: 2,
            text: ":T".into(),
        }];
        let layout = TextLayout::build_with_hints(
            &buffer,
            0,
            8,
            40.0,
            16.0,
            20.0,
            &[],
            &hints,
            &mut measurer,
        );
        assert_eq!(layout.lines[0].text, "ab");
        assert_eq!(layout.lines[1].text, "cd");
        assert_eq!(layout.lines[1].text_offset_at(2), 20.0);
        let hit = layout.hit_position(15.0, 20.0).unwrap();
        assert_eq!(hit.offset, 2);
        assert_eq!(layout.point_of(hit), Some((0.0, 20.0)));
        assert_eq!(layout.hit_test(30.0, 20.0), Some(3));
    }

    #[test]
    fn a_short_document_is_one_line_per_logical_line() {
        let layout = layout_of("first\nsecond\n", 1000.0, 10);
        assert_eq!(layout.lines.len(), 3);
        assert_eq!(layout.lines[0].text, "first");
        assert_eq!(layout.lines[1].text, "second");
        assert_eq!(layout.lines[2].text, "");
        assert_eq!(layout.lines[1].y, 20.0);
    }

    #[test]
    fn a_long_line_wraps_at_the_width() {
        // Ten characters at ten pixels each: only five fit in a 50 pixel row.
        let layout = layout_of("abcdefghij", 50.0, 10);
        assert_eq!(layout.lines.len(), 2);
        assert_eq!(layout.lines[0].text, "abcde");
        assert_eq!(layout.lines[1].text, "fghij");
        assert_eq!(layout.lines[1].y, 20.0);
    }

    #[test]
    fn the_viewport_limits_how_much_is_built() {
        let layout = layout_of("one\ntwo\nthree\nfour\n", 1000.0, 2);
        assert_eq!(layout.lines.len(), 2);
        assert_eq!(layout.lines[0].text, "one");
        assert_eq!(layout.lines[1].text, "two");
    }

    #[test]
    fn a_hit_test_finds_the_closest_character() {
        let layout = layout_of("abc", 1000.0, 10);
        assert_eq!(layout.hit_test(0.0, 0.0), Some(0));
        assert_eq!(layout.hit_test(4.0, 0.0), Some(0));
        assert_eq!(layout.hit_test(6.0, 0.0), Some(1));
        assert_eq!(layout.hit_test(25.0, 0.0), Some(3));
    }

    #[test]
    fn a_hit_test_picks_the_line_by_height() {
        let layout = layout_of("abc\ndef\n", 1000.0, 10);
        assert_eq!(layout.hit_test(0.0, 0.0), Some(0));
        assert_eq!(layout.hit_test(0.0, 25.0), Some(4));
    }

    #[test]
    fn an_offset_maps_back_to_a_point() {
        let layout = layout_of("abc\ndef\n", 1000.0, 10);
        assert_eq!(layout.offset_point(0), Some((0.0, 0.0)));
        assert_eq!(layout.offset_point(1), Some((10.0, 0.0)));
        assert_eq!(layout.offset_point(4), Some((0.0, 20.0)));
    }

    #[test]
    fn a_wrapped_line_keeps_the_document_offsets() {
        let layout = layout_of("abcdefghij", 50.0, 10);
        assert_eq!(layout.lines[0].range, 0..5);
        assert_eq!(layout.lines[1].range, 5..10);
        assert_eq!(layout.offset_point(7), Some((20.0, 20.0)));
    }

    #[test]
    fn a_wide_character_is_not_split() {
        // "中文" is two characters of three bytes each.
        let layout = layout_of("中文", 1000.0, 10);
        assert_eq!(layout.lines.len(), 1);
        assert_eq!(layout.lines[0].text, "中文");
        assert_eq!(layout.lines[0].range, 0..6);
    }

    /// The layout of a document with one decoration above its second line.
    fn layout_with_a_lens() -> TextLayout {
        let buffer = Buffer::new("one\ntwo\nthree\n");
        let mut measurer = MonospaceMeasurer::new(10.0);
        let decorations = [Decoration {
            line: 1,
            text: "3 references".to_owned(),
        }];
        TextLayout::build_with_hints_and_decorations(
            &buffer,
            0,
            10,
            1000.0,
            16.0,
            20.0,
            &[],
            &[],
            &decorations,
            &mut measurer,
        )
    }

    #[test]
    fn a_decoration_takes_a_row_of_its_own_above_the_line() {
        let layout = layout_with_a_lens();
        let kinds: Vec<RowKind> = layout.lines.iter().map(|line| line.kind).collect();
        assert_eq!(
            kinds,
            vec![
                RowKind::Text,
                RowKind::Decoration,
                RowKind::Text,
                RowKind::Text,
                RowKind::Text
            ]
        );
        assert_eq!(layout.lines[1].text, "3 references");
        // The row of the decoration is above the line it belongs to.
        assert_eq!(layout.lines[1].y, 20.0);
        assert_eq!(layout.lines[2].y, 40.0);
        assert_eq!(layout.lines[2].text, "two");
    }

    #[test]
    fn the_line_below_a_decoration_is_pushed_down() {
        let layout = layout_with_a_lens();
        // The second line of the document is on the third row: the decoration
        // took a row for itself.
        let row = layout
            .lines
            .iter()
            .find(|line| line.kind == RowKind::Text && line.text == "two")
            .expect("the line is on the screen");
        assert_eq!(row.y, 40.0);
    }

    #[test]
    fn the_caret_never_comes_to_rest_on_a_decoration() {
        let layout = layout_with_a_lens();
        // The row of the decoration is the second one: a click on it goes to
        // the line it belongs to, and the caret stands at the start of it.
        let position = layout
            .hit_position(5.0, 20.0)
            .expect("the click finds a place");
        assert_eq!(position.offset, 4);
        // The row the caret is on is a row of text, never the decoration.
        let row = layout.row_of(position).expect("the caret is on a row");
        assert_eq!(layout.lines[row].kind, RowKind::Text);
    }

    #[test]
    fn a_decoration_does_not_hide_the_line_it_belongs_to() {
        let layout = layout_with_a_lens();
        // The offset of the line is still found, and it is found on the row of
        // the text and not on the row of the decoration.
        let offset = layout.lines[2].range.start;
        let row = layout.row_of(VisualPosition {
            offset,
            affinity: WrapAffinity::Upstream,
        });
        assert_eq!(row, Some(2));
    }

    #[test]
    fn a_document_without_decorations_is_unchanged() {
        let buffer = Buffer::new("one\ntwo\nthree\n");
        let mut measurer = MonospaceMeasurer::new(10.0);
        let layout = TextLayout::build_with_hints(
            &buffer,
            0,
            10,
            1000.0,
            16.0,
            20.0,
            &[],
            &[],
            &mut measurer,
        );
        assert!(layout.lines.iter().all(|line| line.kind == RowKind::Text));
        assert_eq!(layout.lines.len(), 4);
    }

    #[test]
    fn a_decoration_on_a_wrapped_line_sits_above_its_first_row() {
        let buffer = Buffer::new("abcdefghij\nsecond\n");
        let mut measurer = MonospaceMeasurer::new(10.0);
        let decorations = [Decoration {
            line: 0,
            text: "run".to_owned(),
        }];
        let layout = TextLayout::build_with_hints_and_decorations(
            &buffer,
            0,
            10,
            50.0,
            16.0,
            20.0,
            &[],
            &[],
            &decorations,
            &mut measurer,
        );
        assert_eq!(layout.lines[0].kind, RowKind::Decoration);
        assert_eq!(layout.lines[1].kind, RowKind::Text);
        assert_eq!(layout.lines[1].text, "abcde");
    }

    #[test]
    fn a_line_laid_out_alone_has_the_rows_the_layout_gives_it() {
        let buffer = Buffer::new("one two three\n");
        let mut measurer = MonospaceMeasurer::new(10.0);
        let (rows, complete) = lay_out_line(
            &buffer,
            0,
            40.0,
            16.0,
            20.0,
            &[],
            &[],
            10,
            &mut measurer,
        );
        assert!(complete);
        let layout = TextLayout::build(
            &buffer,
            0,
            rows.len(),
            40.0,
            16.0,
            20.0,
            &[],
            &mut measurer,
        );
        assert_eq!(rows.len(), layout.lines.len());
        for (row, expected) in rows.iter().zip(&layout.lines) {
            assert_eq!(row.text, expected.text);
            assert_eq!(row.range, expected.range);
            assert_eq!(row.y, expected.y);
        }
    }

    #[test]
    fn a_line_cut_short_by_the_viewport_is_not_complete() {
        let buffer = Buffer::new("one two three\n");
        let mut measurer = MonospaceMeasurer::new(10.0);
        let (rows, complete) = lay_out_line(
            &buffer,
            0,
            40.0,
            16.0,
            20.0,
            &[],
            &[],
            1,
            &mut measurer,
        );
        assert_eq!(rows.len(), 1);
        assert!(!complete);
    }
}
