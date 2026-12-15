//! Compact badge and removable chip geometry.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BadgeLayout {
    bounds: [f32; 4],
    label: [f32; 4],
    remove: Option<[f32; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeHit {
    Body,
    Remove,
}

impl BadgeLayout {
    pub fn new(
        origin: [f32; 2],
        label_size: [f32; 2],
        padding: [f32; 2],
        min_height: f32,
        remove_extent: Option<f32>,
        gap: f32,
    ) -> Self {
        assert!(
            origin
                .into_iter()
                .chain(label_size)
                .chain(padding)
                .all(f32::is_finite)
        );
        assert!(label_size.into_iter().chain(padding).all(|v| v >= 0.0));
        assert!(min_height.is_finite() && min_height >= 0.0 && gap.is_finite() && gap >= 0.0);
        assert!(remove_extent.is_none_or(|v| v.is_finite() && v >= 0.0));
        let height = min_height
            .max(label_size[1] + padding[1] * 2.0)
            .max(remove_extent.unwrap_or(0.0) + padding[1] * 2.0);
        let extra = remove_extent.map_or(0.0, |extent| gap + extent);
        let width = padding[0] * 2.0 + label_size[0] + extra;
        let bounds = [origin[0], origin[1], width, height];
        let label = [
            origin[0] + padding[0],
            origin[1] + (height - label_size[1]) / 2.0,
            label_size[0],
            label_size[1],
        ];
        let remove = remove_extent.map(|extent| {
            [
                origin[0] + width - padding[0] - extent,
                origin[1] + (height - extent) / 2.0,
                extent,
                extent,
            ]
        });
        Self {
            bounds,
            label,
            remove,
        }
    }
    pub fn bounds(self) -> [f32; 4] {
        self.bounds
    }
    pub fn label_bounds(self) -> [f32; 4] {
        self.label
    }
    pub fn remove_bounds(self) -> Option<[f32; 4]> {
        self.remove
    }
    pub fn hit(self, point: [f32; 2]) -> Option<BadgeHit> {
        assert!(point.into_iter().all(f32::is_finite));
        if self.remove.is_some_and(|rect| contains(rect, point)) {
            Some(BadgeHit::Remove)
        } else if contains(self.bounds, point) {
            Some(BadgeHit::Body)
        } else {
            None
        }
    }
}
fn contains([x, y, w, h]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chip_reserves_a_separate_remove_target() {
        let chip = BadgeLayout::new(
            [10.0, 20.0],
            [30.0, 12.0],
            [8.0, 4.0],
            20.0,
            Some(12.0),
            4.0,
        );
        assert_eq!(chip.bounds(), [10.0, 20.0, 62.0, 20.0]);
        assert_eq!(chip.remove_bounds(), Some([52.0, 24.0, 12.0, 12.0]));
        assert_eq!(chip.hit([56.0, 28.0]), Some(BadgeHit::Remove));
        assert_eq!(chip.hit([20.0, 28.0]), Some(BadgeHit::Body));
    }
}
