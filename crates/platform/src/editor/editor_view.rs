//! The editor body: the text on screen, the caret and the selection.
//!
//! The body is the part of the window the user types in. It owns the scroll
//! position and the layout of the text that is visible. The text itself and
//! the selection stay in the editor's core: the body only knows where they
//! are on screen.

use std::{collections::BTreeMap, ops::Range};

use mobius_editor_core::Editor;
use mobius_render::{Color, FrameScene, Rect, Renderer, TextFamily, TextShaper, TextStyle};
use mobius_syntax::{BracketKind, BracketMatch, Highlight, HighlightKind};
use mobius_text::{Buffer, TextOffset};
use mobius_ui::layout::lay_out_line;
use mobius_ui::{
    Decoration, InlineHint, LineMetrics, RowKind, TextLayout, TextMeasurer, ViewState, VisualLine,
    VisualPosition, WrapAffinity, selection_rects,
};

use crate::code_lens::CodeLens;
use crate::folding::{Folded, hidden_lines};
use crate::minimap::Minimap;
use crate::semantic_tokens::SemanticToken;
use crate::theme::Palette;
use crate::zoom::Zoom;

/// The width of the caret.
const CARET_WIDTH: f32 = 2.0;

/// How many spaces one step of the indentation is.
const INDENT_STEP: usize = 4;

/// A piece of a line, with the kind of text in it.
struct Piece {
    /// The byte range of the piece in the document.
    start: usize,
    end: usize,
    /// What the highlighter said about the text, if it said anything.
    kind: Option<HighlightKind>,
    /// The bracket this piece is, if it is one.
    bracket: Option<BracketMark>,
}

/// What a bracket says about itself.
///
/// A bracket that goes with another one is drawn in the color of its kind, so
/// that the eye can tell at once which pair belongs to which. A bracket that
/// has no other half is alone in the text, and it is drawn in the color of a
/// mistake.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BracketMark {
    /// The bracket goes with another one.
    Matched(BracketKind),
    /// The bracket has no other half.
    Alone,
}

/// How many logical lines the view keeps laid out after they scroll away.
///
/// A row that is on screen again does not have to be shaped again while it
/// is here. The limit keeps a long scroll from growing the cache without
/// bound.
const LAYOUT_CACHE_LINES: usize = 512;

/// Drops the cached rows that are farthest from the viewport.
fn trim_layout_cache(cache: &mut BTreeMap<usize, Vec<VisualLine>>, center: usize) {
    while cache.len() > LAYOUT_CACHE_LINES {
        let Some(line) = cache
            .keys()
            .copied()
            .max_by_key(|line| line.abs_diff(center))
        else {
            break;
        };
        cache.remove(&line);
    }
}

/// How bad a thing the language server found is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkSeverity {
    Error,
    Warning,
    Information,
    Hint,
}

/// A thing the language server found wrong in the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// The byte range of the text the mark is under.
    pub range: Range<usize>,
    /// How bad it is.
    pub severity: MarkSeverity,
}

/// A diagnostic message displayed at the end of the affected line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticAnnotation {
    pub range: Range<usize>,
    pub severity: MarkSeverity,
    pub message: String,
}

/// The color of the line under a thing the server found wrong.
fn mark_color(severity: MarkSeverity, theme: &Palette) -> Color {
    match severity {
        MarkSeverity::Error => theme.window.editor_error_foreground,
        MarkSeverity::Warning => theme.window.editor_warning_foreground,
        MarkSeverity::Information => theme.window.editor_info_foreground,
        MarkSeverity::Hint => theme.window.editor_hint_foreground,
    }
}

/// What the find bar leaves on the body of the editor.
pub struct FindOverlay<'a> {
    /// The place of the find bar.
    ///
    /// The find bar floats over the body, and the renderer draws all the
    /// text after all the blocks of colour, so the text of the body is left
    /// out where the bar is.
    pub bar: Option<Rect>,
    /// The matches, in the order of the text.
    pub matches: &'a [Range<TextOffset>],
    /// Which match is current, counted from the first one.
    pub current: Option<usize>,
}

/// Everything that is drawn on top of the text of the body.
pub struct BodyOverlay<'a> {
    /// Whether the insertion carets are in the hidden phase of the blink.
    pub hide_carets: bool,
    /// What the find bar leaves on the body.
    pub find: FindOverlay<'a>,
    /// The highlights of the syntax, in the order of the text.
    pub highlights: &'a [Highlight],
    /// The things the language server found wrong.
    pub marks: &'a [Mark],
    /// Diagnostic messages drawn after the source line.
    pub annotations: &'a [DiagnosticAnnotation],
    /// The places of the document that hold the same word as the one at the
    /// caret.
    ///
    /// The language server says which places those are. They are drawn under
    /// the text, like the selection is, so that the word itself can still be
    /// read.
    pub occurrences: &'a [Range<usize>],
    /// The bracket next to the caret, and the one that goes with it.
    ///
    /// The pair is drawn under the text, like the selection is, so that the
    /// text can still be read. A bracket that has no mate is drawn in the
    /// color of a mistake: it is alone in the text.
    pub bracket: Option<BracketMatch>,
    /// The text the model offers at the caret.
    ///
    /// It is drawn as ghost text: the suggestion stands at the caret in a
    /// quiet colour, and it is only put into the document when a key says
    /// so.
    pub ghost: Option<&'a str>,
}

/// The presentation state of the editor body.
pub struct EditorView {
    /// Where the view is scrolled to.
    pub view: ViewState,
    /// The layout of the text that is on screen.
    layout: TextLayout,
    inline_hints: Vec<InlineHint>,
    hints_version: Option<u64>,
    hints_revision: u64,
    /// Visual side and preferred x for the active selection heads.
    caret_positions: BTreeMap<usize, (WrapAffinity, Option<f32>)>,
    /// The map of the whole document.
    minimap: Minimap,
    /// The version of the text the map was built from.
    minimap_version: u64,
    /// The offset the current mouse drag started at.
    drag_anchor: Option<usize>,
    /// The selection the current mouse drag is moving.
    drag_index: Option<usize>,
    /// How big the text is drawn.
    zoom: Zoom,
    /// The regions of the document that are folded.
    ///
    /// The lines of a folded region are not drawn; the first line of it stays
    /// on the screen with a dot at the end of it.
    pub folded: Vec<Folded>,
    /// What the layout was built from.
    built: Built,
    /// The first logical line the current layout starts at.
    ///
    /// The layout is kept when the scroll position moves: that is the point
    /// of the cache below, so the window position is not part of `Built`.
    layout_first_line: usize,
    /// The rows of the logical lines that were laid out, in the shape the
    /// current text, width and font give them.
    layout_cache: BTreeMap<usize, Vec<VisualLine>>,
    /// The kinds the language server gave to the pieces of the text.
    semantic_tokens: Vec<SemanticToken>,
    /// The version of the text the semantic tokens are about.
    semantic_version: Option<u64>,
    /// The lenses of the language server.
    code_lenses: Vec<CodeLens>,
    /// The version of the text the code lenses are about.
    code_lenses_version: Option<u64>,
    /// How many times the lenses of the server have changed.
    lenses_revision: u64,
}

/// The state the layout was built from.
///
/// Measuring a line is not free, so the layout is kept until the text, the
/// scroll position or the size of the body changes.
#[derive(Clone, Debug, PartialEq)]
struct Built {
    hints_revision: u64,
    /// How many times the lenses of the server have changed.
    ///
    /// The lenses take rows of the layout for themselves, so the layout has
    /// to be built again when they change — even when the text of the
    /// document has not moved at all.
    lenses_revision: u64,
    version: u64,
    width: f32,
    height: f32,
    /// How big the text was drawn at.
    zoom: f32,
    /// The regions that were folded when the layout was built.
    folded: Vec<Folded>,
}

impl Default for EditorView {
    fn default() -> Self {
        Self::new()
    }
}

impl EditorView {
    pub fn new() -> Self {
        EditorView {
            view: ViewState::new(),
            layout: TextLayout::default(),
            inline_hints: Vec::new(),
            hints_version: None,
            hints_revision: 0,
            caret_positions: BTreeMap::new(),
            minimap: Minimap::default(),
            minimap_version: u64::MAX,
            drag_anchor: None,
            drag_index: None,
            zoom: Zoom::default(),
            folded: Vec::new(),
            semantic_tokens: Vec::new(),
            semantic_version: None,
            code_lenses: Vec::new(),
            code_lenses_version: None,
            lenses_revision: 0,
            built: Built {
                hints_revision: 0,
                lenses_revision: 0,
                version: u64::MAX,
                width: 0.0,
                height: 0.0,
                zoom: 0.0,
                folded: Vec::new(),
            },
            layout_first_line: 0,
            layout_cache: BTreeMap::new(),
        }
    }

    /// How big the text is drawn.
    pub fn zoom(&self) -> Zoom {
        self.zoom
    }

    /// Draws the text bigger or smaller.
    ///
    /// The layout of the text is built again: a text that is drawn at another
    /// size wraps into other lines, so the place of every line is another one.
    pub fn set_zoom(&mut self, zoom: Zoom) {
        self.zoom = zoom;
    }

    pub fn set_inline_hints(&mut self, version: u64, hints: Vec<InlineHint>) -> bool {
        if self.hints_version == Some(version) && self.inline_hints == hints {
            return false;
        }
        self.hints_version = Some(version);
        self.inline_hints = hints;
        self.hints_revision += 1;
        true
    }

    /// The kinds the language server gave to the pieces of the text.
    ///
    /// The tokens are about the text that was there when the server was
    /// asked, so they are only used when they are about the text that is there
    /// now.
    pub fn set_semantic_tokens(&mut self, version: u64, tokens: Vec<SemanticToken>) -> bool {
        if self.semantic_version == Some(version) && self.semantic_tokens == tokens {
            return false;
        }
        self.semantic_version = Some(version);
        self.semantic_tokens = tokens;
        true
    }

    /// The lenses of the language server.
    pub fn set_code_lenses(&mut self, version: u64, lenses: Vec<CodeLens>) -> bool {
        if self.code_lenses_version == Some(version) && self.code_lenses == lenses {
            return false;
        }
        self.code_lenses_version = Some(version);
        self.code_lenses = lenses;
        // The lenses take rows of the layout for themselves, so the layout
        // has to be built again when they change.
        self.lenses_revision += 1;
        true
    }

    /// The lenses of the server as the rows that sit above the code.
    ///
    /// The lens of a line is drawn on a row of its own, above the line it
    /// belongs to, the way VS Code draws it: the code below is pushed down
    /// instead of the lens sitting at the end of the line.
    fn decorations_of(&self, buffer: &Buffer) -> Vec<Decoration> {
        self.code_lenses_of(buffer)
            .iter()
            .map(|lens| Decoration {
                line: lens.line,
                text: lens.text.clone(),
            })
            .collect()
    }

    /// The lenses that belong to the text that is there now.
    fn code_lenses_of(&self, buffer: &Buffer) -> &[CodeLens] {
        if self.code_lenses_version == Some(buffer.version()) {
            &self.code_lenses
        } else {
            &[]
        }
    }

    /// The kinds that belong to the text that is there now.
    fn semantic_tokens_of(&self, buffer: &Buffer) -> &[SemanticToken] {
        if self.semantic_version == Some(buffer.version()) {
            &self.semantic_tokens
        } else {
            &[]
        }
    }

    /// Rebuilds the layout when the text, the scroll position or the size of
    /// the body changed.
    pub fn layout(
        &mut self,
        buffer: &Buffer,
        width: f32,
        height: f32,
        measurer: &mut dyn TextMeasurer,
    ) {
        let line_height = self.zoom.line_height();
        let visible_lines = ((height / line_height).floor() as usize).max(1);
        let lines = visible_lines.saturating_add(1);
        self.view.first_line = self
            .view
            .first_line
            .min(buffer.line_count().saturating_sub(visible_lines));
        if self.view.first_line == buffer.line_count().saturating_sub(visible_lines) {
            self.view.scroll_y = 0.0;
        }
        let built = Built {
            hints_revision: self.hints_revision,
            lenses_revision: self.lenses_revision,
            version: buffer.version(),
            width,
            height,
            zoom: self.zoom.percent,
            folded: self.folded.clone(),
        };
        if built == self.built && self.view.first_line == self.layout_first_line {
            return;
        }
        if built.version != self.built.version
            || built.width != self.built.width
            || built.zoom != self.built.zoom
            || built.folded != self.built.folded
            || built.hints_revision != self.built.hints_revision
        {
            self.caret_positions.clear();
        }
        // The rows of a line only depend on the text, the width, the font,
        // the folds, the hints and the lenses. A change to one of those
        // makes every cached row stale; a scroll does not.
        let same_rows = built.version == self.built.version
            && built.width == self.built.width
            && built.zoom == self.built.zoom
            && built.folded == self.built.folded
            && built.hints_revision == self.built.hints_revision
            && built.lenses_revision == self.built.lenses_revision;
        if !same_rows {
            self.layout_cache.clear();
        }
        let hints = if self.hints_version == Some(buffer.version()) {
            self.inline_hints.as_slice()
        } else {
            &[]
        };
        // The lenses of the server take rows of their own, above the lines
        // they belong to.
        let decorations = self.decorations_of(buffer);
        let hidden = hidden_lines(&self.folded);
        let font_size = self.zoom.font_size();
        let mut layout = TextLayout {
            lines: Vec::new(),
            line_height,
            font_size,
        };
        let total_lines = buffer.line_count();
        let mut logical_line = self.view.first_line.min(total_lines.saturating_sub(1));
        while width > 0.0 && layout.lines.len() < lines && logical_line < total_lines {
            if hidden.binary_search(&logical_line).is_ok() {
                logical_line += 1;
                continue;
            }
            let remaining = lines - layout.lines.len();
            let rows = match self.layout_cache.get(&logical_line) {
                Some(rows) => rows.clone(),
                None => {
                    let (rows, complete) = lay_out_line(
                        buffer,
                        logical_line,
                        width,
                        font_size,
                        line_height,
                        hints,
                        &decorations,
                        remaining,
                        measurer,
                    );
                    if complete {
                        self.layout_cache.insert(logical_line, rows.clone());
                        trim_layout_cache(&mut self.layout_cache, self.view.first_line);
                    }
                    rows
                }
            };
            for mut row in rows {
                if layout.lines.len() >= lines {
                    break;
                }
                row.y = layout.lines.len() as f32 * line_height;
                layout.lines.push(row);
            }
            logical_line += 1;
        }
        self.layout = layout;
        self.built = built;
        self.layout_first_line = self.view.first_line;
    }

    /// The place in the text that is under a point of the body.
    ///
    /// The answer is the byte in the text, and `None` when the point is not
    /// on the text. The mouse asks this: the pointer says what it is on, and
    /// that is what the server is asked about.
    pub fn offset_at(&self, x: f32, y: f32) -> Option<usize> {
        self.layout
            .hit_position(x, y + self.view.scroll_y)
            .map(|position| position.offset)
    }

    /// Places the caret at a point and starts a drag from there.
    ///
    /// With `add` the caret is added to the ones that are already there
    /// instead of replacing them, which is what Ctrl+click does.
    pub fn press(&mut self, editor: &mut Editor, x: f32, y: f32, add: bool) {
        let Some(position) = self.layout.hit_position(x, y + self.view.scroll_y) else {
            return;
        };
        if !add {
            self.caret_positions.clear();
        }
        self.remember_position(position, None);
        let offset = TextOffset(position.offset);
        let index = if add {
            editor.add_cursor(offset)
        } else {
            editor.select_range(offset, offset);
            0
        };
        // The drag moves the head of the selection it started on.
        self.drag_index = Some(index);
        self.drag_anchor = Some(offset.0);
    }

    /// Extends the selection to a point.
    pub fn drag(&mut self, editor: &mut Editor, x: f32, y: f32) {
        let (Some(anchor), Some(index)) = (self.drag_anchor, self.drag_index) else {
            return;
        };
        let Some(position) = self.layout.hit_position(x, y + self.view.scroll_y) else {
            return;
        };
        if let Some(selection) = editor.selections().get(index) {
            self.caret_positions
                .remove(&selection.head(editor.buffer()).0);
        }
        self.remember_position(position, None);
        editor.select_range_at(index, TextOffset(anchor), TextOffset(position.offset));
    }

    /// Ends a mouse drag.
    pub fn release(&mut self) {
        self.drag_anchor = None;
        self.drag_index = None;
    }

    /// Whether a mouse drag is in progress.
    pub fn is_dragging(&self) -> bool {
        self.drag_anchor.is_some()
    }

    /// Scrolls the body by a number of logical lines.
    pub fn scroll(&mut self, lines: isize, total_lines: usize, visible_lines: usize) {
        let last = total_lines.saturating_sub(visible_lines.max(1));
        self.view.first_line = self.view.first_line.saturating_add_signed(lines).min(last);
        self.view.scroll_y = 0.0;
    }

    /// Scrolls the body by logical pixels, preserving offsets within a line.
    pub fn scroll_pixels(&mut self, pixels: f32, total_lines: usize, visible_lines: usize) {
        let line_height = self.zoom.line_height();
        self.view.scroll_pixels(pixels, line_height, total_lines);
        let last = total_lines.saturating_sub(visible_lines.max(1));
        if self.view.first_line >= last {
            self.view.first_line = last;
            self.view.scroll_y = 0.0;
        }
    }

    /// Moves the caret one visual line up or down.
    ///
    /// Every caret moves. Returns `false` when a caret would leave the text
    /// that is on screen; the caller scrolls and tries again.
    pub fn move_vertical(&mut self, editor: &mut Editor, delta: isize) -> bool {
        self.move_heads(editor, delta, false)
    }

    /// Adds a caret on the line above or below every caret.
    ///
    /// Returns `false` when no caret could move, which means there is nothing
    /// to add.
    pub fn add_cursor_vertically(&mut self, editor: &mut Editor, delta: isize) -> bool {
        let mut offsets = Vec::new();
        for selection in editor.selections() {
            let caret = selection.head(editor.buffer()).0;
            let Some((position, x)) = self.adjacent_position(caret, delta) else {
                continue;
            };
            offsets.push((position, x));
        }
        if offsets.is_empty() {
            return false;
        }
        let targets: Vec<_> = offsets
            .iter()
            .map(|(position, _)| TextOffset(position.offset))
            .collect();
        editor.add_cursors(&targets);
        for (position, x) in offsets {
            self.remember_position(position, Some(x));
        }
        true
    }

    /// Extends every selection to the line above or below.
    pub fn extend_vertical(&mut self, editor: &mut Editor, delta: isize) -> bool {
        self.move_heads(editor, delta, true)
    }

    fn move_heads(&mut self, editor: &mut Editor, delta: isize, extend: bool) -> bool {
        let Some(positions) = editor
            .selections()
            .iter()
            .map(|selection| self.adjacent_position(selection.head(editor.buffer()).0, delta))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let targets: Vec<_> = positions
            .iter()
            .map(|(position, _)| TextOffset(position.offset))
            .collect();
        if extend {
            editor.set_selection_heads(&targets);
        } else {
            editor.set_carets(&targets);
        }
        self.caret_positions.clear();
        for (position, x) in positions {
            self.remember_position(position, Some(x));
        }
        true
    }

    fn position(&self, offset: usize) -> VisualPosition {
        VisualPosition {
            offset,
            affinity: self
                .caret_positions
                .get(&offset)
                .map_or(WrapAffinity::Upstream, |state| state.0),
        }
    }

    fn remember_position(&mut self, position: VisualPosition, x: Option<f32>) {
        self.caret_positions
            .insert(position.offset, (position.affinity, x));
    }

    pub fn reset_caret_positions(&mut self) {
        self.caret_positions.clear();
    }

    fn adjacent_position(&self, offset: usize, delta: isize) -> Option<(VisualPosition, f32)> {
        let position = self.position(offset);
        let x = self
            .caret_positions
            .get(&offset)
            .and_then(|state| state.1)
            .or_else(|| self.layout.point_of(position).map(|point| point.0))?;
        Some((self.layout.position_on_adjacent_row(position, delta, x)?, x))
    }

    /// Extends every selection to the start or the end of its line.
    pub fn extend_to_line_edge(&mut self, editor: &mut Editor, to_end: bool) {
        let heads: Vec<TextOffset> = editor
            .selections()
            .iter()
            .map(|selection| {
                let head = selection.head(editor.buffer());
                let line = editor.buffer().line_of_offset(head.0);
                let range = editor.buffer().line_range(line);
                if to_end { range.end } else { range.start }
            })
            .collect();
        editor.set_selection_heads(&heads);
    }

    /// Moves the caret to the start or the end of its line.
    pub fn move_to_line_edge(&mut self, editor: &mut Editor, to_end: bool) {
        let carets: Vec<TextOffset> = editor
            .selections()
            .iter()
            .map(|selection| {
                let caret = selection.head(editor.buffer());
                let line = editor.buffer().line_of_offset(caret.0);
                let range = editor.buffer().line_range(line);
                if to_end { range.end } else { range.start }
            })
            .collect();
        editor.set_carets(&carets);
    }

    /// Scrolls the body so that the caret is on screen.
    pub fn ensure_caret_visible(
        &mut self,
        buffer: &Buffer,
        caret: usize,
        total_lines: usize,
        visible_lines: usize,
    ) {
        if self.layout.line_index_of(caret).is_some() {
            return;
        }
        let line = buffer.line_of_offset(caret);
        self.view
            .ensure_line_visible(line, visible_lines, total_lines);
    }

    /// The byte range of the text that is on screen.
    ///
    /// The highlighter only looks at the text that is on screen, so this is
    /// the range that it is asked about.
    pub fn visible_range(&self) -> Range<usize> {
        match (self.layout.lines.first(), self.layout.lines.last()) {
            (Some(first), Some(last)) => first.range.start..last.range.end,
            _ => 0..0,
        }
    }

    /// The place of a byte offset on screen, in the coordinates of the body.
    ///
    /// Returns nothing when the offset is not on screen.
    pub fn point_of(&self, offset: usize) -> Option<(f32, f32)> {
        self.layout.point_of(self.position(offset))
    }

    /// The rows of the text that are on screen.
    ///
    /// A row of the text is not always a line of the document: a line that is
    /// too long is drawn in more than one row. The line numbers need to know
    /// which rows are on screen.
    pub fn visual_lines(&self) -> &[VisualLine] {
        &self.layout.lines
    }

    /// The place of a line of the document on the screen.
    ///
    /// Returns the y offset of the first row of the line, counted from the
    /// top of the body. `None` when the line is not on the screen.
    pub fn y_of_line(&self, buffer: &Buffer, line: usize) -> Option<f32> {
        self.layout
            .lines
            .iter()
            // The row of a code lens is not a row of the line: the line
            // itself is the one below it.
            .filter(|row| row.kind == RowKind::Text)
            .find(|row| buffer.line_of_offset(row.range.start) == line)
            .map(|row| row.y)
    }

    /// The map of the whole document.
    ///
    /// The map is built again when the text changed: counting the characters
    /// of every line is not free, and it does not have to be done twice for
    /// the same text.
    pub fn minimap(&mut self, buffer: &Buffer) -> &Minimap {
        if buffer.version() != self.minimap_version {
            self.minimap = Minimap::of(buffer);
            self.minimap_version = buffer.version();
        }
        &self.minimap
    }

    /// Draws the body: the selection, the text and the caret.
    ///
    /// The matches that the find bar found are drawn under the selection, so
    /// the selection of the user still shows on top of them.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        scene: &mut FrameScene,
        editor: &Editor,
        preedit: &str,
        body: Rect,
        overlay: BodyOverlay<'_>,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        let clip = body;
        let body = Rect::new(
            body.origin.x,
            body.origin.y - self.view.scroll_y,
            body.size.width,
            body.size.height + self.view.scroll_y,
        );
        let find = &overlay.find;
        let line_height = self.zoom.line_height();
        // The kinds the server gave to the pieces of the text. They are about
        // the text that is there now, or they are about a text that is gone.
        let semantic = self.semantic_tokens_of(editor.buffer());

        // The line the caret is on is a little lighter than the rest: the
        // eye finds where it is without hunting for the caret.
        //
        // It is drawn **under** everything else. The selection of the text
        // and the block of the bracket that matches are on the line of the
        // caret, and a line that is painted over them hides both: the
        // person who selects a word sees nothing, and the bracket that goes
        // with the one next to the caret is not there either.
        let caret_row = self.layout.row_of(self.position(editor.caret().0));
        self.push_caret_line_background(scene, body, clip, caret_row, line_height, theme);

        self.push_find_matches(scene, body, clip, find, theme);

        self.push_occurrences(scene, body, clip, &overlay, theme);

        self.push_selections(scene, editor, body, clip, theme);

        self.push_bracket_match(scene, body, clip, &overlay, theme);

        self.push_marks(scene, body, clip, &overlay, line_height, theme);

        self.push_annotations(scene, editor, body, clip, &overlay, line_height, theme);

        let caret = editor.caret().0;

        self.push_indent_guides(scene, body, clip, line_height, measurer, theme);

        self.push_text_lines(
            scene,
            editor.buffer(),
            preedit,
            body,
            clip,
            find,
            &overlay,
            semantic,
            caret_row,
            caret,
            line_height,
            measurer,
            theme,
        );

        self.push_code_lenses(scene, body, clip, line_height, measurer, theme);

        self.push_ghost(scene, editor, &overlay, body, clip, theme);

        if !overlay.hide_carets {
            self.push_carets(scene, editor, body, clip, line_height, theme);
        }

        self.push_folded(scene, body, clip, line_height, theme);
    }

    /// Draws the line the caret is on, a little lighter than the rest.
    fn push_caret_line_background(
        &self,
        scene: &mut FrameScene,
        body: Rect,
        clip: Rect,
        caret_row: Option<usize>,
        line_height: f32,
        theme: &Palette,
    ) {
        if let Some(line) = caret_row.and_then(|row| self.layout.lines.get(row)) {
            scene.push_quad(
                Rect::new(
                    body.origin.x,
                    body.origin.y + line.y,
                    body.size.width,
                    line_height,
                ),
                theme.window.editor_line_highlight_background,
                clip,
            );
        }
    }

    /// Draws the matches that the find bar found.
    fn push_find_matches(
        &self,
        scene: &mut FrameScene,
        body: Rect,
        clip: Rect,
        find: &FindOverlay<'_>,
        theme: &Palette,
    ) {
        for (index, range) in find.matches.iter().enumerate() {
            let color = if Some(index) == find.current {
                theme.window.editor_find_match_highlight_background
            } else {
                theme.window.editor_find_match_background
            };
            for rect in selection_rects(&self.layout, range.start.0..range.end.0) {
                scene.push_quad(
                    Rect::new(
                        body.origin.x + rect.x,
                        body.origin.y + rect.y,
                        rect.width,
                        rect.height,
                    ),
                    color,
                    clip,
                );
            }
        }
    }

    /// Draws the places that hold the same word as the one at the caret.
    fn push_occurrences(
        &self,
        scene: &mut FrameScene,
        body: Rect,
        clip: Rect,
        overlay: &BodyOverlay<'_>,
        theme: &Palette,
    ) {
        // The places that hold the same word as the one at the caret are lit
        // up under the text: the person is looking for the word, and the word
        // is still there to be read.
        for range in overlay.occurrences {
            for rect in selection_rects(&self.layout, range.start..range.end) {
                scene.push_quad(
                    Rect::new(
                        body.origin.x + rect.x,
                        body.origin.y + rect.y,
                        rect.width,
                        rect.height,
                    ),
                    theme.window.editor_word_highlight_background,
                    clip,
                );
            }
        }
    }

    /// Draws the selection of the text.
    fn push_selections(
        &self,
        scene: &mut FrameScene,
        editor: &Editor,
        body: Rect,
        clip: Rect,
        theme: &Palette,
    ) {
        for selection in editor.selections() {
            let range = selection.range(editor.buffer());
            for rect in selection_rects(&self.layout, range.start.0..range.end.0) {
                scene.push_quad(
                    Rect::new(
                        body.origin.x + rect.x,
                        body.origin.y + rect.y,
                        rect.width,
                        rect.height,
                    ),
                    theme.window.editor_selection_background,
                    clip,
                );
            }
        }
    }

    /// Draws the brackets that go with the one next to the caret.
    fn push_bracket_match(
        &self,
        scene: &mut FrameScene,
        body: Rect,
        clip: Rect,
        overlay: &BodyOverlay<'_>,
        theme: &Palette,
    ) {
        // The brackets are drawn over the selection: the person is looking
        // for them, and the selection of the text would hide them.
        let Some(bracket) = overlay.bracket.as_ref() else {
            return;
        };
        // A pair is drawn in the quiet color of the editor. A bracket that is
        // alone is a mistake in the text, and it is drawn in the color of a
        // mistake.
        let color = match bracket.mate {
            Some(_) => theme.window.editor_bracket_match_background,
            None => Color {
                a: theme
                    .window
                    .editor_bracket_highlight_unexpected_foreground
                    .a
                    * 0.25,
                ..theme.window.editor_bracket_highlight_unexpected_foreground
            },
        };
        let places = [Some(&bracket.near), bracket.mate.as_ref()];
        for place in places.into_iter().flatten() {
            for rect in selection_rects(&self.layout, place.start..place.end) {
                scene.push_quad(
                    Rect::new(
                        body.origin.x + rect.x,
                        body.origin.y + rect.y,
                        rect.width,
                        rect.height,
                    ),
                    color,
                    clip,
                );
            }
        }
    }

    /// Draws the things the server found wrong.
    fn push_marks(
        &self,
        scene: &mut FrameScene,
        body: Rect,
        clip: Rect,
        overlay: &BodyOverlay<'_>,
        line_height: f32,
        theme: &Palette,
    ) {
        // The things the server found wrong are drawn under the text, so the
        // text stays readable.
        for mark in overlay.marks {
            let rects = selection_rects(&self.layout, mark.range.start..mark.range.end);
            if rects.is_empty() {
                // A mark with no text under it (a missing semicolon, say)
                // still has to be seen: it gets a bar of its own.
                if let Some(point) = self.layout.offset_point(mark.range.start) {
                    scene.push_quad(
                        Rect::new(
                            body.origin.x + point.0,
                            body.origin.y + point.1 + line_height - 2.0,
                            4.0,
                            2.0,
                        ),
                        mark_color(mark.severity, theme),
                        clip,
                    );
                }
                continue;
            }
            for rect in rects {
                let mut x = body.origin.x + rect.x;
                let end = x + rect.width.max(4.0);
                let mut raised = false;
                while x < end {
                    scene.push_quad(
                        Rect::new(
                            x,
                            body.origin.y + rect.y + rect.height - if raised { 3.0 } else { 1.5 },
                            3.0_f32.min(end - x),
                            1.5,
                        ),
                        mark_color(mark.severity, theme),
                        clip,
                    );
                    x += 3.0;
                    raised = !raised;
                }
            }
        }
    }

    /// Draws the messages of the server after the line they belong to.
    #[allow(clippy::too_many_arguments)]
    fn push_annotations(
        &self,
        scene: &mut FrameScene,
        editor: &Editor,
        body: Rect,
        clip: Rect,
        overlay: &BodyOverlay<'_>,
        line_height: f32,
        theme: &Palette,
    ) {
        for annotation in overlay.annotations {
            let line = editor.buffer().line_of_offset(annotation.range.start);
            let end = editor.buffer().line_range(line).end.0;
            let Some((x, y)) = self.point_of(end) else {
                continue;
            };
            scene.push_text(
                format!("  {}", annotation.message.replace('\n', " ")),
                Rect::new(
                    body.origin.x + x,
                    body.origin.y + y,
                    (body.size.width - x).max(1.0),
                    line_height,
                ),
                TextStyle {
                    clip,
                    color: mark_color(annotation.severity, theme),
                    font_size: (self.zoom.font_size() - 1.0).max(9.0),
                    line_height,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }

    /// Draws the indentation of every line as a quiet line.
    fn push_indent_guides(
        &self,
        scene: &mut FrameScene,
        body: Rect,
        clip: Rect,
        line_height: f32,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        // The indentation of every line is shown as a quiet line, one for
        // each step of four spaces: the eye counts them instead of counting
        // characters.
        let space_width = measurer.measure(" ", self.layout.font_size).width.max(1.0);
        for line in &self.layout.lines {
            let spaces = line
                .text
                .chars()
                .take_while(|character| *character == ' ' || *character == '\t')
                .map(|character| if character == '\t' { INDENT_STEP } else { 1 })
                .sum::<usize>();
            let steps = spaces / INDENT_STEP;
            for step in 1..=steps {
                let x = body.origin.x + (step * INDENT_STEP) as f32 * space_width;
                if x >= body.max_x() {
                    break;
                }
                scene.push_quad(
                    Rect::new(x, body.origin.y + line.y, 1.0, line_height),
                    theme.window.editor_indent_guide_background,
                    clip,
                );
            }
        }
    }

    /// Draws the lines of the text.
    #[allow(clippy::too_many_arguments)]
    fn push_text_lines(
        &self,
        scene: &mut FrameScene,
        buffer: &Buffer,
        preedit: &str,
        body: Rect,
        clip: Rect,
        find: &FindOverlay<'_>,
        overlay: &BodyOverlay<'_>,
        semantic: &[SemanticToken],
        caret_row: Option<usize>,
        caret: usize,
        line_height: f32,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        // Inline hints take room in the line and move the text after them.
        // A row drawn from the shape of the whole line would be put at the
        // wrong x when a hint is on the line, so the rows fall back to the
        // pieces when there is a hint to draw.
        let any_hint = self
            .layout
            .lines
            .iter()
            .any(|row| row.kind == RowKind::Text && !row.hints.is_empty());
        for (row, line) in self.layout.lines.iter().enumerate() {
            // A row that holds a lens is not a row of the document: it is
            // drawn on its own further down.
            if line.kind != RowKind::Text {
                continue;
            }
            let y = body.origin.y + line.y;
            // A line that runs under the floating part stops at its edge.
            let line_clip = row_clip(find, y, line_height, body, clip);
            let plain = !(any_hint
                || (Some(row) == caret_row && !preedit.is_empty())
                || overlay.highlights.iter().any(|highlight| {
                    overlaps(
                        highlight.range.start,
                        highlight.range.end,
                        line.range.start,
                        line.range.end,
                    )
                })
                || semantic.iter().any(|token| {
                    overlaps(
                        token.range.start,
                        token.range.end,
                        line.range.start,
                        line.range.end,
                    )
                })
                || overlay.bracket.as_ref().is_some_and(|bracket| {
                    overlaps(
                        bracket.near.start,
                        bracket.near.end,
                        line.range.start,
                        line.range.end,
                    ) || bracket.mate.as_ref().is_some_and(|mate| {
                        overlaps(mate.start, mate.end, line.range.start, line.range.end)
                    })
                }));
            if plain {
                // The row is drawn from the shape of its whole logical line
                // and clipped to the row. The line is shaped once, not once
                // for every row it wraps into.
                let logical_line = buffer.line_of_offset(line.range.start);
                let line_range = buffer.line_range(logical_line);
                let text = buffer.slice(line_range.start..line_range.end);
                if text.is_empty() {
                    continue;
                }
                scene.push_text_unwrapped(
                    text,
                    Rect::new(
                        body.origin.x - line.source_x,
                        y,
                        line.source_x + body.size.width * 2.0,
                        line_height,
                    ),
                    TextStyle {
                        clip: line_clip,
                        color: theme.window.editor_foreground,
                        font_size: self.zoom.font_size(),
                        line_height,
                        family: TextFamily::Monospace,
                    },
                );
            } else {
                self.push_line(
                    scene,
                    line,
                    overlay.highlights,
                    semantic,
                    overlay.bracket.as_ref(),
                    body,
                    y,
                    line_clip,
                    caret,
                    if Some(row) == caret_row { preedit } else { "" },
                    measurer,
                    theme,
                );
            }
        }
    }

    /// Draws the lenses of the server.
    fn push_code_lenses(
        &self,
        scene: &mut FrameScene,
        body: Rect,
        clip: Rect,
        line_height: f32,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        // The lenses of the server are drawn on a row of their own, above the
        // line they belong to. VS Code draws them that way, and so does the
        // editor now: the layout gives each of them a row and pushes the
        // code below it down, so that a long lens never has to sit on top of
        // the code of the person.
        let lens_font_size = (self.zoom.font_size() - 1.0).max(9.0);
        for row in self
            .layout
            .lines
            .iter()
            .filter(|row| row.kind == RowKind::Decoration)
        {
            let width = measurer.measure(&row.text, lens_font_size).width;
            if width <= 0.0 {
                continue;
            }
            // The lens sits at the left of the body, above the line it
            // belongs to, where the code of the document begins.
            let x = body.origin.x;
            scene.push_text(
                row.text.clone(),
                Rect::new(x, body.origin.y + row.y, width + 1.0, line_height),
                TextStyle {
                    clip,
                    color: theme.window.code_lens_foreground,
                    font_size: lens_font_size,
                    line_height,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }

    /// Draws the text the model offers at the caret as ghost text.
    fn push_ghost(
        &self,
        scene: &mut FrameScene,
        editor: &Editor,
        overlay: &BodyOverlay<'_>,
        body: Rect,
        clip: Rect,
        theme: &Palette,
    ) {
        // The text the model offers at the caret stands there as ghost text:
        // it is not in the document, and it is only put in when a key says
        // so. It is drawn over the text that is there, the way the editors
        // that have this feature draw it.
        if let Some(ghost) = overlay.ghost {
            self.push_the_ghost(scene, editor, ghost, body, clip, theme);
        }
    }

    /// Draws the caret of every selection.
    fn push_carets(
        &self,
        scene: &mut FrameScene,
        editor: &Editor,
        body: Rect,
        clip: Rect,
        line_height: f32,
        theme: &Palette,
    ) {
        for selection in editor.selections() {
            let caret = selection.head(editor.buffer()).0;
            if let Some((x, y)) = self.point_of(caret) {
                scene.push_quad(
                    Rect::new(
                        body.origin.x + x,
                        body.origin.y + y,
                        CARET_WIDTH,
                        line_height,
                    ),
                    theme.window.editor_cursor_foreground,
                    clip,
                );
            }
        }
    }

    /// Draws the dot of the lines that are folded away.
    fn push_folded(
        &self,
        scene: &mut FrameScene,
        body: Rect,
        clip: Rect,
        line_height: f32,
        theme: &Palette,
    ) {
        // The text that is folded away is gone, but the line has to say that
        // it was there: without the dot the line looks like the end of the
        // text.
        for region in &self.folded {
            let Some(line) = self.layout.line_of(region.start) else {
                continue;
            };
            push_text(
                scene,
                "…",
                body.origin.x + line.offset_at(region.start),
                body.origin.y + line.y,
                body,
                clip,
                theme.window.editor_folded_foreground,
                self.zoom.font_size(),
                line_height,
            );
        }
    }

    /// Draws one line of text, in the pieces that the highlighter found.
    #[allow(clippy::too_many_arguments)]
    fn push_line(
        &self,
        scene: &mut FrameScene,
        line: &VisualLine,
        highlights: &[Highlight],
        semantic: &[SemanticToken],
        bracket: Option<&BracketMatch>,
        body: Rect,
        y: f32,
        clip: Rect,
        caret: usize,
        preedit: &str,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        // The composition belongs between the text before the caret and the
        // text after it, so the line is split there.
        let line_height = self.zoom.line_height();
        let split = self
            .preedit_split(line, caret, preedit)
            .map(|at| line.range.start + at);
        let pieces = pieces_of(line, highlights, split, bracket);
        let font_size = self.zoom.font_size();
        let width = match split {
            Some(_) => measurer.measure(preedit, font_size).width,
            None => 0.0,
        };
        for piece in pieces {
            let mut x = body.origin.x + line.text_offset_at(piece.start);
            // The text after the composition is pushed to the right by it.
            if let Some(split) = split
                && piece.start >= split
            {
                x += width;
            }
            push_piece(
                scene,
                line,
                &piece,
                semantic,
                x,
                y,
                body,
                clip,
                font_size,
                line_height,
                theme,
            );
        }
        for hint in &line.hints {
            let composition = if split.is_some_and(|at| at <= hint.offset) {
                width
            } else {
                0.0
            };
            push_text(
                scene,
                &hint.text,
                body.origin.x + hint.x + composition,
                y,
                body,
                clip,
                theme.window.text_dim,
                font_size,
                line_height,
            );
        }
        if let Some(split) = split {
            push_text(
                scene,
                preedit,
                body.origin.x + line.offset_at(split),
                y,
                body,
                clip,
                theme.window.editor_foreground,
                font_size,
                line_height,
            );
        }
    }

    /// Draws the text the model offers at the caret.
    ///
    /// The first line of it stands at the caret, because it is the rest of
    /// the line the caret is on. The lines after it stand on the lines
    /// below, each of them with the white space it begins with: the text of
    /// the model is drawn as it is.
    fn push_the_ghost(
        &self,
        scene: &mut FrameScene,
        editor: &Editor,
        ghost: &str,
        body: Rect,
        clip: Rect,
        theme: &Palette,
    ) {
        let Some((x, y)) = self.point_of(editor.caret().0) else {
            return;
        };
        let font_size = self.zoom.font_size();
        let line_height = self.zoom.line_height();
        for (index, line) in ghost.lines().enumerate() {
            let top = body.origin.y + y + index as f32 * line_height;
            if top + line_height > body.max_y() {
                break;
            }
            // The first line is the rest of the line of the caret: it stands
            // at the caret. The lines after it are lines of their own, and
            // they stand at the left of the text.
            let left = if index == 0 {
                body.origin.x + x
            } else {
                body.origin.x
            };
            push_text(
                scene,
                line,
                left,
                top,
                body,
                clip,
                theme.window.text_ghost,
                font_size,
                line_height,
            );
        }
    }

    /// Where the composition starts in a line, when the caret is on it.
    fn preedit_split(&self, line: &VisualLine, caret: usize, preedit: &str) -> Option<usize> {
        if preedit.is_empty() || caret < line.range.start || caret > line.range.end {
            return None;
        }
        let at = caret - line.range.start;
        // The offset has to be a character boundary of the line's own text.
        line.text.is_char_boundary(at).then_some(at)
    }
}

/// The pieces of a line, with the kind of text in each.
///
/// The pieces cover the whole line: the text that the highlighter said
/// nothing about is in pieces of its own. The line is also split at the
/// position of the composition, so that the text after it can be pushed to
/// the right.
fn pieces_of(
    line: &VisualLine,
    highlights: &[Highlight],
    split: Option<usize>,
    bracket: Option<&BracketMatch>,
) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut cursor = line.range.start;
    for highlight in highlights {
        if highlight.range.end <= cursor {
            continue;
        }
        if highlight.range.start >= line.range.end {
            break;
        }
        let start = highlight.range.start.max(line.range.start);
        let end = highlight.range.end.min(line.range.end);
        if start > cursor {
            pieces.push(Piece {
                start: cursor,
                end: start,
                kind: None,
                bracket: None,
            });
        }
        pieces.push(Piece {
            start,
            end,
            kind: Some(highlight.kind),
            bracket: None,
        });
        cursor = end;
    }
    if cursor < line.range.end {
        pieces.push(Piece {
            start: cursor,
            end: line.range.end,
            kind: None,
            bracket: None,
        });
    }

    // The brackets are cut out of the pieces, so that they can be drawn in
    // their own color.
    let mut splits: Vec<_> = line
        .hints
        .iter()
        .map(|hint| hint.offset)
        .chain(split)
        .chain(the_edges_of_the_brackets(bracket))
        .collect();
    splits.sort_unstable();
    splits.dedup();
    if splits.is_empty() {
        return pieces;
    }
    let mut split_pieces: Vec<Piece> = Vec::with_capacity(pieces.len() + 1);
    for mut piece in pieces {
        for &split in &splits {
            if split <= piece.start || split >= piece.end {
                continue;
            }
            split_pieces.push(Piece {
                end: split,
                ..piece
            });
            piece.start = split;
        }
        split_pieces.push(piece);
    }
    for piece in &mut split_pieces {
        piece.bracket = the_mark_of_the_piece(piece.start, piece.end, bracket);
    }
    split_pieces
}

/// The edges of the brackets, so that they are cut out of the pieces.
fn the_edges_of_the_brackets(bracket: Option<&BracketMatch>) -> Vec<usize> {
    let Some(bracket) = bracket else {
        return Vec::new();
    };
    let mut edges = vec![bracket.near.start, bracket.near.end];
    if let Some(mate) = bracket.mate.as_ref() {
        edges.push(mate.start);
        edges.push(mate.end);
    }
    edges
}

/// What the piece says about the bracket it is.
fn the_mark_of_the_piece(
    start: usize,
    end: usize,
    bracket: Option<&BracketMatch>,
) -> Option<BracketMark> {
    let bracket = bracket?;
    if bracket.near.start < end && bracket.near.end > start {
        return Some(match bracket.mate {
            None => BracketMark::Alone,
            Some(_) => BracketMark::Matched(bracket.kind),
        });
    }
    if let Some(mate) = bracket.mate.as_ref()
        && mate.start < end
        && mate.end > start
    {
        return Some(BracketMark::Matched(bracket.kind));
    }
    None
}

/// Draws one piece of a line.
///
/// The language server may know more about the text than the grammar does:
/// when a piece is under a semantic token, the color of the token is the one
/// that is drawn, and the piece is cut where the tokens begin and end.
#[allow(clippy::too_many_arguments)]
fn push_piece(
    scene: &mut FrameScene,
    line: &VisualLine,
    piece: &Piece,
    semantic: &[SemanticToken],
    x: f32,
    y: f32,
    body: Rect,
    clip: Rect,
    font_size: f32,
    line_height: f32,
    theme: &Palette,
) {
    let text = &line.text[piece.start - line.range.start..piece.end - line.range.start];
    let color_of = |kind: Option<HighlightKind>| {
        // A bracket is drawn in the color of its kind, and a bracket that is
        // alone in the text in the color of a mistake.
        if let Some(mark) = piece.bracket {
            return match mark {
                BracketMark::Matched(kind) => theme.window.the_color_of_the_bracket(kind),
                BracketMark::Alone => theme.window.editor_bracket_highlight_unexpected_foreground,
            };
        }
        kind.map(|kind| theme.text.of_kind(kind))
            .unwrap_or(theme.window.editor_foreground)
    };
    let covering: Vec<&SemanticToken> = semantic
        .iter()
        .filter(|token| token.range.start < piece.end && token.range.end > piece.start)
        .collect();
    if covering.is_empty() {
        push_text(
            scene,
            text,
            x,
            y,
            body,
            clip,
            color_of(piece.kind),
            font_size,
            line_height,
        );
        return;
    }
    let mut edges = vec![piece.start, piece.end];
    for token in &covering {
        edges.push(token.range.start.clamp(piece.start, piece.end));
        edges.push(token.range.end.clamp(piece.start, piece.end));
    }
    edges.sort_unstable();
    edges.dedup();
    let base = line.text_offset_at(piece.start);
    for edge in edges.windows(2) {
        let (start, end) = (edge[0], edge[1]);
        if end <= start {
            continue;
        }
        let part = &line.text[start - line.range.start..end - line.range.start];
        let kind = covering
            .iter()
            .find(|token| token.range.start <= start && token.range.end >= end)
            .map(|token| token.kind)
            .or(piece.kind);
        push_text(
            scene,
            part,
            x + line.text_offset_at(start) - base,
            y,
            body,
            clip,
            color_of(kind),
            font_size,
            line_height,
        );
    }
}

/// The clip of a row: a row that runs under the find bar stops at its edge.
fn row_clip(
    find: &FindOverlay<'_>,
    y: f32,
    line_height: f32,
    body: Rect,
    clip: Rect,
) -> Rect {
    match find.bar {
        Some(bar) if y + line_height > bar.origin.y && y < bar.max_y() => Rect::new(
            body.origin.x,
            body.origin.y,
            (bar.origin.x - body.origin.x).max(1.0),
            body.size.height,
        ),
        _ => clip,
    }
}

/// Whether two half-open byte ranges share a byte.
fn overlaps(a_start: usize, a_end: usize, b_start: usize, b_end: usize) -> bool {
    a_start < b_end && a_end > b_start
}

/// Draws a run of text.
#[allow(clippy::too_many_arguments)]
fn push_text(
    scene: &mut FrameScene,
    text: &str,
    x: f32,
    y: f32,
    body: Rect,
    clip: Rect,
    color: Color,
    font_size: f32,
    line_height: f32,
) {
    // The row was wrapped by the layout: the renderer must not wrap it a
    // second time, and the shape it reuses is the one the layout measured.
    scene.push_text_unwrapped(
        text,
        Rect::new(x, y, body.size.width * 2.0, line_height),
        TextStyle {
            clip,
            color,
            font_size,
            line_height,
            family: TextFamily::Monospace,
        },
    );
}

/// Measures text the way the renderer draws it.
///
/// The layout asks for measurements through this trait instead of guessing
/// from a font size, so the caret lands on the glyph and not next to it.
pub struct RendererMeasurer<'a> {
    renderer: &'a mut Renderer,
    family: TextFamily,
    /// The scale of the drawing, so measuring shapes at the size the
    /// renderer draws at. The scene is built in logical pixels; the renderer
    /// shapes its runs in physical pixels.
    scale: f32,
}

impl<'a> RendererMeasurer<'a> {
    pub fn new(renderer: &'a mut Renderer, family: TextFamily) -> Self {
        RendererMeasurer {
            renderer,
            family,
            scale: 1.0,
        }
    }

    /// A measurer that measures at the scale the window draws at.
    ///
    /// With the same scale the layout and the drawing ask the shaper for the
    /// same run: the drawing of a row finds the shape the layout measured.
    pub fn with_scale(renderer: &'a mut Renderer, family: TextFamily, scale: f32) -> Self {
        RendererMeasurer {
            renderer,
            family,
            scale: if scale > 0.0 { scale } else { 1.0 },
        }
    }

    pub fn monospace_cell_width(&mut self, font_size: f32) -> f32 {
        self.renderer
            .measure_text("M", font_size, TextFamily::Monospace)
            .width
    }
}

impl TextMeasurer for RendererMeasurer<'_> {
    fn measure(&mut self, text: &str, font_size: f32) -> LineMetrics {
        let measured = self.renderer.measure_text(text, font_size, self.family);
        LineMetrics {
            boundaries: measured.boundaries,
            width: measured.width,
        }
    }

    fn measure_line(&mut self, text: &str, font_size: f32, line_height: f32) -> LineMetrics {
        let measured = self.renderer.measure_text_with_line_height(
            text,
            font_size,
            line_height,
            self.family,
            self.scale,
        );
        LineMetrics {
            boundaries: measured.boundaries,
            width: measured.width,
        }
    }
}

/// Measures text with a shaper, without a renderer.
///
/// The real font stack does not need a GPU, so the measurements can be taken
/// without a window — the benchmarks need exactly those numbers.
pub struct ShaperMeasurer<'a> {
    shaper: &'a mut TextShaper,
    family: TextFamily,
}

impl<'a> ShaperMeasurer<'a> {
    pub fn new(shaper: &'a mut TextShaper, family: TextFamily) -> Self {
        ShaperMeasurer { shaper, family }
    }
}

impl TextMeasurer for ShaperMeasurer<'_> {
    fn measure(&mut self, text: &str, font_size: f32) -> LineMetrics {
        let measured = self.shaper.measure(text, font_size, self.family);
        LineMetrics {
            boundaries: measured.boundaries,
            width: measured.width,
        }
    }

    fn measure_line(&mut self, text: &str, font_size: f32, line_height: f32) -> LineMetrics {
        let measured = self
            .shaper
            .measure_line(text, font_size, line_height, self.family);
        LineMetrics {
            boundaries: measured.boundaries,
            width: measured.width,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mobius_syntax::Syntax;
    use mobius_ui::MonospaceMeasurer;

    fn view_of(text: &str) -> (EditorView, Editor) {
        let editor = Editor::new(text);
        let mut view = EditorView::new();
        let mut measurer = MonospaceMeasurer::new(10.0);
        view.layout(editor.buffer(), 1000.0, 200.0, &mut measurer);
        (view, editor)
    }

    /// The colors of the editor, as the theme of the editor has them.
    fn theme() -> Palette {
        crate::theme::builtin::registry().default_theme().palette
    }

    /// The overlay of a body that has nothing on it.
    fn no_overlay(highlights: &[Highlight]) -> BodyOverlay<'_> {
        BodyOverlay {
            hide_carets: false,
            find: FindOverlay {
                bar: None,
                matches: &[],
                current: None,
            },
            highlights,
            marks: &[],
            annotations: &[],
            occurrences: &[],
            bracket: None,
            ghost: None,
        }
    }

    #[test]
    fn a_click_places_the_caret_at_the_closest_character() {
        let (mut view, mut editor) = view_of("abc\ndef\n");
        view.press(&mut editor, 25.0, 0.0, false);
        assert_eq!(editor.caret().0, 3);
        assert!(editor.selection().range(editor.buffer()).is_empty());
    }

    /// A view of a document with a lens above its second line.
    fn view_with_a_lens() -> (EditorView, Editor) {
        let editor = Editor::new("one\ntwo\nthree\n");
        let mut view = EditorView::new();
        view.set_code_lenses(
            editor.version(),
            vec![CodeLens {
                line: 1,
                text: "3 references".to_owned(),
            }],
        );
        let mut measurer = MonospaceMeasurer::new(10.0);
        view.layout(editor.buffer(), 1000.0, 200.0, &mut measurer);
        (view, editor)
    }

    #[test]
    fn a_lens_takes_a_row_above_the_line_it_belongs_to() {
        let (view, editor) = view_with_a_lens();
        let kinds: Vec<RowKind> = view.visual_lines().iter().map(|row| row.kind).collect();
        assert_eq!(
            kinds,
            vec![
                RowKind::Text,
                RowKind::Decoration,
                RowKind::Text,
                RowKind::Text,
                RowKind::Text
            ],
            "the lens has a row of its own, above the second line"
        );
        // The line below the lens is pushed down: the second line of the
        // document is on the third row now.
        let second = view
            .visual_lines()
            .iter()
            .find(|row| row.kind == RowKind::Text && row.text == "two")
            .expect("the line is on the screen");
        assert_eq!(second.y, 40.0);
        assert_eq!(view.y_of_line(editor.buffer(), 1), Some(40.0));
    }

    #[test]
    fn the_caret_does_not_come_to_rest_on_a_lens() {
        let (mut view, mut editor) = view_with_a_lens();
        // The row of the lens is the second one: a click on it goes to the
        // line the lens belongs to.
        view.press(&mut editor, 5.0, 20.0, false);
        assert_eq!(editor.caret().0, 4);
        // The caret is on the row of the text, not on the row of the lens.
        assert_eq!(view.point_of(editor.caret().0), Some((0.0, 40.0)));
    }

    #[test]
    fn the_lens_is_drawn_on_its_own_row() {
        let (view, editor) = view_with_a_lens();
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        let body = Rect::new(0.0, 0.0, 1000.0, 200.0);
        view.draw(
            &mut scene,
            &editor,
            "",
            body,
            no_overlay(&[]),
            &mut measurer,
            &theme(),
        );
        let lens = scene
            .glyph_runs
            .iter()
            .find(|run| run.text.contains("3 references"))
            .expect("the lens is drawn");
        // The lens sits on the row above the line it belongs to.
        assert_eq!(lens.bounds.origin.y, 20.0);
    }

    #[test]
    fn a_wrap_boundary_keeps_the_clicked_side_during_vertical_selection() {
        let (mut view, mut editor) = view_of("abcdefghij\n");
        let mut measurer = MonospaceMeasurer::new(10.0);
        view.layout(editor.buffer(), 40.0, 200.0, &mut measurer);

        view.press(&mut editor, 40.0, 0.0, false);
        assert_eq!(editor.caret(), TextOffset(4));
        assert_eq!(view.point_of(4), Some((40.0, 0.0)));

        view.press(&mut editor, 0.0, 20.0, false);
        assert_eq!(editor.caret(), TextOffset(4));
        assert_eq!(view.point_of(4), Some((0.0, 20.0)));
        assert!(view.extend_vertical(&mut editor, 1));
        assert_eq!(editor.caret(), TextOffset(8));
        assert_eq!(view.point_of(8), Some((0.0, 40.0)));
    }

    #[test]
    fn vertical_motion_restores_the_column_after_a_short_line() {
        let (mut view, mut editor) = view_of("abcdef\nx\nabcdef\n");
        view.press(&mut editor, 40.0, 0.0, false);
        assert!(view.move_vertical(&mut editor, 1));
        assert_eq!(view.point_of(editor.caret().0), Some((10.0, 20.0)));
        assert!(view.move_vertical(&mut editor, 1));
        assert_eq!(view.point_of(editor.caret().0), Some((40.0, 40.0)));
    }

    #[test]
    fn a_control_click_adds_a_caret() {
        let (mut view, mut editor) = view_of("abc\ndef\n");
        view.press(&mut editor, 0.0, 0.0, false);
        // The second line starts at y = 22, the height of a line.
        view.press(&mut editor, 25.0, 25.0, true);
        assert_eq!(editor.cursor_count(), 2);
        assert_eq!(editor.carets(), vec![TextOffset(0), TextOffset(7)]);
    }

    #[test]
    fn a_click_without_control_replaces_the_carets() {
        let (mut view, mut editor) = view_of("abc\ndef\n");
        view.press(&mut editor, 0.0, 0.0, false);
        view.press(&mut editor, 25.0, 25.0, true);
        view.press(&mut editor, 0.0, 0.0, false);
        assert_eq!(editor.cursor_count(), 1);
    }

    #[test]
    fn every_caret_is_drawn() {
        let (view, mut editor) = view_of("abc\ndef\n");
        editor.add_cursor(TextOffset(5));

        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            no_overlay(&[]),
            &mut measurer,
            &theme(),
        );

        let carets = scene
            .quads
            .iter()
            .filter(|quad| quad.color == theme().window.editor_cursor_foreground)
            .count();
        assert_eq!(carets, 2, "both carets must be drawn");
    }

    #[test]
    fn the_line_of_the_caret_is_lighter_than_the_others() {
        let (view, mut editor) = view_of("one\ntwo\n");
        // The caret is on the second line.
        editor.set_carets(&[TextOffset(5)]);

        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            no_overlay(&[]),
            &mut measurer,
            &theme(),
        );

        let lit: Vec<&mobius_render::Quad> = scene
            .quads
            .iter()
            .filter(|quad| quad.color == theme().window.editor_line_highlight_background)
            .collect();
        assert_eq!(lit.len(), 1, "one line is lit, not two");
        assert_eq!(
            lit[0].bounds.origin.y, 20.0,
            "the second line is the lit one"
        );
    }

    #[test]
    fn the_indentation_of_a_line_shows_its_steps() {
        let (view, _editor) = view_of("    indented\nnone\n");

        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        view.draw(
            &mut scene,
            &_editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            no_overlay(&[]),
            &mut measurer,
            &theme(),
        );

        let guides = scene
            .quads
            .iter()
            .filter(|quad| quad.color == theme().window.editor_indent_guide_background)
            .count();
        assert_eq!(guides, 1, "four spaces are one step of indentation");
    }

    #[test]
    fn every_selection_is_drawn() {
        let (view, mut editor) = view_of("abc\ndef\n");
        editor.select_range(TextOffset(0), TextOffset(2));
        editor.add_cursor(TextOffset(4));
        editor.select_range_at(1, TextOffset(4), TextOffset(7));

        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            no_overlay(&[]),
            &mut measurer,
            &theme(),
        );

        let selections = scene
            .quads
            .iter()
            .filter(|quad| quad.color == theme().window.editor_selection_background)
            .count();
        assert_eq!(selections, 2, "both selections must be drawn");
    }

    #[test]
    fn the_selection_is_drawn_over_the_line_the_caret_is_on() {
        // The line of the caret is a little lighter than the rest. When that
        // line is painted over the selection, the selection of the text is
        // not there any more: the person who selects a word sees nothing.
        let (view, mut editor) = view_of("abc\ndef\n");
        editor.select_range(TextOffset(0), TextOffset(2));

        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            no_overlay(&[]),
            &mut measurer,
            &theme(),
        );

        let lit = scene
            .quads
            .iter()
            .position(|quad| quad.color == theme().window.editor_line_highlight_background);
        let selection = scene
            .quads
            .iter()
            .position(|quad| quad.color == theme().window.editor_selection_background);
        assert!(lit.is_some(), "the line of the caret is lit");
        assert!(selection.is_some(), "the selection is drawn");
        assert!(
            selection.unwrap() > lit.unwrap(),
            "the selection is drawn over the line of the caret"
        );
    }

    #[test]
    fn the_bracket_is_drawn_over_the_line_the_caret_is_on() {
        // The line of the caret is a little lighter than the rest, and the
        // colour of it has no transparency in it. When that line is painted
        // over the block of the bracket that goes with the one next to the
        // caret, the block is not there any more: the person who looks for
        // the bracket that goes with the one next to the caret sees nothing.
        let text = "fn main() {\n    foo(1);\n}\n";
        let (view, mut editor) = view_of(text);
        let closing = text.find(')').unwrap();
        let opening = text.find('(').unwrap();
        // The caret goes right after the bracket of the call.
        editor.set_carets(&[TextOffset(closing + 1)]);

        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        let mut overlay = no_overlay(&[]);
        overlay.bracket = Some(BracketMatch {
            near: closing..closing + 1,
            mate: Some(opening..opening + 1),
            kind: BracketKind::Round,
        });
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            overlay,
            &mut measurer,
            &theme(),
        );

        let lit = scene
            .quads
            .iter()
            .position(|quad| quad.color == theme().window.editor_line_highlight_background);
        let bracket = scene
            .quads
            .iter()
            .position(|quad| quad.color == theme().window.editor_bracket_match_background);
        assert!(lit.is_some(), "the line of the caret is lit");
        assert!(bracket.is_some(), "the bracket is drawn");
        assert!(
            bracket.unwrap() > lit.unwrap(),
            "the bracket is drawn over the line of the caret"
        );
    }

    #[test]
    fn the_highlights_are_drawn_in_their_own_color() {
        let text = "fn main() {}\n";
        let (view, editor) = view_of(text);
        let mut syntax = Syntax::new();
        syntax.set_language(Some(
            mobius_syntax::registry::language_of("rust").expect("rust is there"),
        ));
        syntax.update(editor.buffer(), None);
        let highlights = syntax.highlights(editor.buffer(), 0..editor.buffer().len().0);
        assert!(!highlights.is_empty(), "the text should be highlighted");

        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        let colors = theme();
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            no_overlay(highlights),
            &mut measurer,
            &colors,
        );

        let keyword = theme().text.keyword;
        let keyword_runs = scene
            .glyph_runs
            .iter()
            .filter(|run| run.color == keyword)
            .count();
        assert_eq!(keyword_runs, 1, "the keyword should be drawn on its own");
        assert_eq!(
            scene.glyph_runs[0].text, "fn",
            "the keyword should be the first thing on the line"
        );
    }

    #[test]
    fn the_suggestion_of_the_model_is_drawn_as_ghost_text() {
        let text = "let value = 1;\n";
        let (view, mut editor) = view_of(text);
        editor.set_carets(&[TextOffset(text.len() - 1)]);
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        let colors = theme();
        let highlights: &[Highlight] = &[];
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            BodyOverlay {
                hide_carets: false,
                find: FindOverlay {
                    bar: None,
                    matches: &[],
                    current: None,
                },
                highlights,
                marks: &[],
                annotations: &[],
                occurrences: &[],
                bracket: None,
                ghost: Some("42;"),
            },
            &mut measurer,
            &colors,
        );

        let ghost = theme().window.text_ghost;
        let texts: Vec<&str> = scene
            .glyph_runs
            .iter()
            .filter(|run| run.color == ghost)
            .map(|run| run.text.as_str())
            .collect();
        assert_eq!(texts, vec!["42;"], "the suggestion stands at the caret");
    }

    #[test]
    fn the_caret_is_drawn_once() {
        let text = "fn main() {\n    let name = \"greeting\";\n}\n";
        let (view, editor) = view_of(text);
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        let colors = theme();
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            no_overlay(&[]),
            &mut measurer,
            &colors,
        );

        let caret = theme().window.editor_cursor_foreground;
        let carets: Vec<_> = scene
            .quads
            .iter()
            .filter(|quad| quad.color == caret)
            .collect();
        assert_eq!(
            carets.len(),
            1,
            "the caret is drawn once, and not on every line"
        );
        assert!(
            carets[0].bounds.size.height <= 30.0,
            "the caret is as high as a line of the text, and not as high as the body: {:?}",
            carets[0].bounds
        );
    }

    #[test]
    fn the_bracket_next_to_the_caret_is_drawn_on_the_body() {
        let text = "fn main() {\n    foo(1);\n}\n";
        let (view, editor) = view_of(text);
        let closing = text.find("foo(1)").unwrap() + 5;
        let opening = text.find("foo(").unwrap() + 3;

        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        let mut overlay = no_overlay(&[]);
        overlay.bracket = Some(BracketMatch {
            near: closing..closing + 1,
            mate: Some(opening..opening + 1),
            kind: BracketKind::Round,
        });
        let colors = theme();
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            overlay,
            &mut measurer,
            &colors,
        );

        assert!(
            scene
                .quads
                .iter()
                .any(|quad| quad.color == theme().window.editor_bracket_match_background),
            "the bracket that goes with the one next to the caret is drawn"
        );
    }

    #[test]
    fn both_brackets_of_the_pair_are_drawn() {
        let text = "fn main() {\n    foo(1);\n}\n";
        let (view, editor) = view_of(text);
        let closing = text.find("foo(1)").unwrap() + 5;
        let opening = text.find("foo(").unwrap() + 3;

        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        let mut overlay = no_overlay(&[]);
        overlay.bracket = Some(BracketMatch {
            near: closing..closing + 1,
            mate: Some(opening..opening + 1),
            kind: BracketKind::Round,
        });
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            overlay,
            &mut measurer,
            &theme(),
        );

        let drawn = scene
            .quads
            .iter()
            .filter(|quad| quad.color == theme().window.editor_bracket_match_background)
            .count();
        assert!(drawn >= 2, "both brackets of the pair are drawn: {drawn}");
    }

    #[test]
    fn a_pair_of_brackets_is_drawn_in_the_color_of_its_kind() {
        let text = "fn main() {\n    foo(1);\n}\n";
        let (view, editor) = view_of(text);
        let closing = text.find("foo(1)").unwrap() + 5;
        let opening = text.find("foo(").unwrap() + 3;

        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        let mut overlay = no_overlay(&[]);
        overlay.bracket = Some(BracketMatch {
            near: closing..closing + 1,
            mate: Some(opening..opening + 1),
            kind: BracketKind::Round,
        });
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            overlay,
            &mut measurer,
            &theme(),
        );

        let color = theme().window.the_color_of_the_bracket(BracketKind::Round);
        assert!(
            scene
                .glyph_runs
                .iter()
                .any(|run| run.text == ")" && run.color == color),
            "the bracket is drawn in the color of its kind"
        );
        assert!(
            scene
                .glyph_runs
                .iter()
                .any(|run| run.text == "(" && run.color == color),
            "the other half of the pair is drawn in the color of its kind"
        );
    }

    #[test]
    fn a_bracket_that_is_alone_is_drawn_in_the_color_of_a_mistake() {
        let text = "fn main() {\n";
        let (view, editor) = view_of(text);
        let opening = text.find('{').unwrap();

        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        let mut overlay = no_overlay(&[]);
        overlay.bracket = Some(BracketMatch {
            near: opening..opening + 1,
            mate: None,
            kind: BracketKind::Curly,
        });
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            overlay,
            &mut measurer,
            &theme(),
        );

        let mistake = theme()
            .window
            .editor_bracket_highlight_unexpected_foreground;
        assert!(
            scene.quads.iter().any(|quad| quad.color.a > 0.0
                && (quad.color.r - mistake.r).abs() < 0.01
                && (quad.color.g - mistake.g).abs() < 0.01
                && (quad.color.b - mistake.b).abs() < 0.01),
            "the bracket that is alone is drawn in the color of a mistake"
        );
    }

    #[test]
    fn no_bracket_is_drawn_when_there_is_none() {
        let (view, editor) = view_of("fn main() {}\n");
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            no_overlay(&[]),
            &mut measurer,
            &theme(),
        );

        assert!(
            !scene
                .quads
                .iter()
                .any(|quad| quad.color == theme().window.editor_bracket_match_background),
            "no bracket is drawn when there is none"
        );
    }

    #[test]
    fn the_text_that_is_folded_away_leaves_a_dot() {
        let text = "fn main() {\n    let x = 1;\n}\n";
        let (mut view, editor) = view_of(text);
        // The region is folded: the first line stays, the rest is gone.
        view.folded = vec![Folded {
            line: 0,
            end_line: 2,
            start: 10,
        }];
        let mut measurer = MonospaceMeasurer::new(10.0);
        view.layout(editor.buffer(), 1000.0, 200.0, &mut measurer);

        let mut scene = FrameScene::default();
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            no_overlay(&[]),
            &mut measurer,
            &theme(),
        );

        let texts: Vec<&str> = scene
            .glyph_runs
            .iter()
            .map(|run| run.text.as_str())
            .collect();
        assert_eq!(
            texts,
            vec!["fn main() {", "…"],
            "the lines of the folded region are not drawn, and the line says that there is more text under it"
        );
    }

    #[test]
    fn the_text_of_a_line_is_drawn_in_one_piece_when_there_is_no_highlight() {
        let (view, editor) = view_of("abc\ndef\n");
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(10.0);
        view.draw(
            &mut scene,
            &editor,
            "",
            Rect::new(0.0, 0.0, 1000.0, 200.0),
            no_overlay(&[]),
            &mut measurer,
            &theme(),
        );

        // The document ends with a line break, so the last line is empty and
        // nothing is drawn on it.
        assert_eq!(scene.glyph_runs.len(), 2, "one run per line with text");
        assert_eq!(scene.glyph_runs[0].text, "abc");
    }

    #[test]
    fn the_rows_of_a_wrapped_line_share_the_shape_of_the_whole_line() {
        let (mut view, editor) = view_of("abcdefghij\n");
        let mut measurer = MonospaceMeasurer::new(10.0);
        let body = Rect::new(0.0, 0.0, 40.0, 200.0);
        view.layout(editor.buffer(), body.size.width, body.size.height, &mut measurer);

        let mut scene = FrameScene::default();
        view.draw(
            &mut scene,
            &editor,
            "",
            body,
            no_overlay(&[]),
            &mut measurer,
            &theme(),
        );

        assert_eq!(scene.glyph_runs.len(), 3, "the line wraps into three rows");
        assert!(
            scene
                .glyph_runs
                .iter()
                .all(|run| run.text == "abcdefghij" && run.no_wrap),
            "every row draws from the one shape of the whole line"
        );
        assert_eq!(scene.glyph_runs[1].bounds.origin.x, -40.0);
        assert_eq!(scene.glyph_runs[2].bounds.origin.x, -80.0);
    }

    #[test]
    fn a_drag_selects_the_text_between_the_two_points() {
        let (mut view, mut editor) = view_of("abc\ndef\n");
        view.press(&mut editor, 0.0, 0.0, false);
        view.drag(&mut editor, 25.0, 0.0);
        assert_eq!(editor.selection().range(editor.buffer()).start.0, 0);
        assert_eq!(editor.selection().range(editor.buffer()).end.0, 3);
        view.release();
        assert!(!view.is_dragging());
    }

    #[test]
    fn a_drag_without_a_press_changes_nothing() {
        let (mut view, mut editor) = view_of("abc\ndef\n");
        view.drag(&mut editor, 25.0, 0.0);
        assert_eq!(editor.caret().0, 0);
    }

    #[test]
    fn moving_down_keeps_the_column() {
        let (mut view, mut editor) = view_of("abcdef\nabcdef\n");
        editor.select_range(TextOffset(2), TextOffset(2));
        assert!(view.move_vertical(&mut editor, 1));
        assert_eq!(editor.caret().0, 9);
        assert!(view.move_vertical(&mut editor, -1));
        assert_eq!(editor.caret().0, 2);
    }

    #[test]
    fn moving_past_the_edge_of_the_screen_is_refused() {
        let (mut view, mut editor) = view_of("abc\ndef\n");
        assert!(!view.move_vertical(&mut editor, -1));
        editor.select_range(TextOffset(8), TextOffset(8));
        assert!(!view.move_vertical(&mut editor, 1));
    }

    #[test]
    fn the_line_edges_are_the_start_and_the_end_of_the_line() {
        let (mut view, mut editor) = view_of("abc\ndef\n");
        editor.select_range(TextOffset(5), TextOffset(5));
        view.move_to_line_edge(&mut editor, false);
        assert_eq!(editor.caret().0, 4);
        view.move_to_line_edge(&mut editor, true);
        assert_eq!(editor.caret().0, 7);
    }

    #[test]
    fn a_caret_outside_the_screen_scrolls_into_it() {
        let mut editor = Editor::new("");
        for _ in 0..100 {
            editor.insert("line\n").unwrap();
        }
        let mut view = EditorView::new();
        let mut measurer = MonospaceMeasurer::new(10.0);
        view.layout(editor.buffer(), 1000.0, 200.0, &mut measurer);

        let caret = editor.caret().0;
        view.ensure_caret_visible(editor.buffer(), caret, editor.buffer().line_count(), 9);
        assert!(view.view.first_line > 0);
    }

    #[test]
    fn a_caret_that_is_already_on_screen_does_not_scroll() {
        let (mut view, editor) = view_of("abc\ndef\n");
        let before = view.view.first_line;
        view.ensure_caret_visible(editor.buffer(), 1, editor.buffer().line_count(), 9);
        assert_eq!(view.view.first_line, before);
    }
}
