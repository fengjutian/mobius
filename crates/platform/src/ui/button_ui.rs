//! Renderer type adapters for the shared button component.

use mobius_render::{Point, Rect};
use mobius_ui::button::{ButtonAlignment, ButtonLayout};

pub(crate) fn layout(
    bounds: Rect,
    label_size: [f32; 2],
    icon_size: Option<[f32; 2]>,
    padding: [f32; 2],
    gap: f32,
    alignment: ButtonAlignment,
) -> ButtonLayout {
    ButtonLayout::new(
        rect_array(bounds),
        label_size,
        icon_size,
        padding,
        gap,
        alignment,
    )
}

pub(crate) fn hit(bounds: Rect, point: Point) -> bool {
    layout(
        bounds,
        [0.0; 2],
        None,
        [0.0; 2],
        0.0,
        ButtonAlignment::Center,
    )
    .hit([point.x, point.y], [0.0; 2])
}

pub(crate) fn rect([x, y, width, height]: [f32; 4]) -> Rect {
    Rect::new(x, y, width, height)
}

fn rect_array(rect: Rect) -> [f32; 4] {
    [
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    ]
}
