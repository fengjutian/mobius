//! Run with `cargo run -p mobius-ui --example list_viewport`.

use mobius_ui::list::ListViewport;
use mobius_ui::tree::TreeRows;

fn main() {
    let mut tree = TreeRows::new([0, 1, 2, 1]);
    tree.toggle(1);
    let tree_list = ListViewport::new(tree.visible().len(), 48.0, 24.0);
    println!(
        "Visible tree rows: {:?}",
        &tree.visible()[tree_list.visible(0)]
    );

    let height = 240.0;
    let list = ListViewport::new(1000, height, 24.0);
    let first = list.reveal(0, 499);
    println!("Visible rows: {:?}", list.visible(first));
    if let Some(scrollbar) = list.scrollbar(first, height) {
        println!(
            "Scrollbar thumb: top={:.1}, height={:.1}",
            scrollbar.thumb_top, scrollbar.thumb_height
        );
        println!(
            "First row after dragging to the bottom: {}",
            scrollbar.first_at(height)
        );
    }
}
