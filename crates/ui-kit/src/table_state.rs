//! Stable row/column state for sorting, selection, resizing, and cell editing.

use crate::{action::Direction, list_state::SelectionMode, text_field::TextFieldState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortKey<ColumnId> {
    pub column: ColumnId,
    pub direction: SortDirection,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableColumn<ColumnId> {
    pub id: ColumnId,
    pub width: f32,
    pub minimum: f32,
    pub maximum: f32,
    pub sortable: bool,
    pub pinned: bool,
}

impl<ColumnId> TableColumn<ColumnId> {
    pub fn new(id: ColumnId, width: f32) -> Self {
        assert!(width.is_finite() && width >= 0.0);
        Self {
            id,
            width,
            minimum: 24.0,
            maximum: f32::MAX,
            sortable: true,
            pinned: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRow<RowId> {
    pub id: RowId,
    pub enabled: bool,
}

impl<RowId> TableRow<RowId> {
    pub const fn new(id: RowId) -> Self {
        Self { id, enabled: true }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableAction<RowId, ColumnId> {
    SortChanged(Vec<SortKey<ColumnId>>),
    CommitCell {
        row: RowId,
        column: ColumnId,
        value: String,
    },
    CancelCell {
        row: RowId,
        column: ColumnId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CellEdit<RowId, ColumnId> {
    row: RowId,
    column: ColumnId,
    field: TextFieldState,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableState<RowId, ColumnId> {
    rows: Vec<TableRow<RowId>>,
    columns: Vec<TableColumn<ColumnId>>,
    mode: SelectionMode,
    selected: Vec<RowId>,
    cursor: Option<usize>,
    anchor: Option<usize>,
    sort: Vec<SortKey<ColumnId>>,
    editing: Option<CellEdit<RowId, ColumnId>>,
}

impl<RowId: Clone + Eq, ColumnId: Clone + Eq> TableState<RowId, ColumnId> {
    pub fn new(
        rows: impl IntoIterator<Item = TableRow<RowId>>,
        columns: impl IntoIterator<Item = TableColumn<ColumnId>>,
        mode: SelectionMode,
    ) -> Self {
        let mut state = Self {
            rows: Vec::new(),
            columns: Vec::new(),
            mode,
            selected: Vec::new(),
            cursor: None,
            anchor: None,
            sort: Vec::new(),
            editing: None,
        };
        state.set_columns(columns);
        state.set_rows(rows);
        state
    }

    pub fn rows(&self) -> &[TableRow<RowId>] {
        &self.rows
    }
    pub fn columns(&self) -> &[TableColumn<ColumnId>] {
        &self.columns
    }
    pub fn selected(&self) -> &[RowId] {
        &self.selected
    }
    pub const fn cursor(&self) -> Option<usize> {
        self.cursor
    }
    pub fn sort(&self) -> &[SortKey<ColumnId>] {
        &self.sort
    }
    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }
    pub fn edit_field(&self) -> Option<&TextFieldState> {
        self.editing.as_ref().map(|edit| &edit.field)
    }
    pub fn edit_field_mut(&mut self) -> Option<&mut TextFieldState> {
        self.editing.as_mut().map(|edit| &mut edit.field)
    }

    pub fn set_rows(&mut self, rows: impl IntoIterator<Item = TableRow<RowId>>) {
        let cursor_id = self
            .cursor
            .and_then(|index| self.rows.get(index))
            .map(|row| row.id.clone());
        let anchor_id = self
            .anchor
            .and_then(|index| self.rows.get(index))
            .map(|row| row.id.clone());
        self.rows = rows.into_iter().collect();
        self.selected
            .retain(|id| self.rows.iter().any(|row| row.enabled && row.id == *id));
        if self.mode == SelectionMode::Single {
            self.selected.truncate(1);
        }
        self.cursor = cursor_id.and_then(|id| self.enabled_row_index(&id));
        self.anchor = anchor_id.and_then(|id| self.enabled_row_index(&id));
        if self
            .editing
            .as_ref()
            .is_some_and(|edit| self.enabled_row_index(&edit.row).is_none())
        {
            self.editing = None;
        }
    }

    pub fn set_columns(&mut self, columns: impl IntoIterator<Item = TableColumn<ColumnId>>) {
        let mut unique = Vec::new();
        for mut column in columns {
            assert!(column.minimum.is_finite() && column.minimum >= 0.0);
            assert!(column.maximum.is_finite() && column.maximum >= column.minimum);
            assert!(column.width.is_finite());
            column.width = column.width.clamp(column.minimum, column.maximum);
            if !unique
                .iter()
                .any(|existing: &TableColumn<ColumnId>| existing.id == column.id)
            {
                unique.push(column);
            }
        }
        self.columns = unique;
        let sortable: Vec<_> = self
            .columns
            .iter()
            .filter(|column| column.sortable)
            .map(|column| column.id.clone())
            .collect();
        self.sort.retain(|key| sortable.contains(&key.column));
        if self
            .editing
            .as_ref()
            .is_some_and(|edit| self.column(&edit.column).is_none())
        {
            self.editing = None;
        }
        self.normalize_pinned_order();
    }

    pub fn click_row(&mut self, index: usize, extend: bool, toggle: bool) -> bool {
        if !self.rows.get(index).is_some_and(|row| row.enabled) {
            return false;
        }
        let before = self.selected.clone();
        if self.mode == SelectionMode::Multiple && extend {
            let anchor = self.anchor.or(self.cursor).unwrap_or(index);
            self.select_range(anchor, index);
        } else if self.mode == SelectionMode::Multiple && toggle {
            let id = self.rows[index].id.clone();
            if let Some(position) = self.selected.iter().position(|selected| *selected == id) {
                self.selected.remove(position);
            } else {
                self.selected.push(id);
            }
            self.anchor = Some(index);
        } else {
            self.selected.clear();
            self.selected.push(self.rows[index].id.clone());
            self.anchor = Some(index);
        }
        self.cursor = Some(index);
        self.selected != before
    }

    pub fn select_all(&mut self) -> bool {
        if self.mode != SelectionMode::Multiple {
            return false;
        }
        let next: Vec<_> = self
            .rows
            .iter()
            .filter(|row| row.enabled)
            .map(|row| row.id.clone())
            .collect();
        let changed = self.selected != next;
        self.selected = next;
        changed
    }

    pub fn move_cursor(
        &mut self,
        direction: Direction,
        extend: bool,
        page_size: usize,
    ) -> Option<usize> {
        let enabled: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| row.enabled.then_some(index))
            .collect();
        if enabled.is_empty() {
            self.cursor = None;
            return None;
        }
        let position = self
            .cursor
            .and_then(|cursor| enabled.iter().position(|index| *index == cursor));
        let target = match direction {
            Direction::Start => 0,
            Direction::End => enabled.len() - 1,
            Direction::Previous | Direction::Up | Direction::Left => {
                position.unwrap_or(1).saturating_sub(1)
            }
            Direction::Next | Direction::Down | Direction::Right => {
                position.map_or(0, |p| (p + 1).min(enabled.len() - 1))
            }
            Direction::PageUp => position.unwrap_or(0).saturating_sub(page_size.max(1)),
            Direction::PageDown => {
                position.map_or(0, |p| (p + page_size.max(1)).min(enabled.len() - 1))
            }
        };
        let row = enabled[target];
        if self.mode == SelectionMode::Multiple && extend {
            let anchor = self.anchor.or(self.cursor).unwrap_or(row);
            self.select_range(anchor, row);
        } else {
            self.selected.clear();
            self.selected.push(self.rows[row].id.clone());
            self.anchor = Some(row);
        }
        self.cursor = Some(row);
        self.cursor
    }

    /// Cycles none -> ascending -> descending -> none. Without `additive`, all
    /// other sort keys are removed first.
    pub fn toggle_sort(
        &mut self,
        column: &ColumnId,
        additive: bool,
    ) -> Option<TableAction<RowId, ColumnId>> {
        if !self.column(column).is_some_and(|value| value.sortable) {
            return None;
        }
        let current = self.sort.iter().position(|key| key.column == *column);
        let next = current.map(|index| self.sort[index].direction);
        if !additive {
            self.sort.clear();
        }
        if let Some(index) = self.sort.iter().position(|key| key.column == *column) {
            self.sort.remove(index);
        }
        match next {
            None => self.sort.push(SortKey {
                column: column.clone(),
                direction: SortDirection::Ascending,
            }),
            Some(SortDirection::Ascending) => self.sort.push(SortKey {
                column: column.clone(),
                direction: SortDirection::Descending,
            }),
            Some(SortDirection::Descending) => {}
        }
        Some(TableAction::SortChanged(self.sort.clone()))
    }

    pub fn resize_column(&mut self, column: &ColumnId, delta: f32) -> Option<f32> {
        assert!(delta.is_finite());
        let column = self.column_mut(column)?;
        column.width = (column.width + delta).clamp(column.minimum, column.maximum);
        Some(column.width)
    }

    pub fn set_pinned(&mut self, column: &ColumnId, pinned: bool) -> bool {
        let Some(value) = self.column_mut(column) else {
            return false;
        };
        if value.pinned == pinned {
            return false;
        }
        value.pinned = pinned;
        self.normalize_pinned_order();
        true
    }

    /// Reorders within the pinned or unpinned region. Cross-region movement is
    /// rejected; pin/unpin explicitly before moving across that boundary.
    pub fn reorder_column(&mut self, column: &ColumnId, before: Option<&ColumnId>) -> bool {
        let Some(from) = self.columns.iter().position(|value| value.id == *column) else {
            return false;
        };
        let pinned = self.columns[from].pinned;
        let target = match before {
            Some(id) => {
                let Some(index) = self.columns.iter().position(|value| value.id == *id) else {
                    return false;
                };
                if self.columns[index].pinned != pinned {
                    return false;
                }
                index
            }
            None => self
                .columns
                .iter()
                .rposition(|value| value.pinned == pinned)
                .map_or(from, |index| index + 1),
        };
        let value = self.columns.remove(from);
        let adjusted = if from < target {
            target.saturating_sub(1)
        } else {
            target
        };
        self.columns.insert(adjusted.min(self.columns.len()), value);
        from != adjusted
    }

    pub fn begin_edit(&mut self, row: &RowId, column: &ColumnId, value: impl Into<String>) -> bool {
        if self.enabled_row_index(row).is_none() || self.column(column).is_none() {
            return false;
        }
        self.editing = Some(CellEdit {
            row: row.clone(),
            column: column.clone(),
            field: TextFieldState::new(value),
        });
        true
    }

    pub fn commit_edit(&mut self) -> Option<TableAction<RowId, ColumnId>> {
        let edit = self.editing.take()?;
        Some(TableAction::CommitCell {
            row: edit.row,
            column: edit.column,
            value: edit.field.text().to_owned(),
        })
    }

    pub fn cancel_edit(&mut self) -> Option<TableAction<RowId, ColumnId>> {
        let edit = self.editing.take()?;
        Some(TableAction::CancelCell {
            row: edit.row,
            column: edit.column,
        })
    }

    fn select_range(&mut self, anchor: usize, head: usize) {
        self.selected.clear();
        for row in self
            .rows
            .get(anchor.min(head)..=anchor.max(head))
            .into_iter()
            .flatten()
            .filter(|row| row.enabled)
        {
            self.selected.push(row.id.clone());
        }
        self.anchor = Some(anchor);
    }

    fn normalize_pinned_order(&mut self) {
        self.columns.sort_by_key(|column| !column.pinned);
    }

    fn enabled_row_index(&self, id: &RowId) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.enabled && row.id == *id)
    }
    fn column(&self, id: &ColumnId) -> Option<&TableColumn<ColumnId>> {
        self.columns.iter().find(|column| column.id == *id)
    }
    fn column_mut(&mut self, id: &ColumnId) -> Option<&mut TableColumn<ColumnId>> {
        self.columns.iter_mut().find(|column| column.id == *id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> TableState<u32, &'static str> {
        let mut name = TableColumn::new("name", 120.0);
        name.minimum = 60.0;
        name.maximum = 180.0;
        let mut status = TableColumn::new("status", 80.0);
        status.sortable = false;
        TableState::new(
            [
                TableRow::new(1),
                TableRow {
                    id: 2,
                    enabled: false,
                },
                TableRow::new(3),
                TableRow::new(4),
            ],
            [name, status],
            SelectionMode::Multiple,
        )
    }

    #[test]
    fn row_navigation_and_range_selection_skip_disabled_rows() {
        let mut table = state();
        assert!(table.click_row(0, false, false));
        assert_eq!(table.move_cursor(Direction::PageDown, true, 2), Some(3));
        assert_eq!(table.selected(), &[1, 3, 4]);
        assert!(!table.select_all());
        assert_eq!(table.selected(), &[1, 3, 4]);
    }

    #[test]
    fn sorting_cycles_and_supports_multiple_keys() {
        let mut table = state();
        assert_eq!(
            table.toggle_sort(&"name", false),
            Some(TableAction::SortChanged(vec![SortKey {
                column: "name",
                direction: SortDirection::Ascending
            }]))
        );
        assert_eq!(
            table.toggle_sort(&"name", true),
            Some(TableAction::SortChanged(vec![SortKey {
                column: "name",
                direction: SortDirection::Descending
            }]))
        );
        assert_eq!(
            table.toggle_sort(&"name", true),
            Some(TableAction::SortChanged(vec![]))
        );
        assert_eq!(table.toggle_sort(&"status", false), None);
    }

    #[test]
    fn columns_resize_pin_and_reorder_within_regions() {
        let mut table = state();
        assert_eq!(table.resize_column(&"name", -100.0), Some(60.0));
        assert!(table.set_pinned(&"status", true));
        assert_eq!(table.columns()[0].id, "status");
        assert!(!table.reorder_column(&"name", Some(&"status")));
        assert!(table.set_pinned(&"name", true));
        assert!(table.reorder_column(&"name", Some(&"status")));
        assert_eq!(table.columns()[0].id, "name");
    }

    #[test]
    fn cell_edit_uses_text_field_and_returns_commit_or_cancel_actions() {
        let mut table = state();
        assert!(table.begin_edit(&1, &"name", "old"));
        table.edit_field_mut().unwrap().select_all();
        table.edit_field_mut().unwrap().insert("new");
        assert_eq!(
            table.commit_edit(),
            Some(TableAction::CommitCell {
                row: 1,
                column: "name",
                value: "new".into()
            })
        );
        assert!(table.begin_edit(&3, &"name", "value"));
        assert_eq!(
            table.cancel_edit(),
            Some(TableAction::CancelCell {
                row: 3,
                column: "name"
            })
        );
    }

    #[test]
    fn refresh_preserves_stable_selection_and_cancels_missing_edits() {
        let mut table = state();
        table.click_row(2, false, false);
        table.begin_edit(&3, &"name", "value");
        table.set_rows([TableRow::new(4), TableRow::new(3)]);
        assert_eq!(table.selected(), &[3]);
        assert_eq!(table.cursor(), Some(1));
        table.set_rows([TableRow::new(4)]);
        assert!(!table.is_editing());
    }
}
