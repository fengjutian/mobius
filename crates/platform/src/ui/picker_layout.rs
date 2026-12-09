//! Bounds shared by the command, task, and terminal profile pickers.

use mobius_render::{Point, Rect};

pub(crate) const ITEM_HEIGHT: f32 = 24.0;
pub(crate) const VISIBLE: usize = 10;
pub(crate) const PADDING: f32 = 8.0;
pub(crate) const HEADER_HEIGHT: f32 = 36.0;

pub(crate) fn panel_rect(viewport: Rect, preferred_width: f32, rows: usize) -> Rect {
    let width = preferred_width.min(viewport.size.width - 40.0).max(200.0).min(viewport.size.width);
    let height = HEADER_HEIGHT + rows.min(VISIBLE) as f32 * ITEM_HEIGHT + PADDING * 2.0;
    Rect::new(
        viewport.origin.x + (viewport.size.width - width) / 2.0,
        viewport.origin.y + 32.0,
        width,
        height,
    )
}

pub(crate) fn row_top(panel: Rect) -> f32 {
    panel.origin.y + PADDING + HEADER_HEIGHT
}

pub(crate) fn row_at(panel: Rect, rows: usize, point: Point) -> Option<usize> {
    if !panel.contains(point) {
        return None;
    }
    let y = point.y - row_top(panel);
    if y < 0.0 {
        return None;
    }
    let row = (y / ITEM_HEIGHT) as usize;
    (row < rows.min(VISIBLE)).then_some(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_layout_centers_and_accepts_only_visible_rows() {
        let viewport = Rect::new(50.0, 10.0, 180.0, 600.0);
        let panel = panel_rect(viewport, 640.0, 2);
        assert_eq!(panel.origin.x, 50.0);
        assert_eq!(panel.size.width, 180.0);
        let hit = |y| row_at(panel, 2, Point { x: 70.0, y });
        let first = row_top(panel);
        assert_eq!(hit(first - 1.0), None);
        assert_eq!(hit(first), Some(0));
        assert_eq!(hit(first + ITEM_HEIGHT), Some(1));
        assert_eq!(hit(first + 2.0 * ITEM_HEIGHT), None);
    }
}
