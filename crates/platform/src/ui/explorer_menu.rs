use std::path::{Path, PathBuf};

use codeweaver_render::{FrameScene, Point, Rect, TextFamily, TextStyle};

use crate::theme::Palette;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Preview,
    Copy,
    Cut,
    Paste,
    CopyPath,
    CopyRelativePath,
    RevealInOs,
    OpenInTerminal,
    NewFile,
    NewFolder,
    Rename,
    Delete,
    Command { id: String, title: String, enabled: bool },
}

impl Action {
    fn enabled(&self) -> bool {
        !matches!(self, Self::Command { enabled: false, .. })
    }

    fn label(&self) -> &str {
        match self {
            Self::Preview => "预览文件",
            Self::Copy => "复制",
            Self::Cut => "剪切",
            Self::Paste => "粘贴",
            Self::CopyPath => "复制路径",
            Self::CopyRelativePath => "复制相对路径",
            Self::RevealInOs => "在文件管理器中显示",
            Self::OpenInTerminal => "在终端中打开",
            Self::NewFile => "新建文件",
            Self::NewFolder => "新建文件夹",
            Self::Rename => "重命名",
            Self::Delete => "删除",
            Self::Command { title, .. } => title,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExplorerMenu {
    pub path: PathBuf,
    pub origin: Point,
    actions: Vec<Action>,
    selected: Option<usize>,
}

impl ExplorerMenu {
    pub fn new(path: PathBuf, origin: Point) -> Self {
        let mut actions = Vec::new();
        if path.is_dir() {
            actions.extend([Action::NewFile, Action::NewFolder]);
        } else {
            actions.push(Action::Preview);
        }
        actions.extend([Action::Rename, Action::Delete]);
        actions.extend([Action::Copy, Action::Cut, Action::Paste, Action::CopyPath]);
        actions.extend([Action::CopyRelativePath, Action::RevealInOs, Action::OpenInTerminal]);
        Self { path, origin, actions, selected: Some(0) }
    }

    pub fn overflow(anchor: Rect, actions: Vec<Action>) -> Self {
        let selected = actions.iter().position(Action::enabled);
        Self {
            path: PathBuf::new(),
            origin: Point { x: anchor.origin.x, y: anchor.max_y() },
            actions,
            selected,
        }
    }

    pub fn target_directory(&self) -> &Path {
        if self.path.is_dir() {
            &self.path
        } else {
            self.path.parent().unwrap_or(&self.path)
        }
    }

    pub fn select_next(&mut self) {
        let start = self.selected.map_or(0, |index| index + 1);
        if let Some(index) = (start..self.actions.len()).find(|&i| self.actions[i].enabled()) {
            self.selected = Some(index);
        }
    }

    pub fn select_previous(&mut self) {
        if let Some(index) = (0..self.selected.unwrap_or(self.actions.len()))
            .rev()
            .find(|&i| self.actions[i].enabled())
        {
            self.selected = Some(index);
        }
    }

    pub fn selected(&self) -> Option<Action> {
        self.selected.map(|index| self.actions[index].clone())
    }

    pub fn hit(&self, point: Point, viewport: Rect) -> Option<Action> {
        let rect = menu_rect(self, viewport);
        if !rect.contains(point) {
            return None;
        }
        let row = ((point.y - rect.origin.y - 4.0) / 25.0).floor();
        if row < 0.0 {
            return None;
        }
        self.actions.get(row as usize).filter(|action| action.enabled()).cloned()
    }
}

fn menu_rect(menu: &ExplorerMenu, viewport: Rect) -> Rect {
    let width = 190.0;
    let height = menu.actions.len() as f32 * 25.0 + 8.0;
    let x = menu.origin.x.min((viewport.size.width - width - 4.0).max(4.0));
    let y = menu.origin.y.min((viewport.size.height - height - 4.0).max(4.0));
    Rect::new(x, y, width, height)
}

pub fn draw(scene: &mut FrameScene, viewport: Rect, menu: &ExplorerMenu, theme: &Palette) {
    let rect = menu_rect(menu, viewport);
    // The ground of the menu: it opens over the tree of files, so it is a
    // block of colour of its own.
    scene.push_overlay_quad(rect, theme.window.menu_background, viewport);
    // The line along the top of the menu.
    scene.push_overlay_quad(
        Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
        theme.window.menu_border,
        viewport,
    );
    for (index, action) in menu.actions.iter().enumerate() {
        let row = Rect::new(rect.origin.x + 4.0, rect.origin.y + 4.0 + index as f32 * 25.0, rect.size.width - 8.0, 25.0);
        if Some(index) == menu.selected {
            // The thing that is picked is the one that stands out.
            scene.push_overlay_quad(row, theme.window.menu_selection_background, rect);
        }
        scene.push_overlay_text(action.label(), Rect::new(row.origin.x + 10.0, row.origin.y + 3.0, row.size.width - 20.0, 20.0), TextStyle {
            clip: rect,
            color: if !action.enabled() {
                theme.window.disabled_foreground
            } else if Some(index) == menu.selected {
                theme.window.menu_selection_foreground
            } else {
                theme.window.menu_foreground
            },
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
    fn overflow_is_anchored_and_skips_disabled_commands() {
        let anchor = Rect::new(100.0, 30.0, 24.0, 22.0);
        let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
        let disabled = Action::Command {
            id: "explorer.rename".to_owned(),
            title: "重命名".to_owned(),
            enabled: false,
        };
        let enabled = Action::Command {
            id: "explorer.refresh".to_owned(),
            title: "刷新".to_owned(),
            enabled: true,
        };
        let mut menu = ExplorerMenu::overflow(anchor, vec![disabled, enabled.clone()]);
        assert_eq!(menu_rect(&menu, viewport).origin.y, anchor.max_y());
        assert_eq!(menu.hit(Point { x: 110.0, y: 60.0 }, viewport), None);
        menu.select_previous();
        assert_eq!(menu.selected(), Some(enabled));
    }

    #[test]
    fn a_file_has_only_file_actions() {
        let menu = ExplorerMenu::new(PathBuf::from("src/main.rs"), Point { x: 10.0, y: 10.0 });
        assert_eq!(menu.actions, vec![Action::Preview, Action::Rename, Action::Delete,
            Action::Copy, Action::Cut, Action::Paste, Action::CopyPath,
            Action::CopyRelativePath, Action::RevealInOs, Action::OpenInTerminal]);
    }

    #[test]
    fn keyboard_selection_moves_through_the_menu() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut menu = ExplorerMenu::new(root, Point { x: 10.0, y: 10.0 });
        assert_eq!(menu.selected(), Some(Action::NewFile));
        menu.select_next();
        assert_eq!(menu.selected(), Some(Action::NewFolder));
        menu.select_previous();
        assert_eq!(menu.selected(), Some(Action::NewFile));
    }
}
