//! Coalesces requests to rebuild a window.
//!
//! The renderer still consumes a complete `FrameScene`. This state records
//! why another scene is needed, so callers can stop coupling state changes to
//! winit's `request_redraw` operation.

/// The strongest kind of work a pending frame needs.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Invalidation {
    /// Nothing has changed since the last frame request.
    #[default]
    None,
    /// Existing geometry can be painted again.
    Paint,
    /// The visual and accessibility representations may have changed.
    Accessibility,
    /// Geometry and the scene must be rebuilt.
    Layout,
}

/// The coalesced invalidation of one window.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct PendingInvalidation(Invalidation);

impl PendingInvalidation {
    /// Adds a reason without weakening work that is already pending.
    pub(crate) fn request(&mut self, invalidation: Invalidation) {
        self.0 = self.0.max(invalidation);
    }

    /// Takes the work for the next frame and leaves the window clean.
    pub(crate) fn take(&mut self) -> Invalidation {
        std::mem::take(&mut self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_coalesced_without_losing_the_strongest_one() {
        let mut pending = PendingInvalidation::default();
        pending.request(Invalidation::Paint);
        pending.request(Invalidation::Layout);
        pending.request(Invalidation::Accessibility);

        assert_eq!(pending.take(), Invalidation::Layout);
        assert_eq!(pending.take(), Invalidation::None);
    }
}
