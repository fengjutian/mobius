//! Expand and collapse an ordered tree represented by preorder row depths.

pub struct TreeRows {
    subtree_ends: Vec<usize>,
    expanded: Vec<bool>,
    visible: Vec<usize>,
}

impl TreeRows {
    pub fn new(depths: impl IntoIterator<Item = usize>) -> Self {
        let depths: Vec<_> = depths.into_iter().collect();
        let mut subtree_ends = vec![depths.len(); depths.len()];
        let mut ancestors = Vec::new();
        for (index, depth) in depths.iter().enumerate() {
            while let Some(&parent) = ancestors.last() {
                if depths[parent] < *depth {
                    break;
                }
                subtree_ends[parent] = index;
                ancestors.pop();
            }
            ancestors.push(index);
        }
        Self {
            subtree_ends,
            expanded: vec![true; depths.len()],
            visible: (0..depths.len()).collect(),
        }
    }

    pub fn visible(&self) -> &[usize] {
        &self.visible
    }

    /// Leaves and invalid indices have no disclosure state.
    pub fn expanded(&self, row: usize) -> Option<bool> {
        let &end = self.subtree_ends.get(row)?;
        (end > row + 1).then(|| self.expanded[row])
    }

    pub fn toggle(&mut self, row: usize) {
        let Some(expanded) = self.expanded(row) else {
            return;
        };
        self.expanded[row] = !expanded;
        self.visible.clear();
        let mut index = 0;
        while index < self.expanded.len() {
            self.visible.push(index);
            index = if self.expanded[index] {
                index + 1
            } else {
                self.subtree_ends[index]
            };
        }
    }
}

pub fn indent_x(origin: f32, depth: usize, step: f32) -> f32 {
    origin + depth as f32 * step
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanding_a_parent_preserves_its_childs_collapsed_state() {
        let mut tree = TreeRows::new([0, 1, 2, 1, 0]);
        tree.toggle(1);
        assert_eq!(tree.visible(), &[0, 1, 3, 4]);
        tree.toggle(0);
        assert_eq!(tree.visible(), &[0, 4]);
        tree.toggle(0);
        tree.toggle(3);
        assert_eq!(tree.visible(), &[0, 1, 3, 4]);
    }
}
