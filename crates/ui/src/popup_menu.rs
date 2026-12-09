//! Geometry for an anchored, fixed-height popup menu.

const PADDING: f32 = 4.0;
const ROW_HEIGHT: f32 = 25.0;

pub struct PopupMenuLayout {
    bounds: [f32; 4],
    rows: usize,
}

impl PopupMenuLayout {
    /// Coordinates are relative to the viewport's top-left corner.
    pub fn new(anchor: [f32; 2], viewport: [f32; 2], width: f32, rows: usize) -> Self {
        let height = 2.0 * PADDING + rows as f32 * ROW_HEIGHT;
        let x = anchor[0].min((viewport[0] - width - PADDING).max(PADDING));
        let y = anchor[1].min((viewport[1] - height - PADDING).max(PADDING));
        Self {
            bounds: [x, y, width, height],
            rows,
        }
    }

    /// Returns [x, y, width, height] for the menu.
    pub fn bounds(&self) -> [f32; 4] {
        self.bounds
    }

    /// Returns [x, y, width, height] for the inset row highlight.
    pub fn row_bounds(&self, index: usize) -> [f32; 4] {
        let [x, y, width, _] = self.bounds;
        [
            x + PADDING,
            y + PADDING + index as f32 * ROW_HEIGHT,
            width - 2.0 * PADDING,
            ROW_HEIGHT,
        ]
    }

    /// The clickable row spans the full menu width, including its side padding.
    pub fn row_at(&self, point: [f32; 2]) -> Option<usize> {
        let [x, y, width, height] = self.bounds;
        let offset = point[1] - y - PADDING;
        if !(point[0] >= x && point[0] <= x + width && point[1] <= y + height && offset >= 0.0) {
            return None;
        }
        let index = (offset / ROW_HEIGHT) as usize;
        (index < self.rows).then_some(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_move_with_the_menu_and_keep_their_hit_boundaries() {
        let menu = PopupMenuLayout::new([295.0, 195.0], [300.0, 200.0], 190.0, 2);
        assert_eq!(menu.bounds(), [106.0, 138.0, 190.0, 58.0]);
        assert_eq!(menu.row_bounds(1), [110.0, 167.0, 182.0, 25.0]);
        assert_eq!(menu.row_at([106.0, 141.0]), None);
        assert_eq!(menu.row_at([106.0, 142.0]), Some(0));
        assert_eq!(menu.row_at([296.0, 167.0]), Some(1));
        assert_eq!(menu.row_at([296.0, 192.0]), None);
    }
}
