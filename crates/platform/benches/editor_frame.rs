//! Benchmarks for the editor body.
//!
//! The plan's §9 sets "keyboard input to picture update" at P95 below 16 ms
//! and asks for a benchmark behind every target. This measures the part of
//! that budget the editor spends before the GPU is involved: measuring the
//! text of the visible lines, laying them out, and the lookups a keystroke
//! does.
//!
//! The budget of each case lives in `perf/budgets.toml`; `tools/perf-gate.ps1`
//! reads this table and enforces it. The program only prints the numbers.
//!
//! The measurements use the real font stack 鈥?measuring needs the font
//! system and the shaping, but no GPU, so the numbers are the ones the
//! running editor pays.
//!
//! Every case is measured twice: cold, when nothing has been shaped yet and
//! the editor has to shape every line it shows, and warm, when the lines on
//! screen are already shaped. The warm number is the one a keystroke pays,
//! because typing only changes the line that was typed on.
//!
//! Run with:
//!
//! ```powershell
//! cargo bench -p mobius-platform
//! ```

use std::time::{Duration, Instant};

use mobius_platform::editor_view::ShaperMeasurer;
use mobius_platform::zoom::{DEFAULT_FONT_SIZE as FONT_SIZE, DEFAULT_LINE_HEIGHT as LINE_HEIGHT};
use mobius_render::{TextFamily, TextShaper};
use mobius_text::Buffer;
use mobius_ui::TextLayout;

/// The width of the measured viewport, in logical pixels.
const VIEWPORT_WIDTH: f32 = 900.0;
/// The width the drawing gives a run, so the renderer does not wrap it
/// again.
const DRAW_WIDTH: f32 = VIEWPORT_WIDTH * 2.0;

/// A source file with `lines` lines of code.
fn document(lines: usize) -> Buffer {
    let mut text = String::with_capacity(lines * 48);
    for index in 0..lines {
        text.push_str(&format!("    let value_{index} = compute({index});\n"));
    }
    Buffer::new(text)
}

/// The statistics a benchmark reports.
struct Measurement {
    label: String,
    samples: Vec<Duration>,
}

impl Measurement {
    fn new(label: impl Into<String>) -> Self {
        Measurement {
            label: label.into(),
            samples: Vec::new(),
        }
    }

    fn record(&mut self, elapsed: Duration) {
        self.samples.push(elapsed);
    }

    fn median(&self) -> Duration {
        let mut sorted = self.samples.clone();
        sorted.sort();
        sorted[sorted.len() / 2]
    }

    fn p95(&self) -> Duration {
        let mut sorted = self.samples.clone();
        sorted.sort();
        let index = ((sorted.len() as f64 * 0.95).ceil() as usize).saturating_sub(1);
        sorted[index.min(sorted.len() - 1)]
    }

    fn mean_ms(&self) -> f64 {
        let total: Duration = self.samples.iter().sum();
        total.as_secs_f64() * 1000.0 / self.samples.len() as f64
    }
}

/// Runs `body` repeatedly and records how long each run took.
fn measure(label: impl Into<String>, iterations: usize, mut body: impl FnMut()) -> Measurement {
    let mut measurement = Measurement::new(label);
    for _ in 0..iterations {
        let start = Instant::now();
        body();
        measurement.record(start.elapsed());
    }
    measurement
}

/// Measures the layout of a viewport: what a keystroke pays for the lines it
/// shows.
///
/// `cold` says whether the lines have to be shaped first. The document is
/// prepared outside the loop, and so is the font system: only the work of
/// the frame itself is measured.
fn bench_layout(lines: usize, visible: usize, cold: bool) -> Measurement {
    let buffer = document(lines);
    let mut shaper = TextShaper::new();
    let label = format!(
        "layout_{}/{lines}-lines/{visible}-visible",
        if cold { "cold" } else { "warm" }
    );
    measure(label, 50, || {
        if cold {
            shaper.clear_cache();
        }
        let mut measurer = ShaperMeasurer::new(&mut shaper, TextFamily::Monospace);
        let layout = TextLayout::build(
            &buffer,
            0,
            visible,
            VIEWPORT_WIDTH,
            FONT_SIZE,
            LINE_HEIGHT,
            &[],
            &mut measurer,
        );
        std::hint::black_box(layout.lines.len());
    })
}

/// Measures a whole frame of text work: the layout measures every visible
/// line, and the drawing shapes every visible line again.
fn bench_frame_text(lines: usize, visible: usize, cold: bool) -> Measurement {
    let buffer = document(lines);
    let mut shaper = TextShaper::new();
    let label = format!(
        "frame_text_{}/{lines}-lines/{visible}-visible",
        if cold { "cold" } else { "warm" }
    );
    measure(label, 50, || {
        if cold {
            shaper.clear_cache();
        }
        let layout = {
            let mut measurer = ShaperMeasurer::new(&mut shaper, TextFamily::Monospace);
            TextLayout::build(
                &buffer,
                0,
                visible,
                VIEWPORT_WIDTH,
                FONT_SIZE,
                LINE_HEIGHT,
                &[],
                &mut measurer,
            )
        };
        // The drawing shapes every visible line a second time.
        for line in &layout.lines {
            let id = shaper.shape(
                &line.text,
                FONT_SIZE,
                LINE_HEIGHT,
                TextFamily::Monospace,
                Some(DRAW_WIDTH),
                Some(LINE_HEIGHT),
            );
            std::hint::black_box(id);
        }
    })
}

/// Measures one hit test: what a click on a line of text costs.
fn bench_hit_test(lines: usize) -> Measurement {
    let buffer = document(lines);
    let mut shaper = TextShaper::new();
    let mut measurer = ShaperMeasurer::new(&mut shaper, TextFamily::Monospace);
    let layout = TextLayout::build(
        &buffer,
        0,
        40,
        VIEWPORT_WIDTH,
        FONT_SIZE,
        LINE_HEIGHT,
        &[],
        &mut measurer,
    );
    measure(format!("hit_test/{lines}-lines"), 10_000, || {
        std::hint::black_box(layout.hit_test(123.0, 11.0));
    })
}

/// Measures the lookup of the line the caret is on: what every caret move
/// pays.
fn bench_line_lookup(lines: usize) -> Measurement {
    let buffer = document(lines);
    let offset = buffer.len().0 / 2;
    measure(format!("caret_line/{lines}-lines"), 10_000, || {
        std::hint::black_box(buffer.line_of_offset(offset));
    })
}

fn main() {
    let measurements: Vec<Measurement> = vec![
        bench_layout(10_000, 40, true),
        bench_layout(10_000, 40, false),
        bench_layout(10_000, 200, true),
        bench_layout(10_000, 200, false),
        bench_frame_text(10_000, 40, true),
        bench_frame_text(10_000, 40, false),
        bench_hit_test(10_000),
        bench_line_lookup(10_000),
    ];

    println!(
        "{:<42} {:>12} {:>12} {:>12}",
        "case", "median", "p95", "mean"
    );
    println!("{}", "-".repeat(82));
    for measurement in &measurements {
        println!(
            "{:<42} {:>12} {:>12} {:>12}",
            measurement.label,
            format!("{:.3} ms", measurement.median().as_secs_f64() * 1000.0),
            format!("{:.3} ms", measurement.p95().as_secs_f64() * 1000.0),
            format!("{:.3} ms", measurement.mean_ms()),
        );
    }
}
