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
