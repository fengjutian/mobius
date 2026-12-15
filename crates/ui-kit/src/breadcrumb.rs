//! Breadcrumb layout that preserves the first item and the most useful suffix.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreadcrumbHit {
    Item(usize),
    Overflow,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BreadcrumbLayout {
    items: Vec<Option<[f32; 4]>>,
    overflow: Option<[f32; 4]>,
}

impl BreadcrumbLayout {
    pub fn new(
        bounds: [f32; 4],
        item_widths: &[f32],
        separator_width: f32,
        overflow_width: f32,
        padding: f32,
    ) -> Self {
        validate(
            bounds,
            item_widths,
            separator_width,
            overflow_width,
            padding,
        );
        let available = (bounds[2] - padding * 2.0).max(0.0);
        let full = item_widths.iter().sum::<f32>()
            + separator_width * item_widths.len().saturating_sub(1) as f32;
        let mut visible = vec![false; item_widths.len()];
        let mut show_overflow = full > available && item_widths.len() > 1;
        if !show_overflow {
            visible.fill(true);
        } else {
            visible[0] = true;
            let mut used = item_widths[0] + separator_width + overflow_width;
            for index in (1..item_widths.len()).rev() {
                let needed = separator_width + item_widths[index];
                if used + needed > available {
                    break;
                }
                visible[index] = true;
                used += needed;
            }
            if visible.iter().filter(|shown| **shown).count() == item_widths.len() {
                show_overflow = false;
            }
        }
        let mut x = bounds[0] + padding;
        let mut items = vec![None; item_widths.len()];
        let mut overflow = None;
        for index in 0..item_widths.len() {
            if index == 1 && show_overflow {
                x += separator_width;
                overflow = Some([x, bounds[1], overflow_width, bounds[3]]);
                x += overflow_width;
            }
            if !visible[index] {
                continue;
            }
            if index > 0 {
                x += separator_width;
            }
            items[index] = Some([x, bounds[1], item_widths[index], bounds[3]]);
            x += item_widths[index];
        }
        Self { items, overflow }
    }

    pub fn item_bounds(&self, index: usize) -> Option<[f32; 4]> {
        self.items.get(index).copied().flatten()
    }
    pub fn overflow_bounds(&self) -> Option<[f32; 4]> {
        self.overflow
    }
    pub fn visible_indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.items
            .iter()
            .enumerate()
            .filter_map(|(index, bounds)| bounds.map(|_| index))
    }
    pub fn hit(&self, point: [f32; 2]) -> Option<BreadcrumbHit> {
        assert!(point.into_iter().all(f32::is_finite));
        if self.overflow.is_some_and(|bounds| contains(bounds, point)) {
            return Some(BreadcrumbHit::Overflow);
        }
        self.items.iter().enumerate().find_map(|(index, bounds)| {
            bounds
                .filter(|bounds| contains(*bounds, point))
                .map(|_| BreadcrumbHit::Item(index))
        })
    }
}

fn validate(bounds: [f32; 4], widths: &[f32], separator: f32, overflow: f32, padding: f32) {
    assert!(bounds.into_iter().all(f32::is_finite));
    assert!(bounds[2] >= 0.0 && bounds[3] >= 0.0);
    assert!(
        widths
            .iter()
            .all(|value| value.is_finite() && *value >= 0.0)
    );
    assert!(
        [separator, overflow, padding]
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
    fn fitting_path_keeps_every_item() {
        let layout =
            BreadcrumbLayout::new([0.0, 0.0, 240.0, 24.0], &[30.0, 40.0, 50.0], 8.0, 20.0, 4.0);
        assert_eq!(layout.visible_indices().collect::<Vec<_>>(), vec![0, 1, 2]);
        assert_eq!(layout.item_bounds(1), Some([42.0, 0.0, 40.0, 24.0]));
        assert_eq!(layout.overflow_bounds(), None);
    }

    #[test]
    fn narrow_path_preserves_root_and_suffix_behind_overflow() {
        let layout = BreadcrumbLayout::new(
            [0.0, 0.0, 160.0, 24.0],
            &[30.0, 40.0, 44.0, 50.0],
            8.0,
            20.0,
            4.0,
        );
        assert_eq!(layout.visible_indices().collect::<Vec<_>>(), vec![0, 3]);
        assert_eq!(layout.overflow_bounds(), Some([42.0, 0.0, 20.0, 24.0]));
        assert_eq!(layout.item_bounds(3), Some([70.0, 0.0, 50.0, 24.0]));
        assert_eq!(layout.hit([50.0, 10.0]), Some(BreadcrumbHit::Overflow));
        assert_eq!(layout.hit([90.0, 10.0]), Some(BreadcrumbHit::Item(3)));
    }
}
