//! Read-only document views drawn by the native editor renderer.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use mobius_render::{FrameScene, Point, Rect, Renderer, Size, TextFamily, TextStyle};
use mobius_ui::TextMeasurer;
use mobius_ui::button::ButtonAlignment;
use mobius_ui::form::SegmentedLayout;
use mobius_ui::list::ListViewport;
use mobius_ui::scroll_view::{ScrollViewLayout, ScrollbarLayout};
use mobius_ui::theme::{ComponentKind, StyleState, resolve_style};
use mobius_ui::tree::{TreeRows, indent_x};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde_yaml::Value;

use crate::theme::Palette;

struct Row {
    text: String,
    indent: usize,
    size: f32,
    monospace: bool,
    table: Option<(Vec<String>, bool)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Heading {
    title: String,
    level: u8,
    row: usize,
}

pub struct Preview {
    title: String,
    rows: Vec<Row>,
    tree: Option<TreeRows>,
    source_path: Option<PathBuf>,
    source_version: Option<u64>,
    pending: Option<Receiver<PreviewData>>,
    first: usize,
    drag_offset: Option<f32>,
    markdown_offsets: Vec<f32>,
    markdown_width: f32,
    headings: Vec<Heading>,
    toc_first: usize,
}

struct PreviewData {
    rows: Vec<Row>,
    tree: Option<TreeRows>,
    headings: Vec<Heading>,
}

const ROW_HEIGHT: f32 = 32.0;
const HEADER: f32 = 56.0;
const TOC_ROW_HEIGHT: f32 = 26.0;
const TOC_MIN_WIDTH: f32 = 160.0;

/// The width of the switch between the source and the preview.
pub const TOGGLE_WIDTH: f32 = 144.0;
/// The room between the switch and the right edge of the row above the text.
const TOGGLE_MARGIN: f32 = 10.0;
/// How high the switch is drawn.
const TOGGLE_HEIGHT: f32 = 24.0;
/// The room the switch takes from the row above the text.
///
/// The path of the file is laid out from the left, and it is laid out in the
/// row with this much taken away: a path that runs under the switch is a path
/// that says where the person is in letters that are not read.
pub const TOGGLE_ROOM: f32 = TOGGLE_WIDTH + TOGGLE_MARGIN * 2.0;

/// Whether a file of this kind can be shown as a preview.
///
/// The preview is for the files a person reads rather than edits: a block of
/// JSON, a configuration in YAML, a document in Markdown. A file the preview
/// cannot show has no switch, because a button that does nothing is worse
/// than no button.
pub fn supports(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_lowercase())
            .as_deref(),
        Some("json" | "yaml" | "yml" | "md" | "markdown")
    )
}

/// Where the switch between the source and the preview sits.
///
/// It is at the right end of the row above the text: the path is read from
/// the left, and this is the one thing on that row that is a button.
pub fn toggle_rect(row: Rect) -> Rect {
    let width = TOGGLE_WIDTH.min(row.size.width);
    let height = TOGGLE_HEIGHT.min(row.size.height);
    Rect::new(
        (row.max_x() - TOGGLE_MARGIN - width).max(row.origin.x),
        row.origin.y + (row.size.height - height) / 2.0,
        width,
        height,
    )
}

fn segmented_layout(rect: Rect) -> SegmentedLayout {
    SegmentedLayout::new(
        [
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ],
        2,
    )
}

/// Which view a point in the source/preview selector names.
pub fn toggle_choice(rect: Rect, point: Point) -> Option<bool> {
    segmented_layout(rect)
        .hit([point.x, point.y])
        .map(|index| index == 1)
}

/// Draws the source/preview segmented selector. Both choices stay visible;
/// the selected segment says which view is currently on screen.
pub fn draw_toggle(
    scene: &mut FrameScene,
    viewport: Rect,
    rect: Rect,
    source_label: &str,
    preview_label: &str,
    preview_open: bool,
    cursor: Option<Point>,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    let layout = segmented_layout(rect);
    let tokens = theme.semantic_tokens();
    let color = |value: mobius_ui::theme::Rgba| mobius_render::Color {
        r: value.red,
        g: value.green,
        b: value.blue,
        a: value.alpha,
    };
    scene.push_rounded_quad(rect, color(tokens.surface), viewport, 4.0);
    for (index, bounds) in layout.segments().iter().enumerate() {
        let segment = Rect::new(bounds[0], bounds[1], bounds[2], bounds[3]);
        let selected = (index == 1) == preview_open;
        let hovered = cursor.is_some_and(|point| segment.contains(point));
        let component = resolve_style(
            &tokens,
            ComponentKind::Tab,
            StyleState {
                selected,
                visual: if hovered {
                    mobius_ui::interaction::VisualState::Hovered
                } else {
                    mobius_ui::interaction::VisualState::Idle
                },
                ..StyleState::default()
            },
        );
        if hovered {
            scene.push_rounded_quad(segment, color(component.background), viewport, 4.0);
        }
        if selected {
            scene.push_quad(
                Rect::new(
                    segment.origin.x + 8.0,
                    segment.max_y() - 2.0,
                    (segment.size.width - 16.0).max(1.0),
                    2.0,
                ),
                theme.window.focus_border,
                viewport,
            );
        }
        let label = if index == 0 {
            source_label
        } else {
            preview_label
        };
        let width = measurer.measure(label, 12.0).width;
        scene.push_text(
            label.to_owned(),
            Rect::new(
                segment.origin.x + ((segment.size.width - width) / 2.0).max(0.0),
                segment.origin.y + 4.0,
                width.max(1.0),
                14.0,
            ),
            TextStyle {
                clip: segment,
                color: color(component.foreground),
                font_size: 12.0,
                line_height: 14.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}

impl Preview {
    #[cfg(test)]
    pub fn open(path: &Path, source: impl FnOnce() -> String) -> Option<Self> {
        if !supports(path) {
            return None;
        }
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        let data = Self::build(&extension, source());
        Some(Self::from_data(path, data))
    }

    /// Starts building a preview without making the window thread copy and
    /// parse the whole document. Until the answer arrives, the preview draws
    /// a small placeholder like any other document view.
    pub fn start(
        path: &Path,
        version: u64,
        source: impl FnOnce() -> String + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) -> Option<Self> {
        if !supports(path) {
            return None;
        }
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        let title = path.file_name()?.to_string_lossy().into_owned();
        let source_path = path.to_path_buf();
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let data = Self::build(&extension, source());
            if send.send(data).is_ok() {
                wake();
            }
        });
        Some(Self {
            title,
            rows: vec![Row {
                text: "正在生成预览…".to_owned(),
                indent: 0,
                size: 16.0,
                monospace: false,
                table: None,
            }],
            tree: None,
            source_path: Some(source_path),
            source_version: Some(version),
            pending: Some(receive),
            first: 0,
            drag_offset: None,
            markdown_offsets: Vec::new(),
            markdown_width: 0.0,
            headings: Vec::new(),
            toc_first: 0,
        })
    }

    #[cfg(test)]
    fn from_data(path: &Path, data: PreviewData) -> Self {
        Self {
            title: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            rows: data.rows,
            tree: data.tree,
            source_path: None,
            source_version: None,
            pending: None,
            first: 0,
            drag_offset: None,
            markdown_offsets: Vec::new(),
            markdown_width: 0.0,
            headings: data.headings,
            toc_first: 0,
        }
    }

    pub fn belongs_to(&self, path: &Path, version: u64) -> bool {
        self.source_path.as_deref() == Some(path) && self.source_version == Some(version)
    }

    /// Installs a completed background model. A disconnected worker is also
    /// consumed so the event loop does not poll it forever.
    pub fn poll(&mut self) -> bool {
        let Some(pending) = self.pending.as_ref() else {
            return false;
        };
        match pending.try_recv() {
            Ok(data) => {
                self.rows = data.rows;
                self.tree = data.tree;
                self.pending = None;
                self.first = 0;
                self.markdown_offsets.clear();
                self.markdown_width = 0.0;
                self.headings = data.headings;
                self.toc_first = 0;
                true
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                false
            }
            Err(mpsc::TryRecvError::Empty) => false,
        }
    }

    fn build(extension: &str, source: String) -> PreviewData {
        let mut rows = Vec::new();
        let mut headings = Vec::new();
        match extension {
            "json" | "yaml" | "yml" => {
                let result = if extension == "json" {
                    serde_json::from_str::<serde_json::Value>(&source)
                        .map_err(|error| error.to_string())
                        .and_then(|value| {
                            serde_yaml::to_value(value).map_err(|error| error.to_string())
                        })
                } else {
                    serde_yaml::from_str(&source).map_err(|error| error.to_string())
                };
                match result {
                    Ok(value) => tree(&value, "根", 0, &mut rows),
                    Err(error) => {
                        push_rows(&mut rows, &format!("解析失败：{error}"), 0, 15.0, false)
                    }
                }
            }
            "md" | "markdown" => markdown(&source, &mut rows, &mut headings),
            _ => unreachable!("support was checked before building a preview"),
        }
        let tree = matches!(extension, "json" | "yaml" | "yml")
            .then(|| TreeRows::new(rows.iter().map(|row| row.indent)));
        PreviewData {
            rows,
            tree,
            headings,
        }
    }

    fn list(&self, height: f32) -> ListViewport {
        let count = self
            .tree
            .as_ref()
            .map_or(self.rows.len(), |tree| tree.visible().len());
        ListViewport::new(count, height - HEADER, ROW_HEIGHT)
    }

    fn markdown_view(&self, size: Size) -> ScrollViewLayout {
        ScrollViewLayout::new(
            [0.0, HEADER, size.width, (size.height - HEADER).max(0.0)],
            [
                size.width,
                self.markdown_offsets.last().copied().unwrap_or(0.0),
            ],
        )
    }

    fn markdown_scrollbar(&self, size: Size) -> Option<ScrollbarLayout> {
        self.markdown_view(size)
            .vertical_scrollbar([0.0, self.first as f32], 12.0, 18.0)
    }

    fn markdown_toc(&self, content: Rect) -> Option<Rect> {
        if self.headings.is_empty() {
            return None;
        }
        let article_width = (content.size.width - 48.0).clamp(1.0, 780.0);
        let article_left = content.origin.x + (content.size.width - article_width) / 2.0;
        let width = article_left - content.origin.x - 32.0;
        (width >= TOC_MIN_WIDTH).then(|| {
            Rect::new(
                content.origin.x + 16.0,
                content.origin.y + 16.0,
                width,
                (content.size.height - 32.0).max(0.0),
            )
        })
    }

    fn active_heading(&self) -> Option<usize> {
        let row = self
            .markdown_offsets
            .partition_point(|offset| *offset <= self.first as f32)
            .saturating_sub(1);
        self.headings.iter().rposition(|heading| heading.row <= row)
    }

    pub fn scroll(&mut self, lines: isize, height: f32) {
        if self.tree.is_none() {
            let size = Size::new(0.0, height);
            self.first = self.markdown_view(size).scroll_by(
                [0.0, self.first as f32],
                [0.0, lines.saturating_mul(24) as f32],
            )[1]
            .round() as usize;
        } else {
            self.first = self.list(height).scroll(self.first, lines);
        }
    }

    fn track(size: Size) -> Rect {
        Rect::new(
            size.width - 12.0,
            HEADER,
            12.0,
            (size.height - HEADER).max(0.0),
        )
    }

    fn close_button(size: Size) -> Rect {
        let width = (size.width - 24.0).clamp(0.0, 84.0);
        Rect::new(size.width - width - 12.0, 12.0, width, 28.0)
    }

    pub fn close_hit(point: Point, size: Size) -> bool {
        Self::close_button(size).contains(point)
    }

    pub fn press(&mut self, point: Point, size: Size) {
        let content = Rect::new(0.0, HEADER, size.width, (size.height - HEADER).max(0.0));
        if self.tree.is_none()
            && let Some(toc) = self.markdown_toc(content)
            && toc.contains(point)
        {
            let rows_top = toc.origin.y + TOC_ROW_HEIGHT;
            if point.y < rows_top {
                return;
            }
            let visible = ListViewport::new(
                self.headings.len(),
                (toc.size.height - TOC_ROW_HEIGHT).max(0.0),
                TOC_ROW_HEIGHT,
            )
            .visible(self.toc_first);
            let offset = ((point.y - rows_top) / TOC_ROW_HEIGHT).floor() as usize;
            if offset < visible.len() {
                let heading = &self.headings[visible.start + offset];
                if let Some(y) = self.markdown_offsets.get(heading.row) {
                    self.first = y.round() as usize;
                }
            }
            return;
        }
        let track = Self::track(size);
        if track.contains(point) {
            if self.tree.is_none() {
                if let Some(bar) = self.markdown_scrollbar(size) {
                    let offset = point.y - bar.thumb[1];
                    let anchor = if (0.0..bar.thumb[3]).contains(&offset) {
                        offset
                    } else {
                        self.first = bar.offset_at(point.y, bar.thumb[3] / 2.0).round() as usize;
                        bar.thumb[3] / 2.0
                    };
                    self.drag_offset = Some(anchor);
                }
            } else if let Some(bar) = self
                .list(size.height)
                .scrollbar(self.first, track.size.height)
            {
                let y = point.y - track.origin.y;
                let offset = y - bar.thumb_top;
                let anchor = if (0.0..bar.thumb_height).contains(&offset) {
                    offset
                } else {
                    self.first = bar.first_at(y - bar.thumb_height / 2.0);
                    bar.thumb_height / 2.0
                };
                self.drag_offset = Some(anchor);
            }
        } else if point.y >= HEADER && point.x < track.origin.x {
            let visible = self.list(size.height).visible(self.first);
            let offset = ((point.y - HEADER) / ROW_HEIGHT).floor() as usize;
            if offset < visible.len()
                && let Some(tree) = &mut self.tree
            {
                let row = tree.visible()[visible.start + offset];
                tree.toggle(row);
                self.scroll(0, size.height);
            }
        }
    }

    pub fn drag(&mut self, point: Point, size: Size) {
        if let Some(offset) = self.drag_offset {
            if self.tree.is_none() {
                if let Some(bar) = self.markdown_scrollbar(size) {
                    self.first = bar.offset_at(point.y, offset).round() as usize;
                }
            } else if let Some(bar) = self
                .list(size.height)
                .scrollbar(self.first, Self::track(size).size.height)
            {
                self.first = bar.first_at(point.y - HEADER - offset);
            }
        }
    }

    pub fn release(&mut self) {
        self.drag_offset = None;
    }

    pub fn draw(
        &mut self,
        scene: &mut FrameScene,
        renderer: &mut Renderer,
        viewport: Rect,
        theme: &Palette,
    ) {
        scene.push_quad(viewport, theme.window.editor_background, viewport);
        let header = Rect::new(
            viewport.origin.x,
            viewport.origin.y,
            viewport.size.width,
            HEADER,
        );
        scene.push_quad(header, theme.window.panel_background, viewport);
        let style = TextStyle {
            clip: viewport,
            color: theme.window.text_strong,
            font_size: 16.0,
            line_height: ROW_HEIGHT,
            family: TextFamily::SansSerif,
        };
        let mut close = Self::close_button(viewport.size);
        close.origin.x += viewport.origin.x;
        close.origin.y += viewport.origin.y;
        scene.push_rounded_quad(close, theme.window.widget_background, header, 4.0);
        scene.push_quad(
            Rect::new(close.origin.x, close.origin.y, close.size.width, 1.0),
            theme.window.widget_border,
            header,
        );
        let label = "返回源码";
        let measured = renderer.measure_text(label, 12.0, TextFamily::SansSerif);
        let button = crate::button_ui::layout(
            close,
            [measured.width, 18.0],
            None,
            [10.0, 5.0],
            0.0,
            ButtonAlignment::Center,
        );
        scene.push_text(
            label,
            crate::button_ui::rect(button.label_bounds()),
            TextStyle {
                clip: close,
                color: theme.window.text_primary,
                font_size: 12.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        let title = Rect::new(
            viewport.origin.x + 24.0,
            viewport.origin.y + 12.0,
            (close.origin.x - viewport.origin.x - 36.0).max(1.0),
            ROW_HEIGHT,
        );
        scene.push_text(
            &self.title,
            title,
            TextStyle {
                clip: title,
                ..style
            },
        );
        let content = Rect::new(
            viewport.origin.x,
            header.max_y(),
            viewport.size.width,
            (viewport.size.height - HEADER).max(0.0),
        );
        if self.tree.is_none() {
            self.draw_markdown(scene, content, theme);
        } else {
            let list = self.list(viewport.size.height);
            for (index, visible_index) in list.visible(self.first).enumerate() {
                let row_index = self
                    .tree
                    .as_ref()
                    .map_or(visible_index, |tree| tree.visible()[visible_index]);
                let row = &self.rows[row_index];
                let mut x = indent_x(viewport.origin.x + 24.0, row.indent.min(16), 20.0);
                let y = content.origin.y + index as f32 * ROW_HEIGHT;
                if let Some(tree) = &self.tree {
                    if let Some(expanded) = tree.expanded(row_index) {
                        crate::icons::draw(
                            scene,
                            content,
                            Rect::new(x, y, 16.0, ROW_HEIGHT),
                            if expanded {
                                crate::icons::Icon::ChevronDown
                            } else {
                                crate::icons::Icon::ChevronRight
                            },
                            style.color,
                        );
                    }
                    x += 16.0;
                }
                scene.push_text(
                    &row.text,
                    Rect::new(x, y, (viewport.max_x() - x - 24.0).max(1.0), ROW_HEIGHT),
                    TextStyle {
                        font_size: row.size,
                        family: if row.monospace {
                            TextFamily::Monospace
                        } else {
                            TextFamily::SansSerif
                        },
                        ..style
                    },
                );
            }
        }
        let mut track = Self::track(viewport.size);
        track.origin.x += viewport.origin.x;
        track.origin.y += viewport.origin.y;
        if self.tree.is_none() {
            if let Some(bar) = self.markdown_scrollbar(viewport.size) {
                scene.push_quad(track, theme.window.panel_background, viewport);
                scene.push_quad(
                    Rect::new(
                        bar.thumb[0] + viewport.origin.x + 2.0,
                        bar.thumb[1] + viewport.origin.y,
                        (bar.thumb[2] - 4.0).max(1.0),
                        bar.thumb[3],
                    ),
                    theme.window.minimap_slider,
                    track,
                );
            }
        } else if let Some(bar) = self
            .list(viewport.size.height)
            .scrollbar(self.first, track.size.height)
        {
            scene.push_quad(track, theme.window.panel_background, viewport);
            scene.push_quad(
                Rect::new(
                    track.origin.x + 2.0,
                    track.origin.y + bar.thumb_top,
                    8.0,
                    bar.thumb_height,
                ),
                theme.window.minimap_slider,
                track,
            );
        }
    }

    fn draw_markdown(&mut self, scene: &mut FrameScene, content: Rect, theme: &Palette) {
        let width = (content.size.width - 48.0).clamp(1.0, 780.0);
        let left = content.origin.x + (content.size.width - width) / 2.0;
        let style_of = |row: &Row| TextStyle {
            clip: content,
            color: if row.size > 16.0 {
                theme.window.text_strong
            } else {
                theme.window.editor_foreground
            },
            font_size: row.size,
            line_height: row.size + 7.0,
            family: if row.monospace {
                TextFamily::Monospace
            } else {
                TextFamily::SansSerif
            },
        };
        if self.markdown_offsets.is_empty() || self.markdown_width != width {
            self.markdown_width = width;
            self.markdown_offsets.clear();
            self.markdown_offsets.push(16.0);
            for row in &self.rows {
                let style = style_of(row);
                let available = (width - row.indent.min(12) as f32 * 16.0).max(1.0);
                let height = if let Some((cells, _)) = &row.table {
                    let cell_width = (available / cells.len().max(1) as f32 - 16.0).max(1.0);
                    cells
                        .iter()
                        .map(|text| estimated_text_height(text, cell_width, style))
                        .fold(style.line_height, f32::max)
                        + 12.0
                } else {
                    let padding = if row.monospace { 16.0 } else { 0.0 };
                    estimated_text_height(&row.text, (available - padding).max(1.0), style)
                        .max(style.line_height)
                        + if row.monospace { 4.0 } else { 12.0 }
                };
                self.markdown_offsets
                    .push(self.markdown_offsets.last().unwrap() + height);
            }
        }
        self.first = self
            .markdown_view(Size::new(content.size.width, content.size.height + HEADER))
            .clamp_offset([0.0, self.first as f32])[1]
            .round() as usize;
        if let Some(toc) = self.markdown_toc(content) {
            let list = ListViewport::new(self.headings.len(), toc.size.height, TOC_ROW_HEIGHT);
            let active = self.active_heading();
            if let Some(active) = active {
                self.toc_first = list.reveal(self.toc_first, active);
            }
            scene.push_text(
                "目录",
                Rect::new(toc.origin.x, toc.origin.y, toc.size.width, TOC_ROW_HEIGHT),
                TextStyle {
                    clip: toc,
                    color: theme.window.text_strong,
                    font_size: 14.0,
                    line_height: TOC_ROW_HEIGHT,
                    family: TextFamily::SansSerif,
                },
            );
            let rows = Rect::new(
                toc.origin.x,
                toc.origin.y + TOC_ROW_HEIGHT,
                toc.size.width,
                (toc.size.height - TOC_ROW_HEIGHT).max(0.0),
            );
            let list = ListViewport::new(self.headings.len(), rows.size.height, TOC_ROW_HEIGHT);
            if let Some(active) = active {
                self.toc_first = list.reveal(self.toc_first, active);
            }
            for (slot, index) in list.visible(self.toc_first).enumerate() {
                let heading = &self.headings[index];
                let row = Rect::new(
                    rows.origin.x,
                    rows.origin.y + slot as f32 * TOC_ROW_HEIGHT,
                    rows.size.width,
                    TOC_ROW_HEIGHT,
                );
                if Some(index) == active {
                    scene.push_rounded_quad(row, theme.window.widget_background, toc, 3.0);
                }
                let indent = heading.level.saturating_sub(1).min(5) as f32 * 12.0;
                scene.push_text(
                    &heading.title,
                    Rect::new(
                        row.origin.x + 8.0 + indent,
                        row.origin.y,
                        (row.size.width - 16.0 - indent).max(1.0),
                        row.size.height,
                    ),
                    TextStyle {
                        clip: row,
                        color: if Some(index) == active {
                            theme.window.text_strong
                        } else {
                            theme.window.text_muted
                        },
                        font_size: 13.0,
                        line_height: TOC_ROW_HEIGHT,
                        family: TextFamily::SansSerif,
                    },
                );
            }
        }
        let scroll = self.first as f32;
        let start = self
            .markdown_offsets
            .partition_point(|y| *y <= scroll)
            .saturating_sub(1);
        for (index, row) in self.rows.iter().enumerate().skip(start) {
            let y = content.origin.y + self.markdown_offsets[index] - scroll;
            if y >= content.max_y() {
                break;
            }
            let height = self.markdown_offsets[index + 1] - self.markdown_offsets[index];
            let indent = row.indent.min(12) as f32 * 16.0;
            let x = left + indent;
            let available = (width - indent).max(1.0);
            let style = style_of(row);
            if let Some((cells, header)) = &row.table {
                let cell_width = available / cells.len().max(1) as f32;
                if *header {
                    scene.push_quad(
                        Rect::new(x, y, available, height),
                        theme.window.panel_background,
                        content,
                    );
                }
                for (column, cell) in cells.iter().enumerate() {
                    let cell_x = x + column as f32 * cell_width;
                    scene.push_quad(
                        Rect::new(cell_x, y, 1.0, height),
                        theme.window.panel_border,
                        content,
                    );
                    scene.push_text(
                        cell,
                        Rect::new(
                            cell_x + 8.0,
                            y + 6.0,
                            (cell_width - 16.0).max(1.0),
                            height - 12.0,
                        ),
                        style,
                    );
                }
                scene.push_quad(
                    Rect::new(x, y + height - 1.0, available, 1.0),
                    theme.window.panel_border,
                    content,
                );
                scene.push_quad(
                    Rect::new(x + available - 1.0, y, 1.0, height),
                    theme.window.panel_border,
                    content,
                );
            } else {
                let padding = if row.monospace { 8.0 } else { 0.0 };
                if row.monospace {
                    scene.push_quad(
                        Rect::new(x, y, available, height),
                        theme.window.panel_background,
                        content,
                    );
                }
                scene.push_text(
                    &row.text,
                    Rect::new(
                        x + padding,
                        y + if row.monospace { 2.0 } else { 0.0 },
                        (available - 2.0 * padding).max(1.0),
                        height,
                    ),
                    style,
                );
            }
        }
    }
}

/// Estimates wrapped height without shaping the entire document. Exact shaping
/// remains limited to the visible glyph runs added to the scene, keeping the
/// first preview frame responsive even for large Markdown files.
fn estimated_text_height(text: &str, width: f32, style: TextStyle) -> f32 {
    let ems = text
        .chars()
        .map(|character| if character.is_ascii() { 0.56 } else { 1.0 })
        .sum::<f32>();
    let line_ems = (width / style.font_size.max(1.0)).max(1.0);
    (ems / line_ems).ceil().max(1.0) * style.line_height
}

fn push_rows(rows: &mut Vec<Row>, text: &str, indent: usize, size: f32, monospace: bool) {
    for line in text.split('\n') {
        rows.push(Row {
            text: line.to_owned(),
            indent,
            size,
            monospace,
            table: None,
        });
    }
}

fn yaml_text(value: &Value) -> String {
    match value {
        Value::String(text) => format!("{text:?}"),
        _ => serde_yaml::to_string(value)
            .unwrap_or_default()
            .trim()
            .to_owned(),
    }
}

fn tree(value: &Value, label: &str, indent: usize, rows: &mut Vec<Row>) {
    let summary = match value {
        Value::Mapping(items) => format!("{{ {} }}", items.len()),
        Value::Sequence(items) => format!("[ {} ]", items.len()),
        Value::Tagged(tagged) => {
            tree(
                &tagged.value,
                &format!("{label} {}", tagged.tag),
                indent,
                rows,
            );
            return;
        }
        value => yaml_text(value),
    };
    push_rows(rows, &format!("{label}  {summary}"), indent, 15.0, true);
    match value {
        Value::Mapping(items) => {
            for (key, child) in items {
                tree(child, &yaml_text(key), indent + 1, rows);
            }
        }
        Value::Sequence(items) => {
            for (index, child) in items.iter().enumerate() {
                tree(child, &format!("[{index}]"), indent + 1, rows);
            }
        }
        _ => {}
    }
}

fn markdown(source: &str, rows: &mut Vec<Row>, headings: &mut Vec<Heading>) {
    let mut text = String::new();
    let mut size = 16.0;
    let mut monospace = false;
    let mut indent: usize = 0;
    let mut cells = Vec::new();
    let mut table_header = false;
    let mut heading_level = None;
    for event in Parser::new_ext(
        source,
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES,
    ) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                let level = level as u8;
                size = 30.0 - 2.0 * level as f32;
                heading_level = Some(level);
            }
            Event::Start(Tag::CodeBlock(_)) => monospace = true,
            Event::Start(Tag::TableHead) => table_header = true,
            Event::End(TagEnd::TableCell) => cells.push(std::mem::take(&mut text)),
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                if !cells.is_empty() {
                    rows.push(Row {
                        text: String::new(),
                        indent,
                        size: 14.0,
                        monospace: false,
                        table: Some((std::mem::take(&mut cells), table_header)),
                    });
                }
                table_header = false;
            }
            Event::Start(Tag::List(_) | Tag::BlockQuote(_)) => indent += 1,
            Event::End(TagEnd::List(_) | TagEnd::BlockQuote(_)) => {
                indent = indent.saturating_sub(1)
            }
            Event::Start(Tag::Item) => text.push_str("• "),
            Event::Text(value) | Event::Code(value) => text.push_str(&value),
            Event::SoftBreak => text.push(' '),
            Event::HardBreak => text.push('\n'),
            Event::TaskListMarker(checked) => text.push_str(if checked { "☑ " } else { "☐ " }),
            Event::End(TagEnd::Heading(_)) => {
                if !text.is_empty() {
                    let title = text.trim_end().to_owned();
                    let row = rows.len();
                    push_rows(rows, &title, indent, size, false);
                    headings.push(Heading {
                        title,
                        level: heading_level.unwrap_or(1),
                        row,
                    });
                    text.clear();
                }
                heading_level = None;
                size = 16.0;
            }
            Event::End(TagEnd::Paragraph | TagEnd::CodeBlock | TagEnd::Item) => {
                if !text.is_empty() {
                    push_rows(rows, text.trim_end(), indent, size, monospace);
                    text.clear();
                }
                size = 16.0;
                monospace = false;
            }
            Event::Rule => push_rows(rows, "────────────", indent, size, false),
            _ => {}
        }
    }
    if !text.is_empty() {
        push_rows(rows, text.trim_end(), indent, size, monospace);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mobius_ui::MonospaceMeasurer;

    #[test]
    fn the_preview_has_a_kind_of_file_it_shows_and_others_it_does_not() {
        for path in ["a.md", "b.markdown", "c.json", "d.yaml", "e.YML"] {
            assert!(supports(Path::new(path)), "{path} can be previewed");
        }
        for path in ["a.txt", "b.rs", "c.png", "no_extension"] {
            assert!(!supports(Path::new(path)), "{path} cannot be previewed");
        }
        assert!(Preview::open(Path::new("notes.txt"), || "text".to_owned()).is_none());
    }

    #[test]
    fn the_switch_sits_at_the_right_end_of_the_row_and_takes_room_from_the_path() {
        let row = Rect::new(280.0, 34.0, 700.0, 24.0);
        let switch = toggle_rect(row);
        assert_eq!(switch.size.width, TOGGLE_WIDTH);
        assert_eq!(switch.max_x(), row.max_x() - TOGGLE_MARGIN);
        assert!(switch.origin.x > row.origin.x);
        assert_eq!(
            switch.origin.y + switch.size.height / 2.0,
            row.origin.y + row.size.height / 2.0
        );
        assert!(switch.max_x() - switch.origin.x <= TOGGLE_ROOM);

        // A row that is too narrow for the switch still holds it inside of
        // itself.
        let narrow = Rect::new(0.0, 0.0, 20.0, 24.0);
        let switch = toggle_rect(narrow);
        assert!(switch.origin.x >= narrow.origin.x);
        assert!(switch.max_x() <= narrow.max_x() + 0.01);
    }

    #[test]
    fn the_switch_draws_both_views_and_marks_the_selected_one() {
        let window = crate::theme::Window::from_colors(&std::collections::BTreeMap::new());
        let theme = Palette {
            text: crate::theme::Text::from_colors(&std::collections::HashMap::new(), &window),
            window,
        };
        let mut scene = FrameScene::default();
        let viewport = Rect::new(0.0, 0.0, 1280.0, 800.0);
        let switch = toggle_rect(Rect::new(280.0, 34.0, 700.0, 24.0));
        draw_toggle(
            &mut scene,
            viewport,
            switch,
            "源码",
            "预览",
            false,
            None,
            &mut MonospaceMeasurer::new(8.0),
            &theme,
        );
        // A quiet shared ground plus the selected tab's accent underline.
        assert_eq!(scene.quads.len(), 2);
        assert_eq!(scene.glyph_runs.len(), 2);
        assert_eq!(scene.quads[0].color, theme.window.editor_background);
        assert_eq!(scene.quads[1].color, theme.window.focus_border);
        let mut on = FrameScene::default();
        draw_toggle(
            &mut on,
            viewport,
            switch,
            "源码",
            "预览",
            true,
            Some(Point {
                x: switch.max_x() - 4.0,
                y: switch.origin.y + 4.0,
            }),
            &mut MonospaceMeasurer::new(8.0),
            &theme,
        );
        assert_eq!(on.quads.len(), 3);
        assert_eq!(on.quads[2].color, theme.window.focus_border);
        assert!(on.quads[2].bounds.origin.x > scene.quads[1].bounds.origin.x);
        assert_eq!(
            toggle_choice(
                switch,
                Point {
                    x: switch.origin.x + 4.0,
                    y: switch.origin.y + 4.0,
                }
            ),
            Some(false)
        );
        assert_eq!(
            toggle_choice(
                switch,
                Point {
                    x: switch.max_x() - 4.0,
                    y: switch.origin.y + 4.0,
                }
            ),
            Some(true)
        );
    }

    #[test]
    fn markdown_height_estimation_is_bounded_without_renderer_shaping() {
        let style = TextStyle {
            clip: Rect::new(0.0, 0.0, 400.0, 400.0),
            color: mobius_render::Color::default(),
            font_size: 16.0,
            line_height: 23.0,
            family: TextFamily::SansSerif,
        };
        assert_eq!(estimated_text_height("short", 400.0, style), 23.0);
        assert!(estimated_text_height(&"长".repeat(100), 160.0, style) >= 230.0);
    }

    #[test]
    fn clicking_a_data_branch_hides_and_restores_its_children() {
        let mut preview = Preview::open(Path::new("data.json"), || {
            r#"{"items":[42],"other":true}"#.to_owned()
        })
        .unwrap();
        let size = Size::new(640.0, 400.0);
        let point = Point {
            x: 50.0,
            y: HEADER + ROW_HEIGHT + 2.0,
        };
        preview.press(point, size);
        assert_eq!(preview.tree.as_ref().unwrap().visible(), &[0, 1, 3]);
        preview.press(point, size);
        assert_eq!(preview.tree.as_ref().unwrap().visible(), &[0, 1, 2, 3]);
    }

    #[test]
    fn markdown_tables_keep_cells_separate_from_text() {
        let preview = Preview::open(Path::new("README.md"), || {
            "| 模块 | 功能 |\n| --- | --- |\n| Search | Find **text** |\n\n```text\nexample\n```"
                .to_owned()
        })
        .unwrap();
        assert_eq!(
            preview.rows[0].table,
            Some((vec!["模块".into(), "功能".into()], true))
        );
        assert_eq!(
            preview.rows[1].table,
            Some((vec!["Search".into(), "Find text".into()], false))
        );
        assert!(preview.rows[2].monospace);
    }

    #[test]
    fn markdown_preview_uses_pixel_scrolling_and_a_draggable_scrollbar() {
        let mut preview = Preview::open(Path::new("README.md"), || "text".to_owned()).unwrap();
        preview.markdown_offsets = vec![0.0, 1_000.0];
        let size = Size::new(300.0, 256.0);

        preview.scroll(5, size.height);
        assert_eq!(preview.first, 120);
        preview.scroll(isize::MAX, size.height);
        assert_eq!(preview.first, 800);

        preview.first = 0;
        preview.press(Point { x: 295.0, y: 200.0 }, size);
        assert!(preview.first > 0);
        assert!(preview.drag_offset.is_some());
        preview.drag(
            Point {
                x: 295.0,
                y: HEADER,
            },
            size,
        );
        assert_eq!(preview.first, 0);
        preview.release();
        assert!(preview.drag_offset.is_none());
    }

    #[test]
    fn markdown_headings_form_a_nested_clickable_toc() {
        let mut preview = Preview::open(Path::new("README.md"), || {
            "# First\n\nText\n\n## Child\n\nMore".to_owned()
        })
        .unwrap();
        assert_eq!(
            preview.headings,
            vec![
                Heading {
                    title: "First".to_owned(),
                    level: 1,
                    row: 0,
                },
                Heading {
                    title: "Child".to_owned(),
                    level: 2,
                    row: 2,
                },
            ]
        );

        preview.markdown_offsets = vec![0.0, 100.0, 200.0, 300.0, 400.0];
        let size = Size::new(1_400.0, 800.0);
        let toc = preview
            .markdown_toc(Rect::new(0.0, HEADER, size.width, size.height - HEADER))
            .expect("a wide preview has a table of contents");
        preview.press(
            Point {
                x: toc.origin.x + 8.0,
                y: toc.origin.y + TOC_ROW_HEIGHT * 2.0 + 4.0,
            },
            size,
        );
        assert_eq!(preview.first, 200);
    }

    #[test]
    fn markdown_toc_hides_when_there_is_not_room_beside_the_article() {
        let preview = Preview::open(Path::new("README.md"), || "# Heading".to_owned()).unwrap();
        assert!(
            preview
                .markdown_toc(Rect::new(0.0, HEADER, 800.0, 600.0))
                .is_none()
        );
    }

    #[test]
    fn native_preview_parses_nested_values_and_markdown_blocks() {
        let examples = [
            ("data.json", r#"{"items":[42]}"#, "[0]  42"),
            ("data.yml", "items:\n  - 42\n", "[0]  42"),
            ("README.md", "# Heading\n\nA **paragraph**.", "A paragraph."),
        ];
        for (path, source, expected) in examples {
            let preview = Preview::open(Path::new(path), || source.to_owned()).unwrap();
            assert!(preview.rows.iter().any(|row| row.text == expected));
        }
        let invalid = Preview::open(Path::new("data.json"), || "{".to_owned()).unwrap();
        assert!(invalid.rows[0].text.starts_with("解析失败"));
    }

    #[test]
    fn background_preview_is_versioned_and_installed_after_it_wakes_the_ui() {
        let (allow_send, allow_receive) = mpsc::channel();
        let (wake_send, wake_receive) = mpsc::channel();
        let path = Path::new("notes.md");
        let mut preview = Preview::start(
            path,
            7,
            move || {
                allow_receive.recv().unwrap();
                "# Ready".to_owned()
            },
            move || {
                wake_send.send(()).unwrap();
            },
        )
        .unwrap();

        assert!(preview.belongs_to(path, 7));
        assert!(!preview.belongs_to(path, 8));
        assert_eq!(preview.rows[0].text, "正在生成预览…");
        assert!(!preview.poll());

        allow_send.send(()).unwrap();
        wake_receive
            .recv_timeout(std::time::Duration::from_secs(1))
            .unwrap();
        assert!(preview.poll());
        assert_eq!(preview.rows[0].text, "Ready");
        assert!(!preview.poll());
    }
}
