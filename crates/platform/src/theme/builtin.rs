//! The themes the editor ships with.
//!
//! There are two kinds of themes here:
//!
//! - the themes of **VS Code**, which are read from the files of VS Code
//!   themselves, so that the colors of the editor are the colors VS Code
//!   has, and a theme file of the world can be used as it is. The first of
//!   them, **Dark 2026**, has a local blue-gray workbench palette;
//! - the theme the editor has always had, **CodeWeaver Dark**, which is a
//!   very dark window with a blue accent.
//!
//! The files of VS Code are in `vendor/vscode-themes/`, with the license of
//! VS Code next to them.

use crate::theme::{Kind, Registry, Theme, parse::parse as read_theme};

/// The theme the editor has always had.
const CODEWEAVER_DARK: &str = include_str!("../themes/codeweaver-dark.json");
const DARK_2026_WORKBENCH: &str = include_str!("../themes/dark-2026-workbench.json");

/// The themes of VS Code, as they are in the sources of VS Code.
const DARK_2026: &str = include_str!("../../../../vendor/vscode-themes/2026-dark.json");
const LIGHT_2026: &str = include_str!("../../../../vendor/vscode-themes/2026-light.json");
const DARK_MODERN: &str = include_str!("../../../../vendor/vscode-themes/dark_modern.json");
const DARK_PLUS: &str = include_str!("../../../../vendor/vscode-themes/dark_plus.json");
const DARK_VS: &str = include_str!("../../../../vendor/vscode-themes/dark_vs.json");
const LIGHT_MODERN: &str = include_str!("../../../../vendor/vscode-themes/light_modern.json");
const LIGHT_PLUS: &str = include_str!("../../../../vendor/vscode-themes/light_plus.json");
const LIGHT_VS: &str = include_str!("../../../../vendor/vscode-themes/light_vs.json");
const HC_BLACK: &str = include_str!("../../../../vendor/vscode-themes/hc_black.json");

/// The files of VS Code, by the name a theme calls them by.
///
/// A theme stands on another one by the name of the file: `dark_modern` says
/// `"include": "./dark_plus.json"`.
const FILES: &[(&str, &str)] = &[
    ("2026-dark.json", DARK_2026),
    ("2026-light.json", LIGHT_2026),
    ("dark_modern.json", DARK_MODERN),
    ("dark_plus.json", DARK_PLUS),
    ("dark_vs.json", DARK_VS),
    ("light_modern.json", LIGHT_MODERN),
    ("light_plus.json", LIGHT_PLUS),
    ("light_vs.json", LIGHT_VS),
    ("hc_black.json", HC_BLACK),
];

/// Reads one of the files of VS Code.
///
/// The name is the one the theme writes: `./dark_plus.json`.
fn read_a_file(name: &str) -> Option<String> {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    FILES
        .iter()
        .find(|(file, _)| *file == name)
        .map(|(_, text)| (*text).to_owned())
}

/// A theme of VS Code, with the name it has in VS Code.
fn vscode(id: &str, label: &str, text: &str) -> Theme {
    read_theme(id, label, Kind::of_name(label), text, &read_a_file)
}

/// Every theme the editor knows, in the order they are offered.
///
/// The theme of the editor is the first one: it is the one that is in force
/// when nothing says otherwise.
pub fn registry() -> Registry {
    Registry::new(vec![
        vscode("Dark 2026", "Dark 2026", DARK_2026_WORKBENCH),
        read_theme(
            "CodeWeaver Dark",
            "CodeWeaver Dark",
            Kind::Dark,
            CODEWEAVER_DARK,
            &read_a_file,
        ),
        vscode("Default Dark Modern", "Dark Modern", DARK_MODERN),
        vscode("Default Dark+", "Dark+", DARK_PLUS),
        vscode("Light 2026", "Light 2026", LIGHT_2026),
        vscode("Default Light Modern", "Light Modern", LIGHT_MODERN),
        vscode("Default Light+", "Light+", LIGHT_PLUS),
        vscode("Default High Contrast", "Dark High Contrast", HC_BLACK),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use mobius_render::Color;

    #[test]
    fn the_theme_of_the_editor_is_the_first_one() {
        let registry = registry();
        assert_eq!(
            registry.default_theme().id,
            "Dark 2026",
            "the default theme keeps its settings identifier"
        );
    }

    #[test]
    fn every_theme_of_the_registry_has_an_id_and_a_name() {
        for theme in registry().all() {
            assert!(!theme.id.is_empty(), "the theme has an id");
            assert!(!theme.label.is_empty(), "the theme has a name");
        }
    }

    #[test]
    fn codeweaver_dark_keeps_the_colors_the_editor_has_always_had() {
        let registry = registry();
        let theme = registry
            .by_id("CodeWeaver Dark")
            .expect("the theme is there");
        // The ground of the document is the near black the editor has always
        // had: #030304.
        assert_eq!(
            theme.palette.window.editor_background,
            Color::rgb(3.0 / 255.0, 3.0 / 255.0, 4.0 / 255.0)
        );
        // The accent of the editor is the blue it has always had: #4D94F5.
        assert_eq!(
            theme.palette.window.focus_border,
            Color::rgb(77.0 / 255.0, 148.0 / 255.0, 245.0 / 255.0)
        );
    }

    #[test]
    fn the_theme_of_vs_code_has_the_colors_of_vs_code() {
        let registry = registry();
        let theme = registry
            .by_id("Default Dark Modern")
            .expect("the theme is there");
        // `editor.background` of Dark Modern is #1F1F1F.
        assert_eq!(
            theme.palette.window.editor_background,
            Color::rgb(31.0 / 255.0, 31.0 / 255.0, 31.0 / 255.0)
        );
        assert_eq!(theme.kind, Kind::Dark);
    }

    #[test]
    fn the_dark_theme_of_2026_uses_the_blue_gray_workbench_palette() {
        let registry = registry();
        let theme = registry.by_id("Dark 2026").expect("the theme is there");
        assert_eq!(
            theme.palette.window.editor_background,
            Color::rgb(37.0 / 255.0, 39.0 / 255.0, 51.0 / 255.0)
        );
        assert_eq!(
            theme.palette.window.side_bar_background,
            Color::rgb(32.0 / 255.0, 33.0 / 255.0, 43.0 / 255.0)
        );
        assert_eq!(theme.kind, Kind::Dark);
    }

    #[test]
    fn a_theme_that_stands_on_another_one_keeps_the_colors_of_the_ground() {
        let registry = registry();
        let theme = registry.by_id("Default Dark+").expect("the theme is there");
        // `editor.background` of Dark+ is the one of Dark (Visual Studio),
        // which it stands on: #1E1E1E.
        assert_eq!(
            theme.palette.window.editor_background,
            Color::rgb(30.0 / 255.0, 30.0 / 255.0, 30.0 / 255.0)
        );
    }

    #[test]
    fn a_light_theme_has_a_light_ground() {
        let registry = registry();
        let theme = registry
            .by_id("Default Light Modern")
            .expect("the theme is there");
        assert_eq!(theme.kind, Kind::Light);
        assert_eq!(
            theme.palette.window.editor_background,
            Color::rgb(1.0, 1.0, 1.0),
            "the ground of the document is white"
        );
    }

    #[test]
    fn the_text_of_the_document_takes_the_colors_of_the_scopes() {
        let registry = registry();
        let theme = registry
            .by_id("Default Dark Modern")
            .expect("the theme is there");
        // The keywords of Dark Modern are the blue of VS Code: #569CD6.
        assert_eq!(
            theme.palette.text.keyword,
            Color::rgb(
                0x56 as f32 / 255.0,
                0x9C as f32 / 255.0,
                0xD6 as f32 / 255.0
            )
        );
    }

    #[test]
    fn a_theme_that_is_not_there_is_the_first_one() {
        let registry = registry();
        assert_eq!(registry.by_id_or_first("No Such Theme").id, "Dark 2026");
    }
}
