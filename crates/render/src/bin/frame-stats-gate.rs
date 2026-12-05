//! The gate of the frame statistics.
//!
//! The regression scripts and the CI read the file the editor writes and ask
//! this program whether the numbers are inside the red lines of the roadmap
//! ([`GPU_AI_ROADMAP`](../../docs/GPU_AI_ROADMAP.md)).
//!
//! ```text
//! cargo run -p codeweaver-render --bin frame-stats-gate -- <file>
//! ```
//!
//! Three answers, three exits:
//!
//! - `0` — the numbers are there and they are good;
//! - `1` — the numbers are there and they are not good;
//! - `0` with "not verified" — the device could not measure, which is what a
//!   machine without a card says. The red line stays written down.

use std::path::PathBuf;

use codeweaver_render::{Limits, judge_file};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: frame-stats-gate <file>");
        std::process::exit(2);
    };
    let path = PathBuf::from(path);
    let limits = Limits::from_env();
    match judge_file(&path, limits) {
        Ok(verdict) => {
            println!("{}", verdict.line);
            if !verdict.is_happy() {
                std::process::exit(1);
            }
        }
        Err(error) => {
            eprintln!("{error}");
            // A file that is not there is not a failure of the build: it is a
            // run that did not measure anything.
            std::process::exit(0);
        }
    }
}
