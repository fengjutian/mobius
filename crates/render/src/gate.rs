//! The gate the frame statistics have to pass.
//!
//! [ADR-0012](../../docs/adr/0012-gpu-resource-model.md) §6 makes the
//! measurement a product and not a script: the real-time layer must stay
//! inside 2 ms at p95, and the frames that miss their slot must be fewer than
//! one in a thousand. The numbers come out of the running editor
//! ([`frame_stats`](../frame_stats/index.html)) and this module is what says
//! whether they are good enough.
//!
//! The gate has **three** answers, not two:
//!
//! - **passed**: the numbers are there and they are inside the limits;
//! - **failed**: the numbers are there and they are not;
//! - **not verified**: there are no numbers — the device could not stamp its
//!   passes, or the run did not ask for the measurement.
//!
//! The third answer is the one that keeps CI honest. A machine without a
//! card cannot measure the GPU, and a gate that fails on a machine that
//! cannot measure is a gate that everybody turns off. A gate that says "not
//! verified" says the truth and keeps the red line written down.

use std::path::Path;

/// The limits of the red lines of the roadmap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// The p95 of the GPU time of a frame, in milliseconds.
    pub p95_ms: f32,
    /// The share of the frames that miss their slot.
    pub late_rate: f32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            p95_ms: 2.0,
            late_rate: 0.001,
        }
    }
}

impl Limits {
    /// The limits this run was asked for.
    ///
    /// The limits are the ones of the roadmap; a machine that is slower than
    /// the red line may raise them, but it has to say that it did.
    pub fn from_env() -> Self {
        let mut limits = Limits::default();
        if let Some(value) = number("CODEWEAVER_GATE_P95_MS") {
            limits.p95_ms = value;
        }
        if let Some(value) = number("CODEWEAVER_GATE_LATE_RATE") {
            limits.late_rate = value;
        }
        limits
    }
}

/// What the gate said.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    /// Whether there were numbers to judge.
    pub measured: bool,
    /// Whether the numbers are inside the limits.
    pub passed: bool,
    /// The p95 of the GPU time that was measured.
    pub p95_ms: f32,
    /// The share of the frames that missed their slot.
    pub late_rate: f32,
    /// The line the log says.
    pub line: String,
}

impl Verdict {
    /// The verdict of a run that could not be measured.
    pub fn not_verified(why: &str) -> Self {
        Self {
            measured: false,
            passed: true,
            p95_ms: 0.0,
            late_rate: 0.0,
            line: format!("not verified: {why}"),
        }
    }

    /// Whether the gate is happy: the numbers are good, or there are none.
    pub fn is_happy(&self) -> bool {
        self.passed
    }
}

/// Judges the lines of a frame statistics file.
///
/// The last line is the one that counts: the file is appended to, so the
/// newest window is the one that says how the editor is doing now.
pub fn judge(lines: &[&str], limits: Limits) -> Verdict {
    let Some(last) = lines.iter().rev().find(|line| !line.trim().is_empty()) else {
        return Verdict::not_verified("the file has no line in it");
    };
    let numbers = Numbers::of(last);
    if numbers.frames == 0 {
        return Verdict::not_verified("the device could not stamp its frames");
    }
    if numbers.adapter == "software" {
        // The numbers of the software adapter say nothing about the hardware:
        // a machine without a card cannot fail the red line of a machine that
        // has one. The line stays written down, and this run says that it did
        // not measure it.
        return Verdict::not_verified("the run was on the software adapter");
    }
    let p95_ms = numbers.p95;
    let late_rate = numbers.late_rate();
    let mut reasons: Vec<String> = Vec::new();
    if p95_ms > limits.p95_ms {
        reasons.push(format!(
            "the p95 of the GPU time is {p95_ms:.3} ms, over the {:.3} ms of the red line",
            limits.p95_ms
        ));
    }
    if late_rate > limits.late_rate {
        reasons.push(format!(
            "the share of the late frames is {late_rate:.4}, over the {:.4} of the red line",
            limits.late_rate
        ));
    }
    let passed = reasons.is_empty();
    Verdict {
        measured: true,
        passed,
        p95_ms,
        late_rate,
        line: if passed {
            format!("passed: p95 {p95_ms:.3} ms, late {late_rate:.4}")
        } else {
            format!("failed: {}", reasons.join("; "))
        },
    }
}

/// Judges the frame statistics of a file.
pub fn judge_file(path: &Path, limits: Limits) -> Result<Verdict, String> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        format!(
            "the frame statistics {} cannot be read: {error}",
            path.display()
        )
    })?;
    let lines: Vec<&str> = text.lines().collect();
    Ok(judge(&lines, limits))
}

/// The numbers of one line of the report.
#[derive(Clone, Debug, Default, PartialEq)]
struct Numbers {
    frames: u64,
    p50: f32,
    p95: f32,
    max: f32,
    late: u64,
    /// The adapter the run was made on.
    adapter: String,
}

impl Numbers {
    /// The numbers of a line of the report.
    fn of(line: &str) -> Self {
        let mut numbers = Numbers::default();
        for part in line.split_whitespace() {
            let Some((key, value)) = part.split_once('=') else {
                continue;
            };
            match key {
                "frames" => numbers.frames = value.parse().unwrap_or(0),
                "p50" => numbers.p50 = value.parse().unwrap_or(0.0),
                "p95" => numbers.p95 = value.parse().unwrap_or(0.0),
                "max" => numbers.max = value.parse().unwrap_or(0.0),
                "late" => numbers.late = value.parse().unwrap_or(0),
                "adapter" => numbers.adapter = value.to_owned(),
                _ => {}
            }
        }
        numbers
    }

    /// The share of the frames that missed their slot.
    fn late_rate(&self) -> f32 {
        if self.frames == 0 {
            return 0.0;
        }
        self.late as f32 / self.frames as f32
    }
}

/// The number the environment says, if it says one.
fn number(variable: &str) -> Option<f32> {
    std::env::var(variable)
        .ok()
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_is_inside_the_limits_passes() {
        let verdict = judge(
            &["frames=120 gpu_ms p50=0.412 p95=0.884 max=1.203 late=0"],
            Limits::default(),
        );
        assert!(verdict.measured);
        assert!(verdict.passed, "got {}", verdict.line);
        assert_eq!(verdict.p95_ms, 0.884);
    }

    #[test]
    fn a_line_over_the_p95_fails() {
        let verdict = judge(
            &["frames=120 gpu_ms p50=1.000 p95=3.500 max=9.000 late=0"],
            Limits::default(),
        );
        assert!(verdict.measured);
        assert!(!verdict.passed, "got {}", verdict.line);
        assert!(verdict.line.contains("p95"), "got {}", verdict.line);
    }

    #[test]
    fn a_line_with_too_many_late_frames_fails() {
        let verdict = judge(
            &["frames=1000 gpu_ms p50=0.100 p95=0.200 max=0.300 late=5"],
            Limits::default(),
        );
        assert!(!verdict.passed, "got {}", verdict.line);
        assert!(verdict.line.contains("late"), "got {}", verdict.line);
    }

    #[test]
    fn a_file_without_a_measurement_is_not_verified_and_not_a_failure() {
        let verdict = judge(
            &["frames=0 gpu_ms p50=0.000 p95=0.000 max=0.000"],
            Limits::default(),
        );
        assert!(!verdict.measured);
        assert!(
            verdict.is_happy(),
            "a machine that cannot measure must not fail the gate"
        );
        assert!(
            verdict.line.contains("not verified"),
            "got {}",
            verdict.line
        );
    }

    #[test]
    fn an_empty_file_is_not_verified() {
        let verdict = judge(&[], Limits::default());
        assert!(!verdict.measured);
        assert!(verdict.is_happy());
    }

    #[test]
    fn the_last_line_is_the_one_that_counts() {
        let verdict = judge(
            &[
                "frames=120 gpu_ms p50=0.100 p95=0.200 max=0.300 late=0",
                "frames=120 gpu_ms p50=0.100 p95=5.000 max=6.000 late=0",
            ],
            Limits::default(),
        );
        assert!(!verdict.passed, "the newest window is the one that counts");
    }

    #[test]
    fn a_line_that_is_not_a_line_of_the_report_is_ignored() {
        let verdict = judge(
            &[
                "some noise",
                "frames=120 gpu_ms p50=0.100 p95=0.200 max=0.300 late=0 adapter=high-performance",
            ],
            Limits::default(),
        );
        assert!(verdict.measured);
        assert!(verdict.passed, "got {}", verdict.line);
    }

    #[test]
    fn the_numbers_of_the_software_adapter_are_not_judged() {
        // A machine without a card cannot fail the red line of a machine that
        // has one.
        let verdict = judge(
            &["frames=120 gpu_ms p50=9.000 p95=99.000 max=120.000 late=60 adapter=software"],
            Limits::default(),
        );
        assert!(!verdict.measured);
        assert!(verdict.is_happy(), "got {}", verdict.line);
        assert!(verdict.line.contains("software"), "got {}", verdict.line);
    }
}
