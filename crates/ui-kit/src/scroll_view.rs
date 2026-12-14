//! Pixel scrolling and overlay scrollbar geometry for two-dimensional content.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollAxis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollViewLayout {
    viewport: [f32; 4],
    content_size: [f32; 2],
}

impl ScrollViewLayout {
    /// Build a scroll view from `[x, y, width, height]` and content `[width, height]`.
    pub fn new(viewport: [f32; 4], content_size: [f32; 2]) -> Self {
        assert!(viewport.into_iter().all(f32::is_finite));
        assert!(content_size.into_iter().all(f32::is_finite));
        assert!(viewport[2] >= 0.0 && viewport[3] >= 0.0);
        assert!(content_size[0] >= 0.0 && content_size[1] >= 0.0);
        Self {
            viewport,
            content_size,
        }
    }

    pub fn viewport(self) -> [f32; 4] {
        self.viewport
    }

    pub fn content_size(self) -> [f32; 2] {
        self.content_size
    }

    pub fn max_offset(self) -> [f32; 2] {
        [
            (self.content_size[0] - self.viewport[2]).max(0.0),
            (self.content_size[1] - self.viewport[3]).max(0.0),
        ]
    }

    pub fn clamp_offset(self, offset: [f32; 2]) -> [f32; 2] {
        assert!(offset.into_iter().all(f32::is_finite));
        let max = self.max_offset();
        [offset[0].clamp(0.0, max[0]), offset[1].clamp(0.0, max[1])]
    }

    pub fn scroll_by(self, offset: [f32; 2], delta: [f32; 2]) -> [f32; 2] {
        assert!(delta.into_iter().all(f32::is_finite));
        let offset = self.clamp_offset(offset);
        self.clamp_offset([offset[0] + delta[0], offset[1] + delta[1]])
    }

    /// Return `[x, y, width, height]` in content coordinates.
    pub fn visible_content(self, offset: [f32; 2]) -> [f32; 4] {
        let offset = self.clamp_offset(offset);
        [
            offset[0],
            offset[1],
            self.viewport[2].min(self.content_size[0]),
            self.viewport[3].min(self.content_size[1]),
        ]
    }

    /// Move as little as possible to reveal a content-space rectangle.
    pub fn ensure_visible(self, offset: [f32; 2], rect: [f32; 4]) -> [f32; 2] {
        assert!(rect.into_iter().all(f32::is_finite));
        assert!(rect[2] >= 0.0 && rect[3] >= 0.0);
        let offset = self.clamp_offset(offset);
        self.clamp_offset([
            reveal_axis(offset[0], self.viewport[2], rect[0], rect[2]),
            reveal_axis(offset[1], self.viewport[3], rect[1], rect[3]),
        ])
    }

    pub fn horizontal_scrollbar(
        self,
        offset: [f32; 2],
        thickness: f32,
        min_thumb: f32,
    ) -> Option<ScrollbarLayout> {
        self.scrollbar(ScrollAxis::Horizontal, offset, thickness, min_thumb)
    }

    pub fn vertical_scrollbar(
        self,
        offset: [f32; 2],
        thickness: f32,
        min_thumb: f32,
    ) -> Option<ScrollbarLayout> {
        self.scrollbar(ScrollAxis::Vertical, offset, thickness, min_thumb)
    }

    fn scrollbar(
        self,
        axis: ScrollAxis,
        offset: [f32; 2],
        thickness: f32,
        min_thumb: f32,
    ) -> Option<ScrollbarLayout> {
        assert!(thickness.is_finite() && thickness > 0.0);
        assert!(min_thumb.is_finite() && min_thumb > 0.0);
        let offset = self.clamp_offset(offset);
        let (index, track, track_start, track_extent, viewport_extent, content_extent) = match axis
        {
            ScrollAxis::Horizontal => {
                let thickness = thickness.min(self.viewport[3]);
                (
                    0,
                    [
                        self.viewport[0],
                        self.viewport[1] + self.viewport[3] - thickness,
                        self.viewport[2],
                        thickness,
                    ],
                    self.viewport[0],
                    self.viewport[2],
                    self.viewport[2],
                    self.content_size[0],
                )
            }
            ScrollAxis::Vertical => {
                let thickness = thickness.min(self.viewport[2]);
                (
                    1,
                    [
                        self.viewport[0] + self.viewport[2] - thickness,
                        self.viewport[1],
                        thickness,
                        self.viewport[3],
                    ],
                    self.viewport[1],
                    self.viewport[3],
                    self.viewport[3],
                    self.content_size[1],
                )
            }
        };
        let max_offset = self.max_offset()[index];
        if max_offset == 0.0 || track_extent <= 0.0 {
            return None;
        }
        let thumb_extent = (track_extent * viewport_extent / content_extent)
            .max(min_thumb)
            .min(track_extent);
        let travel = track_extent - thumb_extent;
        let thumb_start = track_start + offset[index] / max_offset * travel;
        let thumb = match axis {
            ScrollAxis::Horizontal => [thumb_start, track[1], thumb_extent, track[3]],
            ScrollAxis::Vertical => [track[0], thumb_start, track[2], thumb_extent],
        };
        Some(ScrollbarLayout {
            axis,
            track,
            thumb,
            track_start,
            travel,
            max_offset,
        })
    }
}

fn reveal_axis(offset: f32, viewport: f32, start: f32, extent: f32) -> f32 {
    if extent >= viewport || start < offset {
        start
    } else if start + extent > offset + viewport {
        start + extent - viewport
    } else {
        offset
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarLayout {
    pub axis: ScrollAxis,
    pub track: [f32; 4],
    pub thumb: [f32; 4],
    track_start: f32,
    travel: f32,
    max_offset: f32,
}

impl ScrollbarLayout {
    /// Map a pointer coordinate on the scrollbar's primary axis to a content offset.
    pub fn offset_at(self, pointer: f32, grab_offset: f32) -> f32 {
        assert!(pointer.is_finite());
        assert!(grab_offset.is_finite());
        if self.travel == 0.0 {
            return 0.0;
        }
        ((pointer - grab_offset - self.track_start) / self.travel).clamp(0.0, 1.0) * self.max_offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_and_visible_content_are_clamped_on_both_axes() {
        let view = ScrollViewLayout::new([10.0, 20.0, 300.0, 200.0], [900.0, 700.0]);
        assert_eq!(view.max_offset(), [600.0, 500.0]);
        assert_eq!(view.scroll_by([580.0, 490.0], [50.0, 50.0]), [600.0, 500.0]);
        assert_eq!(
            view.visible_content([30.0, 40.0]),
            [30.0, 40.0, 300.0, 200.0]
        );
    }

    #[test]
    fn revealing_moves_only_the_axes_outside_the_viewport() {
        let view = ScrollViewLayout::new([0.0, 0.0, 100.0, 80.0], [500.0, 400.0]);
        assert_eq!(
            view.ensure_visible([20.0, 30.0], [50.0, 100.0, 20.0, 10.0]),
            [20.0, 30.0]
        );
        assert_eq!(
            view.ensure_visible([20.0, 30.0], [5.0, 105.0, 10.0, 20.0]),
            [5.0, 45.0]
        );
        assert_eq!(
            view.ensure_visible([20.0, 30.0], [200.0, 100.0, 150.0, 10.0]),
            [200.0, 30.0]
        );
    }

    #[test]
    fn scrollbars_map_thumb_dragging_back_to_content_offsets() {
        let view = ScrollViewLayout::new([10.0, 20.0, 300.0, 200.0], [900.0, 700.0]);
        let horizontal = view
            .horizontal_scrollbar([300.0, 250.0], 10.0, 24.0)
            .unwrap();
        assert_eq!(horizontal.track, [10.0, 210.0, 300.0, 10.0]);
        assert_eq!(horizontal.thumb, [110.0, 210.0, 100.0, 10.0]);
        assert_eq!(horizontal.offset_at(horizontal.thumb[0] + 7.0, 7.0), 300.0);
        let vertical = view.vertical_scrollbar([300.0, 250.0], 10.0, 24.0).unwrap();
        assert_eq!(vertical.track, [300.0, 20.0, 10.0, 200.0]);
        assert_eq!(vertical.offset_at(vertical.thumb[1], 0.0), 250.0);
        assert_eq!(vertical.offset_at(10_000.0, 0.0), 500.0);
    }

    #[test]
    fn fitting_or_empty_content_has_no_scrollbars() {
        let fitting = ScrollViewLayout::new([0.0, 0.0, 100.0, 80.0], [100.0, 20.0]);
        assert!(
            fitting
                .horizontal_scrollbar([0.0, 0.0], 8.0, 18.0)
                .is_none()
        );
        assert!(fitting.vertical_scrollbar([0.0, 0.0], 8.0, 18.0).is_none());
        assert_eq!(
            fitting.visible_content([20.0, 20.0]),
            [0.0, 0.0, 100.0, 20.0]
        );
    }
}
