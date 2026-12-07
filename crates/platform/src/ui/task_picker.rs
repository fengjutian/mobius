//! The picker of the tasks of the project.
//!
//! It is opened by the "run the task" command and shows the tasks that the
//! file of the tasks says, the way VS Code shows them in its own quick pick:
//! the name of the task, what it does, and the person writes a few letters to
//! narrow the list down.

use codeweaver_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
use codeweaver_ui::TextMeasurer;
use winit::keyboard::{Key, NamedKey};

use crate::rename::RenameBox;
use crate::theme::Palette;

/// The width of the picker.
const WIDTH: f32 = 640.0;
/// The height of one task of the list.
const ITEM_HEIGHT: f32 = 24.0;
/// How many tasks are shown at once.
const VISIBLE: usize = 10;
/// The padding around the list.
const PADDING: f32 = 8.0;
/// The height of the line the text is written in.
const HEADER_HEIGHT: f32 = 36.0;

/// What the picker wants the editor to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerCommand {
    /// Nothing.
    None,
    /// The picker is closed.
    Close,
    /// The task with that number is to be run.
    Run(usize),
}

/// One task of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRow {
    /// The name of the task.
    pub label: String,
    /// What the task does, shown on the right.
    pub detail: String,
    /// Whether the task can be run.
    ///
    /// A task of a kind that only an extension knows is shown, but it cannot
    /// be run: the person has to know that it is there.
    pub runnable: bool,
}

/// The picker of the tasks.
pub struct TaskPicker {
    /// The text that is written to narrow the list down.
    input: RenameBox,
    /// Every task that is on offer.
    rows: Vec<TaskRow>,
    /// The rows that are shown now, as places in `rows`.
    shown: Vec<usize>,
    /// Which of the shown rows is picked.
    selected: usize,
}

impl TaskPicker {
    /// Opens the picker with the tasks that are on offer.
    pub fn open(rows: Vec<TaskRow>) -> Self {
        let mut picker = Self {
            input: RenameBox::message("任务"),
            rows,
            shown: Vec::new(),
            selected: 0,
        };
        picker.filter();
        picker
    }

    /// The tasks that are shown now.
    pub fn rows(&self) -> Vec<&TaskRow> {
        self.shown
            .iter()
            .filter_map(|index| self.rows.get(*index))
            .collect()
    }

    /// Which of the shown tasks is picked.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The task that is picked.
    pub fn selected_task(&self) -> Option<&TaskRow> {
        self.shown
            .get(self.selected)
            .and_then(|index| self.rows.get(*index))
    }

    /// The number of the task that is picked, as a place in every task.
    pub fn the_number_of_the_picked(&self) -> Option<usize> {
        self.shown.get(self.selected).copied()
    }

    /// The task at that place in the list.
    pub fn task_at_row(&self, row: usize) -> Option<&TaskRow> {
        self.shown
            .get(row)
            .and_then(|index| self.rows.get(*index))
    }

    /// The task that is at that place on the screen.
    pub fn task_at(&self, point: Point, viewport: Rect) -> Option<usize> {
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
        let number = self.shown.get(row)?;
        self.rows.get(*number).filter(|task| task.runnable).map(|_| *number)
    }

    /// Whether the picker has any task to show.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The text that is written in the box.
    pub fn input(&self) -> &RenameBox {
        &self.input
    }

    /// Gives a key to the picker.
    pub fn handle_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
        control: bool,
    ) -> PickerCommand {
        match key {
            Key::Named(NamedKey::Escape) => return PickerCommand::Close,
            Key::Named(NamedKey::Enter) => {
                let Some(number) = self.the_number_of_the_picked() else {
                    return PickerCommand::None;
                };
                if !self.rows[number].runnable {
                    return PickerCommand::None;
                }
                return PickerCommand::Run(number);
            }
            Key::Named(NamedKey::ArrowDown) => {
                self.select_next();
                return PickerCommand::None;
            }
            Key::Named(NamedKey::ArrowUp) => {
                self.select_previous();
                return PickerCommand::None;
            }
            _ => {}
        }
        // Everything else goes into the box: the list follows the text.
        self.input.handle_key(key, text, control);
        self.filter();
        PickerCommand::None
    }

    /// Keeps the tasks that hold what is written.
    ///
    /// The case of the letters does not count, and the letters of the word do
    /// not have to stand next to each other: the way the commands are found
    /// is the way the tasks are found.
    fn filter(&mut self) {
        let needle = self.input.text().trim();
        if needle.is_empty() {
            self.shown = (0..self.rows.len()).collect();
            self.selected = 0;
            return;
        }
        let mut scored: Vec<(i32, usize)> = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                let score =
                    crate::fuzzy::the_best_score_of([row.label.as_str(), row.detail.as_str()], needle)?;
                Some((score, index))
            })
            .collect();
        scored.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
        self.shown = scored.into_iter().map(|(_, index)| index).collect();
        self.selected = 0;
    }

    /// Picks the task after this one.
    pub fn select_next(&mut self) {
        if self.shown.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.shown.len();
    }

    /// Picks the task before this one.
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

/// Where the picker sits on the screen.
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

/// Draws the picker over the window.
pub fn draw(
    scene: &mut FrameScene,
    viewport: Rect,
    picker: &TaskPicker,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    // The ground of the panel: it covers the whole window.
    scene.push_quad(viewport, theme.window.panel_background, viewport);

    let rows = picker.rows();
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
    let label = "任务";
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
            color: theme.window.description_foreground,
            font_size: 13.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );
    let text = picker.input().text();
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
                theme.window.input_placeholder_foreground
            } else {
                theme.window.input_foreground
            },
            font_size: 14.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );

    // The tasks.
    for (index, row) in rows.iter().take(VISIBLE).enumerate() {
        let y = panel.origin.y + PADDING + HEADER_HEIGHT + index as f32 * ITEM_HEIGHT;
        if index == picker.selected() {
            // The row that is picked is the one that stands out.
            scene.push_overlay_quad(
                Rect::new(panel.origin.x, y, panel.size.width, ITEM_HEIGHT),
                theme.window.quick_input_list_focus_background,
                viewport,
            );
        }
        let color = if row.runnable {
            theme.window.list_foreground
        } else {
            theme.window.text_faint
        };
        let left = panel.origin.x + PADDING + 4.0;
        scene.push_overlay_text(
            row.label.clone(),
            Rect::new(left, y + 2.0, (panel.size.width * 0.6).max(20.0), ITEM_HEIGHT),
            TextStyle {
                clip: viewport,
                color,
                font_size: 14.0,
                line_height: 20.0,
                family: TextFamily::SansSerif,
            },
        );
        if !row.detail.is_empty() {
            let width = measurer.measure(&row.detail, 12.0).width;
            scene.push_overlay_text(
                row.detail.clone(),
                Rect::new(
                    panel.max_x() - PADDING - width - 4.0,
                    y + 4.0,
                    width + 2.0,
                    18.0,
                ),
                TextStyle {
                    clip: viewport,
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

    /// A picker with two tasks.
    fn picker() -> TaskPicker {
        TaskPicker::open(vec![
            TaskRow {
                label: "build".to_owned(),
                detail: "cargo build".to_owned(),
                runnable: true,
            },
            TaskRow {
                label: "test".to_owned(),
                detail: "cargo test".to_owned(),
                runnable: true,
            },
        ])
    }

    #[test]
    fn the_tasks_are_shown_in_the_order_they_are_written_in() {
        let picker = picker();
        let rows = picker.rows();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].label, "build");
        assert_eq!(rows[1].label, "test");
        assert_eq!(picker.selected(), 0);
    }

    #[test]
    fn the_up_and_down_keys_walk_through_the_tasks() {
        let mut picker = picker();
        picker.handle_key(&Key::Named(NamedKey::ArrowDown), None, false);
        assert_eq!(picker.selected(), 1);
        picker.handle_key(&Key::Named(NamedKey::ArrowDown), None, false);
        assert_eq!(picker.selected(), 0, "the list goes round");
        picker.handle_key(&Key::Named(NamedKey::ArrowUp), None, false);
        assert_eq!(picker.selected(), 1);
    }

    #[test]
    fn what_is_written_narrows_the_list_down() {
        let mut picker = picker();
        picker.handle_key(&Key::Character("b"), Some("b"), false);
        assert_eq!(picker.rows().len(), 1);
        assert_eq!(picker.rows()[0].label, "build");
    }

    #[test]
    fn the_task_that_is_picked_is_the_one_that_is_run() {
        let mut picker = picker();
        picker.handle_key(&Key::Named(NamedKey::ArrowDown), None, false);
        let command = picker.handle_key(&Key::Named(NamedKey::Enter), None, false);
        assert_eq!(command, PickerCommand::Run(1));
    }

    #[test]
    fn a_task_that_cannot_be_run_is_not_run() {
        let mut picker = TaskPicker::open(vec![TaskRow {
            label: "npm: build".to_owned(),
            detail: "只有扩展知道这种任务".to_owned(),
            runnable: false,
        }]);
        let command = picker.handle_key(&Key::Named(NamedKey::Enter), None, false);
        assert_eq!(command, PickerCommand::None);
    }

    #[test]
    fn the_escape_key_closes_the_picker() {
        let mut picker = picker();
        let command = picker.handle_key(&Key::Named(NamedKey::Escape), None, false);
        assert_eq!(command, PickerCommand::Close);
    }
}
