//! The market: reading it, and installing from it.
//!
//! The market is a file that may be on the disk or behind an address. These
//! checks use a small server of their own — the way the check of the download
//! does — so that the way the market is really read is the way that is
//! checked.

use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Duration;

use mobius_extensions::{load_registry, load_registry_from_file, load_registry_from_url};

/// A folder of its own, for one check.
fn scratch_dir(name: &str) -> PathBuf {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/test-scratch")
        .join(name);
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).expect("the scratch directory can be created");
    directory
}

/// A server that answers one request and stops.
fn serve_once(body: Vec<u8>, status: &str) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("the server binds");
    let address = listener.local_addr().expect("the server has an address");
    let status = status.to_owned();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("a request comes");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("the request is read in time");
        let mut reader = BufReader::new(&mut stream);
        loop {
            let mut line = String::new();
            assert_ne!(reader.read_line(&mut line).expect("a line comes"), 0);
            if line == "\r\n" {
                break;
            }
        }
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .expect("the answer is written");
        stream.write_all(&body).expect("the body is written");
    });
    (format!("http://{address}/package.zip"), handle)
}

/// A package with one extension in it.
fn a_package(name: &str) -> Vec<u8> {
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    archive
        .start_file("extension.json", zip::write::SimpleFileOptions::default())
        .expect("the manifest starts");
    std::io::Write::write_all(
        &mut archive,
        format!(
            r#"{{ "name": "{name}", "version": "1.0.0", "engines": {{ "codeweaver": ">=0.10.0" }}, "main": "./main.js" }}"#
        )
        .as_bytes(),
    )
    .expect("the manifest is written");
    archive
        .start_file("main.js", zip::write::SimpleFileOptions::default())
        .expect("the program starts");
    std::io::Write::write_all(&mut archive, b"export function activate() {}\n")
        .expect("the program is written");
    archive
        .finish()
        .expect("the package is finished")
        .into_inner()
}

/// The index of a market, as it is written in a file.
fn an_index(entries: &str) -> String {
    format!(r#"{{ "extensions": [{entries}] }}"#)
}

/// Writes an index into a file and says where it is.
fn an_index_file(name: &str, entries: &str) -> PathBuf {
    let folder = scratch_dir(name);
    let path = folder.join("index.json");
    fs::write(&path, an_index(entries)).expect("the index is written");
    path
}

#[test]
fn a_market_in_a_file_is_read() {
    let path = an_index_file(
        "registry-index-file",
        r#"
        {
            "id": "codeweaver.rust-tools",
            "publisher": "codeweaver",
            "name": "rust-tools",
            "version": "1.2.0",
            "displayName": "Rust Tools",
            "description": "A few commands for Rust projects",
            "downloadUrl": "https://example.org/rust-tools-1.2.0.zip",
            "publisherDisplayName": "CodeWeaver",
            "categories": ["programming", "rust"]
        }
        "#,
    );

    let index = load_registry_from_file(&path).expect("the market is read");
    assert!(index.errors.is_empty(), "got {:?}", index.errors);
    assert_eq!(index.entries.len(), 1);
    let entry = &index.entries[0];
    assert_eq!(entry.id, "codeweaver.rust-tools");
    assert_eq!(entry.publisher.as_deref(), Some("codeweaver"));
    assert_eq!(entry.name, "rust-tools");
    assert_eq!(entry.version, "1.2.0");
    assert_eq!(entry.display_name.as_deref(), Some("Rust Tools"));
    assert_eq!(
        entry.description.as_deref(),
        Some("A few commands for Rust projects")
    );
    assert_eq!(
        entry.download_url,
        "https://example.org/rust-tools-1.2.0.zip"
    );
    assert_eq!(entry.publisher_display_name.as_deref(), Some("CodeWeaver"));
    assert_eq!(entry.categories, ["programming", "rust"]);
}

#[test]
fn the_name_of_the_extension_is_taken_from_the_id_when_the_market_does_not_say() {
    let path = an_index_file(
        "registry-index-defaults",
        r#"{ "id": "codeweaver.rust-tools", "version": "1.0.0", "downloadUrl": "https://example.org/a.zip" }"#,
    );

    let index = load_registry_from_file(&path).expect("the market is read");
    assert!(index.errors.is_empty(), "got {:?}", index.errors);
    let entry = &index.entries[0];
    assert_eq!(entry.name, "rust-tools");
    assert_eq!(entry.publisher, None);
    assert_eq!(entry.display_name, None);
    assert_eq!(entry.categories.len(), 0);
}

#[test]
fn a_market_behind_an_address_is_read() {
    let body = an_index(
        r#"{ "id": "codeweaver.one", "version": "1.0.0", "downloadUrl": "https://example.org/one.zip" }"#,
    );
    let (url, server) = serve_once(body.into_bytes(), "200 OK");

    let index = load_registry_from_url(&url).expect("the market is read");
    server.join().expect("the server stops");
    assert!(index.errors.is_empty(), "got {:?}", index.errors);
    assert_eq!(index.entries.len(), 1);
    assert_eq!(index.entries[0].id, "codeweaver.one");
    assert_eq!(index.entries[0].version, "1.0.0");
}

#[test]
fn a_market_that_cannot_be_read_says_so() {
    let folder = scratch_dir("registry-index-broken");
    let path = folder.join("index.json");
    fs::write(&path, "{ not json").expect("the file is written");

    let index = load_registry_from_file(&path).expect("the market is read");
    assert!(index.entries.is_empty());
    assert_eq!(index.errors.len(), 1);
    assert!(
        index.errors[0].contains("读不出来"),
        "got {:?}",
        index.errors
    );
}

#[test]
fn a_market_that_is_not_a_market_says_so() {
    let folder = scratch_dir("registry-index-not-a-market");
    let path = folder.join("index.json");
    fs::write(&path, "[]").expect("the file is written");

    let index = load_registry_from_file(&path).expect("the market is read");
    assert!(index.entries.is_empty());
    assert_eq!(index.errors.len(), 1);
    assert!(
        index.errors[0].contains("要是一个对象"),
        "got {:?}",
        index.errors
    );
}

#[test]
fn a_bad_entry_is_skipped_and_the_rest_of_the_market_is_still_there() {
    let path = an_index_file(
        "registry-index-bad-entries",
        r#"
        { "id": "good.one", "version": "1.0.0", "downloadUrl": "https://example.org/a.zip" },
        { "version": "1.0.0", "downloadUrl": "https://example.org/b.zip" },
        { "id": "bad.version", "version": "1.0", "downloadUrl": "https://example.org/c.zip" },
        { "id": "bad.url", "version": "1.0.0", "downloadUrl": "ftp://example.org/d.zip" },
        { "id": "good.two", "version": "2.0.0", "downloadUrl": "https://example.org/e.zip" }
        "#,
    );

    let index = load_registry_from_file(&path).expect("the market is read");
    // The good ones are there.
    assert_eq!(index.entries.len(), 2);
    assert_eq!(index.entries[0].id, "good.one");
    assert_eq!(index.entries[1].id, "good.two");
    // The bad ones are named, one line each.
    assert_eq!(index.errors.len(), 3, "got {:?}", index.errors);
    assert!(
        index.errors[0].contains("没有 id"),
        "got {:?}",
        index.errors
    );
    assert!(
        index.errors[1].contains("version 不对"),
        "got {:?}",
        index.errors
    );
    assert!(
        index.errors[2].contains("不是 HTTP 或 HTTPS"),
        "got {:?}",
        index.errors
    );
}

#[test]
fn the_first_entry_of_an_id_is_the_one_that_counts() {
    let path = an_index_file(
        "registry-index-twice",
        r#"
        { "id": "twice.one", "version": "1.0.0", "downloadUrl": "https://example.org/a.zip", "displayName": "First" },
        { "id": "twice.one", "version": "2.0.0", "downloadUrl": "https://example.org/b.zip", "displayName": "Second" }
        "#,
    );

    let index = load_registry_from_file(&path).expect("the market is read");
    assert_eq!(index.entries.len(), 1);
    assert_eq!(index.entries[0].version, "1.0.0");
    assert_eq!(index.entries[0].display_name.as_deref(), Some("First"));
    assert_eq!(index.errors.len(), 1, "got {:?}", index.errors);
    assert!(
        index.errors[0].contains("写了两遍"),
        "got {:?}",
        index.errors
    );
}

#[test]
fn an_extension_of_a_market_is_installed_and_the_market_is_written_down() {
    let (url, server) = serve_once(a_package("market-tool"), "200 OK");
    let path = an_index_file(
        "registry-install-index",
        &format!(r#"{{ "id": "market-tool", "version": "1.0.0", "downloadUrl": "{url}" }}"#),
    );
    let folder = scratch_dir("registry-install-target");
    let store = scratch_dir("registry-install-store").join("extensions.json");

    let installed = mobius_extensions::install_from_registry(
        path.to_str().expect("the path is text"),
        "market-tool",
        &folder,
        &[],
        &store,
    )
    .expect("the extension is installed");
    server.join().expect("the server stops");

    assert_eq!(installed.manifest.id(), "market-tool");
    assert!(installed.folder.join("extension.json").is_file());
    assert!(installed.folder.join("main.js").is_file());

    // The market it came from is written down.
    let loaded = mobius_extensions::read_store(&store);
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    assert_eq!(
        loaded.store.source_of("market-tool"),
        Some(path.to_str().expect("the path is text"))
    );
    assert_eq!(
        loaded.store.markets(),
        vec![path.to_str().expect("the path is text")]
    );
}

#[test]
fn an_extension_that_is_not_in_the_market_is_not_installed() {
    let path = an_index_file(
        "registry-install-missing",
        r#"{ "id": "other.tool", "version": "1.0.0", "downloadUrl": "https://example.org/a.zip" }"#,
    );
    let folder = scratch_dir("registry-install-missing-target");
    let store = scratch_dir("registry-install-missing-store").join("extensions.json");

    let said = mobius_extensions::install_from_registry(
        path.to_str().expect("the path is text"),
        "market-tool",
        &folder,
        &[],
        &store,
    )
    .expect_err("the market does not have it");
    assert!(said.contains("里没有扩展 market-tool"), "got {said}");
    assert!(!folder.join("market-tool").exists(), "nothing was written");
}

#[test]
fn a_download_that_fails_leaves_nothing_behind() {
    let (url, server) = serve_once(Vec::new(), "404 Not Found");
    let path = an_index_file(
        "registry-install-failing",
        &format!(r#"{{ "id": "market-tool", "version": "1.0.0", "downloadUrl": "{url}" }}"#),
    );
    let folder = scratch_dir("registry-install-failing-target");
    let store = scratch_dir("registry-install-failing-store").join("extensions.json");

    let said = mobius_extensions::install_from_registry(
        path.to_str().expect("the path is text"),
        "market-tool",
        &folder,
        &[],
        &store,
    )
    .expect_err("the download fails");
    server.join().expect("the server stops");

    // The reason says what happened, in the words a person reads.
    assert!(said.contains("装扩展 market-tool 失败"), "got {said}");
    assert!(said.contains("HTTP 404"), "got {said}");
    // Nothing is installed, and nothing is written down.
    assert!(
        !folder.join("market-tool").exists(),
        "nothing was installed"
    );
    let loaded = mobius_extensions::read_store(&store);
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    assert_eq!(loaded.store.source_of("market-tool"), None);
    assert!(loaded.store.markets().is_empty());
}

#[test]
fn a_market_is_read_from_a_file_or_from_an_address() {
    let path = an_index_file(
        "registry-source-file",
        r#"{ "id": "one.tool", "version": "1.0.0", "downloadUrl": "https://example.org/a.zip" }"#,
    );
    let index =
        load_registry(path.to_str().expect("the path is text")).expect("the market is read");
    assert_eq!(index.entries.len(), 1);
    assert_eq!(index.entries[0].id, "one.tool");

    let body = an_index(
        r#"{ "id": "two.tool", "version": "1.0.0", "downloadUrl": "https://example.org/b.zip" }"#,
    );
    let (url, server) = serve_once(body.into_bytes(), "200 OK");
    let index = load_registry(&url).expect("the market is read");
    server.join().expect("the server stops");
    assert_eq!(index.entries.len(), 1);
    assert_eq!(index.entries[0].id, "two.tool");
}

#[test]
fn a_market_that_is_not_there_says_so() {
    let said = load_registry("C:/nowhere/at/all/index.json").expect_err("it is not there");
    assert!(said.contains("读不出来"), "got {said}");
}

#[test]
fn the_store_says_which_market_each_extension_came_from() {
    let path = scratch_dir("registry-store").join("extensions.json");
    let mut store = mobius_extensions::Store::default();
    store.record_source("one.tool", "https://example.org/index.json");
    store.record_source("two.tool", "C:/markets/local.json");
    store.record_source("three.tool", "https://example.org/index.json");

    mobius_extensions::write_store(&path, &store).expect("the file is written");
    let loaded = mobius_extensions::read_store(&path);
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    assert_eq!(
        loaded.store.source_of("one.tool"),
        Some("https://example.org/index.json")
    );
    assert_eq!(
        loaded.store.source_of("two.tool"),
        Some("C:/markets/local.json")
    );
    // An extension that is not named came from somewhere else.
    assert_eq!(loaded.store.source_of("four.tool"), None);
    // The same market twice is said once.
    assert_eq!(
        loaded.store.markets(),
        vec!["C:/markets/local.json", "https://example.org/index.json"]
    );
}

#[test]
fn a_store_that_was_written_before_the_sources_were_kept_is_still_read() {
    let path = scratch_dir("registry-store-old").join("extensions.json");
    fs::write(&path, r#"{ "disabled": ["one.tool"] }"#).expect("the file is written");

    let loaded = mobius_extensions::read_store(&path);
    assert!(loaded.errors.is_empty(), "got {:?}", loaded.errors);
    assert!(loaded.store.is_disabled("one.tool"));
    assert!(loaded.store.sources.is_empty());
    assert!(loaded.store.markets().is_empty());
}

#[test]
fn a_store_that_says_something_that_is_not_a_source_is_named() {
    let path = scratch_dir("registry-store-broken").join("extensions.json");
    fs::write(&path, r#"{ "sources": { "one.tool": 3 } }"#).expect("the file is written");

    let loaded = mobius_extensions::read_store(&path);
    assert_eq!(loaded.errors.len(), 1, "got {:?}", loaded.errors);
    assert!(
        loaded.errors[0].contains("one.tool"),
        "got {:?}",
        loaded.errors
    );
}
