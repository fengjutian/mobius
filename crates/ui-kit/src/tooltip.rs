//! Viewport-aware placement for tooltips around an anchor rectangle.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TooltipPlacement {
    Above,
    #[default]
    Below,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipLayout {
    bounds: [f32; 4],
    placement: TooltipPlacement,
    arrow_tip: [f32; 2],
}

impl TooltipLayout {
    /// Places a tooltip, trying `preferred` and then its opposite side.
    pub fn new(
        anchor: [f32; 4],
        size: [f32; 2],
        viewport: [f32; 4],
        preferred: TooltipPlacement,
        gap: f32,
        margin: f32,
    ) -> Self {
        validate(anchor, size, viewport, gap, margin);
        let opposite = match preferred {
            TooltipPlacement::Above => TooltipPlacement::Below,
            TooltipPlacement::Below => TooltipPlacement::Above,
            TooltipPlacement::Left => TooltipPlacement::Right,
            TooltipPlacement::Right => TooltipPlacement::Left,
        };
        let placement = if fits(raw_bounds(anchor, size, preferred, gap), viewport, margin) {
            preferred
        } else if fits(raw_bounds(anchor, size, opposite, gap), viewport, margin) {
            opposite
        } else {
            preferred
        };
        let raw = raw_bounds(anchor, size, placement, gap);
        let min_x = viewport[0] + margin;
        let min_y = viewport[1] + margin;
        let max_x = (viewport[0] + viewport[2] - margin - size[0]).max(min_x);
        let max_y = (viewport[1] + viewport[3] - margin - size[1]).max(min_y);
        let bounds = [
            raw[0].clamp(min_x, max_x),
            raw[1].clamp(min_y, max_y),
            size[0].min((viewport[2] - margin * 2.0).max(0.0)),
            size[1].min((viewport[3] - margin * 2.0).max(0.0)),
        ];
        let anchor_center = [anchor[0] + anchor[2] / 2.0, anchor[1] + anchor[3] / 2.0];
        let arrow_tip = match placement {
            TooltipPlacement::Above => [anchor_center[0], bounds[1] + bounds[3]],
            TooltipPlacement::Below => [anchor_center[0], bounds[1]],
            TooltipPlacement::Left => [bounds[0] + bounds[2], anchor_center[1]],
            TooltipPlacement::Right => [bounds[0], anchor_center[1]],
        };
        Self {
            bounds,
            placement,
            arrow_tip,
        }
    }

    pub fn bounds(self) -> [f32; 4] {
        self.bounds
    }
    pub fn placement(self) -> TooltipPlacement {
        self.placement
    }
    pub fn arrow_tip(self) -> [f32; 2] {
        self.arrow_tip
    }
}

fn raw_bounds(anchor: [f32; 4], size: [f32; 2], placement: TooltipPlacement, gap: f32) -> [f32; 4] {
    match placement {
        TooltipPlacement::Above => [
            anchor[0] + (anchor[2] - size[0]) / 2.0,
            anchor[1] - gap - size[1],
            size[0],
            size[1],
        ],
        TooltipPlacement::Below => [
            anchor[0] + (anchor[2] - size[0]) / 2.0,
            anchor[1] + anchor[3] + gap,
            size[0],
            size[1],
        ],
        TooltipPlacement::Left => [
            anchor[0] - gap - size[0],
            anchor[1] + (anchor[3] - size[1]) / 2.0,
            size[0],
            size[1],
        ],
        TooltipPlacement::Right => [
            anchor[0] + anchor[2] + gap,
            anchor[1] + (anchor[3] - size[1]) / 2.0,
            size[0],
            size[1],
        ],
    }
}

fn fits(rect: [f32; 4], viewport: [f32; 4], margin: f32) -> bool {
    rect[0] >= viewport[0] + margin
        && rect[1] >= viewport[1] + margin
        && rect[0] + rect[2] <= viewport[0] + viewport[2] - margin
        && rect[1] + rect[3] <= viewport[1] + viewport[3] - margin
}

fn validate(anchor: [f32; 4], size: [f32; 2], viewport: [f32; 4], gap: f32, margin: f32) {
    assert!(
        anchor
            .into_iter()
            .chain(size)
            .chain(viewport)
            .all(f32::is_finite)
    );
    assert!(anchor[2] >= 0.0 && anchor[3] >= 0.0 && size[0] >= 0.0 && size[1] >= 0.0);
    assert!(viewport[2] >= 0.0 && viewport[3] >= 0.0);
    assert!(gap.is_finite() && gap >= 0.0 && margin.is_finite() && margin >= 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_flips_when_the_preferred_side_does_not_fit() {
        let layout = TooltipLayout::new(
            [80.0, 82.0, 20.0, 12.0],
            [80.0, 30.0],
            [0.0, 0.0, 200.0, 100.0],
            TooltipPlacement::Below,
            4.0,
            8.0,
        );
        assert_eq!(layout.placement(), TooltipPlacement::Above);
        assert_eq!(layout.bounds(), [50.0, 48.0, 80.0, 30.0]);
        assert_eq!(layout.arrow_tip(), [90.0, 78.0]);
    }

    #[test]
    fn oversized_tooltip_is_clamped_to_the_viewport() {
        let layout = TooltipLayout::new(
            [2.0, 30.0, 8.0, 8.0],
            [160.0, 90.0],
            [0.0, 0.0, 100.0, 60.0],
            TooltipPlacement::Left,
            4.0,
            5.0,
        );
        assert_eq!(layout.bounds(), [5.0, 5.0, 90.0, 50.0]);
    }
}
