//! Horizontal toolbar layout and command-oriented interaction state.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolbarItem<Id, GroupId> {
    pub id: Id,
    pub group: GroupId,
    /// Larger values remain visible before smaller values when space is tight.
    pub priority: u16,
    pub enabled: bool,
    pub visible: bool,
    pub checked: bool,
    pub shortcut: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolbarEvent<Id> {
    Activated(Id),
    Focused(Id),
    OpenOverflow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolbarOverflow<Id> {
    pub visible: Vec<Id>,
    pub overflowed: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolbarState<Id, GroupId> {
    items: Vec<ToolbarItem<Id, GroupId>>,
    focused: Option<Id>,
}

impl<Id: Clone + Eq, GroupId: Clone + Eq> ToolbarState<Id, GroupId> {
    pub fn new(items: impl IntoIterator<Item = ToolbarItem<Id, GroupId>>) -> Self {
        let mut state = Self {
            items: Vec::new(),
            focused: None,
        };
        state.set_items(items);
        state
    }

    pub fn items(&self) -> &[ToolbarItem<Id, GroupId>] {
        &self.items
    }
    pub fn focused(&self) -> Option<&Id> {
        self.focused.as_ref()
    }

    /// Replaces command snapshots while preserving focus by stable identifier.
    pub fn set_items(&mut self, items: impl IntoIterator<Item = ToolbarItem<Id, GroupId>>) {
        self.items.clear();
        for item in items {
            if !self.items.iter().any(|existing| existing.id == item.id) {
                self.items.push(item);
            }
        }
        if self.focused.as_ref().is_some_and(|id| !self.can_focus(id)) {
            self.focused = None;
        }
    }

    pub fn focus(&mut self, id: &Id) -> Option<ToolbarEvent<Id>> {
        if !self.can_focus(id) {
            return None;
        }
        self.focused = Some(id.clone());
        Some(ToolbarEvent::Focused(id.clone()))
    }

    pub fn move_focus(&mut self, forward: bool) -> Option<ToolbarEvent<Id>> {
        let candidates: Vec<_> = self
            .items
            .iter()
            .filter(|item| item.visible && item.enabled)
            .collect();
        if candidates.is_empty() {
            self.focused = None;
            return None;
        }
        let current = self
            .focused
            .as_ref()
            .and_then(|id| candidates.iter().position(|item| &item.id == id));
        let index = match (current, forward) {
            (Some(index), true) => (index + 1) % candidates.len(),
            (Some(0), false) | (None, false) => candidates.len() - 1,
            (Some(index), false) => index - 1,
            (None, true) => 0,
        };
        let id = candidates[index].id.clone();
        self.focused = Some(id.clone());
        Some(ToolbarEvent::Focused(id))
    }

    pub fn move_group(&mut self, forward: bool) -> Option<ToolbarEvent<Id>> {
        let current = self.focused.as_ref()?;
        let current_index = self.items.iter().position(|item| &item.id == current)?;
        let group = self.items[current_index].group.clone();
        let indices: Box<dyn Iterator<Item = usize>> = if forward {
            Box::new(current_index + 1..self.items.len())
        } else {
            Box::new((0..current_index).rev())
        };
        let target = indices
            .filter(|index| {
                let item = &self.items[*index];
                item.visible && item.enabled && item.group != group
            })
            .map(|index| self.items[index].id.clone())
            .next()?;
        self.focus(&target)
    }

    pub fn activate(&self, id: &Id) -> Option<ToolbarEvent<Id>> {
        self.can_focus(id)
            .then(|| ToolbarEvent::Activated(id.clone()))
    }

    pub fn activate_focused(&self) -> Option<ToolbarEvent<Id>> {
        self.focused.as_ref().and_then(|id| self.activate(id))
    }

    /// Selects commands for a width budget by priority, then restores source order.
    pub fn resolve_overflow(
        &self,
        widths: &[f32],
        available_width: f32,
        gap: f32,
    ) -> ToolbarOverflow<Id> {
        assert_eq!(widths.len(), self.items.len());
        assert!(available_width.is_finite() && available_width >= 0.0);
        assert!(gap.is_finite() && gap >= 0.0);
        assert!(
            widths
                .iter()
                .all(|width| width.is_finite() && *width >= 0.0)
        );
        let mut ranked: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.visible)
            .map(|(index, item)| (index, item.priority))
            .collect();
        ranked.sort_by_key(|(index, priority)| (std::cmp::Reverse(*priority), *index));
        let mut selected = vec![false; self.items.len()];
        let mut used = 0.0;
        let mut count = 0;
        for (index, _) in ranked {
            let needed = widths[index] + if count == 0 { 0.0 } else { gap };
            if used + needed <= available_width {
                selected[index] = true;
                used += needed;
                count += 1;
            }
        }
        let mut visible = Vec::new();
        let mut overflowed = Vec::new();
        for (index, item) in self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.visible)
        {
            if selected[index] {
                visible.push(item.id.clone());
            } else {
                overflowed.push(item.id.clone());
            }
        }
        ToolbarOverflow {
            visible,
            overflowed,
        }
    }

    fn can_focus(&self, id: &Id) -> bool {
        self.items
            .iter()
            .any(|item| &item.id == id && item.visible && item.enabled)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarHit {
    Item(usize),
    Overflow,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolbarLayout {
    bounds: [f32; 4],
    items: Vec<[f32; 4]>,
    visible: usize,
    overflow: Option<[f32; 4]>,
}

impl ToolbarLayout {
    pub fn new(
        bounds: [f32; 4],
        item_widths: &[f32],
        padding: f32,
        gap: f32,
        overflow_width: f32,
    ) -> Self {
        validate(bounds, item_widths, padding, gap, overflow_width);
        let inner_width = (bounds[2] - padding * 2.0).max(0.0);
        let all_width =
            item_widths.iter().sum::<f32>() + gap * item_widths.len().saturating_sub(1) as f32;
        let needs_overflow = all_width > inner_width;
        let item_budget = if needs_overflow {
            (inner_width - overflow_width - if item_widths.is_empty() { 0.0 } else { gap }).max(0.0)
        } else {
            inner_width
        };
        let mut items = Vec::new();
        let mut used = 0.0;
        for width in item_widths {
            let needed = if items.is_empty() {
                *width
            } else {
                gap + *width
            };
            if used + needed > item_budget {
                break;
            }
            used += needed;
            items.push([0.0, 0.0, *width, bounds[3] - padding * 2.0]);
        }
        let visible = items.len();
        let mut x = bounds[0] + padding;
        for item in &mut items {
            item[0] = x;
            item[1] = bounds[1] + padding;
            x += item[2] + gap;
        }
        let overflow = (visible < item_widths.len()).then_some([
            bounds[0] + bounds[2] - padding - overflow_width,
            bounds[1] + padding,
            overflow_width,
            (bounds[3] - padding * 2.0).max(0.0),
        ]);
        Self {
            bounds,
            items,
            visible,
            overflow,
        }
    }

    pub fn bounds(&self) -> [f32; 4] {
        self.bounds
    }
    pub fn visible_range(&self) -> std::ops::Range<usize> {
        0..self.visible
    }
    pub fn item_bounds(&self, index: usize) -> Option<[f32; 4]> {
        self.items.get(index).copied()
    }
    pub fn overflow_bounds(&self) -> Option<[f32; 4]> {
        self.overflow
    }
    pub fn hit(&self, point: [f32; 2]) -> Option<ToolbarHit> {
        assert!(point.into_iter().all(f32::is_finite));
        if self.overflow.is_some_and(|bounds| contains(bounds, point)) {
            return Some(ToolbarHit::Overflow);
        }
        self.items
            .iter()
            .position(|bounds| contains(*bounds, point))
            .map(ToolbarHit::Item)
    }
}

fn validate(bounds: [f32; 4], widths: &[f32], padding: f32, gap: f32, overflow: f32) {
    assert!(bounds.into_iter().all(f32::is_finite));
    assert!(bounds[2] >= 0.0 && bounds[3] >= 0.0);
    assert!(
        widths
            .iter()
            .all(|value| value.is_finite() && *value >= 0.0)
    );
    assert!(
        [padding, gap, overflow]
            .into_iter()
            .all(|value| value.is_finite() && value >= 0.0)
    );
}

fn contains([x, y, width, height]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    px >= x && px < x + width && py >= y && py < y + height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitting_items_use_the_whole_toolbar_without_overflow() {
        let layout = ToolbarLayout::new([10.0, 20.0, 160.0, 32.0], &[30.0, 40.0], 4.0, 6.0, 24.0);
        assert_eq!(layout.visible_range(), 0..2);
        assert_eq!(layout.item_bounds(1), Some([50.0, 24.0, 40.0, 24.0]));
        assert_eq!(layout.overflow_bounds(), None);
    }

    #[test]
    fn overflow_reserves_the_trailing_slot_and_is_hit_first() {
        let layout =
            ToolbarLayout::new([0.0, 0.0, 120.0, 32.0], &[36.0, 36.0, 36.0], 4.0, 4.0, 24.0);
        assert_eq!(layout.visible_range(), 0..2);
        assert_eq!(layout.overflow_bounds(), Some([92.0, 4.0, 24.0, 24.0]));
        assert_eq!(layout.hit([100.0, 10.0]), Some(ToolbarHit::Overflow));
        assert_eq!(layout.hit([45.0, 10.0]), Some(ToolbarHit::Item(1)));
    }

    fn item(id: u8, group: u8, priority: u16, enabled: bool) -> ToolbarItem<u8, u8> {
        ToolbarItem {
            id,
            group,
            priority,
            enabled,
            visible: true,
            checked: false,
            shortcut: None,
        }
    }

    #[test]
    fn state_navigates_enabled_commands_and_activates_focus() {
        let mut state = ToolbarState::new([
            item(1, 1, 0, true),
            item(2, 1, 0, false),
            item(3, 2, 0, true),
        ]);
        assert_eq!(state.move_focus(true), Some(ToolbarEvent::Focused(1)));
        assert_eq!(state.move_focus(true), Some(ToolbarEvent::Focused(3)));
        assert_eq!(state.activate_focused(), Some(ToolbarEvent::Activated(3)));
        assert_eq!(state.move_group(false), Some(ToolbarEvent::Focused(1)));
    }

    #[test]
    fn overflow_prefers_priority_but_preserves_visual_order() {
        let state = ToolbarState::new([
            item(1, 1, 1, true),
            item(2, 1, 9, true),
            item(3, 2, 5, true),
        ]);
        let result = state.resolve_overflow(&[30.0, 30.0, 30.0], 64.0, 4.0);
        assert_eq!(result.visible, [2, 3]);
        assert_eq!(result.overflowed, [1]);
    }

    #[test]
    fn refresh_preserves_valid_focus_and_drops_removed_focus() {
        let mut state = ToolbarState::new([item(1, 1, 0, true), item(2, 1, 0, true)]);
        state.focus(&2);
        state.set_items([item(2, 1, 3, true), item(3, 2, 0, true)]);
        assert_eq!(state.focused(), Some(&2));
        state.set_items([item(3, 2, 0, true)]);
        assert_eq!(state.focused(), None);
    }
}
