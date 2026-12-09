# mobius-ui-kit

Renderer-independent UI layout helpers with zero Cargo dependencies.

| Module | Use |
| --- | --- |
| `popup_menu` | Position an anchored menu and map pointer coordinates to rows |
| `list` | Compute visible rows, scrolling, and scrollbar geometry |
| `tree` | Track expanded and visible rows from preorder depths |
| `measure` | Supply text measurements and UTF-8 byte boundaries |
| `single_line` | Compute horizontal scrolling and caret geometry for an input |

```rust
use mobius_ui_kit::list::ListViewport;

let viewport = ListViewport::new(100, 200.0, 20.0);
assert_eq!(viewport.visible(viewport.scroll(0, 5)), 5..15);
```

Run the file picker example from the editor workspace or the standalone crate
checkout. It prints visible tree rows, input geometry, and a menu hit result.

```sh
cargo run -p mobius-ui-kit --example file_picker
```

Before enabling registry publication, add the approved license and its file to
the package metadata and include list, set the public repository URL, and verify
the package name. Run `cargo test`, `cargo package --list`, and
`cargo publish --dry-run` from the standalone crate checkout before uploading.
The editor's text engine and document layout are maintained separately.
