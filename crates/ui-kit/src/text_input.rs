//! Geometry for a single-line text input, including selection and trailing actions.

use crate::{LineMetrics, single_line::SingleLineLayout};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextInputHit {
    Text,
    TrailingAction,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextInputLayout {
    bounds: [f32; 4],
    text_viewport: [f32; 4],
    trailing_action: Option<[f32; 4]>,
    line: SingleLineLayout,
    baseline_y: f32,
}

impl TextInputLayout {
    /// Lays out a measured line inside `[x, y, width, height]` bounds.
    ///
    /// `padding` is `[horizontal, vertical]`. A trailing action reserves a
    /// square whose side is `trailing_extent`, separated from text by `gap`.
    pub fn new(
        bounds: [f32; 4],
        metrics: &LineMetrics,
        caret_byte: usize,
        line_height: f32,
        padding: [f32; 2],
        trailing_extent: Option<f32>,
        gap: f32,
    ) -> Self {
        validate(bounds, line_height, padding, trailing_extent, gap);
        let reserved = trailing_extent.map_or(0.0, |extent| extent + gap);
        let text_width = (bounds[2] - padding[0] * 2.0 - reserved).max(0.0);
        let text_viewport = [
            bounds[0] + padding[0],
            bounds[1] + padding[1],
            text_width,
            (bounds[3] - padding[1] * 2.0).max(0.0),
        ];
        let trailing_action = trailing_extent.map(|extent| {
            [
                bounds[0] + bounds[2] - padding[0] - extent,
                bounds[1] + (bounds[3] - extent) / 2.0,
                extent,
                extent,
            ]
        });
        let line = SingleLineLayout::new(metrics, caret_byte, text_width);
        let baseline_y = text_viewport[1] + (text_viewport[3] - line_height) / 2.0;
        Self {
            bounds,
            text_viewport,
            trailing_action,
            line,
            baseline_y,
        }
    }

    pub fn bounds(self) -> [f32; 4] {
        self.bounds
    }

    /// Clip rectangle for text, placeholder, selection, and caret painting.
    pub fn text_viewport(self) -> [f32; 4] {
        self.text_viewport
    }

    pub fn trailing_action_bounds(self) -> Option<[f32; 4]> {
        self.trailing_action
    }

    pub fn text_origin(self) -> [f32; 2] {
        [self.text_viewport[0] + self.line.text_x, self.baseline_y]
    }

    pub fn caret_rect(self, caret_width: f32, line_height: f32) -> [f32; 4] {
        assert!(caret_width.is_finite() && caret_width >= 0.0);
        assert!(line_height.is_finite() && line_height >= 0.0);
        [
            self.text_viewport[0] + self.line.caret_x,
            self.baseline_y,
            caret_width,
            line_height,
        ]
    }

    /// Returns a clipped selection rectangle for a UTF-8 byte range.
    pub fn selection_rect(
        self,
        metrics: &LineMetrics,
        selection: std::ops::Range<usize>,
        line_height: f32,
    ) -> Option<[f32; 4]> {
        assert!(line_height.is_finite() && line_height >= 0.0);
        let start = metrics.offset_at(selection.start.min(selection.end));
        let end = metrics.offset_at(selection.start.max(selection.end));
        if start == end || self.text_viewport[2] == 0.0 {
            return None;
        }
        let left = (self.text_viewport[0] + self.line.text_x + start).max(self.text_viewport[0]);
        let right = (self.text_viewport[0] + self.line.text_x + end)
            .min(self.text_viewport[0] + self.text_viewport[2]);
        (right > left).then_some([left, self.baseline_y, right - left, line_height])
    }

    pub fn hit(self, point: [f32; 2]) -> Option<TextInputHit> {
        assert!(point.into_iter().all(f32::is_finite));
        if self
            .trailing_action
            .is_some_and(|bounds| contains(bounds, point))
        {
            Some(TextInputHit::TrailingAction)
        } else if contains(self.text_viewport, point) {
            Some(TextInputHit::Text)
        } else {
            None
        }
    }
}

fn validate(
    bounds: [f32; 4],
    line_height: f32,
    padding: [f32; 2],
    trailing_extent: Option<f32>,
    gap: f32,
) {
    assert!(bounds.into_iter().all(f32::is_finite));
    assert!(bounds[2] >= 0.0 && bounds[3] >= 0.0);
    assert!(line_height.is_finite() && line_height >= 0.0);
    assert!(
        padding
            .into_iter()
            .all(|value| value.is_finite() && value >= 0.0)
    );
    assert!(trailing_extent.is_none_or(|value| value.is_finite() && value >= 0.0));
    assert!(gap.is_finite() && gap >= 0.0);
}

fn contains([x, y, width, height]: [f32; 4], [point_x, point_y]: [f32; 2]) -> bool {
    point_x >= x && point_x < x + width && point_y >= y && point_y < y + height
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MonospaceMeasurer, TextMeasurer};

    #[test]
    fn trailing_action_reserves_text_space_and_wins_hit_testing() {
        let metrics = MonospaceMeasurer::new(8.0).measure("abcdefgh", 13.0);
        let layout = TextInputLayout::new(
            [10.0, 20.0, 100.0, 32.0],
            &metrics,
            8,
            16.0,
            [8.0, 4.0],
            Some(16.0),
            4.0,
        );
        assert_eq!(layout.text_viewport(), [18.0, 24.0, 64.0, 24.0]);
        assert_eq!(
            layout.trailing_action_bounds(),
            Some([86.0, 28.0, 16.0, 16.0])
        );
        assert_eq!(layout.hit([20.0, 30.0]), Some(TextInputHit::Text));
        assert_eq!(layout.hit([90.0, 30.0]), Some(TextInputHit::TrailingAction));
        assert_eq!(layout.hit([10.0, 20.0]), None);
    }

    #[test]
    fn caret_and_selection_follow_the_scrolled_text_run() {
        let metrics = MonospaceMeasurer::new(8.0).measure("abcdefgh", 13.0);
        let layout = TextInputLayout::new(
            [0.0, 0.0, 48.0, 24.0],
            &metrics,
            8,
            16.0,
            [4.0, 2.0],
            None,
            0.0,
        );
        assert_eq!(layout.text_origin(), [-21.0, 4.0]);
        assert_eq!(layout.caret_rect(1.0, 16.0), [43.0, 4.0, 1.0, 16.0]);
        assert_eq!(
            layout.selection_rect(&metrics, 4..8, 16.0),
            Some([11.0, 4.0, 32.0, 16.0])
        );
        assert_eq!(layout.selection_rect(&metrics, 2..2, 16.0), None);
    }
}
