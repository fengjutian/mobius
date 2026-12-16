//! Per-window shared UI routing state.

use mobius_ui::{
    command::Key,
    focus::{FocusEntry, FocusId, FocusManager, FocusScope},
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

pub(crate) mod focus_id {
    use mobius_ui::focus::FocusId;

    pub(crate) const DOCUMENT: FocusId = FocusId::new(1);
    pub(crate) const EXPLORER: FocusId = FocusId::new(2);
    pub(crate) const TERMINAL: FocusId = FocusId::new(3);
    pub(crate) const CONSOLE: FocusId = FocusId::new(4);
    pub(crate) const ACTIVITY_BAR: FocusId = FocusId::new(5);
    pub(crate) const AGENT_INPUT: FocusId = FocusId::new(6);
    pub(crate) const PAGE: FocusId = FocusId::new(7);
    pub(crate) const COMMAND_PALETTE_INPUT: FocusId = FocusId::new(101);
    pub(crate) const QUICK_OPEN_INPUT: FocusId = FocusId::new(102);
    pub(crate) const FIND_INPUT: FocusId = FocusId::new(103);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UiRoute {
    pub(crate) consumed: bool,
    pub(crate) overlay_events: Vec<OverlayEvent<UiOverlayId>>,
}

#[derive(Clone, Debug)]
pub(crate) struct WindowUiState {
    pub(crate) overlays: OverlayManager<UiOverlayId>,
    pub(crate) focus: FocusManager,
    /// The tip of the thing the pointer is on.
    ///
    /// It belongs to the window: a tip that stayed in one window when
    /// another one came to the front would point at nothing.
    pub(crate) tooltip: TooltipChannel,
    pointer: Option<[f32; 2]>,
}

impl Default for WindowUiState {
    fn default() -> Self {
        let entries = [
            focus_id::DOCUMENT,
            focus_id::EXPLORER,
            focus_id::TERMINAL,
            focus_id::CONSOLE,
            focus_id::ACTIVITY_BAR,
            focus_id::AGENT_INPUT,
            focus_id::PAGE,
        ]
        .map(FocusEntry::enabled);
        let mut root = FocusScope::new(entries, false);
        root.focus(focus_id::DOCUMENT);
        Self {
            overlays: OverlayManager::default(),
            focus: FocusManager::new(root),
            tooltip: TooltipChannel::default(),
            pointer: None,
        }
    }
}

impl WindowUiState {
    pub(crate) fn focus_root(&mut self, id: FocusId) {
        if let Some(scope) = self.focus.current_mut() {
            scope.focus(id);
        }
    }

    pub(crate) fn push_focus_scope(&mut self, id: FocusId) {
        self.focus
            .push_scope(FocusScope::new([FocusEntry::enabled(id)], false));
    }

    pub(crate) fn pop_focus_scope(&mut self) -> Option<FocusId> {
        self.focus.pop_scope()
    }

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
