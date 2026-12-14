//! Button content geometry, expanded hit targets, and visual interaction state.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonAlignment {
    Start,
    #[default]
    Center,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVisualState {
    Idle,
    Focused,
    Hovered,
    Pressed,
    Disabled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonInteraction {
    pub enabled: bool,
    pub focused: bool,
    pub hovered: bool,
    pub pressed: bool,
}

impl Default for ButtonInteraction {
    fn default() -> Self {
        Self {
            enabled: true,
            focused: false,
            hovered: false,
            pressed: false,
        }
    }
}

impl ButtonInteraction {
    pub fn visual_state(self) -> ButtonVisualState {
        if !self.enabled {
            ButtonVisualState::Disabled
        } else if self.pressed {
            ButtonVisualState::Pressed
        } else if self.hovered {
            ButtonVisualState::Hovered
        } else if self.focused {
            ButtonVisualState::Focused
        } else {
            ButtonVisualState::Idle
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonLayout {
    bounds: [f32; 4],
    label: [f32; 4],
    icon: Option<[f32; 4]>,
}

impl ButtonLayout {
    /// Lay out measured content inside final `[x, y, width, height]` bounds.
    pub fn new(
        bounds: [f32; 4],
        label_size: [f32; 2],
        icon_size: Option<[f32; 2]>,
        padding: [f32; 2],
        gap: f32,
        alignment: ButtonAlignment,
    ) -> Self {
        validate(bounds, label_size, icon_size, padding, gap);
        let icon_width = icon_size.map_or(0.0, |size| size[0]);
        let has_gap = icon_width > 0.0 && label_size[0] > 0.0;
        let content_width = icon_width + label_size[0] + if has_gap { gap } else { 0.0 };
        let inner_x = bounds[0] + padding[0];
        let inner_width = (bounds[2] - padding[0] * 2.0).max(0.0);
        let content_x = match alignment {
            ButtonAlignment::Start => inner_x,
            ButtonAlignment::Center => inner_x + (inner_width - content_width) / 2.0,
            ButtonAlignment::End => inner_x + inner_width - content_width,
        };
        let icon = icon_size.map(|size| {
            [
                content_x,
                bounds[1] + (bounds[3] - size[1]) / 2.0,
                size[0],
                size[1],
            ]
        });
        let label_x = content_x + icon_width + if has_gap { gap } else { 0.0 };
        let label = [
            label_x,
            bounds[1] + (bounds[3] - label_size[1]) / 2.0,
            label_size[0],
            label_size[1],
        ];
        Self {
            bounds,
            label,
            icon,
        }
    }

    /// Size needed by the measured content and padding.
    pub fn ideal_size(
        label_size: [f32; 2],
        icon_size: Option<[f32; 2]>,
        padding: [f32; 2],
        gap: f32,
    ) -> [f32; 2] {
        validate([0.0; 4], label_size, icon_size, padding, gap);
        let icon = icon_size.unwrap_or([0.0, 0.0]);
        let gap = if icon[0] > 0.0 && label_size[0] > 0.0 {
            gap
        } else {
            0.0
        };
        [
            padding[0] * 2.0 + icon[0] + gap + label_size[0],
            padding[1] * 2.0 + icon[1].max(label_size[1]),
        ]
    }

    pub fn bounds(self) -> [f32; 4] {
        self.bounds
    }

    pub fn label_bounds(self) -> [f32; 4] {
        self.label
    }

    pub fn icon_bounds(self) -> Option<[f32; 4]> {
        self.icon
    }

    /// Hit-test with optional horizontal and vertical expansion.
    pub fn hit(self, point: [f32; 2], hit_slop: [f32; 2]) -> bool {
        assert!(point.into_iter().all(f32::is_finite));
        assert!(hit_slop.into_iter().all(f32::is_finite));
        assert!(hit_slop[0] >= 0.0 && hit_slop[1] >= 0.0);
        contains(
            [
                self.bounds[0] - hit_slop[0],
                self.bounds[1] - hit_slop[1],
                self.bounds[2] + hit_slop[0] * 2.0,
                self.bounds[3] + hit_slop[1] * 2.0,
            ],
            point,
        )
    }
}

fn validate(
    bounds: [f32; 4],
    label_size: [f32; 2],
    icon_size: Option<[f32; 2]>,
    padding: [f32; 2],
    gap: f32,
) {
    assert!(bounds.into_iter().all(f32::is_finite));
    assert!(label_size.into_iter().all(f32::is_finite));
    assert!(icon_size.into_iter().flatten().all(f32::is_finite));
    assert!(padding.into_iter().all(f32::is_finite));
    assert!(bounds[2] >= 0.0 && bounds[3] >= 0.0);
    assert!(label_size[0] >= 0.0 && label_size[1] >= 0.0);
    assert!(icon_size.is_none_or(|size| size[0] >= 0.0 && size[1] >= 0.0));
    assert!(padding[0] >= 0.0 && padding[1] >= 0.0);
    assert!(gap.is_finite() && gap >= 0.0);
}

fn contains([x, y, width, height]: [f32; 4], [point_x, point_y]: [f32; 2]) -> bool {
    point_x >= x && point_x < x + width && point_y >= y && point_y < y + height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_and_label_are_centered_as_one_piece() {
        let button = ButtonLayout::new(
            [10.0, 20.0, 120.0, 32.0],
            [52.0, 16.0],
            Some([16.0, 16.0]),
            [12.0, 8.0],
            6.0,
            ButtonAlignment::Center,
        );
        assert_eq!(button.icon_bounds(), Some([33.0, 28.0, 16.0, 16.0]));
        assert_eq!(button.label_bounds(), [55.0, 28.0, 52.0, 16.0]);
        assert_eq!(
            ButtonLayout::ideal_size([52.0, 16.0], Some([16.0, 16.0]), [12.0, 8.0], 6.0),
            [98.0, 32.0]
        );
    }

    #[test]
    fn alignment_changes_only_the_horizontal_content_origin() {
        let make = |alignment| {
            ButtonLayout::new(
                [10.0, 20.0, 120.0, 32.0],
                [40.0, 10.0],
                None,
                [10.0, 4.0],
                8.0,
                alignment,
            )
        };
        assert_eq!(make(ButtonAlignment::Start).label_bounds()[0], 20.0);
        assert_eq!(make(ButtonAlignment::Center).label_bounds()[0], 50.0);
        assert_eq!(make(ButtonAlignment::End).label_bounds()[0], 80.0);
    }

    #[test]
    fn icon_only_buttons_do_not_add_a_gap() {
        assert_eq!(
            ButtonLayout::ideal_size([0.0, 0.0], Some([16.0, 12.0]), [6.0, 5.0], 8.0),
            [28.0, 22.0]
        );
    }

    #[test]
    fn hit_slop_expands_half_open_button_bounds() {
        let button = ButtonLayout::new(
            [10.0, 20.0, 20.0, 20.0],
            [0.0, 0.0],
            None,
            [0.0, 0.0],
            0.0,
            ButtonAlignment::Center,
        );
        assert!(button.hit([8.0, 30.0], [2.0, 2.0]));
        assert!(!button.hit([32.0, 30.0], [2.0, 2.0]));
        assert!(!button.hit([10.0, 42.0], [2.0, 2.0]));
    }

    #[test]
    fn interaction_state_uses_a_stable_priority() {
        assert_eq!(
            ButtonInteraction {
                focused: true,
                ..ButtonInteraction::default()
            }
            .visual_state(),
            ButtonVisualState::Focused
        );
        assert_eq!(
            ButtonInteraction {
                focused: true,
                hovered: true,
                pressed: true,
                ..ButtonInteraction::default()
            }
            .visual_state(),
            ButtonVisualState::Pressed
        );
        assert_eq!(
            ButtonInteraction {
                enabled: false,
                hovered: true,
                pressed: true,
                ..ButtonInteraction::default()
            }
            .visual_state(),
            ButtonVisualState::Disabled
        );
    }
}
