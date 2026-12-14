//! Pixel scrolling and hit testing for rows with different heights.

use std::ops::Range;

#[derive(Clone, Debug)]
pub struct VariableListLayout {
    edges: Vec<f32>,
}

impl VariableListLayout {
    /// Heights must be finite and positive. Each accumulated edge must be
    /// representable as a distinct, finite logical-pixel coordinate.
    pub fn new(heights: impl IntoIterator<Item = f32>) -> Self {
        let mut edges = vec![0.0];
        let mut total = 0.0;
        for height in heights {
            let end = total + height;
            assert!(
                end.is_finite() && end > total,
                "row heights must advance the layout"
            );
            edges.push(end);
            total = end;
        }
        Self { edges }
    }

    pub fn content_height(&self) -> f32 {
        self.edges[self.edges.len() - 1]
    }

    /// Row top and bottom in content coordinates, with the bottom excluded.
    pub fn row_span(&self, row: usize) -> Option<Range<f32>> {
        let start = *self.edges.get(row)?;
        let end = *self.edges.get(row + 1)?;
        Some(start..end)
    }

    /// Bound a pixel scroll offset to the content. The viewport height must
    /// be finite and nonnegative.
    pub fn clamp_scroll(&self, scroll: f32, viewport_height: f32) -> f32 {
        assert!(viewport_height.is_finite() && viewport_height >= 0.0);
        scroll
            .max(0.0)
            .min((self.content_height() - viewport_height).max(0.0))
    }

    /// Includes partially visible rows and excludes rows just outside the window.
    pub fn visible(&self, scroll: f32, viewport_height: f32) -> Range<usize> {
        let top = self.clamp_scroll(scroll, viewport_height);
        let bottom = (top + viewport_height).min(self.content_height());
        let first = self.edges.partition_point(|&edge| edge <= top) - 1;
        if bottom <= top {
            return first..first;
        }
        let end = self.edges.partition_point(|&edge| edge < bottom);
        first..end
    }

    /// Map a viewport-local y-coordinate to a row. The bottom edge is excluded.
    pub fn row_at(&self, scroll: f32, viewport_height: f32, y: f32) -> Option<usize> {
        let top = self.clamp_scroll(scroll, viewport_height);
        let position = top + y;
        if !(y >= 0.0 && y < viewport_height && position < self.content_height()) {
            return None;
        }
        Some(self.edges.partition_point(|&edge| edge <= position) - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_rows_and_hits_share_half_open_boundaries() {
        let list = VariableListLayout::new([10.0, 20.0, 30.0]);
        assert_eq!(list.row_span(1), Some(10.0..30.0));
        assert_eq!(list.visible(5.0, 25.0), 0..2);
        assert_eq!(list.row_at(5.0, 25.0, 5.0), Some(1));
        assert_eq!(list.row_at(5.0, 25.0, 25.0), None);
        assert_eq!(list.visible(100.0, 20.0), 2..3);
        assert_eq!(list.clamp_scroll(100.0, 20.0), 40.0);
        assert_eq!(list.visible(60.0, 0.0), 3..3);
        assert_eq!(list.row_span(usize::MAX), None);
        let empty = VariableListLayout::new([]);
        assert_eq!(empty.visible(0.0, 100.0), 0..0);
        assert_eq!(empty.row_at(0.0, 100.0, 0.0), None);
    }
}
