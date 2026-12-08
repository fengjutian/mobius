//! The side bar: the section that the activity bar picked.
//!
//! Every activity has its own section, and the section shows what belongs to
//! it: the file tree, the hits of the last search, the files that git knows
//! have changed, the breakpoints of the file that is open.
//!
//! The component knows nothing about the editor: the rows are given to it,
//! and it says where they are and draws them. What a row does when it is
//! clicked is said in the row itself, so that the drawing and the clicking
//! cannot disagree.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use codeweaver_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
use codeweaver_ui::TextMeasurer;
use codeweaver_workspace::{NodeKind, TreeNode};

use crate::theme::Palette;
use crate::{file_icons, icons};

/// The height of the title of a section.
pub const TITLE_HEIGHT: f32 = 28.0;
/// The height of one row.
pub const ROW_HEIGHT: f32 = 22.0;
/// The room the box that filters the files takes.
///
/// The box stands at the top of the file tree, under the title of the
/// section, and the rows of the tree are under the box.
pub const FILTER_HEIGHT: f32 = 28.0;
/// How much a level of the tree is indented.
pub const INDENT: f32 = 14.0;
/// The space on the left of the rows.
const PADDING: f32 = 8.0;
/// The inset of a hierarchy guide from the start of its indentation level.
const GUIDE_INSET: f32 = 5.0;
/// The room the mark of a row takes before the name of the file.
///
const MARK_WIDTH: f32 = file_icons::SIZE + file_icons::GAP;
/// The file and folder icons share a column after the disclosure arrow.
const DISCLOSURE_WIDTH: f32 = 12.0;

/// What happens when a row is clicked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Nothing happens: the row is there to be read.
    None,
    /// The file is opened.
    OpenFile(PathBuf),
    OpenFolder(PathBuf),
    ToggleSearchGroup(PathBuf),
    /// The file is opened at a line.
    OpenFileAt { path: PathBuf, line: usize },
    /// A frame of the active debug session is selected.
    SelectDebugFrame(usize),
    /// The breakpoint of a line is put in, or taken out.
    ToggleBreakpoint(u32),
    /// An exception is caught, or not caught any more.
    ///
    /// The name is the one the adapter gave: the editor does not make them
    /// up.
    ToggleExceptionBreak(String),
    /// A function the program is to stop in is asked for.
    AddFunctionBreakpoint,
    /// A function the program was to stop in is taken away.
    ForgetFunctionBreakpoint(String),
    /// An expression to watch is asked for.
    AddWatchExpression,
    /// An expression that was watched is not watched any more.
    ForgetWatchExpression(String),
    /// One changed path is put in the Git staging area.
    StageGitPath(String),
    /// One changed path is taken out of the Git staging area.
    UnstageGitPath(String),
    /// A directory of the tree is opened, or closed.
    ToggleDirectory(PathBuf),
    /// The name of an entry is being typed in this row.
    ///
    /// The path is the one the entry has, or the one it is about to have: the
    /// mark in front of the name is the mark of that kind of file, and it
    /// follows the name while the name is typed.
    Editing(PathBuf),
    /// An extension is switched on, or off.
    ///
    /// The id is the one the extension is known by: `publisher.name`.
    ToggleExtension(String),
    /// A command is run: the row of a view of an extension.
    ///
    /// The id is the id of the command: `publisher.name.something`.
    RunCommand(String),
    /// The row has no command: clicking it says so.
    NoCommand,
}

/// One row of the side bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// What the row says.
    pub title: String,
    /// What is written on the right of it.
    pub detail: String,
    /// How deep the row is below the top of the section.
    pub depth: usize,
    /// Whether the row is a directory that can be opened.
    pub directory: bool,
    /// Whether the directory is open.
    pub expanded: bool,
    /// What happens when the row is clicked.
    pub action: Action,
    /// Whether the row is one of the rows that are picked.
    pub selected: bool,
    /// Where the row is drawn.
    pub rect: Rect,
}

impl Row {
    /// A row that says one thing.
    pub fn text(title: impl Into<String>, detail: impl Into<String>) -> Row {
        Row {
            title: title.into(),
            detail: detail.into(),
            depth: 0,
            directory: false,
            expanded: false,
            action: Action::None,
            selected: false,
            rect: Rect::new(0.0, 0.0, 0.0, 0.0),
        }
    }
}

/// What a button of the title bar says and does.
///
/// The component does not know where the button comes from: it knows what the
/// button says and what it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleAction {
    /// The text of the button.
    pub title: String,
    /// The command the button runs.
    pub command: String,
}

/// One button of the title bar, and where it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct TitleButton {
    /// The text of the button.
    pub title: String,
    /// The command the button runs.
    pub command: String,
    /// Where the button is drawn.
    pub rect: Rect,
}

pub const MORE_COMMAND: &str = "workbench.sidebarMore";
const ICON_BUTTON_WIDTH: f32 = 24.0;

fn title_icon(command: &str) -> Option<icons::Icon> {
    match command {
        "explorer.newFile" => Some(icons::Icon::NewFile),
        "explorer.newFolder" => Some(icons::Icon::NewFolder),
        "explorer.refresh" => Some(icons::Icon::Refresh),
        "explorer.collapseAll" => Some(icons::Icon::CollapseAll),
        "search.replaceInFiles" => Some(icons::Icon::Replace),
        MORE_COMMAND => Some(icons::Icon::Ellipsis),
        _ => None,
    }
}

/// Works out where the buttons of the title bar are.
///
/// The buttons come **from the right**: the first one in the list is the one
/// nearest to the edge of the window, the way VS Code puts the button of a
/// view next to the edge.
///
/// A button that does not fit is **left out**: a button that is drawn half is
/// a button that cannot be pressed.
pub fn title_buttons(
    panel: Rect,
    title: &str,
    actions: &[TitleAction],
    measurer: &mut dyn TextMeasurer,
) -> Vec<TitleButton> {
    let mut buttons = Vec::new();
    let mut right = panel.max_x() - PADDING;
    let title_width = measurer.measure(title, 12.0).width.min(panel.size.width * 0.5);
    let left = panel.origin.x + 2.0 * PADDING + title_width;
    for action in actions {
        if matches!(action.command.as_str(), "explorer.rename" | "explorer.delete") {
            break;
        }
        let width = if title_icon(&action.command).is_some() {
            ICON_BUTTON_WIDTH
        } else {
            measurer.measure(&action.title, 12.0).width + 14.0
        };
        if right - width < left {
            break;
        }
        right -= width;
        buttons.push(TitleButton {
            title: action.title.clone(),
            command: action.command.clone(),
            rect: Rect::new(
                right,
                panel.origin.y + 3.0,
                width,
                TITLE_HEIGHT - 6.0,
            ),
        });
    }
    if buttons.len() < actions.len() {
        let width = ICON_BUTTON_WIDTH;
        let left = left.min((panel.max_x() - PADDING - width).max(panel.origin.x + 2.0 * PADDING));
        while right - width < left {
            let Some(button) = buttons.pop() else { break; };
            right = button.rect.max_x();
        }
        if right - width >= left {
            buttons.push(TitleButton {
                title: "更多".to_owned(),
                command: MORE_COMMAND.to_owned(),
                rect: Rect::new(right - width, panel.origin.y + 3.0, width, TITLE_HEIGHT - 6.0),
            });
        }
    }
    // The list keeps the order the extension wrote them in: the first one is
    // the one nearest to the edge of the window.
    buttons
}

/// The button under the point, if one is.
pub fn hit_button(buttons: &[TitleButton], point: Point) -> Option<&TitleButton> {
    buttons
        .iter()
        .find(|button| button.rect.contains(point))
}

/// The rows of the file tree, in the order they are drawn.
///
/// The rows that do not fit in the panel are left out: a row that is drawn
/// under the edge of the panel cannot be clicked.
///
/// The `badges` are the letters that git writes next to the files that
/// changed: `M` for a file that changed, `A` for a new one, and so on. A
/// file that git does not know has no letter.
pub fn tree_rows(
    nodes: &[TreeNode],
    panel: Rect,
    badges: &BTreeMap<PathBuf, String>,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut y = panel.origin.y;
    for node in nodes {
        if y + ROW_HEIGHT > panel.origin.y + panel.size.height {
            break;
        }
        rows.push(Row {
            title: node.name.clone(),
            detail: badges.get(&node.path).cloned().unwrap_or_default(),
            depth: node.depth,
            directory: node.kind == NodeKind::Directory,
            expanded: node.expanded,
            action: if node.kind == NodeKind::Directory {
                Action::ToggleDirectory(node.path.clone())
            } else {
                Action::OpenFile(node.path.clone())
            },
            selected: false,
            rect: Rect::new(panel.origin.x, y, panel.size.width, ROW_HEIGHT),
        });
        y += ROW_HEIGHT;
    }
    rows
}

/// The rows of a list of things, one under the other.
pub fn list_rows(panel: Rect, things: Vec<Row>) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut y = panel.origin.y;
    for mut thing in things {
        if y + ROW_HEIGHT > panel.origin.y + panel.size.height {
            break;
        }
        thing.rect = Rect::new(panel.origin.x, y, panel.size.width, ROW_HEIGHT);
        rows.push(thing);
        y += ROW_HEIGHT;
    }
    rows
}

/// The row that was clicked, if one was.
///
/// The rows stand next to each other, so the edge between two of them
/// belongs to **one** of them: the one below. A click on the first pixel of
/// a row is a click on that row, not on the one above it.
///
/// This is why the row is looked for with a half-open range downwards. The
/// rectangle of the row itself is closed, because that rectangle is also
/// what is drawn, and a row that is drawn has to be clickable on its last
/// pixel as well.
pub fn hit(rows: &[Row], point: Point) -> Option<&Row> {
    rows.iter().find(|row| {
        let rect = row.rect;
        point.x >= rect.origin.x
            && point.x <= rect.max_x()
            && point.y >= rect.origin.y
            && point.y < rect.max_y()
    })
}

/// The kind of thing a row stands for, when the row is a file.
///
/// The row says what happens when it is clicked, and a row that opens a file
/// is a file: the mark in front of the name is the mark of that file. A row
/// that opens nothing has no mark.
fn file_path(action: &Action) -> Option<&Path> {
    match action {
        Action::OpenFile(path) | Action::OpenFileAt { path, .. } => Some(path),
        // The mark of the row that is being named follows the name: it is the
        // mark of the file the name would make.
        Action::Editing(path) => Some(path),
        Action::None
        | Action::OpenFolder(_)
        | Action::ToggleSearchGroup(_)
        | Action::SelectDebugFrame(_)
        | Action::ToggleBreakpoint(_)
        | Action::ToggleExceptionBreak(_)
        | Action::AddFunctionBreakpoint
        | Action::ForgetFunctionBreakpoint(_)
        | Action::AddWatchExpression
        | Action::ForgetWatchExpression(_)
        | Action::StageGitPath(_)
        | Action::UnstageGitPath(_)
        | Action::ToggleDirectory(_)
        | Action::ToggleExtension(_)
        | Action::RunCommand(_)
        | Action::NoCommand => None,
    }
}

/// The place the row stands for, whether it is a file or a directory.
///
/// It is the place the row is about, and it is what the drag of a file is
/// compared with: the row that is under the pointer says where the file would
/// land.
fn the_path_of_the_row(action: &Action) -> Option<&Path> {
    match action {
        Action::OpenFile(path)
        | Action::OpenFileAt { path, .. }
        | Action::ToggleDirectory(path)
        | Action::Editing(path) => Some(path),
        _ => None,
    }
}

/// Draws the section: its title, the buttons of its title, and its rows.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    scene: &mut FrameScene,
    viewport: Rect,
    panel: Rect,
    title: &str,
    buttons: &[TitleButton],
    rows: &[Row],
    // Where the caret stands in the name that is being typed in one of the
    // rows, counted in bytes. It is given for the row whose action is
    // `Editing`, and for no other: a name that is not being typed has no
    // caret of its own.
    name_caret: Option<usize>,
    // Whether the section has the keyboard: a row that is picked is drawn in
    // the color of the selection that is in force while it does.
    focus: bool,
    // The row a file that is being dragged would land in. It is drawn in the
    // color of a place where a file may be put, the way VS Code draws it.
    drop_target: Option<&Path>,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    // The color of the panel.
    scene.push_quad(panel, theme.window.side_bar_background, viewport);
    // The color of the border on the right of the panel.
    scene.push_quad(
        Rect::new(
            panel.max_x() - 1.0,
            panel.origin.y,
            1.0,
            panel.size.height,
        ),
        theme.window.side_bar_border,
        viewport,
    );
    // The ground of the title bar: it is a shade of the panel of its own.
    scene.push_quad(
        Rect::new(panel.origin.x, panel.origin.y, panel.size.width, TITLE_HEIGHT),
        theme.window.side_bar_background,
        viewport,
    );
    // A quiet divider gives the title and the tree their own visual levels
    // without turning the title into a heavy toolbar.
    scene.push_quad(
        Rect::new(
            panel.origin.x,
            panel.origin.y + TITLE_HEIGHT - 1.0,
            panel.size.width,
            1.0,
        ),
        theme.window.side_bar_border,
        viewport,
    );
    let title_x = panel.origin.x + PADDING;
    let title_right = buttons.last().map_or(panel.max_x(), |button| button.rect.origin.x) - PADDING;
    let title_bounds = Rect::new(title_x, panel.origin.y + 6.0, (title_right - title_x).max(0.0), 18.0);
    if title_bounds.size.width > 0.0 {
        scene.push_text(
            title,
            title_bounds,
            TextStyle {
                clip: title_bounds,
                // The color of the title of the section.
                color: theme.window.side_bar_title_foreground,
                font_size: 12.0,
                line_height: 16.0,
                family: TextFamily::SansSerif,
            },
        );
    }

    // The buttons of the title bar are on the right of the title: they are
    // what the person can do with the section that is on screen.
    for button in buttons {
        if let Some(icon) = title_icon(&button.command) {
            let size = 16.0;
            let x = button.rect.origin.x + (button.rect.size.width - size) / 2.0;
            let y = button.rect.origin.y + (button.rect.size.height - size) / 2.0;
            icons::draw(
                scene,
                panel,
                Rect::new(x, y, size, size),
                icon,
                theme.window.side_bar_title_foreground,
            );
            continue;
        }
        // The ground of a button: it is a shade of the panel of its own.
        scene.push_quad(button.rect, theme.window.side_bar_border, viewport);
        scene.push_text(
            button.title.clone(),
            Rect::new(
                button.rect.origin.x + 7.0,
                button.rect.origin.y + 2.0,
                (button.rect.size.width - 10.0).max(1.0),
                16.0,
            ),
            TextStyle {
                clip: viewport,
                // The color of the title of the section.
                color: theme.window.side_bar_title_foreground,
                font_size: 12.0,
                line_height: 16.0,
                family: TextFamily::SansSerif,
            },
        );
    }

    draw_rows(scene, viewport, panel, rows, name_caret, focus, drop_target, measurer, theme);
}

/// Draws the rows of the side bar.
///
/// Every row is drawn in the same order: the ground of the row, the
/// guides of the tree, the field of the name that is being typed, the
/// mark of the entry, the name itself, the caret in it, and the text
/// that stands on the right of the row.
///
/// The rows that run a command are drawn as buttons: they are the
/// actions the section offers, and not entries of the tree.
#[allow(clippy::too_many_arguments)]
pub fn draw_rows(
    scene: &mut FrameScene,
    viewport: Rect,
    panel: Rect,
    rows: &[Row],
    // Where the caret stands in the name of the row that is being named.
    name_caret: Option<usize>,
    // Whether the section has the keyboard.
    focus: bool,
    // The row a file that is being dragged would land in.
    drop_target: Option<&Path>,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    for row in rows {
        if matches!(&row.action, Action::RunCommand(id) if matches!(id.as_str(), "workspace.openFolder" | "git.clone")) {
            draw_command_row(scene, panel, row, measurer, theme);
            continue;
        }
        draw_selection_ground(scene, panel, row, focus, theme);
        draw_drop_ground(scene, panel, row, drop_target, theme);
        let indent = codeweaver_ui::tree::indent_x(row.rect.origin.x + PADDING, row.depth, INDENT);
        draw_hierarchy_guides(scene, panel, row, theme);
        let path = file_path(&row.action);
        let editing = matches!(&row.action, Action::Editing(_));
        let tree_entry =
            matches!(&row.action, Action::ToggleDirectory(_) | Action::OpenFile(_) | Action::Editing(_));
        let icon_x = indent + if tree_entry { DISCLOSURE_WIDTH } else { 0.0 };
        let name_x = if row.directory || path.is_some() {
            icon_x + MARK_WIDTH
        } else {
            indent
        };
        // The name that is being typed is typed into a field of its own, in
        // the row where the entry will stand: the way VS Code asks for the
        // name of a new file or folder. The field has the ground of an input,
        // and the caret stands where the next character will go.
        let field = Rect::new(
            name_x - 4.0,
            row.rect.origin.y + 1.0,
            (panel.max_x() - name_x - PADDING + 4.0).max(1.0),
            ROW_HEIGHT - 2.0,
        );
        draw_editing_field(scene, panel, editing, field, theme);
        if row.directory {
            draw_directory_icon(scene, panel, row, indent, icon_x, editing, tree_entry, theme);
        } else if let Some(path) = path {
            draw_file_icon(scene, panel, row, icon_x, path, theme);
        }
        draw_row_title(scene, panel, row, name_x, field, editing, focus, theme);
        draw_editing_caret(scene, row, editing, name_x, field, name_caret, measurer, theme);
        draw_row_detail(scene, viewport, panel, row, measurer, theme);
    }
}

/// Draws a row that runs a command as a button.
///
/// The row that opens a folder and the row that clones a repository are not
/// entries of the tree: they are the actions the section offers, and a
/// button says so.
fn draw_command_row(
    scene: &mut FrameScene,
    panel: Rect,
    row: &Row,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    scene.push_quad(row.rect, theme.window.button_background, panel);
    let width = measurer.measure(&row.title, 12.0).width.ceil().min(row.rect.size.width);
    scene.push_text(
        &row.title,
        Rect::new(
            row.rect.origin.x + (row.rect.size.width - width) / 2.0,
            row.rect.origin.y + 3.0,
            width,
            16.0,
        ),
        TextStyle {
            clip: row.rect,
            color: theme.window.button_foreground,
            font_size: 12.0,
            line_height: 16.0,
            family: TextFamily::SansSerif,
        },
    );
}

/// Draws the ground of a row that is picked.
///
/// The ground tells the person that the row is the one that is in force.
fn draw_selection_ground(
    scene: &mut FrameScene,
    panel: Rect,
    row: &Row,
    focus: bool,
    theme: &Palette,
) {
    // A row that is picked has the ground of the selection: the color of
    // the one that is in force while the section has the keyboard, and a
    // quieter one while it does not, the way VS Code draws a list it is
    // not writing in.
    if row.selected {
        scene.push_quad(
            row.rect,
            if focus {
                theme.window.list_active_selection_background
            } else {
                theme.window.list_inactive_selection_background
            },
            panel,
        );
    }
}

/// Draws the ground of the row a file that is being dragged would land in.
///
/// The ground says that a file may be put there.
fn draw_drop_ground(
    scene: &mut FrameScene,
    panel: Rect,
    row: &Row,
    drop_target: Option<&Path>,
    theme: &Palette,
) {
    // The row a file that is being dragged would land in has the ground of
    // a place where a file may be put.
    if let Some(target) = drop_target
        && the_path_of_the_row(&row.action) == Some(target)
    {
        scene.push_quad(row.rect, theme.window.list_drop_background, panel);
    }
}

/// Draws the lines that show how deep a row stands in the tree.
///
/// The lines are thin: they are there to make a deep tree readable, and not
/// to spend the room of the names on them.
fn draw_hierarchy_guides(
    scene: &mut FrameScene,
    panel: Rect,
    row: &Row,
    theme: &Palette,
) {
    // Thin hierarchy guides make a deep tree readable without spending
    // more horizontal room on exaggerated indentation.
    for level in 0..row.depth {
        let x = panel.origin.x + PADDING + level as f32 * INDENT + GUIDE_INSET;
        scene.push_quad(
            Rect::new(x, row.rect.origin.y, 1.0, row.rect.size.height),
            theme.window.side_bar_border,
            panel,
        );
    }
}

/// Draws the field the name that is being typed is written in.
///
/// The field has the ground of an input, and the caret stands where the next
/// character will go.
fn draw_editing_field(
    scene: &mut FrameScene,
    panel: Rect,
    editing: bool,
    field: Rect,
    theme: &Palette,
) {
    if editing {
        scene.push_quad(field, theme.window.input_background, panel);
        scene.push_quad(
            Rect::new(field.origin.x, field.origin.y, 1.0, field.size.height),
            theme.window.focus_border,
            panel,
        );
        scene.push_quad(
            Rect::new(field.origin.x, field.origin.y, field.size.width, 1.0),
            theme.window.focus_border,
            panel,
        );
        scene.push_quad(
            Rect::new(field.origin.x, field.max_y() - 1.0, field.size.width, 1.0),
            theme.window.focus_border,
            panel,
        );
    }
}

/// Draws the marks of a directory: the arrow that opens it and its icon.
///
/// A row that is being named has no arrow yet: there is nothing under it to
/// open.
#[allow(clippy::too_many_arguments)]
fn draw_directory_icon(
    scene: &mut FrameScene,
    panel: Rect,
    row: &Row,
    indent: f32,
    icon_x: f32,
    editing: bool,
    tree_entry: bool,
    theme: &Palette,
) {
    // A row that is being named has no arrow yet: there is nothing
    // under it to open.
    if !editing {
        let marker = if row.expanded {
            icons::Icon::ChevronDown
        } else {
            icons::Icon::ChevronRight
        };
        icons::draw(
            scene,
            panel,
            Rect::new(indent, row.rect.origin.y + 5.0, DISCLOSURE_WIDTH, 12.0),
            marker,
            // The color of the name of a directory.
            theme.window.side_bar_directory_foreground,
        );
    }
    if tree_entry {
        icons::draw(
            scene, panel,
            Rect::new(icon_x, row.rect.origin.y + (ROW_HEIGHT - file_icons::SIZE) / 2.0,
                file_icons::SIZE, file_icons::SIZE),
            if row.expanded { icons::Icon::FolderOpened } else { icons::Icon::Folder },
            theme.window.file_icon_setting,
        );
    }
}

/// Draws the mark of a file: it says what kind of file it is.
fn draw_file_icon(
    scene: &mut FrameScene,
    panel: Rect,
    row: &Row,
    icon_x: f32,
    path: &Path,
    theme: &Palette,
) {
    // The mark of the file says what kind of file it is.
    file_icons::draw_path(
        scene,
        panel,
        Rect::new(
            icon_x,
            row.rect.origin.y + (ROW_HEIGHT - file_icons::SIZE) / 2.0,
            file_icons::SIZE,
            file_icons::SIZE,
        ),
        path,
        theme,
    );
}

/// Draws the name of the row.
///
/// The name of a directory and the name of a file are told apart by their
/// color.
#[allow(clippy::too_many_arguments)]
fn draw_row_title(
    scene: &mut FrameScene,
    panel: Rect,
    row: &Row,
    name_x: f32,
    field: Rect,
    editing: bool,
    focus: bool,
    theme: &Palette,
) {
    scene.push_text(
        row.title.clone(),
        Rect::new(
            name_x,
            row.rect.origin.y + 3.0,
            (row.rect.max_x() - name_x - PADDING).max(1.0),
            18.0,
        ),
        TextStyle {
            clip: if editing { field } else { panel },
            // The name of a directory and the name of a file are told
            // apart by their color.
            color: if editing {
                theme.window.input_foreground
            } else if row.selected && focus {
                theme.window.list_active_selection_foreground
            } else if row.directory {
                theme.window.side_bar_directory_foreground
            } else {
                theme.window.side_bar_file_foreground
            },
            font_size: 13.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );
}

/// Draws the caret that stands in the name that is being typed.
#[allow(clippy::too_many_arguments)]
fn draw_editing_caret(
    scene: &mut FrameScene,
    row: &Row,
    editing: bool,
    name_x: f32,
    field: Rect,
    name_caret: Option<usize>,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    if editing {
        let caret = name_caret.unwrap_or(row.title.len()).min(row.title.len());
        let before = row.title.get(..caret).unwrap_or(&row.title);
        let width = measurer.measure(before, 13.0).width;
        scene.push_overlay_quad(
            Rect::new(
                name_x + width + 1.0,
                row.rect.origin.y + 4.0,
                1.0,
                ROW_HEIGHT - 8.0,
            ),
            theme.window.editor_cursor_foreground,
            field,
        );
    }
}

/// Draws the text that stands on the right of the row.
fn draw_row_detail(
    scene: &mut FrameScene,
    viewport: Rect,
    panel: Rect,
    row: &Row,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    if !row.detail.is_empty() {
        let width = measurer.measure(&row.detail, 12.0).width;
        scene.push_text(
            row.detail.clone(),
            Rect::new(
                panel.max_x() - PADDING - width,
                row.rect.origin.y + 4.0,
                width + 2.0,
                16.0,
            ),
            TextStyle {
                clip: viewport,
                // The color of the text on the right of a row.
                color: theme.window.side_bar_detail_foreground,
                font_size: 12.0,
                line_height: 16.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}

/// The place the box that filters the files stands in.
///
/// The box stands at the top of the file tree, the way VS Code puts it under
/// the title of the section.
pub fn filter_area(content: Rect) -> Rect {
    Rect::new(
        content.origin.x + PADDING,
        content.origin.y + 4.0,
        (content.size.width - 2.0 * PADDING).max(1.0),
        FILTER_HEIGHT - 8.0,
    )
}

/// Draws the box that filters the files.
///
/// The box has the look of an input: a border, a ground, and a caret that
/// stands where the next character will go. The text that is written in it
/// slides to the left when it does not fit, so that the caret is always
/// visible.
#[allow(clippy::too_many_arguments)]
pub fn draw_filter(
    scene: &mut FrameScene,
    viewport: Rect,
    area: Rect,
    text: &str,
    caret: usize,
    placeholder: &str,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    let Some(clip) = area.intersection(viewport) else { return; };
    scene.push_quad(area, theme.window.input_border, clip);
    scene.push_quad(
        Rect::new(
            area.origin.x + 1.0,
            area.origin.y + 1.0,
            (area.size.width - 2.0).max(0.0),
            (area.size.height - 2.0).max(0.0),
        ),
        theme.window.input_background,
        clip,
    );
    let field = Rect::new(
        area.origin.x + 8.0,
        area.origin.y + 4.0,
        (area.size.width - 16.0).max(0.0),
        18.0,
    );
    let Some(field_clip) = field.intersection(clip) else { return; };
    let advance = measurer.measure(text, 13.0).width;
    let offset = (advance + 1.0 - field.size.width).max(0.0);
    scene.push_text(
        if text.is_empty() { placeholder } else { text },
        Rect::new(
            field.origin.x - offset,
            field.origin.y,
            field.size.width + offset,
            18.0,
        ),
        TextStyle {
            clip: field_clip,
            color: if text.is_empty() {
                theme.window.input_placeholder_foreground
            } else {
                theme.window.input_foreground
            },
            font_size: 13.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );
    // The caret stands where the next character will go.
    let before: String = text.chars().take(caret).collect();
    let before_width = measurer.measure(&before, 13.0).width;
    scene.push_quad(
        Rect::new(
            field.origin.x + before_width - offset,
            field.origin.y,
            1.0,
            18.0,
        ),
        theme.window.editor_cursor_foreground,
        field_clip,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use codeweaver_ui::MonospaceMeasurer;

    /// The colors of the window, as the default theme gives them.
    fn theme() -> Palette {
        let window = crate::theme::Window::from_colors(&std::collections::BTreeMap::new());
        Palette {
            text: crate::theme::Text::from_colors(&std::collections::HashMap::new(), &window),
            window,
        }
    }

    /// The panel of a side bar.
    fn panel() -> Rect {
        Rect::new(48.0, 0.0, 220.0, 400.0)
    }

    /// A tree with one directory and one file.
    fn nodes() -> Vec<TreeNode> {
        vec![
            TreeNode {
                name: "src".to_owned(),
                path: PathBuf::from("src"),
                kind: NodeKind::Directory,
                children: Vec::new(),
                expanded: true,
                depth: 0,
            },
            TreeNode {
                name: "main.rs".to_owned(),
                path: PathBuf::from("src/main.rs"),
                kind: NodeKind::File,
                children: Vec::new(),
                expanded: false,
                depth: 1,
            },
        ]
    }

    #[test]
    fn the_rows_of_the_tree_are_under_each_other() {
        let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].rect.origin.y, panel().origin.y);
        assert_eq!(rows[1].rect.origin.y, panel().origin.y + ROW_HEIGHT);
    }

    #[test]
    fn a_directory_is_told_from_a_file() {
        let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
        assert!(rows[0].directory);
        assert!(rows[0].expanded);
        assert!(!rows[1].directory);
        assert_eq!(rows[1].depth, 1);
    }

    #[test]
    fn the_rows_that_do_not_fit_are_left_out() {
        let small = Rect::new(48.0, 0.0, 220.0, 30.0);
        let rows = tree_rows(&nodes(), small, &BTreeMap::new());
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn the_row_that_was_clicked_is_the_one_under_the_point() {
        let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
        let first = rows[0].rect;
        assert_eq!(
            hit(&rows, Point { x: 60.0, y: first.origin.y + 4.0 }),
            Some(&rows[0])
        );
        assert_eq!(hit(&rows, Point { x: 60.0, y: 380.0 }), None);
    }

    #[test]
    fn clicking_a_row_of_the_tree_opens_the_file() {
        let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
        assert_eq!(rows[1].action, Action::OpenFile(PathBuf::from("src/main.rs")));
    }

    #[test]
    fn the_file_has_a_mark_that_says_what_kind_of_file_it_is() {
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(8.0);
        let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
        draw(
            &mut scene,
            Rect::new(0.0, 0.0, 800.0, 600.0),
            panel(),
            "文件",
            &[],
            &rows,
            None,
            true,
            None,
            &mut measurer,
            &theme(),
        );
        // The mark of the file is drawn in the colour of its kind, as a glyph
        // of the icon font.
        let code = file_icons::color_of(file_icons::Kind::Code, &theme());
        assert!(
            scene
                .glyph_runs
                .iter()
                .any(|run| run.color == code && run.family == TextFamily::Icon),
            "the mark of the file is drawn"
        );
    }

    #[test]
    fn the_name_of_the_file_starts_after_its_mark() {
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(8.0);
        let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
        draw(
            &mut scene,
            Rect::new(0.0, 0.0, 800.0, 600.0),
            panel(),
            "文件",
            &[],
            &rows,
            None,
            true,
            None,
            &mut measurer,
            &theme(),
        );
        assert!(scene.glyph_runs.iter().any(|run| {
            run.text == icons::Icon::FolderOpened.codepoint().to_string()
        }));
        let name = scene.glyph_runs.iter().find(|run| run.text == "main.rs").unwrap().bounds;
        assert_eq!(
            name.origin.x,
            panel().origin.x + PADDING + INDENT + DISCLOSURE_WIDTH + MARK_WIDTH
        );
    }

    #[test]
    fn the_row_a_file_would_land_in_has_the_ground_of_a_place_where_a_file_may_be_put() {
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(8.0);
        let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
        draw(
            &mut scene,
            Rect::new(0.0, 0.0, 800.0, 600.0),
            panel(),
            "文件",
            &[],
            &rows,
            None,
            true,
            Some(Path::new("src")),
            &mut measurer,
            &theme(),
        );
        assert!(
            scene
                .quads
                .iter()
                .any(|quad| quad.color == theme().window.list_drop_background),
            "the row the file would land in is drawn in the colour of a place where a file may be put"
        );
    }

    /// A button of the title bar.
    fn an_action(title: &str, command: &str) -> TitleAction {
        TitleAction {
            title: title.to_owned(),
            command: command.to_owned(),
        }
    }

    #[test]
    fn the_letter_of_a_changed_file_is_written_next_to_it() {
        let mut badges = BTreeMap::new();
        badges.insert(PathBuf::from("src/main.rs"), "M".to_owned());

        let rows = tree_rows(&nodes(), panel(), &badges);

        assert_eq!(rows[1].detail, "M", "the file that changed says so");
        assert_eq!(rows[0].detail, "", "the folder says nothing of its own");
    }

    #[test]
    fn a_file_that_git_does_not_know_has_no_letter() {
        let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());

        assert_eq!(rows[1].detail, "");
    }

    #[test]
    fn the_buttons_of_the_title_bar_come_from_the_right() {
        let mut measurer = MonospaceMeasurer::new(8.0);
        let actions = vec![an_action("一", "one.go"), an_action("二", "two.go")];
        let buttons = title_buttons(panel(), "文件", &actions, &mut measurer);
        assert_eq!(buttons.len(), 2);
        // The first one in the list is the one nearest to the edge of the
        // window, the way VS Code puts it.
        assert!(buttons[0].rect.max_x() > buttons[1].rect.max_x());
        assert_eq!(buttons[0].title, "一");
        assert_eq!(buttons[0].command, "one.go");
    }

    #[test]
    fn a_narrow_title_bar_reserves_space_for_its_title() {
        let mut measurer = MonospaceMeasurer::new(8.0);
        let narrow = Rect::new(40.0, 0.0, 72.0, 200.0);
        let actions = [an_action("新文件夹", "explorer.newFolder")];
        assert!(title_buttons(narrow, "资源管理器", &actions, &mut measurer)
            .iter().all(|button| button.command == MORE_COMMAND));
    }

    #[test]
    fn a_button_that_does_not_fit_is_left_out() {
        let mut measurer = MonospaceMeasurer::new(8.0);
        let actions: Vec<TitleAction> = (0..8)
            .map(|number| an_action("一个按钮", &format!("command{number}")))
            .collect();
        let buttons = title_buttons(panel(), "资源管理器", &actions, &mut measurer);
        assert!(
            buttons.len() < actions.len(),
            "the buttons that do not fit are left out"
        );
        // Every button that is there is whole: a button that is drawn half is
        // a button that cannot be pressed.
        for button in &buttons {
            assert!(button.rect.max_x() <= panel().max_x());
            assert!(button.rect.origin.x >= panel().origin.x);
        }
    }

    #[test]
    fn the_button_under_the_point_is_the_one_that_was_pressed() {
        let mut measurer = MonospaceMeasurer::new(8.0);
        let actions = vec![an_action("刷新", "one.go")];
        let buttons = title_buttons(panel(), "文件", &actions, &mut measurer);
        let button = &buttons[0];
        let point = Point {
            x: button.rect.origin.x + 2.0,
            y: button.rect.origin.y + 2.0,
        };
        assert_eq!(
            hit_button(&buttons, point).map(|one| one.command.as_str()),
            Some("one.go")
        );
        assert!(hit_button(&buttons, Point { x: 0.0, y: 500.0 }).is_none());
    }
}
