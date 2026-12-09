//! The things the server offers to do about a place in the document.
//!
//! The list floats under the caret, the way the list of completions does.
//! Nothing is changed until the user has picked one of them: a list of
//! things that the editor does on its own is a list of surprises.
//!
//! The things the server offers come in groups — a quick fix, a
//! refactoring, a source action — and the list says which group every
//! thing belongs to. A thing the server cannot do says why: it is shown,
//! but it cannot be picked.

use codeweaver_lsp::protocol::CodeAction;
use codeweaver_render::{FrameScene, Rect, TextFamily, TextStyle};
use codeweaver_ui::TextMeasurer;

use crate::theme::Palette;

/// The width of the list.
const WIDTH: f32 = 440.0;
/// The height of one item of the list.
const ITEM_HEIGHT: f32 = 26.0;
/// The height of the name of a group.
const GROUP_HEIGHT: f32 = 20.0;
/// How many items are shown at once.
const VISIBLE: usize = 8;
/// The padding around the items.
const PADDING: f32 = 6.0;

/// The kinds of things the server is asked about.
///
/// The server is free to answer with the things of these kinds only, so the
/// kinds are named: a server that offers only quick fixes is asked for quick
/// fixes and gets them.
pub const THE_KINDS: [&str; 3] = ["quickfix", "refactor", "source"];

/// The kinds of the quick fixes.
///
/// The quick fix is asked for on its own: the list that comes back then holds
/// only the small repairs, and not the bigger things that change the code
/// around it.
pub const THE_QUICK_FIX_KINDS: [&str; 1] = ["quickfix"];

/// The kinds of the refactorings.
///
/// The refactoring is asked for on its own, for the same reason the quick
/// fix is.
pub const THE_REFACTOR_KINDS: [&str; 1] = ["refactor"];

/// The things the server offers, and the one that is picked.
pub struct ActionPopup {
    actions: Vec<CodeAction>,
    /// Which one is picked, counted from the first one.
    selected: usize,
    /// The rows of the list: the name of a group, and the things under it.
    rows: Vec<Row>,
}

/// One row of the list.
pub enum Row {
    /// The name of a group of things.
    Group(String),
    /// A thing the server offers, by its place in the list of the things.
    Action(usize),
}

impl Row {
    /// How tall the row is.
    fn height(&self) -> f32 {
        match self {
            Row::Group(_) => GROUP_HEIGHT,
            Row::Action(_) => ITEM_HEIGHT,
        }
    }
}

/// The group a thing belongs to.
///
/// The kind of a thing is written like `quickfix.something`: the part
/// before the first dot says what kind of thing it is, and that is the
/// group the things are shown in.
pub fn group_of(action: &CodeAction) -> &str {
    action
        .kind
        .as_deref()
        .unwrap_or("")
        .split('.')
        .next()
        .unwrap_or("")
}

/// The name of a group, the way a person reads it.
fn the_name_of_the_group(group: &str) -> String {
    match group {
        "quickfix" => "快速修复".to_owned(),
        "refactor" => "重构".to_owned(),
        "refactor.extract" | "refactor.inline" | "refactor.rewrite" => "重构".to_owned(),
        "source" => "源代码操作".to_owned(),
        "source.organizeImports" => "整理导入".to_owned(),
        "" => "其它".to_owned(),
        other => other.to_owned(),
    }
}

impl ActionPopup {
    /// Makes a list, or nothing when the server had nothing to offer.
    ///
    /// The things of one group stand next to each other: the order the
    /// server gave them in is kept inside the group.
    pub fn new(actions: Vec<CodeAction>) -> Option<Self> {
        if actions.is_empty() {
            return None;
        }
        let mut actions = actions;
        actions.sort_by(|left, right| group_of(left).cmp(group_of(right)));
        let mut rows = Vec::new();
        let mut group: Option<&str> = None;
        for (index, action) in actions.iter().enumerate() {
            let name = group_of(action);
            if group != Some(name) {
                group = Some(name);
                rows.push(Row::Group(the_name_of_the_group(name)));
            }
            rows.push(Row::Action(index));
        }
        // The thing that is picked when the list opens is one that can be
        // done.
        let selected = actions
            .iter()
            .position(|action| !action.is_disabled())
            .unwrap_or(0);
        Some(ActionPopup {
            actions,
            selected,
            rows,
        })
    }

    /// The things the server offers.
    pub fn actions(&self) -> &[CodeAction] {
        &self.actions
    }

    /// How many things the server offers.
    pub fn len(&self) -> usize {
        self.actions.len()
    }

    /// Which one is picked, counted from the first one.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The one that is picked.
    pub fn selected_action(&self) -> Option<&CodeAction> {
        self.actions.get(self.selected)
    }

    /// The rows that are shown.
    ///
    /// The list shows the things around the picked one: a list of a hundred
    /// things does not fit on the screen. The name of the group the first
    /// thing belongs to is shown above it.
    pub fn the_visible_rows(&self) -> Vec<&Row> {
        if self.actions.is_empty() {
            return Vec::new();
        }
        let last = self.selected.min(self.actions.len() - 1);
        let first_action = last.saturating_sub(VISIBLE.saturating_sub(1));
        let row_of = |action: usize| {
            self.rows
                .iter()
                .position(|row| matches!(row, Row::Action(index) if *index == action))
        };
        let Some(first) = row_of(first_action) else {
            return Vec::new();
        };
        let Some(last) = row_of(last) else {
            return Vec::new();
        };
        // The name of the group is shown above the first thing.
        let start = if first > 0 && matches!(self.rows[first - 1], Row::Group(_)) {
            first - 1
        } else {
            first
        };
        self.rows[start..=last].iter().collect()
    }

    /// Picks the one after this one, going round to the first one.
    pub fn select_next(&mut self) {
        self.move_the_selection(1);
    }

    /// Picks the one before this one, going round to the last one.
    pub fn select_previous(&mut self) {
        self.move_the_selection(-1);
    }

    /// Moves the picked thing, stepping over the ones that cannot be done.
    fn move_the_selection(&mut self, step: isize) {
        let count = self.actions.len();
        if count == 0 {
            return;
        }
        let mut index = self.selected;
        for _ in 0..count {
            index = ((index as isize + step).rem_euclid(count as isize)) as usize;
            if !self.actions[index].is_disabled() {
                self.selected = index;
                return;
            }
        }
        // Every thing cannot be done: the picked one stays where it is.
    }
}

/// Draws the list under the caret.
pub fn draw(
    scene: &mut FrameScene,
    viewport: Rect,
    body: Rect,
    popup: &ActionPopup,
    caret: (f32, f32),
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    let rows = popup.the_visible_rows();
    let height = rows.iter().map(|row| row.height()).sum::<f32>() + PADDING * 2.0;
    let width = WIDTH.min(body.size.width.max(1.0));

    // The list goes under the caret, unless there is no room for it there.
    let below = body.origin.y + caret.1 + ITEM_HEIGHT;
    let y = if below + height <= body.max_y() {
        below
    } else {
        (body.origin.y + caret.1 - height).max(body.origin.y)
    };
    let x = (body.origin.x + caret.0).min(body.max_x() - width);
    let list = Rect::new(x.max(body.origin.x), y, width, height);

    // The ground of the list: the list floats over the document, so it is a
    // block of colour of its own.
    scene.push_overlay_quad(list, theme.window.widget_background, viewport);
    // The line along the top of the list.
    scene.push_overlay_quad(
        Rect::new(list.origin.x, list.origin.y, list.size.width, 1.0),
        theme.window.widget_border,
        viewport,
    );

    let mut y = list.origin.y + PADDING;
    for row in rows {
        match row {
            Row::Group(name) => {
                // The name of the group is in a quieter colour: the things
                // themselves are what the eye goes to.
                scene.push_overlay_text(
                    name.clone(),
                    Rect::new(
                        list.origin.x + 8.0,
                        y + 2.0,
                        (list.size.width - 16.0).max(1.0),
                        GROUP_HEIGHT,
                    ),
                    TextStyle {
                        clip: list,
                        color: theme.window.text_quiet,
                        font_size: 12.0,
                        line_height: 16.0,
                        family: TextFamily::SansSerif,
                    },
                );
                y += GROUP_HEIGHT;
            }
            Row::Action(index) => {
                let action = &popup.actions()[*index];
                if *index == popup.selected() {
                    // The action that is picked is the one that stands out.
                    scene.push_overlay_quad(
                        Rect::new(list.origin.x, y, list.size.width, ITEM_HEIGHT),
                        theme.window.list_active_selection_background,
                        viewport,
                    );
                }
                // A thing that cannot be done is written in the quiet
                // colour: it is there, but it is not for the taking.
                let color = if action.is_disabled() {
                    theme.window.text_quiet
                } else {
                    theme.window.list_foreground
                };
                scene.push_overlay_text(
                    action.title.clone(),
                    Rect::new(
                        list.origin.x + 8.0,
                        y + 3.0,
                        (list.size.width - 16.0).max(1.0),
                        ITEM_HEIGHT,
                    ),
                    TextStyle {
                        clip: list,
                        color,
                        font_size: 14.0,
                        line_height: 20.0,
                        family: TextFamily::SansSerif,
                    },
                );
                // The reason a thing cannot be done is said next to it.
                let detail = action
                    .the_reason()
                    .map(str::to_owned)
                    .or_else(|| action.kind.clone());
                if let Some(detail) = detail {
                    let width = measurer.measure(&detail, 12.0).width;
                    scene.push_overlay_text(
                        detail,
                        Rect::new(
                            list.origin.x + list.size.width - width - 8.0,
                            y + 5.0,
                            width + 2.0,
                            18.0,
                        ),
                        TextStyle {
                            clip: list,
                            color: theme.window.description_foreground,
                            font_size: 12.0,
                            line_height: 16.0,
                            family: TextFamily::SansSerif,
                        },
                    );
                }
                y += ITEM_HEIGHT;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An action with a title and nothing else.
    fn action(title: &str) -> CodeAction {
        CodeAction {
            title: title.to_owned(),
            kind: None,
            edit: None,
            command: None,
            disabled: None,
            data: None,
        }
    }

    /// An action of a kind.
    fn action_of_kind(title: &str, kind: &str) -> CodeAction {
        CodeAction {
            kind: Some(kind.to_owned()),
            ..action(title)
        }
    }

    /// An action the server cannot do.
    fn a_disabled_action(title: &str, reason: &str) -> CodeAction {
        CodeAction {
            disabled: Some(codeweaver_lsp::protocol::Disabled {
                reason: reason.to_owned(),
            }),
            ..action(title)
        }
    }

    #[test]
    fn a_list_of_actions_can_be_made() {
        let popup = ActionPopup::new(vec![action("one"), action("two")]).expect("there is a list");
        assert_eq!(popup.len(), 2);
        assert_eq!(popup.selected(), 0);
        assert_eq!(popup.selected_action().map(|action| action.title.as_str()), Some("one"));
    }

    #[test]
    fn a_list_of_nothing_is_no_list() {
        assert!(ActionPopup::new(Vec::new()).is_none());
    }

    #[test]
    fn the_picked_action_goes_round_the_list() {
        let mut popup = ActionPopup::new(vec![action("one"), action("two")]).expect("there is a list");
        popup.select_next();
        assert_eq!(popup.selected(), 1);
        popup.select_next();
        assert_eq!(popup.selected(), 0);
        popup.select_previous();
        assert_eq!(popup.selected(), 1);
    }

    #[test]
    fn the_things_of_one_group_stand_next_to_each_other() {
        let popup = ActionPopup::new(vec![
            action_of_kind("first fix", "quickfix"),
            action_of_kind("a refactoring", "refactor"),
            action_of_kind("second fix", "quickfix"),
        ])
        .expect("there is a list");
        let titles: Vec<&str> = popup.actions().iter().map(|a| a.title.as_str()).collect();
        assert_eq!(titles, ["first fix", "second fix", "a refactoring"]);
    }

    #[test]
    fn the_group_of_a_thing_is_the_part_of_its_kind_before_the_dot() {
        assert_eq!(group_of(&action_of_kind("a", "quickfix.something")), "quickfix");
        assert_eq!(group_of(&action_of_kind("a", "refactor")), "refactor");
        assert_eq!(group_of(&action("a")), "");
    }

    #[test]
    fn the_list_says_which_group_every_thing_belongs_to() {
        let mut popup = ActionPopup::new(vec![
            action_of_kind("a fix", "quickfix"),
            action_of_kind("a refactoring", "refactor"),
        ])
        .expect("there is a list");
        // The list is shown around the picked thing: the last one is picked,
        // and then the whole list is on the screen.
        popup.select_next();
        let names: Vec<&str> = popup
            .the_visible_rows()
            .iter()
            .filter_map(|row| match row {
                Row::Group(name) => Some(name.as_str()),
                Row::Action(_) => None,
            })
            .collect();
        assert_eq!(names, ["快速修复", "重构"]);
    }

    #[test]
    fn a_thing_that_cannot_be_done_is_not_picked() {
        let mut popup = ActionPopup::new(vec![
            a_disabled_action("cannot", "没有这个依赖"),
            action("can"),
        ])
        .expect("there is a list");
        // The first thing cannot be done, so the second one is picked.
        assert_eq!(popup.selected(), 1);
        popup.select_next();
        assert_eq!(popup.selected(), 1, "the one that cannot be done is stepped over");
    }

    #[test]
    fn the_reason_a_thing_cannot_be_done_is_said() {
        let action = a_disabled_action("cannot", "没有这个依赖");
        assert!(action.is_disabled());
        assert_eq!(action.the_reason(), Some("没有这个依赖"));
    }
}
