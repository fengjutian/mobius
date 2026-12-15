// The shape of the window, as the parts a person can be told about.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.
//
// The picture is drawn by the editor itself, so there is no widget tree for a
// system to read. This is that tree: the window, the parts of it, the place
// every part is drawn, and the thing the keyboard is on. It says the same
// thing the picture says, in the words the [`crate::accessibility`] module
// defines.
//
// It is worked out when it is asked for, and not kept: the window changes with
// every keystroke.

use super::*;

impl NativeApplication {
    #[cfg(windows)]
    pub(crate) fn new_accessibility_adapter(
        &self,
        event_loop: &ActiveEventLoop,
        window: &Arc<Window>,
    ) -> accesskit_winit::Adapter {
        accesskit_winit::Adapter::with_direct_handlers(
            event_loop,
            window,
            AccessibilityActivation(window.clone()),
            AccessibilityReadOnly,
            AccessibilityReadOnly,
        )
    }

    /// The window as a tree of parts.
    pub fn the_accessibility_tree(&self) -> accessibility::Node {
        let scale_factor = self
            .window
            .as_ref()
            .map(|window| window.scale_factor())
            .unwrap_or(1.0);
        let layout = self.window_layout(self.window_size(scale_factor));
        self.accessibility_tree_for_layout(&layout)
    }

    pub(crate) fn accessibility_tree_for_layout(
        &self,
        layout: &WindowLayout,
    ) -> accessibility::Node {
        let mut parts = Vec::new();

        parts.push(accessibility::Node::new(
            accessibility::Role::MenuBar,
            "菜单",
            layout.menu_bar,
        ));

        // The side bar: the activities and the panel that is picked. The rows
        // of the panel are not all put in — a tree of ten thousand files said
        // in words is not a tree a person listens to — but the panel says how
        // many rows it has.
        if layout.sidebar.size.width > 0.0 {
            let title = self.sidebar_title();
            let rows = self
                .explorer_state
                .tree
                .as_ref()
                .map_or_else(Vec::new, |tree| {
                    tree.nodes()
                        .iter()
                        .take(40)
                        .map(|node| (node.name.clone(), node.path.clone()))
                        .collect()
                });
            let children: Vec<accessibility::Node> = rows
                .into_iter()
                .map(|(name, _path)| {
                    accessibility::Node::new(accessibility::Role::List, name, layout.sidebar)
                })
                .collect();
            parts.push(
                accessibility::Node::new(accessibility::Role::Pane, title, layout.sidebar)
                    .with_children(children),
            );
        }

        // The columns: the tab that is in front, and the text under it.
        for (index, column) in layout.columns.iter().enumerate() {
            let Some(tab) = self.groups.front_of(index) else {
                continue;
            };
            let pane = &self.panes[tab];
            let title = self
                .tabs_state
                .tabs
                .tabs()
                .get(tab)
                .map(|tab| tab.title.clone())
                .unwrap_or_else(|| "编辑器".to_owned());
            let mut text =
                accessibility::Node::new(accessibility::Role::TextEditor, title, column.body);
            let line = pane.editor.buffer().line_of_offset(pane.editor.caret().0);
            let said = pane
                .editor
                .buffer()
                .slice(pane.editor.buffer().line_range(line));
            text = text.with_value(said.trim_end().to_owned());
            if self.the_editor_has_the_keyboard() && index == self.groups.active() {
                text = text.focused();
            }
            parts.push(text.with_children(vec![accessibility::Node::new(
                accessibility::Role::Text,
                format!("第 {} 行", line + 1),
                column.body,
            )]));
        }

        // The panel at the bottom, the panel of the agent, and the line that
        // says what the editor is doing.
        if layout.bottom_panel.size.height > 0.0 {
            parts.push(accessibility::Node::new(
                accessibility::Role::Pane,
                "底部面板",
                layout.bottom_panel,
            ));
        }
        if layout.agent_panel.size.width > 0.0 {
            parts.push(accessibility::Node::new(
                accessibility::Role::Pane,
                "Agent",
                layout.agent_panel,
            ));
        }
        let status = self.status_bar_text();
        let mut status = status_bar::StatusBarElement::new(&status, &self.theme.palette);
        crate::ui_element::Element::layout(
            &mut status,
            &mut crate::ui_element::LayoutContext {
                viewport: Rect::new(0.0, 0.0, layout.size.width, layout.size.height),
            },
            layout.status_bar,
        );
        parts.push(crate::ui_element::Element::accessibility(&status));

        accessibility::Node::new(
            accessibility::Role::Window,
            crate::WINDOW_TITLE,
            Rect::new(0.0, 0.0, layout.size.width, layout.size.height),
        )
        .with_children(parts)
    }

    /// Opens a page that says what the window is, in words.
    ///
    /// It is the accessible view: the same tree a screen reader would be given
    /// is written as text, so that a person who cannot see the picture can
    /// read where they are. The page is **read only**: it is a picture of the
    /// window at the moment it was opened, and editing it would be editing the
    /// picture.
    pub(crate) fn show_the_accessibility_view(&mut self) {
        let text = self.the_accessibility_tree().to_text();
        let tab = self.tabs_state.tabs.open_scratch("可访问性");
        let mut pane = EditorPane::scratch(tab, None);
        pane.editor.load_text(&text);
        pane.read_only = true;
        let index = self.tabs_state.tabs.tabs().len() - 1;
        self.panes.push(pane);
        self.groups.add(index);
        self.activate_tab(index);
        self.refresh_crumbs_of(index);
        self.status = Some(format!(
            "可访问性视图：窗口里有 {} 个部分",
            text.lines().count()
        ));
    }
}

#[cfg(windows)]
struct AccessibilityActivation(Arc<Window>);

#[cfg(windows)]
impl accesskit::ActivationHandler for AccessibilityActivation {
    fn request_initial_tree(&mut self) -> Option<accesskit::TreeUpdate> {
        self.0.request_redraw();
        None
    }
}

#[cfg(windows)]
struct AccessibilityReadOnly;

#[cfg(windows)]
impl accesskit::ActionHandler for AccessibilityReadOnly {
    fn do_action(&mut self, _request: accesskit::ActionRequest) {}
}

#[cfg(windows)]
impl accesskit::DeactivationHandler for AccessibilityReadOnly {
    fn deactivate_accessibility(&mut self) {}
}
