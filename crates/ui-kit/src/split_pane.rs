//! Layout and drag geometry for two panes separated by a divider.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitAxis {
    Horizontal,
    Vertical,
}

impl SplitAxis {
    /// Convert a pointer to a clamped fraction along [x, y, width, height].
    pub fn drag_fraction(
        self,
        [x, y, width, height]: [f32; 4],
        [pointer_x, pointer_y]: [f32; 2],
        limits: std::ops::RangeInclusive<f32>,
    ) -> f32 {
        let (offset, extent) = match self {
            Self::Horizontal => (pointer_x - x, width),
            Self::Vertical => (pointer_y - y, height),
        };
        (offset / extent.max(1.0)).clamp(*limits.start(), *limits.end())
    }
}

/// Rectangles are stored as [x, y, width, height] in logical pixels.
pub struct SplitLayout {
    pub first: [f32; 4],
    pub divider: [f32; 4],
    pub second: [f32; 4],
}

impl SplitLayout {
    /// Place both panes using explicit primary-axis extents. The bounds supply
    /// the origin and cross-axis extent. The caller budgets the primary extent.
    pub fn from_extents(
        [x, y, width, height]: [f32; 4],
        axis: SplitAxis,
        first: f32,
        divider: f32,
        second: f32,
    ) -> Self {
        match axis {
            SplitAxis::Horizontal => Self {
                first: [x, y, first, height],
                divider: [x + first, y, divider, height],
                second: [x + first + divider, y, second, height],
            },
            SplitAxis::Vertical => Self {
                first: [x, y, width, first],
                divider: [x, y + first, width, divider],
                second: [x, y + first + divider, width, second],
            },
        }
    }
}

/// Expand the divider's clickable rectangle by padding on all four edges.
pub fn divider_hit_bounds([x, y, width, height]: [f32; 4], padding: f32) -> [f32; 4] {
    [
        x - padding,
        y - padding,
        width + 2.0 * padding,
        height + 2.0 * padding,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_rectangles_follow_the_axis_and_origin() {
        let bounds = [10.0, 20.0, 100.0, 80.0];
        let side = SplitLayout::from_extents(bounds, SplitAxis::Horizontal, 40.0, 2.0, 58.0);
        assert_eq!(side.first, [10.0, 20.0, 40.0, 80.0]);
        assert_eq!(side.second, [52.0, 20.0, 58.0, 80.0]);
        assert_eq!(
            divider_hit_bounds(side.divider, 3.0),
            [47.0, 17.0, 8.0, 86.0]
        );
        let stacked = SplitLayout::from_extents(bounds, SplitAxis::Vertical, 30.0, 2.0, 48.0);
        assert_eq!(stacked.divider, [10.0, 50.0, 100.0, 2.0]);
        assert_eq!(stacked.second, [10.0, 52.0, 100.0, 48.0]);
        assert_eq!(
            SplitAxis::Horizontal.drag_fraction(bounds, [-5.0, 20.0], 0.15..=0.85),
            0.15
        );
        assert_eq!(
            SplitAxis::Vertical.drag_fraction(bounds, [10.0, 60.0], 0.15..=0.85),
            0.5
        );
        assert_eq!(
            SplitAxis::Vertical.drag_fraction(bounds, [10.0, 120.0], 0.15..=0.85),
            0.85
        );
    }
}
