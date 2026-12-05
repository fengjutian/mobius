//! How long the GPU spends on a frame, measured while the editor runs.
//!
//! [ADR-0012](../../docs/adr/0012-gpu-resource-model.md) makes GPU time part
//! of the contract: the real-time layer must stay inside 2 ms at p95, and a
//! regression there blocks a merge. That needs a number the running editor
//! produces, not a number a probe produces once ([`gpu_probe`] answers "how
//! fast is this machine", not "is this build slower than the last one").
//!
//! [`gpu_probe`]: ../examples/gpu_probe.rs
//!
//! The measurement rides on the render pass itself: two timestamps written by
//! the GPU, resolved into a buffer, read back a frame later. It is off unless
//! `CODEWEAVER_FRAME_STATS` names a file, because reading a timestamp back
//! waits for the GPU to finish, which is exactly what a frame must not do.
//!
//! The file is appended to, one line per report window:
//!
//! ```text
//! frames=120 gpu_ms p50=0.412 p95=0.884 max=1.203
//! ```

use std::collections::VecDeque;
use std::path::PathBuf;

/// The environment variable that turns the measurement on and names its file.
pub const PATH_VARIABLE: &str = "CODEWEAVER_FRAME_STATS";

/// The environment variable that says how long a frame may take.
///
/// It is the interval of the screen: a frame that takes longer than that
/// misses its slot, and the screen shows the next one instead. A machine
/// with a 120 Hz screen says so.
pub const INTERVAL_VARIABLE: &str = "CODEWEAVER_FRAME_INTERVAL_MS";

/// The interval of the screen, in milliseconds, when nobody says otherwise.
pub const DEFAULT_INTERVAL_MS: f32 = 16.667;

/// How many frames one report line covers.
const WINDOW: usize = 120;

/// How many samples are kept for the percentiles.
const CAPACITY: usize = WINDOW * 2;

/// Whether this run was asked to measure.
pub fn requested() -> bool {
    std::env::var_os(PATH_VARIABLE).is_some()
}

/// The place the reports go, if the run was asked for them.
pub fn path() -> Option<PathBuf> {
    std::env::var_os(PATH_VARIABLE).map(PathBuf::from)
}

/// The value at `p` (0.0–1.0) of a set of samples.
///
/// The samples are sorted in place. An empty set has no value, and the caller
/// has already been told so by the caller of `record`: this function is only
/// called with at least one sample.
pub fn percentile(samples: &mut [f32], p: f32) -> f32 {
    debug_assert!(!samples.is_empty());
    samples.sort_by(|left, right| left.total_cmp(right));
    let index = ((samples.len() as f32 * p).ceil() as usize).saturating_sub(1);
    samples[index.min(samples.len() - 1)]
}

/// One line of the report: the window's frame count and its percentiles.
///
/// The samples are sorted in place; an empty window has no percentile, and
/// says so with zeros rather than a missing line.
///
/// `late` is the number of frames that took longer than the interval of the
/// screen: those are the frames that missed their slot, and the gate counts
/// them.
pub fn report_line(frames: u64, samples: &mut [f32], late: u64, adapter: &str) -> String {
    if samples.is_empty() {
        return format!(
            "frames={frames} gpu_ms p50=0.000 p95=0.000 max=0.000 late={late} adapter={adapter}"
        );
    }
    let p50 = percentile(samples, 0.50);
    let p95 = percentile(samples, 0.95);
    let max = samples[samples.len() - 1];
    format!(
        "frames={frames} gpu_ms p50={p50:.3} p95={p95:.3} max={max:.3} late={late} adapter={adapter}"
    )
}

/// The interval of the screen, in milliseconds.
pub fn interval_ms() -> f32 {
    std::env::var(INTERVAL_VARIABLE)
        .ok()
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(DEFAULT_INTERVAL_MS)
}

/// The two timestamps of one render pass.
pub struct GpuTimer {
    query_set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    readback: wgpu::Buffer,
    period: f32,
}

impl GpuTimer {
    /// A timer, if the device can stamp its passes.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        let query_set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("codeweaver-frame-timestamps"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("codeweaver-frame-timestamps-resolve"),
            size: 16,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("codeweaver-frame-timestamps-readback"),
            size: 16,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Some(Self {
            query_set,
            resolve,
            readback,
            period: queue.get_timestamp_period(),
        })
    }

    /// The timestamps a render pass should write.
    pub fn writes(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.query_set,
            beginning_of_pass_write_index: Some(0),
            end_of_pass_write_index: Some(1),
        }
    }

    /// Encodes the read back of the pass that has just been recorded.
    ///
    /// The resolve belongs in the same submission as the pass: the timestamps
    /// are only valid on the queue that wrote them.
    pub fn encode(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.resolve_query_set(&self.query_set, 0..2, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.readback, 0, 16);
    }

    /// The GPU time of the pass, in milliseconds, once it has finished.
    ///
    /// This waits for the GPU: it is a measurement, and the frame it measures
    /// cannot be pipelined with the next one while it is on. That is why the
    /// whole thing is off unless asked for.
    pub fn read(&self, device: &wgpu::Device) -> Option<f32> {
        let slice = self.readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device.poll(wgpu::PollType::Wait).ok()?;
        if receiver.recv().ok()?.is_err() {
            return None;
        }
        let range = slice.get_mapped_range();
        let stamps: &[u64] = bytemuck::cast_slice(&range);
        let (begin, end) = (stamps[0], stamps[1]);
        drop(range);
        self.readback.unmap();

        // A backend that cannot stamp writes zeros, and a clock that goes
        // backwards is not a measurement either.
        if end <= begin {
            return None;
        }
        Some((end - begin) as f32 * self.period / 1_000_000.0)
    }
}

/// The frame timing of this run: the timer, the samples, and the file.
pub struct FrameStats {
    timer: GpuTimer,
    samples: VecDeque<f32>,
    frames: u64,
    /// The frames of this window that took longer than the screen's interval.
    late: u64,
    /// The interval of the screen, in milliseconds.
    interval: f32,
    /// The adapter the run was made on.
    ///
    /// The numbers of a software adapter say nothing about the hardware, so
    /// the gate is told which one it is looking at.
    adapter: String,
    path: PathBuf,
}

impl FrameStats {
    /// Starts measuring, if the run asked for it and the device can do it.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, adapter: &str) -> Option<Self> {
        let path = path()?;
        let timer = GpuTimer::new(device, queue)?;
        Some(Self {
            timer,
            samples: VecDeque::with_capacity(CAPACITY),
            frames: 0,
            late: 0,
            interval: interval_ms(),
            adapter: adapter.to_owned(),
            path,
        })
    }

    /// The timestamps the frame's pass should write.
    pub fn writes(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        self.timer.writes()
    }

    /// Encodes the read back, before the frame is submitted.
    pub fn encode(&self, encoder: &mut wgpu::CommandEncoder) {
        self.timer.encode(encoder);
    }

    /// Records the frame that was just submitted, and writes a line when the
    /// window is full.
    ///
    /// Returns the GPU time of the frame, when the device could tell it: the
    /// scheduler charges the frame's share to it.
    pub fn after_submit(&mut self, device: &wgpu::Device) -> Option<f32> {
        self.frames += 1;
        let gpu_ms = self.timer.read(device);
        if let Some(ms) = gpu_ms {
            if self.samples.len() == CAPACITY {
                self.samples.pop_front();
            }
            self.samples.push_back(ms);
            // A frame that took longer than the interval of the screen missed
            // its slot: the screen showed the next one instead. Those are the
            // frames the red line of the roadmap counts.
            if ms > self.interval {
                self.late += 1;
            }
        }
        if self.frames.is_multiple_of(WINDOW as u64) {
            self.write_report();
            self.late = 0;
        }
        gpu_ms
    }

    fn write_report(&self) {
        if self.samples.is_empty() {
            return;
        }
        let mut samples: Vec<f32> = self.samples.iter().copied().collect();
        let line = report_line(WINDOW as u64, &mut samples, self.late, &self.adapter);
        use std::io::Write;
        // The folder of the file is made if it is not there: the file is named
        // by an environment variable, and a name that points into a folder
        // that does not exist should not quietly measure nothing.
        if let Some(folder) = self.path.parent()
            && !folder.as_os_str().is_empty()
        {
            let _ = std::fs::create_dir_all(folder);
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            let _ = writeln!(file, "{line}");
        }
    }

    /// The number of frames measured so far.
    pub fn frames(&self) -> u64 {
        self.frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_percentile_of_one_sample_is_that_sample() {
        let mut samples = [0.5];
        assert_eq!(percentile(&mut samples, 0.95), 0.5);
    }

    #[test]
    fn the_percentile_is_of_the_sorted_samples() {
        let mut samples = [3.0, 1.0, 2.0, 4.0, 5.0];
        // The 20 samples of a window are not needed: the index counts from
        // the sorted list, so five samples put p50 at the third.
        assert_eq!(percentile(&mut samples, 0.5), 3.0);
        assert_eq!(percentile(&mut samples, 0.95), 5.0);
        assert_eq!(percentile(&mut samples, 1.0), 5.0);
    }

    #[test]
    fn the_line_says_the_window_and_the_percentiles() {
        let mut sorted = [0.2, 0.4, 0.6, 0.8, 1.0];
        let line = report_line(120, &mut sorted, 0, "high-performance");
        assert_eq!(
            line,
            "frames=120 gpu_ms p50=0.600 p95=1.000 max=1.000 late=0 adapter=high-performance"
        );
    }

    #[test]
    fn the_line_says_how_many_frames_missed_their_slot() {
        let mut sorted = [0.2, 0.4];
        let line = report_line(120, &mut sorted, 3, "high-performance");
        assert!(line.contains("late=3"), "got {line}");
    }

    #[test]
    fn an_empty_window_reports_zeros() {
        // A window can pass without a single sample when the timer could not
        // read one; the line must still be a line, and not a panic.
        let mut sorted: [f32; 0] = [];
        assert_eq!(
            report_line(120, &mut sorted, 0, "high-performance"),
            "frames=120 gpu_ms p50=0.000 p95=0.000 max=0.000 late=0 adapter=high-performance"
        );
    }
}
