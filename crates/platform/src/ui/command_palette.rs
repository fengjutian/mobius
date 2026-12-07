//! The panel that lists the commands of the editor.
//!
//! It is opened with `Ctrl+Shift+P`, the way VS Code opens its own: the
//! panel shows every command the editor has, the person writes a few letters
//! to narrow the list down, and the command that is picked is run.
//!
//! Running a command from the panel is the same thing as pressing its key:
//! both go through the one place that knows what a command does.

use codeweaver_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
use codeweaver_ui::TextMeasurer;
use winit::keyboard::{Key, NamedKey};

use crate::commands::{Command, CommandRegistry, Context};
use crate::i18n::{self, Translator};
use crate::rename::RenameBox;
use crate::theme::Palette;
use crate::when::ContextKeys;

/// The width of the panel.
const WIDTH: f32 = 640.0;
/// The height of one command of the list.
const ITEM_HEIGHT: f32 = 24.0;
/// How many commands are shown at once.
const VISIBLE: usize = 10;
/// The padding around the list.
const PADDING: f32 = 8.0;
/// The height of the line the text is written in.
const HEADER_HEIGHT: f32 = 36.0;

/// What the panel wants the editor to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteCommand {
    /// Nothing.
    None,
    /// The panel is closed.
    Close,
    /// The command with that id is to be run.
    Run(String),
}

/// One command of the list.
#[derive(Clone, Debug)]
pub struct PaletteRow {
    /// The command itself.
    pub command: Command,
    /// Whether it can be used right now.
    pub enabled: bool,
}

/// The text of a command in the language of the interface.
///
/// A key that no language has gives the key itself back, and a key that only
/// the Chinese texts have gives the Chinese text. The title the command has
/// is the last resort: a command always has a name that a person can read.
fn translate(text: &str, fallback: &str) -> String {
    if text.starts_with("command.") {
        return fallback.to_owned();
    }
    text.to_owned()
}

/// The panel that lists the commands of the editor.
pub struct CommandPalette {
    /// The text that is written to narrow the list down.
    input: RenameBox,
    /// Every command that is on offer.
    rows: Vec<PaletteRow>,
    /// The rows that are shown now, as places in `rows`.
    shown: Vec<usize>,
    /// Which of the shown rows is picked.
    selected: usize,
    /// The commands that were used lately, the newest first.
    ///
    /// They come before the others when nothing has been written: the person
    /// reaches for the same command every day.
    recent: Vec<String>,
}

impl CommandPalette {
    /// Opens the panel with the commands that the editor has.
    ///
    /// The commands are shown in groups, the way a person reads them: the
    /// group of the command comes first, and the title of the command inside
    /// the group.
    ///
    /// The titles and the groups are **translated** into the language of the
    /// interface, so that the panel is looked for in the language it is
    /// written in. A command whose title has no translation keeps the title
    /// it has.
    pub fn open(
        registry: &CommandRegistry,
        context: &Context,
        keys: &ContextKeys,
        translator: &Translator,
        recent: &[String],
    ) -> Self {
        let mut rows: Vec<PaletteRow> = registry
            .all()
            .iter()
            .map(|command| {
                let mut command = command.clone();
                command.title = translate(translator.t(&i18n::command_key(&command.id)), &command.title);
                command.category =
                    translate(translator.t(&i18n::category_key(&command.category)), &command.category);
                PaletteRow {
                    enabled: command.when.allows_with(context, keys),
                    command,
                }
            })
            .collect();
        rows.sort_by(|left, right| {
            left.command
                .category
                .cmp(&right.command.category)
                .then_with(|| left.command.title.cmp(&right.command.title))
        });
        let mut palette = Self {
            input: RenameBox::message("命令"),
            rows,
            shown: Vec::new(),
            selected: 0,
            recent: recent.to_vec(),
        };
        // The commands that were used lately come first.
        palette.shown = palette.in_the_order_of_use();
        palette
    }

    /// The commands that are shown now.
    pub fn rows(&self) -> Vec<&PaletteRow> {
        self.shown
            .iter()
            .filter_map(|index| self.rows.get(*index))
            .collect()
    }

    pub fn command_at(&self, point: Point, viewport: Rect) -> Option<&Command> {
        let panel = panel_rect(viewport, self.shown.len());
        if !panel.contains(point) {
            return None;
        }
        let y = point.y - panel.origin.y - PADDING - HEADER_HEIGHT;
        if y < 0.0 {
            return None;
        }
        let row = (y / ITEM_HEIGHT) as usize;
        if row >= VISIBLE {
            return None;
        }
        let entry = self.rows.get(*self.shown.get(row)?)?;
        entry.enabled.then_some(&entry.command)
    }

    /// Which of the shown commands is picked.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The command that is picked.
    pub fn selected_command(&self) -> Option<&Command> {
        self.shown
            .get(self.selected)
            .and_then(|index| self.rows.get(*index))
            .map(|row| &row.command)
    }

    /// The command at that place in the list.
    ///
    /// A click gives a place on the screen; the panel turns it into a place
    /// in the list with [`row_at`] and then asks for the command.
    pub fn command_at_row(&self, row: usize) -> Option<&Command> {
        self.shown
            .get(row)
            .and_then(|index| self.rows.get(*index))
            .map(|entry| &entry.command)
    }

    /// Puts the text in the box and keeps the commands that hold it.
    ///
    /// The quick open uses the panel as the list of its commands: the text is
    /// what is written in the box of the picker, without the `>` in front of
    /// it.
    pub fn set_the_text(&mut self, text: &str) {
        self.input.set_text(text);
        self.filter();
    }

    /// The text that is written in the box.
    pub fn input(&self) -> &RenameBox {
        &self.input
    }

    /// Puts composed text into the box.
    ///
    /// A machine with a Chinese input method does not send the letters one by
    /// one: it sends the text that was composed. The text goes into the box
    /// of the panel, the way it goes into the other boxes of the editor, and
    /// the list follows it.
    pub fn type_text(&mut self, text: &str) {
        self.input.type_text(text);
        self.filter();
    }

    /// Whether the panel has any command to show.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Gives a key to the panel.
    pub fn handle_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
        control: bool,
    ) -> PaletteCommand {
        match key {
            Key::Named(NamedKey::Escape) => return PaletteCommand::Close,
            Key::Named(NamedKey::Enter) => {
                let Some(command) = self.selected_command() else {
                    return PaletteCommand::None;
                };
                return PaletteCommand::Run(command.id.clone());
            }
            Key::Named(NamedKey::ArrowDown) => {
                self.select_next();
                return PaletteCommand::None;
            }
            Key::Named(NamedKey::ArrowUp) => {
                self.select_previous();
                return PaletteCommand::None;
            }
            _ => {}
        }
        // Everything else goes into the box: the list follows the text.
        self.input.handle_key(key, text, control);
        self.filter();
        PaletteCommand::None
    }

    /// Keeps the commands that hold what is written.
    ///
    /// The case of the letters does not count: `for` finds「格式化」as well
    /// as `FOR`. The group is looked at too: the name of an extension finds
    /// the commands of that extension.
    ///
    /// The letters of the word do not have to stand next to each other:
    /// `fb` finds `formatBar`, the way VS Code finds it. The command that
    /// matches the word best comes first, and the commands that were used
    /// lately come before the others when nothing has been written.
    fn filter(&mut self) {
        let needle = self.input.text().trim();
        if needle.is_empty() {
            // Nothing has been written: the commands that were used lately
            // come first, and the rest keep the order of their groups.
            self.shown = self.in_the_order_of_use();
            self.selected = 0;
            return;
        }
        let mut scored: Vec<(i32, usize)> = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                let score = crate::fuzzy::the_best_score_of(
                    [
                        row.command.title.as_str(),
                        row.command.id.as_str(),
                        row.command.category.as_str(),
                    ],
                    needle,
                )?;
                Some((score, index))
            })
            .collect();
        // The sort is stable: the commands that match the word equally well
        // keep the order of their groups.
        scored.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
        self.shown = scored.into_iter().map(|(_, index)| index).collect();
        self.selected = 0;
    }

    /// The commands in the order they are shown when nothing has been written.
    ///
    /// The commands that were used lately come first, the newest first. The
    /// rest keep the order of their groups.
    fn in_the_order_of_use(&self) -> Vec<usize> {
        let mut order: Vec<usize> = Vec::with_capacity(self.rows.len());
        for id in &self.recent {
            if let Some(index) = self.rows.iter().position(|row| &row.command.id == id)
                && !order.contains(&index)
            {
                order.push(index);
            }
        }
        for index in 0..self.rows.len() {
            if !order.contains(&index) {
                order.push(index);
            }
        }
        order
    }

    /// Picks the command after this one.
    pub fn select_next(&mut self) {
        if self.shown.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.shown.len();
    }

    /// Picks the command before this one.
    pub fn select_previous(&mut self) {
        if self.shown.is_empty() {
            return;
        }
        self.selected = if self.selected == 0 {
            self.shown.len() - 1
        } else {
            self.selected - 1
        };
    }
}

fn panel_rect(viewport: Rect, rows: usize) -> Rect {
    let width = WIDTH.min(viewport.size.width - 40.0).max(200.0).min(viewport.size.width);
    let height = HEADER_HEIGHT + rows.min(VISIBLE) as f32 * ITEM_HEIGHT + PADDING * 2.0;
    Rect::new(
        viewport.origin.x + (viewport.size.width - width) / 2.0,
        viewport.origin.y + 32.0,
        width,
        height,
    )
}

/// Draws the panel over the window.
///
/// The panel covers the window: it is what the person is looking at, and the
/// text behind it is not.
pub fn draw(
    scene: &mut FrameScene,
    viewport: Rect,
    palette: &CommandPalette,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    // The ground of the panel: it covers the whole window.
    scene.push_quad(viewport, theme.window.panel_background, viewport);

    let rows = palette.rows();
    let panel = panel_rect(viewport, rows.len());
    scene.push_quad(panel, theme.window.quick_input_background, viewport);
    // The line on the top of the box: it says that the box has the focus.
    scene.push_quad(
        Rect::new(panel.origin.x, panel.origin.y, panel.size.width, 2.0),
        theme.window.focus_border,
        viewport,
    );

    // The line the text is written in.
    let header = Rect::new(
        panel.origin.x + PADDING,
        panel.origin.y + PADDING,
        panel.size.width - PADDING * 2.0,
        HEADER_HEIGHT,
    );
    let label = "命令";
    let label_width = measurer.measure(label, 13.0).width;
    scene.push_text(
        label.to_owned(),
        Rect::new(
            header.origin.x,
            header.origin.y + 6.0,
            label_width + 4.0,
            20.0,
        ),
        TextStyle {
            clip: viewport,
            // The name of the box is said in the quiet colour of the theme.
            color: theme.window.description_foreground,
            font_size: 13.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );
    let text = palette.input().text();
    let shown_text = if text.is_empty() { "（还没有写）" } else { text };
    scene.push_text(
        shown_text.to_owned(),
        Rect::new(
            header.origin.x + label_width + 8.0,
            header.origin.y + 4.0,
            (header.size.width - label_width - 16.0).max(1.0),
            24.0,
        ),
        TextStyle {
            clip: header,
            color: if text.is_empty() {
                // The text that is not written yet is a hint, not a text.
                theme.window.input_placeholder_foreground
            } else {
                theme.window.input_foreground
            },
            font_size: 14.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );

    // The commands.
    draw_rows(
        scene,
        viewport,
        panel,
        &rows,
        palette.selected,
        panel.origin.y + PADDING + HEADER_HEIGHT,
        measurer,
        theme,
    );
}

/// Draws the commands of a list.
///
/// The rows stand under a box: the panel of the commands draws them under
/// its own header, and the picker of the files draws them when the box asks
/// for commands. The rows are drawn over the text of the window, because the
/// picker floats over the document.
#[allow(clippy::too_many_arguments)]
pub fn draw_rows(
    scene: &mut FrameScene,
    viewport: Rect,
    panel: Rect,
    rows: &[&PaletteRow],
    selected: usize,
    first_y: f32,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    for (index, row) in rows.iter().take(VISIBLE).enumerate() {
        let y = first_y + index as f32 * ITEM_HEIGHT;
        if index == selected {
            // The row that is picked is the one that stands out.
            scene.push_overlay_quad(
                Rect::new(panel.origin.x, y, panel.size.width, ITEM_HEIGHT),
                theme.window.quick_input_list_focus_background,
                viewport,
            );
        }
        // A command that cannot be used is drawn dim: it is there, but it is
        // not for now.
        let color = if row.enabled {
            theme.window.list_foreground
        } else {
            theme.window.text_faint
        };
        // The group the command belongs to is written before its name: the
        // person sees which group the command is in — for a command of an
        // extension, that group is the name of the extension.
        let left = panel.origin.x + PADDING + 4.0;
        let group = row.command.category.clone();
        let group_width = if group.is_empty() {
            0.0
        } else {
            measurer.measure(&group, 12.0).width
        };
        if !group.is_empty() {
            scene.push_overlay_text(
                group,
                Rect::new(left, y + 5.0, group_width + 2.0, 16.0),
                TextStyle {
                    clip: viewport,
                    color: theme.window.description_foreground,
                    font_size: 12.0,
                    line_height: 16.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
        scene.push_overlay_text(
            row.command.title.clone(),
            Rect::new(
                left + group_width + if group_width > 0.0 { 6.0 } else { 0.0 },
                y + 2.0,
                (panel.size.width * 0.7 - group_width).max(20.0),
                ITEM_HEIGHT,
            ),
            TextStyle {
                clip: viewport,
                color,
                font_size: 14.0,
                line_height: 20.0,
                family: TextFamily::SansSerif,
            },
        );
        if let Some(keybinding) = row.command.keybinding.as_ref() {
            let keys = keybinding.text();
            let width = measurer.measure(&keys, 12.0).width;
            scene.push_overlay_text(
                keys,
                Rect::new(
                    panel.origin.x + panel.size.width - width - PADDING - 4.0,
                    y + 4.0,
                    width + 2.0,
                    18.0,
                ),
                TextStyle {
                    clip: viewport,
                    // The keys of the command are said quietly: they are the
                    // detail of the command, not the command itself.
                    color: theme.window.description_foreground,
                    font_size: 12.0,
                    line_height: 16.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{When};

    fn registry() -> CommandRegistry {
        let mut registry = CommandRegistry::new();
        registry
            .register(
                Command::new("editor.format", "格式化文档", "编辑")
                    .with_key("alt+shift+f")
                    .expect("the key is read"),
            )
            .expect("the command is added");
        registry
            .register(
                Command::new("editor.rename", "重命名", "编辑").when(When::HasNameAtCaret),
            )
            .expect("the command is added");
        registry
            .register(
                Command::new("terminal.open", "打开终端", "终端")
                    .with_key("ctrl+shift+t")
                    .expect("the key is read"),
            )
            .expect("the command is added");
        registry
    }

    /// The translator the tests use: the language of the editor itself.
    fn translator() -> Translator {
        Translator::new(i18n::Locale::ZhCn)
    }

    #[test]
    fn the_panel_lists_the_commands_of_the_editor() {
        let palette = CommandPalette::open(&registry(), &Context::default(), &ContextKeys::new(), &translator(), &[]);
        let titles: Vec<&str> = palette
            .rows()
            .into_iter()
            .map(|row| row.command.title.as_str())
            .collect();
        // The commands are shown in groups: the group comes first, and the
        // title inside the group.
        assert_eq!(titles, vec!["打开终端", "格式化文档", "重命名"]);
    }

    #[test]
    fn writing_in_the_box_narrows_the_list_down() {
        let mut palette = CommandPalette::open(&registry(), &Context::default(), &ContextKeys::new(), &translator(), &[]);
        for letter in ["t", "e", "r"] {
            palette.handle_key(&Key::Character(letter), Some(letter), false);
        }
        let titles: Vec<&str> = palette
            .rows()
            .iter()
            .map(|row| row.command.title.as_str())
            .collect();
        assert_eq!(titles, vec!["打开终端"]);
    }

    #[test]
    fn the_letters_are_matched_without_the_case_counting() {
        let mut palette = CommandPalette::open(&registry(), &Context::default(), &ContextKeys::new(), &translator(), &[]);
        palette.handle_key(&Key::Character("F"), Some("F"), false);
        let titles: Vec<&str> = palette
            .rows()
            .iter()
            .map(|row| row.command.title.as_str())
            .collect();
        assert_eq!(titles, vec!["格式化文档"]);
    }

    #[test]
    fn a_command_that_cannot_be_used_is_still_listed() {
        let palette = CommandPalette::open(&registry(), &Context::default(), &ContextKeys::new(), &translator(), &[]);
        let rename = palette
            .rows()
            .into_iter()
            .find(|row| row.command.id == "editor.rename")
            .expect("the command is listed");
        assert!(!rename.enabled, "there is no name at the caret");
    }

    #[test]
    fn the_enter_key_runs_the_command_that_is_picked() {
        let mut palette = CommandPalette::open(&registry(), &Context::default(), &ContextKeys::new(), &translator(), &[]);
        // The first command of the list is picked: the down key takes the
        // next one.
        palette.handle_key(&Key::<&str>::Named(NamedKey::ArrowDown), None, false);
        let command = palette.handle_key(&Key::<&str>::Named(NamedKey::Enter), None, false);
        assert_eq!(command, PaletteCommand::Run("editor.format".to_owned()));
    }

    #[test]
    fn the_group_of_a_command_is_what_is_written_to_find_it() {
        let mut palette = CommandPalette::open(&registry(), &Context::default(), &ContextKeys::new(), &translator(), &[]);
        // The group is part of what the panel looks for: the name of an
        // extension finds the commands of that extension.
        for letter in ["终", "端"] {
            palette.handle_key(&Key::Character(letter), Some(letter), false);
        }
        let titles: Vec<&str> = palette
            .rows()
            .iter()
            .map(|row| row.command.title.as_str())
            .collect();
        assert_eq!(titles, vec!["打开终端"]);
    }

    #[test]
    fn the_group_of_a_command_is_carried_by_its_row() {
        let palette = CommandPalette::open(&registry(), &Context::default(), &ContextKeys::new(), &translator(), &[]);
        let row = palette
            .rows()
            .into_iter()
            .find(|row| row.command.id == "editor.format")
            .expect("the command is listed");
        assert_eq!(row.command.category, "编辑", "the group is in the row");
    }

    #[test]
    fn the_escape_key_closes_the_panel() {
        let mut palette = CommandPalette::open(&registry(), &Context::default(), &ContextKeys::new(), &translator(), &[]);
        assert_eq!(
            palette.handle_key(&Key::<&str>::Named(NamedKey::Escape), None, false),
            PaletteCommand::Close
        );
    }

    #[test]
    fn the_letters_of_the_word_may_stand_apart() {
        let mut palette = CommandPalette::open(&registry(), &Context::default(), &ContextKeys::new(), &translator(), &[]);
        // The word is in the id of the command, spread over it: `fmt` finds
        // `editor.format`, the way VS Code finds it.
        for letter in ["f", "m", "t"] {
            palette.handle_key(&Key::Character(letter), Some(letter), false);
        }
        let ids: Vec<&str> = palette
            .rows()
            .iter()
            .map(|row| row.command.id.as_str())
            .collect();
        assert_eq!(ids, vec!["editor.format"]);
    }

    #[test]
    fn the_commands_that_were_used_lately_come_first() {
        let palette = CommandPalette::open(
            &registry(),
            &Context::default(),
            &ContextKeys::new(),
            &translator(),
            &["editor.rename".to_owned()],
        );
        let ids: Vec<&str> = palette
            .rows()
            .iter()
            .map(|row| row.command.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec!["editor.rename", "terminal.open", "editor.format"],
            "the command that was used lately comes first, the rest keep the order of their groups"
        );
    }
}
