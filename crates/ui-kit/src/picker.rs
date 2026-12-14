//! Geometry and hit testing for a centered, fixed-height picker panel.

pub const ITEM_HEIGHT: f32 = 24.0;
pub const MAX_VISIBLE_ROWS: usize = 10;
pub const PADDING: f32 = 8.0;
pub const HEADER_HEIGHT: f32 = 36.0;

pub struct PickerLayout {
    bounds: [f32; 4],
    visible_rows: usize,
}

impl PickerLayout {
    /// The viewport is [x, y, width, height] in logical pixels.
    pub fn new(viewport: [f32; 4], preferred_width: f32, rows: usize) -> Self {
        let [x, y, viewport_width, _] = viewport;
        let width = preferred_width
            .min(viewport_width - 40.0)
            .max(200.0)
            .min(viewport_width);
        let visible_rows = rows.min(MAX_VISIBLE_ROWS);
        let height = HEADER_HEIGHT + visible_rows as f32 * ITEM_HEIGHT + PADDING * 2.0;
        Self {
            bounds: [x + (viewport_width - width) / 2.0, y + 32.0, width, height],
            visible_rows,
        }
    }

    /// The panel rectangle as [x, y, width, height].
    pub fn bounds(&self) -> [f32; 4] {
        self.bounds
    }

    pub fn visible_rows(&self) -> usize {
        self.visible_rows
    }

    pub fn first_row_y(&self) -> f32 {
        self.bounds[1] + PADDING + HEADER_HEIGHT
    }

    /// Returns the zero-based index of a visible row at the point.
    pub fn row_at(&self, [x, y]: [f32; 2]) -> Option<usize> {
        let [left, top, width, height] = self.bounds;
        let row_y = y - self.first_row_y();
        if !(x >= left && x <= left + width && y <= top + height && row_y >= 0.0) {
            return None;
        }
        let row = (row_y / ITEM_HEIGHT) as usize;
        (row < self.visible_rows).then_some(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_layout_centers_and_accepts_only_visible_rows() {
        let layout = PickerLayout::new([50.0, 10.0, 180.0, 600.0], 640.0, 2);
        assert_eq!(layout.bounds(), [50.0, 42.0, 180.0, 100.0]);
        let first = layout.first_row_y();
        assert_eq!(layout.row_at([70.0, first - 1.0]), None);
        assert_eq!(layout.row_at([70.0, first]), Some(0));
        assert_eq!(layout.row_at([70.0, first + ITEM_HEIGHT]), Some(1));
        assert_eq!(layout.row_at([70.0, first + 2.0 * ITEM_HEIGHT]), None);
        let long = PickerLayout::new([0.0, 0.0, 800.0, 600.0], 640.0, 24);
        assert_eq!(long.visible_rows(), 10);
        assert_eq!(
            long.row_at([80.0, long.first_row_y() + 10.0 * ITEM_HEIGHT]),
            None
        );
    }
}
