//! Deterministic animation state driven by caller-supplied elapsed time.

use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Easing {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    SmoothStep,
}

impl Easing {
    pub fn sample(self, progress: f32) -> f32 {
        assert!(progress.is_finite());
        let t = progress.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t * t,
            Self::EaseOut => 1.0 - (1.0 - t).powi(3),
            Self::EaseInOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Self::SmoothStep => t * t * (3.0 - 2.0 * t),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tween {
    pub start: f32,
    pub end: f32,
    pub duration: f32,
    pub delay: f32,
    pub easing: Easing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TweenSample {
    pub value: f32,
    pub progress: f32,
    pub finished: bool,
}

impl Tween {
    pub fn new(start: f32, end: f32, duration: f32, easing: Easing) -> Self {
        assert!(start.is_finite() && end.is_finite());
        assert!(duration.is_finite() && duration >= 0.0);
        Self {
            start,
            end,
            duration,
            delay: 0.0,
            easing,
        }
    }

    pub fn sample(self, elapsed: f32) -> TweenSample {
        assert!(elapsed.is_finite() && elapsed >= 0.0);
        assert!(self.delay.is_finite() && self.delay >= 0.0);
        let active = (elapsed - self.delay).max(0.0);
        let progress = if self.duration == 0.0 {
            if elapsed >= self.delay { 1.0 } else { 0.0 }
        } else {
            (active / self.duration).clamp(0.0, 1.0)
        };
        let eased = self.easing.sample(progress);
        TweenSample {
            value: self.start + (self.end - self.start) * eased,
            progress,
            finished: elapsed >= self.delay + self.duration,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub mass: f32,
    pub value_epsilon: f32,
    pub velocity_epsilon: f32,
}

impl Spring {
    pub fn new(value: f32, target: f32) -> Self {
        assert!(value.is_finite() && target.is_finite());
        Self {
            value,
            target,
            velocity: 0.0,
            stiffness: 240.0,
            damping: 28.0,
            mass: 1.0,
            value_epsilon: 0.001,
            velocity_epsilon: 0.001,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        assert!(target.is_finite());
        self.target = target;
    }

    /// Advances using bounded semi-implicit Euler substeps. Large frame gaps
    /// remain stable instead of producing a single explosive integration step.
    pub fn advance(&mut self, delta: f32) -> bool {
        assert!(delta.is_finite() && delta >= 0.0);
        assert!(self.stiffness.is_finite() && self.stiffness >= 0.0);
        assert!(self.damping.is_finite() && self.damping >= 0.0);
        assert!(self.mass.is_finite() && self.mass > 0.0);
        let mut remaining = delta.min(1.0);
        while remaining > 0.0 {
            let step = remaining.min(1.0 / 120.0);
            let force = -self.stiffness * (self.value - self.target) - self.damping * self.velocity;
            self.velocity += force / self.mass * step;
            self.value += self.velocity * step;
            remaining -= step;
        }
        if self.settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }

    pub fn settled(self) -> bool {
        (self.value - self.target).abs() <= self.value_epsilon
            && self.velocity.abs() <= self.velocity_epsilon
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VisibilityPhase {
    #[default]
    Hidden,
    Entering,
    Visible,
    Exiting,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisibilityTransition {
    phase: VisibilityPhase,
    progress: f32,
    enter_duration: f32,
    exit_duration: f32,
    easing: Easing,
}

impl VisibilityTransition {
    pub fn new(visible: bool, enter_duration: f32, exit_duration: f32, easing: Easing) -> Self {
        assert!(enter_duration.is_finite() && enter_duration >= 0.0);
        assert!(exit_duration.is_finite() && exit_duration >= 0.0);
        Self {
            phase: if visible {
                VisibilityPhase::Visible
            } else {
                VisibilityPhase::Hidden
            },
            progress: if visible { 1.0 } else { 0.0 },
            enter_duration,
            exit_duration,
            easing,
        }
    }

    pub const fn phase(self) -> VisibilityPhase {
        self.phase
    }

    pub fn progress(self) -> f32 {
        self.easing.sample(self.progress)
    }

    pub fn is_present(self) -> bool {
        self.phase != VisibilityPhase::Hidden
    }

    /// Reverses from the current progress instead of restarting at an edge.
    pub fn set_visible(&mut self, visible: bool) -> bool {
        let next = if visible {
            if self.progress >= 1.0 {
                VisibilityPhase::Visible
            } else {
                VisibilityPhase::Entering
            }
        } else if self.progress <= 0.0 {
            VisibilityPhase::Hidden
        } else {
            VisibilityPhase::Exiting
        };
        let changed = self.phase != next;
        self.phase = next;
        changed
    }

    /// Returns whether another frame is needed.
    pub fn advance(&mut self, delta: f32) -> bool {
        assert!(delta.is_finite() && delta >= 0.0);
        match self.phase {
            VisibilityPhase::Entering => {
                self.progress = if self.enter_duration == 0.0 {
                    1.0
                } else {
                    (self.progress + delta / self.enter_duration).min(1.0)
                };
                if self.progress >= 1.0 {
                    self.phase = VisibilityPhase::Visible;
                }
            }
            VisibilityPhase::Exiting => {
                self.progress = if self.exit_duration == 0.0 {
                    0.0
                } else {
                    (self.progress - delta / self.exit_duration).max(0.0)
                };
                if self.progress <= 0.0 {
                    self.phase = VisibilityPhase::Hidden;
                }
            }
            VisibilityPhase::Hidden | VisibilityPhase::Visible => {}
        }
        matches!(
            self.phase,
            VisibilityPhase::Entering | VisibilityPhase::Exiting
        )
    }

    pub fn collapse_extent(self, full_extent: f32) -> f32 {
        assert!(full_extent.is_finite() && full_extent >= 0.0);
        full_extent * self.progress()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaretBlink {
    pub on_duration: f32,
    pub off_duration: f32,
    reset_at: f32,
}

impl Default for CaretBlink {
    fn default() -> Self {
        Self {
            on_duration: 0.53,
            off_duration: 0.53,
            reset_at: 0.0,
        }
    }
}

impl CaretBlink {
    pub fn reset(&mut self, elapsed: f32) {
        assert!(elapsed.is_finite() && elapsed >= 0.0);
        self.reset_at = elapsed;
    }

    pub fn visible(self, elapsed: f32, focused: bool, reduced_motion: bool) -> bool {
        assert!(elapsed.is_finite() && elapsed >= 0.0);
        if !focused {
            return false;
        }
        if reduced_motion {
            return true;
        }
        assert!(self.on_duration.is_finite() && self.on_duration >= 0.0);
        assert!(self.off_duration.is_finite() && self.off_duration >= 0.0);
        let cycle = self.on_duration + self.off_duration;
        cycle == 0.0 || (elapsed - self.reset_at).max(0.0) % cycle < self.on_duration
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IndeterminateProgress {
    pub first: [f32; 2],
    pub second: Option<[f32; 2]>,
}

impl IndeterminateProgress {
    /// Returns normalized `[start, length]` segments. A wrapping segment is
    /// split so each result remains inside `0..=1`.
    pub fn sample(elapsed: f32, period: f32, segment_length: f32) -> Self {
        assert!(elapsed.is_finite() && elapsed >= 0.0);
        assert!(period.is_finite() && period > 0.0);
        assert!(segment_length.is_finite() && (0.0..=1.0).contains(&segment_length));
        let phase = (elapsed / period).fract();
        let eased = 0.5 - (phase * 2.0 * PI).cos() * 0.5;
        let start = (phase + eased * 0.25) % 1.0;
        if start + segment_length <= 1.0 {
            Self {
                first: [start, segment_length],
                second: None,
            }
        } else {
            let first_length = 1.0 - start;
            Self {
                first: [start, first_length],
                second: Some([0.0, segment_length - first_length]),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tween_honors_delay_easing_and_completion() {
        let mut tween = Tween::new(10.0, 20.0, 2.0, Easing::SmoothStep);
        tween.delay = 1.0;
        assert_eq!(tween.sample(0.5).value, 10.0);
        assert_eq!(tween.sample(2.0).value, 15.0);
        assert!(tween.sample(3.0).finished);
    }

    #[test]
    fn spring_converges_and_snaps_to_the_exact_target() {
        let mut spring = Spring::new(0.0, 1.0);
        for _ in 0..300 {
            spring.advance(1.0 / 60.0);
        }
        assert!(spring.settled());
        assert_eq!(spring.value, 1.0);
        assert_eq!(spring.velocity, 0.0);
    }

    #[test]
    fn visibility_reverses_without_jumping_and_drives_collapse() {
        let mut transition = VisibilityTransition::new(false, 1.0, 2.0, Easing::Linear);
        transition.set_visible(true);
        assert!(transition.advance(0.5));
        assert_eq!(transition.progress(), 0.5);
        transition.set_visible(false);
        assert!(transition.advance(0.5));
        assert_eq!(transition.progress(), 0.25);
        assert_eq!(transition.collapse_extent(200.0), 50.0);
        transition.advance(0.5);
        assert_eq!(transition.phase(), VisibilityPhase::Hidden);
    }

    #[test]
    fn caret_reset_and_reduced_motion_are_deterministic() {
        let mut blink = CaretBlink::default();
        assert!(blink.visible(0.1, true, false));
        assert!(!blink.visible(0.8, true, false));
        blink.reset(0.8);
        assert!(blink.visible(0.8, true, false));
        assert!(blink.visible(100.0, true, true));
        assert!(!blink.visible(0.0, false, true));
    }

    #[test]
    fn indeterminate_segment_wraps_without_leaving_the_track() {
        for frame in 0..100 {
            let sample = IndeterminateProgress::sample(frame as f32 / 60.0, 1.4, 0.3);
            assert!(sample.first[0] >= 0.0 && sample.first[0] + sample.first[1] <= 1.0);
            if let Some(second) = sample.second {
                assert_eq!(second[0], 0.0);
                assert!(second[1] <= 0.3);
            }
        }
    }
}
