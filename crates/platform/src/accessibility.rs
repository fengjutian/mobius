//! What the window is, said in words.
//!
//! The editor draws the window itself: there is no widget tree that a system
//! could read, so a person who cannot see the picture has no way to know what
//! is on it. This module gives the window a **shape that can be read**: a tree
//! of parts, each with a role, a name, a value and the place it is drawn.
//!
//! On Windows the tree is exposed through a read-only UI Automation provider.
//! The accessible view (`workbench.showAccessibilityView`) also presents it as
//! text on every platform.
//!
//! The tree is worked out when it is asked for: the window changes with every
//! keystroke, and a tree that is kept would be a tree that says what the window
//! said a moment ago.

use mobius_render::{Point, Rect};

/// What a part of the window is for.
///
/// The names are the ones a screen reader knows: a button is a button, and a
/// list is a list. A role the system does not know would be worse than no
/// role at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The window itself.
    Window,
    /// The menu bar.
    MenuBar,
    /// The strip of activities on the left.
    ToolBar,
    /// A panel of the side bar.
    Pane,
    /// The tree of files.
    Tree,
    /// A list of things.
    List,
    /// The place the text is written.
    TextEditor,
    /// A row of text.
    Text,
    /// The line that says what the editor is doing.
    StatusBar,
    /// A part that only groups others.
    Group,
}

impl Role {
    pub fn semantic(self) -> mobius_ui::accessibility::Role {
        match self {
            Role::Window => mobius_ui::accessibility::Role::Window,
            Role::MenuBar => mobius_ui::accessibility::Role::Menu,
            Role::ToolBar => mobius_ui::accessibility::Role::Toolbar,
            Role::Pane | Role::Group => mobius_ui::accessibility::Role::Group,
            Role::Tree => mobius_ui::accessibility::Role::Tree,
            Role::List => mobius_ui::accessibility::Role::List,
            Role::TextEditor => mobius_ui::accessibility::Role::TextField,
            Role::Text => mobius_ui::accessibility::Role::StaticText,
            Role::StatusBar => mobius_ui::accessibility::Role::Status,
        }
    }

    /// The name of the role, for the person.
    pub fn name(self) -> &'static str {
        match self {
            Role::Window => "窗口",
            Role::MenuBar => "菜单栏",
            Role::ToolBar => "工具栏",
            Role::Pane => "面板",
            Role::Tree => "树",
            Role::List => "列表",
            Role::TextEditor => "编辑器",
            Role::Text => "文字",
            Role::StatusBar => "状态栏",
            Role::Group => "一组",
        }
    }
}

/// One part of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// What the part is for.
    pub role: Role,
    /// The name a person would say: the title of the tab, the name of the
    /// panel, the word the caret is on.
    pub name: String,
    /// What the part says now, when it says something: the text of the line,
    /// the state of the editor.
    pub value: Option<String>,
    /// Where the part is drawn, in logical pixels.
    pub rect: Rect,
    /// Whether the keyboard is on this part.
    pub focused: bool,
    /// The parts inside this one.
    pub children: Vec<Node>,
}

impl Node {
    #[cfg(windows)]
    pub(crate) fn uia_update(&self, scale: f64) -> accesskit::TreeUpdate {
        let root = accesskit::NodeId(1);
        let mut update = accesskit::TreeUpdate {
            nodes: Vec::new(),
            tree: Some(accesskit::Tree::new(root)),
            focus: root,
        };
        self.append_uia_node(root, scale, &mut update);
        update
    }

    #[cfg(windows)]
    fn append_uia_node(
        &self,
        id: accesskit::NodeId,
        scale: f64,
        update: &mut accesskit::TreeUpdate,
    ) {
        use accesskit::Role as Uia;
        let role = match self.role.semantic() {
            mobius_ui::accessibility::Role::Window => Uia::Window,
            mobius_ui::accessibility::Role::Menu => Uia::MenuBar,
            mobius_ui::accessibility::Role::Toolbar => Uia::Toolbar,
            mobius_ui::accessibility::Role::Tree => Uia::Tree,
            mobius_ui::accessibility::Role::List => Uia::List,
            mobius_ui::accessibility::Role::TextField => Uia::MultilineTextInput,
            mobius_ui::accessibility::Role::StaticText => Uia::Label,
            mobius_ui::accessibility::Role::Status => Uia::Status,
            _ => Uia::Group,
        };
        let mut node = accesskit::Node::new(role);
        node.set_label(self.name.clone());
        if let Some(value) = &self.value {
            node.set_value(value.clone());
        }
        if self.role == Role::TextEditor {
            node.set_read_only();
        }
        node.set_bounds(accesskit::Rect::new(
            f64::from(self.rect.origin.x) * scale,
            f64::from(self.rect.origin.y) * scale,
            f64::from(self.rect.max_x()) * scale,
            f64::from(self.rect.max_y()) * scale,
        ));
        if self.focused {
            update.focus = id;
        }
        let children: Vec<_> = self
            .children
            .iter()
            .enumerate()
            .map(|(index, child)| {
                let child_id = accesskit::NodeId((id.0 << 12) | (index as u64 + 1));
                child.append_uia_node(child_id, scale, update);
                child_id
            })
            .collect();
        node.set_children(children);
        update.nodes.push((id, node));
    }

    /// A part with nothing inside it.
    pub fn new(role: Role, name: impl Into<String>, rect: Rect) -> Self {
        Node {
            role,
            name: name.into(),
            value: None,
            rect,
            focused: false,
            children: Vec::new(),
        }
    }

    /// The same part, saying something.
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// The same part, with the keyboard on it.
    pub fn focused(mut self) -> Self {
        self.focused = true;
        self
    }

    /// The same part, with something inside it.
    pub fn with_children(mut self, children: Vec<Node>) -> Self {
        self.children = children;
        self
    }

    /// The part under a place on the screen, when there is one.
    ///
    /// The parts that are deeper are asked first: the smallest thing under the
    /// pointer is the thing the pointer is on.
    pub fn at(&self, point: Point) -> Option<&Node> {
        for child in self.children.iter().rev() {
            if let Some(found) = child.at(point) {
                return Some(found);
            }
        }
        self.rect.contains(point).then_some(self)
    }

    /// The part the keyboard is on, and the way to it.
    pub fn the_focused(&self) -> Vec<&Node> {
        let mut path = vec![self];
        for child in &self.children {
            if child.focused || child.children.iter().any(|inner| inner.focused) {
                path.extend(child.the_focused());
                break;
            }
        }
        path
    }

    /// The tree as text, one part per line.
    ///
    /// The indentation says what is inside what; the name of the role says
    /// what the part is for; the value is what it says now. It is what the
    /// view of the accessibility shows.
    pub fn to_text(&self) -> String {
        let mut lines = Vec::new();
        self.write(&mut lines, 0);
        lines.join("\n")
    }

    fn write(&self, lines: &mut Vec<String>, depth: usize) {
        let mut line = format!("{}{}", "  ".repeat(depth), self.role.name());
        if !self.name.is_empty() {
            line.push_str(&format!("：{}", self.name));
        }
        if let Some(value) = &self.value {
            line.push_str(&format!(" —— {value}"));
        }
        if self.focused {
            line.push_str("（键盘在这里）");
        }
        lines.push(line);
        for child in &self.children {
            child.write(lines, depth + 1);
        }
    }

    /// How many parts the tree has.
    pub fn count(&self) -> usize {
        1 + self.children.iter().map(Node::count).sum::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_window() -> Node {
        let tab = Node::new(
            Role::TextEditor,
            "main.rs",
            Rect::new(100.0, 100.0, 400.0, 300.0),
        )
        .with_value("fn main() {}");
        let sidebar =
            Node::new(Role::Tree, "文件", Rect::new(0.0, 0.0, 100.0, 400.0)).with_children(vec![
                Node::new(Role::List, "src", Rect::new(0.0, 20.0, 100.0, 200.0)),
            ]);
        Node::new(Role::Window, "编辑器", Rect::new(0.0, 0.0, 800.0, 500.0))
            .with_children(vec![sidebar, tab])
    }

    #[test]
    fn the_tree_is_text_that_says_what_is_in_the_window() {
        let text = a_window().to_text();
        assert!(text.contains("窗口：编辑器"), "got {text}");
        assert!(text.contains("编辑器：main.rs"), "got {text}");
        assert!(text.contains("fn main() {}"), "got {text}");
        assert!(
            text.lines().any(|line| line.starts_with("  树：文件")),
            "the tree of files is inside the window, got {text}"
        );
    }

    #[test]
    fn the_part_under_a_place_is_the_smallest_one() {
        let window = a_window();
        let found = window
            .at(Point { x: 200.0, y: 150.0 })
            .expect("the text is there");
        assert_eq!(found.role, Role::TextEditor);

        let found = window
            .at(Point { x: 10.0, y: 30.0 })
            .expect("the list is there");
        assert_eq!(found.role, Role::List, "the list is inside the tree");

        assert!(window.at(Point { x: 900.0, y: 10.0 }).is_none());
    }

    #[test]
    fn the_keyboard_is_somewhere_and_the_way_to_it_is_known() {
        let mut window = a_window();
        window.children[1].focused = true;
        let path = window.the_focused();
        assert_eq!(path[0].role, Role::Window);
        assert_eq!(path.last().unwrap().role, Role::TextEditor);

        let text = window.to_text();
        assert!(text.contains("（键盘在这里）"), "got {text}");
    }

    #[test]
    fn every_role_says_what_it_is() {
        for role in [
            Role::Window,
            Role::MenuBar,
            Role::ToolBar,
            Role::Pane,
            Role::Tree,
            Role::List,
            Role::TextEditor,
            Role::Text,
            Role::StatusBar,
            Role::Group,
        ] {
            assert!(!role.name().is_empty());
        }
    }
}
