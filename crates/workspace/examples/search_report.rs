//! Measures cold indexing, a warm reconciliation, and a known-file refresh.
//! Run with a representative project and a searchable file relative to it.

use std::{env, path::PathBuf, time::Instant};

use mobius_workspace::search::{SearchIndex, SearchOptions};

fn main() {
    let mut args = env::args_os().skip(1);
    let root = PathBuf::from(args.next().expect("project directory"))
        .canonicalize()
        .expect("the project directory exists");
    let relative = PathBuf::from(args.next().expect("file relative to the project"));
    let needle = args
        .next()
        .expect("search text")
        .into_string()
        .expect("UTF-8 search text");
    let file = root.join(relative);

    let started = Instant::now();
    let mut index = SearchIndex::build(&root);
    println!("cold index: {:?}, {} files", started.elapsed(), index.len());

    let started = Instant::now();
    let changes = index.refresh();
    println!("warm reconciliation: {:?}, {changes:?}", started.elapsed());

    let started = Instant::now();
    assert!(index.refresh_modified(&[file]), "choose an indexed file");
    println!("known-file refresh: {:?}", started.elapsed());

    let started = Instant::now();
    let results = index.search(&needle, SearchOptions::default());
    println!(
        "search: {:?}, {} hits, truncated: {}",
        started.elapsed(),
        results.hits.len(),
        results.truncated
    );
}
