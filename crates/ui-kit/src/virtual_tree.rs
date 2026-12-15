//! Expandable tree rows combined with variable-height viewport virtualization.

use crate::{tree::TreeRows, variable_list::VariableListLayout};
use std::ops::Range;

pub struct VirtualTreeLayout {
    tree: TreeRows,
    heights: Vec<f32>,
    visible_layout: VariableListLayout,
}

impl VirtualTreeLayout {
    pub fn new(
        depths: impl IntoIterator<Item = usize>,
        heights: impl IntoIterator<Item = f32>,
    ) -> Self {
        let depths: Vec<_> = depths.into_iter().collect();
        let heights: Vec<_> = heights.into_iter().collect();
        assert_eq!(depths.len(), heights.len(), "each tree row needs a height");
        let tree = TreeRows::new(depths);
        let visible_layout = VariableListLayout::new(heights.iter().copied());
        Self {
            tree,
            heights,
            visible_layout,
        }
    }
    pub fn visible_source_rows(&self) -> &[usize] {
        self.tree.visible()
    }
    pub fn expanded(&self, source_row: usize) -> Option<bool> {
        self.tree.expanded(source_row)
    }
    pub fn toggle(&mut self, source_row: usize) {
        self.tree.toggle(source_row);
        self.visible_layout =
            VariableListLayout::new(self.tree.visible().iter().map(|row| self.heights[*row]));
    }
    /// Returns positions in `visible_source_rows`, not source row indices.
    pub fn visible_positions(&self, scroll: f32, viewport_height: f32) -> Range<usize> {
        self.visible_layout.visible(scroll, viewport_height)
    }
    pub fn source_row_at(&self, scroll: f32, viewport_height: f32, y: f32) -> Option<usize> {
        let position = self.visible_layout.row_at(scroll, viewport_height, y)?;
        self.tree.visible().get(position).copied()
    }
    pub fn source_row_span(&self, source_row: usize) -> Option<Range<f32>> {
        let position = self
            .tree
            .visible()
            .iter()
            .position(|row| *row == source_row)?;
        self.visible_layout.row_span(position)
    }
    pub fn content_height(&self) -> f32 {
        self.visible_layout.content_height()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn collapsing_rebuilds_virtual_rows_without_changing_source_identity() {
        let mut tree = VirtualTreeLayout::new([0, 1, 2, 1, 0], [20.0, 30.0, 40.0, 25.0, 18.0]);
        assert_eq!(tree.visible_positions(15.0, 50.0), 0..3);
        tree.toggle(1);
        assert_eq!(tree.visible_source_rows(), &[0, 1, 3, 4]);
        assert_eq!(tree.content_height(), 93.0);
        assert_eq!(tree.source_row_at(0.0, 60.0, 52.0), Some(3));
        assert_eq!(tree.source_row_span(2), None);
        assert_eq!(tree.source_row_span(3), Some(50.0..75.0));
    }
}
