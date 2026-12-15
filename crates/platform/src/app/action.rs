//! Logical UI actions and their dispatch result.
//!
//! Raw winit input is translated before it reaches this layer. Text input
//! and IME composition deliberately stay on their existing editing path.

use crate::app_invalidation::Invalidation;

/// The logical operation requested by a UI surface.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    /// Run a command registered by the workbench or an extension.
    Command(String),
}

impl Action {
    pub(crate) fn command(id: impl Into<String>) -> Self {
        Self::Command(id.into())
    }
}

/// The UI surface that produced an action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DispatchSource {
    Keybinding,
    CommandPalette,
    QuickOpen,
    Menu,
    Sidebar,
    Programmatic,
}

impl DispatchSource {
    pub(crate) const fn telemetry_name(self) -> &'static str {
        match self {
            Self::Keybinding => "keybinding",
            Self::CommandPalette => "command_palette",
            Self::QuickOpen => "quick_open",
            Self::Menu => "menu",
            Self::Sidebar => "sidebar",
            Self::Programmatic => "programmatic",
        }
    }
}

/// Context shared by every action entry point.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DispatchContext {
    pub(crate) source: DispatchSource,
}

impl DispatchContext {
    pub(crate) const fn new(source: DispatchSource) -> Self {
        Self { source }
    }
}

/// What dispatch changed and which kind of frame it requires.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DispatchOutcome {
    pub(crate) handled: bool,
    pub(crate) invalidation: Invalidation,
}

impl DispatchOutcome {
    pub(crate) const fn handled(invalidation: Invalidation) -> Self {
        Self {
            handled: true,
            invalidation,
        }
    }

    pub(crate) const fn ignored() -> Self {
        Self {
            handled: false,
            invalidation: Invalidation::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignored_actions_do_not_invalidate_the_window() {
        assert_eq!(DispatchOutcome::ignored().invalidation, Invalidation::None);
    }

    #[test]
    fn dispatch_sources_have_stable_telemetry_names() {
        assert_eq!(DispatchSource::Keybinding.telemetry_name(), "keybinding");
        assert_eq!(
            DispatchSource::CommandPalette.telemetry_name(),
            "command_palette"
        );
        assert_eq!(DispatchSource::QuickOpen.telemetry_name(), "quick_open");
    }
}
