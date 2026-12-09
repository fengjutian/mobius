//! The welcome page shown when the editor starts without a file.

use std::path::{Path, PathBuf};

use mobius_render::{Color, FrameScene, Point, Rect, TextFamily, TextStyle};
use mobius_ui::TextMeasurer;

use crate::icons::{self, Icon};

const MAX_RECENT: usize = 5;
const ROW_HEIGHT: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    NewFile,
    OpenFolder,
    OpenRecent(usize),
    None,
}

#[derive(Clone, Copy)]
struct Layout {
    new_file: Rect,
    open_folder: Rect,
    recent: Rect,
}

fn layout(body: Rect) -> Layout {
    let width = body.size.width.min(920.0);
    let left = body.origin.x + (body.size.width - width) / 2.0;
    let top = body.origin.y + (body.size.height * 0.14).clamp(42.0, 110.0);
    Layout {
        new_file: Rect::new(left, top + 92.0, 220.0, ROW_HEIGHT),
        open_folder: Rect::new(left, top + 126.0, 220.0, ROW_HEIGHT),
        recent: Rect::new(left, top + 210.0, width.min(620.0), ROW_HEIGHT),
    }
}

pub fn hit(body: Rect, point: Point, recent_count: usize) -> Action {
    let layout = layout(body);
    if layout.new_file.contains(point) {
        return Action::NewFile;
    }
    if layout.open_folder.contains(point) {
        return Action::OpenFolder;
    }
    for index in 0..recent_count.min(MAX_RECENT) {
        let row = Rect::new(
            layout.recent.origin.x,
            layout.recent.origin.y + index as f32 * ROW_HEIGHT,
            layout.recent.size.width,
            ROW_HEIGHT,
        );
        if row.contains(point) {
            return Action::OpenRecent(index);
        }
    }
    Action::None
}

pub fn draw(
    scene: &mut FrameScene,
    viewport: Rect,
    body: Rect,
    recent: &[PathBuf],
    measurer: &mut dyn TextMeasurer,
    theme: &crate::theme::Palette,
    translator: &crate::i18n::Translator,
) {
    scene.push_quad(body, theme.window.editor_background, viewport);
    let layout = layout(body);
    let top = layout.new_file.origin.y - 92.0;
    text(
        scene,
        viewport,
        Rect::new(layout.new_file.origin.x, top, 700.0, 46.0),
        crate::WINDOW_TITLE,
        30.0,
        theme.window.editor_foreground,
        measurer,
    );
    text(
        scene,
        viewport,
        Rect::new(layout.new_file.origin.x, top + 48.0, 700.0, 28.0),
        translator.t("welcome.start"),
        18.0,
        theme.window.editor_foreground,
        measurer,
    );
    for (row, icon, label) in [
        (layout.new_file, Icon::NewFile, "welcome.new_file"),
        (layout.open_folder, Icon::FolderOpened, "panel.explorer.open_folder"),
    ] {
        icons::draw(
            scene,
            viewport,
            Rect::new(row.origin.x, row.origin.y + 3.0, 16.0, 16.0),
            icon,
            theme.window.focus_border,
        );
        link(
            scene,
            viewport,
            Rect::new(row.origin.x + 24.0, row.origin.y, row.size.width - 24.0, row.size.height),
            translator.t(label),
            measurer,
            theme,
        );
    }
    text(
        scene,
        viewport,
        Rect::new(
            layout.recent.origin.x,
            layout.recent.origin.y - 42.0,
            500.0,
            28.0,
        ),
        translator.t("panel.explorer.recent"),
        18.0,
        theme.window.editor_foreground,
        measurer,
    );
    if recent.is_empty() {
        text(
            scene,
            viewport,
            layout.recent,
            translator.t("welcome.recent_empty"),
            13.0,
            theme.window.side_bar_detail_foreground,
            measurer,
        );
    } else {
        for (index, path) in recent.iter().take(MAX_RECENT).enumerate() {
            let row = Rect::new(
                layout.recent.origin.x,
                layout.recent.origin.y + index as f32 * ROW_HEIGHT,
                layout.recent.size.width,
                ROW_HEIGHT,
            );
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("项目");
            link(
                scene,
                viewport,
                row,
                &format!("{name}    {}", compact_path(path)),
                measurer,
                theme,
            );
        }
    }
    text(
        scene,
        viewport,
        Rect::new(
            layout.recent.origin.x,
            body.max_y() - 58.0,
            layout.recent.size.width,
            24.0,
        ),
        translator.t("welcome.shortcuts"),
        12.0,
        theme.window.side_bar_detail_foreground,
        measurer,
    );
}

fn compact_path(path: &Path) -> String {
    path.parent()
        .map(|parent| parent.display().to_string())
        .unwrap_or_default()
}

fn link(
    scene: &mut FrameScene,
    viewport: Rect,
    rect: Rect,
    value: &str,
    measurer: &mut dyn TextMeasurer,
    theme: &crate::theme::Palette,
) {
    text(
        scene,
        viewport,
        rect,
        value,
        14.0,
        theme.window.focus_border,
        measurer,
    );
}

fn text(
    scene: &mut FrameScene,
    viewport: Rect,
    rect: Rect,
    value: &str,
    size: f32,
    color: Color,
    measurer: &mut dyn TextMeasurer,
) {
    let width = measurer.measure(value, size).width.min(rect.size.width);
    scene.push_text(
        value.to_owned(),
        Rect::new(rect.origin.x, rect.origin.y, width + 2.0, rect.size.height),
        TextStyle {
            clip: viewport,
            color,
            font_size: size,
            line_height: rect.size.height.min(size + 8.0),
            family: TextFamily::SansSerif,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_actions_use_the_workbench_icon_font() {
        let body = Rect::new(0.0, 0.0, 1000.0, 700.0);
        let mut scene = FrameScene::default();
        let mut measurer = mobius_ui::MonospaceMeasurer::new(8.0);
        let themes = crate::theme::builtin::registry();
        draw(
            &mut scene, body, body, &[], &mut measurer, &themes.default_theme().palette,
            &crate::i18n::Translator::new(crate::i18n::Locale::EnUs),
        );
        let icons: Vec<_> = scene.glyph_runs.iter()
            .filter(|run| run.family == TextFamily::Icon)
            .map(|run| run.text.as_str())
            .collect();
        assert_eq!(icons, [Icon::NewFile.codepoint().to_string(), Icon::FolderOpened.codepoint().to_string()]);
    }

    #[test]
    fn actions_and_recent_rows_are_hit_tested() {
        let body = Rect::new(0.0, 0.0, 1000.0, 700.0);
        let places = layout(body);
        assert_eq!(
            hit(
                body,
                Point {
                    x: places.new_file.origin.x + 5.0,
                    y: places.new_file.origin.y + 5.0
                },
                2
            ),
            Action::NewFile
        );
        assert_eq!(
            hit(
                body,
                Point {
                    x: places.open_folder.origin.x + 5.0,
                    y: places.open_folder.origin.y + 5.0
                },
                2
            ),
            Action::OpenFolder
        );
        assert_eq!(
            hit(
                body,
                Point {
                    x: places.recent.origin.x + 5.0,
                    y: places.recent.origin.y + ROW_HEIGHT + 5.0
                },
                2
            ),
            Action::OpenRecent(1)
        );
    }
}
