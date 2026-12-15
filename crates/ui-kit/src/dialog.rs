//! Geometry for centered modal dialogs and end-aligned action rows.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogStyle {
    pub preferred_width: f32,
    pub max_width: f32,
    pub margin: f32,
    pub padding: f32,
    pub title_height: f32,
    pub footer_height: f32,
    pub section_gap: f32,
    pub action_gap: f32,
}

impl Default for DialogStyle {
    fn default() -> Self {
        Self {
            preferred_width: 480.0,
            max_width: 640.0,
            margin: 24.0,
            padding: 20.0,
            title_height: 28.0,
            footer_height: 32.0,
            section_gap: 16.0,
            action_gap: 8.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DialogLayout {
    panel: [f32; 4],
    title: [f32; 4],
    body: [f32; 4],
    footer: [f32; 4],
    actions: Vec<[f32; 4]>,
}

impl DialogLayout {
    /// Centers a dialog in `viewport`, shrinking the body before chrome.
    pub fn new(
        viewport: [f32; 4],
        preferred_body_height: f32,
        action_widths: &[f32],
        style: DialogStyle,
    ) -> Self {
        validate(viewport, preferred_body_height, action_widths, style);
        let available_width = (viewport[2] - style.margin * 2.0).max(0.0);
        let width = style
            .preferred_width
            .min(style.max_width)
            .min(available_width);
        let fixed_height = style.padding * 2.0
            + style.title_height
            + style.section_gap * 2.0
            + style.footer_height;
        let available_height = (viewport[3] - style.margin * 2.0).max(0.0);
        let body_height = preferred_body_height.min((available_height - fixed_height).max(0.0));
        let height = (fixed_height + body_height).min(viewport[3]);
        let panel = [
            viewport[0] + (viewport[2] - width) / 2.0,
            viewport[1] + (viewport[3] - height) / 2.0,
            width,
            height,
        ];
        let inner_x = panel[0] + style.padding;
        let inner_width = (panel[2] - style.padding * 2.0).max(0.0);
        let title = [
            inner_x,
            panel[1] + style.padding,
            inner_width,
            style.title_height,
        ];
        let body = [
            inner_x,
            title[1] + title[3] + style.section_gap,
            inner_width,
            body_height,
        ];
        let footer = [
            inner_x,
            body[1] + body[3] + style.section_gap,
            inner_width,
            style.footer_height,
        ];
        let total_actions = action_widths.iter().sum::<f32>()
            + style.action_gap * action_widths.len().saturating_sub(1) as f32;
        let mut x = footer[0] + (footer[2] - total_actions).max(0.0);
        let actions = action_widths
            .iter()
            .map(|width| {
                let bounds = [x, footer[1], *width, footer[3]];
                x += *width + style.action_gap;
                bounds
            })
            .collect();
        Self {
            panel,
            title,
            body,
            footer,
            actions,
        }
    }

    pub fn panel_bounds(&self) -> [f32; 4] {
        self.panel
    }
    pub fn title_bounds(&self) -> [f32; 4] {
        self.title
    }
    pub fn body_bounds(&self) -> [f32; 4] {
        self.body
    }
    pub fn footer_bounds(&self) -> [f32; 4] {
        self.footer
    }
    pub fn action_bounds(&self, index: usize) -> Option<[f32; 4]> {
        self.actions.get(index).copied()
    }
    pub fn action_at(&self, point: [f32; 2]) -> Option<usize> {
        assert!(point.into_iter().all(f32::is_finite));
        self.actions
            .iter()
            .position(|bounds| contains(*bounds, point))
    }
}

fn validate(viewport: [f32; 4], body: f32, actions: &[f32], style: DialogStyle) {
    assert!(viewport.into_iter().all(f32::is_finite));
    assert!(viewport[2] >= 0.0 && viewport[3] >= 0.0);
    assert!(body.is_finite() && body >= 0.0);
    assert!(
        actions
            .iter()
            .all(|value| value.is_finite() && *value >= 0.0)
    );
    for value in [
        style.preferred_width,
        style.max_width,
        style.margin,
        style.padding,
        style.title_height,
        style.footer_height,
        style.section_gap,
        style.action_gap,
    ] {
        assert!(value.is_finite() && value >= 0.0);
    }
}

fn contains([x, y, width, height]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    px >= x && px < x + width && py >= y && py < y + height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_centers_sections_and_end_aligns_actions() {
        let layout = DialogLayout::new(
            [0.0, 0.0, 800.0, 600.0],
            160.0,
            &[80.0, 96.0],
            Default::default(),
        );
        assert_eq!(layout.panel_bounds(), [160.0, 154.0, 480.0, 292.0]);
        assert_eq!(layout.title_bounds(), [180.0, 174.0, 440.0, 28.0]);
        assert_eq!(layout.body_bounds(), [180.0, 218.0, 440.0, 160.0]);
        assert_eq!(layout.action_bounds(0), Some([436.0, 394.0, 80.0, 32.0]));
        assert_eq!(layout.action_bounds(1), Some([524.0, 394.0, 96.0, 32.0]));
        assert_eq!(layout.action_at([550.0, 410.0]), Some(1));
    }

    #[test]
    fn body_shrinks_to_keep_dialog_inside_a_small_viewport() {
        let layout = DialogLayout::new([10.0, 20.0, 240.0, 180.0], 500.0, &[], Default::default());
        assert_eq!(layout.panel_bounds(), [34.0, 44.0, 192.0, 132.0]);
        assert_eq!(layout.body_bounds()[3], 0.0);
        assert_eq!(layout.action_at([0.0, 0.0]), None);
    }
}
