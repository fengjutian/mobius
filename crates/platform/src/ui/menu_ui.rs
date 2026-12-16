pub(crate) mod menu_bar {
    //! The application menu drawn across the top of the editor.
    //!
    //! The bar is the door to the commands of the editor: every title on it opens
    //! a menu of the things that can be done there, and every thing in that menu
    //! is a command of the editor — the same command a key runs. A title that
    //! opens nothing is a title that lies, so the bar and the menus are one
    //! table: the titles are written from it, and every thing in a menu names a
    //! command the editor really has.

    use mobius_render::{Color, FrameScene, Point, Rect, TextFamily, TextStyle};
    use mobius_ui::TextMeasurer;

    use crate::commands::{CommandRegistry, Context};
    use crate::i18n::{self, Translator};
    use crate::theme::Palette;

    const LOGO_LEFT: f32 = 4.0;
    const LOGO_SIZE: f32 = 24.0;
    const LEFT: f32 = LOGO_LEFT + LOGO_SIZE + 2.0;
    const TITLE_PADDING: f32 = 8.0;
    const TITLE_FONT: f32 = 13.0;
    const TITLE_LINE_HEIGHT: f32 = 20.0;
    /// The height of one thing of a menu.
    const ITEM_HEIGHT: f32 = 26.0;
    /// The height of the line that separates two things.
    const SEPARATOR_HEIGHT: f32 = 9.0;
    /// The width of the menu that opens under a title.
    const MENU_WIDTH: f32 = 260.0;
    /// The padding around the things of a menu.
    const PADDING: f32 = 6.0;
    const CAPTION_BUTTON_WIDTH: f32 = 46.0;
    const CAPTION_BUTTONS: f32 = CAPTION_BUTTON_WIDTH * 3.0;
    const LAYOUT_WIDTH: f32 = 26.0;
    const LAYOUT_ACTIONS: [TitleBarHit; 4] = [
        TitleBarHit::Layout,
        TitleBarHit::LayoutCommand("view.toggleSidebar"),
        TitleBarHit::LayoutCommand("view.toggleBottomPanel"),
        TitleBarHit::LayoutCommand("view.agentPanel"),
    ];

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TitleBarHit {
        Menu(usize),
        CommandCenter,
        Layout,
        LayoutCommand(&'static str),
        Drag,
        Minimize,
        Maximize,
        Close,
    }

    /// One thing a menu offers.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Entry {
        /// The name that is written.
        pub label: &'static str,
        /// The command that is run when the thing is picked.
        ///
        /// The line that separates two things has no command.
        pub command: Option<&'static str>,
    }

    impl Entry {
        /// A thing that is done by a command.
        const fn run(label: &'static str, command: &'static str) -> Self {
            Self {
                label,
                command: Some(command),
            }
        }

        /// The line that separates two things.
        const fn separator() -> Self {
            Self {
                label: "",
                command: None,
            }
        }
    }

    /// One menu of the bar.
    #[derive(Clone, Copy, Debug)]
    pub struct Menu {
        /// The title that is written on the bar.
        pub title: &'static str,
        /// The things the menu offers.
        pub entries: &'static [Entry],
    }

    /// The menus of the bar, in the order they are written.
    ///
    /// Every thing here names a command of the editor, so what the menu offers is
    /// what the editor can really do: the keys that are written next to a thing
    /// are the keys of its command, and a thing that cannot be used now is
    /// written dim.
    pub const MENUS: [Menu; 8] = [
        Menu {
            title: "File",
            entries: &[
                Entry::run("新建文本文件", "workbench.newFile"),
                Entry::run("快速打开文件…", "workbench.quickOpen"),
                Entry::run("打开最近…", "file.openRecent"),
                Entry::run("以其他编码重新打开…", "file.reopenWithEncoding"),
                Entry::run("新建窗口", "workbench.newWindow"),
                Entry::run("打开文件夹…", "workspace.openFolder"),
                Entry::run("克隆仓库…", "git.clone"),
                Entry::run("加入工作区…", "workspace.addFolder"),
                Entry::run("移出工作区…", "workspace.removeFolder"),
                Entry::separator(),
                Entry::run("保存文件", "workbench.save"),
                Entry::run("另存为…", "workbench.saveAs"),
                Entry::run("保存全部", "workbench.saveAll"),
                Entry::run("保存工作区", "workspace.save"),
                Entry::run("把窗口存成图片", "window.exportPicture"),
                Entry::separator(),
                Entry::run("关闭标签页", "workbench.closeTab"),
                Entry::run("关闭已保存的标签页", "workbench.closeSaved"),
                Entry::run("关闭所有标签页", "workbench.closeAll"),
                Entry::run("恢复关闭的标签页", "workbench.reopenClosedTab"),
                Entry::separator(),
                Entry::run("新建文件", "explorer.newFile"),
                Entry::run("新建文件夹", "explorer.newFolder"),
                Entry::run("刷新资源管理器", "explorer.refresh"),
                Entry::separator(),
                Entry::run("打开设置…", "workbench.settings"),
                Entry::run("打开键盘快捷方式…", "workbench.keybindings"),
            ],
        },
        Menu {
            title: "Edit",
            entries: &[
                Entry::run("撤销", "editor.undo"),
                Entry::run("重做", "editor.redo"),
                Entry::run("回到上次的光标位置", "editor.cursorUndo"),
                Entry::separator(),
                Entry::run("复制", "editor.copy"),
                Entry::run("剪切", "editor.cut"),
                Entry::run("粘贴", "editor.paste"),
                Entry::separator(),
                Entry::run("在文件中查找", "editor.find"),
                Entry::run("在工程中替换", "search.replaceInFiles"),
                Entry::separator(),
                Entry::run("格式化文档", "editor.format"),
                Entry::run("重命名", "editor.rename"),
                Entry::run("代码操作", "editor.codeAction"),
                Entry::separator(),
                Entry::run("切换行注释", "editor.toggleComment"),
                Entry::run("切换块注释", "editor.toggleBlockComment"),
            ],
        },
        Menu {
            title: "Selection",
            entries: &[
                // VS Code keeps "Select All" in this menu, next to the growing and
                // the shrinking of the selection.
                Entry::run("全选", "editor.selectAll"),
                Entry::run("扩展选区", "editor.expandSelection"),
                Entry::run("收缩选区", "editor.shrinkSelection"),
                Entry::separator(),
                Entry::run("列选择向上", "editor.columnSelectUp"),
                Entry::run("列选择向下", "editor.columnSelectDown"),
                Entry::run("列选择向左", "editor.columnSelectLeft"),
                Entry::run("列选择向右", "editor.columnSelectRight"),
                Entry::separator(),
                Entry::run("把行往上移", "editor.moveLineUp"),
                Entry::run("把行往下移", "editor.moveLineDown"),
                Entry::run("把行往上复制", "editor.copyLineUp"),
                Entry::run("把行往下复制", "editor.copyLineDown"),
                Entry::run("把行合并成一行", "editor.joinLines"),
                Entry::run("把行排序", "editor.sortLines"),
                Entry::run("把行删掉", "editor.deleteLines"),
                Entry::separator(),
                Entry::run("在下一个同样的词上加光标", "editor.addWordCursor"),
            ],
        },
        Menu {
            title: "View",
            entries: &[
                Entry::run("切换源码与预览", "editor.documentPreview"),
                Entry::run("命令面板…", "workbench.commandPalette"),
                Entry::run("快速打开文件…", "workbench.quickOpen"),
                Entry::separator(),
                Entry::run("收起或展开侧边栏", "view.toggleSidebar"),
                Entry::run("活动栏", "view.activityBar"),
                Entry::run("显示或隐藏底部面板", "view.toggleBottomPanel"),
                Entry::run("显示或收起 Agent 面板", "view.agentPanel"),
                Entry::separator(),
                Entry::run("向右分屏", "view.splitRight"),
                Entry::run("向下分屏", "view.splitDown"),
                Entry::separator(),
                Entry::run("放大", "view.zoomIn"),
                Entry::run("缩小", "view.zoomOut"),
                Entry::run("重置缩放", "view.zoomReset"),
                Entry::separator(),
                Entry::run("切换禅模式", "view.zenMode"),
                Entry::run("切换居中布局", "view.centeredLayout"),
                Entry::run("切换全屏", "view.fullscreen"),
                Entry::separator(),
                Entry::run("打开设置…", "workbench.settings"),
                Entry::run("开发者面板", "workbench.developerPanel"),
            ],
        },
        Menu {
            title: "Go",
            entries: &[
                Entry::run("转到定义", "editor.gotoDefinition"),
                Entry::run("查找所有引用", "editor.findReferences"),
                Entry::run("在工作区里找符号", "workspace.gotoSymbol"),
                Entry::run("快速打开文件…", "workbench.quickOpen"),
                Entry::separator(),
                Entry::run("返回上一个位置", "navigation.back"),
                Entry::run("前进到下一个位置", "navigation.forward"),
            ],
        },
        Menu {
            title: "Run",
            entries: &[
                Entry::run("开始调试", "debug.start"),
                Entry::run("结束调试", "debug.stop"),
                Entry::run("切换断点", "debug.toggleBreakpoint"),
                Entry::separator(),
                Entry::run("调试表达式求值", "debug.evaluate"),
                Entry::run("调试控制台", "debug.console"),
                Entry::run("挑一个调试配置", "debug.pick"),
                Entry::separator(),
                Entry::run("运行构建任务", "task.build"),
            ],
        },
        Menu {
            title: "Terminal",
            entries: &[
                Entry::run("打开终端", "terminal.toggle"),
                Entry::run("结束终端会话", "terminal.close"),
                Entry::run("运行命令…", "terminal.runCommand"),
                Entry::separator(),
                Entry::run("运行构建任务", "task.build"),
                Entry::separator(),
                Entry::run("终端失败怎么办", "terminal.suggestFix"),
            ],
        },
        Menu {
            title: "AI",
            entries: &[
                Entry::run("解释选中的代码", "editor.explainSelection"),
                Entry::separator(),
                Entry::run("审查工作区的改动", "git.reviewChanges"),
                Entry::run("写提交信息", "git.generateCommitMessage"),
                Entry::separator(),
                Entry::run("归因这次停住", "debug.explainStop"),
                Entry::run("终端失败怎么办", "terminal.suggestFix"),
                Entry::separator(),
                Entry::run("聚焦 AI 对话输入框", "agent.startTurn"),
                Entry::run("显示或收起 Agent 面板", "view.agentPanel"),
            ],
        },
    ];

    /// The titles of the bar, with the place of each one.
    pub fn items(bar: Rect, measurer: &mut dyn TextMeasurer) -> Vec<(&'static str, Rect)> {
        let mut x = bar.origin.x + LEFT;
        MENUS
            .iter()
            .map(|menu| {
                let width =
                    measurer.measure(menu.title, TITLE_FONT).width.ceil() + 2.0 * TITLE_PADDING;
                let rect = Rect::new(x, bar.origin.y, width, bar.size.height);
                x += width;
                (menu.title, rect)
            })
            .collect()
    }

    /// Which title of the bar is under that point.
    pub fn index_at(bar: Rect, point: Point, measurer: &mut dyn TextMeasurer) -> Option<usize> {
        items(bar, measurer)
            .into_iter()
            .position(|(_, rect)| rect.contains(point) && point.x < rect.max_x())
    }

    fn layout_controls(bar: Rect, menu_right: f32) -> Option<f32> {
        let left = bar.max_x() - CAPTION_BUTTONS - LAYOUT_WIDTH * LAYOUT_ACTIONS.len() as f32;
        (left >= menu_right).then_some(left)
    }

    fn command_center(bar: Rect, measurer: &mut dyn TextMeasurer) -> Rect {
        let menu_right = items(bar, measurer)
            .last()
            .map(|(_, rect)| rect.max_x())
            .unwrap_or(bar.origin.x);
        let controls_left =
            layout_controls(bar, menu_right).unwrap_or(bar.max_x() - CAPTION_BUTTONS);
        let width = 360.0_f32.min((controls_left - menu_right - 32.0).max(0.0));
        let x = ((bar.origin.x + bar.size.width - width) / 2.0).clamp(
            menu_right + 16.0,
            (controls_left - width - 16.0).max(menu_right + 16.0),
        );
        Rect::new(
            x,
            bar.origin.y + 4.0,
            width,
            (bar.size.height - 8.0).max(0.0),
        )
    }

    pub fn title_bar_hit(
        bar: Rect,
        point: Point,
        measurer: &mut dyn TextMeasurer,
    ) -> Option<TitleBarHit> {
        if !bar.contains(point) {
            return None;
        }
        if let Some(index) = index_at(bar, point, measurer) {
            return Some(TitleBarHit::Menu(index));
        }
        let controls_left = bar.max_x() - CAPTION_BUTTONS;
        if point.x >= controls_left {
            return Some(
                match (((point.x - controls_left) / CAPTION_BUTTON_WIDTH) as usize).min(2) {
                    0 => TitleBarHit::Minimize,
                    1 => TitleBarHit::Maximize,
                    _ => TitleBarHit::Close,
                },
            );
        }
        let menu_right = items(bar, measurer)
            .last()
            .map_or(bar.origin.x, |(_, rect)| rect.max_x());
        if let Some(left) = layout_controls(bar, menu_right)
            && point.x >= left
        {
            return LAYOUT_ACTIONS
                .get(((point.x - left) / LAYOUT_WIDTH) as usize)
                .copied();
        }
        let center = command_center(bar, measurer);
        if center.size.width >= 120.0 && center.contains(point) {
            return Some(TitleBarHit::CommandCenter);
        }
        Some(TitleBarHit::Drag)
    }

    /// One thing of the menu, as it is shown.
    #[derive(Clone, Debug)]
    pub struct Item {
        /// The name that is written.
        pub label: String,
        /// The keys that run it, the way a person reads them.
        pub keys: Option<String>,
        /// Whether it can be used right now.
        pub enabled: bool,
        /// The command that is run when it is picked.
        pub command: Option<&'static str>,
    }

    /// The menu that is open, and the thing of it that is picked.
    #[derive(Clone, Debug)]
    pub struct MenuState {
        /// Which of the menus is open.
        menu: usize,
        /// The things of the menu, as they are shown now.
        items: Vec<Item>,
        /// Shared keyboard and pointer selection semantics.
        model: mobius_ui::menu_state::MenuState<usize>,
    }

    impl MenuState {
        /// Opens the menu with that number.
        ///
        /// The things of the menu are looked up in the commands of the editor:
        /// the keys that are written next to them are the keys of the command,
        /// and a thing that cannot be used now is written dim.
        pub fn open(
            menu: usize,
            registry: &CommandRegistry,
            context: &Context,
            translator: &Translator,
        ) -> Self {
            let source = MENUS.get(menu).map(|menu| menu.entries).unwrap_or(&[]);
            let mut model_registry =
                mobius_ui::command::CommandRegistry::<&'static str, String>::default();
            let mut model_context = Vec::new();
            let mut specs = Vec::with_capacity(source.len());
            for entry in source {
                let Some(id) = entry.command else {
                    specs.push(mobius_ui::context_menu::ContextMenuSpec::Separator);
                    continue;
                };
                let label = {
                    let key = i18n::command_key(id);
                    if translator.has_key(&key) {
                        translator.t(&key).to_owned()
                    } else {
                        entry.label.to_owned()
                    }
                };
                let enabled_key = format!("enabled:{id}");
                if registry.is_enabled(id, context) {
                    model_context.push(enabled_key.clone());
                }
                model_registry.register(mobius_ui::command::Command {
                    id,
                    label,
                    visible_when: Vec::new(),
                    enabled_when: vec![enabled_key],
                    disabled_when: Vec::new(),
                    checked_when: None,
                });
                specs.push(mobius_ui::context_menu::ContextMenuSpec::Command(id));
            }
            model_registry.set_context(model_context);
            let mut context_menu = mobius_ui::context_menu::ContextMenu::new(0);
            context_menu.rebuild(&specs, &model_registry);
            let items: Vec<Item> = context_menu
                .entries()
                .iter()
                .filter_map(|entry| match entry {
                    mobius_ui::context_menu::ContextMenuEntry::Command {
                        id,
                        label,
                        enabled,
                        ..
                    } => Some(Item {
                        label: label.clone(),
                        keys: registry.get(id).and_then(|command| command.key_text()),
                        enabled: *enabled,
                        command: Some(*id),
                    }),
                    mobius_ui::context_menu::ContextMenuEntry::Separator => Some(Item {
                        label: String::new(),
                        keys: None,
                        enabled: false,
                        command: None,
                    }),
                    mobius_ui::context_menu::ContextMenuEntry::Submenu { .. }
                    | mobius_ui::context_menu::ContextMenuEntry::Header(_) => None,
                })
                .collect();
            let entries = items.iter().enumerate().map(|(index, item)| {
                if item.command.is_some() {
                    mobius_ui::menu_state::MenuEntry::Item {
                        id: index,
                        label: item.label.clone(),
                        // Keep the established menu-bar behavior: unavailable
                        // commands can receive the keyboard highlight, while
                        // command dispatch and painting still treat them as
                        // disabled.
                        enabled: true,
                        kind: mobius_ui::menu_state::MenuItemKind::Action,
                    }
                } else {
                    mobius_ui::menu_state::MenuEntry::Separator
                }
            });
            let mut model = mobius_ui::menu_state::MenuState::new(entries);
            model.move_cursor(mobius_ui::action::Direction::Start);
            Self { menu, items, model }
        }

        /// Which of the menus is open.
        pub fn index(&self) -> usize {
            self.menu
        }

        /// The things of the menu, as they are shown now.
        pub fn items(&self) -> &[Item] {
            &self.items
        }

        /// The command of the thing that is picked.
        pub fn selected_command(&self) -> Option<&'static str> {
            self.model
                .cursor()
                .and_then(|index| self.items.get(index))
                .and_then(|item| item.command)
        }

        /// Which of the things is picked.
        pub fn selected(&self) -> usize {
            self.model.cursor().unwrap_or(0)
        }

        /// Picks the thing after this one.
        pub fn select_next(&mut self) {
            self.model.move_cursor(mobius_ui::action::Direction::Down);
        }

        /// Picks the thing before this one.
        pub fn select_previous(&mut self) {
            self.model.move_cursor(mobius_ui::action::Direction::Up);
        }
    }

    /// What of the open menu is under a point.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Hit {
        /// A thing of the menu.
        Entry(usize),
        /// The line that separates two things.
        Separator,
        /// Not the menu at all.
        Outside,
    }

    /// The height of every thing of the menu, one under the other.
    fn heights(menu: &MenuState) -> Vec<f32> {
        menu.items()
            .iter()
            .map(|item| {
                if item.command.is_some() {
                    ITEM_HEIGHT
                } else {
                    SEPARATOR_HEIGHT
                }
            })
            .collect()
    }

    /// The place the open menu is written.
    pub fn menu_rect(
        bar: Rect,
        menu: &MenuState,
        viewport: Rect,
        measurer: &mut dyn TextMeasurer,
    ) -> Rect {
        let height = heights(menu).iter().sum::<f32>() + PADDING * 2.0;
        let title = items(bar, measurer)
            .get(menu.index())
            .map(|(_, rect)| *rect)
            .unwrap_or(bar);
        let width = MENU_WIDTH.min(viewport.size.width - 8.0).max(120.0);
        Rect::new(
            title
                .origin
                .x
                .min((viewport.size.width - width - 4.0).max(4.0)),
            bar.max_y()
                .min((viewport.size.height - height - 4.0).max(4.0)),
            width,
            height,
        )
    }

    /// What of the open menu is under that point.
    pub fn hit(
        bar: Rect,
        menu: &MenuState,
        point: Point,
        viewport: Rect,
        measurer: &mut dyn TextMeasurer,
    ) -> Hit {
        let rect = menu_rect(bar, menu, viewport, measurer);
        if !rect.contains(point) {
            return Hit::Outside;
        }
        let mut y = rect.origin.y + PADDING;
        for (index, height) in heights(menu).iter().enumerate() {
            if point.y >= y && point.y < y + height {
                return match menu.items()[index].command {
                    Some(_) => Hit::Entry(index),
                    None => Hit::Separator,
                };
            }
            y += height;
        }
        Hit::Outside
    }

    /// The name of a thing, cut so that it fits where it is written.
    ///
    /// A name that is too long is cut and marked with an ellipsis: a name that is
    /// quietly cut in the middle says something else than the thing it names.
    fn fitted(measurer: &mut dyn TextMeasurer, label: &str, size: f32, room: f32) -> String {
        if measurer.measure(label, size).width <= room {
            return label.to_owned();
        }
        let ellipsis = "…";
        let room = room - measurer.measure(ellipsis, size).width;
        if room <= 0.0 {
            return ellipsis.to_owned();
        }
        let characters: Vec<char> = label.chars().collect();
        let mut low = 0usize;
        let mut high = characters.len();
        while low < high {
            let middle = (low + high).div_ceil(2);
            let candidate: String = characters[..middle].iter().collect();
            if measurer.measure(&candidate, size).width <= room {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        let mut text: String = characters[..low].iter().collect();
        text.push('…');
        text
    }

    /// Draws the bar across the top of the editor.
    ///
    /// The title of the menu that is open is framed in the color of the focus:
    /// the person has to see which menu is open.
    pub fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        bar: Rect,
        logo: Option<mobius_render::ImageId>,
        open: Option<usize>,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        scene.push_quad(bar, theme.window.title_bar_background, viewport);
        if let Some(logo) = logo {
            let bounds = Rect::new(
                bar.origin.x + LOGO_LEFT,
                bar.origin.y + (bar.size.height - LOGO_SIZE) / 2.0,
                LOGO_SIZE,
                LOGO_SIZE,
            );
            scene.push_image(bounds, bar, logo);
        }
        scene.push_quad(
            Rect::new(bar.origin.x, bar.max_y() - 1.0, bar.size.width, 1.0),
            theme.window.title_bar_border,
            viewport,
        );
        for (index, (label, rect)) in items(bar, measurer).into_iter().enumerate() {
            if open == Some(index) {
                frame(
                    scene,
                    viewport,
                    Rect::new(
                        rect.origin.x + 4.0,
                        rect.origin.y + 4.0,
                        rect.size.width - 8.0,
                        rect.size.height - 8.0,
                    ),
                    theme.window.focus_border,
                );
            }
            scene.push_text(
                label.to_owned(),
                Rect::new(
                    rect.origin.x + TITLE_PADDING,
                    rect.origin.y + (rect.size.height - TITLE_LINE_HEIGHT) / 2.0,
                    rect.size.width - 2.0 * TITLE_PADDING,
                    TITLE_LINE_HEIGHT,
                ),
                TextStyle {
                    clip: viewport,
                    color: theme.window.title_bar_foreground,
                    font_size: TITLE_FONT,
                    line_height: TITLE_LINE_HEIGHT,
                    family: TextFamily::SansSerif,
                },
            );
        }
        let menu_right = items(bar, measurer)
            .last()
            .map_or(bar.origin.x, |(_, rect)| rect.max_x());
        if let Some(left) = layout_controls(bar, menu_right) {
            let color = theme.window.title_bar_foreground;
            use crate::icons::{self, Icon};
            let glyphs = [
                Icon::Layout,
                Icon::LayoutSidebarLeft,
                Icon::LayoutPanel,
                Icon::LayoutSidebarRight,
            ];
            for (index, icon) in glyphs.into_iter().enumerate() {
                let button = Rect::new(
                    left + index as f32 * LAYOUT_WIDTH,
                    bar.origin.y,
                    LAYOUT_WIDTH,
                    bar.size.height,
                );
                icons::draw(scene, bar, icons::centered_rect(button, 16.0), icon, color);
            }
        }
        let center = command_center(bar, measurer);
        if center.size.width >= 120.0 {
            scene.push_quad(center, theme.window.menu_background, viewport);
            frame(scene, viewport, center, theme.window.menu_border);
            scene.push_text(
                "Search files by name (Ctrl+P)".to_owned(),
                Rect::new(
                    center.origin.x + 12.0,
                    center.origin.y + 1.0,
                    center.size.width - 24.0,
                    center.size.height - 2.0,
                ),
                TextStyle {
                    clip: viewport,
                    color: theme.window.title_bar_foreground,
                    font_size: 12.0,
                    line_height: center.size.height - 2.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
        let controls_left = bar.max_x() - CAPTION_BUTTONS;
        let color = theme.window.title_bar_active_foreground;
        let x = (controls_left + (CAPTION_BUTTON_WIDTH - 12.0) / 2.0).round();
        let y = (bar.origin.y + (bar.size.height - 12.0) / 2.0).round();
        use crate::icons::{self, Icon};
        for (index, icon) in [
            Icon::ChromeMinimize,
            Icon::ChromeMaximize,
            Icon::ChromeClose,
        ]
        .into_iter()
        .enumerate()
        {
            icons::draw(
                scene,
                bar,
                Rect::new(x + index as f32 * CAPTION_BUTTON_WIDTH, y, 12.0, 12.0),
                icon,
                color,
            );
        }
    }

    /// Draws a frame of one pixel around a place.
    fn frame(scene: &mut FrameScene, viewport: Rect, rect: Rect, color: Color) {
        crate::ui_painter::UiPainter::new(scene, viewport, crate::ui_painter::PaintLayer::Content)
            .stroke(rect, color, 1.0);
    }

    /// Draws the menu that is open under its title.
    ///
    /// The menu floats over the window: it is what the person is looking at, and
    /// the text behind it is not.
    pub fn draw_menu(
        scene: &mut FrameScene,
        viewport: Rect,
        bar: Rect,
        menu: &MenuState,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        let rect = menu_rect(bar, menu, viewport, measurer);
        let mut painter =
            crate::ui_painter::UiPainter::new(scene, rect, crate::ui_painter::PaintLayer::Overlay);
        painter.fill(rect, theme.window.menu_background);
        // The menu has a line around it, the way VS Code's menu has.
        painter.stroke(rect, theme.window.menu_border, 1.0);
        let heights = heights(menu);
        let mut y = rect.origin.y + PADDING;
        for (index, item) in menu.items().iter().enumerate() {
            let height = heights[index];
            let row = Rect::new(rect.origin.x, y, rect.size.width, height);
            if item.command.is_none() {
                // The line that separates two things.
                painter.fill(
                    Rect::new(
                        rect.origin.x + PADDING,
                        y + height / 2.0,
                        rect.size.width - PADDING * 2.0,
                        1.0,
                    ),
                    theme.window.menu_separator_background,
                );
                y += height;
                continue;
            }
            let picked = index == menu.selected();
            if picked {
                painter.fill(row, theme.window.menu_selection_background);
            }
            // A thing that cannot be used now is written dim: it is there, but it
            // is not for now.
            let color = if !item.enabled {
                theme.window.disabled_foreground
            } else if picked {
                theme.window.menu_selection_foreground
            } else {
                theme.window.menu_foreground
            };
            let keys_width = item
                .keys
                .as_ref()
                .map(|keys| measurer.measure(keys, 12.0).width)
                .unwrap_or(0.0);
            // The name is written where there is room for it: a name that does not
            // fit is cut and marked, and never quietly cut in the middle.
            let room = (row.size.width - keys_width - PADDING * 2.0 - 16.0).max(20.0);
            let label = fitted(measurer, &item.label, 13.0, room);
            painter.text_style(
                label,
                Rect::new(row.origin.x + PADDING + 4.0, y + 4.0, room, 20.0),
                TextStyle {
                    clip: rect,
                    color,
                    font_size: 13.0,
                    line_height: 20.0,
                    family: TextFamily::SansSerif,
                },
            );
            if let Some(keys) = item.keys.as_ref() {
                let width = measurer.measure(keys, 12.0).width;
                painter.text_style(
                    keys.clone(),
                    Rect::new(
                        row.origin.x + row.size.width - width - PADDING - 4.0,
                        y + 5.0,
                        width + 2.0,
                        18.0,
                    ),
                    TextStyle {
                        clip: rect,
                        color: if picked && item.enabled {
                            theme.window.menu_selection_foreground
                        } else if !item.enabled {
                            theme.window.disabled_foreground
                        } else {
                            theme.window.menu_key_foreground
                        },
                        font_size: 12.0,
                        line_height: 16.0,
                        family: TextFamily::SansSerif,
                    },
                );
            }
            y += height;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::commands::{Context, default_registry};
        use crate::i18n::Locale;
        use mobius_ui::MonospaceMeasurer;

        fn bar() -> Rect {
            Rect::new(0.0, 0.0, 800.0, 30.0)
        }

        fn viewport() -> Rect {
            Rect::new(0.0, 0.0, 800.0, 600.0)
        }

        fn english() -> Translator {
            Translator::new(Locale::EnUs)
        }

        /// The colors of the window, as the theme that is in force has them.
        fn theme() -> Palette {
            crate::theme::builtin::registry().default_theme().palette
        }

        #[test]
        fn the_bar_shows_the_titles_of_the_menus() {
            let laid_out = items(bar(), &mut MonospaceMeasurer::new(8.0));
            assert_eq!(laid_out.len(), MENUS.len());
            for (index, (label, _)) in laid_out.iter().enumerate() {
                assert_eq!(*label, MENUS[index].title);
            }
        }

        #[test]
        fn the_titles_are_laid_out_left_to_right_and_can_be_hit() {
            let laid_out = items(bar(), &mut MonospaceMeasurer::new(8.0));
            assert!(
                laid_out
                    .windows(2)
                    .all(|pair| pair[0].1.max_x() == pair[1].1.origin.x)
            );
            let boundary = Point {
                x: laid_out[1].1.origin.x,
                y: 15.0,
            };
            assert_eq!(
                index_at(bar(), boundary, &mut MonospaceMeasurer::new(8.0)),
                Some(1)
            );
            assert_eq!(
                index_at(
                    bar(),
                    Point {
                        x: LOGO_LEFT + LOGO_SIZE / 2.0,
                        y: 15.0
                    },
                    &mut MonospaceMeasurer::new(8.0)
                ),
                None
            );
            assert_eq!(
                index_at(
                    bar(),
                    Point {
                        x: laid_out[0].1.origin.x + 1.0,
                        y: 15.0
                    },
                    &mut MonospaceMeasurer::new(8.0)
                ),
                Some(0)
            );
            assert_eq!(
                index_at(
                    bar(),
                    Point { x: 790.0, y: 15.0 },
                    &mut MonospaceMeasurer::new(8.0)
                ),
                None
            );
        }

        #[test]
        fn the_caption_buttons_and_command_center_can_be_hit() {
            let mut measurer = MonospaceMeasurer::new(8.0);
            let layout_left = bar().max_x() - CAPTION_BUTTONS - LAYOUT_WIDTH * 4.0;
            for (index, action) in LAYOUT_ACTIONS.into_iter().enumerate() {
                let point = Point {
                    x: layout_left + (index as f32 + 0.5) * LAYOUT_WIDTH,
                    y: 15.0,
                };
                assert_eq!(title_bar_hit(bar(), point, &mut measurer), Some(action));
            }
            assert_eq!(
                title_bar_hit(bar(), Point { x: 790.0, y: 15.0 }, &mut measurer),
                Some(TitleBarHit::Close)
            );
            assert_eq!(
                title_bar_hit(bar(), Point { x: 710.0, y: 15.0 }, &mut measurer),
                Some(TitleBarHit::Maximize)
            );
            assert_eq!(
                title_bar_hit(bar(), Point { x: 670.0, y: 15.0 }, &mut measurer),
                Some(TitleBarHit::Minimize)
            );
            let wide_bar = Rect::new(0.0, 0.0, 1100.0, bar().size.height);
            let center = command_center(wide_bar, &mut measurer);
            assert_eq!(
                title_bar_hit(
                    wide_bar,
                    Point {
                        x: center.origin.x + 4.0,
                        y: 15.0
                    },
                    &mut measurer
                ),
                Some(TitleBarHit::CommandCenter)
            );
        }

        #[test]
        fn every_title_opens_a_menu_with_things_in_it() {
            for (index, menu) in MENUS.iter().enumerate() {
                assert!(!menu.entries.is_empty(), "{} 里面没有东西", menu.title);
                assert!(
                    menu.entries.iter().any(|entry| entry.command.is_some()),
                    "{} 里面只有分隔线",
                    menu.title
                );
                let _ = index;
            }
        }

        #[test]
        fn every_thing_of_a_menu_is_a_command_the_editor_really_has() {
            let registry = default_registry();
            for menu in MENUS.iter() {
                for entry in menu.entries.iter() {
                    let Some(id) = entry.command else { continue };
                    assert!(
                        registry.get(id).is_some(),
                        "{} 里的「{}」说的命令 {} 并不存在",
                        menu.title,
                        entry.label,
                        id
                    );
                }
            }
        }

        #[test]
        fn the_keys_written_next_to_a_thing_are_the_keys_of_its_command() {
            let registry = default_registry();
            let context = Context::default();
            let menu = MenuState::open(0, &registry, &context, &english());
            for item in menu.items() {
                let Some(id) = item.command else { continue };
                let command = registry.get(id).expect("the command is there");
                assert_eq!(item.keys, command.key_text());
            }
        }

        #[test]
        fn an_english_menu_uses_english_command_names() {
            let registry = default_registry();
            let context = Context::default();
            let menu = MenuState::open(2, &registry, &context, &english());
            let labels: Vec<&str> = menu
                .items()
                .iter()
                .filter(|item| item.command.is_some())
                .map(|item| item.label.as_str())
                .collect();

            assert_eq!(labels[0], "Select All");
            assert_eq!(labels[1], "Expand Selection");
            assert_eq!(labels[2], "Shrink Selection");
            assert!(labels.iter().all(|label| label.is_ascii()));
        }

        #[test]
        fn every_menu_command_has_an_english_name() {
            let translator = english();
            for menu in MENUS {
                for entry in menu.entries {
                    let Some(command) = entry.command else {
                        continue;
                    };
                    let key = i18n::command_key(command);
                    assert!(
                        translator.has_key(&key),
                        "missing English text for {command}"
                    );
                }
            }
        }

        #[test]
        fn a_thing_that_cannot_be_used_now_is_not_written_bright() {
            let registry = default_registry();
            // No workspace is open, so a folder cannot be put into one now.
            let context = Context::default();
            let menu = MenuState::open(0, &registry, &context, &english());
            let add = menu
                .items()
                .iter()
                .find(|item| item.command == Some("workspace.addFolder"))
                .expect("adding a folder is in the file menu");
            assert!(!add.enabled);
            // Saving is always there: a document that has no file behind it yet
            // asks where it goes when it is saved.
            let save = menu
                .items()
                .iter()
                .find(|item| item.command == Some("workbench.save"))
                .expect("saving is in the file menu");
            assert!(save.enabled);
            // Opening the command palette is always possible.
            let view = MenuState::open(3, &registry, &context, &english());
            let palette = view
                .items()
                .iter()
                .find(|item| item.command == Some("workbench.commandPalette"))
                .expect("the palette is in the view menu");
            assert!(palette.enabled);
        }

        #[test]
        fn the_menu_opens_under_its_own_title() {
            let registry = default_registry();
            let context = Context::default();
            let menu = MenuState::open(1, &registry, &context, &english());
            let rect = menu_rect(bar(), &menu, viewport(), &mut MonospaceMeasurer::new(8.0));
            let title = items(bar(), &mut MonospaceMeasurer::new(8.0))
                .get(1)
                .expect("the title is there")
                .1;
            assert_eq!(rect.origin.x, title.origin.x);
            assert_eq!(rect.origin.y, bar().max_y());
        }

        #[test]
        fn a_point_on_a_thing_of_the_menu_finds_that_thing() {
            let registry = default_registry();
            let context = Context::default();
            let menu = MenuState::open(1, &registry, &context, &english());
            let rect = menu_rect(bar(), &menu, viewport(), &mut MonospaceMeasurer::new(8.0));
            // The first thing of the menu is under the top of the menu.
            let point = Point {
                x: rect.origin.x + 20.0,
                y: rect.origin.y + PADDING + 4.0,
            };
            assert_eq!(
                hit(
                    bar(),
                    &menu,
                    point,
                    viewport(),
                    &mut MonospaceMeasurer::new(8.0)
                ),
                Hit::Entry(0)
            );
            // A point that is not on the menu is not on the menu.
            let outside = Point { x: 700.0, y: 500.0 };
            assert_eq!(
                hit(
                    bar(),
                    &menu,
                    outside,
                    viewport(),
                    &mut MonospaceMeasurer::new(8.0)
                ),
                Hit::Outside
            );
        }

        #[test]
        fn the_line_that_separates_two_things_is_not_a_thing() {
            let registry = default_registry();
            let context = Context::default();
            let menu = MenuState::open(1, &registry, &context, &english());
            let rect = menu_rect(bar(), &menu, viewport(), &mut MonospaceMeasurer::new(8.0));
            // The edit menu has a line between the two groups of things.
            let separator = menu
                .items()
                .iter()
                .position(|item| item.command.is_none())
                .expect("there is a line in the menu");
            let mut y = rect.origin.y + PADDING;
            for (index, item) in menu.items().iter().enumerate() {
                if index == separator {
                    break;
                }
                y += if item.command.is_some() {
                    ITEM_HEIGHT
                } else {
                    SEPARATOR_HEIGHT
                };
            }
            let point = Point {
                x: rect.origin.x + 20.0,
                y: y + 1.0,
            };
            assert_eq!(
                hit(
                    bar(),
                    &menu,
                    point,
                    viewport(),
                    &mut MonospaceMeasurer::new(8.0)
                ),
                Hit::Separator
            );
        }

        #[test]
        fn the_pick_never_lands_on_the_line_that_separates_two_things() {
            let registry = default_registry();
            let context = Context::default();
            let mut menu = MenuState::open(1, &registry, &context, &english());
            for _ in 0..menu.items().len() + 2 {
                menu.select_next();
                assert!(menu.items()[menu.selected()].command.is_some());
            }
            for _ in 0..menu.items().len() + 2 {
                menu.select_previous();
                assert!(menu.items()[menu.selected()].command.is_some());
            }
        }

        #[test]
        fn the_open_menu_is_drawn_over_the_text_of_the_window() {
            let registry = default_registry();
            let context = Context::default();
            let menu = MenuState::open(0, &registry, &context, &english());
            let mut scene = FrameScene::default();
            let mut measurer = MonospaceMeasurer::new(8.0);

            draw_menu(
                &mut scene,
                viewport(),
                bar(),
                &menu,
                &mut measurer,
                &theme(),
            );

            // The ground of the menu is drawn where the menu is.
            let rect = menu_rect(bar(), &menu, viewport(), &mut MonospaceMeasurer::new(8.0));
            assert!(
                scene.overlay_quads.iter().any(|quad| quad.bounds == rect),
                "the menu is drawn"
            );
            // The name of every thing is written, and the keys of it as well.
            for item in menu.items() {
                if item.command.is_none() {
                    continue;
                }
                assert!(
                    scene
                        .overlay_glyph_runs
                        .iter()
                        .any(|run| run.text == item.label
                            || run
                                .text
                                .strip_suffix('…')
                                .is_some_and(|prefix| item.label.starts_with(prefix))),
                    "「{}」is written",
                    item.label
                );
                if let Some(keys) = item.keys.as_ref() {
                    assert!(
                        scene.overlay_glyph_runs.iter().any(|run| run.text == *keys),
                        "the keys of 「{}」are written",
                        item.label
                    );
                }
            }
            // The menu is drawn in the round that comes after the text of the
            // window: the file tree under it does not show through.
            assert!(
                scene.quads.is_empty() && scene.glyph_runs.is_empty(),
                "the menu is not in the round of the window"
            );
        }

        #[test]
        fn a_name_that_is_too_long_is_cut_and_marked() {
            let mut measurer = MonospaceMeasurer::new(8.0);
            // The name fits: it is written as it is.
            assert_eq!(fitted(&mut measurer, "保存文件", 13.0, 100.0), "保存文件");
            // The name does not fit: it is cut and marked.
            let cut = fitted(&mut measurer, "把文件夹加进工作区", 13.0, 60.0);
            assert!(cut.ends_with('…'), "the cut name is marked");
            assert!(cut.chars().count() < "把文件夹加进工作区".chars().count());
            assert!(measurer.measure(&cut, 13.0).width <= 60.0);
        }

        #[test]
        fn the_pick_goes_around_the_end_of_the_menu() {
            let registry = default_registry();
            let context = Context::default();
            let mut menu = MenuState::open(1, &registry, &context, &english());
            menu.select_previous();
            let last = menu.items().len() - 1;
            assert_eq!(menu.selected(), last);
            menu.select_next();
            assert_eq!(menu.selected(), 0);
        }
    }
}

pub(crate) mod popup_menu_layout {
    use mobius_render::{Point, Rect};
    use mobius_ui::popup_menu::PopupMenuLayout;

    pub(crate) fn layout(
        origin: Point,
        viewport: Rect,
        width: f32,
        rows: usize,
    ) -> PopupMenuLayout {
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
            [
                body.origin.x,
                body.origin.y,
                body.size.width,
                body.size.height,
            ],
            clearance,
        ))
    }
}

pub(crate) mod explorer_menu {
    use std::path::{Path, PathBuf};

    use mobius_render::{FrameScene, Point, Rect, TextFamily, TextStyle};

    use crate::popup_menu_layout;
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
        Command {
            id: String,
            title: String,
            enabled: bool,
        },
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
        model: mobius_ui::menu_state::MenuState<usize>,
        context: mobius_ui::context_menu::ContextMenu<usize>,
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
            actions.extend([
                Action::CopyRelativePath,
                Action::RevealInOs,
                Action::OpenInTerminal,
            ]);
            let model = menu_state(&actions);
            let context = context_menu(&actions);
            Self {
                path,
                origin,
                actions,
                model,
                context,
            }
        }

        pub fn overflow(anchor: Rect, actions: Vec<Action>) -> Self {
            let model = menu_state(&actions);
            let context = context_menu(&actions);
            Self {
                path: PathBuf::new(),
                origin: Point {
                    x: anchor.origin.x,
                    y: anchor.max_y(),
                },
                actions,
                model,
                context,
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
            self.model.move_cursor(mobius_ui::action::Direction::Down);
        }

        pub fn select_previous(&mut self) {
            self.model.move_cursor(mobius_ui::action::Direction::Up);
        }

        pub fn selected(&self) -> Option<Action> {
            self.model
                .cursor()
                .and_then(|index| self.actions.get(index))
                .cloned()
        }

        pub fn hit(&self, point: Point, viewport: Rect) -> Option<Action> {
            let layout = menu_layout(self, viewport);
            let row = layout.row_at([point.x, point.y])?;
            self.actions
                .get(row)
                .filter(|action| action.enabled())
                .cloned()
        }

        pub fn bounds(&self, viewport: Rect) -> Rect {
            popup_menu_layout::rect(menu_layout(self, viewport).bounds())
        }
    }

    fn menu_state(actions: &[Action]) -> mobius_ui::menu_state::MenuState<usize> {
        let entries = actions.iter().enumerate().map(|(index, action)| {
            mobius_ui::menu_state::MenuEntry::Item {
                id: index,
                label: action.label().to_owned(),
                enabled: action.enabled(),
                kind: mobius_ui::menu_state::MenuItemKind::Action,
            }
        });
        let mut model = mobius_ui::menu_state::MenuState::new(entries);
        model.set_wrap(false);
        model.move_cursor(mobius_ui::action::Direction::Start);
        model
    }

    fn context_menu(actions: &[Action]) -> mobius_ui::context_menu::ContextMenu<usize> {
        let mut registry = mobius_ui::command::CommandRegistry::<usize, usize>::default();
        let disabled: Vec<_> = actions
            .iter()
            .enumerate()
            .filter_map(|(index, action)| (!action.enabled()).then_some(index))
            .collect();
        for (index, action) in actions.iter().enumerate() {
            registry.register(mobius_ui::command::Command {
                id: index,
                label: action.label().into(),
                visible_when: vec![],
                enabled_when: vec![],
                disabled_when: vec![index],
                checked_when: None,
            });
        }
        registry.set_context(disabled);
        let mut menu = mobius_ui::context_menu::ContextMenu::new(8);
        menu.rebuild(
            &(0..actions.len())
                .map(mobius_ui::context_menu::ContextMenuSpec::Command)
                .collect::<Vec<_>>(),
            &registry,
        );
        menu
    }

    fn menu_layout(menu: &ExplorerMenu, viewport: Rect) -> mobius_ui::popup_menu::PopupMenuLayout {
        popup_menu_layout::layout(menu.origin, viewport, 190.0, menu.context.entries().len())
    }

    pub fn draw(scene: &mut FrameScene, viewport: Rect, menu: &ExplorerMenu, theme: &Palette) {
        let layout = menu_layout(menu, viewport);
        let rect = popup_menu_layout::rect(layout.bounds());
        let mut painter = crate::ui_painter::UiPainter::new(
            scene,
            viewport,
            crate::ui_painter::PaintLayer::Overlay,
        );
        // The ground of the menu: it opens over the tree of files, so it is a
        // block of colour of its own.
        painter.fill(rect, theme.window.menu_background);
        // The line along the top of the menu.
        painter.fill(
            Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
            theme.window.menu_border,
        );
        for (index, action) in menu.actions.iter().enumerate() {
            let row = popup_menu_layout::rect(layout.row_bounds(index));
            if Some(index) == menu.model.cursor() {
                // The thing that is picked is the one that stands out.
                let mut row_painter = painter.clipped(rect);
                row_painter.fill(row, theme.window.menu_selection_background);
            }
            painter.text_style(
                action.label(),
                Rect::new(
                    row.origin.x + 10.0,
                    row.origin.y + 3.0,
                    row.size.width - 20.0,
                    20.0,
                ),
                TextStyle {
                    clip: rect,
                    color: if !action.enabled() {
                        theme.window.disabled_foreground
                    } else if Some(index) == menu.model.cursor() {
                        theme.window.menu_selection_foreground
                    } else {
                        theme.window.menu_foreground
                    },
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
            assert_eq!(
                popup_menu_layout::rect(menu_layout(&menu, viewport).bounds())
                    .origin
                    .y,
                anchor.max_y()
            );
            assert_eq!(menu.hit(Point { x: 110.0, y: 60.0 }, viewport), None);
            menu.select_previous();
            assert_eq!(menu.selected(), Some(enabled));
        }

        #[test]
        fn a_file_has_only_file_actions() {
            let menu = ExplorerMenu::new(PathBuf::from("src/main.rs"), Point { x: 10.0, y: 10.0 });
            assert_eq!(
                menu.actions,
                vec![
                    Action::Preview,
                    Action::Rename,
                    Action::Delete,
                    Action::Copy,
                    Action::Cut,
                    Action::Paste,
                    Action::CopyPath,
                    Action::CopyRelativePath,
                    Action::RevealInOs,
                    Action::OpenInTerminal
                ]
            );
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
}

pub(crate) mod editor_menu {
    //! 编辑区右键菜单。
    //!
    //! 它是编辑区里按右键时浮在正文上面的那一小块颜色，里面写着这一处能做的
    //! 事。菜单自己不做任何事，它只回答两个问题：哪一行被指到了，以及那一行
    //! 该跑哪个命令。命令是上层去跑的，所以这里给出的只是命令的名字
    //! （`editor.copy` 这样的 id）。

    use mobius_render::{FrameScene, Point, Rect, TextFamily, TextStyle};

    use crate::commands::{CommandRegistry, Context};
    use crate::popup_menu_layout;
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
        items: Vec<(Action, bool)>,
        /// 现在被指到的是第几行。
        model: mobius_ui::menu_state::MenuState<Action>,
    }

    impl EditorMenu {
        /// 在某个点开一个菜单，第一行先被指到。
        #[cfg(test)]
        pub fn new(origin: Point) -> Self {
            let mut registry =
                mobius_ui::command::CommandRegistry::<&'static str, String>::default();
            for action in ACTIONS {
                registry.register(mobius_ui::command::Command {
                    id: action.command(),
                    label: action.label().to_owned(),
                    visible_when: Vec::new(),
                    enabled_when: Vec::new(),
                    disabled_when: Vec::new(),
                    checked_when: None,
                });
            }
            Self::from_registry(origin, &registry)
        }

        pub fn with_commands(origin: Point, commands: &CommandRegistry, context: &Context) -> Self {
            let mut registry =
                mobius_ui::command::CommandRegistry::<&'static str, String>::default();
            let mut keys = Vec::new();
            for action in ACTIONS {
                let id = action.command();
                if commands.get(id).is_none() {
                    continue;
                }
                let enabled_key = format!("enabled:{id}");
                if commands.is_enabled(id, context) {
                    keys.push(enabled_key.clone());
                }
                registry.register(mobius_ui::command::Command {
                    id,
                    label: action.label().to_owned(),
                    visible_when: Vec::new(),
                    enabled_when: vec![enabled_key],
                    disabled_when: Vec::new(),
                    checked_when: None,
                });
            }
            registry.set_context(keys);
            Self::from_registry(origin, &registry)
        }

        fn from_registry(
            origin: Point,
            registry: &mobius_ui::command::CommandRegistry<&'static str, String>,
        ) -> Self {
            let specs: Vec<_> = ACTIONS
                .iter()
                .map(|action| mobius_ui::context_menu::ContextMenuSpec::Command(action.command()))
                .collect();
            let mut context_menu = mobius_ui::context_menu::ContextMenu::new(0);
            context_menu.rebuild(&specs, registry);
            let items: Vec<_> = context_menu
                .entries()
                .iter()
                .filter_map(|entry| {
                    let mobius_ui::context_menu::ContextMenuEntry::Command { id, enabled, .. } =
                        entry
                    else {
                        return None;
                    };
                    ACTIONS
                        .iter()
                        .find(|action| action.command() == *id)
                        .copied()
                        .map(|action| (action, *enabled))
                })
                .collect();
            let mut model =
                mobius_ui::menu_state::MenuState::new(items.iter().map(|(action, enabled)| {
                    mobius_ui::menu_state::MenuEntry::Item {
                        id: *action,
                        label: action.label().to_owned(),
                        enabled: *enabled,
                        kind: mobius_ui::menu_state::MenuItemKind::Action,
                    }
                }));
            model.set_wrap(false);
            model.move_cursor(mobius_ui::action::Direction::Start);
            Self {
                origin,
                items,
                model,
            }
        }

        /// 现在被指到的是哪一项。
        #[cfg(test)]
        pub fn selected(&self) -> Action {
            self.model
                .cursor()
                .and_then(|index| self.items.get(index))
                .map(|(action, _)| *action)
                .unwrap_or(Action::Cut)
        }

        pub fn activate(&mut self) -> Option<Action> {
            match self.model.activate()? {
                mobius_ui::menu_state::MenuAction::Activate(action) => Some(action),
                _ => None,
            }
        }

        /// 指到下一行。
        ///
        /// 指到最后一行就停在那里：菜单下面没有东西了，指着它走只是白走。
        pub fn select_next(&mut self) {
            self.model.move_cursor(mobius_ui::action::Direction::Down);
        }

        /// 指到上一行。
        ///
        /// 指到第一行就停在那里：上面已经没有东西了。
        pub fn select_previous(&mut self) {
            self.model.move_cursor(mobius_ui::action::Direction::Up);
        }

        /// 那个点落在哪一项上。
        ///
        /// 点在菜单外面就是没有点中：上层听见没有这一项，就把菜单收起来。
        pub fn hit(&self, point: Point, viewport: Rect) -> Option<Action> {
            let layout = menu_layout(self, viewport);
            let row = layout.row_at([point.x, point.y])?;
            self.items
                .get(row)
                .filter(|(_, enabled)| *enabled)
                .map(|(action, _)| *action)
        }

        pub fn bounds(&self, viewport: Rect) -> Rect {
            popup_menu_layout::rect(menu_layout(self, viewport).bounds())
        }
    }

    /// 菜单在屏幕上的那块地方。
    ///
    /// 菜单贴着边开的时候要往里挪一挪，不然就会有一半在窗口外面：菜单是给
    /// 人看着点的，看不见的那半等于没有。
    fn menu_layout(menu: &EditorMenu, viewport: Rect) -> mobius_ui::popup_menu::PopupMenuLayout {
        popup_menu_layout::layout(menu.origin, viewport, 230.0, menu.items.len())
    }

    /// 把菜单画出来。
    ///
    /// 菜单是一块自己的底色、一条顶上的线，和一行一行的字。被指到的那一行
    /// 另有一块颜色：菜单里只有一行是现在要跑的那一行，它得看得出来。
    pub fn draw(scene: &mut FrameScene, viewport: Rect, menu: &EditorMenu, theme: &Palette) {
        let layout = menu_layout(menu, viewport);
        let rect = popup_menu_layout::rect(layout.bounds());
        let mut painter = crate::ui_painter::UiPainter::new(
            scene,
            viewport,
            crate::ui_painter::PaintLayer::Overlay,
        );
        // The ground of the menu: it opens over the text of the editor, so it is
        // a block of colour of its own.
        painter.fill(rect, theme.window.menu_background);
        // The line along the top of the menu.
        painter.fill(
            Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
            theme.window.menu_border,
        );
        for (index, (action, enabled)) in menu.items.iter().enumerate() {
            let row = popup_menu_layout::rect(layout.row_bounds(index));
            // The thing that is picked is the one that stands out.
            if Some(index) == menu.model.cursor() {
                let mut row_painter = painter.clipped(rect);
                row_painter.fill(row, theme.window.menu_selection_background);
            }
            painter.text_style(
                action.label(),
                Rect::new(
                    row.origin.x + 10.0,
                    row.origin.y + 3.0,
                    row.size.width - 20.0,
                    20.0,
                ),
                TextStyle {
                    clip: rect,
                    color: if *enabled {
                        theme.window.menu_foreground
                    } else {
                        theme.window.disabled_foreground
                    },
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
        fn shared_context_menu_state_skips_disabled_editor_actions() {
            let mut registry =
                mobius_ui::command::CommandRegistry::<&'static str, String>::default();
            registry.register(mobius_ui::command::Command {
                id: Action::Cut.command(),
                label: Action::Cut.label().to_owned(),
                visible_when: Vec::new(),
                enabled_when: vec!["can-cut".to_owned()],
                disabled_when: Vec::new(),
                checked_when: None,
            });
            registry.register(mobius_ui::command::Command {
                id: Action::Copy.command(),
                label: Action::Copy.label().to_owned(),
                visible_when: Vec::new(),
                enabled_when: Vec::new(),
                disabled_when: Vec::new(),
                checked_when: None,
            });
            let mut menu = EditorMenu::from_registry(Point { x: 0.0, y: 0.0 }, &registry);

            assert_eq!(menu.items, vec![(Action::Cut, false), (Action::Copy, true)]);
            assert_eq!(menu.selected(), Action::Copy);
            assert_eq!(menu.activate(), Some(Action::Copy));
            let layout = menu_layout(&menu, viewport());
            let disabled = popup_menu_layout::rect(layout.row_bounds(0));
            assert_eq!(
                menu.hit(
                    Point {
                        x: disabled.origin.x + 2.0,
                        y: disabled.origin.y + 2.0,
                    },
                    viewport(),
                ),
                None
            );
        }

        #[test]
        fn a_click_picks_the_row_it_is_on() {
            let menu = EditorMenu::new(Point { x: 100.0, y: 100.0 });
            let viewport = viewport();
            let rect = popup_menu_layout::rect(menu_layout(&menu, viewport).bounds());
            assert_eq!(
                menu.hit(
                    Point {
                        x: 110.0,
                        y: rect.origin.y + 4.0 + 25.0 * 3.0 + 10.0
                    },
                    viewport
                ),
                Some(Action::SelectAll)
            );
            assert_eq!(
                menu.hit(
                    Point {
                        x: 110.0,
                        y: rect.origin.y + 4.0 + 25.0 * 11.0 + 10.0
                    },
                    viewport
                ),
                Some(Action::OpenWith)
            );
            assert_eq!(menu.hit(Point { x: 10.0, y: 10.0 }, viewport), None);
        }

        #[test]
        fn the_menu_stays_inside_the_window() {
            let menu = EditorMenu::new(Point { x: 790.0, y: 590.0 });
            let viewport = viewport();
            let rect = popup_menu_layout::rect(menu_layout(&menu, viewport).bounds());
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
}

pub(crate) mod tab_menu {
    use mobius_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
    use mobius_workbench::TabId;

    use crate::popup_menu_layout;
    use crate::theme::Palette;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Action {
        Close,
        CloseOthers,
        CloseRight,
        TogglePinned,
        KeepPreview,
    }

    const ACTIONS: [Action; 5] = [
        Action::Close,
        Action::CloseOthers,
        Action::CloseRight,
        Action::TogglePinned,
        Action::KeepPreview,
    ];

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
        model: mobius_ui::menu_state::MenuState<Action>,
        context: mobius_ui::context_menu::ContextMenu<usize>,
    }

    impl TabMenu {
        pub fn new(tab: TabId, column: usize, origin: Point) -> Self {
            let mut model =
                mobius_ui::menu_state::MenuState::new(ACTIONS.into_iter().map(|action| {
                    mobius_ui::menu_state::MenuEntry::action(action, action.label())
                }));
            model.set_wrap(false);
            model.move_cursor(mobius_ui::action::Direction::Start);
            let mut registry = mobius_ui::command::CommandRegistry::<usize, usize>::default();
            for (index, action) in ACTIONS.iter().enumerate() {
                registry.register(mobius_ui::command::Command {
                    id: index,
                    label: action.label().into(),
                    visible_when: vec![],
                    enabled_when: vec![],
                    disabled_when: vec![],
                    checked_when: None,
                });
            }
            let mut context = mobius_ui::context_menu::ContextMenu::new(5);
            context.rebuild(
                &(0..ACTIONS.len())
                    .map(mobius_ui::context_menu::ContextMenuSpec::Command)
                    .collect::<Vec<_>>(),
                &registry,
            );
            Self {
                tab,
                column,
                origin,
                model,
                context,
            }
        }

        pub fn selected(&self) -> Action {
            self.model
                .cursor()
                .and_then(|index| ACTIONS.get(index))
                .copied()
                .unwrap_or(Action::Close)
        }

        pub fn select_next(&mut self) {
            self.model.move_cursor(mobius_ui::action::Direction::Down);
        }
        pub fn select_previous(&mut self) {
            self.model.move_cursor(mobius_ui::action::Direction::Up);
        }

        pub fn hit(&self, point: Point, viewport: Rect) -> Option<Action> {
            let layout = menu_layout(self, viewport);
            let row = layout.row_at([point.x, point.y])?;
            ACTIONS.get(row).copied()
        }

        pub fn bounds(&self, viewport: Rect) -> Rect {
            popup_menu_layout::rect(menu_layout(self, viewport).bounds())
        }
    }

    fn menu_layout(menu: &TabMenu, viewport: Rect) -> mobius_ui::popup_menu::PopupMenuLayout {
        popup_menu_layout::layout(menu.origin, viewport, 190.0, menu.context.entries().len())
    }

    pub fn draw(scene: &mut FrameScene, viewport: Rect, menu: &TabMenu, theme: &Palette) {
        let layout = menu_layout(menu, viewport);
        let rect = popup_menu_layout::rect(layout.bounds());
        let mut painter = crate::ui_painter::UiPainter::new(
            scene,
            viewport,
            crate::ui_painter::PaintLayer::Overlay,
        );
        // The ground of the menu: it opens over the row of tabs, so it is a
        // block of colour of its own.
        painter.fill(rect, theme.window.menu_background);
        // The line along the top of the menu.
        painter.fill(
            Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
            theme.window.menu_border,
        );
        for (index, action) in ACTIONS.iter().enumerate() {
            let row = popup_menu_layout::rect(layout.row_bounds(index));
            // The thing that is picked is the one that stands out.
            if Some(index) == menu.model.cursor() {
                let mut row_painter = painter.clipped(rect);
                row_painter.fill(row, theme.window.menu_selection_background);
            }
            painter.text_style(
                action.label(),
                Rect::new(
                    row.origin.x + 10.0,
                    row.origin.y + 3.0,
                    row.size.width - 20.0,
                    20.0,
                ),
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
}
