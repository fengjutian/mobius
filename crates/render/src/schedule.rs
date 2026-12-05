//! Which GPU work may go now.
//!
//! [ADR-0012](../../docs/adr/0012-gpu-resource-model.md) splits the work that
//! wants the device into three layers: the frame that has to be on screen by
//! the next refresh, the work whose answer a person is waiting a moment for
//! (an inline completion, a hover), and the work that can take minutes (an
//! index, an embedding batch). They share one queue, so somebody has to say
//! no — and say it in a way that can be tested without a GPU.
//!
//! Two rules from the ADR are enforced here:
//!
//! - **A single submission stays under 4 ms.** Longer work is cut into
//!   pieces by its owner, and the scheduler refuses the oversized piece
//!   rather than letting it sit on the queue until the driver resets the
//!   device (the Windows watchdog fires after about two seconds of no
//!   progress).
//! - **The frame always goes.** A frame that is late is a visible stutter,
//!   so the real-time layer is never deferred; it is measured instead, and
//!   going over the budget is counted as a violation for the regression
//!   scripts to read.
//!
//! The interactive layer is the one that gets deferred: an answer that
//! arrives a frame late is worth less than a frame that arrives on time.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The three layers of GPU work, most urgent first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    /// The frame that is being drawn.
    Realtime,
    /// Work a person is waiting a moment for: an inline completion, a hover.
    Interactive,
    /// Work that can take minutes: indexing, embedding, batch analysis.
    Background,
}

impl Layer {
    fn index(self) -> usize {
        match self {
            Layer::Realtime => 0,
            Layer::Interactive => 1,
            Layer::Background => 2,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Layer::Realtime => "realtime",
            Layer::Interactive => "interactive",
            Layer::Background => "background",
        }
    }
}

/// How much GPU time each layer may spend in one frame, in milliseconds.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    /// What the frame itself may take. A frame slower than this is a
    /// stutter, not a scheduling decision.
    pub realtime_ms: f32,
    /// What the work a person is waiting for may take in one frame.
    pub interactive_ms: f32,
    /// What the background work may take in one frame.
    pub background_ms: f32,
    /// The largest single submission any layer may make.
    pub single_submit_ms: f32,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            // A 16.7 ms frame spends most of its time waiting for the screen;
            // four milliseconds of it is a generous share for the geometry.
            realtime_ms: 4.0,
            interactive_ms: 2.0,
            background_ms: 2.0,
            single_submit_ms: 4.0,
        }
    }
}

impl Budget {
    /// The budget a run was asked for, through `CODEWEAVER_GPU_BUDGET_MS`.
    pub fn from_env() -> Self {
        let default = Self::default();
        let Ok(value) = std::env::var("CODEWEAVER_GPU_BUDGET_MS") else {
            return default;
        };
        let Ok(single) = value.trim().parse::<f32>() else {
            return default;
        };
        if !single.is_finite() || single <= 0.0 {
            return default;
        }
        Self {
            single_submit_ms: single,
            realtime_ms: single,
            ..default
        }
    }
}

/// What the scheduler said about one submission.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Decision {
    /// Submit it now.
    Granted,
    /// Too big for one submission: the owner has to cut it into pieces.
    TooLarge { cost_ms: f32, limit_ms: f32 },
    /// The layer has spent its share of this frame.
    Deferred { spent_ms: f32, budget_ms: f32 },
}

/// A handle that can be told to stop.
///
/// The interactive layer holds work that may be thrown away: when someone
/// keeps typing, the completion that was being computed is worth nothing.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Decides what may go on the device this frame.
#[derive(Debug)]
pub struct GpuScheduler {
    budget: Budget,
    spent: [f32; 3],
    frames: u64,
    violations: u64,
}

impl GpuScheduler {
    pub fn new(budget: Budget) -> Self {
        Self {
            budget,
            spent: [0.0; 3],
            frames: 0,
            violations: 0,
        }
    }

    /// The budget this scheduler enforces.
    pub fn budget(&self) -> Budget {
        self.budget
    }

    /// Starts a frame: every layer gets its share again.
    pub fn begin_frame(&mut self) {
        self.spent = [0.0; 3];
        self.frames += 1;
    }

    /// The frames this scheduler has begun.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// How many times the real-time layer went over its budget.
    ///
    /// The frame is never held back, so the only thing to do is count it.
    pub fn violations(&self) -> u64 {
        self.violations
    }

    /// How much a layer has spent in the frame that is being drawn.
    pub fn spent(&self, layer: Layer) -> f32 {
        self.spent[layer.index()]
    }

    /// Asks whether `cost_ms` of `layer` may go now.
    ///
    /// A granted submission is charged to the layer straight away, so the
    /// next question sees it.
    pub fn try_submit(&mut self, layer: Layer, cost_ms: f32) -> Decision {
        if !cost_ms.is_finite() || cost_ms < 0.0 {
            // A cost that is not a number is not something to schedule; it is
            // a bug in the caller. Refuse it rather than poison the frame.
            return Decision::TooLarge {
                cost_ms,
                limit_ms: self.budget.single_submit_ms,
            };
        }
        if cost_ms > self.budget.single_submit_ms {
            if layer == Layer::Realtime {
                // The frame cannot be deferred: it is either drawn or the
                // window does not update. Charge it and say it happened.
                self.spent[0] += cost_ms;
                self.violations += 1;
                return Decision::Granted;
            }
            return Decision::TooLarge {
                cost_ms,
                limit_ms: self.budget.single_submit_ms,
            };
        }
        let index = layer.index();
        let budget = match layer {
            Layer::Realtime => self.budget.realtime_ms,
            Layer::Interactive => self.budget.interactive_ms,
            Layer::Background => self.budget.background_ms,
        };
        if layer == Layer::Realtime {
            self.spent[index] += cost_ms;
            if self.spent[index] > self.budget.realtime_ms {
                self.violations += 1;
            }
            return Decision::Granted;
        }
        if self.spent[index] + cost_ms > budget {
            return Decision::Deferred {
                spent_ms: self.spent[index],
                budget_ms: budget,
            };
        }
        self.spent[index] += cost_ms;
        Decision::Granted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scheduler() -> GpuScheduler {
        GpuScheduler::new(Budget {
            realtime_ms: 4.0,
            interactive_ms: 2.0,
            background_ms: 2.0,
            single_submit_ms: 4.0,
        })
    }

    #[test]
    fn the_frame_is_never_held_back() {
        let mut scheduler = scheduler();
        scheduler.begin_frame();
        // Six milliseconds is over both the frame budget and the single
        // submission limit, and it still goes: a frame that is not drawn is a
        // window that does not update.
        assert_eq!(
            scheduler.try_submit(Layer::Realtime, 6.0),
            Decision::Granted
        );
        assert_eq!(scheduler.violations(), 1);
        assert_eq!(scheduler.spent(Layer::Realtime), 6.0);
    }

    #[test]
    fn an_interactive_submission_that_does_not_fit_waits() {
        let mut scheduler = scheduler();
        scheduler.begin_frame();
        assert_eq!(
            scheduler.try_submit(Layer::Interactive, 1.5),
            Decision::Granted
        );
        // 1.5 + 1.0 is over the 2 ms share, so this one waits.
        assert_eq!(
            scheduler.try_submit(Layer::Interactive, 1.0),
            Decision::Deferred {
                spent_ms: 1.5,
                budget_ms: 2.0
            }
        );
        // And it was not charged, so a smaller piece still fits.
        assert_eq!(
            scheduler.try_submit(Layer::Interactive, 0.5),
            Decision::Granted
        );
    }

    #[test]
    fn a_long_piece_is_refused_instead_of_queueing_for_the_watchdog() {
        let mut scheduler = scheduler();
        scheduler.begin_frame();
        assert_eq!(
            scheduler.try_submit(Layer::Background, 9.0),
            Decision::TooLarge {
                cost_ms: 9.0,
                limit_ms: 4.0
            }
        );
        assert_eq!(scheduler.spent(Layer::Background), 0.0);
    }

    #[test]
    fn no_layer_grows_the_frame_of_another() {
        let mut scheduler = scheduler();
        scheduler.begin_frame();
        scheduler.try_submit(Layer::Background, 2.0);
        // The real-time share is its own: background work does not eat it.
        assert_eq!(
            scheduler.try_submit(Layer::Realtime, 4.0),
            Decision::Granted
        );
        assert_eq!(scheduler.violations(), 0);
    }

    #[test]
    fn a_new_frame_gets_its_shares_back() {
        let mut scheduler = scheduler();
        scheduler.begin_frame();
        scheduler.try_submit(Layer::Interactive, 2.0);
        scheduler.begin_frame();
        assert_eq!(scheduler.spent(Layer::Interactive), 0.0);
        assert_eq!(
            scheduler.try_submit(Layer::Interactive, 2.0),
            Decision::Granted
        );
    }

    #[test]
    fn a_cost_that_is_not_a_number_is_refused() {
        let mut scheduler = scheduler();
        scheduler.begin_frame();
        assert!(matches!(
            scheduler.try_submit(Layer::Interactive, f32::NAN),
            Decision::TooLarge { .. }
        ));
    }

    #[test]
    fn a_cancelled_token_is_cancelled_for_every_holder() {
        let token = CancelToken::new();
        let other = token.clone();
        assert!(!other.is_cancelled());
        token.cancel();
        assert!(other.is_cancelled());
    }
}
