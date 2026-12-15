//! A small retained-for-one-frame UI element protocol.
//!
//! Elements keep only layout derived for the current frame. Persistent
//! workbench state remains owned by `NativeApplication`, and painting still
//! appends disposable data to `FrameScene`.

use mobius_render::{FrameScene, Point, Rect};
use mobius_ui::TextMeasurer;

use crate::accessibility;

pub(crate) struct LayoutContext {
    pub(crate) viewport: Rect,
}

pub(crate) struct PaintContext<'a> {
    pub(crate) scene: &'a mut FrameScene,
    pub(crate) viewport: Rect,
    pub(crate) measurer: &'a mut dyn TextMeasurer,
}

pub(crate) trait Element {
    type Hit;

    fn layout(&mut self, cx: &mut LayoutContext, bounds: Rect) -> Rect;
    fn hit_test(&self, point: Point) -> Option<Self::Hit>;
    fn paint(&self, cx: &mut PaintContext<'_>);
    fn accessibility(&self) -> accessibility::Node;
}
