//! The faults the red lines of the roadmap are about.
//!
//! The roadmap ([GPU_AI_ROADMAP](../../docs/GPU_AI_ROADMAP.md) §2) asks for
//! three things to hold when the device is under pressure:
//!
//! - **the memory of the device may be full**: the editor degrades instead of
//!   crashing;
//! - **the device may be lost**: the editor makes another one and carries on;
//! - **the background layer may be full**: the frame is not made late by it.
//!
//! The drills here run the production parts under those faults and say what
//! happened. They are **headless**: they need neither a window nor a screen,
//! so they run everywhere, CI included.
//!
//! What they cannot say is written down as well. The GPU time of a frame is
//! the hardware's number, and the frame statistics are the ones that judge it
//! ([`crate::gate`]). The drills say what the **editor** does: that a request
//! which does not fit is refused with a name, that a lost device is noticed
//! and made again, and that the background layer does not eat the share of
//! the frame.

use std::time::{Duration, Instant};

use crate::budget::{Quotas, Use};
use crate::gpu::{AdapterChoice, DeviceLoss, make_the_device, make_the_ledger};
use crate::schedule::{Budget, Decision, GpuScheduler, Layer};

/// The share of the memory of the device the memory drill fills.
pub const FULL_PERCENT: u8 = 95;

/// How long the device drill waits for the recovery, in milliseconds.
///
/// The red line of the roadmap: a device that is lost on purpose has to be
/// made again within two seconds.
pub const RECOVERY_LIMIT_MS: u64 = 2_000;

/// The p95 of the real-time layer the scheduler drill holds to, in
/// milliseconds.
pub const REALTIME_LIMIT_MS: f32 = 2.0;

/// The piece of background work the scheduler drill submits at a time.
///
/// It is the size of one file of the index of a project, which is what the
/// background layer really does.
const BACKGROUND_PIECE_MS: f32 = 1.0;

/// A megabyte, in bytes.
const MEGABYTE: u64 = 1024 * 1024;

/// What the memory drill found.
#[derive(Clone, Debug, PartialEq)]
pub struct MemoryOutcome {
    /// The share of the memory of the device the drill asked for.
    pub percent: u8,
    /// How many requests for memory were refused.
    pub refused: u64,
    /// How many times the editor was told to degrade.
    pub degraded: u64,
    /// Whether the editor was still working at the end of the drill.
    pub alive: bool,
    /// The line the log says.
    pub line: String,
}

impl MemoryOutcome {
    /// Whether the drill passed.
    ///
    /// The drill passed when the editor was still working at the end: the
    /// requests that did not fit were refused, and the editor went on.
    pub fn passed(&self) -> bool {
        self.alive && self.refused > 0
    }
}

/// Fills the memory of the device and asks for more.
///
/// The drill is the editor under pressure: it asks the ledger for the room of
/// a picture, over and over, the way the window does every frame. When the
/// device is full the answer is **no** and a degradation — the memory is not
/// taken, because taking memory that is not there would make the number a lie
/// — and the editor gives up what it does not need and goes on.
///
/// The drill cannot make the driver say "out of memory": that needs a card
/// whose memory is really full. What it does is the half the editor is
/// responsible for.
pub fn memory_drill(quotas: Quotas, device_megabytes: u64, frames: u32) -> MemoryOutcome {
    let mut ledger = make_the_ledger(quotas);
    let device_bytes = device_megabytes.saturating_mul(MEGABYTE);
    let target = device_bytes / 100 * u64::from(FULL_PERCENT);
    // The room of one picture: a tenth of what the pictures may have.
    let picture = (quotas.images / 10).max(1);
    let mut refused = 0;
    let mut degraded = 0;
    let mut taken = 0;
    for _ in 0..frames {
        // The device is filled first: the drill asks until the room is gone.
        while ledger.used_total() < target {
            match ledger.charge(Use::Images, picture, "a picture") {
                Ok(()) => taken += 1,
                Err(_) => {
                    refused += 1;
                    degraded += 1;
                    break;
                }
            }
        }
        // Then the editor asks for one more picture, the way the window does.
        match ledger.charge(Use::Images, picture, "a picture") {
            Ok(()) => taken += 1,
            Err(_) => {
                refused += 1;
                degraded += 1;
                // The editor gives up the picture that is not on the screen and
                // goes on: the window keeps its frame.
                let given_back = picture.min(ledger.used(Use::Images));
                ledger.release(Use::Images, given_back);
                if ledger
                    .charge(Use::Images, given_back, "the picture that came back")
                    .is_ok()
                {
                    taken += 1;
                }
            }
        }
    }
    // The accounting is still right: nothing was taken that did not fit.
    let alive = Use::ALL
        .iter()
        .all(|purpose| ledger.used(*purpose) <= quotas.limit(*purpose));
    let percent = FULL_PERCENT;
    let line = format!(
        "fault=memory percent={percent} frames={frames} taken={taken} refused={refused} degraded={degraded} alive={alive}"
    );
    MemoryOutcome {
        percent,
        refused,
        degraded,
        alive,
        line,
    }
}

/// What the scheduler drill found.
#[derive(Clone, Debug, PartialEq)]
pub struct SchedulerOutcome {
    /// How many frames the drill drew.
    pub frames: u64,
    /// The p95 of what the real-time layer was charged, in milliseconds.
    pub realtime_p95_ms: f32,
    /// How many times the real-time layer went over its share.
    pub violations: u64,
    /// How many pieces of background work had to wait for the next frame.
    pub deferred: u64,
    /// How many frames were charged more than they asked for.
    ///
    /// It is the number the background layer must not make: the share of the
    /// frame is the frame's own.
    pub overcharged: u64,
    /// The line the log says.
    pub line: String,
}

impl SchedulerOutcome {
    /// Whether the drill passed.
    ///
    /// The drill passed when the frame was never made late by the background
    /// layer: no violation, no frame charged more than it asked for, and the
    /// p95 of the real-time layer inside the red line.
    pub fn passed(&self) -> bool {
        self.violations == 0
            && self.overcharged == 0
            && self.deferred > 0
            && self.realtime_p95_ms <= REALTIME_LIMIT_MS
    }
}

/// Saturates the background layer and watches the frame.
///
/// The background layer is the one that may take minutes: the index of a
/// project, the embeddings. The drill fills its share every frame and asks for
/// one more piece, so that the layer is **always** full — and then it draws the
/// frame anyway.
///
/// What the drill proves is the half the editor is responsible for: the
/// background layer does not eat the share of the frame, the frame is never
/// deferred, and the real-time layer is charged exactly what it asked for.
/// How long the frame really took on the hardware is the frame statistics'
/// business ([`crate::gate`]).
pub fn scheduler_drill(budget: Budget, frames: u32, frame_ms: f32) -> SchedulerOutcome {
    let mut scheduler = GpuScheduler::new(budget);
    let mut charged: Vec<f32> = Vec::with_capacity(frames as usize);
    let mut deferred = 0;
    let mut overcharged = 0;
    for _ in 0..frames {
        scheduler.begin_frame();
        // The background layer is full: it asks until it is told to wait.
        loop {
            match scheduler.try_submit(Layer::Background, BACKGROUND_PIECE_MS) {
                Decision::Granted => {}
                Decision::Deferred { .. } => {
                    deferred += 1;
                    break;
                }
                Decision::TooLarge { .. } => break,
            }
        }
        // The frame goes, whatever the background layer is doing.
        if scheduler.try_submit(Layer::Realtime, frame_ms) != Decision::Granted {
            overcharged += 1;
        }
        let spent = scheduler.spent(Layer::Realtime);
        if spent > frame_ms {
            overcharged += 1;
        }
        charged.push(spent);
    }
    let mut samples = charged;
    let p95 = crate::frame_stats::percentile(&mut samples, 0.95);
    let line = format!(
        "fault=scheduler frames={frames} realtime_p95_ms={p95:.3} violations={} deferred={deferred} overcharged={overcharged}",
        scheduler.violations()
    );
    SchedulerOutcome {
        frames: u64::from(frames),
        realtime_p95_ms: p95,
        violations: scheduler.violations(),
        deferred,
        overcharged,
        line,
    }
}

/// What the device drill found.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceOutcome {
    /// Whether there was a device to lose at all.
    ///
    /// A machine without one cannot measure: it says so, and the red line
    /// stays written down.
    pub available: bool,
    /// Whether the device was really lost.
    pub lost: bool,
    /// Whether another device was made.
    pub recovered: bool,
    /// How long the whole thing took, in milliseconds.
    pub recovery_ms: f32,
    /// The line the log says.
    pub line: String,
}

impl DeviceOutcome {
    /// Whether the drill could measure.
    pub fn measured(&self) -> bool {
        self.available
    }

    /// Whether the drill passed.
    ///
    /// The drill passed when the device was really lost, another one was made,
    /// and it took less than the two seconds of the red line.
    pub fn passed(&self) -> bool {
        self.available
            && self.lost
            && self.recovered
            && (self.recovery_ms as u64) <= RECOVERY_LIMIT_MS
    }
}

/// Loses the device on purpose and makes another one.
///
/// This is the fault the roadmap asks for: a device that is lost **on
/// purpose**. The device is really destroyed — not a flag, not a simulation —
/// and the editor's own path is the one that hears about it: the callback of
/// the device writes the reason down, and the editor makes another device and
/// draws again.
///
/// The drill cannot promise that the whole window is back in two seconds: that
/// is the window's business (the window has to be drawn again, and the person
/// has to see it). What it measures is the part that is the device's: the loss
/// is noticed, and a new device can be made.
pub async fn device_drill(choice: AdapterChoice) -> DeviceOutcome {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let Ok(adapter) = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: choice.power_preference(),
            force_fallback_adapter: choice.fallback(),
            compatible_surface: None,
        })
        .await
    else {
        return DeviceOutcome {
            available: false,
            lost: false,
            recovered: false,
            recovery_ms: 0.0,
            line: "fault=device adapter=none lost=false recovered=false not-verified".to_owned(),
        };
    };
    let loss = DeviceLoss::default();
    let Ok((device, _queue)) = make_the_device(&adapter, &wgpu::Limits::default(), &loss).await
    else {
        return DeviceOutcome {
            available: false,
            lost: false,
            recovered: false,
            recovery_ms: 0.0,
            line: "fault=device device=none lost=false recovered=false not-verified".to_owned(),
        };
    };
    // The fault: the device is destroyed on purpose.
    let started = Instant::now();
    device.destroy();
    // The editor hears about it through the callback of the device.
    let mut waited = 0;
    while loss.reason().is_none() && waited < RECOVERY_LIMIT_MS {
        let _ = device.poll(wgpu::PollType::Poll);
        std::thread::sleep(Duration::from_millis(5));
        waited += 5;
    }
    let lost = loss.reason().is_some();
    // The editor makes another device.
    let second = DeviceLoss::default();
    let recovered = make_the_device(&adapter, &wgpu::Limits::default(), &second)
        .await
        .is_ok();
    let recovery_ms = started.elapsed().as_secs_f32() * 1000.0;
    let line = format!(
        "fault=device lost={lost} recovered={recovered} recovery_ms={recovery_ms:.1}"
    );
    DeviceOutcome {
        available: true,
        lost,
        recovered,
        recovery_ms,
        line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_memory_drill_survives_a_full_device() {
        let quotas = Quotas::scaled_to(4096);
        let outcome = memory_drill(quotas, 4096, 30);

        assert!(outcome.alive, "got {}", outcome.line);
        assert!(outcome.refused > 0, "the drill never hit the wall");
        assert_eq!(outcome.degraded, outcome.refused);
        assert!(outcome.passed(), "got {}", outcome.line);
    }

    #[test]
    fn the_memory_drill_does_not_take_memory_that_is_not_there() {
        let quotas = Quotas::scaled_to(4096);
        let outcome = memory_drill(quotas, 4096, 30);

        // The four quotas together are a little less than the whole of the
        // device: the drill cannot hold more than the device may hand out.
        assert!(
            outcome.line.contains("alive=true"),
            "got {}",
            outcome.line
        );
    }

    #[test]
    fn the_background_layer_does_not_eat_the_share_of_the_frame() {
        let budget = Budget::default();
        let outcome = scheduler_drill(budget, 120, 1.5);

        assert_eq!(outcome.violations, 0, "got {}", outcome.line);
        assert_eq!(outcome.overcharged, 0, "got {}", outcome.line);
        assert!(outcome.deferred > 0, "the background layer was never full");
        assert!(outcome.realtime_p95_ms <= REALTIME_LIMIT_MS, "got {}", outcome.line);
        assert!(outcome.passed(), "got {}", outcome.line);
    }

    #[test]
    fn the_frame_is_drawn_even_when_the_background_layer_is_full() {
        let budget = Budget::default();
        let outcome = scheduler_drill(budget, 30, 1.0);

        // Every frame was charged exactly what it asked for.
        assert_eq!(outcome.overcharged, 0, "got {}", outcome.line);
        assert_eq!(outcome.frames, 30);
    }

    #[test]
    fn a_device_that_cannot_be_made_is_not_a_pass() {
        let outcome = DeviceOutcome {
            available: false,
            lost: false,
            recovered: false,
            recovery_ms: 0.0,
            line: "fault=device adapter=none lost=false recovered=false not-verified".to_owned(),
        };

        assert!(!outcome.passed(), "a machine without a device cannot pass");
        assert!(
            !outcome.measured(),
            "a machine without a device cannot measure"
        );
    }

    #[test]
    fn a_device_that_took_too_long_to_come_back_is_not_a_pass() {
        let outcome = DeviceOutcome {
            available: true,
            lost: true,
            recovered: true,
            recovery_ms: 2_001.0,
            line: "fault=device lost=true recovered=true recovery_ms=2001.0".to_owned(),
        };

        assert!(!outcome.passed(), "got {}", outcome.line);
    }

    #[test]
    fn a_device_that_came_back_in_time_is_a_pass() {
        let outcome = DeviceOutcome {
            available: true,
            lost: true,
            recovered: true,
            recovery_ms: 42.0,
            line: "fault=device lost=true recovered=true recovery_ms=42.0".to_owned(),
        };

        assert!(outcome.passed(), "got {}", outcome.line);
    }
}
