//! Selection and keyboard navigation for lists with stable item identities.

use crate::action::Direction;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectionMode {
    #[default]
    Single,
    Multiple,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem<Id> {
    pub id: Id,
    pub label: String,
    pub enabled: bool,
}

impl<Id> ListItem<Id> {
    pub fn new(id: Id, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            enabled: true,
        }
    }

    pub fn disabled(id: Id, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            enabled: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListState<Id> {
    items: Vec<ListItem<Id>>,
    mode: SelectionMode,
    cursor: Option<usize>,
    anchor: Option<usize>,
    selected: Vec<Id>,
    wrap: bool,
}

impl<Id: Clone + Eq> ListState<Id> {
    pub fn new(items: impl IntoIterator<Item = ListItem<Id>>, mode: SelectionMode) -> Self {
        Self {
            items: items.into_iter().collect(),
            mode,
            cursor: None,
            anchor: None,
            selected: Vec::new(),
            wrap: false,
        }
    }

    pub fn set_wrap(&mut self, wrap: bool) {
        self.wrap = wrap;
    }

    pub fn items(&self) -> &[ListItem<Id>] {
        &self.items
    }

    pub const fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    pub fn selected(&self) -> &[Id] {
        &self.selected
    }

    pub fn is_selected(&self, id: &Id) -> bool {
        self.selected.contains(id)
    }

    /// Replaces data while preserving selection and cursor by stable identity.
    pub fn set_items(&mut self, items: impl IntoIterator<Item = ListItem<Id>>) {
        let cursor_id = self
            .cursor
            .and_then(|index| self.items.get(index))
            .map(|item| item.id.clone());
        let anchor_id = self
            .anchor
            .and_then(|index| self.items.get(index))
            .map(|item| item.id.clone());
        self.items = items.into_iter().collect();
        self.selected
            .retain(|id| self.items.iter().any(|item| item.enabled && item.id == *id));
        self.cursor = cursor_id.and_then(|id| self.enabled_index_of(&id));
        self.anchor = anchor_id.and_then(|id| self.enabled_index_of(&id));
        if self.mode == SelectionMode::Single && self.selected.len() > 1 {
            self.selected.truncate(1);
        }
    }

    pub fn clear_selection(&mut self) -> bool {
        let changed = !self.selected.is_empty();
        self.selected.clear();
        self.anchor = None;
        changed
    }

    pub fn select_all(&mut self) -> bool {
        if self.mode != SelectionMode::Multiple {
            return false;
        }
        let next: Vec<_> = self
            .items
            .iter()
            .filter(|item| item.enabled)
            .map(|item| item.id.clone())
            .collect();
        let changed = self.selected != next;
        self.selected = next;
        changed
    }

    /// Applies pointer selection semantics. `extend` is Shift and `toggle` is
    /// Ctrl/Cmd. Disabled and invalid rows are ignored.
    pub fn click(&mut self, index: usize, extend: bool, toggle: bool) -> bool {
        if !self.items.get(index).is_some_and(|item| item.enabled) {
            return false;
        }
        let before = self.selected.clone();
        if self.mode == SelectionMode::Multiple && extend {
            let anchor = self.anchor.or(self.cursor).unwrap_or(index);
            self.select_range(anchor, index, toggle);
        } else if self.mode == SelectionMode::Multiple && toggle {
            let id = self.items[index].id.clone();
            if let Some(position) = self.selected.iter().position(|selected| *selected == id) {
                self.selected.remove(position);
            } else {
                self.selected.push(id);
            }
            self.anchor = Some(index);
        } else {
            self.selected.clear();
            self.selected.push(self.items[index].id.clone());
            self.anchor = Some(index);
        }
        self.cursor = Some(index);
        self.selected != before
    }

    /// Moves over enabled rows. `page_size` is used by PageUp/PageDown.
    pub fn move_cursor(&mut self, direction: Direction, extend: bool, page_size: usize) -> bool {
        let Some(next) = self.navigation_target(direction, page_size) else {
            return false;
        };
        let old_cursor = self.cursor;
        let before = self.selected.clone();
        if self.mode == SelectionMode::Multiple && extend {
            let anchor = self.anchor.or(old_cursor).unwrap_or(next);
            self.select_range(anchor, next, false);
        } else {
            self.selected.clear();
            self.selected.push(self.items[next].id.clone());
            self.anchor = Some(next);
        }
        self.cursor = Some(next);
        old_cursor != self.cursor || before != self.selected
    }

    /// Selects the next enabled label with a case-insensitive prefix, wrapping
    /// after the end. Repeated calls cycle between matching rows.
    pub fn type_ahead(&mut self, prefix: &str) -> Option<usize> {
        if prefix.is_empty() || self.items.is_empty() {
            return None;
        }
        let needle = prefix.to_lowercase();
        let start = self
            .cursor
            .map_or(0, |cursor| (cursor + 1) % self.items.len());
        let index = (0..self.items.len())
            .map(|offset| (start + offset) % self.items.len())
            .find(|index| {
                let item = &self.items[*index];
                item.enabled && item.label.to_lowercase().starts_with(&needle)
            })?;
        self.cursor = Some(index);
        self.anchor = Some(index);
        self.selected.clear();
        self.selected.push(self.items[index].id.clone());
        Some(index)
    }

    fn navigation_target(&self, direction: Direction, page_size: usize) -> Option<usize> {
        let enabled: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| item.enabled.then_some(index))
            .collect();
        if enabled.is_empty() {
            return None;
        }
        let position = self
            .cursor
            .and_then(|cursor| enabled.iter().position(|index| *index == cursor));
        let target = match direction {
            Direction::Start => 0,
            Direction::End => enabled.len() - 1,
            Direction::Previous | Direction::Up | Direction::Left => match position {
                Some(0) if self.wrap => enabled.len() - 1,
                Some(value) => value.saturating_sub(1),
                None => 0,
            },
            Direction::Next | Direction::Down | Direction::Right => match position {
                Some(value) if value + 1 == enabled.len() && self.wrap => 0,
                Some(value) => (value + 1).min(enabled.len() - 1),
                None => 0,
            },
            Direction::PageUp => position.unwrap_or(0).saturating_sub(page_size.max(1)),
            Direction::PageDown => {
                position.map_or(0, |value| (value + page_size.max(1)).min(enabled.len() - 1))
            }
        };
        Some(enabled[target])
    }

    fn select_range(&mut self, anchor: usize, head: usize, additive: bool) {
        if !additive {
            self.selected.clear();
        }
        let range = anchor.min(head)..=anchor.max(head);
        for item in self
            .items
            .get(range)
            .into_iter()
            .flatten()
            .filter(|item| item.enabled)
        {
            if !self.selected.contains(&item.id) {
                self.selected.push(item.id.clone());
            }
        }
        self.anchor = Some(anchor);
    }

    fn enabled_index_of(&self, id: &Id) -> Option<usize> {
        self.items
            .iter()
            .position(|item| item.enabled && item.id == *id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<ListItem<u32>> {
        vec![
            ListItem::new(10, "Alpha"),
            ListItem::disabled(20, "Disabled"),
            ListItem::new(30, "Beta"),
            ListItem::new(40, "Bravo"),
            ListItem::new(50, "Charlie"),
        ]
    }

    #[test]
    fn keyboard_navigation_skips_disabled_rows_and_pages() {
        let mut list = ListState::new(items(), SelectionMode::Single);
        assert!(list.move_cursor(Direction::Down, false, 2));
        assert_eq!(list.cursor(), Some(0));
        assert!(list.move_cursor(Direction::Down, false, 2));
        assert_eq!(list.cursor(), Some(2));
        assert!(list.move_cursor(Direction::PageDown, false, 2));
        assert_eq!(list.cursor(), Some(4));
        assert_eq!(list.selected(), &[50]);
    }

    #[test]
    fn multiple_selection_supports_toggle_range_and_select_all() {
        let mut list = ListState::new(items(), SelectionMode::Multiple);
        assert!(list.click(0, false, false));
        assert!(list.click(2, false, true));
        assert_eq!(list.selected(), &[10, 30]);
        assert!(list.click(4, true, false));
        assert_eq!(list.selected(), &[30, 40, 50]);
        assert!(list.select_all());
        assert_eq!(list.selected(), &[10, 30, 40, 50]);
        assert!(!list.click(1, false, false));
    }

    #[test]
    fn type_ahead_cycles_and_ignores_case() {
        let mut list = ListState::new(items(), SelectionMode::Single);
        assert_eq!(list.type_ahead("b"), Some(2));
        assert_eq!(list.type_ahead("B"), Some(3));
        assert_eq!(list.type_ahead("b"), Some(2));
        assert_eq!(list.type_ahead("missing"), None);
    }

    #[test]
    fn data_refresh_preserves_stable_selection_and_cursor() {
        let mut list = ListState::new(items(), SelectionMode::Multiple);
        list.click(2, false, false);
        list.click(4, false, true);
        list.set_items([
            ListItem::new(50, "Charlie renamed"),
            ListItem::new(30, "Beta"),
            ListItem::new(60, "Delta"),
        ]);
        assert_eq!(list.selected(), &[30, 50]);
        assert_eq!(list.cursor(), Some(0));
    }

    #[test]
    fn optional_wrapping_cycles_at_both_ends() {
        let mut list = ListState::new(items(), SelectionMode::Single);
        list.set_wrap(true);
        list.move_cursor(Direction::Start, false, 1);
        list.move_cursor(Direction::Up, false, 1);
        assert_eq!(list.cursor(), Some(4));
        list.move_cursor(Direction::Down, false, 1);
        assert_eq!(list.cursor(), Some(0));
    }
}
