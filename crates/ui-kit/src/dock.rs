//! Nested workbench docking with tab stacks, splits, constraints, and snapshots.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockAxis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockZone {
    Left,
    Right,
    Top,
    Bottom,
    Center,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockPane<Id> {
    pub id: Id,
    pub minimum_size: [f32; 2],
    pub collapsed: bool,
}

impl<Id> DockPane<Id> {
    pub fn new(id: Id, minimum_size: [f32; 2]) -> Self {
        assert!(
            minimum_size
                .into_iter()
                .all(|value| value.is_finite() && value >= 0.0)
        );
        Self {
            id,
            minimum_size,
            collapsed: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DockNode<Id> {
    Stack {
        panes: Vec<DockPane<Id>>,
        active: Id,
    },
    Split {
        axis: DockAxis,
        children: Vec<DockNode<Id>>,
        weights: Vec<f32>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockStackLayout<Id> {
    pub panes: Vec<Id>,
    pub active: Id,
    pub bounds: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockDivider {
    /// Child indices locating the split from the root.
    pub split_path: Vec<usize>,
    /// Divider between `index` and `index + 1` in that split.
    pub index: usize,
    pub bounds: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockLayout<Id> {
    pub stacks: Vec<DockStackLayout<Id>>,
    pub dividers: Vec<DockDivider>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockSnapshot<Id> {
    pub root: DockNode<Id>,
    pub maximized: Option<Id>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockState<Id> {
    root: DockNode<Id>,
    maximized: Option<Id>,
}

impl<Id: Clone + Eq> DockState<Id> {
    pub fn new(root: DockNode<Id>) -> Self {
        validate_node(&root);
        Self {
            root,
            maximized: None,
        }
    }

    pub fn root(&self) -> &DockNode<Id> {
        &self.root
    }
    pub fn maximized(&self) -> Option<&Id> {
        self.maximized.as_ref()
    }

    pub fn snapshot(&self) -> DockSnapshot<Id> {
        DockSnapshot {
            root: self.root.clone(),
            maximized: self.maximized.clone(),
        }
    }

    pub fn restore(&mut self, snapshot: DockSnapshot<Id>) {
        validate_node(&snapshot.root);
        self.root = snapshot.root;
        self.maximized = snapshot
            .maximized
            .filter(|id| contains_pane(&self.root, id));
    }

    pub fn set_active(&mut self, id: &Id) -> bool {
        set_active(&mut self.root, id)
    }

    pub fn set_collapsed(&mut self, id: &Id, collapsed: bool) -> bool {
        let Some(pane) = find_pane_mut(&mut self.root, id) else {
            return false;
        };
        if pane.collapsed == collapsed {
            return false;
        }
        pane.collapsed = collapsed;
        if collapsed && self.maximized.as_ref() == Some(id) {
            self.maximized = None;
        }
        true
    }

    pub fn toggle_maximized(&mut self, id: &Id) -> bool {
        if !contains_pane(&self.root, id) {
            return false;
        }
        self.maximized = if self.maximized.as_ref() == Some(id) {
            None
        } else {
            Some(id.clone())
        };
        true
    }

    pub fn layout(&self, bounds: [f32; 4], divider: f32) -> DockLayout<Id> {
        assert!(bounds.into_iter().all(f32::is_finite));
        assert!(bounds[2] >= 0.0 && bounds[3] >= 0.0);
        assert!(divider.is_finite() && divider >= 0.0);
        if let Some(id) = &self.maximized
            && let Some(stack) = stack_containing(&self.root, id)
        {
            return DockLayout {
                stacks: vec![DockStackLayout {
                    panes: stack.0.iter().map(|pane| pane.id.clone()).collect(),
                    active: id.clone(),
                    bounds,
                }],
                dividers: Vec::new(),
            };
        }
        let mut layout = DockLayout {
            stacks: Vec::new(),
            dividers: Vec::new(),
        };
        layout_node(&self.root, bounds, divider, &mut Vec::new(), &mut layout);
        layout
    }

    /// Adjusts adjacent split weights, honoring each subtree's minimum size.
    pub fn resize_divider(
        &mut self,
        split_path: &[usize],
        index: usize,
        delta: f32,
        available_extent: f32,
        divider: f32,
    ) -> bool {
        assert!(delta.is_finite() && available_extent.is_finite() && available_extent >= 0.0);
        assert!(divider.is_finite() && divider >= 0.0);
        let Some(DockNode::Split {
            axis,
            children,
            weights,
        }) = node_mut_at(&mut self.root, split_path)
        else {
            return false;
        };
        if index + 1 >= children.len() {
            return false;
        }
        normalize_weights(weights, children.len());
        let content =
            (available_extent - divider * children.len().saturating_sub(1) as f32).max(0.0);
        if content == 0.0 {
            return false;
        }
        let total_weight = weights.iter().sum::<f32>();
        let left = content * weights[index] / total_weight;
        let right = content * weights[index + 1] / total_weight;
        let left_min = minimum_extent(&children[index], *axis);
        let right_min = minimum_extent(&children[index + 1], *axis);
        let next_left = (left + delta).clamp(
            left_min.min(left + right),
            (left + right - right_min).max(left_min.min(left + right)),
        );
        let next_right = left + right - next_left;
        if (next_left - left).abs() <= f32::EPSILON {
            return false;
        }
        weights[index] = next_left;
        weights[index + 1] = next_right;
        true
    }

    /// Moves a pane relative to the target stack. Center merges tabs; edge
    /// zones create a new split. The operation rolls back if insertion fails.
    pub fn dock(&mut self, moved: &Id, target: &Id, zone: DockZone) -> bool {
        if moved == target
            || !contains_pane(&self.root, moved)
            || !contains_pane(&self.root, target)
        {
            return false;
        }
        let before = self.root.clone();
        let Some(pane) = take_pane(&mut self.root, moved) else {
            return false;
        };
        compact_node(&mut self.root);
        if !insert_pane(&mut self.root, pane, target, zone) {
            self.root = before;
            return false;
        }
        compact_node(&mut self.root);
        self.maximized = None;
        true
    }
}

pub fn dock_zone(bounds: [f32; 4], point: [f32; 2], edge_fraction: f32) -> Option<DockZone> {
    assert!(bounds.into_iter().chain(point).all(f32::is_finite));
    assert!(bounds[2] >= 0.0 && bounds[3] >= 0.0);
    assert!(edge_fraction.is_finite() && edge_fraction >= 0.0);
    if point[0] < bounds[0]
        || point[0] >= bounds[0] + bounds[2]
        || point[1] < bounds[1]
        || point[1] >= bounds[1] + bounds[3]
    {
        return None;
    }
    let edge = edge_fraction.min(0.5);
    let x = (point[0] - bounds[0]) / bounds[2].max(f32::EPSILON);
    let y = (point[1] - bounds[1]) / bounds[3].max(f32::EPSILON);
    let horizontal = x.min(1.0 - x);
    let vertical = y.min(1.0 - y);
    if horizontal >= edge && vertical >= edge {
        Some(DockZone::Center)
    } else if horizontal < vertical {
        Some(if x < 0.5 {
            DockZone::Left
        } else {
            DockZone::Right
        })
    } else {
        Some(if y < 0.5 {
            DockZone::Top
        } else {
            DockZone::Bottom
        })
    }
}

fn layout_node<Id: Clone + Eq>(
    node: &DockNode<Id>,
    bounds: [f32; 4],
    divider: f32,
    path: &mut Vec<usize>,
    out: &mut DockLayout<Id>,
) {
    match node {
        DockNode::Stack { panes, active } => {
            let visible: Vec<_> = panes.iter().filter(|pane| !pane.collapsed).collect();
            if visible.is_empty() {
                return;
            }
            let active = visible
                .iter()
                .find(|pane| pane.id == *active)
                .map_or_else(|| visible[0].id.clone(), |pane| pane.id.clone());
            out.stacks.push(DockStackLayout {
                panes: visible.iter().map(|pane| pane.id.clone()).collect(),
                active,
                bounds,
            });
        }
        DockNode::Split {
            axis,
            children,
            weights,
        } => {
            if children.is_empty() {
                return;
            }
            let primary = if *axis == DockAxis::Horizontal {
                bounds[2]
            } else {
                bounds[3]
            };
            let content = (primary - divider * children.len().saturating_sub(1) as f32).max(0.0);
            let sizes = allocated_sizes(children, weights, *axis, content);
            let mut cursor = if *axis == DockAxis::Horizontal {
                bounds[0]
            } else {
                bounds[1]
            };
            for (index, (child, size)) in children.iter().zip(sizes).enumerate() {
                let child_bounds = if *axis == DockAxis::Horizontal {
                    [cursor, bounds[1], size, bounds[3]]
                } else {
                    [bounds[0], cursor, bounds[2], size]
                };
                path.push(index);
                layout_node(child, child_bounds, divider, path, out);
                path.pop();
                cursor += size;
                if index + 1 < children.len() {
                    let divider_bounds = if *axis == DockAxis::Horizontal {
                        [cursor, bounds[1], divider, bounds[3]]
                    } else {
                        [bounds[0], cursor, bounds[2], divider]
                    };
                    out.dividers.push(DockDivider {
                        split_path: path.clone(),
                        index,
                        bounds: divider_bounds,
                    });
                    cursor += divider;
                }
            }
        }
    }
}

fn allocated_sizes<Id: PartialEq>(
    children: &[DockNode<Id>],
    weights: &[f32],
    axis: DockAxis,
    content: f32,
) -> Vec<f32> {
    let mut weights = weights.to_vec();
    normalize_weights(&mut weights, children.len());
    let minimums: Vec<_> = children
        .iter()
        .map(|child| minimum_extent(child, axis))
        .collect();
    let minimum_total = minimums.iter().sum::<f32>();
    if minimum_total >= content && minimum_total > 0.0 {
        return minimums
            .into_iter()
            .map(|minimum| content * minimum / minimum_total)
            .collect();
    }
    let remaining = (content - minimum_total).max(0.0);
    let total_weight = weights.iter().sum::<f32>();
    minimums
        .into_iter()
        .zip(weights)
        .map(|(minimum, weight)| minimum + remaining * weight / total_weight)
        .collect()
}

fn minimum_extent<Id: PartialEq>(node: &DockNode<Id>, axis: DockAxis) -> f32 {
    match node {
        DockNode::Stack { panes, active } => panes
            .iter()
            .find(|pane| pane.id == *active && !pane.collapsed)
            .or_else(|| panes.iter().find(|pane| !pane.collapsed))
            .map_or(0.0, |pane| {
                if axis == DockAxis::Horizontal {
                    pane.minimum_size[0]
                } else {
                    pane.minimum_size[1]
                }
            }),
        DockNode::Split {
            axis: split_axis,
            children,
            ..
        } => {
            if *split_axis == axis {
                children
                    .iter()
                    .map(|child| minimum_extent(child, axis))
                    .sum()
            } else {
                children
                    .iter()
                    .map(|child| minimum_extent(child, axis))
                    .fold(0.0, f32::max)
            }
        }
    }
}

fn normalize_weights(weights: &mut Vec<f32>, count: usize) {
    weights.resize(count, 1.0);
    weights.truncate(count);
    for weight in weights.iter_mut() {
        if !weight.is_finite() || *weight <= 0.0 {
            *weight = 1.0;
        }
    }
}

fn validate_node<Id>(node: &DockNode<Id>) {
    match node {
        DockNode::Stack { panes, .. } => {
            assert!(!panes.is_empty(), "dock stacks must contain a pane");
            for pane in panes {
                assert!(
                    pane.minimum_size
                        .into_iter()
                        .all(|value| value.is_finite() && value >= 0.0)
                );
            }
        }
        DockNode::Split {
            children, weights, ..
        } => {
            assert!(!children.is_empty(), "dock splits must contain a child");
            assert!(
                weights
                    .iter()
                    .all(|weight| weight.is_finite() && *weight > 0.0)
            );
            for child in children {
                validate_node(child);
            }
        }
    }
}

fn contains_pane<Id: Eq>(node: &DockNode<Id>, id: &Id) -> bool {
    match node {
        DockNode::Stack { panes, .. } => panes.iter().any(|pane| pane.id == *id),
        DockNode::Split { children, .. } => children.iter().any(|child| contains_pane(child, id)),
    }
}

fn find_pane_mut<'a, Id: Eq>(node: &'a mut DockNode<Id>, id: &Id) -> Option<&'a mut DockPane<Id>> {
    match node {
        DockNode::Stack { panes, .. } => panes.iter_mut().find(|pane| pane.id == *id),
        DockNode::Split { children, .. } => children
            .iter_mut()
            .find_map(|child| find_pane_mut(child, id)),
    }
}

fn set_active<Id: Clone + Eq>(node: &mut DockNode<Id>, id: &Id) -> bool {
    match node {
        DockNode::Stack { panes, active }
            if panes.iter().any(|pane| pane.id == *id && !pane.collapsed) =>
        {
            let changed = active != id;
            *active = id.clone();
            changed
        }
        DockNode::Stack { .. } => false,
        DockNode::Split { children, .. } => children.iter_mut().any(|child| set_active(child, id)),
    }
}

fn stack_containing<'a, Id: Eq>(
    node: &'a DockNode<Id>,
    id: &Id,
) -> Option<(&'a [DockPane<Id>], &'a Id)> {
    match node {
        DockNode::Stack { panes, active } if panes.iter().any(|pane| pane.id == *id) => {
            Some((panes, active))
        }
        DockNode::Stack { .. } => None,
        DockNode::Split { children, .. } => children
            .iter()
            .find_map(|child| stack_containing(child, id)),
    }
}

fn node_mut_at<'a, Id>(node: &'a mut DockNode<Id>, path: &[usize]) -> Option<&'a mut DockNode<Id>> {
    if path.is_empty() {
        return Some(node);
    }
    let DockNode::Split { children, .. } = node else {
        return None;
    };
    node_mut_at(children.get_mut(path[0])?, &path[1..])
}

fn take_pane<Id: Clone + Eq>(node: &mut DockNode<Id>, id: &Id) -> Option<DockPane<Id>> {
    match node {
        DockNode::Stack { panes, active } => {
            let index = panes.iter().position(|pane| pane.id == *id)?;
            let pane = panes.remove(index);
            if active == id && !panes.is_empty() {
                *active = panes[index.min(panes.len() - 1)].id.clone();
            }
            Some(pane)
        }
        DockNode::Split { children, .. } => {
            children.iter_mut().find_map(|child| take_pane(child, id))
        }
    }
}

fn compact_node<Id: Clone>(node: &mut DockNode<Id>) {
    if let DockNode::Split {
        children, weights, ..
    } = node
    {
        for child in children.iter_mut() {
            compact_node(child);
        }
        let mut index = 0;
        while index < children.len() {
            let empty = matches!(&children[index], DockNode::Stack { panes, .. } if panes.is_empty())
                || matches!(&children[index], DockNode::Split { children, .. } if children.is_empty());
            if empty {
                children.remove(index);
                if index < weights.len() {
                    weights.remove(index);
                }
            } else {
                index += 1;
            }
        }
        if children.len() == 1 {
            *node = children.remove(0);
        }
    }
}

fn insert_pane<Id: Clone + Eq>(
    node: &mut DockNode<Id>,
    pane: DockPane<Id>,
    target: &Id,
    zone: DockZone,
) -> bool {
    match node {
        DockNode::Stack { panes, active }
            if panes.iter().any(|candidate| candidate.id == *target) =>
        {
            if zone == DockZone::Center {
                *active = pane.id.clone();
                panes.push(pane);
                return true;
            }
            let axis = if matches!(zone, DockZone::Left | DockZone::Right) {
                DockAxis::Horizontal
            } else {
                DockAxis::Vertical
            };
            let before = matches!(zone, DockZone::Left | DockZone::Top);
            let old = node.clone();
            let stack = DockNode::Stack {
                active: pane.id.clone(),
                panes: vec![pane],
            };
            let children = if before {
                vec![stack, old]
            } else {
                vec![old, stack]
            };
            *node = DockNode::Split {
                axis,
                children,
                weights: vec![1.0, 1.0],
            };
            true
        }
        DockNode::Stack { .. } => false,
        DockNode::Split { children, .. } => children
            .iter_mut()
            .any(|child| insert_pane(child, pane.clone(), target, zone)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(ids: &[u32]) -> DockNode<u32> {
        DockNode::Stack {
            panes: ids
                .iter()
                .map(|id| DockPane::new(*id, [80.0, 60.0]))
                .collect(),
            active: ids[0],
        }
    }

    fn state() -> DockState<u32> {
        DockState::new(DockNode::Split {
            axis: DockAxis::Horizontal,
            children: vec![stack(&[1, 2]), stack(&[3])],
            weights: vec![1.0, 1.0],
        })
    }

    #[test]
    fn nested_layout_honors_minimums_and_reports_dividers() {
        let dock = state();
        let layout = dock.layout([0.0, 0.0, 300.0, 200.0], 4.0);
        assert_eq!(layout.stacks.len(), 2);
        assert_eq!(layout.dividers.len(), 1);
        assert_eq!(layout.stacks[0].bounds, [0.0, 0.0, 148.0, 200.0]);
        assert_eq!(layout.dividers[0].bounds, [148.0, 0.0, 4.0, 200.0]);
    }

    #[test]
    fn docking_center_merges_and_edges_create_splits() {
        let mut dock = state();
        assert!(dock.dock(&2, &3, DockZone::Center));
        let layout = dock.layout([0.0, 0.0, 300.0, 200.0], 4.0);
        assert!(layout.stacks.iter().any(|stack| stack.panes == vec![3, 2]));
        assert!(dock.dock(&2, &1, DockZone::Bottom));
        assert_eq!(dock.layout([0.0, 0.0, 300.0, 200.0], 4.0).stacks.len(), 3);
    }

    #[test]
    fn collapse_maximize_and_snapshot_restore_are_reversible() {
        let mut dock = state();
        let snapshot = dock.snapshot();
        assert!(dock.set_collapsed(&2, true));
        assert!(dock.toggle_maximized(&3));
        let layout = dock.layout([0.0, 0.0, 400.0, 300.0], 4.0);
        assert_eq!(layout.stacks.len(), 1);
        assert_eq!(layout.stacks[0].active, 3);
        dock.restore(snapshot);
        assert_eq!(dock.maximized(), None);
        assert!(contains_pane(dock.root(), &2));
    }

    #[test]
    fn divider_resize_clamps_to_subtree_minimums() {
        let mut dock = state();
        assert!(dock.resize_divider(&[], 0, 200.0, 300.0, 4.0));
        let layout = dock.layout([0.0, 0.0, 300.0, 200.0], 4.0);
        assert!(layout.stacks[1].bounds[2] >= 80.0);
    }

    #[test]
    fn drop_zone_prefers_the_nearest_edge() {
        let bounds = [10.0, 20.0, 200.0, 100.0];
        assert_eq!(dock_zone(bounds, [15.0, 70.0], 0.25), Some(DockZone::Left));
        assert_eq!(dock_zone(bounds, [110.0, 25.0], 0.25), Some(DockZone::Top));
        assert_eq!(
            dock_zone(bounds, [110.0, 70.0], 0.25),
            Some(DockZone::Center)
        );
        assert_eq!(dock_zone(bounds, [0.0, 0.0], 0.25), None);
    }
}
