//! The market: a list of extensions that may be installed.
//!
//! A market is **one file** that says what may be installed. The file is
//! JSON, and it looks like this:
//!
//! ```json
//!
//! { "extensions": [
//!   {
//!     "id": "codeweaver.rust-tools",
//!     "publisher": "codeweaver",
//!     "name": "rust-tools",
//!     "version": "1.2.0",
//!     "displayName": "Rust Tools",
//!     "description": "A few commands for Rust projects",
//!     "downloadUrl": "https://example.org/rust-tools-1.2.0.zip",
//!     "publisherDisplayName": "CodeWeaver",
//!     "categories": ["programming"]
//!   }
//! ] }
//! ```
//!
//! The market may sit in a **file** on the disk or behind an **HTTP(S) URL**:
//! both are read the same way, and the two are told apart by the shape of the
//! source.
//!
//! Two rules matter more than the rest, and both are about a market that is
//! **not written by the person who uses the editor**:
//!
//! * **One bad entry does not spoil the market.** An entry that is missing
//!   what it needs is skipped, and the reason is said. The rest of the
//!   market is still there to be installed.
//! * **The first entry of an id is the one that counts.** A market that says
//!   the same extension twice is a market that is not sure; the first one is
//!   used and the second one is named, so that the person who wrote it can
//!   see what happened.

use std::path::Path;
use std::time::Duration;

use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient as _, HttpRequestExt as _, RedirectPolicy, Request, Url};

use crate::Installed;
use crate::compat::Version;
use crate::download::install_from_url;
use crate::install::{check_the_id, is_in};
use crate::package;
use crate::store;

/// How much of an index is read at most.
///
/// An index is a list of names, not a program: eight megabytes is already far
/// more than a market needs, and the limit keeps a wrong address from
/// filling the memory of the editor.
const MAX_INDEX_BYTES: usize = 8 * 1024 * 1024;

/// One extension a market knows about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The id of the extension: `publisher.name`.
    pub id: String,
    /// Who wrote it, when the market says.
    pub publisher: Option<String>,
    /// The name inside the publisher: `rust-tools`.
    pub name: String,
    /// The version, as `major.minor.patch`.
    pub version: String,
    /// The name the person reads: `Rust Tools`.
    pub display_name: Option<String>,
    /// What it is for, when the market says.
    pub description: Option<String>,
    /// Where the package is.
    pub download_url: String,
    /// The name the person reads for the writer.
    pub publisher_display_name: Option<String>,
    /// The shelves the extension is on.
    pub categories: Vec<String>,
}

/// The extensions a market knows about, and what was wrong with the ones it
/// does not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    /// The entries that could be read.
    pub entries: Vec<Entry>,
    /// What could not be read, one line per mistake.
    pub errors: Vec<String>,
}

impl Index {
    /// The entry of that id, when the market has one.
    pub fn find(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }
}

/// Reads a market out of the text of a file.
///
/// A market that cannot be read at all is a market with **no entries** and
/// the reason why. A market that can be read but holds a bad entry is a
/// market with the good entries and one line per bad one.
pub fn parse(text: &str) -> Index {
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => {
            return Index {
                entries: Vec::new(),
                errors: vec![format!("市场索引读不出来：{error}")],
            };
        }
    };
    let Some(object) = value.as_object() else {
        return Index {
            entries: Vec::new(),
            errors: vec!["市场索引要是一个对象：{ \"extensions\": [...] }".to_owned()],
        };
    };
    let Some(items) = object
        .get("extensions")
        .and_then(serde_json::Value::as_array)
    else {
        return Index {
            entries: Vec::new(),
            errors: vec!["市场索引的 extensions 不是一个列表".to_owned()],
        };
    };

    let mut index = Index::default();
    let mut seen: Vec<String> = Vec::new();
    for (number, item) in items.iter().enumerate() {
        let at = number + 1;
        let Some(entry) = item.as_object() else {
            index
                .errors
                .push(format!("市场索引的第 {at} 条不是一个对象"));
            continue;
        };

        // The three things that are needed: without them there is nothing to
        // install and nothing to look up.
        let id = text_of(entry, "id");
        let Some(id) = id else {
            index.errors.push(format!("市场索引的第 {at} 条没有 id"));
            continue;
        };
        if let Err(reason) = check_the_id(&id) {
            index
                .errors
                .push(format!("市场索引的第 {at} 条的 id 不能用：{reason}"));
            continue;
        }
        if seen.contains(&id) {
            index
                .errors
                .push(format!("市场索引里的扩展 {id} 写了两遍：用了第一份"));
            continue;
        }

        let version = text_of(entry, "version");
        let Some(version) = version else {
            index
                .errors
                .push(format!("市场索引的第 {at} 条没有 version"));
            continue;
        };
        if let Err(reason) = Version::parse(&version) {
            index
                .errors
                .push(format!("市场索引的第 {at} 条的 version 不对：{reason}"));
            continue;
        }

        let download_url = text_of(entry, "downloadUrl");
        let Some(download_url) = download_url else {
            index
                .errors
                .push(format!("市场索引的第 {at} 条没有 downloadUrl"));
            continue;
        };
        if !is_a_download_url(&download_url) {
            index.errors.push(format!(
                "市场索引的第 {at} 条的 downloadUrl 不是 HTTP 或 HTTPS 的地址：{download_url}"
            ));
            continue;
        }

        // The things that are nice to have: a market that leaves one out is
        // still a market, and the missing one is left empty.
        let publisher = text_of(entry, "publisher");
        let name = text_of(entry, "name").unwrap_or_else(|| the_name_of(&id));
        let display_name = text_of(entry, "displayName");
        let description = text_of(entry, "description");
        let publisher_display_name = text_of(entry, "publisherDisplayName");
        let mut categories = Vec::new();
        match entry.get("categories") {
            None | Some(serde_json::Value::Null) => {}
            Some(serde_json::Value::Array(items)) => {
                for item in items {
                    match item.as_str() {
                        Some(category) if !category.trim().is_empty() => {
                            categories.push(category.to_owned());
                        }
                        _ => index.errors.push(format!(
                            "市场索引的第 {at} 条的 categories 里有一个不是名字"
                        )),
                    }
                }
            }
            Some(_) => index
                .errors
                .push(format!("市场索引的第 {at} 条的 categories 不是一个列表")),
        }

        seen.push(id.clone());
        index.entries.push(Entry {
            id,
            publisher,
            name,
            version,
            display_name,
            description,
            download_url,
            publisher_display_name,
            categories,
        });
    }
    index
}

/// The text of one field, when it is a string that says something.
fn text_of(object: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// The name of the extension inside its publisher, taken from the id.
fn the_name_of(id: &str) -> String {
    match id.split_once('.') {
        Some((_, name)) => name.to_owned(),
        None => id.to_owned(),
    }
}

/// Whether the address is one the editor is willing to download from.
fn is_a_download_url(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https") && url.host_str().is_some()
}

/// The market at `source`.
///
/// The source is a **file path** or an **HTTP(S) URL**: a source that starts
/// with `http://` or `https://` is read over the network, everything else is
/// a file on the disk.
pub fn load(source: &str) -> Result<Index, String> {
    let source = source.trim();
    if source.starts_with("http://") || source.starts_with("https://") {
        return load_from_url(source);
    }
    load_from_file(Path::new(source))
}

/// The market in the file at `path`.
pub fn load_from_file(path: &Path) -> Result<Index, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("{} 读不出来：{error}", path.display()))?;
    Ok(parse(&text))
}

/// The market at the address `url`.
pub fn load_from_url(url: &str) -> Result<Index, String> {
    let url = Url::parse(url).map_err(|error| format!("无效的市场索引地址：{error}"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("市场索引地址必须是 HTTP 或 HTTPS URL".into());
    }
    let request = Request::get(url.as_str())
        .follow_redirects(RedirectPolicy::FollowLimit(5))
        .timeout(Duration::from_secs(60))
        .body(AsyncBody::default())
        .map_err(|error| format!("无法创建市场索引请求：{error}"))?;
    let client = reqwest_client::ReqwestClient::proxy_and_user_agent(None, "CodeWeaver")
        .map_err(|_| "无法初始化市场索引客户端".to_owned())?;
    let bytes = futures::executor::block_on(async {
        let mut response = client.send(request).await.map_err(|_| "市场索引下载失败")?;
        if !response.status().is_success() {
            return Err(format!("市场索引下载失败，HTTP {}", response.status()));
        }
        let mut total = 0;
        let mut body: Vec<u8> = Vec::new();
        let mut buffer = [0; 16 * 1024];
        loop {
            let read = response
                .body_mut()
                .read(&mut buffer)
                .await
                .map_err(|error| format!("无法读取市场索引内容：{error}"))?;
            if read == 0 {
                break;
            }
            total += read;
            if total > MAX_INDEX_BYTES {
                return Err("市场索引超过 8 MiB".into());
            }
            body.extend_from_slice(&buffer[..read]);
        }
        Ok(body)
    })?;
    let text = String::from_utf8(bytes).map_err(|_| "市场索引不是 UTF-8 的文本".to_owned())?;
    Ok(parse(&text))
}

/// Installs the extension `id` of the market at `source`.
///
/// The extension is found in the market, downloaded and unpacked the way every
/// other extension is, and **the market it came from is written down** in the
/// store of the extensions — so that the person can see where an extension
/// came from.
///
/// The store is only written **after** the extension is installed: a download
/// that fails leaves nothing behind, neither an extension nor a note about
/// one that is not there.
pub fn install_from_registry(
    source: &str,
    id: &str,
    folder: &Path,
    known: &[Installed],
    store_path: &Path,
) -> Result<Installed, String> {
    let index = load(source)?;
    let Some(entry) = index.find(id) else {
        return Err(format!("市场 {source} 里没有扩展 {id}"));
    };
    let installed = install_from_url(&entry.download_url, folder, known)
        .map_err(|reason| format!("装扩展 {id} 失败：{reason}"))?;

    // The extension is there now: the market it came from is written down
    // after that, and not before, so that a failed install leaves nothing.
    let mut loaded = store::read(store_path);
    if !loaded.errors.is_empty() {
        // The file of the switches could not be read: it is written over
        // with what is there, and the mistakes that were in it are said.
        for error in &loaded.errors {
            eprintln!("{error}");
        }
    }
    loaded.store.record_source(id, source);
    store::write(store_path, &loaded.store)
        .map_err(|reason| format!("扩展 {id} 已经装好了，但它的来源记不下来：{reason}"))?;
    Ok(installed)
}

/// Which way the version of an extension is taken.
///
/// An upgrade and a downgrade go the same way: the package is downloaded,
/// taken out beside the extension that is there, and put in its place only
/// when it is there. The two differ in one thing only — **which way the
/// version has to point** — and that is what this says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    /// To a **newer** version.
    Upgrade,
    /// To an **older** version.
    Downgrade,
}

impl Direction {
    /// The word of what is being done: 升 or 降.
    fn word(self) -> &'static str {
        match self {
            Direction::Upgrade => "升",
            Direction::Downgrade => "降",
        }
    }

    /// The version that is being taken in, as it is called.
    ///
    /// The version of the market is the **newer** one for an upgrade and the
    /// **older** one for a downgrade.
    fn the_one_that_comes(self) -> &'static str {
        match self {
            Direction::Upgrade => "新版本",
            Direction::Downgrade => "旧版本",
        }
    }
}

/// The extension `id` of the market at `source`, brought up to date.
///
/// The rules of an upgrade are three, and every one of them is said out loud:
///
/// * **Only a newer version is taken.** The market may hold the version that
///   is installed already, or an older one: neither of them is an upgrade.
///   An older one is a downgrade, and that is a thing of its own that has to
///   be asked for ([`downgrade_from_registry`]).
/// * **The old version is only taken away when the new one is there.** The
///   package is downloaded and taken out *beside* the extension that is
///   installed; a download that fails, or a package that breaks, leaves the
///   extension that was there alone.
/// * **Only an extension of the user is upgraded.** An extension of the
///   project is the person's own source code, and the editor does not
///   write over it.
pub fn upgrade_from_registry(
    source: &str,
    id: &str,
    folder: &Path,
    installed: &Installed,
    store_path: &Path,
) -> Result<Installed, String> {
    take_from_registry(
        source,
        id,
        folder,
        installed,
        store_path,
        Direction::Upgrade,
    )
}

/// The extension `id` of the market at `source`, taken back to an older
/// version.
///
/// The rules of a downgrade are the rules of an upgrade, with one turned
/// around: **only an older version is taken**. The market may hold the
/// version that is installed already, or a newer one: neither of them is a
/// downgrade, and a newer one is an upgrade — a thing of its own, that has
/// to be asked for ([`upgrade_from_registry`]).
///
/// Everything else is the same as an upgrade, and for the same reasons: the
/// old version is only taken away when the new one is there, and only an
/// extension of the user is written over.
pub fn downgrade_from_registry(
    source: &str,
    id: &str,
    folder: &Path,
    installed: &Installed,
    store_path: &Path,
) -> Result<Installed, String> {
    take_from_registry(
        source,
        id,
        folder,
        installed,
        store_path,
        Direction::Downgrade,
    )
}

/// Takes the extension `id` of the market at `source` in that direction.
///
/// This is the body that an upgrade and a downgrade share, so that the two
/// cannot drift apart: the market is read, the package is downloaded and
/// taken out **beside** the extension that is there, and the one that comes
/// takes its place only when it is there. Only the check of the version — and
/// the words that say which way it goes — is different.
fn take_from_registry(
    source: &str,
    id: &str,
    folder: &Path,
    installed: &Installed,
    store_path: &Path,
    direction: Direction,
) -> Result<Installed, String> {
    let index = load(source)?;
    let Some(entry) = index.find(id) else {
        return Err(format!("市场 {source} 里没有扩展 {id}"));
    };
    if installed.manifest.id() != id {
        return Err(format!(
            "装着的扩展是 {}，不是 {id}",
            installed.manifest.id()
        ));
    }

    // The version of the market has to point the way the person asked for.
    // The other way is not done by accident: an upgrade takes only a newer
    // one, and a downgrade takes only an older one.
    let new_version = Version::parse(&entry.version)
        .map_err(|reason| format!("市场里 {id} 的版本读不出来：{reason}"))?;
    let old_version = Version::parse(&installed.manifest.version)
        .map_err(|reason| format!("装着的 {id} 的版本读不出来：{reason}"))?;
    match direction {
        Direction::Upgrade if new_version <= old_version => {
            return Err(format!(
                "市场里的 {id} 是 {new_version}，装着的已经是 {old_version}：没有更新的可以升"
            ));
        }
        Direction::Downgrade if new_version >= old_version => {
            return Err(format!(
                "市场里的 {id} 是 {new_version}，装着的已经是 {old_version}：没有更旧的可以降"
            ));
        }
        Direction::Upgrade | Direction::Downgrade => {}
    }

    // An extension of the project is the person's own source code: the
    // editor does not write over it.
    if !is_in(&installed.folder, folder) {
        return Err(format!(
            "扩展 {id} 在 {}，不在你的扩展目录里：那是工程里的扩展，{}不了",
            installed.folder.display(),
            direction.word()
        ));
    }

    // The version that comes is taken out **beside** the one that is
    // installed, on the same disk: the one that is there is only moved away
    // when the one that comes is ready.
    let scratch = tempfile::tempdir_in(folder)
        .map_err(|error| format!("{} 里建不出临时文件夹：{error}", folder.display()))?;
    let package = crate::download::download_to_a_file(&entry.download_url, scratch.path())?;
    let new_folder = scratch.path().join("new");
    let manifest = package::unpack_into(&package, &new_folder).map_err(|reason| {
        format!(
            "扩展 {id} 的{}解不出来：{reason}",
            direction.the_one_that_comes()
        )
    })?;
    if manifest.id() != id {
        return Err(format!("包里的是扩展 {}，不是 {id}", manifest.id()));
    }

    // The one that is there is put aside, the one that comes takes its
    // place, and the one that was put aside is taken away with the
    // temporary folder.
    let old_folder = scratch.path().join("old");
    std::fs::rename(&installed.folder, &old_folder).map_err(|error| match direction {
        Direction::Upgrade => {
            format!("扩展 {id} 的旧版本挪不开（文件正在被用？）：{error}")
        }
        Direction::Downgrade => {
            format!("扩展 {id} 装着的版本挪不开（文件正在被用？）：{error}")
        }
    })?;
    if let Err(error) = std::fs::rename(&new_folder, &installed.folder) {
        // The one that comes does not go in: the one that was there goes
        // back where it was, so that a failed change leaves the extension
        // as it was.
        let _ = std::fs::rename(&old_folder, &installed.folder);
        return Err(format!(
            "扩展 {id} 的{}放不进去：{error}",
            direction.the_one_that_comes()
        ));
    }

    // The extension is there now: the market it came from is written down
    // after that, and not before.
    let mut loaded = store::read(store_path);
    loaded.store.record_source(id, source);
    store::write(store_path, &loaded.store).map_err(|reason| {
        format!(
            "扩展 {id} {}好了，但它的来源记不下来：{reason}",
            direction.word()
        )
    })?;
    Ok(Installed {
        folder: installed.folder.clone(),
        manifest,
        enabled: installed.enabled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discovery::FILE_NAME;
    use crate::testing::scratch_dir;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;

    /// A package with an extension of that version in it.
    fn a_package(version: &str) -> Vec<u8> {
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        archive
            .start_file(FILE_NAME, zip::write::SimpleFileOptions::default())
            .expect("the manifest starts");
        std::io::Write::write_all(
            &mut archive,
            format!(
                r#"{{ "name": "one", "version": "{version}", "engines": {{ "codeweaver": ">=0.10.0" }} }}"#
            )
            .as_bytes(),
        )
        .expect("the manifest is written");
        archive
            .start_file("main.js", zip::write::SimpleFileOptions::default())
            .expect("the program starts");
        std::io::Write::write_all(&mut archive, b"// the new one\n")
            .expect("the program is written");
        archive
            .finish()
            .expect("the package is finished")
            .into_inner()
    }

    /// A server that gives the package out once.
    fn a_server(bytes: Vec<u8>) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("the server listens");
        let address = listener.local_addr().expect("the server has an address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("the server is asked for");
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("the server waits");
            let mut reader = BufReader::new(&mut stream);
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).expect("the request is read"), 0);
                if line == "\r\n" {
                    break;
                }
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            )
            .expect("the answer is written");
            stream.write_all(&bytes).expect("the package is sent");
        });
        (format!("http://{address}/one.zip"), server)
    }

    /// A market that holds the extension with that version.
    fn a_market(name: &str, version: &str, url: &str) -> String {
        let path = scratch_dir(name).join("index.json");
        std::fs::write(
            &path,
            format!(
                r#"{{ "extensions": [ {{ "id": "one", "name": "one", "version": "{version}", "downloadUrl": "{url}" }} ] }}"#
            ),
        )
        .expect("the market is written");
        path.display().to_string()
    }

    /// The extension, as it is installed.
    fn an_installed(folder: &Path) -> Installed {
        an_installed_of_a_version(folder, "1.0.0")
    }

    /// The extension of that version, as it is installed.
    fn an_installed_of_a_version(folder: &Path, version: &str) -> Installed {
        let target = folder.join("one");
        std::fs::create_dir_all(&target).expect("the folder is made");
        let manifest = format!(
            r#"{{ "name": "one", "version": "{version}", "engines": {{ "codeweaver": ">=0.10.0" }} }}"#
        );
        std::fs::write(target.join(FILE_NAME), &manifest).expect("the manifest is written");
        std::fs::write(target.join("main.js"), "// the old one\n").expect("the program is written");
        Installed {
            folder: target,
            manifest: crate::manifest::parse(&manifest)
                .manifest
                .expect("the manifest is read"),
            enabled: true,
        }
    }

    #[test]
    fn an_extension_is_brought_up_to_date() {
        let folder = scratch_dir("extensions-upgrade");
        let installed = an_installed(&folder);
        let store_path = folder.join("extensions.json");
        let (url, server) = a_server(a_package("2.0.0"));
        let market = a_market("extensions-upgrade-market", "2.0.0", &url);

        let upgraded = upgrade_from_registry(&market, "one", &folder, &installed, &store_path)
            .expect("the extension is upgraded");
        assert_eq!(upgraded.manifest.version, "2.0.0");
        assert_eq!(upgraded.folder, installed.folder);
        // The new program is there, and the old one is gone.
        let program = installed.folder.join("main.js");
        assert_eq!(
            std::fs::read_to_string(&program).expect("the program is there"),
            "// the new one\n"
        );
        // The market it came from is written down.
        let store = crate::store::read(&store_path);
        assert_eq!(store.store.source_of("one"), Some(market.as_str()));
        server.join().expect("the server is done");
    }

    #[test]
    fn a_version_that_is_not_newer_is_not_an_upgrade() {
        let folder = scratch_dir("extensions-upgrade-same");
        let installed = an_installed(&folder);
        let store_path = folder.join("extensions.json");
        // The version is looked at before anything is downloaded, so the
        // address is never asked for.
        let market = a_market(
            "extensions-upgrade-same-market",
            "1.0.0",
            "http://127.0.0.1:1/one.zip",
        );

        let said = upgrade_from_registry(&market, "one", &folder, &installed, &store_path)
            .expect_err("it is the same version");
        assert!(said.contains("没有更新的可以升"), "got {said}");
        // The extension that was there is still there.
        assert!(installed.folder.join(FILE_NAME).is_file());
    }

    #[test]
    fn an_older_version_is_not_installed_over_a_newer_one() {
        let folder = scratch_dir("extensions-upgrade-older");
        let installed = an_installed(&folder);
        let store_path = folder.join("extensions.json");
        let market = a_market(
            "extensions-upgrade-older-market",
            "0.9.0",
            "http://127.0.0.1:1/one.zip",
        );

        let said = upgrade_from_registry(&market, "one", &folder, &installed, &store_path)
            .expect_err("it is older");
        assert!(said.contains("没有更新的可以升"), "got {said}");
        assert!(installed.folder.join(FILE_NAME).is_file());
    }

    #[test]
    fn a_download_that_fails_leaves_the_extension_alone() {
        let folder = scratch_dir("extensions-upgrade-failed");
        let installed = an_installed(&folder);
        let store_path = folder.join("extensions.json");
        // The address is one where nothing listens: the download fails.
        let market = a_market(
            "extensions-upgrade-failed-market",
            "2.0.0",
            "http://127.0.0.1:1/one.zip",
        );

        let said = upgrade_from_registry(&market, "one", &folder, &installed, &store_path)
            .expect_err("the download fails");
        assert!(!said.is_empty(), "the reason is said");
        // The extension that was there is still there, with the old program.
        assert!(installed.folder.join(FILE_NAME).is_file());
        assert_eq!(
            std::fs::read_to_string(installed.folder.join("main.js"))
                .expect("the program is there"),
            "// the old one\n"
        );
    }

    #[test]
    fn an_extension_of_the_project_is_not_upgraded() {
        let folder = scratch_dir("extensions-upgrade-project");
        let installed = an_installed(&folder);
        let store_path = folder.join("extensions.json");
        let market = a_market(
            "extensions-upgrade-project-market",
            "2.0.0",
            "http://127.0.0.1:1/one.zip",
        );

        // The extension is not in the folder of the user: it is the person's
        // own source code.
        let elsewhere = scratch_dir("extensions-upgrade-project-elsewhere");
        let said = upgrade_from_registry(&market, "one", &elsewhere, &installed, &store_path)
            .expect_err("it is not the user's");
        assert!(said.contains("工程里的扩展"), "got {said}");
        assert!(installed.folder.join(FILE_NAME).is_file());
    }

    #[test]
    fn an_extension_is_taken_back_to_an_older_version() {
        let folder = scratch_dir("extensions-downgrade");
        // The extension that is installed is the newer one.
        let installed = an_installed_of_a_version(&folder, "2.0.0");
        let store_path = folder.join("extensions.json");
        let (url, server) = a_server(a_package("1.0.0"));
        let market = a_market("extensions-downgrade-market", "1.0.0", &url);

        let downgraded = downgrade_from_registry(&market, "one", &folder, &installed, &store_path)
            .expect("the extension is taken back");
        assert_eq!(downgraded.manifest.version, "1.0.0");
        assert_eq!(downgraded.folder, installed.folder);
        // The older program is there, and the newer one is gone.
        let program = installed.folder.join("main.js");
        assert_eq!(
            std::fs::read_to_string(&program).expect("the program is there"),
            "// the new one\n"
        );
        // The market it came from is written down.
        let store = crate::store::read(&store_path);
        assert_eq!(store.store.source_of("one"), Some(market.as_str()));
        server.join().expect("the server is done");
    }

    #[test]
    fn a_version_that_is_not_older_is_not_a_downgrade() {
        let folder = scratch_dir("extensions-downgrade-newer");
        let installed = an_installed(&folder);
        let store_path = folder.join("extensions.json");
        // The version is looked at before anything is downloaded, so the
        // address is never asked for.
        let market = a_market(
            "extensions-downgrade-newer-market",
            "2.0.0",
            "http://127.0.0.1:1/one.zip",
        );

        let said = downgrade_from_registry(&market, "one", &folder, &installed, &store_path)
            .expect_err("it is newer");
        assert!(said.contains("没有更旧的可以降"), "got {said}");
        // The extension that was there is still there.
        assert!(installed.folder.join(FILE_NAME).is_file());
    }

    #[test]
    fn the_same_version_is_not_a_downgrade() {
        let folder = scratch_dir("extensions-downgrade-same");
        let installed = an_installed(&folder);
        let store_path = folder.join("extensions.json");
        let market = a_market(
            "extensions-downgrade-same-market",
            "1.0.0",
            "http://127.0.0.1:1/one.zip",
        );

        let said = downgrade_from_registry(&market, "one", &folder, &installed, &store_path)
            .expect_err("it is the same version");
        assert!(said.contains("没有更旧的可以降"), "got {said}");
        // The extension that was there is still there.
        assert!(installed.folder.join(FILE_NAME).is_file());
    }

    #[test]
    fn a_download_that_fails_leaves_the_extension_alone_when_it_is_taken_back() {
        let folder = scratch_dir("extensions-downgrade-failed");
        let installed = an_installed_of_a_version(&folder, "2.0.0");
        let store_path = folder.join("extensions.json");
        // The address is one where nothing listens: the download fails.
        let market = a_market(
            "extensions-downgrade-failed-market",
            "1.0.0",
            "http://127.0.0.1:1/one.zip",
        );

        let said = downgrade_from_registry(&market, "one", &folder, &installed, &store_path)
            .expect_err("the download fails");
        assert!(!said.is_empty(), "the reason is said");
        // The extension that was there is still there, with the same program.
        assert!(installed.folder.join(FILE_NAME).is_file());
        assert_eq!(
            std::fs::read_to_string(installed.folder.join("main.js"))
                .expect("the program is there"),
            "// the old one\n"
        );
    }

    #[test]
    fn an_extension_of_the_project_is_not_taken_back() {
        let folder = scratch_dir("extensions-downgrade-project");
        let installed = an_installed_of_a_version(&folder, "2.0.0");
        let store_path = folder.join("extensions.json");
        let market = a_market(
            "extensions-downgrade-project-market",
            "1.0.0",
            "http://127.0.0.1:1/one.zip",
        );

        // The extension is not in the folder of the user: it is the person's
        // own source code.
        let elsewhere = scratch_dir("extensions-downgrade-project-elsewhere");
        let said = downgrade_from_registry(&market, "one", &elsewhere, &installed, &store_path)
            .expect_err("it is not the user's");
        assert!(said.contains("工程里的扩展"), "got {said}");
        assert!(installed.folder.join(FILE_NAME).is_file());
    }
}
