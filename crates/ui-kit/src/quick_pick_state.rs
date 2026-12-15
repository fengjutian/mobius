//! Search, grouping, selection, and versioned asynchronous results for quick picks.

use std::ops::Range;

use crate::{action::Direction, list_state::SelectionMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestToken(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickPickItem<Id> {
    pub id: Id,
    pub label: String,
    pub description: String,
    pub group: Option<String>,
    pub enabled: bool,
}

impl<Id> QuickPickItem<Id> {
    pub fn new(id: Id, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            description: String::new(),
            group: None,
            enabled: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickPickRow {
    Group(String),
    Item {
        source_index: usize,
        matched_label: Vec<Range<usize>>,
    },
    Create(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickPickAction<Id> {
    Choose(Id),
    SetSelected { id: Id, selected: bool },
    Create(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickPickStatus {
    Ready,
    Loading,
    Empty,
    Error(String),
}

#[derive(Clone, Debug)]
struct Match {
    source_index: usize,
    score: i32,
    ranges: Vec<Range<usize>>,
}

#[derive(Clone, Debug)]
pub struct QuickPickState<Id> {
    items: Vec<QuickPickItem<Id>>,
    rows: Vec<QuickPickRow>,
    mode: SelectionMode,
    selected: Vec<Id>,
    query: String,
    highlighted: Option<usize>,
    allow_create: bool,
    request_version: u64,
    status: QuickPickStatus,
}

impl<Id: Clone + Eq> QuickPickState<Id> {
    pub fn new(items: impl IntoIterator<Item = QuickPickItem<Id>>, mode: SelectionMode) -> Self {
        let mut state = Self {
            items: items.into_iter().collect(),
            rows: Vec::new(),
            mode,
            selected: Vec::new(),
            query: String::new(),
            highlighted: None,
            allow_create: false,
            request_version: 0,
            status: QuickPickStatus::Ready,
        };
        state.rebuild();
        state
    }

    pub fn items(&self) -> &[QuickPickItem<Id>] {
        &self.items
    }
    pub fn rows(&self) -> &[QuickPickRow] {
        &self.rows
    }
    pub fn selected(&self) -> &[Id] {
        &self.selected
    }
    pub fn query(&self) -> &str {
        &self.query
    }
    pub const fn highlighted(&self) -> Option<usize> {
        self.highlighted
    }
    pub fn status(&self) -> &QuickPickStatus {
        &self.status
    }

    pub fn set_allow_create(&mut self, allow: bool) {
        self.allow_create = allow;
        self.rebuild();
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.rebuild();
    }

    pub fn set_items(&mut self, items: impl IntoIterator<Item = QuickPickItem<Id>>) {
        let highlighted_id = self.highlighted_id();
        self.items = items.into_iter().collect();
        self.selected
            .retain(|id| self.items.iter().any(|item| item.enabled && item.id == *id));
        if self.mode == SelectionMode::Single {
            self.selected.truncate(1);
        }
        self.rebuild();
        self.restore_highlight(highlighted_id.as_ref());
    }

    /// Starts an asynchronous lookup and returns the only token allowed to
    /// apply its result. A later request invalidates all earlier tokens.
    pub fn begin_request(&mut self, query: impl Into<String>) -> RequestToken {
        self.request_version = self.request_version.wrapping_add(1).max(1);
        self.query = query.into();
        self.status = QuickPickStatus::Loading;
        self.rows.clear();
        self.highlighted = None;
        RequestToken(self.request_version)
    }

    pub fn apply_results(
        &mut self,
        token: RequestToken,
        items: impl IntoIterator<Item = QuickPickItem<Id>>,
    ) -> bool {
        if token.0 != self.request_version {
            return false;
        }
        self.set_items(items);
        true
    }

    pub fn apply_error(&mut self, token: RequestToken, message: impl Into<String>) -> bool {
        if token.0 != self.request_version {
            return false;
        }
        self.rows.clear();
        self.highlighted = None;
        self.status = QuickPickStatus::Error(message.into());
        true
    }

    pub fn move_highlight(&mut self, direction: Direction, page_size: usize) -> Option<usize> {
        let selectable = self.selectable_rows();
        if selectable.is_empty() {
            self.highlighted = None;
            return None;
        }
        let position = self
            .highlighted
            .and_then(|row| selectable.iter().position(|candidate| *candidate == row));
        let target = match direction {
            Direction::Start => 0,
            Direction::End => selectable.len() - 1,
            Direction::Previous | Direction::Up | Direction::Left => {
                position.unwrap_or(1).saturating_sub(1)
            }
            Direction::Next | Direction::Down | Direction::Right => {
                position.map_or(0, |p| (p + 1).min(selectable.len() - 1))
            }
            Direction::PageUp => position.unwrap_or(0).saturating_sub(page_size.max(1)),
            Direction::PageDown => {
                position.map_or(0, |p| (p + page_size.max(1)).min(selectable.len() - 1))
            }
        };
        self.highlighted = Some(selectable[target]);
        self.highlighted
    }

    pub fn choose_highlighted(&mut self) -> Option<QuickPickAction<Id>> {
        let row = self.highlighted?;
        match self.rows.get(row)?.clone() {
            QuickPickRow::Group(_) => None,
            QuickPickRow::Create(value) => Some(QuickPickAction::Create(value)),
            QuickPickRow::Item { source_index, .. } => {
                let item = self.items.get(source_index)?.clone();
                if !item.enabled {
                    return None;
                }
                if self.mode == SelectionMode::Single {
                    self.selected.clear();
                    self.selected.push(item.id.clone());
                    Some(QuickPickAction::Choose(item.id))
                } else if let Some(position) = self.selected.iter().position(|id| *id == item.id) {
                    self.selected.remove(position);
                    Some(QuickPickAction::SetSelected {
                        id: item.id,
                        selected: false,
                    })
                } else {
                    self.selected.push(item.id.clone());
                    Some(QuickPickAction::SetSelected {
                        id: item.id,
                        selected: true,
                    })
                }
            }
        }
    }

    fn rebuild(&mut self) {
        let highlighted_id = self.highlighted_id();
        self.rows.clear();
        let mut groups: Vec<Option<String>> = Vec::new();
        for item in &self.items {
            if !groups.contains(&item.group) {
                groups.push(item.group.clone());
            }
        }
        for group in groups {
            let mut matches: Vec<_> = self
                .items
                .iter()
                .enumerate()
                .filter_map(|(source_index, item)| {
                    if item.group != group {
                        return None;
                    }
                    let label_match = fuzzy_match(&item.label, &self.query);
                    let description_match = fuzzy_match(&item.description, &self.query);
                    match (label_match, description_match) {
                        (Some((score, ranges)), _) => Some(Match {
                            source_index,
                            score,
                            ranges,
                        }),
                        (None, Some((score, _))) => Some(Match {
                            source_index,
                            score: score - 5,
                            ranges: Vec::new(),
                        }),
                        _ => None,
                    }
                })
                .collect();
            matches.sort_by_key(|matched| (std::cmp::Reverse(matched.score), matched.source_index));
            if matches.is_empty() {
                continue;
            }
            if let Some(name) = group {
                self.rows.push(QuickPickRow::Group(name));
            }
            self.rows
                .extend(matches.into_iter().map(|matched| QuickPickRow::Item {
                    source_index: matched.source_index,
                    matched_label: matched.ranges,
                }));
        }
        let exact = self
            .items
            .iter()
            .any(|item| item.label.eq_ignore_ascii_case(&self.query));
        if self.allow_create && !self.query.trim().is_empty() && !exact {
            self.rows.push(QuickPickRow::Create(self.query.clone()));
        }
        self.status = if self.rows.is_empty() {
            QuickPickStatus::Empty
        } else {
            QuickPickStatus::Ready
        };
        self.highlighted = None;
        self.restore_highlight(highlighted_id.as_ref());
        if self.highlighted.is_none() {
            self.highlighted = self.selectable_rows().first().copied();
        }
    }

    fn selectable_rows(&self) -> Vec<usize> {
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(row, value)| match value {
                QuickPickRow::Create(_) => Some(row),
                QuickPickRow::Item { source_index, .. } if self.items[*source_index].enabled => {
                    Some(row)
                }
                _ => None,
            })
            .collect()
    }

    fn highlighted_id(&self) -> Option<Id> {
        let row = self.highlighted?;
        let QuickPickRow::Item { source_index, .. } = self.rows.get(row)? else {
            return None;
        };
        self.items.get(*source_index).map(|item| item.id.clone())
    }

    fn restore_highlight(&mut self, id: Option<&Id>) {
        let Some(id) = id else {
            return;
        };
        self.highlighted = self.rows.iter().position(|row| match row {
            QuickPickRow::Item { source_index, .. } => {
                self.items[*source_index].enabled && self.items[*source_index].id == *id
            }
            _ => false,
        });
    }
}

/// Returns a score and merged UTF-8 byte ranges for a subsequence match.
pub fn fuzzy_match(haystack: &str, needle: &str) -> Option<(i32, Vec<Range<usize>>)> {
    if needle.is_empty() {
        return Some((0, Vec::new()));
    }
    let mut search = 0;
    let mut positions = Vec::new();
    let mut score = 0;
    for wanted in needle.chars() {
        let wanted = wanted.to_lowercase().next().unwrap_or(wanted);
        let mut found = None;
        for (relative, candidate) in haystack[search..].char_indices() {
            if candidate.to_lowercase().next().unwrap_or(candidate) == wanted {
                found = Some((search + relative, candidate.len_utf8()));
                break;
            }
        }
        let (index, length) = found?;
        let gap = index.saturating_sub(search);
        score += 10 - gap.min(9) as i32;
        if index == 0
            || haystack[..index]
                .chars()
                .next_back()
                .is_some_and(|c| !c.is_alphanumeric())
        {
            score += 5;
        }
        positions.push(index..index + length);
        search = index + length;
    }
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for position in positions {
        if let Some(last) = ranges.last_mut()
            && last.end == position.start
        {
            last.end = position.end;
        } else {
            ranges.push(position);
        }
    }
    Some((score, ranges))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<QuickPickItem<u32>> {
        vec![
            QuickPickItem {
                id: 1,
                label: "Open File".into(),
                description: "workspace".into(),
                group: Some("Files".into()),
                enabled: true,
            },
            QuickPickItem {
                id: 2,
                label: "Open Folder".into(),
                description: "workspace".into(),
                group: Some("Files".into()),
                enabled: false,
            },
            QuickPickItem {
                id: 3,
                label: "Format Document".into(),
                description: "editor".into(),
                group: Some("Commands".into()),
                enabled: true,
            },
        ]
    }

    #[test]
    fn fuzzy_matching_returns_merged_utf8_ranges() {
        let (_, ranges) = fuzzy_match("打开文档", "开文").unwrap();
        assert_eq!(ranges, vec![3..9]);
        let (_, ranges) = fuzzy_match("Open File", "ope").unwrap();
        assert_eq!(ranges, vec![0..3]);
        assert_eq!(fuzzy_match("Open", "xyz"), None);
    }

    #[test]
    fn filtering_groups_rows_and_skips_disabled_navigation() {
        let mut state = QuickPickState::new(items(), SelectionMode::Single);
        state.set_query("of");
        assert!(matches!(state.rows()[0], QuickPickRow::Group(_)));
        assert_eq!(state.highlighted(), Some(1));
        assert_eq!(state.move_highlight(Direction::Down, 5), Some(1));
        assert_eq!(state.choose_highlighted(), Some(QuickPickAction::Choose(1)));
    }

    #[test]
    fn multiple_selection_and_create_return_semantic_actions() {
        let mut state = QuickPickState::new(items(), SelectionMode::Multiple);
        assert_eq!(
            state.choose_highlighted(),
            Some(QuickPickAction::SetSelected {
                id: 1,
                selected: true
            })
        );
        assert_eq!(
            state.choose_highlighted(),
            Some(QuickPickAction::SetSelected {
                id: 1,
                selected: false
            })
        );
        state.set_allow_create(true);
        state.set_query("New command");
        assert!(matches!(state.rows().last(), Some(QuickPickRow::Create(_))));
        state.move_highlight(Direction::End, 5);
        assert_eq!(
            state.choose_highlighted(),
            Some(QuickPickAction::Create("New command".into()))
        );
    }

    #[test]
    fn stale_async_results_and_errors_are_ignored() {
        let mut state = QuickPickState::new(items(), SelectionMode::Single);
        let old = state.begin_request("old");
        let current = state.begin_request("new");
        assert!(!state.apply_results(old, [QuickPickItem::new(9, "Stale")]));
        assert!(state.apply_results(current, [QuickPickItem::new(10, "New result")]));
        assert_eq!(state.items()[0].id, 10);
        assert!(!state.apply_error(old, "old failure"));
    }
}
