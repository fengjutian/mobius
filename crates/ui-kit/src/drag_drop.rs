//! Drag activation, insertion slots, and edge auto-scroll strength.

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
}
