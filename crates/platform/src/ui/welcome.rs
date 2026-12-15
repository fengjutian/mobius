//! The welcome page shown when the editor starts without a file.

use crate::icons::{self, Icon};
use mobius_render::{Color, FrameScene, Point, Rect, TextFamily, TextStyle};
use mobius_ui::{TextMeasurer, button::ButtonAlignment};
use std::path::{Path, PathBuf};

const MAX_RECENT: usize = 5;
const ROW_HEIGHT: f32 = 28.0;
const CONTENT_MAX_WIDTH: f32 = 1120.0;
const PAGE_GUTTER: f32 = 64.0;
const COLUMN_GAP: f32 = 72.0;
const ACTION_HEIGHT: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    NewFile,
    OpenFolder,
    OpenRecent(usize),
    None,
}

#[derive(Clone, Copy)]
struct Layout {
    content: Rect,
    feature: Rect,
    new_file: Rect,
    open_folder: Rect,
    recent: Rect,
    walkthroughs: Rect,
}

fn layout(body: Rect) -> Layout {
    let width = (body.size.width - PAGE_GUTTER * 2.0).clamp(320.0, CONTENT_MAX_WIDTH);
    let left = body.origin.x + (body.size.width - width) / 2.0;
    let top = body.origin.y + (body.size.height * 0.07).clamp(32.0, 72.0);
    let feature = Rect::new(left, top + 58.0, width, 214.0);
    let columns_top = feature.max_y() + 34.0;
    let column_width = ((width - COLUMN_GAP) / 2.0).max(120.0);
    Layout {
        content: Rect::new(left, top, width, (body.max_y() - top).max(1.0)),
        feature,
        new_file: Rect::new(left, columns_top + 38.0, column_width, ACTION_HEIGHT),
        open_folder: Rect::new(left, columns_top + 70.0, column_width, ACTION_HEIGHT),
        recent: Rect::new(left, columns_top + 150.0, column_width, ROW_HEIGHT),
        walkthroughs: Rect::new(
            left + column_width + COLUMN_GAP,
            columns_top + 38.0,
            column_width,
            58.0,
        ),
    }
}

pub fn hit(body: Rect, point: Point, recent_count: usize) -> Action {
    let layout = layout(body);
    if crate::button_ui::hit(layout.new_file, point) {
        return Action::NewFile;
    }
    if crate::button_ui::hit(layout.open_folder, point) {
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
    text(
        scene,
        viewport,
        Rect::new(
            layout.content.origin.x,
            layout.content.origin.y,
            layout.content.size.width,
            42.0,
        ),
        crate::WINDOW_TITLE,
        28.0,
        theme.window.text_strong,
        measurer,
    );
    draw_feature(scene, viewport, layout.feature, measurer, theme, translator);

    let columns_top = layout.new_file.origin.y - 38.0;
    text(
        scene,
        viewport,
        Rect::new(
            layout.new_file.origin.x,
            columns_top,
            layout.new_file.size.width,
            28.0,
        ),
        translator.t("welcome.start"),
        18.0,
        theme.window.text_strong,
        measurer,
    );
    draw_action(
        scene,
        viewport,
        layout.new_file,
        Icon::NewFile,
        translator.t("welcome.new_file"),
        measurer,
        theme,
    );
    draw_action(
        scene,
        viewport,
        layout.open_folder,
        Icon::FolderOpened,
        translator.t("panel.explorer.open_folder"),
        measurer,
        theme,
    );
    text(
        scene,
        viewport,
        Rect::new(
            layout.recent.origin.x,
            layout.recent.origin.y - 40.0,
            layout.recent.size.width,
            28.0,
        ),
        translator.t("panel.explorer.recent"),
        18.0,
        theme.window.text_strong,
        measurer,
    );
    draw_recent(
        scene,
        viewport,
        layout.recent,
        recent,
        measurer,
        theme,
        translator,
    );
    draw_walkthroughs(
        scene,
        viewport,
        layout.walkthroughs,
        measurer,
        theme,
        translator,
    );
    text(
        scene,
        viewport,
        Rect::new(
            layout.content.origin.x,
            body.max_y() - 44.0,
            layout.content.size.width,
            22.0,
        ),
        translator.t("welcome.shortcuts"),
        12.0,
        theme.window.side_bar_detail_foreground,
        measurer,
    );
}

fn draw_feature(
    scene: &mut FrameScene,
    viewport: Rect,
    rect: Rect,
    measurer: &mut dyn TextMeasurer,
    theme: &crate::theme::Palette,
    translator: &crate::i18n::Translator,
) {
    scene.push_quad(rect, theme.window.widget_background, viewport);
    let copy_width = rect.size.width * 0.64;
    icons::draw(
        scene,
        viewport,
        Rect::new(rect.origin.x + 30.0, rect.origin.y + 47.0, 18.0, 18.0),
        Icon::Chat,
        theme.window.focus_border,
    );
    text(
        scene,
        viewport,
        Rect::new(
            rect.origin.x + 56.0,
            rect.origin.y + 41.0,
            copy_width - 70.0,
            28.0,
        ),
        translator.t("welcome.feature_label"),
        13.0,
        theme.window.text_strong,
        measurer,
    );
    text(
        scene,
        viewport,
        Rect::new(
            rect.origin.x + 30.0,
            rect.origin.y + 80.0,
            copy_width - 44.0,
            34.0,
        ),
        translator.t("welcome.feature_title"),
        19.0,
        theme.window.text_strong,
        measurer,
    );
    text(
        scene,
        viewport,
        Rect::new(
            rect.origin.x + 30.0,
            rect.origin.y + 116.0,
            copy_width - 44.0,
            52.0,
        ),
        translator.t("welcome.feature_description"),
        13.0,
        theme.window.editor_foreground,
        measurer,
    );
    let picture = Rect::new(
        rect.origin.x + rect.size.width * 0.68,
        rect.origin.y + 28.0,
        rect.size.width * 0.27,
        rect.size.height - 56.0,
    );
    scene.push_quad(picture, theme.window.list_hover_background, rect);
    for (index, fraction) in [0.72, 0.54, 0.82, 0.61].into_iter().enumerate() {
        scene.push_quad(
            Rect::new(
                picture.origin.x + 18.0,
                picture.origin.y + 22.0 + index as f32 * 28.0,
                (picture.size.width - 36.0) * fraction,
                5.0,
            ),
            if index == 0 {
                theme.window.focus_border
            } else {
                theme.window.text_dim
            },
            picture,
        );
    }
}

fn draw_action(
    scene: &mut FrameScene,
    viewport: Rect,
    row: Rect,
    icon: Icon,
    label: &str,
    measurer: &mut dyn TextMeasurer,
    theme: &crate::theme::Palette,
) {
    let measured = measurer.measure(label, 13.0);
    let button = crate::button_ui::layout(
        row,
        [measured.width, 26.0],
        Some([18.0, 18.0]),
        [2.0, 2.0],
        10.0,
        ButtonAlignment::Start,
    );
    icons::draw(
        scene,
        viewport,
        crate::button_ui::rect(button.icon_bounds().expect("the action has an icon")),
        icon,
        theme.window.focus_border,
    );
    link(
        scene,
        viewport,
        crate::button_ui::rect(button.label_bounds()),
        label,
        measurer,
        theme,
    );
}

fn draw_recent(
    scene: &mut FrameScene,
    viewport: Rect,
    rect: Rect,
    recent: &[PathBuf],
    measurer: &mut dyn TextMeasurer,
    theme: &crate::theme::Palette,
    translator: &crate::i18n::Translator,
) {
    if recent.is_empty() {
        text(
            scene,
            viewport,
            rect,
            translator.t("welcome.recent_empty"),
            13.0,
            theme.window.side_bar_detail_foreground,
            measurer,
        );
        return;
    }
    for (index, path) in recent.iter().take(MAX_RECENT).enumerate() {
        let row = Rect::new(
            rect.origin.x,
            rect.origin.y + index as f32 * ROW_HEIGHT,
            rect.size.width,
            ROW_HEIGHT,
        );
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Project");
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

fn draw_walkthroughs(
    scene: &mut FrameScene,
    viewport: Rect,
    first: Rect,
    measurer: &mut dyn TextMeasurer,
    theme: &crate::theme::Palette,
    translator: &crate::i18n::Translator,
) {
    text(
        scene,
        viewport,
        Rect::new(
            first.origin.x,
            first.origin.y - 38.0,
            first.size.width,
            28.0,
        ),
        translator.t("welcome.walkthroughs"),
        18.0,
        theme.window.text_strong,
        measurer,
    );
    for (index, (title, description)) in [
        (
            "welcome.walkthrough_basics",
            "welcome.walkthrough_basics_description",
        ),
        (
            "welcome.walkthrough_agents",
            "welcome.walkthrough_agents_description",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let card = Rect::new(
            first.origin.x,
            first.origin.y + index as f32 * 72.0,
            first.size.width,
            first.size.height,
        );
        scene.push_quad(card, theme.window.widget_background, viewport);
        scene.push_quad(
            Rect::new(
                card.origin.x,
                card.max_y() - 3.0,
                card.size.width * if index == 0 { 0.62 } else { 0.28 },
                3.0,
            ),
            theme.window.focus_border,
            card,
        );
        icons::draw(
            scene,
            viewport,
            Rect::new(card.origin.x + 12.0, card.origin.y + 12.0, 17.0, 17.0),
            if index == 0 { Icon::Rocket } else { Icon::Chat },
            theme.window.focus_border,
        );
        text(
            scene,
            viewport,
            Rect::new(
                card.origin.x + 40.0,
                card.origin.y + 7.0,
                card.size.width - 50.0,
                22.0,
            ),
            translator.t(title),
            13.0,
            theme.window.text_strong,
            measurer,
        );
        text(
            scene,
            viewport,
            Rect::new(
                card.origin.x + 40.0,
                card.origin.y + 29.0,
                card.size.width - 50.0,
                20.0,
            ),
            translator.t(description),
            11.5,
            theme.window.editor_foreground,
            measurer,
        );
    }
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
    fn actions_and_recent_rows_are_hit_tested() {
        let body = Rect::new(0.0, 0.0, 1400.0, 900.0);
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
    #[test]
    fn wide_windows_use_a_reference_sized_content_area() {
        let places = layout(Rect::new(0.0, 0.0, 1800.0, 1000.0));
        assert_eq!(places.content.size.width, CONTENT_MAX_WIDTH);
        assert!(places.feature.size.width > 1000.0);
        assert!(places.walkthroughs.origin.x > places.recent.origin.x);
    }
}
