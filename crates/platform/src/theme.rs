//! The colors of the editor, and the themes they come from.
//!
//! A **theme** is a set of colors: the color of the window, and the color of
//! the text of the document. The editor reads its colors from the theme that
//! is in force, so that a person who does not like the colors of the editor
//! can change them without touching the code.
//!
//! The themes are written the way VS Code writes them, because that is the
//! shape the themes of the world already have:
//!
//! ```json
//! {
//!   "name": "Dark Modern",
//!   "colors": { "editor.background": "#1F1F1F" },
//!   "tokenColors": [{ "scope": "keyword", "settings": { "foreground": "#569CD6" } }]
//! }
//! ```
//!
//! The colors of the window are named by the ids VS Code gives them
//! (`editor.background`, `sideBar.background`, …). The colors of the text of
//! the document are named by the **scopes** of TextMate (`keyword`,
//! `entity.name.function`, …), which is how VS Code names them too.
//!
//! The theme that is in force by default is **Dark 2026**, the dark theme
//! VS Code 1.150 ships with. The themes of VS Code are all there, and a
//! person can pick one of them in the panel of the settings.

pub mod builtin;
pub mod parse;
pub mod scopes;

use std::collections::{BTreeMap, HashMap};

use mobius_render::Color;
use mobius_syntax::{BracketKind, HighlightKind};

/// What kind of theme it is.
///
/// The kind says how the editor has to draw the parts of the window that the
/// theme does not say anything about: a light theme needs dark text, a dark
/// theme needs light text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A theme on a dark ground.
    Dark,
    /// A theme on a light ground.
    Light,
    /// A theme on a ground of the strongest contrast there is.
    HighContrast,
}

impl Kind {
    /// The kind a theme of a name is.
    ///
    /// The name of the theme is what a person reads, and a theme that does
    /// not say what it is has to be guessed at. A theme that says "light" or
    /// "high contrast" in its name is taken at its word.
    pub fn of_name(name: &str) -> Kind {
        let name = name.to_lowercase();
        if name.contains("high contrast") || name.contains("hc") {
            Kind::HighContrast
        } else if name.contains("light") {
            Kind::Light
        } else {
            Kind::Dark
        }
    }
}

/// The colors of the window and of the text of the document.
///
/// Every part of the window that has a color of its own has a field here.
/// The fields are the colors themselves, so that the code that draws the
/// window says `palette.editor_background` and nothing else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The colors of the window.
    pub window: Window,
    /// The colors of the text of the document.
    pub text: Text,
}

impl Palette {
    pub fn semantic_tokens(self) -> mobius_ui::theme::ThemeTokens {
        use mobius_ui::theme::Rgba;
        let rgba = |color: Color| Rgba::new(color.r, color.g, color.b, color.a);
        mobius_ui::theme::ThemeTokens {
            canvas: rgba(self.window.window_background),
            surface: rgba(self.window.editor_background),
            surface_raised: rgba(self.window.menu_background),
            surface_hover: rgba(self.window.list_hover_background),
            surface_pressed: rgba(self.window.menu_selection_background),
            text: rgba(self.window.editor_foreground),
            text_muted: rgba(self.window.description_foreground),
            text_disabled: rgba(self.window.disabled_foreground),
            border: rgba(self.window.widget_border),
            border_strong: rgba(self.window.title_bar_border),
            accent: rgba(self.window.activity_bar_badge_background),
            accent_muted: rgba(self.window.menu_selection_background),
            on_accent: rgba(self.window.activity_bar_badge_foreground),
            focus_ring: rgba(self.window.focus_border),
            danger: rgba(self.window.error_foreground),
            danger_muted: rgba(self.window.menu_selection_background),
            warning: rgba(self.window.warning_foreground),
            success: rgba(self.window.git_added),
        }
    }
}

/// The colors of the parts of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Window {
    /// The color the window is cleared with before anything is drawn on it.
    ///
    /// It is the color of the places that no part of the window covers: the
    /// gaps between the parts, and the screen of the review that replaces
    /// the whole window.
    pub window_background: Color,

    // The bar of the application menu, across the top.
    pub title_bar_background: Color,
    pub title_bar_border: Color,
    /// The name of a title that is not open.
    pub title_bar_foreground: Color,
    /// The name of the title of the menu that is open.
    pub title_bar_active_foreground: Color,

    // The bar of the activities, on the left.
    pub activity_bar_background: Color,
    pub activity_bar_border: Color,
    pub activity_bar_foreground: Color,
    /// The icon of the activity that is on screen.
    pub activity_bar_active_foreground: Color,
    /// The bar that is drawn on the left of the picked activity.
    pub activity_bar_active_border: Color,
    pub activity_bar_badge_background: Color,
    pub activity_bar_badge_foreground: Color,

    // The side bar, between the bar of the activities and the text.
    pub side_bar_background: Color,
    pub side_bar_border: Color,
    pub side_bar_foreground: Color,
    pub side_bar_title_foreground: Color,
    /// The name of a directory in the tree.
    pub side_bar_directory_foreground: Color,
    /// The name of a file in the tree.
    pub side_bar_file_foreground: Color,
    /// The text on the right of a row of the tree.
    pub side_bar_detail_foreground: Color,

    // The bar at the bottom of the window.
    pub status_bar_background: Color,
    pub status_bar_foreground: Color,
    pub status_bar_border: Color,
    /// The text of one thing of the bar.
    pub status_bar_item_foreground: Color,

    // The panel at the bottom of the window, and the tabs of its sections.
    pub panel_background: Color,
    pub panel_border: Color,
    /// The row of the tabs of the sections of the panel.
    pub panel_header_background: Color,
    pub panel_title_active_foreground: Color,
    pub panel_title_inactive_foreground: Color,

    // The row of the tabs of the files.
    pub tab_bar_background: Color,
    pub tab_bar_border: Color,
    pub tab_active_background: Color,
    pub tab_active_foreground: Color,
    pub tab_inactive_background: Color,
    pub tab_inactive_foreground: Color,
    pub tab_border: Color,

    // The text of the document.
    pub editor_background: Color,
    pub editor_foreground: Color,
    pub editor_line_number_foreground: Color,
    pub editor_line_number_active_foreground: Color,
    pub editor_gutter_background: Color,
    /// The line between the numbers of the lines and the text itself.
    ///
    /// It is a line of its own, not a cursor: the color of the cursor is the
    /// accent of the editor, and a line that has that color looks like a
    /// cursor that is drawn on every line.
    pub editor_gutter_separator_background: Color,
    pub editor_selection_background: Color,
    pub editor_inactive_selection_background: Color,
    pub editor_cursor_foreground: Color,
    pub editor_line_highlight_background: Color,
    pub editor_indent_guide_background: Color,
    pub editor_find_match_background: Color,
    pub editor_find_match_highlight_background: Color,
    pub editor_bracket_match_background: Color,
    pub editor_bracket_match_border: Color,
    /// The color of a pair of brackets that are matched with each other.
    ///
    /// There is one color for each kind of bracket: the round brackets are
    /// one color, the square ones another, and the curly ones a third, so
    /// that the eye can tell at once which pair belongs to which. These are
    /// the colors of VS Code, under the names VS Code gives them.
    pub editor_bracket_highlight_foreground_1: Color,
    pub editor_bracket_highlight_foreground_2: Color,
    pub editor_bracket_highlight_foreground_3: Color,
    /// The color of a bracket that has no other half.
    ///
    /// A bracket that is alone in the text is a mistake in the text, and the
    /// editor says so with this color.
    pub editor_bracket_highlight_unexpected_foreground: Color,
    /// The places of the document that hold the same word as the one at the
    /// caret.
    ///
    /// The language server says which places those are. The color is soft on
    /// purpose: the word is still there to be read, and the color only says
    /// that the same word is somewhere else.
    pub editor_word_highlight_background: Color,
    /// The dot that stands for the text that is folded away.
    pub editor_folded_foreground: Color,
    pub editor_error_foreground: Color,
    pub editor_warning_foreground: Color,
    pub editor_info_foreground: Color,
    pub editor_hint_foreground: Color,
    /// The lamp that says there is something to do on this line.
    pub editor_light_bulb_foreground: Color,
    /// The dot of a breakpoint.
    pub editor_breakpoint_foreground: Color,
    /// The dot of a breakpoint that only stops the program sometimes.
    pub editor_breakpoint_conditional_foreground: Color,
    /// The number that says how many times the program stopped here.
    pub gutter_hit_count_foreground: Color,
    /// The cross that closes a tab.
    pub tab_close_foreground: Color,
    /// A line that is taken away in a change.
    pub diff_removed_foreground: Color,
    /// A line that is put in by a change.
    pub diff_added_foreground: Color,
    /// The accent of the editor when it is brighter than the rest.
    pub accent_bright: Color,

    // The lists: the files of the project, the results of a search, the
    // changes of the repository, the symbols of the project.
    pub list_background: Color,
    pub list_foreground: Color,
    pub list_active_selection_background: Color,
    pub list_active_selection_foreground: Color,
    pub list_inactive_selection_background: Color,
    pub list_hover_background: Color,
    /// The ground of the row a file would land in while it is dragged.
    pub list_drop_background: Color,
    pub list_error_foreground: Color,
    pub list_warning_foreground: Color,

    // The menus that open over the window.
    pub menu_background: Color,
    pub menu_foreground: Color,
    pub menu_border: Color,
    pub menu_selection_background: Color,
    pub menu_selection_foreground: Color,
    pub menu_separator_background: Color,
    /// The keys of a thing of a menu, written a little quieter than the name.
    pub menu_key_foreground: Color,
    /// A thing that cannot be used now.
    pub disabled_foreground: Color,

    // The boxes that ask a question, and the panels that cover the window.
    pub widget_background: Color,
    pub widget_border: Color,
    pub input_background: Color,
    pub input_foreground: Color,
    pub input_border: Color,
    pub input_placeholder_foreground: Color,
    pub button_background: Color,
    pub button_foreground: Color,
    pub quick_input_background: Color,
    pub quick_input_foreground: Color,
    pub quick_input_list_focus_background: Color,
    pub quick_input_list_focus_foreground: Color,

    // The frame that says what has the keyboard.
    pub focus_border: Color,

    // The words the editor says about what it is doing.
    pub foreground: Color,
    pub description_foreground: Color,
    pub error_foreground: Color,
    pub warning_foreground: Color,
    pub success_foreground: Color,
    pub info_foreground: Color,
    pub icon_foreground: Color,

    // The shades of the text of the window.
    //
    // The window says things in more than one shade of the same color, and
    // each of the shades is a thing of its own: the name of a thing, the
    // detail of it, the hint of it. They are named here so that a theme can
    // say something about each of them.
    /// The text that is read first.
    pub text_strong: Color,
    /// The text of the document and of the things beside it.
    pub text_primary: Color,
    /// The text of a list.
    pub text_bright: Color,
    /// The text that is a little quieter.
    pub text_soft: Color,
    /// The text that is quiet.
    pub text_quiet: Color,
    /// The text that is very quiet.
    pub text_muted: Color,
    /// The text that is almost not there.
    pub text_dim: Color,
    /// The text that is only there for the ones who look for it.
    pub text_faint: Color,
    /// The text that is a hint of where a thing is.
    pub text_ghost: Color,
    /// The text of a code lens: the thing the server says about a line of
    /// the code, next to that line.
    pub code_lens_foreground: Color,

    // The map of the file that is beside the text.
    pub minimap_background: Color,
    pub minimap_line: Color,
    pub minimap_visible_line: Color,
    pub minimap_slider: Color,

    // The row of the path of the file, above the text.
    pub breadcrumbs_background: Color,
    pub breadcrumbs_border: Color,
    pub breadcrumbs_folder_foreground: Color,
    pub breadcrumbs_file_foreground: Color,
    pub breadcrumbs_separator_foreground: Color,

    // The arrow that folds a region of the text.
    pub gutter_arrow_foreground: Color,

    // The marks of the kinds of file in the tree.
    pub file_icon_code: Color,
    pub file_icon_setting: Color,
    pub file_icon_text: Color,
    pub file_icon_picture: Color,
    pub file_icon_workspace: Color,
    pub file_icon_other: Color,

    // The states of the changes of the repository.
    pub git_added: Color,
    pub git_modified: Color,
    pub git_deleted: Color,
    pub git_untracked: Color,
    pub git_remote: Color,
}

/// The colors of the text of the document.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Text {
    pub keyword: Color,
    pub function: Color,
    pub type_: Color,
    pub string: Color,
    pub number: Color,
    pub comment: Color,
    pub operator: Color,
    pub punctuation: Color,
    pub constant: Color,
    pub variable: Color,
    pub property: Color,
    pub constructor: Color,
    pub label: Color,
    pub escape: Color,
    pub attribute: Color,
    pub module: Color,
}

impl Text {
    /// The colors of the text, out of the colors a theme gives them.
    ///
    /// A theme says the color of the text of the document with the scopes of
    /// TextMate, and the scopes are turned into the kinds of the editor
    /// before they get here. A kind that no scope of the theme said anything
    /// about keeps the color the editor has always given it.
    pub fn from_colors(colors: &HashMap<HighlightKind, Color>, window: &Window) -> Text {
        let color =
            |kind: HighlightKind, default: Color| colors.get(&kind).copied().unwrap_or(default);
        Text {
            keyword: color(HighlightKind::Keyword, rgb(194, 92, 230)),
            function: color(HighlightKind::Function, rgb(102, 184, 250)),
            type_: color(HighlightKind::Type, rgb(82, 204, 184)),
            string: color(HighlightKind::String, rgb(173, 209, 107)),
            number: color(HighlightKind::Number, rgb(235, 179, 97)),
            comment: color(HighlightKind::Comment, rgb(107, 120, 143)),
            operator: color(HighlightKind::Operator, rgb(189, 199, 219)),
            punctuation: color(HighlightKind::Punctuation, rgb(153, 166, 189)),
            constant: color(HighlightKind::Constant, rgb(235, 179, 97)),
            variable: color(HighlightKind::Variable, window.editor_foreground),
            property: color(HighlightKind::Property, rgb(133, 199, 219)),
            constructor: color(HighlightKind::Constructor, rgb(102, 184, 250)),
            label: color(HighlightKind::Label, rgb(133, 199, 219)),
            escape: color(HighlightKind::Escape, rgb(235, 179, 97)),
            attribute: color(HighlightKind::Attribute, rgb(184, 158, 242)),
            module: color(HighlightKind::Module, rgb(82, 204, 184)),
        }
    }

    /// The color of a kind of text.
    pub fn of_kind(&self, kind: HighlightKind) -> Color {
        match kind {
            HighlightKind::Keyword => self.keyword,
            HighlightKind::Function => self.function,
            HighlightKind::Type => self.type_,
            HighlightKind::String => self.string,
            HighlightKind::Number => self.number,
            HighlightKind::Comment => self.comment,
            HighlightKind::Operator => self.operator,
            HighlightKind::Punctuation => self.punctuation,
            HighlightKind::Constant => self.constant,
            HighlightKind::Variable => self.variable,
            HighlightKind::Property => self.property,
            HighlightKind::Constructor => self.constructor,
            HighlightKind::Label => self.label,
            HighlightKind::Escape => self.escape,
            HighlightKind::Attribute => self.attribute,
            HighlightKind::Module => self.module,
        }
    }
}

/// The color of a theme, as a person reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// The id the settings file uses to name this theme.
    pub id: String,
    /// The name of the theme, for a person.
    pub label: String,
    /// Whether the theme is dark or light.
    pub kind: Kind,
    /// The colors of the theme.
    pub palette: Palette,
}

impl Theme {
    /// A theme of a name, with colors of its own.
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        kind: Kind,
        palette: Palette,
    ) -> Theme {
        Theme {
            id: id.into(),
            label: label.into(),
            kind,
            palette,
        }
    }
}

/// The themes the editor knows.
#[derive(Clone, Debug, PartialEq)]
pub struct Registry {
    themes: Vec<Theme>,
}

impl Registry {
    /// A registry of themes.
    pub fn new(themes: Vec<Theme>) -> Registry {
        Registry { themes }
    }

    /// Every theme, in the order they are offered.
    pub fn all(&self) -> &[Theme] {
        &self.themes
    }

    /// The theme of an id.
    ///
    /// A theme that is not there is not a reason to refuse to start: the
    /// editor uses the theme it has and says what was wrong with the name.
    pub fn by_id(&self, id: &str) -> Option<&Theme> {
        self.themes.iter().find(|theme| theme.id == id)
    }

    /// The theme of an id, or the first one.
    pub fn by_id_or_first(&self, id: &str) -> &Theme {
        self.by_id(id).unwrap_or(&self.themes[0])
    }

    /// The theme that is in force by default.
    pub fn default_theme(&self) -> &Theme {
        &self.themes[0]
    }

    /// A registry with more themes in it.
    ///
    /// The themes of the extensions are **added** to the ones that are built
    /// in: an extension that adds a theme does not take a built-in theme
    /// away. A theme whose id is already there is not added a second time —
    /// the one that is there is the one the person picked.
    pub fn extended(&self, extra: Vec<Theme>) -> Registry {
        let mut themes = self.themes.clone();
        for theme in extra {
            if themes.iter().any(|one| one.id == theme.id) {
                continue;
            }
            themes.push(theme);
        }
        Registry { themes }
    }
}

/// The color of a part of the window, as a number of the red, green and blue.
///
/// The numbers are the way the editor writes a color of its own: a number
/// between zero and one.
const fn rgb(red: u32, green: u32, blue: u32) -> Color {
    Color::rgb(
        red as f32 / 255.0,
        green as f32 / 255.0,
        blue as f32 / 255.0,
    )
}

/// The color of one part of the window.
///
/// The theme says a color under a name. When it says nothing under that name,
/// the color under the name it falls back to is used. When that is not there
/// either, the color of the editor is used: the editor has to draw
/// something, and a color that is close is better than no color at all.
fn slot(colors: &BTreeMap<String, Color>, id: &str, fallback: &str, default: Color) -> Color {
    colors
        .get(id)
        .or_else(|| colors.get(fallback))
        .copied()
        .unwrap_or(default)
}

impl Window {
    /// The color of a pair of brackets of this kind.
    ///
    /// The round brackets are one color, the square ones another, and the
    /// curly ones a third, so that the eye can tell at once which pair
    /// belongs to which.
    pub fn the_color_of_the_bracket(&self, kind: BracketKind) -> Color {
        match kind {
            BracketKind::Round => self.editor_bracket_highlight_foreground_1,
            BracketKind::Square => self.editor_bracket_highlight_foreground_2,
            BracketKind::Curly => self.editor_bracket_highlight_foreground_3,
        }
    }

    /// The colors of the window, out of the colors a theme gives.
    ///
    /// The names are the ids VS Code gives the colors of the window. A few of
    /// them are the editor's own — the editor draws a few things that VS Code
    /// draws in a different way — and those names start with `codeweaver.`.
    pub fn from_colors(colors: &BTreeMap<String, Color>) -> Window {
        Self::from_colors_of_kind(colors, Kind::Dark)
    }

    /// The colors of the window, out of the colors a theme gives.
    ///
    /// The kind of the theme says which colors the brackets get: VS Code
    /// gives them one set of colors for a dark theme and another for a light
    /// one.
    pub fn from_colors_of_kind(colors: &BTreeMap<String, Color>, kind: Kind) -> Window {
        let mut window = Window::default();
        Self::the_frame_and_the_title_bar(&mut window, colors);
        Self::the_activity_bar(&mut window, colors);
        Self::the_side_bar(&mut window, colors);
        Self::the_status_bar(&mut window, colors);
        Self::the_bottom_panel(&mut window, colors);
        Self::the_tab_bar(&mut window, colors);
        Self::the_ground_of_the_text(&mut window, colors);
        Self::the_selection_of_the_text(&mut window, colors);
        Self::the_marks_of_the_text(&mut window, colors);
        Self::the_marks_beside_the_text(&mut window, colors);
        Self::the_lists(&mut window, colors);
        Self::the_menus(&mut window, colors);
        Self::the_boxes(&mut window, colors);
        Self::the_focus(&mut window, colors);
        Self::the_shades(&mut window, colors);
        Self::the_text_of_the_window(&mut window, colors);
        Self::the_minimap(&mut window, colors);
        Self::the_breadcrumbs(&mut window, colors);
        Self::the_gutter(&mut window, colors);
        Self::the_kinds_of_file(&mut window, colors);
        Self::the_repository(&mut window, colors);
        Self::the_brackets_of_the_theme(&mut window, colors, kind);
        window
    }

    /// The frame of the window and the bar of the menu of the application.
    fn the_frame_and_the_title_bar(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.window_background = slot(
            colors,
            "codeweaver.window.background",
            "editor.background",
            rgb(12, 14, 18),
        );
        window.title_bar_background = slot(
            colors,
            "titleBar.activeBackground",
            "titleBar.background",
            rgb(19, 22, 28),
        );
        window.title_bar_border = slot(
            colors,
            "titleBar.border",
            "editorGroup.border",
            rgb(41, 46, 56),
        );
        window.title_bar_foreground = slot(
            colors,
            "titleBar.inactiveForeground",
            "titleBar.activeForeground",
            rgb(184, 191, 204),
        );
        window.title_bar_active_foreground = slot(
            colors,
            "titleBar.activeForeground",
            "foreground",
            rgb(237, 242, 250),
        );
    }

    /// The bar of the activities, on the left of the window.
    fn the_activity_bar(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.activity_bar_background = slot(
            colors,
            "activityBar.background",
            "sideBar.background",
            rgb(4, 4, 5),
        );
        window.activity_bar_border = slot(
            colors,
            "activityBar.border",
            "sideBar.border",
            rgb(9, 10, 12),
        );
        window.activity_bar_foreground = slot(
            colors,
            "activityBar.foreground",
            "icon.foreground",
            rgb(148, 158, 179),
        );
        window.activity_bar_active_foreground = slot(
            colors,
            "codeweaver.activityBar.activeForeground",
            "activityBar.foreground",
            rgb(235, 240, 247),
        );
        window.activity_bar_active_border = slot(
            colors,
            "activityBar.activeBorder",
            "focusBorder",
            rgb(77, 148, 245),
        );
        window.activity_bar_badge_background = slot(
            colors,
            "activityBarBadge.background",
            "button.background",
            rgb(77, 148, 245),
        );
        window.activity_bar_badge_foreground = slot(
            colors,
            "activityBarBadge.foreground",
            "foreground",
            rgb(255, 255, 255),
        );
    }

    /// The side bar, between the bar of the activities and the text.
    fn the_side_bar(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.side_bar_background = slot(
            colors,
            "sideBar.background",
            "panel.background",
            rgb(5, 5, 6),
        );
        window.side_bar_border = slot(
            colors,
            "sideBar.border",
            "editorGroup.border",
            rgb(9, 10, 12),
        );
        window.side_bar_foreground = slot(
            colors,
            "sideBar.foreground",
            "foreground",
            rgb(184, 194, 214),
        );
        window.side_bar_title_foreground = slot(
            colors,
            "sideBarTitle.foreground",
            "sideBar.foreground",
            rgb(184, 194, 214),
        );
        window.side_bar_directory_foreground = slot(
            colors,
            "codeweaver.sideBar.directoryForeground",
            "sideBar.foreground",
            rgb(194, 204, 224),
        );
        window.side_bar_file_foreground = slot(
            colors,
            "codeweaver.sideBar.fileForeground",
            "sideBar.foreground",
            rgb(153, 163, 184),
        );
        window.side_bar_detail_foreground = slot(
            colors,
            "codeweaver.sideBar.detailForeground",
            "descriptionForeground",
            rgb(115, 125, 145),
        );
    }

    /// The bar at the bottom of the window.
    fn the_status_bar(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.status_bar_background = slot(
            colors,
            "statusBar.background",
            "panel.background",
            rgb(4, 4, 5),
        );
        window.status_bar_foreground = slot(
            colors,
            "statusBar.foreground",
            "foreground",
            rgb(199, 209, 230),
        );
        window.status_bar_border = slot(colors, "statusBar.border", "panel.border", rgb(9, 10, 12));
        window.status_bar_item_foreground = slot(
            colors,
            "statusBarItem.foreground",
            "statusBar.foreground",
            rgb(158, 168, 189),
        );
    }

    /// The panel at the bottom of the window, and the tabs of its sections.
    fn the_bottom_panel(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.panel_background = slot(
            colors,
            "panel.background",
            "sideBar.background",
            rgb(14, 16, 21),
        );
        window.panel_border = slot(
            colors,
            "panel.border",
            "editorGroup.border",
            rgb(41, 46, 56),
        );
        window.panel_header_background = slot(
            colors,
            "codeweaver.panel.headerBackground",
            "editorGroupHeader.tabsBackground",
            rgb(28, 33, 43),
        );
        window.panel_title_active_foreground = slot(
            colors,
            "panelTitle.activeForeground",
            "foreground",
            rgb(230, 235, 245),
        );
        window.panel_title_inactive_foreground = slot(
            colors,
            "panelTitle.inactiveForeground",
            "descriptionForeground",
            rgb(133, 145, 168),
        );
    }

    /// The row of the tabs of the files.
    fn the_tab_bar(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.tab_bar_background = slot(
            colors,
            "editorGroupHeader.tabsBackground",
            "sideBar.background",
            rgb(5, 5, 6),
        );
        window.tab_bar_border = slot(
            colors,
            "editorGroupHeader.tabsBorder",
            "editorGroup.border",
            rgb(9, 10, 12),
        );
        window.tab_active_background = slot(
            colors,
            "tab.activeBackground",
            "editor.background",
            rgb(51, 59, 74),
        );
        window.tab_active_foreground = slot(
            colors,
            "tab.activeForeground",
            "foreground",
            rgb(224, 230, 240),
        );
        window.tab_inactive_background = slot(
            colors,
            "tab.inactiveBackground",
            "editor.background",
            rgb(8, 9, 11),
        );
        window.tab_inactive_foreground = slot(
            colors,
            "tab.inactiveForeground",
            "descriptionForeground",
            rgb(148, 158, 179),
        );
        window.tab_border = slot(colors, "tab.border", "editorGroup.border", rgb(9, 10, 12));
    }

    /// The ground of the text and the gutter beside it.
    fn the_ground_of_the_text(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.editor_background = slot(
            colors,
            "editor.background",
            "sideBar.background",
            rgb(3, 3, 4),
        );
        window.editor_foreground = slot(
            colors,
            "editor.foreground",
            "foreground",
            rgb(224, 230, 240),
        );
        window.editor_line_number_foreground = slot(
            colors,
            "editorLineNumber.foreground",
            "descriptionForeground",
            rgb(92, 102, 122),
        );
        window.editor_line_number_active_foreground = slot(
            colors,
            "editorLineNumber.activeForeground",
            "editor.foreground",
            rgb(209, 219, 237),
        );
        window.editor_gutter_background = slot(
            colors,
            "editorGutter.background",
            "editor.background",
            rgb(25, 28, 35),
        );
        window.editor_gutter_separator_background = slot(
            colors,
            "codeweaver.editor.gutterSeparatorBackground",
            "editorGroup.border",
            rgb(41, 46, 56),
        );
    }

    /// The selection, the caret and the places that are found in it.
    fn the_selection_of_the_text(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.editor_selection_background = slot(
            colors,
            "editor.selectionBackground",
            "editor.inactiveSelectionBackground",
            rgb(51, 84, 140),
        );
        window.editor_inactive_selection_background = slot(
            colors,
            "editor.inactiveSelectionBackground",
            "editor.selectionBackground",
            rgb(46, 77, 133),
        );
        window.editor_cursor_foreground = slot(
            colors,
            "editorCursor.foreground",
            "focusBorder",
            rgb(77, 148, 245),
        );
        window.editor_line_highlight_background = slot(
            colors,
            "editor.lineHighlightBackground",
            "editor.background",
            rgb(5, 6, 7),
        );
        window.editor_indent_guide_background = slot(
            colors,
            "editorIndentGuide.background1",
            "editorGutter.background",
            rgb(12, 13, 16),
        );
        window.editor_find_match_background = slot(
            colors,
            "editor.findMatchBackground",
            "editor.findMatchHighlightBackground",
            rgb(87, 74, 26),
        );
        window.editor_find_match_highlight_background = slot(
            colors,
            "editor.findMatchHighlightBackground",
            "editor.findMatchBackground",
            rgb(148, 117, 28),
        );
        window.editor_bracket_match_background = slot(
            colors,
            "editorBracketMatch.background",
            "editorBracketMatch.border",
            rgb(26, 115, 107),
        );
        window.editor_bracket_match_border = slot(
            colors,
            "editorBracketMatch.border",
            "editorBracketMatch.background",
            rgb(26, 115, 107),
        );
    }

    /// The colors of the brackets.
    ///
    /// VS Code gives the colors of the brackets per kind of theme: a dark
    /// theme gets one set of colors and a light theme another. A theme that
    /// says a color of its own under the name of VS Code wins.
    fn the_brackets_of_the_theme(
        window: &mut Window,
        colors: &BTreeMap<String, Color>,
        kind: Kind,
    ) {
        let (round, square, curly, unexpected) = match kind {
            Kind::Dark => (
                rgb(255, 215, 0),
                rgb(218, 112, 214),
                rgb(23, 159, 255),
                Color {
                    r: 1.0,
                    g: 18.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.8,
                },
            ),
            Kind::Light => (
                rgb(4, 49, 250),
                rgb(49, 147, 49),
                rgb(123, 56, 20),
                Color {
                    r: 1.0,
                    g: 18.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.8,
                },
            ),
            Kind::HighContrast => (
                rgb(255, 215, 0),
                rgb(218, 112, 214),
                rgb(135, 206, 250),
                Color {
                    r: 1.0,
                    g: 50.0 / 255.0,
                    b: 50.0 / 255.0,
                    a: 1.0,
                },
            ),
        };
        window.editor_bracket_highlight_foreground_1 = slot(
            colors,
            "editorBracketHighlight.foreground1",
            "codeweaver.bracketHighlight.foreground1",
            round,
        );
        window.editor_bracket_highlight_foreground_2 = slot(
            colors,
            "editorBracketHighlight.foreground2",
            "codeweaver.bracketHighlight.foreground2",
            square,
        );
        window.editor_bracket_highlight_foreground_3 = slot(
            colors,
            "editorBracketHighlight.foreground3",
            "codeweaver.bracketHighlight.foreground3",
            curly,
        );
        window.editor_bracket_highlight_unexpected_foreground = slot(
            colors,
            "editorBracketHighlight.unexpectedBracket.foreground",
            "codeweaver.bracketHighlight.unexpectedBracket.foreground",
            unexpected,
        );
    }

    /// The marks that stand for what the server found in the text.
    fn the_marks_of_the_text(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.editor_word_highlight_background = slot(
            colors,
            "editor.symbolHighlightBackground",
            "editor.wordHighlightBackground",
            rgb(52, 58, 70),
        );
        window.editor_folded_foreground = slot(
            colors,
            "codeweaver.editor.foldedForeground",
            "editorLineNumber.activeForeground",
            rgb(133, 148, 173),
        );
        window.editor_error_foreground = slot(
            colors,
            "editorError.foreground",
            "errorForeground",
            rgb(191, 26, 26),
        );
        window.editor_warning_foreground = slot(
            colors,
            "editorWarning.foreground",
            "warningForeground",
            rgb(217, 140, 26),
        );
        window.editor_info_foreground = slot(
            colors,
            "editorInfo.foreground",
            "infoForeground",
            rgb(51, 153, 217),
        );
        window.editor_hint_foreground = slot(
            colors,
            "editorHint.foreground",
            "descriptionForeground",
            rgb(115, 179, 115),
        );
        window.editor_light_bulb_foreground = slot(
            colors,
            "editorLightBulb.foreground",
            "editorHint.foreground",
            rgb(242, 191, 51),
        );
        window.editor_breakpoint_foreground = slot(
            colors,
            "editorDebugIcon.breakpointForeground",
            "errorForeground",
            rgb(230, 89, 89),
        );
        window.editor_breakpoint_conditional_foreground = slot(
            colors,
            "editorDebugIcon.breakpointConditionalForeground",
            "warningForeground",
            rgb(242, 173, 64),
        );
    }

    /// The marks that stand beside the text, and the accent of the editor.
    fn the_marks_beside_the_text(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.gutter_hit_count_foreground = slot(
            colors,
            "codeweaver.gutter.hitCountForeground",
            "descriptionForeground",
            rgb(230, 148, 122),
        );
        window.tab_close_foreground = slot(
            colors,
            "codeweaver.tab.closeForeground",
            "tab.inactiveForeground",
            rgb(140, 153, 178),
        );
        window.diff_removed_foreground = slot(
            colors,
            "codeweaver.diff.removedForeground",
            "gitDeleted",
            rgb(250, 166, 168),
        );
        window.diff_added_foreground = slot(
            colors,
            "codeweaver.diff.addedForeground",
            "gitAdded",
            rgb(161, 230, 184),
        );
        window.accent_bright = slot(
            colors,
            "codeweaver.accent.bright",
            "focusBorder",
            rgb(107, 173, 255),
        );
    }

    /// The lists: the files of the project, the results of a search, the changes of the repository, the symbols of the project.
    fn the_lists(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.list_background = slot(
            colors,
            "codeweaver.list.background",
            "sideBar.background",
            rgb(26, 31, 41),
        );
        window.list_foreground = slot(colors, "list.foreground", "foreground", rgb(219, 227, 240));
        window.list_active_selection_background = slot(
            colors,
            "list.activeSelectionBackground",
            "list.inactiveSelectionBackground",
            rgb(46, 77, 133),
        );
        window.list_active_selection_foreground = slot(
            colors,
            "list.activeSelectionForeground",
            "list.foreground",
            rgb(219, 227, 240),
        );
        window.list_inactive_selection_background = slot(
            colors,
            "list.inactiveSelectionBackground",
            "list.activeSelectionBackground",
            rgb(46, 77, 133),
        );
        window.list_hover_background = slot(
            colors,
            "list.hoverBackground",
            "codeweaver.list.background",
            rgb(26, 31, 41),
        );
        window.list_drop_background = slot(
            colors,
            "list.dropBackground",
            "list.activeSelectionBackground",
            rgb(36, 66, 116),
        );
        window.list_error_foreground = slot(
            colors,
            "list.errorForeground",
            "errorForeground",
            rgb(230, 89, 89),
        );
        window.list_warning_foreground = slot(
            colors,
            "list.warningForeground",
            "warningForeground",
            rgb(242, 173, 64),
        );
    }

    /// The menus that open over the window.
    fn the_menus(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.menu_background = slot(
            colors,
            "menu.background",
            "editorWidget.background",
            rgb(26, 28, 36),
        );
        window.menu_foreground = slot(colors, "menu.foreground", "foreground", rgb(224, 230, 242));
        window.menu_border = slot(colors, "menu.border", "widget.border", rgb(64, 69, 82));
        window.menu_selection_background = slot(
            colors,
            "menu.selectionBackground",
            "list.activeSelectionBackground",
            rgb(46, 79, 122),
        );
        window.menu_selection_foreground = slot(
            colors,
            "menu.selectionForeground",
            "menu.foreground",
            rgb(255, 255, 255),
        );
        window.menu_separator_background = slot(
            colors,
            "menu.separatorBackground",
            "menu.border",
            rgb(56, 61, 74),
        );
        window.menu_key_foreground = slot(
            colors,
            "codeweaver.menu.keyForeground",
            "menu.foreground",
            rgb(133, 145, 168),
        );
        window.disabled_foreground = slot(
            colors,
            "disabledForeground",
            "descriptionForeground",
            rgb(133, 145, 168),
        );
    }

    /// The boxes that ask a question, and the panels that cover the window.
    fn the_boxes(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.widget_background = slot(
            colors,
            "editorWidget.background",
            "dropdown.background",
            rgb(28, 31, 41),
        );
        window.widget_border = slot(
            colors,
            "editorSuggestWidget.border",
            "widget.border",
            rgb(61, 69, 87),
        );
        window.input_background = slot(
            colors,
            "input.background",
            "dropdown.background",
            rgb(15, 18, 23),
        );
        window.input_foreground =
            slot(colors, "input.foreground", "foreground", rgb(219, 227, 240));
        window.input_border = slot(colors, "input.border", "dropdown.border", rgb(46, 51, 64));
        window.input_placeholder_foreground = slot(
            colors,
            "input.placeholderForeground",
            "descriptionForeground",
            rgb(133, 145, 168),
        );
        window.button_background = slot(
            colors,
            "button.background",
            "focusBorder",
            rgb(77, 148, 245),
        );
        window.button_foreground = slot(
            colors,
            "button.foreground",
            "foreground",
            rgb(255, 255, 255),
        );
        window.quick_input_background = slot(
            colors,
            "quickInput.background",
            "editorWidget.background",
            rgb(26, 28, 38),
        );
        window.quick_input_foreground = slot(
            colors,
            "quickInput.foreground",
            "foreground",
            rgb(219, 227, 240),
        );
        window.quick_input_list_focus_background = slot(
            colors,
            "quickInputList.focusBackground",
            "list.activeSelectionBackground",
            rgb(46, 77, 133),
        );
        window.quick_input_list_focus_foreground = slot(
            colors,
            "quickInputList.focusForeground",
            "list.activeSelectionForeground",
            rgb(219, 227, 240),
        );
    }

    /// The frame that says what has the keyboard.
    fn the_focus(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.focus_border = slot(
            colors,
            "focusBorder",
            "button.background",
            rgb(77, 148, 245),
        );
    }

    /// The words the editor says about what it is doing.
    fn the_shades(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.foreground = slot(
            colors,
            "foreground",
            "editor.foreground",
            rgb(219, 227, 240),
        );
        window.description_foreground = slot(
            colors,
            "descriptionForeground",
            "editor.foreground",
            rgb(133, 145, 168),
        );
        window.error_foreground = slot(
            colors,
            "errorForeground",
            "editorError.foreground",
            rgb(230, 89, 89),
        );
        window.warning_foreground = slot(
            colors,
            "warningForeground",
            "editorWarning.foreground",
            rgb(242, 173, 64),
        );
        window.success_foreground = slot(
            colors,
            "successForeground",
            "gitDecoration.addedResourceForeground",
            rgb(107, 199, 143),
        );
        window.info_foreground = slot(
            colors,
            "infoForeground",
            "editorInfo.foreground",
            rgb(77, 148, 245),
        );
        window.icon_foreground = slot(colors, "icon.foreground", "foreground", rgb(219, 227, 240));
    }

    /// The shades of the text of the window.
    fn the_text_of_the_window(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.text_strong = slot(
            colors,
            "codeweaver.text.strong",
            "foreground",
            rgb(230, 237, 250),
        );
        window.text_primary = slot(
            colors,
            "codeweaver.text.primary",
            "editor.foreground",
            rgb(224, 230, 240),
        );
        window.text_bright = slot(
            colors,
            "codeweaver.text.bright",
            "list.foreground",
            rgb(219, 227, 240),
        );
        window.text_soft = slot(
            colors,
            "codeweaver.text.soft",
            "editorLineNumber.activeForeground",
            rgb(209, 219, 237),
        );
        window.text_quiet = slot(
            colors,
            "codeweaver.text.quiet",
            "descriptionForeground",
            rgb(173, 186, 207),
        );
        window.text_muted = slot(
            colors,
            "codeweaver.text.muted",
            "statusBarItem.foreground",
            rgb(158, 168, 189),
        );
        window.text_dim = slot(
            colors,
            "codeweaver.text.dim",
            "descriptionForeground",
            rgb(140, 150, 168),
        );
        window.text_faint = slot(
            colors,
            "codeweaver.text.faint",
            "disabledForeground",
            rgb(115, 125, 145),
        );
        window.text_ghost = slot(
            colors,
            "codeweaver.text.ghost",
            "disabledForeground",
            rgb(97, 105, 122),
        );
        window.code_lens_foreground = slot(
            colors,
            "editorCodeLens.foreground",
            "codeweaver.text.dim",
            rgb(140, 150, 168),
        );
    }

    /// The map of the file that is beside the text.
    fn the_minimap(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.minimap_background = slot(
            colors,
            "minimap.background",
            "editor.background",
            rgb(16, 18, 24),
        );
        window.minimap_line = slot(
            colors,
            "codeweaver.minimap.line",
            "editorLineNumber.foreground",
            rgb(71, 79, 97),
        );
        window.minimap_visible_line = slot(
            colors,
            "codeweaver.minimap.visibleLine",
            "editor.foreground",
            rgb(133, 143, 163),
        );
        window.minimap_slider = slot(
            colors,
            "minimapSlider.background",
            "editorSuggestWidget.border",
            rgb(87, 102, 128),
        );
    }

    /// The row of the path of the file, above the text.
    fn the_breadcrumbs(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.breadcrumbs_background = slot(
            colors,
            "codeweaver.breadcrumbs.background",
            "editorGroupHeader.tabsBackground",
            rgb(4, 4, 5),
        );
        window.breadcrumbs_border = slot(
            colors,
            "codeweaver.breadcrumbs.border",
            "editorGroup.border",
            rgb(9, 10, 12),
        );
        window.breadcrumbs_folder_foreground = slot(
            colors,
            "codeweaver.breadcrumbs.folderForeground",
            "descriptionForeground",
            rgb(133, 143, 163),
        );
        window.breadcrumbs_file_foreground = slot(
            colors,
            "codeweaver.breadcrumbs.fileForeground",
            "editor.foreground",
            rgb(209, 219, 237),
        );
        window.breadcrumbs_separator_foreground = slot(
            colors,
            "codeweaver.breadcrumbs.separatorForeground",
            "descriptionForeground",
            rgb(97, 105, 122),
        );
    }

    /// The arrow that folds a region of the text.
    fn the_gutter(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.gutter_arrow_foreground = slot(
            colors,
            "codeweaver.gutter.arrowForeground",
            "editorLineNumber.activeForeground",
            rgb(140, 153, 179),
        );
    }

    /// The marks of the kinds of file in the tree.
    fn the_kinds_of_file(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.file_icon_code = slot(
            colors,
            "codeweaver.fileIcon.code",
            "charts.blue",
            rgb(92, 163, 242),
        );
        window.file_icon_setting = slot(
            colors,
            "codeweaver.fileIcon.setting",
            "charts.orange",
            rgb(242, 179, 77),
        );
        window.file_icon_text = slot(
            colors,
            "codeweaver.fileIcon.text",
            "charts.green",
            rgb(112, 199, 143),
        );
        window.file_icon_picture = slot(
            colors,
            "codeweaver.fileIcon.picture",
            "charts.purple",
            rgb(209, 128, 219),
        );
        window.file_icon_workspace = slot(
            colors,
            "codeweaver.fileIcon.workspace",
            "charts.blue",
            rgb(102, 199, 204),
        );
        window.file_icon_other = slot(
            colors,
            "codeweaver.fileIcon.other",
            "icon.foreground",
            rgb(140, 150, 171),
        );
    }

    /// The colors of the changes of the repository.
    fn the_repository(window: &mut Window, colors: &BTreeMap<String, Color>) {
        window.git_added = slot(
            colors,
            "codeweaver.git.added",
            "successForeground",
            rgb(107, 199, 143),
        );
        window.git_modified = slot(
            colors,
            "codeweaver.git.modified",
            "warningForeground",
            rgb(237, 189, 107),
        );
        window.git_deleted = slot(
            colors,
            "codeweaver.git.deleted",
            "errorForeground",
            rgb(235, 143, 138),
        );
        window.git_untracked = slot(
            colors,
            "codeweaver.git.untracked",
            "successForeground",
            rgb(133, 209, 148),
        );
        window.git_remote = slot(
            colors,
            "codeweaver.git.remote",
            "textLink.foreground",
            rgb(158, 179, 219),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kind_of_a_theme_is_taken_from_its_name() {
        assert_eq!(Kind::of_name("Dark Modern"), Kind::Dark);
        assert_eq!(Kind::of_name("Light Modern"), Kind::Light);
        assert_eq!(Kind::of_name("Dark High Contrast"), Kind::HighContrast);
        assert_eq!(Kind::of_name("CodeWeaver Dark"), Kind::Dark);
    }

    #[test]
    fn the_line_between_the_numbers_and_the_text_is_not_the_color_of_the_cursor() {
        // The line that separates the numbers of the lines from the text is a
        // line and not a cursor: with the color of the cursor it looks like a
        // cursor that is drawn on every line of the document.
        let window = Window::from_colors(&BTreeMap::new());
        assert_ne!(
            window.editor_gutter_separator_background, window.editor_cursor_foreground,
            "the separator must not be drawn in the color of the cursor"
        );
    }

    #[test]
    fn the_colors_of_the_text_are_the_color_of_the_kind() {
        let text = Text {
            keyword: Color::rgb(1.0, 0.0, 0.0),
            function: Color::rgb(0.0, 1.0, 0.0),
            type_: Color::rgb(0.0, 0.0, 1.0),
            string: Color::rgb(1.0, 1.0, 0.0),
            number: Color::rgb(1.0, 1.0, 0.0),
            comment: Color::rgb(1.0, 1.0, 0.0),
            operator: Color::rgb(1.0, 1.0, 0.0),
            punctuation: Color::rgb(1.0, 1.0, 0.0),
            constant: Color::rgb(1.0, 1.0, 0.0),
            variable: Color::rgb(1.0, 1.0, 0.0),
            property: Color::rgb(1.0, 1.0, 0.0),
            constructor: Color::rgb(1.0, 1.0, 0.0),
            label: Color::rgb(1.0, 1.0, 0.0),
            escape: Color::rgb(1.0, 1.0, 0.0),
            attribute: Color::rgb(1.0, 1.0, 0.0),
            module: Color::rgb(1.0, 1.0, 0.0),
        };
        assert_eq!(
            text.of_kind(HighlightKind::Keyword),
            Color::rgb(1.0, 0.0, 0.0)
        );
        assert_eq!(
            text.of_kind(HighlightKind::Function),
            Color::rgb(0.0, 1.0, 0.0)
        );
        assert_eq!(text.of_kind(HighlightKind::Type), Color::rgb(0.0, 0.0, 1.0));
    }
}
