//! Determinate progress bar geometry.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProgressLayout {
    track: [f32; 4],
    fill: [f32; 4],
}

impl ProgressLayout {
    pub fn new(track: [f32; 4], value: f32) -> Self {
        assert!(track.into_iter().all(f32::is_finite));
        assert!(track[2] >= 0.0 && track[3] >= 0.0 && value.is_finite());
        let progress = value.clamp(0.0, 1.0);
        Self {
            track,
            fill: [track[0], track[1], track[2] * progress, track[3]],
        }
    }
    pub fn track_bounds(self) -> [f32; 4] {
        self.track
    }
    pub fn fill_bounds(self) -> [f32; 4] {
        self.fill
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_clamps_values_to_the_track() {
        assert_eq!(
            ProgressLayout::new([10.0, 20.0, 100.0, 4.0], 0.35).fill_bounds(),
            [10.0, 20.0, 35.0, 4.0]
        );
        assert_eq!(
            ProgressLayout::new([10.0, 20.0, 100.0, 4.0], 2.0).fill_bounds(),
            [10.0, 20.0, 100.0, 4.0]
        );
    }
}
