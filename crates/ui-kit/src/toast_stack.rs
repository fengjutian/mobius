//! Corner-aligned stacking and hit testing for variable-size toast boxes.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToastStackLayout {
    boxes: Vec<[f32; 4]>,
}

impl ToastStackLayout {
    pub fn new(
        viewport: [f32; 4],
        sizes: &[[f32; 2]],
        corner: ToastCorner,
        margin: f32,
        gap: f32,
        max_visible: usize,
    ) -> Self {
        assert!(
            viewport.into_iter().all(f32::is_finite) && viewport[2] >= 0.0 && viewport[3] >= 0.0
        );
        assert!(sizes.iter().flatten().all(|v| v.is_finite() && *v >= 0.0));
        assert!(margin.is_finite() && margin >= 0.0 && gap.is_finite() && gap >= 0.0);
        let mut boxes = Vec::new();
        let from_bottom = matches!(corner, ToastCorner::BottomLeft | ToastCorner::BottomRight);
        let from_right = matches!(corner, ToastCorner::TopRight | ToastCorner::BottomRight);
        let mut cursor = if from_bottom {
            viewport[1] + viewport[3] - margin
        } else {
            viewport[1] + margin
        };
        for size in sizes.iter().take(max_visible) {
            let width = size[0].min((viewport[2] - margin * 2.0).max(0.0));
            let height = size[1].min((viewport[3] - margin * 2.0).max(0.0));
            let x = if from_right {
                viewport[0] + viewport[2] - margin - width
            } else {
                viewport[0] + margin
            };
            let y = if from_bottom { cursor - height } else { cursor };
            if y < viewport[1] + margin || y + height > viewport[1] + viewport[3] - margin {
                break;
            }
            boxes.push([x, y, width, height]);
            cursor = if from_bottom {
                y - gap
            } else {
                y + height + gap
            };
        }
        Self { boxes }
    }
    pub fn visible_count(&self) -> usize {
        self.boxes.len()
    }
    pub fn toast_bounds(&self, index: usize) -> Option<[f32; 4]> {
        self.boxes.get(index).copied()
    }
    pub fn toast_at(&self, point: [f32; 2]) -> Option<usize> {
        assert!(point.into_iter().all(f32::is_finite));
        self.boxes.iter().position(|[x, y, w, h]| {
            point[0] >= *x && point[0] < *x + *w && point[1] >= *y && point[1] < *y + *h
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stacks_from_a_corner_and_stops_before_crossing_the_margin() {
        let stack = ToastStackLayout::new(
            [0.0, 0.0, 300.0, 160.0],
            &[[100.0, 40.0], [120.0, 50.0], [80.0, 60.0]],
            ToastCorner::BottomRight,
            10.0,
            5.0,
            5,
        );
        assert_eq!(stack.visible_count(), 2);
        assert_eq!(stack.toast_bounds(0), Some([190.0, 110.0, 100.0, 40.0]));
        assert_eq!(stack.toast_bounds(1), Some([170.0, 55.0, 120.0, 50.0]));
        assert_eq!(stack.toast_at([200.0, 120.0]), Some(0));
    }
}
