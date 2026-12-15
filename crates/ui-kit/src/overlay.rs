//! Overlay ordering, dismissal, modal blocking, pointer capture, and focus restoration.

use crate::focus::FocusId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    Modal,
    Menu,
    Popover,
    Tooltip,
    Toast,
    DragPreview,
}

impl OverlayKind {
    const fn layer(self) -> u8 {
        match self {
            Self::Modal => 10,
            Self::Menu | Self::Popover => 20,
            Self::Tooltip => 30,
            Self::Toast => 40,
            Self::DragPreview => 50,
        }
    }

    const fn interactive(self) -> bool {
        !matches!(self, Self::Tooltip | Self::DragPreview)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DismissPolicy {
    pub escape: bool,
    pub outside_pointer: bool,
}

impl DismissPolicy {
    pub const NONE: Self = Self {
        escape: false,
        outside_pointer: false,
    };
    pub const ESCAPE: Self = Self {
        escape: true,
        outside_pointer: false,
    };
    pub const TRANSIENT: Self = Self {
        escape: true,
        outside_pointer: true,
    };
}

#[derive(Clone, Debug, PartialEq)]
pub struct Overlay<Id> {
    pub id: Id,
    pub parent: Option<Id>,
    pub kind: OverlayKind,
    pub bounds: [f32; 4],
    pub dismiss: DismissPolicy,
    pub restore_focus: Option<FocusId>,
}

impl<Id> Overlay<Id> {
    pub fn new(id: Id, kind: OverlayKind, bounds: [f32; 4]) -> Self {
        validate_bounds(bounds);
        Self {
            id,
            parent: None,
            kind,
            bounds,
            dismiss: if matches!(kind, OverlayKind::Menu | OverlayKind::Popover) {
                DismissPolicy::TRANSIENT
            } else if kind == OverlayKind::Modal {
                DismissPolicy::ESCAPE
            } else {
                DismissPolicy::NONE
            },
            restore_focus: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverlayEvent<Id> {
    Routed(Id),
    Blocked(Id),
    Closed(Id),
    RestoreFocus(FocusId),
    CaptureStarted(Id),
    CaptureReleased(Id),
}

#[derive(Clone, Debug)]
struct Entry<Id> {
    overlay: Overlay<Id>,
    sequence: u64,
}

#[derive(Clone, Debug)]
pub struct OverlayManager<Id> {
    entries: Vec<Entry<Id>>,
    sequence: u64,
    capture: Option<Id>,
}

impl<Id> Default for OverlayManager<Id> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            sequence: 0,
            capture: None,
        }
    }
}

impl<Id: Clone + Eq> OverlayManager<Id> {
    pub fn overlays_in_paint_order(&self) -> Vec<&Overlay<Id>> {
        let mut entries: Vec<_> = self.entries.iter().collect();
        entries.sort_by_key(|entry| (entry.overlay.kind.layer(), entry.sequence));
        entries.into_iter().map(|entry| &entry.overlay).collect()
    }

    pub fn overlay(&self, id: &Id) -> Option<&Overlay<Id>> {
        self.entries
            .iter()
            .find(|entry| entry.overlay.id == *id)
            .map(|entry| &entry.overlay)
    }

    pub fn captured(&self) -> Option<&Id> {
        self.capture.as_ref()
    }

    /// Opens or replaces an overlay. Invalid parent links are cleared.
    pub fn open(&mut self, mut overlay: Overlay<Id>) {
        validate_bounds(overlay.bounds);
        if overlay
            .parent
            .as_ref()
            .is_some_and(|parent| self.overlay(parent).is_none() || *parent == overlay.id)
        {
            overlay.parent = None;
        }
        if let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.overlay.id == overlay.id)
        {
            self.entries.remove(index);
        }
        self.sequence = self.sequence.wrapping_add(1);
        self.entries.push(Entry {
            overlay,
            sequence: self.sequence,
        });
    }

    pub fn update_bounds(&mut self, id: &Id, bounds: [f32; 4]) -> bool {
        validate_bounds(bounds);
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.overlay.id == *id)
        else {
            return false;
        };
        entry.overlay.bounds = bounds;
        true
    }

    /// Closes an overlay and all descendants. Focus restoration uses the root
    /// overlay's requested target after every descendant is gone.
    pub fn close(&mut self, id: &Id) -> Vec<OverlayEvent<Id>> {
        let Some(root) = self.overlay(id).cloned() else {
            return Vec::new();
        };
        let mut closing = vec![id.clone()];
        let mut cursor = 0;
        while cursor < closing.len() {
            let parent = closing[cursor].clone();
            for child in self
                .entries
                .iter()
                .filter(|entry| entry.overlay.parent.as_ref() == Some(&parent))
                .map(|entry| entry.overlay.id.clone())
            {
                if !closing.contains(&child) {
                    closing.push(child);
                }
            }
            cursor += 1;
        }
        let paint = self.paint_ids();
        closing.sort_by_key(|candidate| {
            std::cmp::Reverse(paint.iter().position(|id| id == candidate).unwrap_or(0))
        });
        let mut events = Vec::new();
        for closing_id in &closing {
            self.entries.retain(|entry| entry.overlay.id != *closing_id);
            if self.capture.as_ref() == Some(closing_id) {
                self.capture = None;
                events.push(OverlayEvent::CaptureReleased(closing_id.clone()));
            }
            events.push(OverlayEvent::Closed(closing_id.clone()));
        }
        if let Some(focus) = root.restore_focus {
            events.push(OverlayEvent::RestoreFocus(focus));
        }
        events
    }

    pub fn escape(&mut self) -> Vec<OverlayEvent<Id>> {
        let candidate = self
            .overlays_in_paint_order()
            .into_iter()
            .rev()
            .find(|overlay| overlay.dismiss.escape)
            .map(|overlay| overlay.id.clone());
        candidate.map_or_else(Vec::new, |id| self.close(&id))
    }

    /// Routes a pointer press to the topmost interactive overlay. Transient
    /// overlays above the hit target close first. A modal blocks background.
    pub fn pointer_down(&mut self, point: [f32; 2]) -> Vec<OverlayEvent<Id>> {
        assert!(point.into_iter().all(f32::is_finite));
        if let Some(capture) = self.capture.clone()
            && self.overlay(&capture).is_some()
        {
            return vec![OverlayEvent::Routed(capture)];
        }
        let paint = self.paint_ids();
        let hit = paint
            .iter()
            .rev()
            .find(|id| {
                self.overlay(id).is_some_and(|overlay| {
                    overlay.kind.interactive() && contains(overlay.bounds, point)
                })
            })
            .cloned();
        let mut events = Vec::new();
        let hit_position = hit
            .as_ref()
            .and_then(|id| paint.iter().position(|candidate| candidate == id));
        let to_close: Vec<_> = paint
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(index, id)| {
                let overlay = self.overlay(id)?;
                (overlay.dismiss.outside_pointer
                    && !contains(overlay.bounds, point)
                    && hit_position.is_none_or(|hit| index > hit))
                .then_some(id.clone())
            })
            .collect();
        for id in to_close {
            if self.overlay(&id).is_some() {
                events.extend(self.close(&id));
            }
        }
        if let Some(id) = hit
            && self.overlay(&id).is_some()
        {
            events.push(OverlayEvent::Routed(id));
            return events;
        }
        if let Some(modal) = self
            .overlays_in_paint_order()
            .into_iter()
            .rev()
            .find(|overlay| overlay.kind == OverlayKind::Modal)
        {
            events.push(OverlayEvent::Blocked(modal.id.clone()));
        }
        events
    }

    pub fn capture_pointer(&mut self, id: &Id) -> Option<OverlayEvent<Id>> {
        if self.overlay(id).is_none() || self.capture.as_ref() == Some(id) {
            return None;
        }
        self.capture = Some(id.clone());
        Some(OverlayEvent::CaptureStarted(id.clone()))
    }

    pub fn release_pointer(&mut self) -> Option<OverlayEvent<Id>> {
        self.capture.take().map(OverlayEvent::CaptureReleased)
    }

    fn paint_ids(&self) -> Vec<Id> {
        self.overlays_in_paint_order()
            .into_iter()
            .map(|overlay| overlay.id.clone())
            .collect()
    }
}

fn validate_bounds(bounds: [f32; 4]) {
    assert!(bounds.into_iter().all(f32::is_finite));
    assert!(bounds[2] >= 0.0 && bounds[3] >= 0.0);
}

fn contains([x, y, width, height]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    px >= x && px < x + width && py >= y && py < y + height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paint_order_uses_semantic_layers_then_open_sequence() {
        let mut manager = OverlayManager::default();
        manager.open(Overlay::new(1, OverlayKind::Toast, [0.0, 0.0, 10.0, 10.0]));
        manager.open(Overlay::new(
            2,
            OverlayKind::Modal,
            [0.0, 0.0, 100.0, 100.0],
        ));
        manager.open(Overlay::new(3, OverlayKind::Menu, [0.0, 0.0, 20.0, 20.0]));
        assert_eq!(
            manager
                .overlays_in_paint_order()
                .iter()
                .map(|overlay| overlay.id)
                .collect::<Vec<_>>(),
            vec![2, 3, 1]
        );
    }

    #[test]
    fn closing_parent_cascades_and_restores_focus_once() {
        let mut manager = OverlayManager::default();
        let mut parent = Overlay::new(1, OverlayKind::Menu, [10.0, 10.0, 100.0, 100.0]);
        parent.restore_focus = Some(FocusId::new(9));
        manager.open(parent);
        let mut child = Overlay::new(2, OverlayKind::Menu, [110.0, 10.0, 100.0, 100.0]);
        child.parent = Some(1);
        manager.open(child);
        assert_eq!(
            manager.close(&1),
            vec![
                OverlayEvent::Closed(2),
                OverlayEvent::Closed(1),
                OverlayEvent::RestoreFocus(FocusId::new(9))
            ]
        );
    }

    #[test]
    fn outside_click_closes_transients_and_modal_blocks_background() {
        let mut manager = OverlayManager::default();
        manager.open(Overlay::new(
            1,
            OverlayKind::Modal,
            [20.0, 20.0, 100.0, 100.0],
        ));
        let mut menu = Overlay::new(2, OverlayKind::Menu, [40.0, 40.0, 40.0, 40.0]);
        menu.parent = Some(1);
        manager.open(menu);
        let events = manager.pointer_down([5.0, 5.0]);
        assert!(events.contains(&OverlayEvent::Closed(2)));
        assert!(events.contains(&OverlayEvent::Blocked(1)));
    }

    #[test]
    fn clicking_parent_closes_child_then_routes_to_parent() {
        let mut manager = OverlayManager::default();
        manager.open(Overlay::new(1, OverlayKind::Menu, [0.0, 0.0, 100.0, 100.0]));
        let mut child = Overlay::new(2, OverlayKind::Menu, [100.0, 0.0, 100.0, 100.0]);
        child.parent = Some(1);
        manager.open(child);
        let events = manager.pointer_down([20.0, 20.0]);
        assert_eq!(
            events,
            vec![OverlayEvent::Closed(2), OverlayEvent::Routed(1)]
        );
    }

    #[test]
    fn pointer_capture_overrides_hit_testing_and_releases_on_close() {
        let mut manager = OverlayManager::default();
        manager.open(Overlay::new(
            1,
            OverlayKind::Popover,
            [0.0, 0.0, 20.0, 20.0],
        ));
        assert_eq!(
            manager.capture_pointer(&1),
            Some(OverlayEvent::CaptureStarted(1))
        );
        assert_eq!(
            manager.pointer_down([500.0, 500.0]),
            vec![OverlayEvent::Routed(1)]
        );
        let events = manager.close(&1);
        assert_eq!(events[0], OverlayEvent::CaptureReleased(1));
        assert_eq!(manager.captured(), None);
    }

    #[test]
    fn escape_closes_only_the_topmost_dismissible_overlay() {
        let mut manager = OverlayManager::default();
        manager.open(Overlay::new(
            1,
            OverlayKind::Modal,
            [0.0, 0.0, 100.0, 100.0],
        ));
        manager.open(Overlay::new(2, OverlayKind::Menu, [10.0, 10.0, 20.0, 20.0]));
        assert_eq!(manager.escape(), vec![OverlayEvent::Closed(2)]);
        assert!(manager.overlay(&1).is_some());
    }
}
