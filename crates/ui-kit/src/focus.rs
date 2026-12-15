//! Stable focus identities, ordered navigation, scopes, and modal restoration.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FocusId(u64);

impl FocusId {
    pub const fn new(value: u64) -> Self {
        assert!(value != 0, "focus identifiers must be nonzero");
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusEntry {
    pub id: FocusId,
    pub enabled: bool,
}

impl FocusEntry {
    pub const fn enabled(id: FocusId) -> Self {
        Self { id, enabled: true }
    }

    pub const fn disabled(id: FocusId) -> Self {
        Self { id, enabled: false }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FocusScope {
    entries: Vec<FocusEntry>,
    focused: Option<FocusId>,
    wrap: bool,
}

impl FocusScope {
    pub fn new(entries: impl IntoIterator<Item = FocusEntry>, wrap: bool) -> Self {
        let mut scope = Self {
            entries: Vec::new(),
            focused: None,
            wrap,
        };
        scope.set_entries(entries);
        scope
    }

    pub fn set_entries(&mut self, entries: impl IntoIterator<Item = FocusEntry>) {
        self.entries.clear();
        for entry in entries {
            if !self.entries.iter().any(|existing| existing.id == entry.id) {
                self.entries.push(entry);
            }
        }
        if self.focused.is_some_and(|id| !self.can_focus(id)) {
            self.focused = None;
        }
    }

    pub fn focused(&self) -> Option<FocusId> {
        self.focused
    }

    pub fn focus(&mut self, id: FocusId) -> bool {
        if !self.can_focus(id) {
            return false;
        }
        let changed = self.focused != Some(id);
        self.focused = Some(id);
        changed
    }

    pub fn blur(&mut self) -> Option<FocusId> {
        self.focused.take()
    }

    pub fn focus_first(&mut self) -> Option<FocusId> {
        self.focus_relative(true, true)
    }

    pub fn focus_last(&mut self) -> Option<FocusId> {
        self.focus_relative(false, true)
    }

    pub fn focus_next(&mut self) -> Option<FocusId> {
        self.focus_relative(true, false)
    }

    pub fn focus_previous(&mut self) -> Option<FocusId> {
        self.focus_relative(false, false)
    }

    fn can_focus(&self, id: FocusId) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.id == id && entry.enabled)
    }

    fn focus_relative(&mut self, forward: bool, from_edge: bool) -> Option<FocusId> {
        let enabled: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| entry.enabled)
            .map(|entry| entry.id)
            .collect();
        if enabled.is_empty() {
            self.focused = None;
            return None;
        }
        let next = if from_edge {
            if forward {
                enabled[0]
            } else {
                *enabled.last().unwrap()
            }
        } else if let Some(index) = self
            .focused
            .and_then(|id| enabled.iter().position(|candidate| *candidate == id))
        {
            if forward {
                if index + 1 < enabled.len() {
                    enabled[index + 1]
                } else if self.wrap {
                    enabled[0]
                } else {
                    enabled[index]
                }
            } else if index > 0 {
                enabled[index - 1]
            } else if self.wrap {
                *enabled.last().unwrap()
            } else {
                enabled[index]
            }
        } else if forward {
            enabled[0]
        } else {
            *enabled.last().unwrap()
        };
        self.focused = Some(next);
        Some(next)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FocusManager {
    scopes: Vec<(FocusScope, Option<FocusId>)>,
}

impl FocusManager {
    pub fn new(root: FocusScope) -> Self {
        Self {
            scopes: vec![(root, None)],
        }
    }

    pub fn current(&self) -> Option<&FocusScope> {
        self.scopes.last().map(|(scope, _)| scope)
    }

    pub fn current_mut(&mut self) -> Option<&mut FocusScope> {
        self.scopes.last_mut().map(|(scope, _)| scope)
    }

    /// Pushes a modal scope and remembers focus in the parent scope.
    pub fn push_scope(&mut self, mut scope: FocusScope) -> Option<FocusId> {
        let restore = self.current().and_then(FocusScope::focused);
        if scope.focused().is_none() {
            scope.focus_first();
        }
        let focused = scope.focused();
        self.scopes.push((scope, restore));
        focused
    }

    /// Pops a modal scope and restores focus if the parent entry still exists.
    pub fn pop_scope(&mut self) -> Option<FocusId> {
        if self.scopes.len() <= 1 {
            return self.current().and_then(FocusScope::focused);
        }
        let (_, restore) = self.scopes.pop().unwrap();
        let parent = self.current_mut()?;
        restore.filter(|id| parent.focus(*id));
        parent.focused().or_else(|| parent.focus_first())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: FocusId = FocusId::new(1);
    const B: FocusId = FocusId::new(2);
    const C: FocusId = FocusId::new(3);

    #[test]
    fn scope_skips_disabled_entries_and_obeys_wrapping() {
        let mut scope = FocusScope::new(
            [
                FocusEntry::enabled(A),
                FocusEntry::disabled(B),
                FocusEntry::enabled(C),
            ],
            true,
        );
        assert_eq!(scope.focus_next(), Some(A));
        assert_eq!(scope.focus_next(), Some(C));
        assert_eq!(scope.focus_next(), Some(A));
        assert!(!scope.focus(B));
    }

    #[test]
    fn modal_scope_restores_parent_focus() {
        let mut root = FocusScope::new([FocusEntry::enabled(A), FocusEntry::enabled(B)], false);
        root.focus(B);
        let mut manager = FocusManager::new(root);
        assert_eq!(
            manager.push_scope(FocusScope::new([FocusEntry::enabled(C)], true)),
            Some(C)
        );
        assert_eq!(manager.pop_scope(), Some(B));
        assert_eq!(manager.current().and_then(FocusScope::focused), Some(B));
    }

    #[test]
    fn replacing_entries_clears_focus_that_no_longer_exists() {
        let mut scope = FocusScope::new([FocusEntry::enabled(A)], false);
        scope.focus(A);
        scope.set_entries([FocusEntry::enabled(B)]);
        assert_eq!(scope.focused(), None);
    }
}
