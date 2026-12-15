//! Drag activation, target negotiation, async drops, and edge auto-scroll.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropEffect {
    Move,
    Copy,
    Link,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropTarget<TargetId, ContainerId> {
    pub id: TargetId,
    pub container: ContainerId,
    pub allowed: Vec<DropEffect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropToken(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropRequest<Payload, TargetId, ContainerId> {
    pub payload: Payload,
    pub source: ContainerId,
    pub target: DropTarget<TargetId, ContainerId>,
    pub effect: DropEffect,
    pub token: DropToken,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DragDropEvent<TargetId> {
    Started,
    TargetChanged(Option<TargetId>),
    EffectChanged(DropEffect),
    Expand(TargetId),
    Completed(DropEffect),
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum DragPhase {
    Idle,
    Dragging,
    Dropping(DropToken),
}

/// State shared by pointer, keyboard, and cross-container drag interactions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragDropState<Payload, TargetId, ContainerId> {
    phase: DragPhase,
    payload: Option<Payload>,
    source: Option<ContainerId>,
    target: Option<DropTarget<TargetId, ContainerId>>,
    effect: DropEffect,
    version: u64,
    hover_started_at: Option<u64>,
    expanded_target: Option<TargetId>,
}

impl<Payload: Clone, TargetId: Clone + Eq, ContainerId: Clone + Eq> Default
    for DragDropState<Payload, TargetId, ContainerId>
{
    fn default() -> Self {
        Self {
            phase: DragPhase::Idle,
            payload: None,
            source: None,
            target: None,
            effect: DropEffect::Move,
            version: 0,
            hover_started_at: None,
            expanded_target: None,
        }
    }
}

impl<Payload: Clone, TargetId: Clone + Eq, ContainerId: Clone + Eq>
    DragDropState<Payload, TargetId, ContainerId>
{
    pub fn is_dragging(&self) -> bool {
        self.phase == DragPhase::Dragging
    }
    pub fn is_dropping(&self) -> bool {
        matches!(self.phase, DragPhase::Dropping(_))
    }
    pub const fn effect(&self) -> DropEffect {
        self.effect
    }
    pub fn target(&self) -> Option<&DropTarget<TargetId, ContainerId>> {
        self.target.as_ref()
    }

    pub fn start(&mut self, payload: Payload, source: ContainerId) -> DragDropEvent<TargetId> {
        self.version = self.version.wrapping_add(1).max(1);
        self.phase = DragPhase::Dragging;
        self.payload = Some(payload);
        self.source = Some(source);
        self.target = None;
        self.effect = DropEffect::Move;
        self.hover_started_at = None;
        self.expanded_target = None;
        DragDropEvent::Started
    }

    /// Updates target feedback and chooses the requested effect when allowed.
    pub fn enter(
        &mut self,
        target: DropTarget<TargetId, ContainerId>,
        requested: DropEffect,
        now_ms: u64,
    ) -> Vec<DragDropEvent<TargetId>> {
        if !self.is_dragging() {
            return Vec::new();
        }
        let changed = self
            .target
            .as_ref()
            .is_none_or(|current| current.id != target.id || current.container != target.container);
        let effect = if target.allowed.contains(&requested) {
            requested
        } else if target.allowed.contains(&DropEffect::Move) {
            DropEffect::Move
        } else if target.allowed.contains(&DropEffect::Copy) {
            DropEffect::Copy
        } else if target.allowed.contains(&DropEffect::Link) {
            DropEffect::Link
        } else {
            self.effect
        };
        let mut events = Vec::new();
        if changed {
            self.hover_started_at = Some(now_ms);
            self.expanded_target = None;
            events.push(DragDropEvent::TargetChanged(Some(target.id.clone())));
        }
        if effect != self.effect {
            self.effect = effect;
            events.push(DragDropEvent::EffectChanged(effect));
        }
        self.target = Some(target);
        events
    }

    pub fn leave(&mut self) -> Option<DragDropEvent<TargetId>> {
        if !self.is_dragging() || self.target.take().is_none() {
            return None;
        }
        self.hover_started_at = None;
        self.expanded_target = None;
        Some(DragDropEvent::TargetChanged(None))
    }

    /// Emits one expansion request after continuously hovering the same target.
    pub fn poll_expand(&mut self, now_ms: u64, delay_ms: u64) -> Option<DragDropEvent<TargetId>> {
        if !self.is_dragging() {
            return None;
        }
        let target = self.target.as_ref()?.id.clone();
        let started = self.hover_started_at?;
        if now_ms.saturating_sub(started) < delay_ms
            || self.expanded_target.as_ref() == Some(&target)
        {
            return None;
        }
        self.expanded_target = Some(target.clone());
        Some(DragDropEvent::Expand(target))
    }

    pub fn request_drop(&mut self) -> Option<DropRequest<Payload, TargetId, ContainerId>> {
        if !self.is_dragging() {
            return None;
        }
        let target = self.target.clone()?;
        if !target.allowed.contains(&self.effect) {
            return None;
        }
        let token = DropToken(self.version);
        self.phase = DragPhase::Dropping(token);
        Some(DropRequest {
            payload: self.payload.clone()?,
            source: self.source.clone()?,
            target,
            effect: self.effect,
            token,
        })
    }

    /// Ignores completion from a superseded drag operation.
    pub fn finish_drop(
        &mut self,
        token: DropToken,
        result: Result<(), String>,
    ) -> Option<DragDropEvent<TargetId>> {
        if self.phase != DragPhase::Dropping(token) {
            return None;
        }
        let effect = self.effect;
        self.reset();
        Some(match result {
            Ok(()) => DragDropEvent::Completed(effect),
            Err(error) => DragDropEvent::Failed(error.trim().to_owned()),
        })
    }

    pub fn cancel(&mut self) -> Option<DragDropEvent<TargetId>> {
        if self.phase == DragPhase::Idle {
            return None;
        }
        self.version = self.version.wrapping_add(1).max(1);
        self.reset();
        Some(DragDropEvent::Cancelled)
    }

    fn reset(&mut self) {
        self.phase = DragPhase::Idle;
        self.payload = None;
        self.source = None;
        self.target = None;
        self.hover_started_at = None;
        self.expanded_target = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragGesture {
    origin: [f32; 2],
    threshold: f32,
}

impl DragGesture {
    pub fn new(origin: [f32; 2], threshold: f32) -> Self {
        assert!(origin.into_iter().all(f32::is_finite));
        assert!(threshold.is_finite() && threshold >= 0.0);
        Self { origin, threshold }
    }
    pub fn activated(self, point: [f32; 2]) -> bool {
        assert!(point.into_iter().all(f32::is_finite));
        let dx = point[0] - self.origin[0];
        let dy = point[1] - self.origin[1];
        dx * dx + dy * dy >= self.threshold * self.threshold
    }
}

/// Returns a signed strength in `-1..=1`; negative scrolls toward the start.
pub fn edge_scroll(position: f32, start: f32, end: f32, edge: f32) -> f32 {
    assert!([position, start, end, edge].into_iter().all(f32::is_finite));
    assert!(end >= start && edge > 0.0);
    if position < start + edge {
        -((start + edge - position) / edge).clamp(0.0, 1.0)
    } else if position > end - edge {
        ((position - (end - edge)) / edge).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub fn insertion_index(midpoints: &[f32], position: f32) -> usize {
    assert!(position.is_finite() && midpoints.iter().all(|v| v.is_finite()));
    midpoints.partition_point(|midpoint| position >= *midpoint)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_starts_only_after_the_threshold() {
        let drag = DragGesture::new([10.0, 10.0], 5.0);
        assert!(!drag.activated([13.0, 13.0]));
        assert!(drag.activated([13.0, 14.0]));
    }
    #[test]
    fn insertion_and_edge_scroll_are_stable_at_boundaries() {
        assert_eq!(insertion_index(&[10.0, 20.0, 30.0], 20.0), 2);
        assert_eq!(edge_scroll(5.0, 0.0, 100.0, 20.0), -0.75);
        assert_eq!(edge_scroll(50.0, 0.0, 100.0, 20.0), 0.0);
        assert_eq!(edge_scroll(95.0, 0.0, 100.0, 20.0), 0.75);
    }

    fn target(id: u8, container: u8, allowed: Vec<DropEffect>) -> DropTarget<u8, u8> {
        DropTarget {
            id,
            container,
            allowed,
        }
    }

    #[test]
    fn target_negotiates_effect_and_supports_cross_container_drop() {
        let mut state = DragDropState::<&str, u8, u8>::default();
        assert_eq!(state.start("row", 1), DragDropEvent::Started);
        assert_eq!(
            state.enter(target(9, 2, vec![DropEffect::Copy]), DropEffect::Move, 10),
            vec![
                DragDropEvent::TargetChanged(Some(9)),
                DragDropEvent::EffectChanged(DropEffect::Copy)
            ]
        );
        let request = state.request_drop().unwrap();
        assert_eq!(
            (request.source, request.target.container, request.effect),
            (1, 2, DropEffect::Copy)
        );
        assert_eq!(
            state.finish_drop(request.token, Ok(())),
            Some(DragDropEvent::Completed(DropEffect::Copy))
        );
    }

    #[test]
    fn hover_expansion_is_emitted_once_per_target() {
        let mut state = DragDropState::<(), u8, u8>::default();
        state.start((), 1);
        state.enter(target(2, 1, vec![DropEffect::Move]), DropEffect::Move, 100);
        assert_eq!(state.poll_expand(599, 500), None);
        assert_eq!(state.poll_expand(600, 500), Some(DragDropEvent::Expand(2)));
        assert_eq!(state.poll_expand(900, 500), None);
    }

    #[test]
    fn cancelled_or_superseded_drop_rejects_stale_completion() {
        let mut state = DragDropState::<(), u8, u8>::default();
        state.start((), 1);
        state.enter(target(2, 1, vec![DropEffect::Move]), DropEffect::Move, 0);
        let stale = state.request_drop().unwrap().token;
        assert_eq!(state.cancel(), Some(DragDropEvent::Cancelled));
        state.start((), 1);
        assert_eq!(state.finish_drop(stale, Ok(())), None);
    }
}
