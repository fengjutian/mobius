//! Composite geometry for a quick-pick input, results list, and optional footer.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuickPickStyle {
    pub preferred_width: f32,
    pub margin: f32,
    pub top_offset: f32,
    pub padding: f32,
    pub input_height: f32,
    pub row_height: f32,
    pub footer_height: f32,
    pub gap: f32,
    pub max_visible_rows: usize,
}

impl Default for QuickPickStyle {
    fn default() -> Self {
        Self {
            preferred_width: 640.0,
            margin: 20.0,
            top_offset: 32.0,
            padding: 8.0,
            input_height: 36.0,
            row_height: 24.0,
            footer_height: 0.0,
            gap: 4.0,
            max_visible_rows: 10,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickPickHit {
    Input,
    Row(usize),
    Footer,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuickPickLayout {
    panel: [f32; 4],
    input: [f32; 4],
    rows: [f32; 4],
    footer: Option<[f32; 4]>,
    first_row: usize,
    visible_rows: usize,
    row_height: f32,
}

impl QuickPickLayout {
    pub fn new(
        viewport: [f32; 4],
        row_count: usize,
        first_row: usize,
        style: QuickPickStyle,
    ) -> Self {
        validate(viewport, style);
        let available_width = (viewport[2] - style.margin * 2.0).max(0.0);
        let width = style.preferred_width.min(available_width);
        let first_row = first_row.min(row_count);
        let remaining = row_count - first_row;
        let visible_rows = remaining.min(style.max_visible_rows);
        let footer_gap = if style.footer_height > 0.0 {
            style.gap
        } else {
            0.0
        };
        let content_height = style.input_height
            + if visible_rows > 0 { style.gap } else { 0.0 }
            + visible_rows as f32 * style.row_height
            + footer_gap
            + style.footer_height;
        let height = content_height + style.padding * 2.0;
        let panel = [
            viewport[0] + (viewport[2] - width) / 2.0,
            (viewport[1] + style.top_offset)
                .min((viewport[1] + viewport[3] - height).max(viewport[1])),
            width,
            height.min(viewport[3]),
        ];
        let inner_width = (width - style.padding * 2.0).max(0.0);
        let input = [
            panel[0] + style.padding,
            panel[1] + style.padding,
            inner_width,
            style.input_height,
        ];
        let rows_y = input[1] + input[3] + if visible_rows > 0 { style.gap } else { 0.0 };
        let rows = [
            input[0],
            rows_y,
            inner_width,
            visible_rows as f32 * style.row_height,
        ];
        let footer = (style.footer_height > 0.0).then_some([
            input[0],
            rows[1] + rows[3] + style.gap,
            inner_width,
            style.footer_height,
        ]);
        Self {
            panel,
            input,
            rows,
            footer,
            first_row,
            visible_rows,
            row_height: style.row_height,
        }
    }

    pub fn panel_bounds(self) -> [f32; 4] {
        self.panel
    }
    pub fn input_bounds(self) -> [f32; 4] {
        self.input
    }
    pub fn rows_bounds(self) -> [f32; 4] {
        self.rows
    }
    pub fn footer_bounds(self) -> Option<[f32; 4]> {
        self.footer
    }
    pub fn visible_range(self) -> std::ops::Range<usize> {
        self.first_row..self.first_row + self.visible_rows
    }
    pub fn row_bounds(self, row: usize) -> Option<[f32; 4]> {
        if !self.visible_range().contains(&row) {
            return None;
        }
        Some([
            self.rows[0],
            self.rows[1] + (row - self.first_row) as f32 * self.row_height,
            self.rows[2],
            self.row_height,
        ])
    }
    pub fn hit(self, point: [f32; 2]) -> Option<QuickPickHit> {
        assert!(point.into_iter().all(f32::is_finite));
        if contains(self.input, point) {
            return Some(QuickPickHit::Input);
        }
        if contains(self.rows, point) {
            let visible = ((point[1] - self.rows[1]) / self.row_height) as usize;
            return Some(QuickPickHit::Row(self.first_row + visible));
        }
        self.footer
            .filter(|bounds| contains(*bounds, point))
            .map(|_| QuickPickHit::Footer)
    }
}

fn validate(viewport: [f32; 4], style: QuickPickStyle) {
    assert!(viewport.into_iter().all(f32::is_finite));
    assert!(viewport[2] >= 0.0 && viewport[3] >= 0.0);
    for value in [
        style.preferred_width,
        style.margin,
        style.top_offset,
        style.padding,
        style.input_height,
        style.row_height,
        style.footer_height,
        style.gap,
    ] {
        assert!(value.is_finite() && value >= 0.0);
    }
    assert!(style.row_height > 0.0);
}

fn contains([x, y, width, height]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    px >= x && px < x + width && py >= y && py < y + height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composes_input_visible_rows_and_footer() {
        let layout = QuickPickLayout::new(
            [0.0, 0.0, 800.0, 600.0],
            20,
            4,
            QuickPickStyle {
                footer_height: 20.0,
                max_visible_rows: 3,
                ..Default::default()
            },
        );
        assert_eq!(layout.panel_bounds(), [80.0, 32.0, 640.0, 152.0]);
        assert_eq!(layout.visible_range(), 4..7);
        assert_eq!(layout.row_bounds(5), Some([88.0, 104.0, 624.0, 24.0]));
        assert_eq!(layout.row_bounds(3), None);
        assert_eq!(layout.hit([100.0, 60.0]), Some(QuickPickHit::Input));
        assert_eq!(layout.hit([100.0, 110.0]), Some(QuickPickHit::Row(5)));
        assert_eq!(layout.hit([100.0, 170.0]), Some(QuickPickHit::Footer));
    }

    #[test]
    fn clamps_width_position_and_first_row() {
        let layout = QuickPickLayout::new([10.0, 20.0, 180.0, 80.0], 2, 99, Default::default());
        assert_eq!(layout.panel_bounds(), [30.0, 48.0, 140.0, 52.0]);
        assert_eq!(layout.visible_range(), 2..2);
        assert_eq!(layout.hit([40.0, 80.0]), Some(QuickPickHit::Input));
    }
}
