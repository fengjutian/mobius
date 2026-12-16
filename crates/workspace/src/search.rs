//! Finding text in the files of a project.
//!
//! The search walks the project itself: it does not ask the language server,
//! because the server only knows the files that are open, and the editor has
//! to find text in every file of the project.
//!
//! Two rules decide what is searched:
//!
//! * The directories that hold build products are not walked into: `target`,
//!   `node_modules`, `dist` and the like. They hold thousands of files that
//!   nobody is looking for.
//! * The files that are not text are not read: a picture, an archive or a
//!   database holds bytes, and the text in them is not the text of the
//!   project.
//!
//! The hidden files *are* searched: the workflows of `.github` are part of
//! the project, and a search that missed them would miss a lot.
//!
//! A search that is made again and again over the same project should not
//! walk the project again every time. [`SearchIndex`] is the state that
//! makes that possible: it holds the files of the project and their text,
//! and it is brought up to date by reading only the files that changed. The
//! plain [`search`] stays the way it is — it is the way to look for
//! something without keeping anything in memory.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use crate::{
    ignore::{self, IgnoreRules},
    tree,
};

/// The biggest file that is read, in bytes.
///
/// A file that is bigger than this is nearly always a picture, an archive or
/// a database. None of those hold the text a person is looking for.
pub const MAX_FILE_SIZE: u64 = 2 * 1024 * 1024;

/// The most places that are collected.
///
/// A search that finds a million places is not a result a person can use,
/// and the list of them would cost more memory than the search itself.
pub const MAX_HITS: usize = 1000;

/// How much of a file is looked at to tell whether it holds text.
const BINARY_SNIFF_BYTES: usize = 8000;

/// One place where the text was found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchHit {
    /// The file the place is in.
    pub path: PathBuf,
    /// The line the place is on, counted from one.
    pub line: usize,
    /// The text of the line, without its line break.
    pub text: String,
    /// The last line of the place, when the place covers more than one line.
    ///
    /// A place that was found by searching for text is one line; a place that
    /// was found by meaning is a block of lines.
    pub end_line: Option<usize>,
    /// How close the place is to what was asked for, in hundredths.
    ///
    /// It is there when the place was found by meaning: a place that was
    /// found by writing is either there or not.
    pub score: Option<i32>,
}

/// How a search is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchOptions {
    pub regex: bool,
    pub path_filter: String,
    /// Whether the case of the letters counts.
    pub case_sensitive: bool,
    /// Whether the text has to be a whole word.
    ///
    /// The text is a whole word when the letters around it are not part of
    /// a word: `cat` is a word in `the cat sat` and in `cat`, but not in
    /// `catalog`.
    pub whole_word: bool,
    /// The most places that are collected.
    pub max_hits: usize,
}

impl Default for SearchOptions {
    fn default() -> Self {
        SearchOptions {
            regex: false,
            path_filter: String::new(),
            case_sensitive: false,
            whole_word: false,
            max_hits: MAX_HITS,
        }
    }
}

/// What a search found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchResults {
    pub error: Option<String>,
    /// The places the text was found.
    pub hits: Vec<SearchHit>,
    /// How many files were read.
    pub files: usize,
    /// Whether the search stopped because there were too many places.
    pub truncated: bool,
}

/// Searches for `needle` in the files of the project rooted at `root`.
///
/// The places are in the order of the files, and the lines are in the order
/// they are in the file. A directory that cannot be read is skipped: one
/// unreadable folder does not stop the whole search.
pub fn search(root: &Path, needle: &str, options: SearchOptions) -> SearchResults {
    search_in(&[root.to_path_buf()], needle, options)
}

/// Searches for `needle` in the files of several roots.
///
/// A workspace can name more than one folder, and a search in it has to look
/// in all of them. The places of every root are put together, a file that is
/// in two roots is counted once, and the most places are collected in all.
pub fn search_in(roots: &[PathBuf], needle: &str, options: SearchOptions) -> SearchResults {
    search_worktree(&Default::default(), roots, needle, options)
}

pub fn search_worktree(
    worktree: &crate::worktree::Worktree,
    roots: &[PathBuf],
    needle: &str,
    options: SearchOptions,
) -> SearchResults {
    let mut results = SearchResults::default();
    if needle.is_empty() {
        return results;
    }
    let mut seen: HashSet<(PathBuf, usize)> = HashSet::new();
    for root in roots {
        // The places of the roots before this one count towards the most that
        // are collected: the limit is for the whole search, not for a root.
        let left = options.max_hits.saturating_sub(results.hits.len());
        if left == 0 {
            results.truncated = true;
            break;
        }
        let one = walk(
            worktree,
            root,
            needle,
            SearchOptions {
                max_hits: left,
                ..options.clone()
            },
        );
        if one.truncated {
            results.truncated = true;
        }
        results.files += one.files;
        if results.error.is_none() {
            results.error = one.error;
        }
        for hit in one.hits {
            // A place that is in two roots is one place: it is found once. The
            // line is part of the place: the same file holds the text on
            // several lines, and each of them is a place of its own.
            if seen.insert((hit.path.clone(), hit.line)) {
                results.hits.push(hit);
            }
        }
    }
    // The places are sorted by the file they are in: a list in the order the
    // disk gave the files is not a list a person can read.
    results
        .hits
        .sort_by(|left, right| left.path.cmp(&right.path).then(left.line.cmp(&right.line)));
    results
}

/// Walks the project and collects the places the text is in.
fn walk(
    worktree: &crate::worktree::Worktree,
    root: &Path,
    needle: &str,
    options: SearchOptions,
) -> SearchResults {
    let mut results = SearchResults::default();
    if needle.is_empty() {
        return results;
    }
    let finder = match Finder::new(needle, &options) {
        Ok(finder) => finder,
        Err(error) => {
            results.error = Some(error);
            return results;
        }
    };
    let patterns = PathPatterns::of(&options.path_filter);
    let git_ignored = ignore::ignored_by_git(root);
    let ignored = tree::ignored_directories();

    let mut directories = vec![(root.to_path_buf(), IgnoreRules::new())];
    while let Some((directory, mut rules)) = directories.pop() {
        if git_ignored.is_none() {
            rules.read(&directory);
        }
        let Ok(entries) = worktree.entries(&directory) else {
            continue;
        };
        for entry in entries.iter() {
            let path = entry.path.clone();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if metadata.is_symlink() {
                continue;
            }
            if git_ignored.is_none() && rules.is_ignored(&path, metadata.is_dir()) {
                continue;
            }
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if metadata.is_dir() {
                // A directory whose contents are all ignored is written as
                // `name/`: the walk does not go in, rather than learning that
                // every file in it is ignored one at a time.
                let ignored_directory = format!("{relative}/");
                if git_ignored
                    .as_ref()
                    .is_some_and(|set| set.contains(&ignored_directory))
                {
                    continue;
                }
                if !tree::is_ignored_directory(&name, &ignored) {
                    directories.push((path, rules.clone()));
                }
                continue;
            }
            if !metadata.is_file() || metadata.len() > MAX_FILE_SIZE {
                continue;
            }
            if git_ignored
                .as_ref()
                .is_some_and(|set| set.contains(relative.as_str()))
                || !patterns.keeps(&relative)
            {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            #[cfg(test)]
            reads::add();
            if holds_no_text(&bytes) {
                continue;
            }
            let Ok(text) = String::from_utf8(bytes) else {
                // Not UTF-8: not the text of the project.
                continue;
            };
            results.files += 1;
            for (index, line) in text.lines().enumerate() {
                if !finder.finds(line) {
                    continue;
                }
                results.hits.push(SearchHit {
                    path: path.clone(),
                    line: index + 1,
                    text: line.to_owned(),
                    end_line: None,
                    score: None,
                });
                if results.hits.len() >= options.max_hits {
                    results.truncated = true;
                    return results;
                }
            }
        }
    }
    results
}

/// A reusable index of the files of a project.
///
/// The index is what a search panel keeps between searches: it knows which
/// files of the project can be searched, and it holds the text of the files
/// it has read. A search over the index touches the disk not at all, so
/// looking for the same thing again costs nothing but the time of reading
/// through the text.
///
/// The index is built by walking the project once. After that it is kept up
/// to date by [`SearchIndex::refresh`], which walks the project again but
/// reads only the files that changed: every file remembers the time it was
/// changed and how big it is, and a file whose two numbers are the same is
/// left alone.
///
/// The list of the files can be written to the disk and read back. The text
/// of the files is not written down: the text of a project is as big as the
/// project, and a cache that held it would be a second copy of the code in
/// a place nobody expects to find it. What is written is the list, which is
/// small and is enough to tell which files changed.
///
/// The price is memory: the text of the project is in memory while the
/// index lives. A plain [`search`] holds nothing, and a search over a big
/// project is a search over all of its text.
#[derive(Debug, Default)]
pub struct SearchIndex {
    /// The roots of the project, in the order they were given.
    roots: Vec<PathBuf>,
    /// The files of the project, in the order of their paths.
    files: Vec<IndexedFile>,
}

/// One file of the index.
#[derive(Debug)]
struct IndexedFile {
    /// The path of the file on the disk.
    path: PathBuf,
    /// The path relative to the root the file was found under, with `/` as
    /// the separator. The patterns of a search are matched against it.
    relative: String,
    /// The root the file was found under.
    root: usize,
    /// The time the file was changed, when the disk says it.
    modified: Option<SystemTime>,
    /// The size of the file in bytes.
    len: u64,
    /// The text of the file, when it has been read.
    ///
    /// It is `None` when the file has not been read yet, or when it could
    /// not be read: such a file is read again at the next refresh.
    content: Option<Content>,
}

/// The text of a file, or the fact that it holds none that can be searched.
#[derive(Debug)]
enum Content {
    /// The text of the file.
    Text(String),
    /// The file was read and holds no text that can be searched: it is not
    /// UTF-8, or it holds a zero byte.
    NotText,
}

/// What a refresh found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IndexChanges {
    /// The files that were not in the index before.
    pub added: usize,
    /// The files that are not on the disk any more.
    pub removed: usize,
    /// The files whose text was read again: the ones that were added, the
    /// ones that changed, and the ones whose text was not in memory.
    pub read: usize,
    /// The files that were left alone.
    pub unchanged: usize,
}

/// What went wrong while reading or writing an index file.
#[derive(Debug, thiserror::Error)]
pub enum SearchIndexError {
    #[error("无法读取索引文件 {path}：{source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("无法写入索引文件 {path}：{source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} 不是搜索索引文件")]
    NotAnIndex { path: PathBuf },
    #[error("{path} 是第 {version} 版的搜索索引，这个编辑器不认识")]
    WrongVersion { path: PathBuf, version: u32 },
    #[error("{path} 是损坏的搜索索引：{reason}")]
    Damaged { path: PathBuf, reason: String },
}

/// The line that says what a file is.
const SEARCH_INDEX_HEADER: &str = "codeweaver-search-index 1";

impl SearchIndex {
    /// Builds the index of a project, reading its files.
    ///
    /// The files that cannot be searched are not in it: the files that are
    /// too big to be text, and the files that are not text at all. They are
    /// read once to find that out, and they are not read again.
    pub fn build(root: &Path) -> SearchIndex {
        let roots = [root.to_path_buf()];
        SearchIndex::build_in(&roots)
    }

    /// Builds the index of the files of several roots.
    ///
    /// A file that is in two roots is one file: the first root that holds
    /// it is the one that names it, the way a search over several roots
    /// finds it once.
    pub fn build_in(roots: &[PathBuf]) -> SearchIndex {
        let mut index = SearchIndex {
            roots: roots.to_vec(),
            files: Vec::new(),
        };
        let _ = index.refresh();
        index
    }

    /// The roots of the project.
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// How many files the index holds.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether the index holds no files.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Looks at the disk again and brings the index up to date.
    ///
    /// The project is walked again, but the text is read only for the files
    /// that changed: a file whose time and size are the same as they were
    /// is left alone. Files that are new are read and added, and files that
    /// are not on the disk any more are dropped.
    ///
    /// The walk is not free: every directory is listed and every file is
    /// asked about, and git is asked what it ignores. It is much cheaper
    /// than reading the files, and it is the price of finding the files
    /// that were added.
    pub fn refresh(&mut self) -> IndexChanges {
        let mut found = Vec::new();
        for (number, root) in self.roots.iter().enumerate() {
            found.extend(walk_the_project(root, number));
        }
        // A file that is in two roots is one file: the first root that
        // holds it is the one that names it.
        let mut seen: HashSet<PathBuf> = HashSet::new();
        found.retain(|file| seen.insert(file.path.clone()));

        let mut changes = IndexChanges::default();
        let previous = std::mem::take(&mut self.files);
        let mut previous: HashMap<PathBuf, IndexedFile> = previous
            .into_iter()
            .map(|file| (file.path.clone(), file))
            .collect();
        let mut files = Vec::with_capacity(found.len());
        for file in found {
            match previous.remove(&file.path) {
                Some(mut known) => {
                    known.relative = file.relative;
                    known.root = file.root;
                    if known.modified == file.modified
                        && known.len == file.len
                        && known.content.is_some()
                    {
                        changes.unchanged += 1;
                    } else {
                        changes.read += 1;
                        known.modified = file.modified;
                        known.len = file.len;
                        known.content = read_the_text(&file.path);
                    }
                    files.push(known);
                }
                None => {
                    changes.added += 1;
                    changes.read += 1;
                    let content = read_the_text(&file.path);
                    files.push(IndexedFile {
                        path: file.path,
                        relative: file.relative,
                        root: file.root,
                        modified: file.modified,
                        len: file.len,
                        content,
                    });
                }
            }
        }
        changes.removed = previous.len();
        files.sort_by(|left, right| left.path.cmp(&right.path));
        self.files = files;
        changes
    }

    /// Checks the files the index knows about, without walking the project.
    ///
    /// A file that changed is read again, and a file that is not on the
    /// disk any more is dropped. A file that was put in the project after
    /// the index was built is not found: the project is not walked, so
    /// nothing says that it is there.
    ///
    /// This is the cheap half of [`SearchIndex::refresh`]: it asks about
    /// every file the index knows, but it does not list a single directory.
    /// The rules of the project are not looked at again either: a file that
    /// was ignored since the last walk is still in the index.
    pub fn refresh_known(&mut self) -> IndexChanges {
        let mut changes = IndexChanges::default();
        let mut files = Vec::with_capacity(self.files.len());
        for mut file in std::mem::take(&mut self.files) {
            let metadata = fs::symlink_metadata(&file.path).ok();
            match metadata.as_ref().filter(|metadata| metadata.is_file()) {
                None => changes.removed += 1,
                Some(metadata) => {
                    let modified = metadata.modified().ok();
                    if modified == file.modified
                        && metadata.len() == file.len
                        && file.content.is_some()
                    {
                        changes.unchanged += 1;
                    } else {
                        changes.read += 1;
                        file.modified = modified;
                        file.len = metadata.len();
                        file.content = read_the_text(&file.path);
                    }
                    files.push(file);
                }
            }
        }
        self.files = files;
        changes
    }

    /// Reloads known files after explicit content-change notifications.
    /// Returns false when a full refresh is needed to re-evaluate membership.
    pub fn refresh_modified(&mut self, paths: &[PathBuf]) -> bool {
        for path in paths {
            // Ignore files can change membership throughout a subtree.
            if path
                .file_name()
                .is_some_and(|name| name == ".gitignore" || name == ".ignore" || name == ".git")
            {
                return false;
            }
            let Ok(index) = self.files.binary_search_by(|file| file.path.cmp(path)) else {
                return false;
            };
            let Ok(metadata) = fs::symlink_metadata(path) else {
                return false;
            };
            if !metadata.is_file() || metadata.len() > MAX_FILE_SIZE {
                return false;
            }
            let file = &mut self.files[index];
            file.content = read_the_text(path);
            file.modified = metadata.modified().ok();
            file.len = metadata.len();
        }
        true
    }

    /// Looks for `needle` in the files of the index.
    ///
    /// The disk is not touched: the text the index holds is looked at, and
    /// nothing is read. A file whose text is not in memory — a file that
    /// could not be read, or an index that was read back from the disk
    /// before it was refreshed — is not looked at.
    ///
    /// The patterns of the search are matched against the path of the file
    /// relative to the root of the project, the same way they are in a
    /// plain search.
    pub fn search(&self, needle: &str, options: SearchOptions) -> SearchResults {
        let mut results = SearchResults::default();
        if needle.is_empty() {
            return results;
        }
        let finder = match Finder::new(needle, &options) {
            Ok(finder) => finder,
            Err(error) => {
                results.error = Some(error);
                return results;
            }
        };
        let patterns = PathPatterns::of(&options.path_filter);
        'files: for file in &self.files {
            if !patterns.keeps(&file.relative) {
                continue;
            }
            let Some(Content::Text(text)) = &file.content else {
                continue;
            };
            results.files += 1;
            for (index, line) in text.lines().enumerate() {
                if !finder.finds(line) {
                    continue;
                }
                results.hits.push(SearchHit {
                    path: file.path.clone(),
                    line: index + 1,
                    text: line.to_owned(),
                    end_line: None,
                    score: None,
                });
                if results.hits.len() >= options.max_hits {
                    results.truncated = true;
                    break 'files;
                }
            }
        }
        // The places are sorted by the file they are in: a list in the order
        // the index holds the files is not a list a person can read.
        results
            .hits
            .sort_by(|left, right| left.path.cmp(&right.path).then(left.line.cmp(&right.line)));
        results
    }

    /// Writes the list of the files to the disk.
    ///
    /// The text of the files is not written: it is as big as the project,
    /// and a cache that held it would be a second copy of the code in a
    /// place nobody expects to find it. What is written is enough to tell
    /// which files changed, which is what a restart needs.
    ///
    /// The path is the caller's to choose. This crate knows about files on
    /// the disk, and it does not know where an application keeps its cache.
    pub fn save(&self, path: &Path) -> Result<(), SearchIndexError> {
        let mut text = String::from(SEARCH_INDEX_HEADER);
        text.push('\n');
        for root in &self.roots {
            text.push_str("root\t");
            text.push_str(&escape(&root.to_string_lossy()));
            text.push('\n');
        }
        for file in &self.files {
            text.push_str("file\t");
            text.push_str(&file.root.to_string());
            text.push('\t');
            text.push_str(&escape(&file.relative));
            text.push('\t');
            text.push_str(&time_text(file.modified));
            text.push('\t');
            text.push_str(&file.len.to_string());
            text.push('\n');
        }
        fs::write(path, text).map_err(|source| SearchIndexError::Write {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Reads an index that was written before.
    ///
    /// The file holds the list of the files and not their text: the text is
    /// read when the index is refreshed, not when it is read back.
    ///
    /// A file that is not an index, an index of a version this editor does
    /// not know, and a damaged index are all errors. An index that is
    /// quietly taken for an empty one would make the next search find
    /// nothing and say that there is nothing to find.
    ///
    /// The roots of the project are the ones that were written down. A
    /// project that was moved has roots that are not there any more, and
    /// such an index is of no use: the caller should compare them with
    /// [`SearchIndex::roots`] and build a new index instead.
    pub fn load(path: &Path) -> Result<SearchIndex, SearchIndexError> {
        let text = fs::read_to_string(path).map_err(|source| SearchIndexError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        SearchIndex::parse(path, &text)
    }

    /// Reads an index out of the text of a file.
    fn parse(path: &Path, text: &str) -> Result<SearchIndex, SearchIndexError> {
        let damaged = |reason: String| SearchIndexError::Damaged {
            path: path.to_path_buf(),
            reason,
        };
        let mut lines = text.lines();
        let header = lines.next().ok_or_else(|| SearchIndexError::NotAnIndex {
            path: path.to_path_buf(),
        })?;
        if header != SEARCH_INDEX_HEADER {
            if let Some(version) = header.strip_prefix("codeweaver-search-index ")
                && let Ok(version) = version.parse::<u32>()
            {
                return Err(SearchIndexError::WrongVersion {
                    path: path.to_path_buf(),
                    version,
                });
            }
            return Err(SearchIndexError::NotAnIndex {
                path: path.to_path_buf(),
            });
        }
        let mut roots: Vec<PathBuf> = Vec::new();
        let mut files: Vec<IndexedFile> = Vec::new();
        for (number, line) in lines.enumerate() {
            let where_ = number + 2;
            let mut fields = line.split('\t');
            match fields.next() {
                Some("root") => {
                    let Some(raw) = fields.next() else {
                        return Err(damaged(format!("第 {where_} 行没有写路径")));
                    };
                    if fields.next().is_some() {
                        return Err(damaged(format!("第 {where_} 行有多余的东西")));
                    }
                    let Some(raw) = unescape(raw) else {
                        return Err(damaged(format!("第 {where_} 行的路径坏了")));
                    };
                    roots.push(PathBuf::from(raw));
                }
                Some("file") => {
                    let (Some(root), Some(relative), Some(modified), Some(len)) =
                        (fields.next(), fields.next(), fields.next(), fields.next())
                    else {
                        return Err(damaged(format!("第 {where_} 行没有写完")));
                    };
                    if fields.next().is_some() {
                        return Err(damaged(format!("第 {where_} 行有多余的东西")));
                    }
                    let Ok(root) = root.parse::<usize>() else {
                        return Err(damaged(format!("第 {where_} 行的根不是一个数")));
                    };
                    let Some(relative) = unescape(relative) else {
                        return Err(damaged(format!("第 {where_} 行的路径坏了")));
                    };
                    if relative
                        .split('/')
                        .any(|part| part.is_empty() || part == "." || part == "..")
                    {
                        return Err(damaged(format!("第 {where_} 行的路径不是相对路径")));
                    }
                    let modified = if modified == "none" {
                        None
                    } else {
                        let Ok(nanos) = modified.parse::<i128>() else {
                            return Err(damaged(format!("第 {where_} 行的时间坏了")));
                        };
                        from_nanos(nanos)
                    };
                    let Ok(len) = len.parse::<u64>() else {
                        return Err(damaged(format!("第 {where_} 行的大小坏了")));
                    };
                    files.push(IndexedFile {
                        path: PathBuf::new(),
                        relative,
                        root,
                        modified,
                        len,
                        content: None,
                    });
                }
                _ => return Err(damaged(format!("第 {where_} 行认不出来"))),
            }
        }
        // The roots are put to the files now that they are all known.
        for file in &mut files {
            let Some(root) = roots.get(file.root) else {
                return Err(damaged("有一个文件说了自己在一个不存在的根里".to_owned()));
            };
            file.path = root.join(native(&file.relative));
        }
        Ok(SearchIndex { roots, files })
    }
}

/// One file that the project holds.
struct Found {
    /// The path of the file on the disk.
    path: PathBuf,
    /// The path relative to the root, with `/` as the separator.
    relative: String,
    /// The root the file was found under.
    root: usize,
    /// The time the file was changed, when the disk says it.
    modified: Option<SystemTime>,
    /// The size of the file in bytes.
    len: u64,
}

/// Walks the project and collects the files that can be searched.
///
/// The rules are the ones of the search: the directories that hold build
/// products are not walked into, the files that git ignores are not taken,
/// and the files that are too big to be text are not taken either.
fn walk_the_project(root: &Path, number: usize) -> Vec<Found> {
    let git_ignored = ignore::ignored_by_git(root);
    let ignored = tree::ignored_directories();
    let mut found = Vec::new();
    let mut directories = vec![(root.to_path_buf(), IgnoreRules::new())];
    while let Some((directory, mut rules)) = directories.pop() {
        if git_ignored.is_none() {
            rules.read(&directory);
        }
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if metadata.is_symlink() {
                continue;
            }
            if git_ignored.is_none() && rules.is_ignored(&path, metadata.is_dir()) {
                continue;
            }
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if metadata.is_dir() {
                // A directory whose contents are all ignored is written as
                // `name/`: the walk does not go in, rather than learning
                // that every file in it is ignored one at a time.
                let ignored_directory = format!("{relative}/");
                if git_ignored
                    .as_ref()
                    .is_some_and(|set| set.contains(&ignored_directory))
                {
                    continue;
                }
                if !tree::is_ignored_directory(&name, &ignored) {
                    directories.push((path, rules.clone()));
                }
                continue;
            }
            if !metadata.is_file() || metadata.len() > MAX_FILE_SIZE {
                continue;
            }
            if git_ignored
                .as_ref()
                .is_some_and(|set| set.contains(relative.as_str()))
            {
                continue;
            }
            found.push(Found {
                path,
                relative,
                root: number,
                modified: metadata.modified().ok(),
                len: metadata.len(),
            });
        }
    }
    found
}

/// Reads the text of a file, or says that it holds none that can be
/// searched.
///
/// A file that cannot be read has no text in the index yet: it is read
/// again at the next refresh, because a file that was locked a moment ago
/// is not a file that will never be read.
fn read_the_text(path: &Path) -> Option<Content> {
    #[cfg(test)]
    reads::add();
    let bytes = fs::read(path).ok()?;
    if holds_no_text(&bytes) {
        return Some(Content::NotText);
    }
    match String::from_utf8(bytes) {
        Ok(text) => Some(Content::Text(text)),
        // Not UTF-8: not the text of the project.
        Err(_) => Some(Content::NotText),
    }
}

/// Escapes a path so that it can be put in a line of an index file.
///
/// The escape is what keeps a path with a tab or a line break in it from
/// breaking the line it is written in.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '\t' => escaped.push_str("\\t"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            _ => escaped.push(character),
        }
    }
    escaped
}

/// Undoes the escaping of a path.
///
/// A backslash that does not begin an escape is a broken path: it is not
/// guessed at.
fn unescape(text: &str) -> Option<String> {
    let mut plain = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            plain.push(character);
            continue;
        }
        match characters.next()? {
            '\\' => plain.push('\\'),
            't' => plain.push('\t'),
            'n' => plain.push('\n'),
            'r' => plain.push('\r'),
            _ => return None,
        }
    }
    Some(plain)
}

/// Turns a path that was written with `/` into a path of this platform.
fn native(relative: &str) -> PathBuf {
    let mut path = PathBuf::new();
    for part in relative.split('/') {
        path.push(part);
    }
    path
}

/// The time a file was changed, as it is written down.
///
/// A file whose time the disk does not say is written as `none`: there is
/// nothing to compare it with, so such a file is read again at the next
/// refresh.
fn time_text(modified: Option<SystemTime>) -> String {
    match modified {
        Some(time) => nanos(time).to_string(),
        None => "none".to_owned(),
    }
}

/// The time a file was changed, in nanoseconds since the Unix epoch.
///
/// A file that was changed before the epoch has a negative number.
fn nanos(time: SystemTime) -> i128 {
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(duration) => duration.as_nanos() as i128,
        Err(error) => -(error.duration().as_nanos() as i128),
    }
}

/// The time a file was changed, from the nanoseconds since the Unix epoch.
///
/// A number that does not fit in a time is a number that is not to be
/// trusted: it becomes no time at all, and the file is read again.
fn from_nanos(value: i128) -> Option<SystemTime> {
    let magnitude = u64::try_from(value.unsigned_abs()).ok()?;
    let duration = Duration::from_nanos(magnitude);
    if value < 0 {
        SystemTime::UNIX_EPOCH.checked_sub(duration)
    } else {
        SystemTime::UNIX_EPOCH.checked_add(duration)
    }
}

/// How many files were read, counted for the tests.
///
/// The counter is of the thread that reads: the tests that count the reads
/// are the only ones that use it, and they count their own.
#[cfg(test)]
mod reads {
    use std::cell::Cell;

    thread_local! {
        static COUNT: Cell<usize> = const { Cell::new(0) };
    }

    /// Counts one file that was read.
    pub fn add() {
        COUNT.with(|count| count.set(count.get() + 1));
    }

    /// The number of files that were read, and forgets them.
    pub fn take() -> usize {
        COUNT.with(|count| {
            let read = count.get();
            count.set(0);
            read
        })
    }
}

/// The text that is looked for, and the way it is compared.
///
/// The plain text is found by the matcher and the pattern by the regular
/// expression; only one of them is used, depending on the options.
struct Finder {
    matcher: Matcher,
    regex: Option<regex::Regex>,
    whole_word: bool,
}

impl Finder {
    /// Makes a finder for the given text.
    ///
    /// A pattern that does not compile is an error: it is told to the
    /// caller rather than quietly finding nothing.
    fn new(needle: &str, options: &SearchOptions) -> Result<Self, String> {
        let regex = if options.regex {
            Some(
                regex::RegexBuilder::new(needle)
                    .case_insensitive(!options.case_sensitive)
                    .build()
                    .map_err(|error| error.to_string())?,
            )
        } else {
            None
        };
        Ok(Finder {
            matcher: Matcher::new(needle, options.case_sensitive, options.whole_word),
            regex,
            whole_word: options.whole_word,
        })
    }

    /// Whether the line holds the text.
    fn finds(&self, line: &str) -> bool {
        match &self.regex {
            Some(regex) => regex
                .find_iter(line)
                .any(|hit| !self.whole_word || is_whole_word(line, hit.start(), hit.end())),
            None => self.matcher.finds(line),
        }
    }
}

/// The patterns that decide which files a search looks at.
///
/// The patterns are matched against the path of the file relative to the
/// root of the project, with `/` as the separator.
struct PathPatterns {
    /// The patterns that a file has to match. An empty list keeps every
    /// file.
    include: Vec<regex::Regex>,
    /// The patterns that keep a file out. They win over the ones that keep
    /// it in.
    exclude: Vec<regex::Regex>,
}

impl PathPatterns {
    /// Reads the patterns out of the filter of a search.
    ///
    /// The filter is a list of patterns separated by commas. A pattern that
    /// starts with `!` keeps a file out.
    fn of(filter: &str) -> Self {
        let paths = filter.replace('\\', "/");
        let (exclude, include): (Vec<_>, Vec<_>) = paths
            .split(',')
            .map(str::trim)
            .filter(|pattern| !pattern.is_empty())
            .partition(|pattern| pattern.starts_with('!'));
        PathPatterns {
            include: include.into_iter().map(path_pattern).collect(),
            exclude: exclude
                .into_iter()
                .filter_map(|pattern| {
                    let pattern = pattern.trim_start_matches('!').trim();
                    (!pattern.is_empty()).then(|| path_pattern(pattern))
                })
                .collect(),
        }
    }

    /// Whether the file is looked at.
    fn keeps(&self, relative: &str) -> bool {
        if !self.include.is_empty()
            && !self
                .include
                .iter()
                .any(|pattern| pattern.is_match(relative))
        {
            return false;
        }
        !self
            .exclude
            .iter()
            .any(|pattern| pattern.is_match(relative))
    }
}

/// The text that is looked for, and the way it is compared.
struct Matcher {
    /// The text as it was written.
    needle: String,
    /// The text in lower case, for the search that does not count the case.
    lower: String,
    /// Whether the case of the letters counts.
    case_sensitive: bool,
    /// Whether the text has to be a whole word.
    whole_word: bool,
}

impl Matcher {
    /// Makes a matcher for the given text.
    fn new(needle: &str, case_sensitive: bool, whole_word: bool) -> Self {
        Matcher {
            needle: needle.to_owned(),
            lower: needle.to_lowercase(),
            case_sensitive,
            whole_word,
        }
    }

    /// Whether the line holds the text.
    fn finds(&self, line: &str) -> bool {
        if self.case_sensitive {
            self.holds_the_text(line, &self.needle)
        } else {
            // The line is folded before it is looked at: the text that is
            // searched for is the folded one, and the whole word is judged
            // in it too.
            let folded = line.to_lowercase();
            self.holds_the_text(&folded, &self.lower)
        }
    }

    /// Whether the text holds the needle as a whole word.
    fn holds_the_text(&self, line: &str, needle: &str) -> bool {
        if !self.whole_word {
            return line.contains(needle);
        }
        let mut from = 0;
        while let Some(index) = line[from..].find(needle) {
            let start = from + index;
            let end = start + needle.len();
            if is_whole_word(line, start, end) {
                return true;
            }
            // The matches do not overlap: the next one starts where this
            // one ended.
            from = end;
        }
        false
    }
}

/// Whether the character is part of a word.
///
/// A word is a run of letters, digits and underscores. Everything else — a
/// space, a dot, a bracket — stands between two words.
fn is_word_char(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// Whether the text between `start` and `end` is a whole word.
///
/// It is a whole word when the characters around it are not part of a word:
/// `cat` is a word in `the cat sat` and in `cat`, but not in `catalog`.
fn is_whole_word(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char)
}

/// The places of the text in a text, as byte ranges.
///
/// The rules are the ones of the search: the case of the letters does not
/// count unless it is asked for, and the text has to be a whole word when
/// that is asked for.
///
/// A text whose lower case is not the same length as the text itself has no
/// places: the places in the lower case would not be the places in the text,
/// and a change in the wrong place is worse than no change at all. That is
/// what the `None` says.
fn path_pattern(pattern: &str) -> regex::Regex {
    if !pattern.contains(['*', '?']) {
        return regex::Regex::new(&regex::escape(pattern)).expect("escaped path");
    }
    ignore::glob_pattern(pattern, true)
}

pub fn replacement_edits(
    text: &str,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
    whole_word: bool,
    regex: bool,
) -> Result<Vec<(std::ops::Range<usize>, String)>, String> {
    if !regex {
        return places_of(text, needle, case_sensitive, whole_word)
            .map(|places| {
                places
                    .into_iter()
                    .map(|(start, end)| (start..end, replacement.to_owned()))
                    .collect()
            })
            .ok_or_else(|| "大小写转换后的位置无法安全映射".to_owned());
    }
    let regex = regex::RegexBuilder::new(needle)
        .case_insensitive(!case_sensitive)
        .build()
        .map_err(|error| error.to_string())?;
    let mut edits = Vec::new();
    let mut start = 0;
    for raw_line in text.split_inclusive('\n') {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        for captures in regex.captures_iter(line) {
            let matched = captures.get(0).expect("entire match");
            if whole_word && !is_whole_word(line, matched.start(), matched.end()) {
                continue;
            }
            let mut content = String::new();
            captures.expand(replacement, &mut content);
            edits.push((start + matched.start()..start + matched.end(), content));
            if edits.len() > 20_000 {
                return Err("单个文件的替换超过 20,000 处，请缩小搜索范围".to_owned());
            }
        }
        start += raw_line.len();
    }
    Ok(edits)
}

/// The places of `needle` in `text`, as byte ranges.
///
/// The case of the letters does not count unless `case_sensitive` says so, and
/// the text has to be a whole word when that is asked for.
///
/// A case insensitive search runs over a folded copy of the text, so every
/// place it finds has to be carried back to the text it came from. The fold is
/// not always the same length as what it folds: `İ` becomes two characters and
/// `ẞ` becomes one, and the two can cancel each other out, which is why the
/// total length is not a safe test. The fold therefore records where every
/// character of the folded text starts, and a match that begins or ends inside
/// a character is dropped: a place that cannot be named in the text is not a
/// place, and a change at the wrong byte is worse than no change.
pub fn places_of(
    text: &str,
    needle: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> Option<Vec<(usize, usize)>> {
    if needle.is_empty() {
        return Some(Vec::new());
    }
    if case_sensitive {
        let places = text
            .match_indices(needle)
            .map(|(index, _)| (index, index + needle.len()))
            .collect();
        return Some(keep_the_whole_words(text, places, whole_word));
    }

    let (folded, origins) = fold_with_origins(text);
    let folded_needle: String = needle.chars().flat_map(char::to_lowercase).collect();
    if folded_needle.is_empty() {
        return Some(Vec::new());
    }
    let mut places = Vec::new();
    for (start, _) in folded.match_indices(&folded_needle) {
        let end = start + folded_needle.len();
        let (Some(start), Some(end)) = (
            origin_of(&origins, text.len(), &folded, start),
            origin_of(&origins, text.len(), &folded, end),
        ) else {
            continue;
        };
        places.push((start, end));
    }
    Some(keep_the_whole_words(text, places, whole_word))
}

/// Folds `text` to lower case and records where each folded character starts.
///
/// The pairs are `(folded byte offset, byte offset in `text`)`, in ascending
/// order of the folded offset.
fn fold_with_origins(text: &str) -> (String, Vec<(usize, usize)>) {
    let mut folded = String::with_capacity(text.len());
    let mut origins = Vec::with_capacity(text.chars().count());
    for (origin, character) in text.char_indices() {
        origins.push((folded.len(), origin));
        folded.extend(character.to_lowercase());
    }
    (folded, origins)
}

/// The byte offset in the original text of a byte offset in the folded one.
///
/// Returns `None` when the offset falls inside a character whose lower case is
/// not the same length as the character: no character of the original text
/// starts there.
fn origin_of(
    origins: &[(usize, usize)],
    original_len: usize,
    folded: &str,
    offset: usize,
) -> Option<usize> {
    if offset == folded.len() {
        return Some(original_len);
    }
    origins
        .binary_search_by_key(&offset, |(folded_at, _)| *folded_at)
        .ok()
        .map(|index| origins[index].1)
}

/// Keeps the places that are whole words.
///
/// The places are judged in the text they were found in: that text is the
/// folded one when the case does not count, and the fold does not change
/// whether a letter is part of a word.
fn keep_the_whole_words(
    text: &str,
    places: Vec<(usize, usize)>,
    whole_word: bool,
) -> Vec<(usize, usize)> {
    if !whole_word {
        return places;
    }
    places
        .into_iter()
        .filter(|(start, end)| is_whole_word(text, *start, *end))
        .collect()
}

/// Whether the bytes are a file of pictures and other things that are not text.
///
/// A zero byte is what tells a text file from a picture: a text file has
/// none in its first few kilobytes.
pub(crate) fn holds_no_text(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(BINARY_SNIFF_BYTES)];
    head.contains(&0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn include_exclude_and_ignore_rules_limit_workspace_results() {
        let root = scratch("include-exclude-ignore");
        write_file(&root.join(".gitignore"), "ignored/\n*.log\n!keep.log\n");
        write_file(&root.join("src").join("main.rs"), "needle");
        write_file(&root.join("src").join("other_test.rs"), "needle");
        write_file(&root.join("ignored").join("hidden.rs"), "needle");
        write_file(&root.join("miss.log"), "needle");
        write_file(&root.join("keep.log"), "needle");
        let results = search(
            &root,
            "needle",
            SearchOptions {
                path_filter: "**/*.rs,**/*.log,!**/*_test.rs".to_owned(),
                ..SearchOptions::default()
            },
        );
        assert_eq!(results.hits.len(), 2);
        assert!(results.hits.iter().any(|hit| hit.path.ends_with("main.rs")));
        assert!(
            results
                .hits
                .iter()
                .any(|hit| hit.path.ends_with("keep.log"))
        );
    }

    /// A directory of scratch files, empty and unique per check.
    fn scratch(name: &str) -> PathBuf {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-scratch")
            .join(name);
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).expect("the scratch directory can be created");
        directory
    }

    /// Writes a file, making the directories above it.
    fn write_file(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("the scratch directory can be created");
        }
        fs::write(path, text).expect("the scratch file can be written");
    }

    /// Writes a file and puts its time back to what it was.
    ///
    /// The size of the file is not changed: the point of it is a file that
    /// looks the same to the index although its text is not.
    fn write_file_at(path: &Path, text: &str, modified: SystemTime) {
        write_file(path, text);
        let file = fs::File::options()
            .write(true)
            .open(path)
            .expect("the scratch file can be opened");
        file.set_modified(modified)
            .expect("the time of the scratch file can be set");
    }

    #[test]
    fn search_refresh_modified_reads_only_the_notified_file() {
        let root = scratch("search-refresh-modified");
        let first = root.join("first.txt");
        let second = root.join("second.txt");
        write_file(&first, "old");
        write_file(&second, "other");
        let mut index = SearchIndex::build(&root);
        let _ = reads::take();

        write_file(&first, "new");
        write_file(&second, "new");
        assert!(index.refresh_modified(std::slice::from_ref(&first)));
        assert_eq!(reads::take(), 1);
        let results = index.search("new", SearchOptions::default());
        assert_eq!(results.hits.len(), 1);
        assert_eq!(results.hits[0].path, first);
    }

    #[test]
    fn search_reports_an_invalid_regex_before_reading_files() {
        let root = scratch("search-invalid-regex");
        write_file(&root.join("notes.txt"), "[\n");
        let results = search(
            &root,
            "[",
            SearchOptions {
                regex: true,
                ..SearchOptions::default()
            },
        );
        assert!(results.error.is_some());
        assert!(results.hits.is_empty());
        assert_eq!(results.files, 0);
    }

    #[test]
    fn the_text_is_found_in_the_files_of_the_project() {
        let root = scratch("search-finds-the-text");
        write_file(
            &root.join("notes.txt"),
            "the first line\nthe needle is here\n",
        );
        write_file(&root.join("src").join("main.rs"), "fn main() {}\n");

        let results = search(&root, "needle", SearchOptions::default());

        assert_eq!(results.hits.len(), 1);
        assert_eq!(results.hits[0].path, root.join("notes.txt"));
        assert_eq!(results.hits[0].line, 2);
        assert_eq!(results.hits[0].text, "the needle is here");
        assert_eq!(results.files, 2, "both files are read");
        assert!(!results.truncated);
    }

    #[test]
    fn the_places_are_in_the_order_of_the_files() {
        let root = scratch("search-sorts-the-places");
        write_file(&root.join("b.txt"), "the needle is here\n");
        write_file(&root.join("a.txt"), "the needle is here\n");

        let results = search(&root, "needle", SearchOptions::default());

        assert_eq!(results.hits.len(), 2);
        assert_eq!(results.hits[0].path, root.join("a.txt"));
        assert_eq!(results.hits[1].path, root.join("b.txt"));
    }

    #[test]
    fn the_line_of_a_place_is_counted_from_one() {
        let root = scratch("search-counts-the-lines");
        write_file(&root.join("a.txt"), "one\ntwo\nthree\n");

        let results = search(&root, "three", SearchOptions::default());

        assert_eq!(results.hits.len(), 1);
        assert_eq!(results.hits[0].line, 3);
    }

    #[test]
    fn the_text_is_found_in_every_root() {
        let first = scratch("search-in-first-root");
        let second = scratch("search-in-second-root");
        write_file(&first.join("a.txt"), "the needle is here\n");
        write_file(&second.join("b.txt"), "the needle is there too\n");

        let results = search_in(
            &[first.clone(), second.clone()],
            "needle",
            SearchOptions::default(),
        );

        assert_eq!(results.hits.len(), 2, "both roots are searched");
        assert!(
            results
                .hits
                .iter()
                .any(|hit| hit.path == first.join("a.txt"))
        );
        assert!(
            results
                .hits
                .iter()
                .any(|hit| hit.path == second.join("b.txt"))
        );
        assert_eq!(results.files, 2, "both files are read");
    }

    #[test]
    fn a_file_that_is_in_two_roots_is_found_once() {
        let outer = scratch("search-roots-overlap");
        let inner = outer.join("inner");
        fs::create_dir_all(&inner).unwrap();
        write_file(&inner.join("a.txt"), "the needle is here\n");

        let results = search_in(
            &[outer.clone(), inner.clone()],
            "needle",
            SearchOptions::default(),
        );

        assert_eq!(results.hits.len(), 1, "the file is found once");
        assert_eq!(results.hits[0].path, inner.join("a.txt"));
    }

    #[test]
    fn the_most_places_are_collected_in_all_the_roots() {
        let first = scratch("search-limit-first-root");
        let second = scratch("search-limit-second-root");
        write_file(&first.join("a.txt"), "needle one\nneedle two\n");
        write_file(&second.join("b.txt"), "needle three\nneedle four\n");

        let results = search_in(
            &[first, second],
            "needle",
            SearchOptions {
                max_hits: 3,
                ..SearchOptions::default()
            },
        );

        assert_eq!(results.hits.len(), 3, "the limit is for the whole search");
        assert!(results.truncated, "the search says that it stopped early");
    }

    #[test]
    fn a_root_that_is_not_there_is_skipped() {
        let root = scratch("search-in-missing-root");
        write_file(&root.join("a.txt"), "the needle is here\n");
        let missing = root.join("nowhere");

        let results = search_in(&[missing, root.clone()], "needle", SearchOptions::default());

        assert_eq!(results.hits.len(), 1, "the other root is still searched");
        assert_eq!(results.hits[0].path, root.join("a.txt"));
    }

    #[test]
    fn every_place_in_a_line_is_reported() {
        let root = scratch("search-reports-every-place");
        write_file(&root.join("a.txt"), "needle and needle again\n");

        let results = search(&root, "needle", SearchOptions::default());

        assert_eq!(results.hits.len(), 1, "a line is one place");
        assert_eq!(results.hits[0].text, "needle and needle again");
    }

    #[test]
    fn the_case_of_the_letters_does_not_count_by_default() {
        let root = scratch("search-ignores-the-case");
        write_file(&root.join("a.txt"), "The Needle is here\n");

        let results = search(&root, "needle", SearchOptions::default());

        assert_eq!(results.hits.len(), 1);
    }

    #[test]
    fn the_case_of_the_letters_counts_when_it_is_asked_for() {
        let root = scratch("search-counts-the-case");
        write_file(&root.join("a.txt"), "The Needle is here\n");

        let results = search(
            &root,
            "needle",
            SearchOptions {
                case_sensitive: true,
                ..SearchOptions::default()
            },
        );

        assert!(results.hits.is_empty(), "got {:?}", results.hits);
    }

    #[test]
    fn the_directories_of_build_products_are_not_searched() {
        let root = scratch("search-skips-the-build-products");
        write_file(&root.join("a.txt"), "the needle is here\n");
        write_file(&root.join("target").join("b.txt"), "the needle is here\n");
        write_file(
            &root.join("node_modules").join("c.txt"),
            "the needle is here\n",
        );

        let results = search(&root, "needle", SearchOptions::default());

        assert_eq!(results.hits.len(), 1, "got {:?}", results.hits);
        assert_eq!(results.hits[0].path, root.join("a.txt"));
    }

    #[test]
    fn the_repository_bookkeeping_is_not_searched() {
        let root = scratch("search-skips-the-git-directory");
        write_file(&root.join("a.txt"), "the needle is here\n");
        write_file(&root.join(".git").join("config"), "the needle is here\n");
        write_file(
            &root.join(".git").join("logs").join("HEAD"),
            "the needle is here\n",
        );

        let results = search(&root, "needle", SearchOptions::default());

        assert_eq!(results.hits.len(), 1, "got {:?}", results.hits);
        assert_eq!(results.hits[0].path, root.join("a.txt"));
    }

    #[test]
    fn the_hidden_files_are_searched() {
        let root = scratch("search-searches-the-hidden-files");
        write_file(&root.join(".github").join("ci.yml"), "the needle is here\n");

        let results = search(&root, "needle", SearchOptions::default());

        assert_eq!(results.hits.len(), 1, "got {:?}", results.hits);
    }

    #[test]
    fn a_file_that_is_not_text_is_not_read() {
        let root = scratch("search-skips-the-files-that-are-not-text");
        fs::write(
            root.join("a.bin"),
            [0x6E, 0x65, 0x65, 0x64, 0x6C, 0x65, 0x00],
        )
        .unwrap();
        write_file(&root.join("b.txt"), "the needle is here\n");

        let results = search(&root, "needle", SearchOptions::default());

        assert_eq!(results.hits.len(), 1, "got {:?}", results.hits);
        assert_eq!(results.hits[0].path, root.join("b.txt"));
        assert_eq!(results.files, 1, "only the text file is read");
    }

    #[test]
    fn a_file_that_is_not_utf8_is_not_read() {
        let root = scratch("search-skips-the-files-that-are-not-utf8");
        fs::write(root.join("a.txt"), [0xFF, 0xFE, 0x6E, 0x65, 0x65, 0x64]).unwrap();

        let results = search(&root, "needle", SearchOptions::default());

        assert!(results.hits.is_empty(), "got {:?}", results.hits);
        assert_eq!(results.files, 0);
    }

    #[test]
    fn there_is_nothing_when_the_text_is_not_there() {
        let root = scratch("search-finds-nothing");
        write_file(&root.join("a.txt"), "something else\n");

        let results = search(&root, "needle", SearchOptions::default());

        assert!(results.hits.is_empty());
        assert_eq!(results.files, 1, "the file is still read");
    }

    #[test]
    fn an_empty_text_is_not_looked_for() {
        let root = scratch("search-of-nothing");
        write_file(&root.join("a.txt"), "the needle is here\n");

        let results = search(&root, "", SearchOptions::default());

        assert!(results.hits.is_empty());
        assert_eq!(results.files, 0, "nothing is read");
    }

    #[test]
    fn the_number_of_places_is_capped() {
        let root = scratch("search-caps-the-places");
        let mut text = String::new();
        for _ in 0..10 {
            text.push_str("the needle is here\n");
        }
        write_file(&root.join("a.txt"), &text);

        let results = search(
            &root,
            "needle",
            SearchOptions {
                max_hits: 3,
                ..SearchOptions::default()
            },
        );

        assert_eq!(results.hits.len(), 3);
        assert!(results.truncated, "the search says that it stopped early");
    }

    #[test]
    fn the_places_of_the_text_are_its_own_places() {
        let text = "the needle is here and the needle is there";
        let places = places_of(text, "needle", true, false).expect("the text can be looked at");
        assert_eq!(places.len(), 2);
        assert_eq!(&text[places[0].0..places[0].1], "needle");
        assert_eq!(&text[places[1].0..places[1].1], "needle");
        // The second place is after the first one.
        assert!(places[1].0 > places[0].1);
    }

    #[test]
    fn the_case_of_the_letters_does_not_count_when_it_is_not_asked_for() {
        let text = "Needle and needle";
        let places = places_of(text, "needle", false, false).expect("the text can be looked at");
        assert_eq!(places.len(), 2);
        assert_eq!(&text[places[0].0..places[0].1], "Needle");
    }

    #[test]
    fn a_letter_whose_lower_case_is_longer_keeps_the_places_around_it() {
        // The lower case of this letter is longer than the letter itself, so
        // the offsets of the folded text are not the offsets of the text.
        let text = "\u{0130}needle";
        let places = places_of(text, "needle", false, false).expect("the text can be looked at");
        assert_eq!(places, vec![(2, 8)]);
        assert_eq!(&text[places[0].0..places[0].1], "needle");
        // The exact case never folds, so it is safe as it always was.
        assert!(places_of(text, "needle", true, false).is_some());
    }

    #[test]
    fn a_fold_that_grows_and_shrinks_by_the_same_amount_keeps_the_places() {
        // `İ` makes the folded text one byte longer and `ẞ` one byte shorter:
        // the two lengths are equal although no offset is. Equal lengths used
        // to be taken as proof that the offsets line up, and the place of the
        // word was then read from the wrong bytes.
        let text = "\u{0130}needle\u{1E9E}";
        assert_eq!(
            text.to_lowercase().len(),
            text.len(),
            "the lengths cancel each other out"
        );
        let places = places_of(text, "needle", false, false).expect("the text can be looked at");
        assert_eq!(places.len(), 1);
        assert_eq!(&text[places[0].0..places[0].1], "needle");
    }

    #[test]
    fn a_match_that_begins_inside_a_folded_character_is_dropped() {
        // `İ` folds to `i` and a combining dot. A search for `i` finds the
        // first half of a character that is not `i` at all, and there is no
        // byte of the text where that place begins.
        let text = "\u{0130}";
        let places = places_of(text, "i", false, false).expect("the text can be looked at");
        assert!(places.is_empty());
    }

    #[test]
    fn there_are_no_places_in_an_empty_text() {
        let places = places_of("anything", "", true, false).expect("the text can be looked at");
        assert!(places.is_empty());
    }

    #[test]
    fn the_text_has_to_be_a_whole_word_when_it_is_asked_for() {
        let text = "cat and catalog and cat.";
        let places = places_of(text, "cat", true, true).expect("the text can be looked at");
        assert_eq!(places.len(), 2);
        assert_eq!(&text[places[0].0..places[0].1], "cat");
        assert_eq!(&text[places[1].0..places[1].1], "cat");
        // The word inside "catalog" is not a whole word.
        assert!(!text[places[0].0..places[0].1].contains("catalog"));
    }

    #[test]
    fn a_letter_next_to_the_text_makes_it_not_a_whole_word() {
        let text = "cats";
        let places = places_of(text, "cat", true, true).expect("the text can be looked at");
        assert!(places.is_empty(), "got {places:?}");
        // Without the whole word rule it is found.
        let places = places_of(text, "cat", true, false).expect("the text can be looked at");
        assert_eq!(places.len(), 1);
    }

    #[test]
    fn the_whole_word_is_judged_in_the_folded_text() {
        let text = "Cat and catalog";
        let places = places_of(text, "cat", false, true).expect("the text can be looked at");
        assert_eq!(places.len(), 1);
        assert_eq!(&text[places[0].0..places[0].1], "Cat");
    }

    #[test]
    fn the_search_finds_the_text_as_a_whole_word_when_it_is_asked_for() {
        let root = scratch("search-finds-the-whole-word");
        write_file(&root.join("a.txt"), "the cat sat\nthe catalog is here\n");

        let results = search(&root, "cat", SearchOptions::default());
        assert_eq!(
            results.hits.len(),
            2,
            "without the rule both lines are found"
        );

        let results = search(
            &root,
            "cat",
            SearchOptions {
                whole_word: true,
                ..SearchOptions::default()
            },
        );
        assert_eq!(results.hits.len(), 1, "only the whole word is found");
        assert_eq!(results.hits[0].text, "the cat sat");
    }

    #[test]
    fn the_search_counts_the_case_when_it_is_asked_for() {
        let root = scratch("search-counts-the-case-in-the-words");
        write_file(&root.join("a.txt"), "the Cat sat\nthe cat sat\n");

        let results = search(
            &root,
            "cat",
            SearchOptions {
                case_sensitive: true,
                ..SearchOptions::default()
            },
        );

        assert_eq!(results.hits.len(), 1);
        assert_eq!(results.hits[0].text, "the cat sat");
    }

    #[test]
    fn the_index_reads_the_files_only_once() {
        let root = scratch("index-reads-the-files-once");
        write_file(&root.join("a.txt"), "the needle is here\n");
        write_file(&root.join("b.txt"), "nothing to see here\n");

        let plain = search(&root, "needle", SearchOptions::default());
        assert_eq!(reads::take(), 2, "the plain search reads every file");

        let index = SearchIndex::build(&root);
        assert_eq!(reads::take(), 2, "the index reads every file once");

        let first = index.search("needle", SearchOptions::default());
        assert_eq!(reads::take(), 0, "a search over the index reads nothing");
        assert_eq!(first.hits, plain.hits, "the same places are found");

        let second = index.search("needle", SearchOptions::default());
        assert_eq!(reads::take(), 0, "the second search reads nothing either");
        assert_eq!(second.hits, first.hits);
    }

    #[test]
    fn a_file_whose_time_and_size_are_the_same_is_not_read_again() {
        let root = scratch("index-same-time-and-size");
        let path = root.join("a.txt");
        write_file(&path, "needle one\n");
        let modified = fs::metadata(&path)
            .expect("the scratch file can be read")
            .modified()
            .expect("the scratch file has a time");

        let mut index = SearchIndex::build(&root);
        let _ = reads::take();

        // The text of the file changes, but its time and its size do not:
        // the index has nothing to tell the two apart by, so the file is
        // left alone.
        write_file_at(&path, "needle two\n", modified);
        let changes = index.refresh();

        assert_eq!(changes.read, 0, "the file is not read again");
        assert_eq!(changes.unchanged, 1);
        let results = index.search("needle", SearchOptions::default());
        assert_eq!(results.hits.len(), 1);
        assert_eq!(
            results.hits[0].text, "needle one",
            "the text the index holds is the text it read"
        );
    }

    #[test]
    fn a_file_that_changed_is_read_again() {
        let root = scratch("index-changed-file");
        let path = root.join("a.txt");
        write_file(&path, "needle one\n");

        let mut index = SearchIndex::build(&root);
        let _ = reads::take();

        // The file grows, so its size says that it changed.
        write_file(&path, "needle one\nneedle two is here\n");
        let changes = index.refresh();

        assert_eq!(changes.read, 1, "the file is read again");
        assert_eq!(changes.unchanged, 0);
        let results = index.search("needle", SearchOptions::default());
        assert_eq!(
            results.hits.len(),
            2,
            "the text the index holds is the new text"
        );
    }

    #[test]
    fn a_file_that_was_deleted_is_not_in_the_results() {
        let root = scratch("index-deleted-file");
        let path = root.join("a.txt");
        write_file(&path, "the needle is here\n");

        let mut index = SearchIndex::build(&root);
        assert_eq!(
            index.search("needle", SearchOptions::default()).hits.len(),
            1
        );

        fs::remove_file(&path).expect("the scratch file can be deleted");
        let changes = index.refresh();

        assert_eq!(changes.removed, 1);
        assert_eq!(index.len(), 0);
        let results = index.search("needle", SearchOptions::default());
        assert!(results.hits.is_empty(), "got {:?}", results.hits);
        assert_eq!(results.files, 0);
    }

    #[test]
    fn a_file_that_was_added_is_in_the_results() {
        let root = scratch("index-added-file");
        write_file(&root.join("a.txt"), "the needle is here\n");

        let mut index = SearchIndex::build(&root);
        let _ = reads::take();

        write_file(&root.join("b.txt"), "the needle is there too\n");
        let changes = index.refresh();

        assert_eq!(changes.added, 1);
        assert_eq!(changes.read, 1, "the new file is read");
        assert_eq!(changes.unchanged, 1, "the old file is left alone");
        let results = index.search("needle", SearchOptions::default());
        assert_eq!(results.hits.len(), 2);
    }

    #[test]
    fn the_index_that_was_written_is_read_back() {
        let root = scratch("index-written-and-read-back");
        write_file(&root.join("a.txt"), "the needle is here\n");
        write_file(&root.join("src").join("main.rs"), "fn main() {}\n");
        let index = SearchIndex::build(&root);
        let _ = reads::take();

        // The file of the index is written beside the project, not in it:
        // it is not a file of the project.
        let cache = root.with_extension("index");
        index.save(&cache).expect("the index can be written");

        let mut read_back = SearchIndex::load(&cache).expect("the index can be read back");
        assert_eq!(read_back.len(), index.len());
        assert_eq!(read_back.roots(), index.roots());
        assert_eq!(reads::take(), 0, "reading the index reads no file");

        // The text of the files is not in the file, so it is read when the
        // index is refreshed.
        let changes = read_back.refresh_known();
        assert_eq!(changes.read, 2, "the files are read");
        let results = read_back.search("needle", SearchOptions::default());
        assert_eq!(results.hits.len(), 1);
        assert_eq!(results.hits[0].path, root.join("a.txt"));
    }

    #[test]
    fn the_text_of_the_files_is_not_written_to_the_disk() {
        let root = scratch("index-keeps-the-text-in-memory");
        write_file(&root.join("a.txt"), "the needle is here\n");
        let index = SearchIndex::build(&root);

        let cache = root.with_extension("index");
        index.save(&cache).expect("the index can be written");

        let written = fs::read_to_string(&cache).expect("the index can be read");
        assert!(
            !written.contains("needle"),
            "the text of the files stays in memory, got {written}"
        );
        assert!(
            written.contains("a.txt"),
            "the list of the files is written, got {written}"
        );
    }

    #[test]
    fn a_damaged_index_file_is_an_error() {
        let root = scratch("index-damaged");
        let cache = root.with_extension("index");

        fs::write(&cache, "this is not an index\n").expect("the file can be written");
        let error = SearchIndex::load(&cache).expect_err("a file that is not an index is an error");
        assert!(
            matches!(error, SearchIndexError::NotAnIndex { .. }),
            "got {error:?}"
        );

        fs::write(&cache, "codeweaver-search-index 2\n").expect("the file can be written");
        let error = SearchIndex::load(&cache).expect_err("an index of another version is an error");
        assert!(
            matches!(error, SearchIndexError::WrongVersion { .. }),
            "got {error:?}"
        );

        fs::write(&cache, "codeweaver-search-index 1\nfile\t0\tonly-half\n")
            .expect("the file can be written");
        let error =
            SearchIndex::load(&cache).expect_err("an index that is cut in half is an error");
        assert!(
            matches!(error, SearchIndexError::Damaged { .. }),
            "got {error:?}"
        );

        fs::write(
            &cache,
            "codeweaver-search-index 1\nfile\t0\t../outside.txt\t0\t0\n",
        )
        .expect("the file can be written");
        let error = SearchIndex::load(&cache).expect_err("a path that leaves the root is an error");
        assert!(
            matches!(error, SearchIndexError::Damaged { .. }),
            "got {error:?}"
        );
    }

    #[test]
    fn the_index_finds_the_same_places_as_the_plain_search() {
        let root = scratch("index-same-as-plain-search");
        write_file(
            &root.join("a.txt"),
            "the needle is here\nand needle again\n",
        );
        write_file(&root.join("src").join("main.rs"), "fn needle() {}\n");
        write_file(&root.join("other.txt"), "nothing here\n");

        let plain = search(&root, "needle", SearchOptions::default());
        let index = SearchIndex::build(&root);
        let over_index = index.search("needle", SearchOptions::default());

        assert_eq!(over_index.hits, plain.hits, "the same places are found");
        assert_eq!(over_index.files, plain.files);
    }

    #[test]
    fn the_filter_of_a_search_is_matched_against_the_path_of_the_file() {
        let root = scratch("index-path-filter");
        write_file(&root.join("a.txt"), "the needle is here\n");
        write_file(
            &root.join("src").join("main.rs"),
            "the needle is here too\n",
        );

        let index = SearchIndex::build(&root);
        let results = index.search(
            "needle",
            SearchOptions {
                path_filter: "**/*.rs".to_owned(),
                ..SearchOptions::default()
            },
        );

        assert_eq!(results.hits.len(), 1);
        assert!(results.hits[0].path.ends_with("main.rs"));
        assert_eq!(
            results.files, 1,
            "only the file that is looked at is counted"
        );
    }

    #[test]
    fn a_file_that_is_not_text_is_not_searched_by_the_index() {
        let root = scratch("index-skips-the-files-that-are-not-text");
        fs::write(
            root.join("a.bin"),
            [0x6E, 0x65, 0x65, 0x64, 0x6C, 0x65, 0x00],
        )
        .expect("the scratch file can be written");
        write_file(&root.join("b.txt"), "the needle is here\n");

        let index = SearchIndex::build(&root);
        let results = index.search("needle", SearchOptions::default());

        assert_eq!(results.hits.len(), 1);
        assert_eq!(results.hits[0].path, root.join("b.txt"));
        assert_eq!(results.files, 1, "only the text file is looked at");
    }

    #[test]
    fn the_files_of_two_roots_are_in_one_index() {
        let first = scratch("index-first-root");
        let second = scratch("index-second-root");
        write_file(&first.join("a.txt"), "the needle is here\n");
        write_file(&second.join("b.txt"), "the needle is there too\n");

        let index = SearchIndex::build_in(&[first.clone(), second.clone()]);
        let results = index.search("needle", SearchOptions::default());

        assert_eq!(results.hits.len(), 2, "both roots are searched");
        assert_eq!(results.files, 2);
        assert!(
            results
                .hits
                .iter()
                .any(|hit| hit.path == first.join("a.txt"))
        );
        assert!(
            results
                .hits
                .iter()
                .any(|hit| hit.path == second.join("b.txt"))
        );
    }
}
