//! 编辑区右键菜单。
//!
//! 它是编辑区里按右键时浮在正文上面的那一小块颜色，里面写着这一处能做的
//! 事。菜单自己不做任何事，它只回答两个问题：哪一行被指到了，以及那一行
//! 该跑哪个命令。命令是上层去跑的，所以这里给出的只是命令的名字
//! （`editor.copy` 这样的 id）。

use codeweaver_render::{FrameScene, Point, Rect, TextFamily, TextStyle};

use crate::theme::Palette;

/// 编辑区右键菜单里的一项。
///
/// 每一项都是一件事，而每一件事在命令表里都有一个名字。菜单把这两件事
/// 放在一起，是为了让人看见的写法和命令的 id 不会走散。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// 剪切选中的部分。
    Cut,
    /// 复制选中的部分。
    Copy,
    /// 把剪贴板里的东西贴进来。
    Paste,
    /// 选中整个文档。
    SelectAll,
    /// 把文档按它的语言整理一遍。
    Format,
    /// 把光标所在的行注释掉，或者把注释去掉。
    ToggleComment,
    /// 跳到光标下这个名字被定义的地方。
    GoToDefinition,
    /// 找出这个名字在别的地方被用到的地方。
    FindReferences,
    /// 给光标下的这个名字改一个别的名字。
    Rename,
    /// 修掉光标下这个问题。
    QuickFix,
    /// 对光标下这块代码做重构。
    Refactor,
    /// 换一个程序打开这个文件。
    OpenWith,
}

/// 菜单里的项，从上到下就是菜单里画出来的顺序。
///
/// 这张表是菜单唯一的真相：画出来的是它，画亮的是它，被点中的也是它。
const ACTIONS: [Action; 12] = [
    Action::Cut,
    Action::Copy,
    Action::Paste,
    Action::SelectAll,
    Action::Format,
    Action::ToggleComment,
    Action::GoToDefinition,
    Action::FindReferences,
    Action::Rename,
    Action::QuickFix,
    Action::Refactor,
    Action::OpenWith,
];

impl Action {
    /// 这一项要跑的命令的 id。
    ///
    /// 上层拿着这个 id 去跑命令，所以它必须和命令表里的名字一模一样：
    /// 命令表认得的名字，这里才认得。
    pub fn command(&self) -> &'static str {
        match self {
            Self::Cut => "editor.cut",
            Self::Copy => "editor.copy",
            Self::Paste => "editor.paste",
            Self::SelectAll => "editor.selectAll",
            Self::Format => "editor.format",
            Self::ToggleComment => "editor.toggleComment",
            Self::GoToDefinition => "editor.gotoDefinition",
            Self::FindReferences => "editor.findReferences",
            Self::Rename => "editor.rename",
            Self::QuickFix => "editor.quickFix",
            // The menu asks for the refactorings and not for everything the
            // server offers: the quick fix above is the small thing, this is
            // the bigger one that changes the code around the caret.
            Self::Refactor => "editor.refactor",
            Self::OpenWith => "editor.openWith",
        }
    }

    /// 这一项在菜单上写着的名字。
    ///
    /// 写的是给人看的说法，和命令表里的标题是同一件事的两种说法。
    fn label(&self) -> &'static str {
        match self {
            Self::Cut => "剪切",
            Self::Copy => "复制",
            Self::Paste => "粘贴",
            Self::SelectAll => "全选",
            Self::Format => "格式化文档",
            Self::ToggleComment => "切换行注释",
            Self::GoToDefinition => "转到定义",
            Self::FindReferences => "查找所有引用",
            Self::Rename => "重命名",
            Self::QuickFix => "快速修复…",
            Self::Refactor => "重构…",
            Self::OpenWith => "打开方式…",
        }
    }
}

/// 编辑区右键菜单的样子。
///
/// 它记着菜单从哪里冒出来，还有哪一行现在被指到了。菜单关掉的时候它
/// 就没有了，所以这里不必记更多。
#[derive(Clone, Debug)]
pub struct EditorMenu {
    /// 菜单左上角在屏幕上的位置，也就是按右键的那个点。
    pub origin: Point,
    /// 现在被指到的是第几行。
    selected: usize,
}

impl EditorMenu {
    /// 在某个点开一个菜单，第一行先被指到。
    pub fn new(origin: Point) -> Self {
        Self { origin, selected: 0 }
    }

    /// 现在被指到的是哪一项。
    pub fn selected(&self) -> Action {
        ACTIONS[self.selected]
    }

    /// 指到下一行。
    ///
    /// 指到最后一行就停在那里：菜单下面没有东西了，指着它走只是白走。
    pub fn select_next(&mut self) {
        self.selected = (self.selected + 1).min(ACTIONS.len() - 1);
    }

    /// 指到上一行。
    ///
    /// 指到第一行就停在那里：上面已经没有东西了。
    pub fn select_previous(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    /// 那个点落在哪一项上。
    ///
    /// 点在菜单外面就是没有点中：上层听见没有这一项，就把菜单收起来。
    pub fn hit(&self, point: Point, viewport: Rect) -> Option<Action> {
        let rect = menu_rect(self, viewport);
        if !rect.contains(point) {
            return None;
        }
        let offset = point.y - rect.origin.y - 4.0;
        if offset < 0.0 {
            return None;
        }
        ACTIONS.get((offset / 25.0) as usize).copied()
    }
}

/// 菜单在屏幕上的那块地方。
///
/// 菜单贴着边开的时候要往里挪一挪，不然就会有一半在窗口外面：菜单是给
/// 人看着点的，看不见的那半等于没有。
fn menu_rect(menu: &EditorMenu, viewport: Rect) -> Rect {
    let width = 230.0;
    let height = 8.0 + ACTIONS.len() as f32 * 25.0;
    Rect::new(
        menu.origin.x.min((viewport.size.width - width - 4.0).max(4.0)),
        menu.origin.y.min((viewport.size.height - height - 4.0).max(4.0)),
        width,
        height,
    )
}

/// 把菜单画出来。
///
/// 菜单是一块自己的底色、一条顶上的线，和一行一行的字。被指到的那一行
/// 另有一块颜色：菜单里只有一行是现在要跑的那一行，它得看得出来。
pub fn draw(scene: &mut FrameScene, viewport: Rect, menu: &EditorMenu, theme: &Palette) {
    let rect = menu_rect(menu, viewport);
    // The ground of the menu: it opens over the text of the editor, so it is
    // a block of colour of its own.
    scene.push_overlay_quad(rect, theme.window.menu_background, viewport);
    // The line along the top of the menu.
    scene.push_overlay_quad(
        Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
        theme.window.menu_border,
        viewport,
    );
    for (index, action) in ACTIONS.iter().enumerate() {
        let row = Rect::new(
            rect.origin.x + 4.0,
            rect.origin.y + 4.0 + index as f32 * 25.0,
            rect.size.width - 8.0,
            25.0,
        );
        // The thing that is picked is the one that stands out.
        if index == menu.selected {
            scene.push_overlay_quad(row, theme.window.menu_selection_background, rect);
        }
        scene.push_overlay_text(
            action.label(),
            Rect::new(row.origin.x + 10.0, row.origin.y + 3.0, row.size.width - 20.0, 20.0),
            TextStyle {
                clip: rect,
                color: theme.window.menu_foreground,
                font_size: 13.0,
                line_height: 19.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport() -> Rect {
        Rect::new(0.0, 0.0, 800.0, 600.0)
    }

    #[test]
    fn keyboard_selection_stays_inside_the_menu() {
        let mut menu = EditorMenu::new(Point { x: 0.0, y: 0.0 });
        menu.select_previous();
        assert_eq!(menu.selected(), Action::Cut);
        for _ in 0..20 {
            menu.select_next();
        }
        assert_eq!(menu.selected(), Action::OpenWith);
        menu.select_next();
        assert_eq!(menu.selected(), Action::OpenWith);
    }

    #[test]
    fn a_click_picks_the_row_it_is_on() {
        let menu = EditorMenu::new(Point { x: 100.0, y: 100.0 });
        let viewport = viewport();
        let rect = menu_rect(&menu, viewport);
        assert_eq!(menu.hit(Point { x: 110.0, y: rect.origin.y + 4.0 + 25.0 * 3.0 + 10.0 }, viewport), Some(Action::SelectAll));
        assert_eq!(menu.hit(Point { x: 110.0, y: rect.origin.y + 4.0 + 25.0 * 11.0 + 10.0 }, viewport), Some(Action::OpenWith));
        assert_eq!(menu.hit(Point { x: 10.0, y: 10.0 }, viewport), None);
    }

    #[test]
    fn the_menu_stays_inside_the_window() {
        let menu = EditorMenu::new(Point { x: 790.0, y: 590.0 });
        let viewport = viewport();
        let rect = menu_rect(&menu, viewport);
        assert!(rect.max_x() <= viewport.size.width);
        assert!(rect.max_y() <= viewport.size.height);
    }

    #[test]
    fn every_command_of_the_menu_is_in_the_command_table() {
        let registry = crate::commands::default_registry();
        for action in ACTIONS {
            let id = action.command();
            assert!(registry.get(id).is_some(), "命令表里没有 {id}");
        }
    }
}
