//! The index of the project in vectors.
//!
//! The index holds the project as blocks of code with a vector each. A
//! question is turned into a vector too, and the blocks that are nearest to
//! it are the ones that answer the question.
//!
//! Three things make this index cheap enough to keep:
//!
//! - **the blocks are bounded**: a file is cut into blocks of a fixed number
//!   of lines, and a line that says something important is not cut in half
//!   between two blocks, because the blocks overlap;
//! - **the vectors are made once**: a file that did not change keeps the
//!   vectors it had, and only the files that changed are read and turned
//!   into vectors again;
//! - **the index is written down**: the vectors of a project are expensive
//!   to make and cheap to keep, so they are put in a file of their own.
//!
//! The vectors themselves come from a backend
//! ([`codeweaver_inference`](../../inference/src/lib.rs)): the question of
//! where the model runs is not the business of the index.

use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

use codeweaver_inference::{EmbedRequest, EmbeddingBackend, closeness};

use crate::{
    ignore::{self, IgnoreRules},
    search::{MAX_FILE_SIZE, SearchHit},
    tree,
    worktree::Worktree,
};

/// How many lines a block of code holds.
pub const CHUNK_LINES: usize = 40;

/// How many lines a block moves down the file before the next one begins.
///
/// The blocks overlap, so that a line that says something important is not
/// cut in half between two blocks.
pub const CHUNK_STRIDE: usize = 30;

/// The most blocks that are collected for one question.
pub const MAX_HITS: usize = 200;

/// The name at the beginning of an index that was written down.
const MAGIC: &[u8; 8] = b"CWSEMIDX";

/// The name of the file the index of a project is written to.
///
/// It is a file of its own inside the folder the cache of the project is
/// kept in ([`crate::cache`]).
pub const THE_FILE: &str = "semantic.index";

/// The version of the format of an index that was written down.
const VERSION: u32 = 2;

/// One block of code the index holds.
#[derive(Clone, Debug, PartialEq)]
pub struct SemanticChunk {
    /// The file the block is in.
    pub path: PathBuf,
    /// The first line of the block, counted from one.
    pub start_line: usize,
    /// The last line of the block, counted from one.
    pub end_line: usize,
    /// The first line of the block that says something, for the list.
    pub summary: String,
    /// The vector of the block.
    pub vector: Vec<f32>,
}

/// What the index holds about one file.
#[derive(Clone, Debug, PartialEq)]
struct FileEntry {
    /// How big the file is, so that a change is noticed.
    len: u64,
    /// When the file was changed, so that a change is noticed.
    modified: Option<SystemTime>,
    /// The blocks of the file.
    chunks: Vec<SemanticChunk>,
}

/// What a refresh of the index changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SemanticChanges {
    /// The files that were read again.
    pub read: usize,
    /// The files that were left alone.
    pub kept: usize,
    /// The blocks that were made.
    pub chunks: usize,
}

/// The index of a project, in vectors.
#[derive(Clone, Debug, Default)]
pub struct SemanticIndex {
    /// The blocks, by file.
    files: HashMap<PathBuf, FileEntry>,
    /// The roots the index was made of.
    roots: Vec<PathBuf>,
    /// How many numbers a vector has.
    dimensions: usize,
    /// The name of the backend that made the vectors.
    backend: String,
    /// How many tokens were turned into vectors.
    ///
    /// It is the size of the work that was done, and it is written down with
    /// the work ([ADR-0013] §6). It is not the number the model counts: it is
    /// the number of the token index of the editor, which is the same every
    /// time.
    tokens: usize,
}

impl SemanticIndex {
    /// An index that holds nothing.
    pub fn new(backend: &dyn EmbeddingBackend) -> Self {
        Self {
            files: HashMap::new(),
            roots: Vec::new(),
            dimensions: backend.dimensions(),
            backend: backend.name().to_owned(),
            tokens: 0,
        }
    }

    /// Builds the index of the project.
    ///
    /// The whole project is read and every block of it is turned into a
    /// vector. It takes a while, and it is done on a thread of its own.
    pub fn build(roots: &[PathBuf], backend: &dyn EmbeddingBackend) -> Self {
        let mut index = Self::new(backend);
        index.roots = roots.to_vec();
        index.read_the_files(roots, backend, true, None);
        index
    }

    /// Builds the index of the project, asking before every file whether the
    /// work may go now.
    ///
    /// The gate is the scheduler of the device: the background layer has a
    /// share of the frame, and an index of a whole project must not take it.
    /// The gate is asked before every file, so the work is cut into pieces
    /// that fit between the frames.
    ///
    /// A gate that says no ends the building: the files that were not read
    /// are read by the next [`SemanticIndex::refresh`], and an index that is
    /// a little behind is better than a frame that is late.
    pub fn build_with_gate(
        roots: &[PathBuf],
        backend: &dyn EmbeddingBackend,
        gate: &mut dyn FnMut() -> bool,
    ) -> Self {
        let mut index = Self::new(backend);
        index.roots = roots.to_vec();
        index.read_the_files(roots, backend, true, Some(gate));
        index
    }

    /// Reads the files that changed and leaves the rest alone.
    ///
    /// A file whose size and time are the same as they were is not read
    /// again, and its vectors are kept: that is the whole point of the
    /// index.
    pub fn refresh(
        &mut self,
        roots: &[PathBuf],
        backend: &dyn EmbeddingBackend,
    ) -> SemanticChanges {
        self.refresh_with_gate(roots, backend, &mut || true)
    }

    /// Reads the files that changed and leaves the rest alone, asking before
    /// every file whether the work may go now.
    ///
    /// The gate is the scheduler of the device: the background layer has a
    /// share of the frame, and the files that changed must not take it.
    pub fn refresh_with_gate(
        &mut self,
        roots: &[PathBuf],
        backend: &dyn EmbeddingBackend,
        gate: &mut dyn FnMut() -> bool,
    ) -> SemanticChanges {
        // An index of another model is of no use here: the vectors of one
        // model cannot be compared with the question of another.
        let other_model = backend.dimensions() > 0 && self.dimensions != backend.dimensions();
        if self.roots != roots || other_model {
            // An index of another project is of no use here.
            *self = Self::new(backend);
            self.roots = roots.to_vec();
            self.read_the_files(roots, backend, true, Some(gate));
            return SemanticChanges {
                read: self.files.len(),
                kept: 0,
                chunks: self.chunks(),
            };
        }
        self.read_the_files(roots, backend, false, Some(gate))
    }

    /// The places that are nearest to the vector.
    ///
    /// The places are the ones that are closest, and the score says how
    /// close: one is the same text, and less than one is not.
    pub fn search(&self, query: &[f32], limit: usize) -> Vec<SearchHit> {
        let mut scored: Vec<(f32, &SemanticChunk)> = Vec::new();
        for entry in self.files.values() {
            for chunk in &entry.chunks {
                if chunk.vector.len() != query.len() {
                    // A vector of another size is of another model, and it
                    // cannot be compared with this one.
                    continue;
                }
                scored.push((closeness(query, &chunk.vector), chunk));
            }
        }
        // The nearest first; the ones that are equally near are in the order
        // they were found, so that the list does not jump around.
        scored.sort_by(|left, right| {
            right
                .0
                .partial_cmp(&left.0)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        scored
            .into_iter()
            .take(limit)
            .map(|(score, chunk)| SearchHit {
                path: chunk.path.clone(),
                line: chunk.start_line,
                text: chunk.summary.clone(),
                end_line: Some(chunk.end_line),
                score: Some((score * 100.0).round() as i32),
            })
            .collect()
    }

    /// How many blocks the index holds.
    pub fn chunks(&self) -> usize {
        self.files.values().map(|entry| entry.chunks.len()).sum()
    }

    /// How many files the index holds.
    pub fn files(&self) -> usize {
        self.files.len()
    }

    /// How many numbers a vector has.
    pub fn dimensions(&self) -> usize {
        self.dimensions
    }

    /// The name of the backend that made the vectors.
    pub fn backend(&self) -> &str {
        &self.backend
    }

    /// How many tokens were turned into vectors.
    ///
    /// It is the size of the work that was done, and it is what the
    /// telemetry writes down with the work ([ADR-0013] §6).
    pub fn tokens(&self) -> usize {
        self.tokens
    }

    /// The roots the index was made of.
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Writes the index to a file.
    ///
    /// The bytes are written to a file of their own first and then put in
    /// place, so that a reader never finds half an index: half an index is
    /// an index that cannot be read.
    pub fn save_to(&self, path: &Path) -> Result<(), SemanticIndexError> {
        // The folder of the file may not be there yet: the cache of a
        // project is kept in a folder of its own, and that folder is made
        // when the index is written down.
        if let Some(folder) = path.parent()
            && !folder.as_os_str().is_empty()
            && let Err(source) = fs::create_dir_all(folder)
        {
            return Err(SemanticIndexError::Write {
                path: folder.to_path_buf(),
                source,
            });
        }
        let temporary = temporary_path(path);
        let bytes = self.as_bytes();
        let mut file =
            fs::File::create(&temporary).map_err(|source| SemanticIndexError::Write {
                path: temporary.clone(),
                source,
            })?;
        if let Err(source) = file.write_all(&bytes) {
            let _ = fs::remove_file(&temporary);
            return Err(SemanticIndexError::Write {
                path: temporary,
                source,
            });
        }
        if let Err(source) = fs::rename(&temporary, path) {
            let _ = fs::remove_file(&temporary);
            return Err(SemanticIndexError::Write {
                path: path.to_path_buf(),
                source,
            });
        }
        Ok(())
    }

    /// Reads an index from a file.
    ///
    /// A file that is not an index is an error and not an empty index: an
    /// index without blocks would say that the project has none, and the
    /// person looking for code would be told that there is none.
    pub fn load_from(path: &Path) -> Result<Self, SemanticIndexError> {
        let mut bytes = Vec::new();
        fs::File::open(path)
            .and_then(|mut file| file.read_to_end(&mut bytes))
            .map_err(|source| SemanticIndexError::Read {
                path: path.to_path_buf(),
                source,
            })?;
        Self::from_bytes(path, &bytes)
    }

    /// The index as the bytes that are written to a file.
    ///
    /// Every number is written as eight bytes, so that the file can be read
    /// without knowing how big a number was meant to be.
    fn as_bytes(&self) -> Vec<u8> {
        let mut bytes: Vec<u8> = Vec::new();
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&(VERSION as u64).to_le_bytes());
        bytes.extend_from_slice(&(self.dimensions as u64).to_le_bytes());
        bytes.extend_from_slice(&(self.tokens as u64).to_le_bytes());
        bytes.extend_from_slice(&(self.backend.len() as u64).to_le_bytes());
        bytes.extend_from_slice(self.backend.as_bytes());
        bytes.extend_from_slice(&(self.roots.len() as u64).to_le_bytes());
        for root in &self.roots {
            bytes.extend_from_slice(&(root.to_string_lossy().len() as u64).to_le_bytes());
            bytes.extend_from_slice(root.to_string_lossy().as_bytes());
        }
        // The files are written in the order of their paths, so that the
        // same index is written the same way twice.
        let mut files: Vec<(&PathBuf, &FileEntry)> = self.files.iter().collect();
        files.sort_by(|left, right| left.0.cmp(right.0));
        bytes.extend_from_slice(&(files.len() as u64).to_le_bytes());
        for (path, entry) in files {
            let name = path.to_string_lossy();
            bytes.extend_from_slice(&(name.len() as u64).to_le_bytes());
            bytes.extend_from_slice(name.as_bytes());
            bytes.extend_from_slice(&entry.len.to_le_bytes());
            let (seconds, nanos) = split_time(entry.modified);
            bytes.extend_from_slice(&(seconds as u64).to_le_bytes());
            bytes.extend_from_slice(&(nanos as u64).to_le_bytes());
            bytes.extend_from_slice(&(entry.chunks.len() as u64).to_le_bytes());
            for chunk in &entry.chunks {
                bytes.extend_from_slice(&(chunk.start_line as u64).to_le_bytes());
                bytes.extend_from_slice(&(chunk.end_line as u64).to_le_bytes());
                bytes.extend_from_slice(&(chunk.summary.len() as u64).to_le_bytes());
                bytes.extend_from_slice(chunk.summary.as_bytes());
                for value in &chunk.vector {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
            }
        }
        bytes
    }

    /// Reads an index out of bytes.
    fn from_bytes(path: &Path, bytes: &[u8]) -> Result<Self, SemanticIndexError> {
        let mut reader = Reader { bytes, at: 0 };
        if reader.take(MAGIC.len())? != MAGIC {
            return Err(damaged(path, "它不是以索引的名字开头"));
        }
        let version = reader.number()? as u32;
        if version != VERSION {
            return Err(damaged(path, "它是另一个版本的索引"));
        }
        let dimensions = reader.number()? as u32;
        let tokens = reader.number()? as usize;
        let backend = reader.text()?;
        let roots = reader.number()? as u32;
        let mut root_paths = Vec::new();
        for _ in 0..roots {
            root_paths.push(PathBuf::from(reader.text()?));
        }
        let count = reader.number()? as u32;
        let mut files: HashMap<PathBuf, FileEntry> = HashMap::new();
        for _ in 0..count {
            let path_of_file = PathBuf::from(reader.text()?);
            let len = reader.number()?;
            let seconds = reader.number()? as i64;
            let nanos = reader.number()? as u32;
            let chunk_count = reader.number()? as u32;
            let mut chunks = Vec::new();
            for _ in 0..chunk_count {
                let start_line = reader.number()? as u32;
                let end_line = reader.number()? as u32;
                let summary = reader.text()?;
                let mut vector = Vec::with_capacity(dimensions as usize);
                for _ in 0..dimensions {
                    vector.push(reader.float()?);
                }
                chunks.push(SemanticChunk {
                    path: path_of_file.clone(),
                    start_line: start_line as usize,
                    end_line: end_line as usize,
                    summary,
                    vector,
                });
            }
            files.insert(
                path_of_file,
                FileEntry {
                    len,
                    modified: join_time(seconds, nanos),
                    chunks,
                },
            );
        }
        Ok(Self {
            files,
            roots: root_paths,
            dimensions: dimensions as usize,
            backend,
            tokens,
        })
    }

    /// Reads the files of the project and turns the new ones into vectors.
    fn read_the_files(
        &mut self,
        roots: &[PathBuf],
        backend: &dyn EmbeddingBackend,
        all: bool,
        mut gate: Option<&mut dyn FnMut() -> bool>,
    ) -> SemanticChanges {
        let worktree = Worktree::default();
        let mut changes = SemanticChanges::default();
        let files = files_of(roots, &worktree);
        let mut wanted: HashMap<PathBuf, (u64, Option<SystemTime>)> = HashMap::new();
        for path in &files {
            let Ok(metadata) = fs::metadata(path) else {
                continue;
            };
            wanted.insert(path.clone(), (metadata.len(), metadata.modified().ok()));
        }
        // The files that are not there any more are forgotten.
        let gone: Vec<PathBuf> = self
            .files
            .keys()
            .filter(|path| !wanted.contains_key(*path))
            .cloned()
            .collect();
        for path in gone {
            self.files.remove(&path);
        }
        for (path, (len, modified)) in wanted {
            // The device is asked before every file: the background layer
            // has a share of the frame, and a file that is read and turned
            // into vectors is a piece of work.
            if let Some(gate) = gate.as_deref_mut()
                && !gate()
            {
                break;
            }
            let known = self.files.get(&path);
            let unchanged =
                known.is_some_and(|entry| entry.len == len && entry.modified == modified);
            if unchanged && !all {
                changes.kept += 1;
                continue;
            }
            let (chunks, tokens) = chunks_of(&path, backend);
            changes.chunks += chunks.len();
            changes.read += 1;
            self.tokens += tokens;
            // The size of the vectors is what the vectors are, and not what
            // the backend says it makes: a backend that does not know yet
            // (one that asks a server) says zero, and the vectors of the
            // blocks are the ones that know.
            if let Some(first) = chunks.first() {
                self.dimensions = first.vector.len();
            }
            self.files.insert(
                path,
                FileEntry {
                    len,
                    modified,
                    chunks,
                },
            );
        }
        changes
    }
}

/// The files of the project that are worth indexing.
///
/// The files that the project keeps out are not read, and neither are the
/// files that are too big or hold no text: a picture of two megabytes is
/// not code, and the model would not learn anything from it.
fn files_of(roots: &[PathBuf], worktree: &Worktree) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    for root in roots {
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
                let relative = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                if metadata.is_dir() {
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
                files.push(path);
            }
        }
    }
    files.sort();
    files.dedup();
    files
}

/// The blocks of a file, with their vectors, and how many tokens they were.
///
/// The tokens are the size of the work that was done: they are written down
/// with the work ([ADR-0013] §6).
fn chunks_of(path: &Path, backend: &dyn EmbeddingBackend) -> (Vec<SemanticChunk>, usize) {
    let Ok(bytes) = fs::read(path) else {
        return (Vec::new(), 0);
    };
    if crate::search::holds_no_text(&bytes) {
        return (Vec::new(), 0);
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return (Vec::new(), 0);
    };
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return (Vec::new(), 0);
    }
    let mut blocks: Vec<(usize, usize, String)> = Vec::new();
    let mut first = 0usize;
    while first < lines.len() {
        let last = (first + CHUNK_LINES).min(lines.len());
        let summary = lines[first..last]
            .iter()
            .map(|line| line.trim())
            .find(|line| !line.is_empty())
            .unwrap_or("")
            .chars()
            .take(120)
            .collect::<String>();
        blocks.push((first + 1, last, summary));
        if last >= lines.len() {
            break;
        }
        first += CHUNK_STRIDE;
    }
    if blocks.is_empty() {
        return (Vec::new(), 0);
    }
    let texts: Vec<String> = blocks
        .iter()
        .map(|(start, last, _)| lines[(*start - 1)..*last].join("\n"))
        .collect();
    // How many tokens the work was worth: the size of the text that was
    // turned into vectors.
    let tokens: usize = texts
        .iter()
        .map(|text| codeweaver_text::token_count(text))
        .sum();
    let request = EmbedRequest {
        texts: texts.clone(),
    };
    let Ok(batch) = backend.embed(&request) else {
        // A backend that cannot answer leaves the file unindexed: the file
        // is read again the next time, and the index is not wrong.
        return (Vec::new(), 0);
    };
    let mut chunks: Vec<SemanticChunk> = Vec::new();
    for (index, (start, last, summary)) in blocks.into_iter().enumerate() {
        let Some(vector) = batch.vectors.get(index) else {
            break;
        };
        chunks.push(SemanticChunk {
            path: path.to_path_buf(),
            start_line: start,
            end_line: last,
            summary,
            vector: vector.clone(),
        });
    }
    (chunks, tokens)
}

/// The error of an index that cannot be written or read.
#[derive(Debug)]
pub enum SemanticIndexError {
    /// The index could not be written.
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The index could not be read.
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The file is not an index.
    Damaged { path: PathBuf, reason: String },
}

impl std::fmt::Display for SemanticIndexError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SemanticIndexError::Write { path, source } => {
                write!(formatter, "写不了索引 {}：{source}", path.display())
            }
            SemanticIndexError::Read { path, source } => {
                write!(formatter, "读不了索引 {}：{source}", path.display())
            }
            SemanticIndexError::Damaged { path, reason } => {
                write!(formatter, "索引 {} 坏了：{reason}", path.display())
            }
        }
    }
}

impl std::error::Error for SemanticIndexError {}

/// The error of an index that is damaged.
fn damaged(path: &Path, reason: impl Into<String>) -> SemanticIndexError {
    SemanticIndexError::Damaged {
        path: path.to_path_buf(),
        reason: reason.into(),
    }
}

/// The path of the file the index is written to first.
fn temporary_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

/// The time of a file as it is read back.
fn split_time(modified: Option<SystemTime>) -> (i64, u32) {
    match modified {
        None => (0, 0),
        Some(time) => match time.duration_since(SystemTime::UNIX_EPOCH) {
            Ok(since) => (since.as_secs() as i64, since.subsec_nanos()),
            Err(_) => (0, 0),
        },
    }
}

/// The time of a file as it is written down.
fn join_time(seconds: i64, nanos: u32) -> Option<SystemTime> {
    if seconds == 0 && nanos == 0 {
        return None;
    }
    SystemTime::UNIX_EPOCH.checked_add(std::time::Duration::new(seconds as u64, nanos))
}

/// A reader of the bytes of an index.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    /// The next bytes, or an error when there are not that many.
    fn take(&mut self, count: usize) -> Result<&[u8], SemanticIndexError> {
        let end = self.at + count;
        if end > self.bytes.len() {
            return Err(SemanticIndexError::Damaged {
                path: PathBuf::new(),
                reason: "索引被截断了".to_owned(),
            });
        }
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    /// The next number.
    fn number(&mut self) -> Result<u64, SemanticIndexError> {
        let bytes = self.take(8)?;
        let mut number = [0u8; 8];
        number.copy_from_slice(bytes);
        Ok(u64::from_le_bytes(number))
    }

    /// The next text.
    fn text(&mut self) -> Result<String, SemanticIndexError> {
        let length = self.number()? as usize;
        let bytes = self.take(length)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| SemanticIndexError::Damaged {
            path: PathBuf::new(),
            reason: "索引里的字不是字".to_owned(),
        })
    }

    /// The next number of a vector.
    fn float(&mut self) -> Result<f32, SemanticIndexError> {
        let bytes = self.take(4)?;
        let mut number = [0u8; 4];
        number.copy_from_slice(bytes);
        Ok(f32::from_le_bytes(number))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codeweaver_inference::LexicalBackend;

    fn a_project(name: &str) -> PathBuf {
        let root = crate::testing::scratch_dir(name);
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(
            root.join("src/main.rs"),
            "fn main() {\n    save_the_document();\n}\n\nfn save_the_document() {\n    println!(\"saved\");\n}\n",
        )
        .unwrap();
        root
    }

    #[test]
    fn a_file_is_cut_into_blocks_that_overlap() {
        let root = a_project("semantic-blocks");
        let file = root.join("src/main.rs");
        let text = (0..100)
            .map(|line| format!("line {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(&file, &text).unwrap();
        let backend = LexicalBackend::default();
        let (chunks, tokens) = chunks_of(&file, &backend);
        assert!(chunks.len() > 1);
        assert!(tokens > 0, "the blocks are worth tokens");
        assert_eq!(chunks[0].start_line, 1);
        assert_eq!(chunks[0].end_line, CHUNK_LINES);
        assert_eq!(chunks[1].start_line, CHUNK_STRIDE + 1);
        // The blocks overlap: a line is in two of them.
        assert!(chunks[1].start_line <= chunks[0].end_line);
    }

    #[test]
    fn the_index_holds_the_blocks_of_the_project() {
        let root = a_project("semantic-index");
        let backend = LexicalBackend::default();
        let index = SemanticIndex::build(std::slice::from_ref(&root), &backend);
        assert_eq!(index.files(), 1);
        assert!(index.chunks() >= 1);
        assert_eq!(index.dimensions(), backend.dimensions());
    }

    #[test]
    fn a_file_that_did_not_change_is_not_read_again() {
        let root = a_project("semantic-refresh");
        let backend = LexicalBackend::default();
        let mut index = SemanticIndex::build(std::slice::from_ref(&root), &backend);
        let changes = index.refresh(std::slice::from_ref(&root), &backend);
        assert_eq!(changes.read, 0);
        assert_eq!(changes.kept, 1);
    }

    #[test]
    fn a_file_that_changed_is_read_again() {
        let root = a_project("semantic-changed");
        let backend = LexicalBackend::default();
        let mut index = SemanticIndex::build(std::slice::from_ref(&root), &backend);
        fs::write(root.join("src/main.rs"), "fn other() {}\n").unwrap();
        let changes = index.refresh(std::slice::from_ref(&root), &backend);
        assert_eq!(changes.read, 1);
        assert_eq!(changes.kept, 0);
    }

    #[test]
    fn a_question_finds_the_block_that_is_nearest_to_it() {
        let root = a_project("semantic-search");
        fs::write(
            root.join("src/save.rs"),
            "fn save_the_document() {\n    println!(\"saved\");\n}\n",
        )
        .unwrap();
        fs::write(
            root.join("src/window.rs"),
            "fn paint_the_window() {\n    println!(\"painted\");\n}\n",
        )
        .unwrap();
        let backend = LexicalBackend::default();
        let index = SemanticIndex::build(std::slice::from_ref(&root), &backend);
        let query = backend.vector_of("saving a document to the disk");
        let hits = index.search(&query, 10);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].path, root.join("src/save.rs"));
        assert!(hits[0].score.is_some());
    }

    #[test]
    fn the_index_is_written_down_and_read_back() {
        let root = a_project("semantic-save");
        let backend = LexicalBackend::default();
        let index = SemanticIndex::build(std::slice::from_ref(&root), &backend);
        let cache = root.join("semantic.index");
        index.save_to(&cache).expect("the index is written");
        let read_back = SemanticIndex::load_from(&cache).expect("the index is read back");
        assert_eq!(read_back.files(), index.files());
        assert_eq!(read_back.chunks(), index.chunks());
        assert_eq!(read_back.dimensions(), index.dimensions());
        assert_eq!(read_back.roots(), index.roots());
        // The size of the work is kept as well: it is what the telemetry
        // writes down ([ADR-0013] §6).
        assert_eq!(read_back.tokens(), index.tokens());
    }

    #[test]
    fn the_index_says_how_many_tokens_it_was_worth() {
        let root = a_project("semantic-tokens");
        fs::write(
            root.join("src/main.rs"),
            "fn main() { println!(\"hello\"); }\n",
        )
        .unwrap();
        let backend = LexicalBackend::default();
        let index = SemanticIndex::build(std::slice::from_ref(&root), &backend);
        assert!(
            index.tokens() > 0,
            "the text that was indexed is worth tokens"
        );
    }

    #[test]
    fn a_file_that_is_not_an_index_is_an_error() {
        let root = a_project("semantic-damaged");
        let cache = root.join("semantic.index");
        fs::write(&cache, "not an index").unwrap();
        assert!(SemanticIndex::load_from(&cache).is_err());
    }

    #[test]
    fn an_index_of_another_version_is_an_error() {
        let root = a_project("semantic-version");
        let backend = LexicalBackend::default();
        let index = SemanticIndex::build(std::slice::from_ref(&root), &backend);
        let cache = root.join("semantic.index");
        index.save_to(&cache).expect("the index is written");
        let mut bytes = fs::read(&cache).unwrap();
        bytes[8] = 9;
        fs::write(&cache, &bytes).unwrap();
        assert!(SemanticIndex::load_from(&cache).is_err());
    }
}
