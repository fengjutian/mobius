//! The door between the work of the AI and the device.
//!
//! [ADR-0012](../../docs/adr/0012-gpu-resource-model.md) §2 splits the work
//! that wants the device into three layers: the frame that has to be on the
//! screen by the next refresh, the work a person is waiting a moment for
//! (the completion of a line), and the work that can take minutes (the index
//! of a project). They share one queue, so somebody has to say no.
//!
//! This is that somebody. The editor does not decide on its own whether the
//! interactive layer still has room this frame: it **asks** the scheduler,
//! and the scheduler says yes or no. The answer is not a guess about the
//! frame: it is the share of the frame that the other layers have already
//! taken.
//!
//! The gate is a handle, not the scheduler itself, because the work of the AI
//! runs on threads of its own: the index of a project is built on a thread
//! that has no window and no renderer, and it still has to ask.

use std::sync::{Arc, Mutex};

use codeweaver_render::{Decision, GpuScheduler, Layer};

/// The door the work of the AI goes through.
#[derive(Clone, Default)]
pub struct GpuGate {
    scheduler: Option<Arc<Mutex<GpuScheduler>>>,
}

impl GpuGate {
    /// A gate that lets everything through.
    ///
    /// The editor has no device yet — the window is not open, or the device
    /// is being made. Nothing is drawn, so nothing has to be scheduled.
    pub fn open() -> Self {
        Self { scheduler: None }
    }

    /// A gate of the given scheduler.
    pub fn of(scheduler: Arc<Mutex<GpuScheduler>>) -> Self {
        Self {
            scheduler: Some(scheduler),
        }
    }

    /// Whether a piece of work of the given layer may go now.
    ///
    /// A granted submission is charged to the layer, so the next question
    /// sees it: two pieces of work of the same layer in one frame add up.
    pub fn allows(&self, layer: Layer, cost_ms: f32) -> bool {
        let Some(scheduler) = self.scheduler.as_ref() else {
            return true;
        };
        let mut scheduler = scheduler.lock().unwrap_or_else(|error| error.into_inner());
        scheduler.try_submit(layer, cost_ms) == Decision::Granted
    }

    /// Waits until a piece of work of the given layer may go.
    ///
    /// The background work does not give up: the device is busy now and free
    /// in a moment, and an index that stops halfway is an index that is
    /// wrong.
    pub fn wait_for(&self, layer: Layer, cost_ms: f32) {
        while !self.allows(layer, cost_ms) {
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codeweaver_render::Budget;

    fn a_gate(budget: Budget) -> GpuGate {
        let scheduler = Arc::new(Mutex::new(GpuScheduler::new(budget)));
        let gate = GpuGate::of(scheduler);
        // A frame begins: every layer gets its share again.
        gate.allows(Layer::Realtime, 0.0);
        gate
    }

    fn a_budget() -> Budget {
        Budget {
            realtime_ms: 4.0,
            interactive_ms: 2.0,
            background_ms: 2.0,
            single_submit_ms: 4.0,
        }
    }

    #[test]
    fn an_open_gate_lets_everything_through() {
        let gate = GpuGate::open();
        assert!(gate.allows(Layer::Interactive, 100.0));
    }

    #[test]
    fn the_work_that_fits_goes() {
        let gate = a_gate(a_budget());
        assert!(gate.allows(Layer::Interactive, 1.5));
    }

    #[test]
    fn the_work_that_does_not_fit_waits() {
        let gate = a_gate(a_budget());
        assert!(gate.allows(Layer::Interactive, 1.5));
        // The share of the interactive layer is 2 ms, and 1.5 is already
        // spent: another piece does not fit.
        assert!(!gate.allows(Layer::Interactive, 1.0));
    }

    #[test]
    fn the_layers_do_not_share_their_share() {
        let gate = a_gate(a_budget());
        assert!(gate.allows(Layer::Interactive, 2.0));
        // The background layer has its own share: the frame is not slowed
        // down by the work a person is waiting for.
        assert!(gate.allows(Layer::Background, 2.0));
    }

    #[test]
    fn a_piece_that_is_too_big_for_one_submission_is_refused() {
        let gate = a_gate(a_budget());
        assert!(!gate.allows(Layer::Background, 9.0));
    }
}
