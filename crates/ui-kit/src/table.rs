//! Fixed-row virtual table geometry with resizable columns.

use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub struct TableLayout {
    bounds: [f32; 4],
    columns: Vec<f32>,
    header_height: f32,
    row_height: f32,
    row_count: usize,
}

impl TableLayout {
    pub fn new(
        bounds: [f32; 4],
        columns: Vec<f32>,
        header_height: f32,
        row_height: f32,
        row_count: usize,
    ) -> Self {
        assert!(bounds.into_iter().all(f32::is_finite));
        assert!(bounds[2] >= 0.0 && bounds[3] >= 0.0);
        assert!(columns.iter().all(|v| v.is_finite() && *v >= 0.0));
        assert!(header_height.is_finite() && header_height >= 0.0);
        assert!(row_height.is_finite() && row_height > 0.0);
        Self {
            bounds,
            columns,
            header_height,
            row_height,
            row_count,
        }
    }

    pub fn content_width(&self) -> f32 {
        self.columns.iter().sum()
    }
    pub fn header_bounds(&self) -> [f32; 4] {
        [
            self.bounds[0],
            self.bounds[1],
            self.bounds[2],
            self.header_height,
        ]
    }
    pub fn visible_rows(&self, scroll_y: f32) -> Range<usize> {
        let viewport = (self.bounds[3] - self.header_height).max(0.0);
        let max_scroll = (self.row_count as f32 * self.row_height - viewport).max(0.0);
        let scroll = scroll_y.clamp(0.0, max_scroll);
        let first = (scroll / self.row_height).floor() as usize;
        let count = (viewport / self.row_height).ceil() as usize
            + usize::from(scroll % self.row_height > 0.0);
        first.min(self.row_count)..(first + count).min(self.row_count)
    }
    pub fn cell_bounds(
        &self,
        row: usize,
        column: usize,
        scroll_y: f32,
        scroll_x: f32,
    ) -> Option<[f32; 4]> {
        if row >= self.row_count {
            return None;
        }
        let width = *self.columns.get(column)?;
        let x = self.bounds[0] + self.columns[..column].iter().sum::<f32>() - scroll_x.max(0.0);
        let y =
            self.bounds[1] + self.header_height + row as f32 * self.row_height - scroll_y.max(0.0);
        Some([x, y, width, self.row_height])
    }
    pub fn row_at(&self, point: [f32; 2], scroll_y: f32) -> Option<usize> {
        assert!(point.into_iter().all(f32::is_finite));
        let top = self.bounds[1] + self.header_height;
        if point[0] < self.bounds[0]
            || point[0] >= self.bounds[0] + self.bounds[2]
            || point[1] < top
            || point[1] >= self.bounds[1] + self.bounds[3]
        {
            return None;
        }
        let row = ((point[1] - top + scroll_y.max(0.0)) / self.row_height) as usize;
        (row < self.row_count).then_some(row)
    }
    pub fn resized_column(
        &self,
        column: usize,
        delta: f32,
        minimum: f32,
        maximum: f32,
    ) -> Option<f32> {
        assert!(
            delta.is_finite()
                && minimum.is_finite()
                && maximum.is_finite()
                && minimum >= 0.0
                && maximum >= minimum
        );
        self.columns
            .get(column)
            .map(|width| (*width + delta).clamp(minimum, maximum))
    }
    pub fn divider_at(&self, x: f32, scroll_x: f32, slop: f32) -> Option<usize> {
        assert!([x, scroll_x, slop].into_iter().all(f32::is_finite) && slop >= 0.0);
        let mut edge = self.bounds[0] - scroll_x.max(0.0);
        self.columns.iter().enumerate().find_map(|(index, width)| {
            edge += *width;
            ((x - edge).abs() <= slop).then_some(index)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_virtualizes_rows_and_maps_cells() {
        let table = TableLayout::new(
            [10.0, 20.0, 240.0, 124.0],
            vec![60.0, 100.0, 80.0],
            24.0,
            20.0,
            100,
        );
        assert_eq!(table.visible_rows(30.0), 1..7);
        assert_eq!(
            table.cell_bounds(2, 1, 30.0, 10.0),
            Some([60.0, 54.0, 100.0, 20.0])
        );
        assert_eq!(table.row_at([20.0, 55.0], 30.0), Some(2));
    }
    #[test]
    fn columns_resize_and_dividers_can_be_hit() {
        let table = TableLayout::new([0.0, 0.0, 200.0, 100.0], vec![80.0, 120.0], 20.0, 20.0, 2);
        assert_eq!(table.resized_column(0, -100.0, 40.0, 160.0), Some(40.0));
        assert_eq!(table.divider_at(82.0, 0.0, 2.0), Some(0));
    }
}
