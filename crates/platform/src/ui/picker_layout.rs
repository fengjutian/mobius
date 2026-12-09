use mobius_render::Rect;
use mobius_ui::picker::PickerLayout;

pub(crate) use mobius_ui::picker::{HEADER_HEIGHT, ITEM_HEIGHT, MAX_VISIBLE_ROWS as VISIBLE, PADDING};

pub(crate) fn layout(viewport: Rect, preferred_width: f32, rows: usize) -> PickerLayout {
    PickerLayout::new(
        [viewport.origin.x, viewport.origin.y, viewport.size.width, viewport.size.height],
        preferred_width,
        rows,
    )
}
