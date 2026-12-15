//! Geometry and interaction state for checkboxes, radio buttons, and switches.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControlVisualState {
    Disabled,
    Pressed,
    Hovered,
    Focused,
    #[default]
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlInteraction {
    pub enabled: bool,
    pub focused: bool,
    pub hovered: bool,
    pub pressed: bool,
}

impl Default for ControlInteraction {
    fn default() -> Self {
        Self {
            enabled: true,
            focused: false,
            hovered: false,
            pressed: false,
        }
    }
}

impl ControlInteraction {
    pub fn visual_state(self) -> ControlVisualState {
        if !self.enabled {
            ControlVisualState::Disabled
        } else if self.pressed {
            ControlVisualState::Pressed
        } else if self.hovered {
            ControlVisualState::Hovered
        } else if self.focused {
            ControlVisualState::Focused
        } else {
            ControlVisualState::Idle
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Unchecked,
    Checked,
    Mixed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabeledControlLayout {
    bounds: [f32; 4],
    indicator: [f32; 4],
    label: [f32; 4],
}

impl LabeledControlLayout {
    /// Creates checkbox or radio geometry from measured label size.
    pub fn new(bounds: [f32; 4], indicator_size: f32, label_size: [f32; 2], gap: f32) -> Self {
        validate_rect(bounds);
        assert!(indicator_size.is_finite() && indicator_size >= 0.0);
        assert!(label_size.into_iter().all(|v| v.is_finite() && v >= 0.0));
        assert!(gap.is_finite() && gap >= 0.0);
        let indicator = [
            bounds[0],
            bounds[1] + (bounds[3] - indicator_size) / 2.0,
            indicator_size,
            indicator_size,
        ];
        let label = [
            bounds[0] + indicator_size + gap,
            bounds[1] + (bounds[3] - label_size[1]) / 2.0,
            label_size[0],
            label_size[1],
        ];
        Self {
            bounds,
            indicator,
            label,
        }
    }
    pub fn ideal_size(indicator_size: f32, label_size: [f32; 2], gap: f32) -> [f32; 2] {
        assert!(indicator_size.is_finite() && indicator_size >= 0.0);
        assert!(label_size.into_iter().all(|v| v.is_finite() && v >= 0.0));
        assert!(gap.is_finite() && gap >= 0.0);
        [
            indicator_size + if label_size[0] > 0.0 { gap } else { 0.0 } + label_size[0],
            indicator_size.max(label_size[1]),
        ]
    }
    pub fn bounds(self) -> [f32; 4] {
        self.bounds
    }
    pub fn indicator_bounds(self) -> [f32; 4] {
        self.indicator
    }
    pub fn label_bounds(self) -> [f32; 4] {
        self.label
    }
    pub fn hit(self, point: [f32; 2]) -> bool {
        contains(self.bounds, point)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitchLayout {
    track: [f32; 4],
    thumb: [f32; 4],
}

impl SwitchLayout {
    pub fn new(track: [f32; 4], checked: bool, inset: f32) -> Self {
        validate_rect(track);
        assert!(inset.is_finite() && inset >= 0.0);
        let diameter = (track[3] - inset * 2.0).max(0.0).min(track[2]);
        let left = track[0] + inset;
        let right = track[0] + track[2] - inset - diameter;
        let thumb = [
            if checked { right.max(left) } else { left },
            track[1] + inset,
            diameter,
            diameter,
        ];
        Self { track, thumb }
    }
    pub fn track_bounds(self) -> [f32; 4] {
        self.track
    }
    pub fn thumb_bounds(self) -> [f32; 4] {
        self.thumb
    }
    pub fn hit(self, point: [f32; 2], slop: f32) -> bool {
        assert!(slop.is_finite() && slop >= 0.0);
        contains(
            [
                self.track[0] - slop,
                self.track[1] - slop,
                self.track[2] + slop * 2.0,
                self.track[3] + slop * 2.0,
            ],
            point,
        )
    }
}

fn validate_rect(rect: [f32; 4]) {
    assert!(rect.into_iter().all(f32::is_finite));
    assert!(rect[2] >= 0.0 && rect[3] >= 0.0);
}
fn contains([x, y, width, height]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    assert!(px.is_finite() && py.is_finite());
    px >= x && px < x + width && py >= y && py < y + height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labeled_control_centers_indicator_and_label() {
        let layout = LabeledControlLayout::new([10.0, 20.0, 120.0, 24.0], 16.0, [60.0, 12.0], 6.0);
        assert_eq!(layout.indicator_bounds(), [10.0, 24.0, 16.0, 16.0]);
        assert_eq!(layout.label_bounds(), [32.0, 26.0, 60.0, 12.0]);
        assert_eq!(
            LabeledControlLayout::ideal_size(16.0, [60.0, 12.0], 6.0),
            [82.0, 16.0]
        );
        assert!(layout.hit([100.0, 30.0]));
        assert!(!layout.hit([130.0, 30.0]));
    }

    #[test]
    fn switch_thumb_moves_between_track_ends() {
        let off = SwitchLayout::new([10.0, 20.0, 36.0, 20.0], false, 2.0);
        let on = SwitchLayout::new([10.0, 20.0, 36.0, 20.0], true, 2.0);
        assert_eq!(off.thumb_bounds(), [12.0, 22.0, 16.0, 16.0]);
        assert_eq!(on.thumb_bounds(), [28.0, 22.0, 16.0, 16.0]);
        assert!(on.hit([8.0, 30.0], 2.0));
        assert!(!on.hit([48.0, 30.0], 2.0));
    }

    #[test]
    fn interaction_priority_matches_other_controls() {
        assert_eq!(
            ControlInteraction {
                focused: true,
                hovered: true,
                ..Default::default()
            }
            .visual_state(),
            ControlVisualState::Hovered
        );
        assert_eq!(
            ControlInteraction {
                enabled: false,
                pressed: true,
                ..Default::default()
            }
            .visual_state(),
            ControlVisualState::Disabled
        );
    }
}
