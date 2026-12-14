# Button geometry and interaction state

`button` provides renderer-independent layout and hit testing for text,
icon-only, and icon-plus-text buttons. It does not own a label, icon, colors,
pointer capture, keyboard events, or command callbacks.

## Inputs and coordinate spaces

- `bounds` is `[x, y, width, height]` in the parent's logical-pixel space.
- `label_size` and optional `icon_size` are measured `[width, height]` values.
- `padding` is `[horizontal, vertical]`; it affects the ideal size but does not
  enlarge fixed bounds.
- `gap` is inserted only when both icon and label have non-zero width.
- `ButtonAlignment` places the combined content at the start, center, or end
  of the available horizontal space after padding.

`ButtonLayout::ideal_size` can be used when the caller wants content-sized
buttons. `ButtonLayout::new` instead accepts final bounds and centers content
vertically. When content is wider than the available inner width, its
rectangles keep their measured size and painting code clips them to the button.
This avoids silently changing text or icon geometry.

## Hit testing

`hit` uses half-open right and bottom edges. An optional `[x, y]` hit slop
expands the interactive region without changing the painted bounds. This is
useful for small icon buttons. Hit slop must be finite and non-negative.

Disabled buttons are geometry like any other button; the caller should resolve
their interaction with `ButtonInteraction`, whose `visual_state` returns
`Disabled` before every other state.

## Interaction state

`ButtonInteraction` contains four independent facts supplied by the caller:

- `enabled` — whether the command may run;
- `focused` — whether keyboard focus is on the button;
- `hovered` — whether the pointer is over its hit region;
- `pressed` — whether an activation pointer/key is held.

`visual_state` resolves them with this priority:

```text
Disabled > Pressed > Hovered > Focused > Idle
```

Focus remains available as a separate field, so a renderer may draw a focus
ring while using a hovered or pressed background. A click/activation occurs
only when the platform's input policy says so; this module deliberately does
not infer one from a single frame of state.

## Example

```rust
use mobius_ui::button::{ButtonAlignment, ButtonLayout};

let button = ButtonLayout::new(
    [10.0, 20.0, 120.0, 32.0],
    [52.0, 16.0],
    Some([16.0, 16.0]),
    [12.0, 8.0],
    6.0,
    ButtonAlignment::Center,
);

assert_eq!(button.icon_bounds(), Some([33.0, 28.0, 16.0, 16.0]));
assert_eq!(button.label_bounds(), [55.0, 28.0, 52.0, 16.0]);
assert!(button.hit([8.0, 30.0], [2.0, 2.0]));
```

