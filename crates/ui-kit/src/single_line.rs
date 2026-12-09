//! Horizontal layout for a clipped single-line input.

use crate::LineMetrics;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SingleLineLayout {
    /// Text origin relative to the left edge of the input viewport.
    pub text_x: f32,
    /// Width of the full text run, including the space reserved for the caret.
    pub text_width: f32,
    /// Caret position relative to the left edge of the input viewport.
    pub caret_x: f32,
}

impl SingleLineLayout {
    pub fn new(metrics: &LineMetrics, caret_byte: usize, viewport_width: f32) -> Self {
        let caret = metrics.offset_at(caret_byte);
        let scroll = (caret - (viewport_width - 1.0).max(0.0)).max(0.0);
        Self {
            text_x: -scroll,
            text_width: (metrics.width + 1.0).max(viewport_width),
            caret_x: caret - scroll,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MonospaceMeasurer, TextMeasurer};

    #[test]
    fn long_text_scrolls_to_the_caret_without_shrinking_the_run() {
        let metrics = MonospaceMeasurer::new(8.0).measure("搜索文档", 13.0);
        let end = SingleLineLayout::new(&metrics, "搜索文档".len(), 20.0);
        assert_eq!(end.text_x, -13.0);
        assert_eq!(end.caret_x, 19.0);
        assert_eq!(end.text_width, 33.0);

        let middle = SingleLineLayout::new(&metrics, "搜".len(), 20.0);
        assert_eq!(middle.text_x, 0.0);
        assert_eq!(middle.caret_x, 8.0);
    }
}
