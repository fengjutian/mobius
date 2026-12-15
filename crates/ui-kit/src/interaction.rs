//! Shared renderer-independent interaction facts and visual-state resolution.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VisualState {
    Disabled,
    Loading,
    Dragging,
    Pressed,
    Hovered,
    Focused,
    #[default]
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InteractionState {
    pub enabled: bool,
    pub focused: bool,
    pub hovered: bool,
    pub pressed: bool,
    pub dragging: bool,
    pub loading: bool,
}

impl Default for InteractionState {
    fn default() -> Self {
        Self {
            enabled: true,
            focused: false,
            hovered: false,
            pressed: false,
            dragging: false,
            loading: false,
        }
    }
}

impl InteractionState {
    /// Resolves mutually exclusive paint state. Focus remains available as an
    /// independent fact so renderers may draw a focus ring over another state.
    pub fn visual_state(self) -> VisualState {
        if !self.enabled {
            VisualState::Disabled
        } else if self.loading {
            VisualState::Loading
        } else if self.dragging {
            VisualState::Dragging
        } else if self.pressed {
            VisualState::Pressed
        } else if self.hovered {
            VisualState::Hovered
        } else if self.focused {
            VisualState::Focused
        } else {
            VisualState::Idle
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_state_has_a_stable_priority() {
        assert_eq!(
            InteractionState {
                focused: true,
                hovered: true,
                pressed: true,
                dragging: true,
                loading: true,
                ..Default::default()
            }
            .visual_state(),
            VisualState::Loading
        );
        assert_eq!(
            InteractionState {
                enabled: false,
                loading: true,
                ..Default::default()
            }
            .visual_state(),
            VisualState::Disabled
        );
    }
}
