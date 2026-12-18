//! A plain-text report of the text model measurements.
//!
//! Criterion produces statistical comparisons, but the stage 0 exit criteria
//! are read by a human looking for a number next to a target. This example
//! prints the measurements and leaves the verdict to `perf/budgets.toml` and
//! `tools/perf-gate.ps1`: the budget lives in one file, not in the program.
//!
//! ```powershell
//! cargo run -p mobius-text --example text_report --release
//! ```

use std::time::Instant;

use mobius_text::{Buffer, TextEdit, TextOffset, Transaction};

/// Builds a source file of roughly `megabytes` size.
fn source_file(megabytes: usize) -> String {
    let line = "fn main() {\n    println!(\"CodeWeaver\");\n}\n";
    let target = megabytes * 1024 * 1024;
    let mut text = String::with_capacity(target + line.len());
    while text.len() < target {
        text.push_str(line);
    }
    text
}

fn main() {
    println!("{:<18} {:>12}", "case", "measured");
    println!("{}", "-".repeat(32));

    for megabytes in [10usize, 100] {
        let text = source_file(megabytes);

        let start = Instant::now();
        let mut buffer = Buffer::new(text);
        let open = start.elapsed();

        // One keystroke in the middle of the document, including the undo
        // that puts the document back into its original state.
        let middle = buffer.len().0 / 2;
        let start = Instant::now();
        for _ in 0..100 {
            let version = buffer.version();
            let edit = TextEdit::new(TextOffset(middle)..TextOffset(middle), "x");
            let applied = buffer
                .apply(Transaction::new(version, vec![edit]))
                .expect("edit applies");
            buffer.replay(applied.inverse).expect("undo applies");
        }
        let per_edit = start.elapsed() / 100;

        println!(
            "{:<18} {:>12}",
            format!("{megabytes}mb/open"),
            format!("{:.1} ms", open.as_secs_f64() * 1000.0),
        );
        println!(
            "{:<18} {:>12}",
            format!("{megabytes}mb/edit"),
            format!("{:.3} ms", per_edit.as_secs_f64() * 1000.0),
        );
    }
}
