//! Placement for a popup attached to a point or a line of text.

/// Place a popup below the anchor when it fits, or above it otherwise.
///
/// The viewport is [x, y, width, height]. The anchor is in the same coordinate
/// space, and clearance is the distance from the anchor to the popup below it.
/// The returned [x, y, width, height] keeps the supplied size. The caller can
/// clip a popup that is larger than the viewport.
pub fn below_or_above(
    [anchor_x, anchor_y]: [f32; 2],
    [width, height]: [f32; 2],
    [left, top, viewport_width, viewport_height]: [f32; 4],
    clearance: f32,
) -> [f32; 4] {
    let below = anchor_y + clearance;
    let y = if below + height <= top + viewport_height {
        below
    } else {
        (anchor_y - height).max(top)
    };
    let x = anchor_x.min(left + viewport_width - width).max(left);
    [x, y, width, height]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_flips_above_and_stays_within_the_horizontal_edges() {
        let viewport = [20.0, 30.0, 200.0, 100.0];
        assert_eq!(
            below_or_above([210.0, 60.0], [80.0, 50.0], viewport, 20.0),
            [140.0, 80.0, 80.0, 50.0],
        );
        assert_eq!(
            below_or_above([210.0, 100.0], [80.0, 50.0], viewport, 20.0),
            [140.0, 50.0, 80.0, 50.0],
        );
        assert_eq!(
            below_or_above([10.0, 50.0], [300.0, 150.0], viewport, 20.0),
            [20.0, 30.0, 300.0, 150.0],
        );
    }
}
