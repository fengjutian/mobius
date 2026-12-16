//! Stable-identity tree state with lazy loading, filtering, checks, and drop targets.

use crate::action::Direction;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChildrenState {
    Leaf,
    Unloaded,
    Loading,
    Loaded,
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeNode<Id> {
    pub id: Id,
    pub parent: Option<Id>,
    pub label: String,
    pub enabled: bool,
    pub children: ChildrenState,
}

impl<Id> TreeNode<Id> {
    pub fn leaf(id: Id, parent: Option<Id>, label: impl Into<String>) -> Self {
        Self {
            id,
            parent,
            label: label.into(),
            enabled: true,
            children: ChildrenState::Leaf,
        }
    }

    pub fn branch(id: Id, parent: Option<Id>, label: impl Into<String>, loaded: bool) -> Self {
        Self {
            id,
            parent,
            label: label.into(),
            enabled: true,
            children: if loaded {
                ChildrenState::Loaded
            } else {
                ChildrenState::Unloaded
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TreeCheckState {
    #[default]
    Unchecked,
    Checked,
    Mixed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeAction<Id> {
    Expanded(Id),
    Collapsed(Id),
    LoadChildren(Id),
    Activated(Id),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeDropTarget<Id> {
    Before { target: Id, parent: Option<Id> },
    Inside { parent: Id },
    After { target: Id, parent: Option<Id> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeState<Id> {
    nodes: Vec<TreeNode<Id>>,
    expanded: Vec<Id>,
    checked: Vec<Id>,
    filter: String,
    cursor: Option<Id>,
    selected: Vec<Id>,
    anchor: Option<Id>,
}

impl<Id: Clone + Eq> TreeState<Id> {
    pub fn new(nodes: impl IntoIterator<Item = TreeNode<Id>>) -> Self {
        let mut state = Self {
            nodes: Vec::new(),
            expanded: Vec::new(),
            checked: Vec::new(),
            filter: String::new(),
            cursor: None,
            selected: Vec::new(),
            anchor: None,
        };
        state.set_nodes(nodes);
        state
    }

    pub fn nodes(&self) -> &[TreeNode<Id>] {
        &self.nodes
    }
    pub fn cursor(&self) -> Option<&Id> {
        self.cursor.as_ref()
    }
    /// Moves the cursor to a known, currently visible identity.
    pub fn set_cursor(&mut self, id: Option<&Id>) -> bool {
        let next = id.filter(|id| self.visible_ids().contains(id)).cloned();
        if self.cursor == next {
            return false;
        }
        self.cursor = next;
        true
    }
    pub fn filter(&self) -> &str {
        &self.filter
    }
    pub fn selected(&self) -> &[Id] {
        &self.selected
    }
    pub fn anchor(&self) -> Option<&Id> {
        self.anchor.as_ref()
    }
    pub fn is_expanded(&self, id: &Id) -> bool {
        self.expanded.contains(id)
    }

    pub fn set_nodes(&mut self, nodes: impl IntoIterator<Item = TreeNode<Id>>) {
        let mut unique = Vec::new();
        for node in nodes {
            if !unique
                .iter()
                .any(|existing: &TreeNode<Id>| existing.id == node.id)
            {
                unique.push(node);
            }
        }
        self.nodes = unique;
        let valid: Vec<_> = self.nodes.iter().map(|node| node.id.clone()).collect();
        self.expanded.retain(|id| valid.contains(id));
        self.checked.retain(|id| valid.contains(id));
        self.selected.retain(|id| valid.contains(id));
        if self.anchor.as_ref().is_some_and(|id| !valid.contains(id)) {
            self.anchor = None;
        }
        if self.cursor.as_ref().is_some_and(|id| !valid.contains(id)) {
            self.cursor = None;
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.anchor = None;
    }

    /// Selects one identity, toggles it, or extends from the stable anchor.
    pub fn select(&mut self, id: &Id, extend: bool, toggle: bool) -> bool {
        let visible = self.visible_ids();
        let Some(index) = visible.iter().position(|candidate| candidate == id) else {
            return false;
        };
        let before = self.selected.clone();
        if extend {
            let anchor = self
                .anchor
                .as_ref()
                .and_then(|anchor| visible.iter().position(|candidate| candidate == anchor))
                .unwrap_or(index);
            self.selected = visible[anchor.min(index)..=anchor.max(index)].to_vec();
        } else if toggle {
            if let Some(position) = self.selected.iter().position(|candidate| candidate == id) {
                self.selected.remove(position);
            } else {
                self.selected.push(id.clone());
            }
            self.anchor = Some(id.clone());
        } else {
            self.selected.clear();
            self.selected.push(id.clone());
            self.anchor = Some(id.clone());
        }
        self.cursor = Some(id.clone());
        self.selected != before
    }

    pub fn select_all_visible(&mut self) {
        self.selected = self.visible_ids();
        self.anchor = self.selected.first().cloned();
        self.cursor = self.selected.last().cloned();
    }

    pub fn set_filter(&mut self, filter: impl Into<String>) {
        self.filter = filter.into();
        if self
            .cursor
            .as_ref()
            .is_some_and(|id| !self.visible_ids().contains(id))
        {
            self.cursor = None;
        }
    }

    /// Returns source identities in display order. Filtering reveals matching
    /// nodes and all their ancestors without mutating persistent expansion.
    pub fn visible_ids(&self) -> Vec<Id> {
        let included = self.filter_included();
        let mut visible = Vec::new();
        let roots: Vec<_> = self
            .nodes
            .iter()
            .filter(|node| {
                node.parent
                    .as_ref()
                    .is_none_or(|parent| self.node(parent).is_none())
            })
            .map(|node| node.id.clone())
            .collect();
        for root in roots {
            self.append_visible(&root, &included, &mut Vec::new(), &mut visible);
        }
        visible
    }

    pub fn depth(&self, id: &Id) -> Option<usize> {
        self.node(id)?;
        let mut depth = 0;
        let mut current = id.clone();
        let mut seen = Vec::new();
        while let Some(parent) = self.node(&current).and_then(|node| node.parent.clone()) {
            if seen.contains(&parent) {
                return None;
            }
            seen.push(parent.clone());
            depth += 1;
            current = parent;
        }
        Some(depth)
    }

    pub fn toggle_expanded(&mut self, id: &Id) -> Option<TreeAction<Id>> {
        let children = self.node(id)?.children.clone();
        match children {
            ChildrenState::Leaf => None,
            ChildrenState::Unloaded | ChildrenState::Error(_) => {
                self.node_mut(id)?.children = ChildrenState::Loading;
                Some(TreeAction::LoadChildren(id.clone()))
            }
            ChildrenState::Loading => None,
            ChildrenState::Loaded if self.expanded.contains(id) => {
                self.expanded.retain(|expanded| expanded != id);
                Some(TreeAction::Collapsed(id.clone()))
            }
            ChildrenState::Loaded => {
                self.expanded.push(id.clone());
                Some(TreeAction::Expanded(id.clone()))
            }
        }
    }

    /// Replaces the known direct children after a lazy request succeeds.
    pub fn set_children(
        &mut self,
        parent: &Id,
        children: impl IntoIterator<Item = TreeNode<Id>>,
    ) -> bool {
        if self.node(parent).is_none() {
            return false;
        }
        let mut removed = self.child_ids(parent);
        let mut cursor = 0;
        while cursor < removed.len() {
            for child in self.child_ids(&removed[cursor]) {
                if !removed.contains(&child) {
                    removed.push(child);
                }
            }
            cursor += 1;
        }
        self.nodes.retain(|node| !removed.contains(&node.id));
        self.expanded.retain(|id| !removed.contains(id));
        self.checked.retain(|id| !removed.contains(id));
        if self.cursor.as_ref().is_some_and(|id| removed.contains(id)) {
            self.cursor = Some(parent.clone());
        }
        for mut child in children {
            child.parent = Some(parent.clone());
            if !self.nodes.iter().any(|existing| existing.id == child.id) {
                self.nodes.push(child);
            }
        }
        self.node_mut(parent).unwrap().children = ChildrenState::Loaded;
        if !self.expanded.contains(parent) {
            self.expanded.push(parent.clone());
        }
        true
    }

    pub fn set_load_error(&mut self, id: &Id, message: impl Into<String>) -> bool {
        let Some(node) = self.node_mut(id) else {
            return false;
        };
        node.children = ChildrenState::Error(message.into());
        true
    }

    pub fn move_cursor(&mut self, direction: Direction, page_size: usize) -> Option<Id> {
        let visible: Vec<_> = self
            .visible_ids()
            .into_iter()
            .filter(|id| self.node(id).is_some_and(|node| node.enabled))
            .collect();
        if visible.is_empty() {
            self.cursor = None;
            return None;
        }
        let position = self
            .cursor
            .as_ref()
            .and_then(|id| visible.iter().position(|candidate| candidate == id));
        let target = match direction {
            Direction::Start => 0,
            Direction::End => visible.len() - 1,
            Direction::Previous | Direction::Up => position.unwrap_or(1).saturating_sub(1),
            Direction::Next | Direction::Down => {
                position.map_or(0, |p| (p + 1).min(visible.len() - 1))
            }
            Direction::PageUp => position.unwrap_or(0).saturating_sub(page_size.max(1)),
            Direction::PageDown => {
                position.map_or(0, |p| (p + page_size.max(1)).min(visible.len() - 1))
            }
            Direction::Left => return self.move_left(),
            Direction::Right => return self.move_right(),
        };
        self.cursor = Some(visible[target].clone());
        self.cursor.clone()
    }

    pub fn activate_cursor(&self) -> Option<TreeAction<Id>> {
        self.cursor.clone().map(TreeAction::Activated)
    }

    pub fn check_state(&self, id: &Id) -> Option<TreeCheckState> {
        self.node(id)?;
        let children = self.child_ids(id);
        if children.is_empty() {
            return Some(if self.checked.contains(id) {
                TreeCheckState::Checked
            } else {
                TreeCheckState::Unchecked
            });
        }
        let states: Vec<_> = children
            .iter()
            .filter_map(|child| self.check_state(child))
            .collect();
        if states.iter().all(|state| *state == TreeCheckState::Checked) {
            Some(TreeCheckState::Checked)
        } else if states
            .iter()
            .all(|state| *state == TreeCheckState::Unchecked)
        {
            Some(TreeCheckState::Unchecked)
        } else {
            Some(TreeCheckState::Mixed)
        }
    }

    pub fn toggle_checked(&mut self, id: &Id) -> Option<TreeCheckState> {
        let next = self.check_state(id)? != TreeCheckState::Checked;
        let mut affected = vec![id.clone()];
        let mut cursor = 0;
        while cursor < affected.len() {
            let children = self.child_ids(&affected[cursor]);
            for child in children {
                if !affected.contains(&child) {
                    affected.push(child);
                }
            }
            cursor += 1;
        }
        self.checked.retain(|checked| !affected.contains(checked));
        if next {
            self.checked.extend(affected);
        }
        self.check_state(id)
    }

    /// `row_fraction` is the pointer's 0..1 position inside the target row.
    pub fn drop_target(
        &self,
        moved: &Id,
        target: &Id,
        row_fraction: f32,
    ) -> Option<TreeDropTarget<Id>> {
        assert!(row_fraction.is_finite());
        self.node(moved)?;
        let target_node = self.node(target)?;
        if moved == target || self.is_descendant(target, moved) {
            return None;
        }
        let fraction = row_fraction.clamp(0.0, 1.0);
        if fraction < 0.25 {
            Some(TreeDropTarget::Before {
                target: target.clone(),
                parent: target_node.parent.clone(),
            })
        } else if fraction > 0.75 {
            Some(TreeDropTarget::After {
                target: target.clone(),
                parent: target_node.parent.clone(),
            })
        } else if target_node.children != ChildrenState::Leaf {
            Some(TreeDropTarget::Inside {
                parent: target.clone(),
            })
        } else {
            Some(TreeDropTarget::After {
                target: target.clone(),
                parent: target_node.parent.clone(),
            })
        }
    }

    fn move_left(&mut self) -> Option<Id> {
        let current = self
            .cursor
            .clone()
            .or_else(|| self.visible_ids().first().cloned())?;
        if self.expanded.contains(&current) {
            self.expanded.retain(|id| id != &current);
            self.cursor = Some(current);
        } else {
            self.cursor = self
                .node(&current)
                .and_then(|node| node.parent.clone())
                .or(Some(current));
        }
        self.cursor.clone()
    }

    fn move_right(&mut self) -> Option<Id> {
        let current = self
            .cursor
            .clone()
            .or_else(|| self.visible_ids().first().cloned())?;
        if self.node(&current)?.children != ChildrenState::Leaf && !self.expanded.contains(&current)
        {
            let _ = self.toggle_expanded(&current);
            self.cursor = Some(current);
        } else if let Some(child) = self.child_ids(&current).first() {
            self.cursor = Some(child.clone());
        }
        self.cursor.clone()
    }

    fn append_visible(
        &self,
        id: &Id,
        included: &[Id],
        visiting: &mut Vec<Id>,
        output: &mut Vec<Id>,
    ) {
        if visiting.contains(id) || (!included.is_empty() && !included.contains(id)) {
            return;
        }
        visiting.push(id.clone());
        output.push(id.clone());
        if self.filter.is_empty() && !self.expanded.contains(id) {
            visiting.pop();
            return;
        }
        for child in self.child_ids(id) {
            self.append_visible(&child, included, visiting, output);
        }
        visiting.pop();
    }

    fn filter_included(&self) -> Vec<Id> {
        if self.filter.is_empty() {
            return Vec::new();
        }
        let needle = self.filter.to_lowercase();
        let mut included = Vec::new();
        for node in &self.nodes {
            if !node.label.to_lowercase().contains(&needle) {
                continue;
            }
            let mut current = Some(node.id.clone());
            while let Some(id) = current {
                if included.contains(&id) {
                    break;
                }
                included.push(id.clone());
                current = self.node(&id).and_then(|node| node.parent.clone());
            }
        }
        included
    }

    fn child_ids(&self, parent: &Id) -> Vec<Id> {
        self.nodes
            .iter()
            .filter(|node| node.parent.as_ref() == Some(parent))
            .map(|node| node.id.clone())
            .collect()
    }

    fn is_descendant(&self, candidate: &Id, ancestor: &Id) -> bool {
        let mut current = self.node(candidate).and_then(|node| node.parent.clone());
        let mut seen = Vec::new();
        while let Some(id) = current {
            if &id == ancestor {
                return true;
            }
            if seen.contains(&id) {
                return false;
            }
            seen.push(id.clone());
            current = self.node(&id).and_then(|node| node.parent.clone());
        }
        false
    }

    fn node(&self, id: &Id) -> Option<&TreeNode<Id>> {
        self.nodes.iter().find(|node| node.id == *id)
    }
    fn node_mut(&mut self, id: &Id) -> Option<&mut TreeNode<Id>> {
        self.nodes.iter_mut().find(|node| node.id == *id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodes() -> Vec<TreeNode<u32>> {
        vec![
            TreeNode::branch(1, None, "src", true),
            TreeNode::leaf(2, Some(1), "main.rs"),
            TreeNode::branch(3, Some(1), "ui", true),
            TreeNode::leaf(4, Some(3), "button.rs"),
            TreeNode::branch(5, None, "remote", false),
        ]
    }

    #[test]
    fn expansion_filtering_and_navigation_preserve_identity() {
        let mut tree = TreeState::new(nodes());
        assert_eq!(tree.visible_ids(), vec![1, 5]);
        assert_eq!(tree.toggle_expanded(&1), Some(TreeAction::Expanded(1)));
        assert_eq!(tree.visible_ids(), vec![1, 2, 3, 5]);
        tree.set_filter("button");
        assert_eq!(tree.visible_ids(), vec![1, 3, 4]);
        assert_eq!(tree.move_cursor(Direction::End, 10), Some(4));
        assert_eq!(tree.depth(&4), Some(2));
    }

    #[test]
    fn selection_uses_visible_identity_and_a_stable_range_anchor() {
        let mut tree = TreeState::new(nodes());
        tree.toggle_expanded(&1);
        assert!(tree.select(&2, false, false));
        assert!(tree.select(&3, true, false));
        assert_eq!(tree.selected(), &[2, 3]);
        assert_eq!(tree.anchor(), Some(&2));
        assert!(tree.select(&2, false, true));
        assert_eq!(tree.selected(), &[3]);
        tree.clear_selection();
        assert!(tree.selected().is_empty());
        assert_eq!(tree.anchor(), None);
    }

    #[test]
    fn lazy_loading_has_version_independent_explicit_actions() {
        let mut tree = TreeState::new(nodes());
        assert_eq!(tree.toggle_expanded(&5), Some(TreeAction::LoadChildren(5)));
        assert_eq!(tree.toggle_expanded(&5), None);
        assert!(tree.set_load_error(&5, "offline"));
        assert_eq!(tree.toggle_expanded(&5), Some(TreeAction::LoadChildren(5)));
        assert!(tree.set_children(&5, [TreeNode::leaf(6, None, "child")]));
        assert_eq!(tree.visible_ids(), vec![1, 5, 6]);
    }

    #[test]
    fn replacing_children_removes_the_old_subtree_instead_of_orphaning_it() {
        let mut tree = TreeState::new(nodes());
        assert!(tree.set_children(&1, [TreeNode::leaf(7, None, "replacement")]));
        assert_eq!(tree.visible_ids(), vec![1, 7, 5]);
        assert!(
            tree.nodes()
                .iter()
                .all(|node| ![2, 3, 4].contains(&node.id))
        );
    }

    #[test]
    fn checkbox_state_cascades_and_reports_mixed_parents() {
        let mut tree = TreeState::new(nodes());
        assert_eq!(tree.toggle_checked(&4), Some(TreeCheckState::Checked));
        assert_eq!(tree.check_state(&3), Some(TreeCheckState::Checked));
        assert_eq!(tree.check_state(&1), Some(TreeCheckState::Mixed));
        assert_eq!(tree.toggle_checked(&1), Some(TreeCheckState::Checked));
        assert_eq!(tree.check_state(&2), Some(TreeCheckState::Checked));
        assert_eq!(tree.toggle_checked(&1), Some(TreeCheckState::Unchecked));
    }

    #[test]
    fn drop_targets_reject_cycles_and_distinguish_three_zones() {
        let tree = TreeState::new(nodes());
        assert_eq!(tree.drop_target(&1, &4, 0.5), None);
        assert_eq!(
            tree.drop_target(&4, &5, 0.1),
            Some(TreeDropTarget::Before {
                target: 5,
                parent: None
            })
        );
        assert_eq!(
            tree.drop_target(&4, &5, 0.5),
            Some(TreeDropTarget::Inside { parent: 5 })
        );
        assert_eq!(
            tree.drop_target(&4, &2, 0.5),
            Some(TreeDropTarget::After {
                target: 2,
                parent: Some(1)
            })
        );
    }
}
