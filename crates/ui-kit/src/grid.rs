//! Dependency-free row/column track sizing for small UI grids.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Track {
    Fixed(f32),
    Auto(f32),
    Fraction(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct GridLayout {
    columns: Vec<[f32; 2]>,
    rows: Vec<[f32; 2]>,
}

impl GridLayout {
    pub fn new(bounds: [f32; 4], columns: &[Track], rows: &[Track], gap: [f32; 2]) -> Self {
        validate_rect(bounds);
        assert!(gap.into_iter().all(|v| v.is_finite() && v >= 0.0));
        Self {
            columns: resolve(bounds[0], bounds[2], columns, gap[0]),
            rows: resolve(bounds[1], bounds[3], rows, gap[1]),
        }
    }

    pub fn column_span(&self, column: usize) -> Option<[f32; 2]> {
        self.columns.get(column).copied()
    }

    pub fn row_span(&self, row: usize) -> Option<[f32; 2]> {
        self.rows.get(row).copied()
    }

    /// Returns a cell spanning `column_span` columns and `row_span` rows.
    pub fn cell_bounds(
        &self,
        column: usize,
        row: usize,
        column_span: usize,
        row_span: usize,
    ) -> Option<[f32; 4]> {
        if column_span == 0 || row_span == 0 {
            return None;
        }
        let first_column = *self.columns.get(column)?;
        let last_column = *self.columns.get(column.checked_add(column_span - 1)?)?;
        let first_row = *self.rows.get(row)?;
        let last_row = *self.rows.get(row.checked_add(row_span - 1)?)?;
        Some([
            first_column[0],
            first_row[0],
            last_column[0] + last_column[1] - first_column[0],
            last_row[0] + last_row[1] - first_row[0],
        ])
    }
}

fn resolve(origin: f32, extent: f32, tracks: &[Track], gap: f32) -> Vec<[f32; 2]> {
    let gaps = gap * tracks.len().saturating_sub(1) as f32;
    let mut committed = 0.0;
    let mut fractions = 0.0;
    for track in tracks {
        match *track {
            Track::Fixed(value) | Track::Auto(value) => {
                assert!(value.is_finite() && value >= 0.0);
                committed += value;
            }
            Track::Fraction(value) => {
                assert!(value.is_finite() && value >= 0.0);
                fractions += value;
            }
        }
    }
    let remaining = (extent - gaps - committed).max(0.0);
    let mut cursor = origin;
    tracks
        .iter()
        .map(|track| {
            let size = match *track {
                Track::Fixed(value) | Track::Auto(value) => value,
                Track::Fraction(value) if fractions > 0.0 => remaining * value / fractions,
                Track::Fraction(_) => 0.0,
            };
            let span = [cursor, size];
            cursor += size + gap;
            span
        })
        .collect()
}

fn validate_rect(rect: [f32; 4]) {
    assert!(rect.into_iter().all(f32::is_finite));
    assert!(rect[2] >= 0.0 && rect[3] >= 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_auto_and_fraction_tracks_share_the_grid() {
        let grid = GridLayout::new(
            [10.0, 20.0, 300.0, 100.0],
            &[
                Track::Fixed(50.0),
                Track::Fraction(1.0),
                Track::Fraction(2.0),
            ],
            &[Track::Auto(24.0), Track::Fraction(1.0)],
            [5.0, 4.0],
        );
        assert_eq!(grid.column_span(1), Some([65.0, 80.0]));
        assert_eq!(grid.column_span(2), Some([150.0, 160.0]));
        assert_eq!(grid.row_span(1), Some([48.0, 72.0]));
        assert_eq!(
            grid.cell_bounds(1, 0, 2, 2),
            Some([65.0, 20.0, 245.0, 100.0])
        );
    }

    #[test]
    fn zero_span_and_out_of_range_cells_do_not_exist() {
        let grid = GridLayout::new(
            [0.0, 0.0, 10.0, 10.0],
            &[Track::Fraction(1.0)],
            &[],
            [0.0, 0.0],
        );
        assert_eq!(grid.cell_bounds(0, 0, 1, 1), None);
        assert_eq!(grid.cell_bounds(0, 0, 0, 1), None);
    }
}
