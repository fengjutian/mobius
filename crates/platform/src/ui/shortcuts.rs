//! The keys of the commands, and the page that shows them.
//!
//! The page is the way **VS Code** shows the keys of the commands: a search
//! box at the top, and a list of the commands with the key each of them has.
//! The key of a command is changed on the page: the person clicks the key,
//! presses the new one, and the command has it from then on.
//!
//! The keys are not part of the settings of the editor. A setting says how
//! the editor looks; a key says how it is driven. VS Code keeps them apart
//! too — the keys live in `keybindings.json`, the settings in
//! `settings.json` — and so does this editor.

use codeweaver_render::{Color, FrameScene, Point, Rect, TextFamily, TextStyle};
use codeweaver_ui::TextMeasurer;

use crate::icons::{self, Icon};
use crate::rename::RenameBox;

/// One command of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The id of the command.
    pub command: String,
    /// The name of the command, for the person.
    pub title: String,
    /// The group the command is in.
    pub category: String,
    /// The key it has now, the way a person reads it.
    pub key: String,
}

/// The height of the row at the top of the page.
pub const HEADER_HEIGHT: f32 = 44.0;
/// The height of one command of the list.
pub const ROW_HEIGHT: f32 = 30.0;
/// The width of the chip that holds the key.
pub const CHIP_WIDTH: f32 = 220.0;
/// The height of the chip that holds the key.
pub const CHIP_HEIGHT: f32 = 24.0;

/// The page of the keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// Every command of the editor.
    rows: Vec<Row>,
    /// The text that is written in the search box.
    search: RenameBox,
    /// The commands that are shown now, as places in `rows`.
    shown: Vec<usize>,
    /// Which of the shown commands is picked.
    selected: usize,
    /// Whether the page is waiting for the key that is to be given.
    recording: bool,
}

impl Page {
    /// The page, with the commands of the editor.
    pub fn new(rows: Vec<Row>) -> Self {
        let shown = (0..rows.len()).collect();
        Page {
            rows,
            search: RenameBox::message("搜索键位"),
            shown,
            selected: 0,
            recording: false,
        }
    }

    /// The commands that are shown now.
    pub fn rows(&self) -> Vec<&Row> {
        self.shown
            .iter()
            .filter_map(|index| self.rows.get(*index))
            .collect()
    }

    /// The command that is picked.
    pub fn selected(&self) -> Option<&Row> {
        let index = self.shown.get(self.selected)?;
        self.rows.get(*index)
    }

    /// The place of the command that is picked, in the list that is shown.
    pub fn selected_index(&self) -> usize {
        self.selected
    }

    /// The text that is written in the search box.
    pub fn search(&self) -> &str {
        self.search.text()
    }

    /// Writes a letter in the search box.
    pub fn type_text(&mut self, text: &str) {
        self.search.type_text(text);
        self.filter();
    }

    /// Takes a letter back out of the search box.
    pub fn backspace(&mut self) {
        self.search.backspace();
        self.filter();
    }

    /// Empties the search box.
    pub fn clear_search(&mut self) {
        self.search.set_text("");
        self.filter();
    }

    /// Keeps the commands that hold what is written.
    ///
    /// The name of the command, its group and its id are all looked at: the
    /// person may look for a command by any of the three.
    fn filter(&mut self) {
        let needle = self.search.text().trim().to_lowercase();
        self.shown = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                if needle.is_empty() {
                    return true;
                }
                row.title.to_lowercase().contains(&needle)
                    || row.category.to_lowercase().contains(&needle)
                    || row.command.to_lowercase().contains(&needle)
            })
            .map(|(index, _)| index)
            .collect();
        self.selected = 0;
    }

    /// Moves the pick up or down.
    pub fn move_selection(&mut self, delta: isize) {
        if self.shown.is_empty() {
            self.selected = 0;
            return;
        }
        let count = self.shown.len() as isize;
        let next = self.selected as isize + delta;
        self.selected = next.clamp(0, count - 1) as usize;
    }

    /// Whether the page is waiting for the key that is to be given.
    pub fn recording(&self) -> bool {
        self.recording
    }

    /// Starts waiting for the key that goes to the command that is picked.
    pub fn begin_recording(&mut self) -> bool {
        if self.selected().is_none() {
            return false;
        }
        self.recording = true;
        true
    }

    /// Stops waiting for a key, and keeps the key the command had.
    pub fn cancel_recording(&mut self) {
        self.recording = false;
    }

    /// Gives the picked command the key that was pressed.
    pub fn set_key(&mut self, command: &str, key: &str) {
        for row in &mut self.rows {
            if row.command == command {
                row.key = key.to_owned();
            }
        }
        self.recording = false;
    }
}

/// Where the parts of the page are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// The row at the top, with the search box.
    pub header: Rect,
    /// The box the letters are written in.
    pub search: Rect,
    /// The list of the commands.
    pub list: Rect,
}

/// Where the parts of the page are, for a page that is drawn in `body`.
pub fn layout(body: Rect) -> Layout {
    let header = Rect::new(body.origin.x, body.origin.y, body.size.width, HEADER_HEIGHT);
    let search = Rect::new(
        body.origin.x + 24.0,
        body.origin.y + 9.0,
        (body.size.width * 0.5).clamp(240.0, 460.0),
        CHIP_HEIGHT,
    );
    let list = Rect::new(
        body.origin.x,
        header.max_y(),
        body.size.width,
        (body.max_y() - header.max_y()).max(1.0),
    );
    Layout {
        header,
        search,
        list,
    }
}

/// The row of one command of the list.
pub fn row_rect(list: Rect, index: usize) -> Rect {
    Rect::new(
        list.origin.x,
        list.origin.y + index as f32 * ROW_HEIGHT,
        list.size.width,
        ROW_HEIGHT,
    )
}

/// The chip that holds the key of one command.
pub fn chip_rect(list: Rect, index: usize) -> Rect {
    let row = row_rect(list, index);
    Rect::new(
        row.max_x() - 24.0 - CHIP_WIDTH,
        row.origin.y + (ROW_HEIGHT - CHIP_HEIGHT) / 2.0,
        CHIP_WIDTH,
        CHIP_HEIGHT,
    )
}

/// What is under the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The box the letters are written in.
    Search,
    /// The key of a command.
    Key(usize),
    /// Nothing.
    Nothing,
}

/// What is under the cursor.
pub fn hit(page: &Page, layout: &Layout, point: Point) -> Hit {
    if layout.search.contains(point) {
        return Hit::Search;
    }
    if layout.list.contains(point) {
        let index = ((point.y - layout.list.origin.y) / ROW_HEIGHT) as usize;
        if index >= page.rows().len() {
            return Hit::Nothing;
        }
        if chip_rect(layout.list, index).contains(point) {
            return Hit::Key(index);
        }
    }
    Hit::Nothing
}

/// The colors the page is drawn with.
///
/// The colors come from the theme that is in force, so that the page looks
/// the way the editor looks.
struct Colors {
    background: Color,
    foreground: Color,
    description: Color,
    input: Color,
    border: Color,
    placeholder: Color,
    picked: Color,
    accent: Color,
}

fn colors(theme: &crate::theme::Palette) -> Colors {
    let window = &theme.window;
    Colors {
        background: window.editor_background,
        foreground: window.foreground,
        description: window.description_foreground,
        input: window.input_background,
        border: window.input_border,
        placeholder: window.input_placeholder_foreground,
        picked: window.list_active_selection_background,
        accent: window.focus_border,
    }
}

/// Draws the page of the keys.
pub fn draw(
    scene: &mut FrameScene,
    viewport: Rect,
    body: Rect,
    page: &Page,
    measurer: &mut dyn TextMeasurer,
    theme: &crate::theme::Palette,
) {
    let layout = layout(body);
    let colors = colors(theme);
    scene.push_quad(body, colors.background, viewport);

    // The box the letters are written in.
    scene.push_quad(layout.search, colors.input, viewport);
    stroke(scene, viewport, layout.search, colors.border);
    let icon = Rect::new(
        layout.search.origin.x + 8.0,
        layout.search.origin.y + 5.0,
        14.0,
        14.0,
    );
    icons::draw(scene, viewport, icon, Icon::Search, colors.placeholder);
    let text = page.search();
    let shown = if text.is_empty() { "搜索键位" } else { text };
    let color = if text.is_empty() {
        colors.placeholder
    } else {
        colors.foreground
    };
    scene.push_text(
        shown.to_owned(),
        Rect::new(
            layout.search.origin.x + 30.0,
            layout.search.origin.y + 3.0,
            (layout.search.size.width - 36.0).max(1.0),
            CHIP_HEIGHT,
        ),
        TextStyle {
            clip: layout.search,
            color,
            font_size: 13.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );

    let rows = page.rows();
    for (index, row) in rows.iter().enumerate() {
        let rect = row_rect(layout.list, index);
        if rect.origin.y > layout.list.max_y() {
            break;
        }
        if index == page.selected_index() {
            scene.push_quad(
                Rect::new(rect.origin.x, rect.origin.y, rect.size.width, rect.size.height),
                colors.picked,
                viewport,
            );
        }
        let group_width = if row.category.is_empty() {
            0.0
        } else {
            measurer.measure(&row.category, 12.0).width
        };
        if !row.category.is_empty() {
            scene.push_text(
                row.category.clone(),
                Rect::new(rect.origin.x + 24.0, rect.origin.y + 6.0, group_width + 2.0, 18.0),
                TextStyle {
                    clip: viewport,
                    color: colors.description,
                    font_size: 12.0,
                    line_height: 16.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
        scene.push_text(
            row.title.clone(),
            Rect::new(
                rect.origin.x + 24.0 + group_width + 6.0,
                rect.origin.y + 5.0,
                (rect.size.width * 0.55 - group_width).max(20.0),
                20.0,
            ),
            TextStyle {
                clip: viewport,
                color: colors.foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );

        // The key of the command is in a chip on the right, the way VS Code
        // shows it.
        let chip = chip_rect(layout.list, index);
        scene.push_quad(chip, colors.input, viewport);
        stroke(scene, viewport, chip, colors.border);
        let waiting = page.recording() && index == page.selected_index();
        let key = if waiting {
            "按新的键…".to_owned()
        } else if row.key.is_empty() {
            "（没有键）".to_owned()
        } else {
            row.key.clone()
        };
        scene.push_text(
            key,
            Rect::new(
                chip.origin.x + 10.0,
                chip.origin.y + 3.0,
                (chip.size.width - 20.0).max(20.0),
                CHIP_HEIGHT,
            ),
            TextStyle {
                clip: chip,
                color: if waiting {
                    colors.accent
                } else {
                    colors.foreground
                },
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}

/// Draws the border of a box.
fn stroke(scene: &mut FrameScene, viewport: Rect, rect: Rect, color: Color) {
    let width = 1.0;
    scene.push_quad(
        Rect::new(rect.origin.x, rect.origin.y, rect.size.width, width),
        color,
        viewport,
    );
    scene.push_quad(
        Rect::new(rect.origin.x, rect.max_y() - width, rect.size.width, width),
        color,
        viewport,
    );
    scene.push_quad(
        Rect::new(rect.origin.x, rect.origin.y, width, rect.size.height),
        color,
        viewport,
    );
    scene.push_quad(
        Rect::new(rect.max_x() - width, rect.origin.y, width, rect.size.height),
        color,
        viewport,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Row> {
        vec![
            Row {
                command: "editor.format".to_owned(),
                title: "格式化文档".to_owned(),
                category: "编辑".to_owned(),
                key: "Alt+Shift+F".to_owned(),
            },
            Row {
                command: "editor.rename".to_owned(),
                title: "重命名".to_owned(),
                category: "编辑".to_owned(),
                key: "F2".to_owned(),
            },
            Row {
                command: "terminal.open".to_owned(),
                title: "打开终端".to_owned(),
                category: "终端".to_owned(),
                key: "Ctrl+`".to_owned(),
            },
        ]
    }

    #[test]
    fn the_page_lists_the_commands_of_the_editor() {
        let page = Page::new(rows());
        let titles: Vec<&str> = page.rows().iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, vec!["格式化文档", "重命名", "打开终端"]);
    }

    #[test]
    fn writing_in_the_search_box_narrows_the_list_down() {
        let mut page = Page::new(rows());
        page.type_text("终端");
        let titles: Vec<&str> = page.rows().iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, vec!["打开终端"]);
    }

    #[test]
    fn the_id_of_a_command_is_what_is_searched_for_too() {
        let mut page = Page::new(rows());
        page.type_text("editor.rename");
        assert_eq!(page.rows().len(), 1);
    }

    #[test]
    fn the_pick_walks_through_the_list() {
        let mut page = Page::new(rows());
        page.move_selection(1);
        assert_eq!(page.selected().unwrap().command, "editor.rename");
        page.move_selection(9);
        assert_eq!(page.selected().unwrap().command, "terminal.open");
    }

    #[test]
    fn the_key_of_the_picked_command_is_changed() {
        let mut page = Page::new(rows());
        page.begin_recording();
        assert!(page.recording());
        page.set_key("editor.rename", "F3");
        assert_eq!(page.rows()[1].key, "F3");
        assert!(!page.recording());
    }

    #[test]
    fn clicking_the_key_of_a_command_is_under_the_cursor() {
        let page = Page::new(rows());
        let body = Rect::new(0.0, 0.0, 1000.0, 700.0);
        let layout = layout(body);
        let chip = chip_rect(layout.list, 0);
        let point = Point {
            x: chip.origin.x + 10.0,
            y: chip.origin.y + 5.0,
        };
        assert_eq!(hit(&page, &layout, point), Hit::Key(0));
    }
}
