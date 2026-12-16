export type ComponentDoc = {
  group: string;
  name: string;
  description: string;
  properties: Array<{ name: string; type: string; description: string }>;
  usage: string;
};

export const components: ComponentDoc[] = [
  {
    group: "Foundations", name: "interaction", description: "A single priority model for disabled, loading, drag, press, hover, and focus.",
    properties: [
      { name: "enabled", type: "bool", description: "Whether the control accepts interaction." },
      { name: "focused / hovered / pressed", type: "bool", description: "Current pointer and keyboard state." },
      { name: "dragging / loading", type: "bool", description: "Higher-priority transient states." },
      { name: "visual_state()", type: "VisualState", description: "Resolves all flags to one paint state." },
    ],
    usage: `use mobius_ui::interaction::InteractionState;

let state = InteractionState {
    hovered: true,
    ..Default::default()
};
let visual = state.visual_state();`,
  },
  {
    group: "Foundations", name: "theme", description: "Semantic light and dark tokens with consistent component state colors.",
    properties: [
      { name: "ThemeTokens", type: "struct", description: "Semantic canvas, surface, text, border and intent colors." },
      { name: "ComponentKind", type: "enum", description: "The component family being styled." },
      { name: "StyleState", type: "struct", description: "Visual, focus, selection, check and validation state." },
      { name: "resolve_style()", type: "fn", description: "Returns renderer-independent component colors." },
    ],
    usage: `use mobius_ui::theme::{resolve_style, ComponentKind, StyleState, ThemeTokens};

let tokens = ThemeTokens::dark();
let style = resolve_style(&tokens, ComponentKind::Button, StyleState::default());`,
  },
  {
    group: "Foundations", name: "accessibility", description: "Roles, focus ancestry, values, and live announcements without a platform dependency.",
    properties: [
      { name: "AccessibleNode", type: "struct", description: "Role, label, state, value and parent relationship." },
      { name: "AccessibilityTree", type: "struct", description: "Owns semantic nodes and focused identity." },
      { name: "focus()", type: "method", description: "Moves semantic focus and returns the resulting change." },
      { name: "announce()", type: "method", description: "Queues a polite or assertive live announcement." },
    ],
    usage: `use mobius_ui::accessibility::{AccessibleNode, AccessibilityTree, Role};

let node = AccessibleNode::new(1, None, Role::Button, "Save");
let mut tree = AccessibilityTree::new([node]);
tree.focus(Some(&1));`,
  },
  {
    group: "Navigation", name: "focus", description: "Scope-aware keyboard navigation that restores focus after modal flows.",
    properties: [
      { name: "FocusEntry", type: "struct", description: "A focusable identity and its enabled state." },
      { name: "FocusScope", type: "struct", description: "Ordered focus entries with optional wrapping." },
      { name: "FocusManager", type: "struct", description: "Stack of scopes with automatic restoration." },
      { name: "push_scope() / pop_scope()", type: "method", description: "Enter or leave modal focus contexts." },
    ],
    usage: `use mobius_ui::focus::{FocusEntry, FocusId, FocusManager, FocusScope};

let root = FocusScope::new([FocusEntry::enabled(FocusId::new(1))], true);
let mut focus = FocusManager::new(root);
focus.current_mut().and_then(FocusScope::focus_next);`,
  },
  {
    group: "Navigation", name: "tabs", description: "Scrollable tab geometry, close targets, reveal behavior, and insertion slots.",
    properties: [
      { name: "bounds", type: "[f32; 4]", description: "Tab strip rectangle." },
      { name: "widths", type: "IntoIterator<f32>", description: "Measured width for each tab." },
      { name: "scroll", type: "f32", description: "Horizontal viewport offset." },
      { name: "reveal() / tab_at()", type: "method", description: "Reveal a tab or hit-test a pointer." },
    ],
    usage: `use mobius_ui::tabs::TabStripLayout;

let tabs = TabStripLayout::new([0.0, 0.0, 480.0, 36.0], [120.0, 160.0], 0.0);
let first = tabs.tab_bounds(0);
let next_scroll = tabs.reveal(1);`,
  },
  {
    group: "Navigation", name: "breadcrumb", description: "Keep the useful suffix visible while collapsing a long path.",
    properties: [
      { name: "new()", type: "constructor", description: "Accepts bounds, item widths, separator width and overflow width." },
      { name: "visible_indices()", type: "iterator", description: "Items that fit after overflow calculation." },
      { name: "overflow_bounds()", type: "Option<[f32; 4]>", description: "Overflow affordance geometry." },
      { name: "hit()", type: "Option<BreadcrumbHit>", description: "Item, separator or overflow under the pointer." },
    ],
    usage: `use mobius_ui::breadcrumb::BreadcrumbLayout;

let crumbs = BreadcrumbLayout::new(
    [0.0, 0.0, 420.0, 28.0], &[72.0, 96.0, 140.0], 12.0, 28.0, 8.0,
);
for index in crumbs.visible_indices() { /* draw item */ }`,
  },
  {
    group: "Collections", name: "list_state", description: "Stable selection, range selection, type-ahead, paging, and optional wrapping.",
    properties: [
      { name: "items", type: "ListItem<Id>", description: "Stable id, label and enabled state." },
      { name: "mode", type: "SelectionMode", description: "Single or multiple selection behavior." },
      { name: "move_cursor()", type: "method", description: "Keyboard navigation with paging and extension." },
      { name: "type_ahead()", type: "method", description: "Moves to the next matching label." },
    ],
    usage: `use mobius_ui::list_state::{ListItem, ListState, SelectionMode};

let items = [ListItem::new("a", "Alpha"), ListItem::new("b", "Beta")];
let mut list = ListState::new(items, SelectionMode::Single);
list.click(0, false, false);`,
  },
  {
    group: "Collections", name: "tree_state", description: "Lazy nodes, filtering, range selection, checks, and drop targets.",
    properties: [
      { name: "TreeNode", type: "struct", description: "Identity, parent, label, enabled state and children state." },
      { name: "toggle_expanded()", type: "method", description: "Expands a branch or requests lazy children." },
      { name: "set_filter()", type: "method", description: "Filters while preserving matching ancestry." },
      { name: "drop_target()", type: "method", description: "Calculates before, inside or after placement." },
    ],
    usage: `use mobius_ui::tree_state::{TreeNode, TreeState};

let nodes = [TreeNode::branch("src", None, "src", true)];
let mut tree = TreeState::new(nodes);
let action = tree.toggle_expanded(&"src");`,
  },
  {
    group: "Collections", name: "table_state", description: "Sorting, column pinning, row selection, resizing, and cell edits.",
    properties: [
      { name: "rows / columns", type: "TableRow / TableColumn", description: "Stable row identities and constrained column widths." },
      { name: "toggle_sort()", type: "method", description: "Updates single or additive sorting." },
      { name: "resize_column()", type: "method", description: "Clamps resizing to column limits." },
      { name: "begin_edit() / commit_edit()", type: "method", description: "Owns a transactional cell text field." },
    ],
    usage: `use mobius_ui::list_state::SelectionMode;
use mobius_ui::table_state::{TableColumn, TableRow, TableState};

let columns = [TableColumn::new("name", 220.0)];
let rows = [TableRow::new(1)];
let mut table = TableState::new(rows, columns, SelectionMode::Single);`,
  },
  {
    group: "Inputs", name: "text_field", description: "UTF-8 editing, word movement, selection, IME preedit, undo, and redo.",
    properties: [
      { name: "text()", type: "&str", description: "Current committed UTF-8 text." },
      { name: "set_selection()", type: "method", description: "Sets anchor and head at valid character boundaries." },
      { name: "apply()", type: "method", description: "Applies a TextFieldCommand as an edit." },
      { name: "set_composition() / commit_composition()", type: "method", description: "Keeps IME preedit separate until commit." },
    ],
    usage: `use mobius_ui::text_field::{TextFieldCommand, TextFieldState};

let mut field = TextFieldState::new("Hello");
field.apply(TextFieldCommand::SelectAll);
field.insert("Möbius");`,
  },
  {
    group: "Inputs", name: "quick_pick_state", description: "Grouped fuzzy results, async versions, descriptions, and multi-select.",
    properties: [
      { name: "QuickPickItem", type: "struct", description: "Id, label, description, group and enabled state." },
      { name: "set_query()", type: "method", description: "Runs local fuzzy filtering and highlight ranges." },
      { name: "begin_request() / apply_results()", type: "method", description: "Rejects stale asynchronous result sets." },
      { name: "choose_highlighted()", type: "method", description: "Returns selection, creation or submission action." },
    ],
    usage: `use mobius_ui::list_state::SelectionMode;
use mobius_ui::quick_pick_state::{QuickPickItem, QuickPickState};

let mut pick = QuickPickState::new(
    [QuickPickItem::new(1, "Open file")], SelectionMode::Single,
);
pick.set_query("open");`,
  },
  {
    group: "Inputs", name: "form", description: "Validation, submission, numeric input, sliders, and segmented values.",
    properties: [
      { name: "FieldState<T>", type: "struct", description: "Value, dirty, touched, validation and read-only state." },
      { name: "FormState<Id>", type: "struct", description: "Aggregates validity and submission across fields." },
      { name: "begin_validation()", type: "method", description: "Creates a token for race-safe asynchronous validation." },
      { name: "begin_submit() / finish_submit()", type: "method", description: "Tracks one active submission." },
    ],
    usage: `use mobius_ui::form::{FieldState, FormState};

let mut email = FieldState::new(String::new());
email.set_value("hello@example.com".into());
let mut form = FormState::default();
form.sync_field("email", &email);`,
  },
  {
    group: "Overlays", name: "context_menu", description: "Command-backed nested menus with live state, shortcuts, and recents.",
    properties: [
      { name: "ContextMenuSpec", type: "enum", description: "Command, separator or nested submenu specification." },
      { name: "rebuild()", type: "method", description: "Resolves live command status and keybindings." },
      { name: "activate()", type: "method", description: "Runs an enabled command and records recency." },
      { name: "recent_entries()", type: "method", description: "Builds a recent-command section." },
    ],
    usage: `use mobius_ui::context_menu::ContextMenu;

let mut menu = ContextMenu::<&str>::new(6);
// menu.rebuild(&specs, &registry, &context);
// menu.activate(&"rename", &registry, &context);`,
  },
  {
    group: "Overlays", name: "dialog", description: "Modal layout, dismissal policy, async actions, and multi-step flows.",
    properties: [
      { name: "DialogState", type: "struct", description: "Open state, actions, dismissal and asynchronous task state." },
      { name: "set_dismiss_policy()", type: "method", description: "Controls Escape and backdrop dismissal." },
      { name: "begin_task() / finish_task()", type: "method", description: "Guards an asynchronous dialog action." },
      { name: "DialogLayout", type: "struct", description: "Panel, title, body, footer and action geometry." },
    ],
    usage: `use mobius_ui::dialog::DialogState;

let mut dialog = DialogState::new(Some("save"), Some("cancel"));
dialog.set_dismiss_policy(true, false);
let event = dialog.open();`,
  },
  {
    group: "Overlays", name: "notification", description: "Deduplicated history, progress, actions, timing, and do-not-disturb.",
    properties: [
      { name: "max_visible / max_history", type: "usize", description: "Limits for toast display and retained history." },
      { name: "push()", type: "method", description: "Adds or deduplicates a notification." },
      { name: "set_progress()", type: "method", description: "Updates determinate progress." },
      { name: "advance()", type: "method", description: "Expires timed notifications at a monotonic timestamp." },
    ],
    usage: `use mobius_ui::notification::{NotificationOptions, NotificationState};

let mut notifications = NotificationState::<&str>::new(3, 100);
let (id, event) = notifications.push("Build complete", NotificationOptions::default(), 0.0);`,
  },
  {
    group: "Layout", name: "dock", description: "Nested tab stacks, constrained splits, drop zones, and snapshots.",
    properties: [
      { name: "DockNode", type: "enum", description: "Pane, stack or recursive split tree." },
      { name: "layout()", type: "method", description: "Calculates stack and divider rectangles." },
      { name: "dock()", type: "method", description: "Moves a pane to a center or edge zone." },
      { name: "snapshot() / restore()", type: "method", description: "Persists and restores layout state." },
    ],
    usage: `use mobius_ui::dock::{DockNode, DockPane, DockState};

let pane = DockPane::new("editor", [240.0, 160.0]);
let root = DockNode::Stack { panes: vec![pane], active: "editor" };
let dock = DockState::new(root);
let geometry = dock.layout([0.0, 0.0, 1200.0, 800.0], 4.0);`,
  },
  {
    group: "Layout", name: "grid", description: "Fixed, intrinsic, and fractional rows and columns.",
    properties: [
      { name: "columns / rows", type: "&[Track]", description: "Fixed, fractional or intrinsic tracks." },
      { name: "gap", type: "[f32; 2]", description: "Horizontal and vertical gaps." },
      { name: "column_span() / row_span()", type: "method", description: "Resolved track origin and size." },
      { name: "cell_bounds()", type: "method", description: "Rectangle for a cell with optional spanning." },
    ],
    usage: `use mobius_ui::grid::{GridLayout, Track};

let grid = GridLayout::new(
    [0.0, 0.0, 640.0, 480.0],
    &[Track::Fixed(200.0), Track::Fraction(1.0)],
    &[Track::Fraction(1.0)], [12.0, 12.0],
);`,
  },
  {
    group: "Layout", name: "scroll_view", description: "Two-axis scrolling, reveal behavior, and overlay scrollbar geometry.",
    properties: [
      { name: "viewport", type: "[f32; 4]", description: "Visible rectangle in window coordinates." },
      { name: "content_size", type: "[f32; 2]", description: "Full scrollable width and height." },
      { name: "scroll_by() / clamp_offset()", type: "method", description: "Updates a valid two-axis offset." },
      { name: "ensure_visible()", type: "method", description: "Returns an offset that reveals a content rectangle." },
    ],
    usage: `use mobius_ui::scroll_view::ScrollViewLayout;

let view = ScrollViewLayout::new([0.0, 0.0, 400.0, 300.0], [900.0, 1600.0]);
let offset = view.scroll_by([0.0, 0.0], [0.0, 120.0]);
let visible = view.visible_content(offset);`,
  },
];
