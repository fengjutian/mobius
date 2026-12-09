use mobius_render::{Point, Rect};
use mobius_ui::popup_menu::PopupMenuLayout;

pub(crate) fn layout(origin: Point, viewport: Rect, width: f32, rows: usize) -> PopupMenuLayout {
    PopupMenuLayout::new(
        [origin.x, origin.y],
        [viewport.size.width, viewport.size.height],
        width,
        rows,
    )
}

pub(crate) fn rect([x, y, width, height]: [f32; 4]) -> Rect {
    Rect::new(x, y, width, height)
}

pub(crate) fn at_caret(body: Rect, caret: (f32, f32), size: [f32; 2], clearance: f32) -> Rect {
    rect(mobius_ui::anchored_popup::below_or_above(
        [body.origin.x + caret.0, body.origin.y + caret.1],
        size,
        [body.origin.x, body.origin.y, body.size.width, body.size.height],
        clearance,
    ))
}
