//! One-axis layout for multiple resizable panes.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitDirection {
    Horizontal,
    Vertical,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MultiSplitLayout {
    panes: Vec<[f32; 4]>,
    dividers: Vec<[f32; 4]>,
}

impl MultiSplitLayout {
    /// Fractions are normalized; zero total gives panes equal shares.
    pub fn new(
        bounds: [f32; 4],
        direction: SplitDirection,
        fractions: &[f32],
        divider: f32,
    ) -> Self {
        assert!(bounds.into_iter().all(f32::is_finite));
        assert!(bounds[2] >= 0.0 && bounds[3] >= 0.0 && divider.is_finite() && divider >= 0.0);
        assert!(fractions.iter().all(|v| v.is_finite() && *v >= 0.0));
        if fractions.is_empty() {
            return Self {
                panes: Vec::new(),
                dividers: Vec::new(),
            };
        }
        let primary = match direction {
            SplitDirection::Horizontal => bounds[2],
            SplitDirection::Vertical => bounds[3],
        };
        let content = (primary - divider * fractions.len().saturating_sub(1) as f32).max(0.0);
        let total = fractions.iter().sum::<f32>();
        let mut cursor = match direction {
            SplitDirection::Horizontal => bounds[0],
            SplitDirection::Vertical => bounds[1],
        };
        let mut panes = Vec::with_capacity(fractions.len());
        let mut dividers = Vec::new();
        for (index, fraction) in fractions.iter().enumerate() {
            let share = if total > 0.0 {
                content * *fraction / total
            } else {
                content / fractions.len() as f32
            };
            let pane = match direction {
                SplitDirection::Horizontal => [cursor, bounds[1], share, bounds[3]],
                SplitDirection::Vertical => [bounds[0], cursor, bounds[2], share],
            };
            panes.push(pane);
            cursor += share;
            if index + 1 < fractions.len() {
                let rect = match direction {
                    SplitDirection::Horizontal => [cursor, bounds[1], divider, bounds[3]],
                    SplitDirection::Vertical => [bounds[0], cursor, bounds[2], divider],
                };
                dividers.push(rect);
                cursor += divider;
            }
        }
        Self { panes, dividers }
    }
    pub fn pane_bounds(&self, index: usize) -> Option<[f32; 4]> {
        self.panes.get(index).copied()
    }
    pub fn divider_bounds(&self, index: usize) -> Option<[f32; 4]> {
        self.dividers.get(index).copied()
    }
    pub fn divider_at(&self, point: [f32; 2], slop: f32) -> Option<usize> {
        assert!(point.into_iter().all(f32::is_finite) && slop.is_finite() && slop >= 0.0);
        self.dividers.iter().position(|r| {
            contains(
                [
                    r[0] - slop,
                    r[1] - slop,
                    r[2] + slop * 2.0,
                    r[3] + slop * 2.0,
                ],
                point,
            )
        })
    }
}
fn contains([x, y, w, h]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalizes_three_panes_and_places_dividers() {
        let layout = MultiSplitLayout::new(
            [10.0, 20.0, 300.0, 100.0],
            SplitDirection::Horizontal,
            &[1.0, 2.0, 1.0],
            4.0,
        );
        assert_eq!(layout.pane_bounds(0), Some([10.0, 20.0, 73.0, 100.0]));
        assert_eq!(layout.divider_bounds(0), Some([83.0, 20.0, 4.0, 100.0]));
        assert_eq!(layout.pane_bounds(1), Some([87.0, 20.0, 146.0, 100.0]));
        assert_eq!(layout.divider_at([82.0, 50.0], 2.0), Some(0));
    }
}
