//! Horizontal toolbar layout with deterministic overflow.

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
}
