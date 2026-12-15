//! Platform-independent accessibility semantics and focus ancestry.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Application,
    Window,
    Dialog,
    Alert,
    Button,
    CheckBox,
    RadioButton,
    Switch,
    TextField,
    SearchBox,
    List,
    ListItem,
    Menu,
    MenuItem,
    MenuItemCheckBox,
    MenuItemRadio,
    TabList,
    Tab,
    Tree,
    TreeItem,
    Grid,
    Row,
    ColumnHeader,
    GridCell,
    Toolbar,
    ProgressBar,
    Slider,
    Status,
    Tooltip,
    Group,
    Separator,
    StaticText,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheckedState {
    #[default]
    Unchecked,
    Checked,
    Mixed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessibleValue {
    pub current: f64,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub text: Option<String>,
}

impl AccessibleValue {
    pub fn ranged(current: f64, minimum: f64, maximum: f64) -> Self {
        assert!(current.is_finite() && minimum.is_finite() && maximum.is_finite());
        assert!(maximum >= minimum);
        Self {
            current: current.clamp(minimum, maximum),
            minimum: Some(minimum),
            maximum: Some(maximum),
            text: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessibleNode<Id> {
    pub id: Id,
    pub parent: Option<Id>,
    pub role: Role,
    pub label: String,
    pub description: String,
    pub disabled: bool,
    pub selected: Option<bool>,
    pub checked: Option<CheckedState>,
    pub expanded: Option<bool>,
    pub value: Option<AccessibleValue>,
    pub active_descendant: Option<Id>,
}

impl<Id> AccessibleNode<Id> {
    pub fn new(id: Id, parent: Option<Id>, role: Role, label: impl Into<String>) -> Self {
        Self {
            id,
            parent,
            role,
            label: label.into(),
            description: String::new(),
            disabled: false,
            selected: None,
            checked: None,
            expanded: None,
            value: None,
            active_descendant: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LivePoliteness {
    Polite,
    Assertive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announcement {
    pub text: String,
    pub politeness: LivePoliteness,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SemanticChange<Id> {
    Added(Id),
    Updated(Id),
    Removed(Id),
    Focused(Option<Id>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessibilityTree<Id> {
    nodes: Vec<AccessibleNode<Id>>,
    focused: Option<Id>,
    announcements: Vec<Announcement>,
}

impl<Id> Default for AccessibilityTree<Id> {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            focused: None,
            announcements: Vec::new(),
        }
    }
}

impl<Id: Clone + Eq> AccessibilityTree<Id> {
    pub fn new(nodes: impl IntoIterator<Item = AccessibleNode<Id>>) -> Self {
        let mut tree = Self::default();
        tree.set_nodes(nodes);
        tree
    }

    pub fn nodes(&self) -> &[AccessibleNode<Id>] {
        &self.nodes
    }

    pub fn node(&self, id: &Id) -> Option<&AccessibleNode<Id>> {
        self.nodes.iter().find(|node| node.id == *id)
    }

    pub fn focused(&self) -> Option<&Id> {
        self.focused.as_ref()
    }

    /// Replaces the tree, deduplicating IDs and clearing invalid references.
    pub fn set_nodes(&mut self, nodes: impl IntoIterator<Item = AccessibleNode<Id>>) {
        let mut unique = Vec::new();
        for node in nodes {
            if !unique
                .iter()
                .any(|existing: &AccessibleNode<Id>| existing.id == node.id)
            {
                unique.push(node);
            }
        }
        self.nodes = unique;
        let valid: Vec<_> = self.nodes.iter().map(|node| node.id.clone()).collect();
        for node in &mut self.nodes {
            if node.parent.as_ref().is_some_and(|id| !valid.contains(id)) {
                node.parent = None;
            }
            if node
                .active_descendant
                .as_ref()
                .is_some_and(|id| !valid.contains(id))
            {
                node.active_descendant = None;
            }
        }
        if self.focused.as_ref().is_some_and(|id| {
            !self
                .nodes
                .iter()
                .any(|node| node.id == *id && !node.disabled && is_focusable(node.role))
        }) {
            self.focused = None;
        }
    }

    pub fn update(&mut self, node: AccessibleNode<Id>) -> SemanticChange<Id> {
        if let Some(index) = self
            .nodes
            .iter()
            .position(|existing| existing.id == node.id)
        {
            let id = node.id.clone();
            self.nodes[index] = node;
            self.repair_references();
            SemanticChange::Updated(id)
        } else {
            let id = node.id.clone();
            self.nodes.push(node);
            self.repair_references();
            SemanticChange::Added(id)
        }
    }

    /// Removes a node and all semantic descendants so no orphaned subtree is
    /// accidentally exposed as a new accessibility root.
    pub fn remove(&mut self, id: &Id) -> Vec<SemanticChange<Id>> {
        if self.node(id).is_none() {
            return Vec::new();
        }
        let mut removed = vec![id.clone()];
        let mut cursor = 0;
        while cursor < removed.len() {
            let parent = removed[cursor].clone();
            for child in self
                .nodes
                .iter()
                .filter(|node| node.parent.as_ref() == Some(&parent))
                .map(|node| node.id.clone())
            {
                if !removed.contains(&child) {
                    removed.push(child);
                }
            }
            cursor += 1;
        }
        self.nodes.retain(|node| !removed.contains(&node.id));
        if self
            .focused
            .as_ref()
            .is_some_and(|focus| removed.contains(focus))
        {
            self.focused = None;
        }
        self.repair_references();
        removed.into_iter().map(SemanticChange::Removed).collect()
    }

    pub fn focus(&mut self, id: Option<&Id>) -> Option<SemanticChange<Id>> {
        let next = match id {
            Some(candidate)
                if self
                    .node(candidate)
                    .is_some_and(|node| !node.disabled && is_focusable(node.role)) =>
            {
                Some(candidate.clone())
            }
            Some(_) => return None,
            None => None,
        };
        if self.focused == next {
            return None;
        }
        self.focused = next.clone();
        Some(SemanticChange::Focused(next))
    }

    /// Returns root-to-focused ancestry. Cycles terminate safely and yield the
    /// unique portion of the path.
    pub fn focus_path(&self) -> Vec<Id> {
        let Some(mut current) = self.focused.clone() else {
            return Vec::new();
        };
        let mut reversed = Vec::new();
        loop {
            if reversed.contains(&current) {
                break;
            }
            reversed.push(current.clone());
            let Some(parent) = self.node(&current).and_then(|node| node.parent.clone()) else {
                break;
            };
            current = parent;
        }
        reversed.reverse();
        reversed
    }

    pub fn set_active_descendant(&mut self, owner: &Id, descendant: Option<&Id>) -> bool {
        let next = descendant
            .filter(|id| self.is_descendant(id, owner))
            .cloned();
        let Some(index) = self.nodes.iter().position(|node| node.id == *owner) else {
            return false;
        };
        if self.nodes[index].active_descendant == next {
            return false;
        }
        self.nodes[index].active_descendant = next;
        true
    }

    pub fn announce(&mut self, text: impl Into<String>, politeness: LivePoliteness) -> bool {
        let text = text.into();
        if text.trim().is_empty() {
            return false;
        }
        let announcement = Announcement { text, politeness };
        if self.announcements.last() == Some(&announcement) {
            return false;
        }
        self.announcements.push(announcement);
        true
    }

    /// Drains announcements in priority order while preserving FIFO order
    /// inside the assertive and polite groups.
    pub fn take_announcements(&mut self) -> Vec<Announcement> {
        let pending = std::mem::take(&mut self.announcements);
        let mut assertive = Vec::new();
        let mut polite = Vec::new();
        for announcement in pending {
            match announcement.politeness {
                LivePoliteness::Assertive => assertive.push(announcement),
                LivePoliteness::Polite => polite.push(announcement),
            }
        }
        assertive.extend(polite);
        assertive
    }

    fn is_descendant(&self, candidate: &Id, ancestor: &Id) -> bool {
        let mut current = Some(candidate.clone());
        let mut seen = Vec::new();
        while let Some(id) = current {
            if &id == ancestor {
                return candidate != ancestor;
            }
            if seen.contains(&id) {
                return false;
            }
            seen.push(id.clone());
            current = self.node(&id).and_then(|node| node.parent.clone());
        }
        false
    }

    fn repair_references(&mut self) {
        let valid: Vec<_> = self.nodes.iter().map(|node| node.id.clone()).collect();
        for node in &mut self.nodes {
            if node.parent.as_ref().is_some_and(|id| !valid.contains(id)) {
                node.parent = None;
            }
            if node
                .active_descendant
                .as_ref()
                .is_some_and(|id| !valid.contains(id))
            {
                node.active_descendant = None;
            }
        }
        if self.focused.as_ref().is_some_and(|id| {
            !self
                .nodes
                .iter()
                .any(|node| node.id == *id && !node.disabled && is_focusable(node.role))
        }) {
            self.focused = None;
        }
    }
}

pub const fn is_focusable(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::CheckBox
            | Role::RadioButton
            | Role::Switch
            | Role::TextField
            | Role::SearchBox
            | Role::ListItem
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::Tab
            | Role::TreeItem
            | Role::GridCell
            | Role::Slider
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodes() -> Vec<AccessibleNode<u32>> {
        vec![
            AccessibleNode::new(1, None, Role::Application, "Editor"),
            AccessibleNode::new(2, Some(1), Role::Tree, "Files"),
            AccessibleNode::new(3, Some(2), Role::TreeItem, "src"),
            AccessibleNode::new(4, Some(3), Role::TreeItem, "main.rs"),
        ]
    }

    #[test]
    fn focus_requires_focusable_enabled_nodes_and_builds_ancestry() {
        let mut tree = AccessibilityTree::new(nodes());
        assert_eq!(tree.focus(Some(&1)), None);
        assert_eq!(tree.focus(Some(&4)), Some(SemanticChange::Focused(Some(4))));
        assert_eq!(tree.focus_path(), vec![1, 2, 3, 4]);
        let mut disabled = tree.node(&3).unwrap().clone();
        disabled.disabled = true;
        tree.update(disabled);
        assert_eq!(tree.focus(Some(&3)), None);
    }

    #[test]
    fn active_descendant_must_belong_to_the_owner() {
        let mut tree = AccessibilityTree::new(nodes());
        assert!(tree.set_active_descendant(&2, Some(&4)));
        assert_eq!(tree.node(&2).unwrap().active_descendant, Some(4));
        assert!(!tree.set_active_descendant(&3, Some(&2)));
        assert_eq!(tree.node(&3).unwrap().active_descendant, None);
    }

    #[test]
    fn removing_a_node_removes_its_semantic_subtree() {
        let mut tree = AccessibilityTree::new(nodes());
        tree.focus(Some(&4));
        assert_eq!(
            tree.remove(&3),
            vec![SemanticChange::Removed(3), SemanticChange::Removed(4)]
        );
        assert_eq!(tree.focused(), None);
        assert_eq!(tree.nodes().len(), 2);
    }

    #[test]
    fn live_announcements_deduplicate_and_prioritize_assertive_messages() {
        let mut tree: AccessibilityTree<u32> = AccessibilityTree::default();
        assert!(tree.announce("Saved", LivePoliteness::Polite));
        assert!(!tree.announce("Saved", LivePoliteness::Polite));
        assert!(tree.announce("Build failed", LivePoliteness::Assertive));
        let messages = tree.take_announcements();
        assert_eq!(messages[0].text, "Build failed");
        assert_eq!(messages[1].text, "Saved");
    }

    #[test]
    fn ranged_values_are_clamped() {
        assert_eq!(AccessibleValue::ranged(120.0, 0.0, 100.0).current, 100.0);
    }
}
