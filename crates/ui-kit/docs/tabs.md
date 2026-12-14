# Tab strip geometry

`tabs` lays out a horizontal strip of tabs without knowing their labels,
business identifiers, drawing style, or input source. The application measures
each complete tab—including its icon, title, dirty marker, padding, and close
button—and supplies those preferred widths to `TabStripLayout`.

## Coordinate spaces and overflow

- `bounds` is `[x, y, width, height]` in the parent's logical-pixel space.
- `scroll` is a logical-pixel offset into the strip's content.
- Tab widths are positive, finite logical pixels and are not compressed.
- When their sum exceeds the strip width, tabs overflow horizontally. The
  layout clamps `scroll` to `0..=content_width - strip_width`.
- `tab_bounds` returns the full tab rectangle in parent coordinates. It may
  extend outside the strip; painting code clips it to `bounds`.
- `visible` includes partially visible tabs and uses a half-open index range.

Keeping preferred widths intact makes label truncation and minimum tab widths a
caller policy. A caller that wants equal or compressed tabs can calculate those
widths before constructing the layout.

## Interaction

The layout provides:

- `scroll_by` for wheel, keyboard, or button-driven horizontal scrolling;
- `reveal` for the smallest scroll change that fully exposes a tab, normally
  called when the active tab changes;
- `tab_at` for pointer hit testing inside the clipped strip;
- `close_bounds` and `close_at` for a trailing close button;
- `insertion_index` for tab drag-and-drop, using each tab's midpoint.

The application decides whether a tab is closable. It should call `close_at`
only for tabs whose close button is actually drawn. The application also owns
pointer capture, drag thresholds, reordering, pinned-tab policy, and animation.

## Edge cases

- An empty strip has no visible tabs, hits, or insertion ambiguity; its
  insertion index is zero.
- A strip with zero width can retain content but shows no tabs.
- A tab wider than the viewport is revealed by aligning its leading edge.
- Close-button size and trailing padding must be finite and non-negative. The
  returned button is reduced as needed so it remains inside the tab.
- Hit testing uses half-open right and bottom edges so adjacent tabs never both
  own a boundary point.

## Example

```rust
use mobius_ui::tabs::TabStripLayout;

let strip = TabStripLayout::new([10.0, 20.0, 240.0, 32.0], [90.0, 120.0, 80.0], 0.0);
let scroll = strip.reveal(0.0, 2);
let strip = strip.with_scroll(scroll);

assert_eq!(strip.tab_at([30.0, 30.0]), Some(0));
assert!(strip.tab_bounds(2).unwrap()[0] < 250.0);
assert_eq!(strip.insertion_index(250.0), 3);
```

