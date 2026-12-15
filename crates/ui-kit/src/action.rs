//! Semantic UI actions returned by component state machines.

use crate::focus::FocusId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Previous,
    Next,
    Up,
    Down,
    Left,
    Right,
    Start,
    End,
    PageUp,
    PageDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    Activate(FocusId),
    Dismiss,
    MoveFocus(Direction),
    MoveSelection { direction: Direction, extend: bool },
    Open,
    Close,
    BeginDrag,
    Drop,
}
