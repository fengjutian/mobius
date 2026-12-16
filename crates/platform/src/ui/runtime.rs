//! Per-window shared UI routing state.

use mobius_ui::{
    command::Key,
    overlay::{OverlayEvent, OverlayManager},
};

use super::ui_event::UiEvent;
use crate::ui_tooltip::TooltipChannel;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct UiOverlayId(pub(crate) u64);

impl UiOverlayId {
    pub(crate) const COMMAND_PALETTE: Self = Self(1);
    pub(crate) const EXPLORER_MENU: Self = Self(2);
    pub(crate) const EDITOR_MENU: Self = Self(3);
    pub(crate) const TAB_MENU: Self = Self(4);
    pub(crate) const APP_MENU: Self = Self(5);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UiRoute {
    pub(crate) consumed: bool,
    pub(crate) overlay_events: Vec<OverlayEvent<UiOverlayId>>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct WindowUiState {
    pub(crate) overlays: OverlayManager<UiOverlayId>,
    /// The tip of the thing the pointer is on.
    ///
    /// It belongs to the window: a tip that stayed in one window when
    /// another one came to the front would point at nothing.
    pub(crate) tooltip: TooltipChannel,
    pointer: Option<[f32; 2]>,
}

impl WindowUiState {
    /// Routes only shared cross-component behavior. The selected component
    /// receives the event afterward when `consumed` is false or it was routed.
    pub(crate) fn route(&mut self, event: &UiEvent) -> UiRoute {
        if let Some(position) = event.pointer_position() {
            self.pointer = Some(position);
        }
        let overlay_events = match event {
            UiEvent::PointerDown { position, .. } => self.overlays.pointer_down(*position),
            UiEvent::PointerUp { .. } => self.overlays.release_pointer().into_iter().collect(),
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
                OverlayEvent::Routed(_)
                    | OverlayEvent::Blocked(_)
                    | OverlayEvent::Closed(_)
                    | OverlayEvent::CaptureReleased(_)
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
    }
}
