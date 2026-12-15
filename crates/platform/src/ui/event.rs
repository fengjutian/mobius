//! Input events normalized from winit before component routing.

use mobius_ui::command::KeyChord;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PointerButton {
    Primary,
    Secondary,
    Middle,
    Other(u16),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum UiEvent {
    PointerMoved {
        position: [f32; 2],
    },
    PointerDown {
        position: [f32; 2],
        button: PointerButton,
    },
    PointerUp {
        position: [f32; 2],
        button: PointerButton,
    },
    Wheel {
        delta: [f32; 2],
    },
    KeyDown {
        chord: KeyChord,
        repeat: bool,
    },
    TextInput(String),
    ImePreedit(String),
    ImeCommit(String),
    FocusLost,
}

impl UiEvent {
    pub(crate) fn pointer_position(&self) -> Option<[f32; 2]> {
        match self {
            Self::PointerMoved { position }
            | Self::PointerDown { position, .. }
            | Self::PointerUp { position, .. } => Some(*position),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pointer_events_expose_a_position() {
        assert_eq!(
            UiEvent::PointerMoved {
                position: [3.0, 4.0]
            }
            .pointer_position(),
            Some([3.0, 4.0])
        );
        assert_eq!(UiEvent::TextInput("x".into()).pointer_position(), None);
    }
}
