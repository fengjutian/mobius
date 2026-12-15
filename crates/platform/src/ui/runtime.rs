//! Per-window shared UI routing state.

use mobius_ui::{
    command::Key,
    focus::{FocusManager, FocusScope},
    notification::NotificationState,
    overlay::{OverlayEvent, OverlayManager},
};

use super::ui_event::UiEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct UiOverlayId(pub(crate) u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct UiNotificationAction(pub(crate) u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UiRoute {
    pub(crate) consumed: bool,
    pub(crate) overlay_events: Vec<OverlayEvent<UiOverlayId>>,
}

#[derive(Clone, Debug)]
pub(crate) struct WindowUiState {
    pub(crate) focus: FocusManager,
    pub(crate) overlays: OverlayManager<UiOverlayId>,
    pub(crate) notifications: NotificationState<UiNotificationAction>,
    pointer: Option<[f32; 2]>,
}

impl Default for WindowUiState {
    fn default() -> Self {
        Self {
            focus: FocusManager::new(FocusScope::new([], false)),
            overlays: OverlayManager::default(),
            notifications: NotificationState::new(4, 100),
            pointer: None,
        }
    }
}

impl WindowUiState {
    pub(crate) fn pointer(&self) -> Option<[f32; 2]> {
        self.pointer
    }

    /// Routes only shared cross-component behavior. The selected component
    /// receives the event afterward when `consumed` is false or it was routed.
    pub(crate) fn route(&mut self, event: &UiEvent) -> UiRoute {
        if let Some(position) = event.pointer_position() {
            self.pointer = Some(position);
        }
        let overlay_events = match event {
            UiEvent::PointerDown { position, .. } => self.overlays.pointer_down(*position),
            UiEvent::KeyDown { chord, .. } if chord.key == Key::Escape => self.overlays.escape(),
            UiEvent::FocusLost => {
                self.pointer = None;
                self.overlays.release_pointer().into_iter().collect()
            }
            _ => Vec::new(),
        };
        let consumed = overlay_events.iter().any(|event| {
            matches!(
                event,
                OverlayEvent::Routed(_) | OverlayEvent::Blocked(_) | OverlayEvent::Closed(_)
            )
        });
        UiRoute {
            consumed,
            overlay_events,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_event::PointerButton;
    use mobius_ui::{
        command::{KeyChord, Modifiers},
        overlay::{Overlay, OverlayKind},
    };

    #[test]
    fn modal_overlay_blocks_background_pointer_input() {
        let mut ui = WindowUiState::default();
        ui.overlays.open(Overlay::new(
            UiOverlayId(1),
            OverlayKind::Modal,
            [10.0, 10.0, 20.0, 20.0],
        ));
        let route = ui.route(&UiEvent::PointerDown {
            position: [0.0, 0.0],
            button: PointerButton::Primary,
        });
        assert!(route.consumed);
        assert_eq!(
            route.overlay_events,
            [OverlayEvent::Blocked(UiOverlayId(1))]
        );
    }

    #[test]
    fn escape_closes_topmost_dismissible_overlay() {
        let mut ui = WindowUiState::default();
        ui.overlays.open(Overlay::new(
            UiOverlayId(1),
            OverlayKind::Modal,
            [0.0, 0.0, 20.0, 20.0],
        ));
        let route = ui.route(&UiEvent::KeyDown {
            chord: KeyChord::new(Key::Escape, Modifiers::default()),
            repeat: false,
        });
        assert!(route.consumed);
        assert!(ui.overlays.overlay(&UiOverlayId(1)).is_none());
    }

    #[test]
    fn focus_loss_releases_overlay_pointer_capture() {
        let mut ui = WindowUiState::default();
        ui.overlays.open(Overlay::new(
            UiOverlayId(1),
            OverlayKind::Menu,
            [0.0, 0.0, 20.0, 20.0],
        ));
        ui.overlays.capture_pointer(&UiOverlayId(1));
        let route = ui.route(&UiEvent::FocusLost);
        assert_eq!(
            route.overlay_events,
            [OverlayEvent::CaptureReleased(UiOverlayId(1))]
        );
        assert_eq!(ui.pointer(), None);
    }
}
