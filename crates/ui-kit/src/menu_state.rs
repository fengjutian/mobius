//! Keyboard navigation and semantic activation for menus and submenus.

use crate::action::Direction;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RadioGroupId(pub u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuItemKind {
    Action,
    Check { checked: bool },
    Radio { group: RadioGroupId, checked: bool },
    Submenu,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEntry<Id> {
    Item {
        id: Id,
        label: String,
        enabled: bool,
        kind: MenuItemKind,
    },
    Separator,
    Header(String),
}

impl<Id> MenuEntry<Id> {
    pub fn action(id: Id, label: impl Into<String>) -> Self {
        Self::Item {
            id,
            label: label.into(),
            enabled: true,
            kind: MenuItemKind::Action,
        }
    }

    pub fn submenu(id: Id, label: impl Into<String>) -> Self {
        Self::Item {
            id,
            label: label.into(),
            enabled: true,
            kind: MenuItemKind::Submenu,
        }
    }

    pub fn disabled(id: Id, label: impl Into<String>, kind: MenuItemKind) -> Self {
        Self::Item {
            id,
            label: label.into(),
            enabled: false,
            kind,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuAction<Id> {
    Activate(Id),
    SetChecked { id: Id, checked: bool },
    SelectRadio { id: Id, group: RadioGroupId },
    OpenSubmenu(Id),
    CloseSubmenu(Id),
    Dismiss,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuState<Id> {
    entries: Vec<MenuEntry<Id>>,
    cursor: Option<usize>,
    open_submenu: Option<Id>,
    wrap: bool,
}

impl<Id: Clone + Eq> MenuState<Id> {
    pub fn new(entries: impl IntoIterator<Item = MenuEntry<Id>>) -> Self {
        Self {
            entries: entries.into_iter().collect(),
            cursor: None,
            open_submenu: None,
            wrap: true,
        }
    }

    pub fn set_wrap(&mut self, wrap: bool) {
        self.wrap = wrap;
    }

    pub fn entries(&self) -> &[MenuEntry<Id>] {
        &self.entries
    }

    pub const fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    pub fn open_submenu(&self) -> Option<&Id> {
        self.open_submenu.as_ref()
    }

    /// Replaces entries while preserving cursor and open submenu by identity.
    pub fn set_entries(&mut self, entries: impl IntoIterator<Item = MenuEntry<Id>>) {
        let cursor_id = self
            .cursor
            .and_then(|index| self.item(index))
            .map(|(id, _, _)| id.clone());
        self.entries = entries.into_iter().collect();
        self.cursor = cursor_id.and_then(|id| self.enabled_index_of(&id));
        if self.open_submenu.as_ref().is_some_and(|id| {
            !self.entries.iter().any(|entry| {
                matches!(entry,
                MenuEntry::Item { id: candidate, enabled: true, kind: MenuItemKind::Submenu, .. }
                if candidate == id)
            })
        }) {
            self.open_submenu = None;
        }
    }

    pub fn move_cursor(&mut self, direction: Direction) -> Option<usize> {
        let enabled = self.enabled_indices();
        if enabled.is_empty() {
            self.cursor = None;
            return None;
        }
        let position = self
            .cursor
            .and_then(|cursor| enabled.iter().position(|index| *index == cursor));
        let target = match direction {
            Direction::Start | Direction::PageUp => 0,
            Direction::End | Direction::PageDown => enabled.len() - 1,
            Direction::Previous | Direction::Up | Direction::Left => match position {
                Some(value) if value > 0 => value - 1,
                Some(_) if self.wrap => enabled.len() - 1,
                Some(value) => value,
                None => enabled.len() - 1,
            },
            Direction::Next | Direction::Down | Direction::Right => match position {
                Some(value) if value + 1 < enabled.len() => value + 1,
                Some(_) if self.wrap => 0,
                Some(value) => value,
                None => 0,
            },
        };
        self.cursor = Some(enabled[target]);
        self.cursor
    }

    /// Moves the active row from pointer input. Non-action rows clear hover.
    pub fn hover(&mut self, index: usize) -> bool {
        let next = self.is_enabled_item(index).then_some(index);
        let changed = self.cursor != next;
        self.cursor = next;
        changed
    }

    pub fn type_ahead(&mut self, prefix: &str) -> Option<usize> {
        if prefix.is_empty() || self.entries.is_empty() {
            return None;
        }
        let needle = prefix.to_lowercase();
        let start = self
            .cursor
            .map_or(0, |cursor| (cursor + 1) % self.entries.len());
        let index = (0..self.entries.len())
            .map(|offset| (start + offset) % self.entries.len())
            .find(|index| match &self.entries[*index] {
                MenuEntry::Item {
                    label,
                    enabled: true,
                    ..
                } => label.to_lowercase().starts_with(&needle),
                _ => false,
            })?;
        self.cursor = Some(index);
        Some(index)
    }

    /// Activates the current item, mutating check/radio state when applicable.
    pub fn activate(&mut self) -> Option<MenuAction<Id>> {
        self.activate_index(self.cursor?)
    }

    pub fn activate_index(&mut self, index: usize) -> Option<MenuAction<Id>> {
        let (id, kind) = match self.entries.get(index)? {
            MenuEntry::Item {
                id,
                enabled: true,
                kind,
                ..
            } => (id.clone(), kind.clone()),
            _ => return None,
        };
        self.cursor = Some(index);
        match kind {
            MenuItemKind::Action => Some(MenuAction::Activate(id)),
            MenuItemKind::Check { checked } => {
                let next = !checked;
                if let MenuEntry::Item { kind, .. } = &mut self.entries[index] {
                    *kind = MenuItemKind::Check { checked: next };
                }
                Some(MenuAction::SetChecked { id, checked: next })
            }
            MenuItemKind::Radio { group, checked } => {
                if !checked {
                    for entry in &mut self.entries {
                        if let MenuEntry::Item {
                            kind:
                                MenuItemKind::Radio {
                                    group: candidate,
                                    checked,
                                },
                            ..
                        } = entry
                            && *candidate == group
                        {
                            *checked = false;
                        }
                    }
                    if let MenuEntry::Item { kind, .. } = &mut self.entries[index] {
                        *kind = MenuItemKind::Radio {
                            group,
                            checked: true,
                        };
                    }
                }
                Some(MenuAction::SelectRadio { id, group })
            }
            MenuItemKind::Submenu => {
                self.open_submenu = Some(id.clone());
                Some(MenuAction::OpenSubmenu(id))
            }
        }
    }

    pub fn close_submenu(&mut self) -> Option<MenuAction<Id>> {
        self.open_submenu.take().map(MenuAction::CloseSubmenu)
    }

    pub fn dismiss(&mut self) -> MenuAction<Id> {
        self.open_submenu = None;
        MenuAction::Dismiss
    }

    pub fn checked(&self, id: &Id) -> Option<bool> {
        self.entries.iter().find_map(|entry| match entry {
            MenuEntry::Item {
                id: candidate,
                kind: MenuItemKind::Check { checked },
                ..
            } if candidate == id => Some(*checked),
            MenuEntry::Item {
                id: candidate,
                kind: MenuItemKind::Radio { checked, .. },
                ..
            } if candidate == id => Some(*checked),
            _ => None,
        })
    }

    fn item(&self, index: usize) -> Option<(&Id, &str, &MenuItemKind)> {
        match self.entries.get(index)? {
            MenuEntry::Item {
                id,
                label,
                enabled: true,
                kind,
            } => Some((id, label, kind)),
            _ => None,
        }
    }

    fn is_enabled_item(&self, index: usize) -> bool {
        self.item(index).is_some()
    }

    fn enabled_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(index, _)| self.is_enabled_item(index).then_some(index))
            .collect()
    }

    fn enabled_index_of(&self, id: &Id) -> Option<usize> {
        self.entries.iter().enumerate().position(|(_, entry)| {
            matches!(entry,
            MenuEntry::Item { id: candidate, enabled: true, .. } if candidate == id)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> MenuState<u32> {
        MenuState::new([
            MenuEntry::Header("File".into()),
            MenuEntry::action(1, "Open"),
            MenuEntry::disabled(2, "Unavailable", MenuItemKind::Action),
            MenuEntry::Separator,
            MenuEntry::Item {
                id: 3,
                label: "Autosave".into(),
                enabled: true,
                kind: MenuItemKind::Check { checked: false },
            },
            MenuEntry::Item {
                id: 4,
                label: "Small".into(),
                enabled: true,
                kind: MenuItemKind::Radio {
                    group: RadioGroupId(7),
                    checked: true,
                },
            },
            MenuEntry::Item {
                id: 5,
                label: "Large".into(),
                enabled: true,
                kind: MenuItemKind::Radio {
                    group: RadioGroupId(7),
                    checked: false,
                },
            },
            MenuEntry::submenu(6, "Recent"),
        ])
    }

    #[test]
    fn navigation_skips_structural_and_disabled_rows_and_wraps() {
        let mut menu = menu();
        assert_eq!(menu.move_cursor(Direction::Down), Some(1));
        assert_eq!(menu.move_cursor(Direction::Down), Some(4));
        assert_eq!(menu.move_cursor(Direction::End), Some(7));
        assert_eq!(menu.move_cursor(Direction::Down), Some(1));
        assert!(menu.hover(3));
        assert_eq!(menu.cursor(), None);
    }

    #[test]
    fn check_and_radio_activation_update_state_and_return_actions() {
        let mut menu = menu();
        assert_eq!(
            menu.activate_index(4),
            Some(MenuAction::SetChecked {
                id: 3,
                checked: true
            })
        );
        assert_eq!(menu.checked(&3), Some(true));
        assert_eq!(
            menu.activate_index(6),
            Some(MenuAction::SelectRadio {
                id: 5,
                group: RadioGroupId(7)
            })
        );
        assert_eq!(menu.checked(&4), Some(false));
        assert_eq!(menu.checked(&5), Some(true));
    }

    #[test]
    fn submenu_open_close_and_type_ahead_are_explicit() {
        let mut menu = menu();
        assert_eq!(menu.type_ahead("re"), Some(7));
        assert_eq!(menu.activate(), Some(MenuAction::OpenSubmenu(6)));
        assert_eq!(menu.open_submenu(), Some(&6));
        assert_eq!(menu.close_submenu(), Some(MenuAction::CloseSubmenu(6)));
        assert_eq!(menu.dismiss(), MenuAction::Dismiss);
    }

    #[test]
    fn replacing_entries_preserves_cursor_by_id() {
        let mut menu = menu();
        menu.hover(4);
        menu.set_entries([
            MenuEntry::action(9, "New"),
            MenuEntry::Item {
                id: 3,
                label: "Autosave renamed".into(),
                enabled: true,
                kind: MenuItemKind::Check { checked: true },
            },
        ]);
        assert_eq!(menu.cursor(), Some(1));
    }
}
