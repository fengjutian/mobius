# mobius-ui

Renderer-independent UI layout helpers with zero Cargo dependencies.

The crate provides layout geometry and small state models. The application
supplies drawing, input events, styling, and font shaping.

## Installation

```sh
cargo add mobius-ui
```

## Development and publishing

The source lives in the Mobius editor repository under `crates/ui-kit`. Run
tests from the editor repository root:

```powershell
cargo test --manifest-path Cargo.toml -p mobius-ui
```

The Astro component website lives in `website/` inside this crate:

```powershell
cd crates/ui-kit/website
npm ci
npm run dev
```

Run `npm run build` to generate the static site in `website/dist/`.

The standalone repository is a publishing mirror. After committing changes to
this directory, synchronize it without including the rest of the editor:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\tools\publish-ui-kit.ps1
```

The script configures the `mobius-ui` remote when needed, preserves the
standalone repository history, and publishes only this directory.

This release requires Rust 1.96. Coordinates and dimensions are in logical
pixels. Convert pointer coordinates to the same local coordinate space as the
layout before hit testing.

## Components

| Module | Use |
| --- | --- |
| `interaction` | Resolve shared disabled, loading, dragging, pressed, hover, and focus state |
| `focus` | Navigate focus order, skip disabled entries, trap modal scopes, and restore focus |
| `action` | Express renderer- and platform-independent semantic component actions |
| `accessibility` | Describe roles, states, values, focus ancestry, and live announcements |
| `animation` | Drive easing, tween, spring, visibility, caret, and progress animations |
| `theme` | Resolve semantic light/dark colors into consistent component state styles |
| `popup_menu` | Position an anchored menu and map pointer coordinates to rows |
| `menu_state` | Navigate and activate actions, checks, radio groups, and submenus |
| `anchored_popup` | Place a floating panel below an anchor or flip it above |
| `button` | Lay out icon/text buttons, expand hit targets, and resolve interaction state |
| `clipboard` | Negotiate copy/cut formats, async paste previews, and sensitive expiry |
| `command` | Share context-aware command state, key sequences, priorities, and conflicts |
| `command_palette` | Search commands, collect arguments, rank recents, and track async execution |
| `context_menu` | Build nested command menus with live state, shortcuts, and recent actions |
| `keybinding_editor` | Record, override, disable, validate, import, and apply shortcuts |
| `text_input` | Lay out single-line input text, selection, caret, and trailing actions |
| `text_field` | Edit UTF-8 text with selections, word movement, IME preedit, and undo/redo |
| `quick_pick` | Compose an input, virtualized result rows, and an optional footer |
| `quick_pick_state` | Fuzzy-match grouped async results with multi-select and create actions |
| `select` | Filter, navigate, and lay out single- or multi-select options and groups |
| `form_controls` | Lay out labeled check/radio indicators and switches |
| `form` | Track validation/submission and control slider, number, and segmented values |
| `dialog` | Lay out modals and manage dismissal, async actions, and multi-step wizards |
| `dock` | Nest tab stacks and constrained splits with docking and layout snapshots |
| `tooltip` | Place a tooltip around an anchor with flipping and viewport clamping |
| `hover_overlay` | Delay and safely transit pointer-driven tooltips, popovers, and submenus |
| `toolbar` | Lay out, prioritize, navigate, refresh, and activate grouped commands |
| `breadcrumb` | Preserve a path root and suffix while collapsing middle items |
| `badge` | Size compact labels and removable chips |
| `progress` | Clamp determinate progress into a track |
| `drag_drop` | Negotiate payload effects, targets, async drops, hover expansion, and edge scrolling |
| `multi_split` | Normalize and lay out any number of resizable panes |
| `overlay` | Order, dismiss, capture, and restore focus across floating UI layers |
| `grid` | Resolve fixed, intrinsic, and fractional row/column tracks |
| `table` | Virtualize fixed-height rows and resize table columns |
| `table_state` | Select stable rows, sort, pin/reorder columns, and edit cells |
| `virtual_tree` | Combine expandable source rows with variable-height virtualization |
| `toast_stack` | Stack variable-size notifications from a viewport corner |
| `notification` | Manage toast timing, deduplication, actions, progress, DND, and history |
| `picker` | Center a fixed-height picker panel and hit-test visible rows |
| `list` | Compute visible rows, scrolling, and scrollbar geometry |
| `list_state` | Navigate and select stable list items with multi-select and type-ahead |
| `variable_list` | Compute pixel scrolling, visible rows, and hit indices for mixed row heights |
| `scroll_view` | Clamp two-axis pixel scrolling, reveal content, and lay out overlay scrollbars |
| `tree` | Track expanded and visible rows from preorder depths |
| `tree_state` | Manage stable nodes, lazy loading, filtering, checks, and drop targets |
| `measure` | Supply text measurements and UTF-8 byte boundaries |
| `single_line` | Compute horizontal scrolling and caret geometry for an input |
| `split_pane` | Lay out two panes and compute divider hit targets and drag fractions |
| `tabs` | Lay out scrollable tabs, reveal active tabs, and hit close or drop positions |
| `tab_state` | Manage preview, pinned, dirty, MRU, closing, and cross-group tab state |

### Fixed-height lists

Store the first visible row in the application. Use `visible` to choose which
rows to draw, `scroll` for wheel or keyboard movement, and `reveal` to bring a
selected row into view. Pass a finite, positive row height. The visible range
uses zero-based, half-open indices.

Use `ListViewport::with_capacity` when the application already knows how many
rows fit. This also lets painting and keyboard pagination share the same
capacity.

```rust
use mobius_ui::list::ListViewport;

let viewport = ListViewport::new(100, 200.0, 20.0);
assert_eq!(viewport.visible(viewport.scroll(0, 5)), 5..15);
```

Use `scrollbar` to obtain the thumb geometry when the list can scroll.
`Scrollbar::first_at` converts a dragged thumb position, relative to the
track's top, back into the first row.

### Buttons

Use `ButtonLayout` with measured label and optional icon sizes. It returns
content rectangles for start, center, or end alignment and can calculate an
ideal content-sized button. `hit` supports extra pointer slop without changing
painted bounds. `ButtonInteraction::visual_state` resolves disabled, pressed,
hovered, focused, and idle presentation states. The application owns commands,
input capture, colors, and drawing. See [the button design](docs/button.md).

### Popup menus

Pass the anchor and pointer relative to the viewport's top-left corner.
`bounds` and `row_bounds` return `[x, y, width, height]`. Draw highlights
using `row_bounds` for valid row indices and resolve clicks with `row_at`.
The clickable row includes the horizontal menu padding. Clip to the viewport
when the menu itself exceeds the available space.

### Trees

Pass row depths in preorder to `TreeRows::new`. Rows start expanded.
`visible` returns indices into the original data, so filtering out collapsed
descendants keeps row identities intact. `toggle` preserves the expansion
state of descendants when a parent is collapsed. `expanded` returns `None`
for leaves and invalid indices.

### Single-line inputs and text measurement

Supply a `TextMeasurer` that matches your renderer for accurate caret placement.
`MonospaceMeasurer` assigns a fixed advance to each Rust `char`, which makes it
useful for tests and approximate layout. `LineMetrics::boundaries` has one
entry per UTF-8 byte plus the final end position. Bytes inside a multibyte
character share its starting x-coordinate.

Pass the measured run, caret byte offset, and input width to
`SingleLineLayout::new`. Draw the full run at `text_x`, draw the caret at
`caret_x`, and clip both to the input field. The application owns the text and
updates the caret byte offset.

## Runnable example

Run the file picker example from the editor workspace or the standalone crate
checkout. It prints visible tree rows, input geometry, and a menu hit result.

```sh
cargo run -p mobius-ui --example file_picker
```

### Picker panels

Pass the viewport as `[x, y, width, height]`, a preferred width, and the
number of results to `PickerLayout::new`. Use `bounds` for the panel rectangle,
`first_row_y` and `ITEM_HEIGHT` for drawing, and `visible_rows` to limit the
result slice. `row_at` returns a zero-based visible row index in the viewport's
coordinate space.

### Split panes

Use `SplitLayout::from_extents` with the pane container's bounds, the
split axis, and the primary-axis extents of both panes and the divider.
It returns rectangles in the container's coordinate space. The application
budgets the two pane extents and persists the selected size or fraction.
Expand the divider hit target with `divider_hit_bounds` and pass pointer
positions to `SplitAxis::drag_fraction` with your allowed fraction range.

### Anchored popups

Call `anchored_popup::below_or_above` with the anchor, popup size, viewport
rectangle, and the clearance below the anchor. The result uses
`[x, y, width, height]` in the same coordinate space as the viewport.
The popup flips above when it would cross the bottom edge, and its x-coordinate
is adjusted to fit. Clip oversized content in the application.

### Variable-height lists

Build a `VariableListLayout` from positive, finite logical-pixel heights.
Rebuild it when the rows or their heights change. Keep the scroll position
in the application and apply `clamp_scroll` after scrolling.

```rust
use mobius_ui::variable_list::VariableListLayout;

let list = VariableListLayout::new([18.0, 28.0, 42.0]);
assert_eq!(list.visible(12.0, 34.0), 0..2);
assert_eq!(list.row_at(12.0, 34.0, 6.0), Some(1));
```

Use `row_span` to draw each visible row at its content y-coordinate minus
the scroll offset. The viewport includes partially visible rows and
excludes hits on its bottom edge.

### Scroll views

Use `ScrollViewLayout` when content has a logical-pixel size and can scroll on
either axis. The caller owns the current `[x, y]` offset. `scroll_by` clamps
wheel or keyboard deltas, `ensure_visible` reveals a content-space rectangle,
and `visible_content` gives the content rectangle to draw. Horizontal and
vertical scrollbar methods return overlay track/thumb rectangles and map thumb
dragging back to content offsets. See [the scroll view design](docs/scroll-view.md)
for coordinate conventions and policy boundaries.

### Tab strips

Pass measured preferred widths to `TabStripLayout`. Tabs keep those widths and
overflow horizontally; `scroll_by` clamps movement and `reveal` exposes an
active tab. The layout reports partially visible tabs, full tab rectangles,
close-button hits, and drag-and-drop insertion slots. The application owns tab
identifiers, labels, reorder policy, and drawing. See [the tab strip
design](docs/tabs.md) for coordinate and overflow rules.

## License

This crate is distributed under the [MIT License](LICENSE).
