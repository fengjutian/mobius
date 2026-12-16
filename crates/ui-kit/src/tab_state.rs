//! Stable editor-tab state with preview, pinning, MRU, closing, and transfer semantics.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab<TabId> {
    pub id: TabId,
    pub pinned: bool,
    pub preview: bool,
    pub dirty: bool,
}

impl<TabId> Tab<TabId> {
    pub const fn new(id: TabId) -> Self {
        Self {
            id,
            pinned: false,
            preview: false,
            dirty: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseResult<TabId> {
    Closed(Vec<TabId>),
    NeedsConfirmation(Vec<TabId>),
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabTransfer<TabId> {
    pub tabs: Vec<Tab<TabId>>,
    pub active: Option<TabId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabState<TabId> {
    tabs: Vec<Tab<TabId>>,
    active: Option<TabId>,
    selected: Vec<TabId>,
    anchor: Option<TabId>,
    mru: Vec<TabId>,
    closed: Vec<Tab<TabId>>,
}

impl<TabId: Clone + Eq> Default for TabState<TabId> {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            active: None,
            selected: Vec::new(),
            anchor: None,
            mru: Vec::new(),
            closed: Vec::new(),
        }
    }
}

impl<TabId: Clone + Eq> TabState<TabId> {
    pub fn new(tabs: impl IntoIterator<Item = Tab<TabId>>) -> Self {
        let mut state = Self::default();
        for tab in tabs {
            state.insert_tab(tab, None);
        }
        if let Some(id) = state.tabs.first().map(|tab| tab.id.clone()) {
            state.activate(&id);
        }
        state
    }

    pub fn tabs(&self) -> &[Tab<TabId>] {
        &self.tabs
    }
    pub fn active(&self) -> Option<&TabId> {
        self.active.as_ref()
    }
    pub fn selected(&self) -> &[TabId] {
        &self.selected
    }
    pub fn mru(&self) -> &[TabId] {
        &self.mru
    }
    pub fn tab(&self, id: &TabId) -> Option<&Tab<TabId>> {
        self.tabs.iter().find(|tab| tab.id == *id)
    }
    pub fn is_pinned(&self, id: &TabId) -> bool {
        self.tab(id).is_some_and(|tab| tab.pinned)
    }
    pub fn is_preview(&self, id: &TabId) -> bool {
        self.tab(id).is_some_and(|tab| tab.preview)
    }

    /// Opens a tab. A clean, unpinned preview is replaced by the next preview.
    pub fn open(&mut self, mut tab: Tab<TabId>, activate: bool) -> bool {
        if self.index_of(&tab.id).is_some() {
            return if activate {
                self.activate(&tab.id)
            } else {
                false
            };
        }
        if tab.preview
            && let Some(index) = self
                .tabs
                .iter()
                .position(|candidate| candidate.preview && !candidate.pinned && !candidate.dirty)
        {
            let old = self.tabs.remove(index);
            self.remove_identity(&old.id);
            self.tabs.insert(index, tab.clone());
            if activate {
                self.activate(&tab.id);
            }
            return true;
        }
        if tab.pinned || tab.dirty {
            tab.preview = false;
        }
        self.insert_tab(tab.clone(), None);
        if activate {
            self.activate(&tab.id);
        }
        true
    }

    pub fn activate(&mut self, id: &TabId) -> bool {
        if self.index_of(id).is_none() {
            return false;
        }
        let changed = self.active.as_ref() != Some(id);
        self.active = Some(id.clone());
        self.selected.clear();
        self.selected.push(id.clone());
        self.anchor = Some(id.clone());
        self.mru.retain(|candidate| candidate != id);
        self.mru.insert(0, id.clone());
        changed
    }

    /// Activates the next MRU entry without changing tab-strip order.
    pub fn activate_mru(&mut self, reverse: bool) -> Option<TabId> {
        if self.mru.len() < 2 {
            return self.active.clone();
        }
        let id = if reverse {
            self.mru.last()?.clone()
        } else {
            self.mru[1].clone()
        };
        self.activate(&id);
        Some(id)
    }

    pub fn set_dirty(&mut self, id: &TabId, dirty: bool) -> bool {
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        if tab.dirty == dirty {
            return false;
        }
        tab.dirty = dirty;
        if dirty {
            tab.preview = false;
        }
        true
    }

    pub fn set_pinned(&mut self, id: &TabId, pinned: bool) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        if self.tabs[index].pinned == pinned {
            return false;
        }
        let mut tab = self.tabs.remove(index);
        tab.pinned = pinned;
        if pinned {
            tab.preview = false;
        }
        self.insert_tab(tab, None);
        true
    }

    pub fn set_preview(&mut self, id: &TabId, preview: bool) -> bool {
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        let preview = preview && !tab.pinned && !tab.dirty;
        if tab.preview == preview {
            return false;
        }
        tab.preview = preview;
        true
    }

    /// Double-click behavior for a preview: make it permanent.
    pub fn make_permanent(&mut self, id: &TabId) -> bool {
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        if !tab.preview {
            return false;
        }
        tab.preview = false;
        true
    }

    pub fn select(&mut self, id: &TabId, extend: bool, toggle: bool) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        let before = self.selected.clone();
        if extend {
            let anchor = self
                .anchor
                .as_ref()
                .and_then(|anchor| self.index_of(anchor))
                .unwrap_or(index);
            self.selected = self.tabs[anchor.min(index)..=anchor.max(index)]
                .iter()
                .map(|tab| tab.id.clone())
                .collect();
        } else if toggle {
            if let Some(position) = self.selected.iter().position(|candidate| candidate == id) {
                self.selected.remove(position);
            } else {
                self.selected.push(id.clone());
            }
            self.anchor = Some(id.clone());
        } else {
            self.selected.clear();
            self.selected.push(id.clone());
            self.anchor = Some(id.clone());
        }
        self.active = Some(id.clone());
        self.touch_mru(id);
        self.selected != before
    }

    pub fn request_close(&self, ids: &[TabId]) -> CloseResult<TabId> {
        let existing: Vec<_> = ids
            .iter()
            .filter(|id| self.index_of(id).is_some())
            .cloned()
            .collect();
        if existing.is_empty() {
            return CloseResult::Nothing;
        }
        let dirty: Vec<_> = existing
            .iter()
            .filter(|id| self.tab(id).is_some_and(|tab| tab.dirty))
            .cloned()
            .collect();
        if dirty.is_empty() {
            CloseResult::Closed(existing)
        } else {
            CloseResult::NeedsConfirmation(dirty)
        }
    }

    /// Closes tabs immediately. Call `request_close` first when dirty tabs need
    /// application-level confirmation.
    pub fn close(&mut self, ids: &[TabId]) -> CloseResult<TabId> {
        let result = self.request_close(ids);
        let CloseResult::Closed(to_close) = &result else {
            return result;
        };
        self.close_force(to_close);
        result
    }

    pub fn close_force(&mut self, ids: &[TabId]) -> Vec<TabId> {
        let old_active_index = self.active.as_ref().and_then(|id| self.index_of(id));
        let mut closed = Vec::new();
        let mut index = 0;
        while index < self.tabs.len() {
            if ids.contains(&self.tabs[index].id) {
                let tab = self.tabs.remove(index);
                closed.push(tab.id.clone());
                self.closed.push(tab);
            } else {
                index += 1;
            }
        }
        for id in &closed {
            self.remove_identity(id);
        }
        if self.active.is_none() {
            let replacement = self
                .mru
                .iter()
                .find(|id| self.index_of(id).is_some())
                .cloned()
                .or_else(|| {
                    old_active_index
                        .and_then(|index| {
                            self.tabs.get(index.min(self.tabs.len().saturating_sub(1)))
                        })
                        .map(|tab| tab.id.clone())
                });
            if let Some(id) = replacement {
                self.activate(&id);
            }
        }
        closed
    }

    pub fn close_others(&mut self, keep: &TabId, include_pinned: bool) -> CloseResult<TabId> {
        let ids: Vec<_> = self
            .tabs
            .iter()
            .filter(|tab| tab.id != *keep && (include_pinned || !tab.pinned))
            .map(|tab| tab.id.clone())
            .collect();
        self.close(&ids)
    }

    pub fn close_right(&mut self, id: &TabId, include_pinned: bool) -> CloseResult<TabId> {
        let Some(index) = self.index_of(id) else {
            return CloseResult::Nothing;
        };
        let ids: Vec<_> = self.tabs[index + 1..]
            .iter()
            .filter(|tab| include_pinned || !tab.pinned)
            .map(|tab| tab.id.clone())
            .collect();
        self.close(&ids)
    }

    pub fn close_saved(&mut self) -> CloseResult<TabId> {
        let ids: Vec<_> = self
            .tabs
            .iter()
            .filter(|tab| !tab.dirty && !tab.pinned)
            .map(|tab| tab.id.clone())
            .collect();
        self.close(&ids)
    }

    /// Reorders only inside the pinned or unpinned region.
    pub fn reorder(&mut self, id: &TabId, before: Option<&TabId>) -> bool {
        let Some(from) = self.index_of(id) else {
            return false;
        };
        let pinned = self.tabs[from].pinned;
        let target = match before {
            Some(target) => {
                let Some(index) = self.index_of(target) else {
                    return false;
                };
                if self.tabs[index].pinned != pinned {
                    return false;
                }
                index
            }
            None => self
                .tabs
                .iter()
                .rposition(|tab| tab.pinned == pinned)
                .map_or(from, |index| index + 1),
        };
        let tab = self.tabs.remove(from);
        let adjusted = if from < target {
            target.saturating_sub(1)
        } else {
            target
        };
        self.tabs.insert(adjusted.min(self.tabs.len()), tab);
        from != adjusted
    }

    /// Removes selected tabs for insertion into another group. Dirty tabs are
    /// transferred, not closed, so no confirmation is needed.
    pub fn take_selected(&mut self) -> Option<TabTransfer<TabId>> {
        if self.selected.is_empty() {
            return None;
        }
        let ids = self.selected.clone();
        let active = self.active.clone().filter(|id| ids.contains(id));
        let mut tabs = Vec::new();
        let mut index = 0;
        while index < self.tabs.len() {
            if ids.contains(&self.tabs[index].id) {
                tabs.push(self.tabs.remove(index));
            } else {
                index += 1;
            }
        }
        for id in &ids {
            self.remove_identity(id);
        }
        if self.active.is_none()
            && let Some(id) = self.tabs.first().map(|tab| tab.id.clone())
        {
            self.activate(&id);
        }
        Some(TabTransfer { tabs, active })
    }

    pub fn insert_transfer(&mut self, transfer: TabTransfer<TabId>, before: Option<&TabId>) {
        let mut insertion = before
            .and_then(|id| self.index_of(id))
            .unwrap_or(self.tabs.len());
        for tab in transfer.tabs {
            if self.index_of(&tab.id).is_none() {
                self.tabs.insert(insertion.min(self.tabs.len()), tab);
                insertion += 1;
            }
        }
        self.normalize_pinned();
        if let Some(active) = transfer.active {
            self.activate(&active);
        }
    }

    pub fn reopen_last_closed(&mut self) -> Option<TabId> {
        let tab = self.closed.pop()?;
        let id = tab.id.clone();
        self.insert_tab(tab, None);
        self.activate(&id);
        Some(id)
    }

    fn insert_tab(&mut self, tab: Tab<TabId>, before: Option<&TabId>) {
        let fallback = if tab.pinned {
            self.tabs
                .iter()
                .take_while(|candidate| candidate.pinned)
                .count()
        } else {
            self.tabs.len()
        };
        let index = before
            .and_then(|id| self.index_of(id))
            .filter(|index| self.tabs[*index].pinned == tab.pinned)
            .unwrap_or(fallback);
        self.tabs.insert(index, tab);
    }

    fn normalize_pinned(&mut self) {
        self.tabs.sort_by_key(|tab| !tab.pinned);
    }
    fn index_of(&self, id: &TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == *id)
    }
    fn tab_mut(&mut self, id: &TabId) -> Option<&mut Tab<TabId>> {
        self.tabs.iter_mut().find(|tab| tab.id == *id)
    }
    fn touch_mru(&mut self, id: &TabId) {
        self.mru.retain(|candidate| candidate != id);
        self.mru.insert(0, id.clone());
    }
    fn remove_identity(&mut self, id: &TabId) {
        self.selected.retain(|candidate| candidate != id);
        self.mru.retain(|candidate| candidate != id);
        if self.active.as_ref() == Some(id) {
            self.active = None;
        }
        if self.anchor.as_ref() == Some(id) {
            self.anchor = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_preview_is_replaced_but_dirty_preview_becomes_permanent() {
        let mut tabs = TabState::default();
        tabs.open(
            Tab {
                id: 1,
                pinned: false,
                preview: true,
                dirty: false,
            },
            true,
        );
        tabs.open(
            Tab {
                id: 2,
                pinned: false,
                preview: true,
                dirty: false,
            },
            true,
        );
        assert_eq!(
            tabs.tabs().iter().map(|tab| tab.id).collect::<Vec<_>>(),
            vec![2]
        );
        tabs.set_dirty(&2, true);
        tabs.open(
            Tab {
                id: 3,
                pinned: false,
                preview: true,
                dirty: false,
            },
            true,
        );
        assert_eq!(
            tabs.tabs().iter().map(|tab| tab.id).collect::<Vec<_>>(),
            vec![2, 3]
        );
        assert!(!tabs.tabs()[0].preview);
    }

    #[test]
    fn preview_and_pinned_queries_follow_the_single_tab_record() {
        let mut tabs = TabState::new([Tab::new(1)]);
        assert!(tabs.set_preview(&1, true));
        assert!(tabs.is_preview(&1));
        assert!(tabs.set_pinned(&1, true));
        assert!(tabs.is_pinned(&1));
        assert!(!tabs.is_preview(&1));
        assert_eq!(tabs.tab(&1).map(|tab| tab.id), Some(1));
    }

    #[test]
    fn mru_activation_does_not_change_strip_order() {
        let mut tabs = TabState::new([Tab::new(1), Tab::new(2), Tab::new(3)]);
        tabs.activate(&2);
        tabs.activate(&3);
        assert_eq!(tabs.activate_mru(false), Some(2));
        assert_eq!(
            tabs.tabs().iter().map(|tab| tab.id).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
    }

    #[test]
    fn dirty_close_requires_confirmation_and_force_close_is_recoverable() {
        let mut tabs = TabState::new([Tab::new(1), Tab::new(2)]);
        tabs.set_dirty(&2, true);
        assert_eq!(
            tabs.request_close(&[1, 2]),
            CloseResult::NeedsConfirmation(vec![2])
        );
        assert_eq!(tabs.close_force(&[1, 2]), vec![1, 2]);
        assert_eq!(tabs.reopen_last_closed(), Some(2));
        assert_eq!(tabs.active(), Some(&2));
    }

    #[test]
    fn pinned_boundary_reorder_and_multi_selection_are_explicit() {
        let mut tabs = TabState::new([Tab::new(1), Tab::new(2), Tab::new(3)]);
        tabs.set_pinned(&1, true);
        assert!(!tabs.reorder(&2, Some(&1)));
        tabs.select(&2, false, false);
        tabs.select(&3, true, false);
        assert_eq!(tabs.selected(), &[2, 3]);
        let transfer = tabs.take_selected().unwrap();
        assert_eq!(
            transfer.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(),
            vec![2, 3]
        );
        let mut other = TabState::default();
        other.insert_transfer(transfer, None);
        assert_eq!(other.tabs().len(), 2);
        assert_eq!(other.active(), Some(&3));
    }

    #[test]
    fn bulk_close_policies_preserve_pinned_and_dirty_tabs() {
        let mut tabs = TabState::new([Tab::new(1), Tab::new(2), Tab::new(3), Tab::new(4)]);
        tabs.set_pinned(&1, true);
        tabs.set_dirty(&3, true);
        assert_eq!(tabs.close_saved(), CloseResult::Closed(vec![2, 4]));
        assert_eq!(
            tabs.tabs().iter().map(|tab| tab.id).collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(
            tabs.close_others(&1, false),
            CloseResult::NeedsConfirmation(vec![3])
        );
    }
}
