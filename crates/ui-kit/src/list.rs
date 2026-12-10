//! Fixed-height list virtualization and vertical scrollbar geometry.

use std::ops::Range;

#[derive(Clone, Copy, Debug)]
pub struct ListViewport {
    rows: usize,
    capacity: usize,
}

impl ListViewport {
    pub fn new(rows: usize, height: f32, row_height: f32) -> Self {
        assert!(row_height.is_finite() && row_height > 0.0);
        Self::with_capacity(rows, (height / row_height).floor() as usize)
    }

    /// Create a viewport when the number of rows that fit is already known.
    /// A capacity of zero is treated as one row.
    pub fn with_capacity(rows: usize, capacity: usize) -> Self {
        Self {
            rows,
            capacity: capacity.max(1),
        }
    }

    pub fn visible(self, first: usize) -> Range<usize> {
        let start = first.min(self.max_first());
        start..start.saturating_add(self.capacity).min(self.rows)
    }

    pub fn scroll(self, first: usize, delta: isize) -> usize {
        first
            .min(self.max_first())
            .saturating_add_signed(delta)
            .min(self.max_first())
    }

    pub fn reveal(self, first: usize, row: usize) -> usize {
        let visible = self.visible(first);
        if row < visible.start {
            row
        } else {
            visible
                .start
                .max(row.saturating_add(1).saturating_sub(self.capacity))
                .min(self.max_first())
        }
    }

    pub fn scrollbar(self, first: usize, height: f32) -> Option<Scrollbar> {
        let max_first = self.max_first();
        if max_first == 0 || !height.is_finite() || height <= 1.0 {
            return None;
        }
        let thumb_height = (height * self.capacity as f32 / self.rows as f32)
            .max(18.0)
            .min(height * 0.9);
        let travel = height - thumb_height;
        Some(Scrollbar {
            thumb_top: (first.min(max_first) as f32 / max_first as f32) * travel,
            thumb_height,
            travel,
            max_first,
        })
    }

    fn max_first(self) -> usize {
        self.rows.saturating_sub(self.capacity)
    }
}

pub struct Scrollbar {
    pub thumb_top: f32,
    pub thumb_height: f32,
    travel: f32,
    max_first: usize,
}

impl Scrollbar {
    /// Convert a thumb position, relative to the top of the track, to a row.
    pub fn first_at(&self, thumb_top: f32) -> usize {
        ((thumb_top / self.travel).clamp(0.0, 1.0) * self.max_first as f32).round() as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_end_keeps_the_last_page_visible() {
        let list = ListViewport::new(100, 200.0, 20.0);
        assert_eq!(list.visible(list.scroll(0, isize::MAX)), 90..100);
        assert_eq!(list.reveal(0, 50), 41);
        let bar = list.scrollbar(45, 200.0).unwrap();
        assert_eq!(bar.first_at(bar.thumb_top), 45);
        assert_eq!(bar.first_at(200.0), 90);
        assert!(
            ListViewport::new(3, 200.0, 20.0)
                .scrollbar(0, 200.0)
                .is_none()
        );
    }
}
