//! The drill of the faults the red lines are about.
//!
//! ```text
//! cargo run -p mobius-render --bin fault-drill -- [--report <file>]
//! ```
//!
//! The roadmap ([GPU_AI_ROADMAP](../../docs/GPU_AI_ROADMAP.md) §2) asks for
//! three things to hold when the device is under pressure: the memory may be
//! full without the editor crashing, a device that is lost has to be made
//! again, and the background layer must not make the frame late. The drill
//! runs the production parts under those faults and says what happened.
//!
//! Three answers, three exits:
//!
//! - `0` — every drill held;
//! - `1` — a drill did not hold, and the line says why;
//! - `2` — the drill could not run (the arguments are wrong).
//!
//! A drill that could not measure says so and does not fail: a machine
//! without a device cannot fail the red line of a machine that has one. The
//! line stays written down.

use std::path::PathBuf;

use mobius_render::{
    AdapterChoice, Budget, Quotas, device_drill, device_megabytes, memory_drill, scheduler_drill,
};

/// How many frames the memory drill asks for.
const MEMORY_FRAMES: u32 = 60;

/// How many frames the scheduler drill draws.
const SCHEDULER_FRAMES: u32 = 1200;

/// What one frame of the editor costs the real-time layer, in milliseconds.
///
/// It is the number the roadmap's red line is about (2 ms at p95); the drill
/// draws frames of this size while the background layer is full.
const FRAME_MS: f32 = 1.5;

fn main() {
    let mut args = std::env::args().skip(1);
    let mut report: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--report" => {
                let Some(path) = args.next() else {
                    eprintln!("usage: fault-drill [--report <file>]");
                    std::process::exit(2);
                };
                report = Some(PathBuf::from(path));
            }
            other => {
                eprintln!("unknown argument: {other}");
                eprintln!("usage: fault-drill [--report <file>]");
                std::process::exit(2);
            }
        }
    }

    // The memory: the device is filled to 95% and the editor keeps asking.
    let quotas = Quotas::from_env();
    let memory = memory_drill(quotas, device_megabytes(), MEMORY_FRAMES);
    println!("{}", memory.line);

    // The background layer: it is full every frame, and the frame is drawn.
    let scheduler = scheduler_drill(Budget::from_env(), SCHEDULER_FRAMES, FRAME_MS);
    println!("{}", scheduler.line);

    // The device: it is lost on purpose, and another one is made.
    let device = pollster::block_on(device_drill(AdapterChoice::from_env()));
    println!("{}", device.line);

    let lines = [
        memory.line.clone(),
        scheduler.line.clone(),
        device.line.clone(),
    ];
    if let Some(path) = &report
        && let Some(folder) = path.parent()
        && !folder.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(folder);
    }
    if let Some(path) = report {
        let mut text = lines.join("\n");
        text.push('\n');
        if let Err(error) = std::fs::write(&path, text) {
            eprintln!("the report {} cannot be written: {error}", path.display());
        }
    }

    // A drill that could not measure is not a failure: it says so.
    let mut failed = Vec::new();
    if !memory.passed() {
        failed.push("memory");
    }
    if !scheduler.passed() {
        failed.push("scheduler");
    }
    if device.measured() && !device.passed() {
        failed.push("device");
    }
    if !failed.is_empty() {
        eprintln!("the drill did not hold: {}", failed.join(", "));
        std::process::exit(1);
    }
}
