//! Horizontal tab-strip layout, overflow scrolling, and hit testing.

use std::ops::Range;

/// Geometry for tabs with caller-supplied preferred widths.
#[derive(Clone, Debug, PartialEq)]
pub struct TabStripLayout {
    bounds: [f32; 4],
    edges: Vec<f32>,
    scroll: f32,
}

impl TabStripLayout {
    /// Build a strip from `[x, y, width, height]`, preferred tab widths, and scroll.
    pub fn new(bounds: [f32; 4], widths: impl IntoIterator<Item = f32>, scroll: f32) -> Self {
        assert!(bounds.into_iter().all(f32::is_finite));
        assert!(bounds[2] >= 0.0 && bounds[3] >= 0.0);
        assert!(scroll.is_finite());
        let mut edges = vec![0.0];
        for width in widths {
            assert!(width.is_finite() && width > 0.0);
            let edge = edges.last().copied().unwrap_or(0.0) + width;
            assert!(edge.is_finite());
            edges.push(edge);
        }
        let mut layout = Self {
            bounds,
            edges,
            scroll: 0.0,
        };
        layout.scroll = layout.clamp_scroll(scroll);
        layout
    }

    pub fn bounds(&self) -> [f32; 4] {
        self.bounds
    }

    pub fn len(&self) -> usize {
        self.edges.len() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn content_width(&self) -> f32 {
        self.edges.last().copied().unwrap_or(0.0)
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_width() - self.bounds[2]).max(0.0)
    }

    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    pub fn clamp_scroll(&self, scroll: f32) -> f32 {
        assert!(scroll.is_finite());
        scroll.clamp(0.0, self.max_scroll())
    }

    /// Return the clamped offset after applying a horizontal pixel delta.
    pub fn scroll_by(&self, delta: f32) -> f32 {
        assert!(delta.is_finite());
        self.clamp_scroll(self.scroll + delta)
    }

    /// Make a copy of this geometry at another clamped scroll offset.
    pub fn with_scroll(mut self, scroll: f32) -> Self {
        self.scroll = self.clamp_scroll(scroll);
        self
    }

    /// Return the smallest offset change that fully exposes `index`.
    pub fn reveal(&self, index: usize) -> f32 {
        let Some(start) = self.edges.get(index).copied() else {
            return self.scroll;
        };
        let Some(end) = self.edges.get(index + 1).copied() else {
            return self.scroll;
        };
        let width = end - start;
        let scroll = if width >= self.bounds[2] || start < self.scroll {
            start
        } else if end > self.scroll + self.bounds[2] {
            end - self.bounds[2]
        } else {
            self.scroll
        };
        self.clamp_scroll(scroll)
    }

    /// Indices of tabs that are at least partly visible.
    pub fn visible(&self) -> Range<usize> {
        if self.is_empty() || self.bounds[2] <= 0.0 {
            return 0..0;
        }
        let start = self.edges[1..].partition_point(|end| *end <= self.scroll);
        let visible_end = self.scroll + self.bounds[2];
        let end = self.edges[..self.len()].partition_point(|start| *start < visible_end);
        start..end
    }

    /// Full tab rectangle in the bounds' parent coordinate space.
    pub fn tab_bounds(&self, index: usize) -> Option<[f32; 4]> {
        let start = *self.edges.get(index)?;
        let end = *self.edges.get(index + 1)?;
        Some([
            self.bounds[0] + start - self.scroll,
            self.bounds[1],
            end - start,
            self.bounds[3],
        ])
    }

    /// Hit-test a point against the clipped strip.
    pub fn tab_at(&self, point: [f32; 2]) -> Option<usize> {
        if !contains(self.bounds, point) {
            return None;
        }
        let content_x = point[0] - self.bounds[0] + self.scroll;
        let index = self.edges.partition_point(|edge| *edge <= content_x);
        index.checked_sub(1).filter(|index| *index < self.len())
    }

    /// A trailing close button, reduced as needed to stay inside its tab.
    pub fn close_bounds(
        &self,
        index: usize,
        button_size: [f32; 2],
        trailing_padding: f32,
    ) -> Option<[f32; 4]> {
        assert!(button_size.into_iter().all(f32::is_finite));
        assert!(button_size[0] >= 0.0 && button_size[1] >= 0.0);
        assert!(trailing_padding.is_finite() && trailing_padding >= 0.0);
        let tab = self.tab_bounds(index)?;
        let width = button_size[0].min(tab[2]);
        let height = button_size[1].min(tab[3]);
        Some([
            (tab[0] + tab[2] - trailing_padding - width).max(tab[0]),
            tab[1] + (tab[3] - height) / 2.0,
            width,
            height,
        ])
    }

    pub fn close_at(
        &self,
        point: [f32; 2],
        button_size: [f32; 2],
        trailing_padding: f32,
    ) -> Option<usize> {
        let index = self.tab_at(point)?;
        contains(
            self.close_bounds(index, button_size, trailing_padding)?,
            point,
        )
        .then_some(index)
    }

    /// Insertion slot for a dragged tab, chosen by tab midpoints.
    pub fn insertion_index(&self, pointer_x: f32) -> usize {
        assert!(pointer_x.is_finite());
        let content_x = pointer_x - self.bounds[0] + self.scroll;
        (0..self.len())
            .position(|index| content_x < (self.edges[index] + self.edges[index + 1]) / 2.0)
            .unwrap_or(self.len())
    }
}

fn contains([x, y, width, height]: [f32; 4], [point_x, point_y]: [f32; 2]) -> bool {
    point_x >= x && point_x < x + width && point_y >= y && point_y < y + height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_scrolls_and_reveals_the_active_tab() {
        let strip = TabStripLayout::new([10.0, 20.0, 200.0, 32.0], [80.0, 120.0, 90.0], 0.0);
        assert_eq!(strip.content_width(), 290.0);
        assert_eq!(strip.max_scroll(), 90.0);
        assert_eq!(strip.visible(), 0..2);
        assert_eq!(strip.reveal(2), 90.0);
        let revealed = strip.reveal(2);
        let strip = strip.with_scroll(revealed);
        assert_eq!(strip.visible(), 1..3);
        assert_eq!(strip.tab_bounds(2), Some([120.0, 20.0, 90.0, 32.0]));
        assert_eq!(strip.scroll_by(100.0), 90.0);
    }

    #[test]
    fn hit_testing_has_half_open_edges_and_respects_the_clip() {
        let strip = TabStripLayout::new([10.0, 20.0, 150.0, 30.0], [80.0, 90.0], 20.0);
        assert_eq!(strip.tab_at([10.0, 20.0]), Some(0));
        assert_eq!(strip.tab_at([70.0, 30.0]), Some(1));
        assert_eq!(strip.tab_at([160.0, 30.0]), None);
        assert_eq!(strip.tab_at([30.0, 50.0]), None);
    }

    #[test]
    fn close_buttons_stay_inside_tabs_and_can_be_hit() {
        let strip = TabStripLayout::new([0.0, 0.0, 200.0, 30.0], [100.0, 10.0], 0.0);
        assert_eq!(
            strip.close_bounds(0, [14.0, 14.0], 3.0),
            Some([83.0, 8.0, 14.0, 14.0])
        );
        assert_eq!(strip.close_at([90.0, 15.0], [14.0, 14.0], 3.0), Some(0));
        assert_eq!(
            strip.close_bounds(1, [14.0, 40.0], 20.0),
            Some([100.0, 0.0, 10.0, 30.0])
        );
    }

    #[test]
    fn insertion_slots_follow_tab_midpoints_even_outside_the_strip() {
        let strip = TabStripLayout::new([10.0, 0.0, 100.0, 30.0], [40.0, 60.0, 80.0], 30.0);
        assert_eq!(strip.insertion_index(-100.0), 0);
        assert_eq!(strip.insertion_index(10.0), 1);
        assert_eq!(strip.insertion_index(1_000.0), 3);
    }

    #[test]
    fn empty_and_zero_width_strips_are_well_defined() {
        let empty = TabStripLayout::new([0.0, 0.0, 100.0, 30.0], [], 20.0);
        assert!(empty.is_empty());
        assert_eq!(empty.visible(), 0..0);
        assert_eq!(empty.insertion_index(50.0), 0);
        let hidden = TabStripLayout::new([0.0, 0.0, 0.0, 30.0], [50.0], 0.0);
        assert_eq!(hidden.visible(), 0..0);
        assert_eq!(hidden.reveal(0), 0.0);
    }
}
