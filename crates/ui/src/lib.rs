//! The editor's user interface layer.
//!
//! The UI layer owns the state, the layout, the hit testing and the focus,
//! and hands the render layer an immutable picture of one frame. It never
//! touches the GPU, the file system or the agent: those are services it
//! asks, not things it owns.
//!
//! - [`layout`] turns a buffer into the visual lines that fit the viewport;
//! - [`measure`] is how the layout asks the renderer where characters are;
//! - [`view`] holds the scroll position and the caret's shape.

pub mod layout;
pub mod view;

pub use mobius_ui_kit::{
    accessibility, action, anchored_popup, animation, badge, breadcrumb, button, clipboard,
    command, command_palette, context_menu, dialog, dock, drag_drop, focus, form, form_controls,
    fuzzy, grid, hover_overlay, interaction, keybinding_editor, list, list_state, measure,
    menu_state, multi_split, notification, overlay, picker, popup_menu, progress, quick_pick,
    quick_pick_state, scroll_view, select, single_line, split_pane, tab_state, table, table_state,
    tabs, text_field, text_input, theme, toast_stack, toolbar, tooltip, tree, tree_state,
    variable_list, virtual_tree,
};

pub use layout::{
    Decoration, InlineHint, RowKind, TextLayout, VisualLine, VisualPosition, WrapAffinity,
};
pub use measure::{LineMetrics, MonospaceMeasurer, TextMeasurer};
pub use view::{CaretShape, SelectionRect, ViewState, caret_shape, selection_rects};
