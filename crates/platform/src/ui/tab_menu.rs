use mobius_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
use mobius_workbench::TabId;

use crate::theme::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    CloseOthers,
    CloseRight,
    TogglePinned,
    KeepPreview,
}

const ACTIONS: [Action; 5] = [Action::Close, Action::CloseOthers, Action::CloseRight, Action::TogglePinned, Action::KeepPreview];

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Close => "关闭",
            Self::CloseOthers => "关闭其他标签页",
            Self::CloseRight => "关闭右侧标签页",
            Self::TogglePinned => "固定 / 取消固定",
            Self::KeepPreview => "保留预览标签页",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TabMenu {
    pub tab: TabId,
    pub column: usize,
    pub origin: Point,
    selected: usize,
}

impl TabMenu {
    pub fn new(tab: TabId, column: usize, origin: Point) -> Self {
        Self { tab, column, origin, selected: 0 }
    }

    pub fn selected(&self) -> Action {
        ACTIONS[self.selected]
    }

    pub fn select_next(&mut self) { self.selected = (self.selected + 1).min(ACTIONS.len() - 1); }
    pub fn select_previous(&mut self) { self.selected = self.selected.saturating_sub(1); }

    pub fn hit(&self, point: Point, viewport: Rect) -> Option<Action> {
        let rect = menu_rect(self, viewport);
        if !rect.contains(point) { return None; }
        let offset = point.y - rect.origin.y - 4.0;
        if offset < 0.0 { return None; }
        ACTIONS.get((offset / 25.0) as usize).copied()
    }
}

fn menu_rect(menu: &TabMenu, viewport: Rect) -> Rect {
    let width = 190.0;
    let height = 8.0 + ACTIONS.len() as f32 * 25.0;
    Rect::new(
        menu.origin.x.min((viewport.size.width - width - 4.0).max(4.0)),
        menu.origin.y.min((viewport.size.height - height - 4.0).max(4.0)),
        width,
        height,
    )
}

pub fn draw(scene: &mut FrameScene, viewport: Rect, menu: &TabMenu, theme: &Palette) {
    let rect = menu_rect(menu, viewport);
    // The ground of the menu: it opens over the row of tabs, so it is a
    // block of colour of its own.
    scene.push_overlay_quad(rect, theme.window.menu_background, viewport);
    // The line along the top of the menu.
    scene.push_overlay_quad(
        Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
        theme.window.menu_border,
        viewport,
    );
    for (index, action) in ACTIONS.iter().enumerate() {
        let row = Rect::new(rect.origin.x + 4.0, rect.origin.y + 4.0 + index as f32 * 25.0, rect.size.width - 8.0, 25.0);
        // The thing that is picked is the one that stands out.
        if index == menu.selected { scene.push_overlay_quad(row, theme.window.menu_selection_background, rect); }
        scene.push_overlay_text(action.label(), Rect::new(row.origin.x + 10.0, row.origin.y + 3.0, row.size.width - 20.0, 20.0), TextStyle {
            clip: rect,
            color: theme.window.menu_foreground,
            font_size: 13.0,
            line_height: 19.0,
            family: TextFamily::SansSerif,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_selection_stays_inside_the_menu() {
        let mut tabs = mobius_workbench::TabBar::new();
        let tab = tabs.open_scratch("one");
        let mut menu = TabMenu::new(tab, 0, Point { x: 0.0, y: 0.0 });
        menu.select_previous();
        assert_eq!(menu.selected(), Action::Close);
        menu.select_next();
        menu.select_next();
        menu.select_next();
        assert_eq!(menu.selected(), Action::TogglePinned);
    }
}
