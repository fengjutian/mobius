//! The picker of the terminal profiles.
//!
//! It is opened by the "select the default profile" command and shows the
//! shells that are on offer, the way VS Code shows them: the name of the
//! profile, the program behind it, and the person writes a few letters to
//! narrow the list down.
//!
//! The profiles the person wrote come first, and the ones the editor found
//! come after: a shell that was found by the editor is a suggestion, and it
//! is said to be one.

use codeweaver_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
use codeweaver_ui::TextMeasurer;
use winit::keyboard::{Key, NamedKey};

use crate::rename::RenameBox;
use crate::theme::Palette;

/// The width of the picker.
const WIDTH: f32 = 560.0;
/// The height of one profile of the list.
const ITEM_HEIGHT: f32 = 24.0;
/// How many profiles are shown at once.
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
    /// The profile with that number is picked.
    Choose(usize),
}

/// One profile of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileRow {
    /// The name of the profile.
    pub label: String,
    /// The program behind it, shown on the right.
    pub detail: String,
    /// Whether it is the one that is used now.
    pub current: bool,
    /// Whether the editor found the program itself.
    pub detected: bool,
}

/// The picker of the profiles.
pub struct ProfilePicker {
    /// What the picker is for, said at the top of the box.
    title: String,
    /// The text that is written to narrow the list down.
    input: RenameBox,
    /// Every profile that is on offer.
    rows: Vec<ProfileRow>,
    /// The rows that are shown now, as places in `rows`.
    shown: Vec<usize>,
    /// Which of the shown rows is picked.
    selected: usize,
}

impl ProfilePicker {
    /// Opens the picker with the profiles that are on offer.
    pub fn open(title: &str, rows: Vec<ProfileRow>) -> Self {
        let mut picker = Self {
            title: title.to_owned(),
            input: RenameBox::message("终端 profile"),
            rows,
            shown: Vec::new(),
            selected: 0,
        };
        picker.filter();
        picker
    }

    /// The profiles that are shown now.
    pub fn rows(&self) -> Vec<&ProfileRow> {
        self.shown
            .iter()
            .filter_map(|index| self.rows.get(*index))
            .collect()
    }

    /// Which of the shown profiles is picked.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The number of the profile that is picked, as a place in every
    /// profile.
    pub fn the_number_of_the_picked(&self) -> Option<usize> {
        self.shown.get(self.selected).copied()
    }

    /// The profile at that place on the screen.
    pub fn profile_at(&self, point: Point, viewport: Rect) -> Option<usize> {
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
        self.shown.get(row).copied()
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
                return PickerCommand::Choose(number);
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

    /// Keeps the profiles that hold what is written.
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

    /// Picks the profile after this one.
    pub fn select_next(&mut self) {
        if self.shown.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.shown.len();
    }

    /// Picks the profile before this one.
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
    picker: &ProfilePicker,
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
    let label = picker.title.clone();
    let label_width = measurer.measure(&label, 13.0).width;
    scene.push_text(
        label,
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

    // The profiles.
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
        // The profile that is used now is said out loud: a person who
        // picks another one has to know which one it was.
        let name = if row.current {
            format!("{}（现在用的）", row.label)
        } else {
            row.label.clone()
        };
        let color = if row.current {
            theme.window.text_strong
        } else {
            theme.window.list_foreground
        };
        let left = panel.origin.x + PADDING + 4.0;
        scene.push_overlay_text(
            name,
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
            let detail = if row.detected {
                format!("{}（自动找到的）", row.detail)
            } else {
                row.detail.clone()
            };
            let width = measurer.measure(&detail, 12.0).width;
            scene.push_overlay_text(
                detail,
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

    /// A key that the window names.
    fn named(key: NamedKey) -> Key<&'static str> {
        Key::Named(key)
    }

    /// A picker with two profiles.
    fn picker() -> ProfilePicker {
        ProfilePicker::open(
            "默认终端",
            vec![
                ProfileRow {
                    label: "PowerShell".to_owned(),
                    detail: "powershell.exe".to_owned(),
                    current: true,
                    detected: false,
                },
                ProfileRow {
                    label: "Git Bash".to_owned(),
                    detail: "C:\\bin\\bash.exe".to_owned(),
                    current: false,
                    detected: true,
                },
            ],
        )
    }

    #[test]
    fn the_profiles_are_shown_in_the_order_they_are_given_in() {
        let picker = picker();
        let rows = picker.rows();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].label, "PowerShell");
        assert_eq!(rows[1].label, "Git Bash");
        assert_eq!(picker.selected(), 0);
    }

    #[test]
    fn the_up_and_down_keys_walk_through_the_profiles() {
        let mut picker = picker();
        picker.handle_key(&named(NamedKey::ArrowDown), None, false);
        assert_eq!(picker.selected(), 1);
        picker.handle_key(&named(NamedKey::ArrowUp), None, false);
        assert_eq!(picker.selected(), 0);
    }

    #[test]
    fn what_is_written_narrows_the_list_down() {
        let mut picker = picker();
        picker.handle_key(&Key::Character("g"), Some("g"), false);
        assert_eq!(picker.rows().len(), 1);
        assert_eq!(picker.rows()[0].label, "Git Bash");
    }

    #[test]
    fn the_profile_that_is_picked_is_the_one_that_is_chosen() {
        let mut picker = picker();
        picker.handle_key(&named(NamedKey::ArrowDown), None, false);
        assert_eq!(
            picker.handle_key(&named(NamedKey::Enter), None, false),
            PickerCommand::Choose(1)
        );
    }

    #[test]
    fn the_escape_key_closes_the_picker() {
        let mut picker = picker();
        assert_eq!(
            picker.handle_key(&named(NamedKey::Escape), None, false),
            PickerCommand::Close
        );
    }
}
