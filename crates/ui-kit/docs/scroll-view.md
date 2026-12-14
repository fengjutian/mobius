# Scroll view geometry

`scroll_view` provides renderer-independent geometry for a two-dimensional
scrollable area. It does not own input events, animation, drawing, or content.
The application stores the current `[x, y]` content offset and passes pointer
and wheel input to the helpers in this module.

## Coordinate spaces

- `viewport` is `[x, y, width, height]` in the parent's logical-pixel space.
- `content_size` is `[width, height]` in content logical pixels.
- `offset` is `[x, y]` from the content origin. It is always clamped to
  `0..=content_size - viewport_size` on each axis.
- `visible_content` returns a rectangle in content coordinates. Drawing code
  translates content by `viewport_origin - offset` and clips to `viewport`.
- Rectangles passed to `ensure_visible` are also in content coordinates.

The scrollbars are overlays: their tracks lie inside the viewport and do not
reduce its size. Callers that want reserved scrollbar gutters should pass the
remaining content rectangle as the viewport.

## Responsibilities

`ScrollViewLayout` calculates:

- maximum and clamped offsets;
- offsets after a pixel delta;
- the visible content rectangle;
- the smallest offset that reveals a content rectangle;
- horizontal and vertical scrollbar track/thumb geometry.

`ScrollbarLayout` maps a dragged thumb position back to a content offset. The
caller records the distance between the pointer and the thumb's leading edge
when dragging starts and passes it as `grab_offset` during the drag. This keeps
the thumb from jumping under the pointer.

The module deliberately does not decide wheel multipliers, axis swapping,
kinetic scrolling, overscroll, focus, pointer capture, or scrollbar styling.
Those policies depend on the window system and application.

## Invariants and edge cases

- Viewport and content dimensions must be finite and non-negative.
- Scrollbar thickness and minimum thumb length must be finite and positive.
- A scrollbar is absent when all content on its axis fits in the viewport, or
  when the track has no positive extent.
- Oversized reveal rectangles align their leading edge with the viewport;
  smaller rectangles move only enough to become fully visible.
- All returned offsets remain finite and clamped, including empty viewports and
  empty content.

## Example

```rust
use mobius_ui::scroll_view::ScrollViewLayout;

let view = ScrollViewLayout::new([10.0, 20.0, 300.0, 200.0], [900.0, 700.0]);
let offset = view.scroll_by([0.0, 0.0], [0.0, 120.0]);
assert_eq!(view.visible_content(offset), [0.0, 120.0, 300.0, 200.0]);

let vertical = view.vertical_scrollbar(offset, 10.0, 24.0).unwrap();
let dragged = vertical.offset_at(vertical.thumb[1] + 30.0, 0.0);
assert!(dragged > offset[1]);
```

