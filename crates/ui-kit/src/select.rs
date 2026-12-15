//! State and geometry for searchable single- and multi-select controls.

use crate::{action::Direction, anchored_popup::below_or_above, list_state::SelectionMode};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectOption<Id> {
    pub id: Id,
    pub label: String,
    pub group: Option<String>,
    pub enabled: bool,
}

impl<Id> SelectOption<Id> {
    pub fn new(id: Id, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            group: None,
            enabled: true,
        }
    }

    pub fn grouped(id: Id, label: impl Into<String>, group: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            group: Some(group.into()),
            enabled: true,
        }
    }

    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectState<Id> {
    options: Vec<SelectOption<Id>>,
    mode: SelectionMode,
    selected: Vec<Id>,
    query: String,
    open: bool,
    highlighted: Option<usize>,
}

impl<Id: Clone + Eq> SelectState<Id> {
    pub fn new(options: impl IntoIterator<Item = SelectOption<Id>>, mode: SelectionMode) -> Self {
        Self {
            options: options.into_iter().collect(),
            mode,
            selected: Vec::new(),
            query: String::new(),
            open: false,
            highlighted: None,
        }
    }

    pub fn options(&self) -> &[SelectOption<Id>] {
        &self.options
    }
    pub fn selected(&self) -> &[Id] {
        &self.selected
    }
    pub fn query(&self) -> &str {
        &self.query
    }
    pub const fn is_open(&self) -> bool {
        self.open
    }
    pub const fn highlighted(&self) -> Option<usize> {
        self.highlighted
    }

    pub fn selected_options(&self) -> impl Iterator<Item = &SelectOption<Id>> {
        self.selected
            .iter()
            .filter_map(|id| self.options.iter().find(|option| option.id == *id))
    }

    /// Indices into `options`, preserving source order and stable identities.
    pub fn filtered_indices(&self) -> Vec<usize> {
        let needle = self.query.to_lowercase();
        self.options
            .iter()
            .enumerate()
            .filter_map(|(index, option)| {
                (needle.is_empty()
                    || option.label.to_lowercase().contains(&needle)
                    || option
                        .group
                        .as_ref()
                        .is_some_and(|group| group.to_lowercase().contains(&needle)))
                .then_some(index)
            })
            .collect()
    }

    pub fn open(&mut self) {
        self.open = true;
        self.repair_highlight();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.highlighted = None;
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.highlighted = None;
        if self.open {
            self.repair_highlight();
        }
    }

    pub fn set_options(&mut self, options: impl IntoIterator<Item = SelectOption<Id>>) {
        let highlighted_id = self
            .highlighted
            .and_then(|index| self.options.get(index))
            .map(|o| o.id.clone());
        self.options = options.into_iter().collect();
        self.selected
            .retain(|id| self.options.iter().any(|o| o.enabled && o.id == *id));
        if self.mode == SelectionMode::Single {
            self.selected.truncate(1);
        }
        self.highlighted =
            highlighted_id.and_then(|id| self.options.iter().position(|o| o.id == id));
        self.repair_highlight();
    }

    pub fn clear(&mut self) -> bool {
        let changed = !self.selected.is_empty();
        self.selected.clear();
        changed
    }

    pub fn remove(&mut self, id: &Id) -> bool {
        let Some(index) = self.selected.iter().position(|selected| selected == id) else {
            return false;
        };
        self.selected.remove(index);
        true
    }

    /// Selects a source option index. In multiple mode an existing value is toggled.
    pub fn choose(&mut self, option_index: usize) -> bool {
        let Some(option) = self
            .options
            .get(option_index)
            .filter(|option| option.enabled)
        else {
            return false;
        };
        let before = self.selected.clone();
        if self.mode == SelectionMode::Single {
            self.selected.clear();
            self.selected.push(option.id.clone());
            self.close();
        } else if let Some(position) = self.selected.iter().position(|id| *id == option.id) {
            self.selected.remove(position);
        } else {
            self.selected.push(option.id.clone());
        }
        self.selected != before
    }

    pub fn choose_highlighted(&mut self) -> bool {
        self.highlighted.is_some_and(|index| self.choose(index))
    }

    /// Moves among enabled filtered options. Returns the highlighted source index.
    pub fn move_highlight(&mut self, direction: Direction, page_size: usize) -> Option<usize> {
        if !self.open {
            self.open();
        }
        let enabled: Vec<_> = self
            .filtered_indices()
            .into_iter()
            .filter(|index| self.options[*index].enabled)
            .collect();
        if enabled.is_empty() {
            self.highlighted = None;
            return None;
        }
        let position = self
            .highlighted
            .and_then(|current| enabled.iter().position(|index| *index == current));
        let next = match direction {
            Direction::Start => 0,
            Direction::End => enabled.len() - 1,
            Direction::Previous | Direction::Up | Direction::Left => {
                position.unwrap_or(1).saturating_sub(1)
            }
            Direction::Next | Direction::Down | Direction::Right => {
                position.map_or(0, |p| (p + 1).min(enabled.len() - 1))
            }
            Direction::PageUp => position.unwrap_or(0).saturating_sub(page_size.max(1)),
            Direction::PageDown => {
                position.map_or(0, |p| (p + page_size.max(1)).min(enabled.len() - 1))
            }
        };
        self.highlighted = Some(enabled[next]);
        self.highlighted
    }

    fn repair_highlight(&mut self) {
        if self.highlighted.is_some_and(|index| {
            self.options.get(index).is_some_and(|o| o.enabled)
                && self.filtered_indices().contains(&index)
        }) {
            return;
        }
        self.highlighted = self
            .filtered_indices()
            .into_iter()
            .find(|index| self.options[*index].enabled);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectLayout {
    control: [f32; 4],
    popup: [f32; 4],
    row_height: f32,
    row_count: usize,
}

impl SelectLayout {
    pub fn new(
        control: [f32; 4],
        viewport: [f32; 4],
        preferred_popup_height: f32,
        row_height: f32,
        row_count: usize,
    ) -> Self {
        assert!(control.into_iter().chain(viewport).all(f32::is_finite));
        assert!(control[2] >= 0.0 && control[3] >= 0.0 && viewport[2] >= 0.0 && viewport[3] >= 0.0);
        assert!(preferred_popup_height.is_finite() && preferred_popup_height >= 0.0);
        assert!(row_height.is_finite() && row_height > 0.0);
        let content_height = row_height * row_count as f32;
        let height = content_height.min(preferred_popup_height).min(viewport[3]);
        let popup = below_or_above(
            [control[0], control[1]],
            [control[2], height],
            viewport,
            control[3],
        );
        Self {
            control,
            popup,
            row_height,
            row_count,
        }
    }

    pub const fn control_bounds(self) -> [f32; 4] {
        self.control
    }
    pub const fn popup_bounds(self) -> [f32; 4] {
        self.popup
    }

    pub fn visible_rows(self, scroll_y: f32) -> std::ops::Range<usize> {
        assert!(scroll_y.is_finite() && scroll_y >= 0.0);
        let start = (scroll_y / self.row_height).floor() as usize;
        let end = ((scroll_y + self.popup[3]) / self.row_height).ceil() as usize;
        start.min(self.row_count)..end.min(self.row_count)
    }

    pub fn row_bounds(self, row: usize, scroll_y: f32) -> [f32; 4] {
        [
            self.popup[0],
            self.popup[1] + row as f32 * self.row_height - scroll_y,
            self.popup[2],
            self.row_height,
        ]
    }

    pub fn row_at(self, point: [f32; 2], scroll_y: f32) -> Option<usize> {
        if !contains(self.popup, point) {
            return None;
        }
        let row = ((point[1] - self.popup[1] + scroll_y) / self.row_height).floor() as usize;
        (row < self.row_count).then_some(row)
    }
}

fn contains([x, y, width, height]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    px >= x && px < x + width && py >= y && py < y + height
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Vec<SelectOption<u32>> {
        vec![
            SelectOption::grouped(1, "Apple", "Fruit"),
            SelectOption::grouped(2, "Apricot", "Fruit").disabled(),
            SelectOption::grouped(3, "Broccoli", "Vegetable"),
        ]
    }

    #[test]
    fn filtering_and_navigation_preserve_source_indices_and_skip_disabled() {
        let mut select = SelectState::new(options(), SelectionMode::Single);
        select.open();
        select.set_query("fruit");
        assert_eq!(select.filtered_indices(), vec![0, 1]);
        assert_eq!(select.highlighted(), Some(0));
        assert_eq!(select.move_highlight(Direction::Down, 5), Some(0));
        assert!(select.choose_highlighted());
        assert_eq!(select.selected(), &[1]);
        assert!(!select.is_open());
    }

    #[test]
    fn multiple_selection_toggles_and_survives_option_refresh() {
        let mut select = SelectState::new(options(), SelectionMode::Multiple);
        assert!(select.choose(0));
        assert!(select.choose(2));
        assert!(select.choose(0));
        assert_eq!(select.selected(), &[3]);
        select.set_options([
            SelectOption::new(3, "Broccoli renamed"),
            SelectOption::new(4, "Carrot"),
        ]);
        assert_eq!(
            select
                .selected_options()
                .map(|o| o.label.as_str())
                .collect::<Vec<_>>(),
            vec!["Broccoli renamed"]
        );
    }

    #[test]
    fn popup_flips_and_virtualizes_rows() {
        let layout = SelectLayout::new(
            [10.0, 80.0, 120.0, 20.0],
            [0.0, 0.0, 200.0, 100.0],
            60.0,
            20.0,
            10,
        );
        assert_eq!(layout.popup_bounds(), [10.0, 20.0, 120.0, 60.0]);
        assert_eq!(layout.visible_rows(20.0), 1..4);
        assert_eq!(layout.row_at([20.0, 30.0], 20.0), Some(1));
        assert_eq!(layout.row_bounds(1, 20.0), [10.0, 20.0, 120.0, 20.0]);
    }
}
