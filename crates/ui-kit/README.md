# mobius-ui

Renderer-independent UI layout helpers with zero Cargo dependencies.

The crate provides layout geometry and small state models. The application
supplies drawing, input events, styling, and font shaping.

## Installation

```sh
cargo add mobius-ui
```

This release requires Rust 1.96. Coordinates and dimensions are in logical
pixels. Convert pointer coordinates to the same local coordinate space as the
layout before hit testing.

## Components

| Module | Use |
| --- | --- |
| `popup_menu` | Position an anchored menu and map pointer coordinates to rows |
| `list` | Compute visible rows, scrolling, and scrollbar geometry |
| `tree` | Track expanded and visible rows from preorder depths |
| `measure` | Supply text measurements and UTF-8 byte boundaries |
| `single_line` | Compute horizontal scrolling and caret geometry for an input |

### Fixed-height lists

Store the first visible row in the application. Use `visible` to choose which
rows to draw, `scroll` for wheel or keyboard movement, and `reveal` to bring a
selected row into view. Pass a finite, positive row height. The visible range
uses zero-based, half-open indices.

```rust
use mobius_ui::list::ListViewport;

let viewport = ListViewport::new(100, 200.0, 20.0);
assert_eq!(viewport.visible(viewport.scroll(0, 5)), 5..15);
```

Use `scrollbar` to obtain the thumb geometry when the list can scroll.
`Scrollbar::first_at` converts a dragged thumb position, relative to the
track's top, back into the first row.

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

## Candidates for future components

These are proposed APIs for future releases.

| Priority | Candidate | Scope |
| --- | --- | --- |
| 1 | Picker panel layout | Center a panel with a header and fixed-height rows. Reuse the geometry for drawing and hit testing in command, task, and terminal profile pickers. |
| 2 | Split-pane geometry | Compute pane bounds, divider hit areas, and clamped drag positions from minimum pane sizes. |
| 3 | Variable-height list viewport | Map pixel scroll offsets to visible rows and hit indices for search results, settings, or wrapped entries. |
| 4 | Anchored popup placement | Place tooltips or completion panels around an anchor and choose a side based on available viewport space. |

## License

This crate is distributed under the [MIT License](LICENSE).
