//! Geometry and hit testing for a centered, fixed-height picker panel.

use std::ops::Range;

pub const ITEM_HEIGHT: f32 = 24.0;
pub const MAX_VISIBLE_ROWS: usize = 10;
pub const PADDING: f32 = 8.0;
pub const HEADER_HEIGHT: f32 = 36.0;

/// The window of the rows that are shown, as a place in the whole list.
///
/// The window keeps the row that is picked inside it: when the picked row
/// goes past its bottom the window moves down, and when it goes over its top
/// the window moves up. It moves one row at a time, and it never reaches past
/// the end of the list, so the window is always as full as the list allows.
pub fn visible_window(total: usize, visible: usize, selected: usize, first: usize) -> Range<usize> {
    if total == 0 {
        return 0..0;
    }
    let visible = visible.max(1);
    let selected = selected.min(total - 1);
    let last = total.saturating_sub(visible);
    let first = first.min(last);
    let first = if selected >= first + visible {
        // The picked row went past the bottom of the window: it follows.
        (selected + 1 - visible).min(last)
    } else if selected < first {
        // The picked row went over the top of the window: it follows back.
        selected
    } else {
        first
    };
    let end = (first + visible).min(total);
    first..end
}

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

    #[test]
    fn the_window_keeps_the_picked_row_on_the_screen() {
        // The window is at the top to begin with.
        assert_eq!(visible_window(30, 10, 0, 0), 0..10);
        // The picked row is still on the screen: the window does not move.
        assert_eq!(visible_window(30, 10, 9, 0), 0..10);
        // The picked row goes past the bottom: the window follows it down.
        assert_eq!(visible_window(30, 10, 10, 0), 1..11);
        assert_eq!(visible_window(30, 10, 15, 6), 6..16);
        // The picked row goes over the top: the window goes back with it.
        assert_eq!(visible_window(30, 10, 5, 6), 5..15);
        // The window never reaches past the end of the list.
        assert_eq!(visible_window(30, 10, 29, 20), 20..30);
        // A list that is shorter than the window is shown whole.
        assert_eq!(visible_window(3, 10, 2, 0), 0..3);
        assert_eq!(visible_window(0, 10, 0, 0), 0..0);
    }
}
