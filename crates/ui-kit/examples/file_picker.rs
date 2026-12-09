use mobius_ui_kit::list::ListViewport;
use mobius_ui_kit::popup_menu::PopupMenuLayout;
use mobius_ui_kit::single_line::SingleLineLayout;
use mobius_ui_kit::tree::TreeRows;
use mobius_ui_kit::{MonospaceMeasurer, TextMeasurer};

fn main() {
    let labels = ["src", "main.rs", "lib.rs", "README.md"];
    let mut tree = TreeRows::new([0, 1, 1, 0]);
    tree.toggle(0);

    let visible = tree.visible();
    let list = ListViewport::new(visible.len(), 48.0, 24.0);
    for &row in &visible[list.visible(0)] {
        println!("Visible file picker row: {}", labels[row]);
    }

    let query = "README.md";
    let metrics = MonospaceMeasurer::new(8.0).measure(query, 14.0);
    let input = SingleLineLayout::new(&metrics, query.len(), 56.0);
    println!("Query origin: {}, caret: {}", input.text_x, input.caret_x);

    let actions = ["Open", "Copy path"];
    let menu = PopupMenuLayout::new([300.0, 180.0], [320.0, 200.0], 120.0, actions.len());
    let [x, y, width, height] = menu.row_bounds(0);
    let point = [x + width / 2.0, y + height / 2.0];
    if let Some(row) = menu.row_at(point) {
        println!("Menu action at {point:?}: {}", actions[row]);
    }
}
