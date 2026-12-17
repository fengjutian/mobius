//! The symbols of a project.
//!
//! The search finds text; the index finds the things that are **defined**.
//! A project that calls `main` a hundred times has one `main` in it, and this
//! is where that one place is written down.
//!
//! The index is built from the files on the disk, so it is a snapshot: a file
//! that is changed after the index was built still has the old symbols in it.
//! That is said out loud where the index is used, not hidden.
//!
//! Three things are done with that snapshot, and each of them is here because
//! the plain one was too expensive or too blunt:
//!
//! - The names are matched **fuzzily**: the letters of what was typed have to
//!   be in the name of the symbol, in the same order, but they do not have to
//!   be next to each other. Every match is scored, so that the symbol that is
//!   most likely the one that is meant comes first.
//! - The index can be **built again** without reading the files that did not
//!   change: every file is remembered with the time it was changed and with
//!   how big it was.
//! - The index can be **written down** and read back, so that a new session
//!   does not have to read the whole project again. The file is plain text,
//!   and a file that is damaged is said to be damaged: an index that cannot
//!   be read is not an index without symbols.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mobius_syntax::{LanguageId, SymbolKind, SymbolScanner};

use crate::tree;

/// The most bytes a file may have to be read into the index.
///
/// A megabyte of source is already far past what a person reads in one
/// sitting. The same limit the highlighter uses, so that the editor is
/// consistent about the files it is willing to look at.
pub const MAX_FILE_BYTES: u64 = 1_000_000;

/// The most lines a file may have to be read into the index.
pub const MAX_FILE_LINES: usize = 50_000;

/// The most files that are read when the index is built.
pub const MAX_FILES: usize = 5_000;

/// The most symbols that are collected when the index is built.
pub const MAX_SYMBOLS: usize = 50_000;

/// The first line of the file an index is written to.
///
/// The line is what says that the file is an index and not something else:
/// a file that does not begin with it is not read at all.
const INDEX_HEADER: &str = "codeweaver-symbol-index 1";

/// The name of the file the index of a project is written to.
///
/// It is a file of its own inside the folder the cache of the project is
/// kept in ([`crate::cache`]).
pub const THE_FILE: &str = "symbol-index.txt";

/// What a matched letter is worth.
const SCORE_LETTER: u32 = 16;

/// What a matched letter is worth when it follows the one before it.
const SCORE_TOGETHER: u32 = 20;

/// What a match is worth when it starts at the front of the name.
const SCORE_FRONT: u32 = 64;

/// What a matched letter is worth when it starts a word.
const SCORE_WORD: u32 = 12;

/// What a matched letter is worth when it has the case of the query.
const SCORE_CASE: u32 = 6;

/// What every letter of the name costs, so that the shorter name comes first.
const SCORE_LENGTH: u32 = 1;

/// The most the length of a name may cost.
///
/// The length is a tiebreaker and not a rule: a name of a thousand letters
/// does not have to be worse than a short one, it only has to be no better.
const SCORE_LENGTH_LIMIT: u32 = 64;

/// One symbol of the project, and the file it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolEntry {
    /// The file the symbol is in.
    pub path: PathBuf,
    /// The name of the symbol.
    pub name: String,
    /// What the symbol is.
    pub kind: SymbolKind,
    /// The line the symbol is on, counted from one.
    pub line: usize,
    /// The column the name of the symbol starts at, counted from zero.
    pub column: usize,
    /// How deep the symbol is: a method of a class is one deeper than the
    /// class it is in.
    ///
    /// The index of a project has no tree in it, so every symbol it holds is
    /// at the top. The symbols of one file do have a tree, and this is where
    /// the shape of it is kept.
    pub depth: usize,
}

/// The symbols of a project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SymbolIndex {
    /// The symbols, in the order the files were read.
    pub entries: Vec<SymbolEntry>,
    /// How many files were read.
    pub files: usize,
    /// How many files were skipped: they are not source, or they are too
    /// big, or they are not text.
    pub skipped: usize,
    /// Whether the index stopped because there were too many files.
    pub truncated: bool,
    /// How many files were read from the disk when the index was built.
    ///
    /// The files that were not read are the ones that had not changed since
    /// the time before, and this is how many of them were looked at. An index
    /// that was read back from a file has read nothing yet.
    pub read: usize,
    /// What every file that was looked at looked like.
    ///
    /// The state of a file is what the file was when it was read, so that the
    /// next build can leave the files that have not changed alone.
    pub file_states: HashMap<PathBuf, FileState>,
}

/// A symbol that a query matched, and how good the match was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SymbolMatch {
    /// The place of the symbol in the list of entries.
    ///
    /// The place is the number of the symbol in the list, so that the caller
    /// can hold on to it without borrowing the index.
    pub place: usize,
    /// How good the match is: the bigger the number, the better.
    pub score: u32,
}

/// What the index knows about one file of the project.
///
/// The state is what the file looked like when it was read. A file whose
/// state has not changed does not have to be read again: the symbols that
/// were found in it are still the symbols of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileState {
    /// The file's length in bytes.
    pub len: u64,
    /// The file's modification time, when the file system gives one.
    ///
    /// A file system that does not say when a file was changed leaves this
    /// empty, and only the length of the file is compared then.
    pub modified: Option<SystemTime>,
    /// Whether the file was skipped instead of read.
    pub skipped: bool,
}

/// What went wrong while the index was written or read.
#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    /// The file of the index could not be read.
    #[error("could not read the index at {path}: {source}")]
    Read {
        /// The file of the index.
        path: PathBuf,
        /// What the file system said.
        #[source]
        source: std::io::Error,
    },
    /// The file of the index could not be written.
    #[error("could not write the index at {path}: {source}")]
    Write {
        /// The file of the index.
        path: PathBuf,
        /// What the file system said.
        #[source]
        source: std::io::Error,
    },
    /// The file of the index is not an index this editor can read.
    #[error("the index at {path} is damaged: {reason}")]
    Damaged {
        /// The file of the index.
        path: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
}

impl SymbolIndex {
    /// The places of the symbols whose name has the given text in it.
    ///
    /// The places are the numbers of the symbols in the list, so that the
    /// caller can hold on to them without borrowing the index.
    ///
    /// The rule is the rule of the fuzzy match: the letters of the text have
    /// to be in the name of the symbol, in the same order, but they do not
    /// have to be next to each other. The symbols that match best come
    /// first, and the case of the letters does not count.
    pub fn matching(&self, needle: &str) -> Vec<usize> {
        self.fuzzy(needle)
            .into_iter()
            .map(|found| found.place)
            .collect()
    }

    /// The symbols whose names match the query, the best match first.
    ///
    /// The query is matched fuzzily: `hlw` finds `hello_world`, because the
    /// letters of the query are in the name, in the same order. Every match
    /// is scored, and the symbols are put in the order of their scores, so
    /// that the one that is most likely the one that is meant comes first.
    /// The symbols that scored the same keep the order they have in the
    /// index, so that the list does not jump about while it is being typed.
    ///
    /// An empty query matches every symbol, in the order of the index.
    pub fn fuzzy(&self, needle: &str) -> Vec<SymbolMatch> {
        let query = needle.trim();
        if query.is_empty() {
            return (0..self.entries.len())
                .map(|place| SymbolMatch { place, score: 0 })
                .collect();
        }
        let mut found: Vec<SymbolMatch> = Vec::new();
        for (place, entry) in self.entries.iter().enumerate() {
            if let Some(score) = score_of(&entry.name, query) {
                found.push(SymbolMatch { place, score });
            }
        }
        found.sort_by_key(|found| std::cmp::Reverse(found.score));
        found
    }

    /// Builds the index again, reading only the files that changed.
    ///
    /// The files whose state has not changed keep the symbols they had, so a
    /// project that is scanned again costs only what was written since the
    /// time before. The files that are new are read, the files that are
    /// changed are read again, and the files that are gone are left out.
    ///
    /// The roots have to be the ones the index was built in: the paths of the
    /// roots are what says that two files are one file.
    pub fn refresh_in(&self, roots: &[PathBuf], options: IndexOptions) -> SymbolIndex {
        let mut index = SymbolIndex::default();
        let mut scanners: Vec<(LanguageId, SymbolScanner)> = Vec::new();
        // The symbols of the files that are not read again, grouped by the
        // file they are in.
        let mut known: HashMap<&Path, Vec<&SymbolEntry>> = HashMap::new();
        for entry in &self.entries {
            known.entry(entry.path.as_path()).or_default().push(entry);
        }
        walk_files(roots, |path, metadata| {
            if index.files >= options.max_files {
                index.truncated = true;
                return false;
            }
            let state = FileState {
                len: metadata.len(),
                modified: metadata.modified().ok(),
                skipped: false,
            };
            if let Some(previous) = self.file_states.get(path)
                && previous.len == state.len
                && previous.modified == state.modified
            {
                // The file has not changed: what was found in it is
                // still there.
                if previous.skipped {
                    index.skipped += 1;
                } else {
                    index.files += 1;
                    if let Some(entries) = known.get(path) {
                        for entry in entries {
                            index.entries.push((*entry).clone());
                        }
                    }
                }
                index.file_states.insert(path.to_path_buf(), *previous);
                if index.entries.len() >= options.max_symbols {
                    index.truncated = true;
                    return false;
                }
                return true;
            }
            // The file is new, or it has changed: it is read again.
            match symbols_of(path, metadata, &mut scanners) {
                Some(entries) => {
                    index.files += 1;
                    index.read += 1;
                    for entry in entries {
                        index.entries.push(entry);
                        if index.entries.len() >= options.max_symbols {
                            index.truncated = true;
                            return false;
                        }
                    }
                    index.file_states.insert(path.to_path_buf(), state);
                }
                None => {
                    index.skipped += 1;
                    index.file_states.insert(
                        path.to_path_buf(),
                        FileState {
                            skipped: true,
                            ..state
                        },
                    );
                }
            }
            true
        });
        index
    }

    /// Writes the index to a file.
    ///
    /// The text is written to a file of its own first and then put in place,
    /// so that a reader never finds half an index: half an index is an index
    /// that cannot be read.
    ///
    /// The path is the one of the caller: this crate knows about files on
    /// the disk and not about the folder the editor keeps its own things in.
    pub fn save_to(&self, path: &Path) -> Result<(), IndexError> {
        // The folder of the file may not be there yet: the cache of a
        // project is kept in a folder of its own, and that folder is made
        // when the index is written down.
        if let Some(folder) = path.parent()
            && !folder.as_os_str().is_empty()
            && let Err(source) = fs::create_dir_all(folder)
        {
            return Err(IndexError::Write {
                path: folder.to_path_buf(),
                source,
            });
        }
        let temporary = temporary_path(path);
        let text = self.as_text();
        if let Err(source) = fs::write(&temporary, text) {
            let _ = fs::remove_file(&temporary);
            return Err(IndexError::Write {
                path: temporary,
                source,
            });
        }
        if let Err(source) = fs::rename(&temporary, path) {
            let _ = fs::remove_file(&temporary);
            return Err(IndexError::Write {
                path: path.to_path_buf(),
                source,
            });
        }
        Ok(())
    }

    /// Reads an index from a file.
    ///
    /// A file that is not an index is an error and not an empty index: an
    /// index without symbols would say that the project has none, and the
    /// person looking for a symbol would be told that there are none.
    pub fn load_from(path: &Path) -> Result<SymbolIndex, IndexError> {
        let text = fs::read_to_string(path).map_err(|source| IndexError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        SymbolIndex::from_text(path, &text)
    }

    /// The index as the text that is written to a file.
    fn as_text(&self) -> String {
        let mut text = String::new();
        text.push_str(INDEX_HEADER);
        text.push('\n');
        text.push_str(&format!("files={}\n", self.files));
        text.push_str(&format!("skipped={}\n", self.skipped));
        text.push_str(&format!("truncated={}\n", self.truncated));
        // The files are written in the order of their paths, so that the
        // same index is written the same way twice.
        let mut files: Vec<(&PathBuf, &FileState)> = self.file_states.iter().collect();
        files.sort_by(|left, right| left.0.cmp(right.0));
        for (path, state) in files {
            text.push_str(&format!(
                "file path={} bytes={} mtime={} skipped={}\n",
                hex_of(&path.to_string_lossy()),
                state.len,
                mtime_of(state.modified),
                state.skipped
            ));
        }
        for entry in &self.entries {
            text.push_str(&format!(
                "symbol path={} name={} kind={} line={} column={} depth={}\n",
                hex_of(&entry.path.to_string_lossy()),
                hex_of(&entry.name),
                kind_tag(entry.kind),
                entry.line,
                entry.column,
                entry.depth
            ));
        }
        text
    }

    /// Reads an index out of the text of a file.
    ///
    /// The text is read strictly: a field that is not known, a number that
    /// is not a number and a name that is not written in full bytes are all
    /// reasons to say that the file is damaged.
    fn from_text(path: &Path, text: &str) -> Result<SymbolIndex, IndexError> {
        let mut lines = text.lines();
        let header = lines.next().unwrap_or_default();
        if header.trim() != INDEX_HEADER {
            return Err(damaged(path, "it does not begin with the name of an index"));
        }
        let mut index = SymbolIndex::default();
        let mut files: Option<usize> = None;
        let mut skipped: Option<usize> = None;
        let mut truncated: Option<bool> = None;
        for line in lines {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let mut words = line.split_whitespace();
            let first = words.next().unwrap_or_default();
            if let Some((key, value)) = first.split_once('=') {
                // A field of the index itself.
                if words.next().is_some() {
                    return Err(damaged(path, "a field of it has more than one value"));
                }
                match key {
                    "files" => files = Some(number_of(path, "number of files", value)?),
                    "skipped" => skipped = Some(number_of(path, "number of skipped files", value)?),
                    "truncated" => truncated = Some(flag_of(path, value)?),
                    _ => return Err(damaged(path, "a field of it is not known")),
                }
                continue;
            }
            // A record: the first word says what it is, the rest are its
            // fields.
            let mut fields: HashMap<&str, &str> = HashMap::new();
            for word in words {
                let Some((key, value)) = word.split_once('=') else {
                    return Err(damaged(path, "a field of it is not a name and a value"));
                };
                if fields.insert(key, value).is_some() {
                    return Err(damaged(path, "a field of it is written down twice"));
                }
            }
            match first {
                "file" => {
                    let file_path = path_of(path, fields.get("path"))?;
                    let len =
                        number_of(path, "length of a file", field_of(path, &fields, "bytes")?)?;
                    let modified = mtime_from_text(path, field_of(path, &fields, "mtime")?)?;
                    let was_skipped = flag_of(path, field_of(path, &fields, "skipped")?)?;
                    index.file_states.insert(
                        file_path,
                        FileState {
                            len,
                            modified,
                            skipped: was_skipped,
                        },
                    );
                }
                "symbol" => {
                    let file_path = path_of(path, fields.get("path"))?;
                    let name = text_of(path, field_of(path, &fields, "name")?)?;
                    let kind = kind_of_tag(field_of(path, &fields, "kind")?).ok_or_else(|| {
                        damaged(path, "a symbol in it is of a kind that is not known")
                    })?;
                    let line_of =
                        number_of(path, "line of a symbol", field_of(path, &fields, "line")?)?;
                    let column = number_of(
                        path,
                        "column of a symbol",
                        field_of(path, &fields, "column")?,
                    )?;
                    let depth =
                        number_of(path, "depth of a symbol", field_of(path, &fields, "depth")?)?;
                    index.entries.push(SymbolEntry {
                        path: file_path,
                        name,
                        kind,
                        line: line_of,
                        column,
                        depth,
                    });
                }
                _ => return Err(damaged(path, "a record of it is not known")),
            }
        }
        index.files =
            files.ok_or_else(|| damaged(path, "it does not say how many files it has"))?;
        index.skipped =
            skipped.ok_or_else(|| damaged(path, "it does not say how many files it skipped"))?;
        index.truncated =
            truncated.ok_or_else(|| damaged(path, "it does not say whether it is cut short"))?;
        Ok(index)
    }
}

/// How much of the project is read when the index is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexOptions {
    /// The most files that are read.
    pub max_files: usize,
    /// The most symbols that are collected.
    pub max_symbols: usize,
}

impl Default for IndexOptions {
    fn default() -> Self {
        IndexOptions {
            max_files: MAX_FILES,
            max_symbols: MAX_SYMBOLS,
        }
    }
}

/// Builds the index of the symbols of the given roots.
///
/// A root that names the same folder as another one is read once: the
/// folders are compared by what they are on the disk, not by the way they
/// are written down.
pub fn index_in(roots: &[PathBuf], options: IndexOptions) -> SymbolIndex {
    let mut index = SymbolIndex::default();
    // The grammar and the queries of a language are built once: a project
    // holds thousands of files, and building them again for every file would
    // cost more than the parsing itself.
    let mut scanners: Vec<(LanguageId, SymbolScanner)> = Vec::new();
    walk_files(roots, |path, metadata| {
        if index.files >= options.max_files {
            index.truncated = true;
            return false;
        }
        let state = FileState {
            len: metadata.len(),
            modified: metadata.modified().ok(),
            skipped: false,
        };
        match symbols_of(path, metadata, &mut scanners) {
            Some(entries) => {
                index.files += 1;
                index.read += 1;
                for entry in entries {
                    index.entries.push(entry);
                    if index.entries.len() >= options.max_symbols {
                        index.truncated = true;
                        return false;
                    }
                }
                index.file_states.insert(path.to_path_buf(), state);
            }
            None => {
                index.skipped += 1;
                index.file_states.insert(
                    path.to_path_buf(),
                    FileState {
                        skipped: true,
                        ..state
                    },
                );
            }
        }
        true
    });
    index
}

/// Walks the roots and gives every file to `visit`.
///
/// The walk stops when `visit` says that it is done, which is how the limits
/// of the index are kept: the files that are past the limit are not even
/// looked at.
fn walk_files<F>(roots: &[PathBuf], mut visit: F)
where
    F: FnMut(&Path, &fs::Metadata) -> bool,
{
    let ignored = tree::ignored_directories();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut directories: Vec<PathBuf> = Vec::new();
    for root in roots {
        let root = canonical(root);
        if seen.insert(root.clone()) {
            directories.push(root);
        }
    }
    while let Some(directory) = directories.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_dir() {
                if !tree::is_ignored_directory(&name, &ignored) {
                    directories.push(entry.path());
                }
                continue;
            }
            if !metadata.is_file() {
                continue;
            }
            let path = entry.path();
            // The same file can be in two roots. It is one file, so it is
            // read once.
            if !seen.insert(path.clone()) {
                continue;
            }
            if !visit(&path, &metadata) {
                return;
            }
        }
    }
}

/// The symbols of one file, or nothing when the file is not read.
///
/// The file is not read when it is not source, when it is too big, when it
/// is not text, and when it has more lines than the index is willing to look
/// at.
fn symbols_of(
    path: &Path,
    metadata: &fs::Metadata,
    scanners: &mut Vec<(LanguageId, SymbolScanner)>,
) -> Option<Vec<SymbolEntry>> {
    let language = language_of(path)?;
    if metadata.len() > MAX_FILE_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    if text.lines().count() > MAX_FILE_LINES {
        return None;
    }
    let scanner = scanner_for(language, scanners);
    Some(
        scanner
            .symbols_of(&text)
            .into_iter()
            .map(|symbol| SymbolEntry {
                path: path.to_path_buf(),
                name: symbol.name,
                kind: symbol.kind,
                line: symbol.line,
                column: symbol.column,
                depth: 0,
            })
            .collect(),
    )
}

/// The scanner of a language, built once for the whole project.
fn scanner_for(
    language: LanguageId,
    scanners: &mut Vec<(LanguageId, SymbolScanner)>,
) -> &mut SymbolScanner {
    let position = scanners.iter().position(|(known, _)| *known == language);
    match position {
        Some(position) => &mut scanners[position].1,
        None => {
            scanners.push((language.clone(), SymbolScanner::new(language)));
            let last = scanners.len() - 1;
            &mut scanners[last].1
        }
    }
}

/// Scores a name against a query, when the query is in the name.
///
/// The letters of the query have to be in the name, in the same order, but
/// they do not have to be next to each other: `fnd` finds `find`. What the
/// match earns decides in which order the names are put:
///
/// - every matched letter is worth something, and a letter that follows the
///   one before it is worth more than one that is somewhere else;
/// - a match that starts at the front of the name is worth the most of all;
/// - a letter that starts a word is worth more than one that does not, and a
///   letter that has the case of the query is worth more than one that has
///   not;
/// - the length of the name is taken off at the end, so that the shorter of
///   two names comes first.
///
/// The case of a letter does not count for the match itself, only for the
/// bonus that looks at it.
fn score_of(name: &str, query: &str) -> Option<u32> {
    let letters: Vec<char> = name.chars().collect();
    let wanted: Vec<char> = query.chars().collect();
    let mut score: u32 = 0;
    let mut at = 0;
    let mut previous: Option<usize> = None;
    for letter in &wanted {
        let folded_letter = folded(*letter);
        let found = letters[at..]
            .iter()
            .position(|it| folded(*it) == folded_letter)?;
        let place = at + found;
        at = place + 1;
        score += SCORE_LETTER;
        if previous.is_some_and(|before| before + 1 == place) {
            score += SCORE_TOGETHER;
        }
        if place == 0 {
            score += SCORE_FRONT;
        }
        if starts_a_word(&letters, place) {
            score += SCORE_WORD;
        }
        if letters[place] == *letter {
            score += SCORE_CASE;
        }
        previous = Some(place);
    }
    let length = letters.len().min(SCORE_LENGTH_LIMIT as usize) as u32;
    Some(score.saturating_sub(length * SCORE_LENGTH))
}

/// The letter as it is matched: the case of a letter does not count.
fn folded(letter: char) -> char {
    if letter.is_ascii() {
        return letter.to_ascii_lowercase();
    }
    // A letter outside of ASCII is folded with its own lowercase form. Only
    // the first letter of that form is used, so that one letter of a name
    // stays one letter of the match.
    letter.to_lowercase().next().unwrap_or(letter)
}

/// Whether the letter at the place starts a word.
fn starts_a_word(letters: &[char], at: usize) -> bool {
    let Some(current) = letters.get(at) else {
        return false;
    };
    let Some(previous) = at.checked_sub(1).and_then(|before| letters.get(before)) else {
        // The first letter of a name starts a word.
        return true;
    };
    if !previous.is_alphanumeric() {
        // A sign between two words: `parse_config` holds two words.
        return true;
    }
    previous.is_lowercase() && current.is_uppercase()
}

/// The language of a file, when the editor knows it and knows its symbols.
///
/// The extension decides, and not the name of the file: a `Cargo.toml` is a
/// manifest and holds no symbols, even though the highlighter reads it as
/// TOML.
fn language_of(path: &Path) -> Option<LanguageId> {
    let extension = path.extension()?.to_str()?;
    let language = mobius_syntax::registry::language_of_the_extension(extension)?;
    if mobius_syntax::registry::tag_queries_of(&language).is_empty() {
        return None;
    }
    Some(language)
}

/// The folder as it is on the disk.
///
/// Two roots that name the same folder in two ways are one folder: the
/// paths are compared by what they are, not by the way they are written.
fn canonical(path: &Path) -> PathBuf {
    zed_path::abs_path::AbsPathBuf::canonicalize(path)
        .map(|canonical| canonical.as_std_path().to_path_buf())
        .unwrap_or_else(|_| path.to_path_buf())
}

/// The name a kind of symbol is written down under.
///
/// The names are the ones of the variants in English: the Chinese names of
/// `SymbolKind::name` are for people to read, and they would change with the
/// words of the interface.
fn kind_tag(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Function => "function",
        SymbolKind::Method => "method",
        SymbolKind::Class => "class",
        SymbolKind::Struct => "struct",
        SymbolKind::Enum => "enum",
        SymbolKind::Variant => "variant",
        SymbolKind::Interface => "interface",
        SymbolKind::Trait => "trait",
        SymbolKind::Module => "module",
        SymbolKind::Type => "type",
        SymbolKind::Constant => "constant",
        SymbolKind::Variable => "variable",
        SymbolKind::Macro => "macro",
    }
}

/// The kind of a symbol that is written down under a name.
fn kind_of_tag(tag: &str) -> Option<SymbolKind> {
    Some(match tag {
        "function" => SymbolKind::Function,
        "method" => SymbolKind::Method,
        "class" => SymbolKind::Class,
        "struct" => SymbolKind::Struct,
        "enum" => SymbolKind::Enum,
        "variant" => SymbolKind::Variant,
        "interface" => SymbolKind::Interface,
        "trait" => SymbolKind::Trait,
        "module" => SymbolKind::Module,
        "type" => SymbolKind::Type,
        "constant" => SymbolKind::Constant,
        "variable" => SymbolKind::Variable,
        "macro" => SymbolKind::Macro,
        _ => return None,
    })
}

/// The text as the bytes of a hex number.
///
/// The names and the paths of a project may hold anything, so they are
/// written down in hex: a name is then written the same way every time, and
/// it never ends a line of its own.
fn hex_of(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut hex = String::with_capacity(text.len() * 2);
    for byte in text.as_bytes() {
        hex.push(HEX[(byte >> 4) as usize] as char);
        hex.push(HEX[(byte & 0x0f) as usize] as char);
    }
    hex
}

/// The bytes of a hex number.
fn unhex(path: &Path, text: &str) -> Result<Vec<u8>, IndexError> {
    if !text.len().is_multiple_of(2) {
        return Err(damaged(path, "a name in it is not written in full bytes"));
    }
    let raw = text.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len() / 2);
    let mut at = 0;
    while at < raw.len() {
        let Some(high) = digit(raw[at]) else {
            return Err(damaged(
                path,
                "a name in it has a letter that is not a hex number",
            ));
        };
        let Some(low) = digit(raw[at + 1]) else {
            return Err(damaged(
                path,
                "a name in it has a letter that is not a hex number",
            ));
        };
        bytes.push(high * 16 + low);
        at += 2;
    }
    Ok(bytes)
}

/// The value of one hex digit.
fn digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// The text of a name that is written down in hex.
fn text_of(path: &Path, hex: &str) -> Result<String, IndexError> {
    let bytes = unhex(path, hex)?;
    String::from_utf8(bytes).map_err(|_| damaged(path, "a name in it is not text"))
}

/// The path of a file that is written down in hex.
fn path_of(path: &Path, hex: Option<&&str>) -> Result<PathBuf, IndexError> {
    let hex = hex.ok_or_else(|| damaged(path, "a record of it has no path"))?;
    let bytes = unhex(path, hex)?;
    let text = String::from_utf8(bytes).map_err(|_| damaged(path, "a path in it is not text"))?;
    Ok(PathBuf::from(text))
}

/// The field of a record, when it is there.
fn field_of<'a>(
    path: &Path,
    fields: &HashMap<&'a str, &'a str>,
    name: &str,
) -> Result<&'a str, IndexError> {
    fields
        .get(name)
        .copied()
        .ok_or_else(|| damaged(path, format!("a record of it has no {name}")))
}

/// A number out of the text of an index.
fn number_of<T: std::str::FromStr>(path: &Path, what: &str, text: &str) -> Result<T, IndexError> {
    text.parse::<T>()
        .map_err(|_| damaged(path, format!("the {what} in it is not a number")))
}

/// A yes or a no out of the text of an index.
fn flag_of(path: &Path, text: &str) -> Result<bool, IndexError> {
    match text {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(damaged(path, "a flag in it is neither true nor false")),
    }
}

/// The time of a file as it is written down.
fn mtime_of(modified: Option<SystemTime>) -> String {
    match modified {
        None => "none".to_owned(),
        Some(time) => {
            let (seconds, nanos) = split_time(time);
            format!("{seconds}.{nanos}")
        }
    }
}

/// The time of a file as it is read back.
fn mtime_from_text(path: &Path, text: &str) -> Result<Option<SystemTime>, IndexError> {
    if text == "none" {
        return Ok(None);
    }
    let Some((seconds, nanos)) = text.split_once('.') else {
        return Err(damaged(path, "a time in it is not a time"));
    };
    let seconds: i64 = number_of(path, "time of a file", seconds)?;
    let nanos: u32 = number_of(path, "time of a file", nanos)?;
    if nanos >= 1_000_000_000 {
        return Err(damaged(
            path,
            "a time in it has more parts of a second than a second has",
        ));
    }
    Ok(Some(join_time(seconds, nanos)))
}

/// The time as the seconds and the parts of a second it is made of.
fn split_time(time: SystemTime) -> (i64, u32) {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => (duration.as_secs() as i64, duration.subsec_nanos()),
        Err(error) => {
            let duration = error.duration();
            (-(duration.as_secs() as i64), duration.subsec_nanos())
        }
    }
}

/// The time that the seconds and the parts of a second make.
fn join_time(seconds: i64, nanos: u32) -> SystemTime {
    let base = if seconds >= 0 {
        UNIX_EPOCH.checked_add(Duration::new(seconds as u64, nanos))
    } else {
        UNIX_EPOCH.checked_sub(Duration::new(seconds.unsigned_abs(), nanos))
    };
    base.unwrap_or(UNIX_EPOCH)
}

/// The file the index is written to, before it is put in place.
fn temporary_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

/// The error of a file of the index that cannot be read.
fn damaged(path: &Path, reason: impl Into<String>) -> IndexError {
    IndexError::Damaged {
        path: path.to_path_buf(),
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with a file in it, written in the crate's own target folder.
    fn scratch_project(name: &str) -> PathBuf {
        let folder = crate::testing::scratch_dir(name);
        std::fs::create_dir_all(&folder).expect("the scratch folder");
        folder
    }

    /// Writes a file into the folder.
    fn write(folder: &Path, name: &str, text: &str) {
        std::fs::write(folder.join(name), text).expect("the file is written");
    }

    /// The names of the symbols of an index.
    fn names_of(index: &SymbolIndex) -> Vec<&str> {
        index
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect()
    }

    #[test]
    fn the_symbols_of_a_file_are_found() {
        let folder = scratch_project("index-symbols");
        write(&folder, "lib.rs", "pub fn hello() {}\nstruct Thing;\n");
        let index = index_in(&[folder], IndexOptions::default());
        let names: Vec<&str> = index
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(names, vec!["hello", "Thing"]);
        assert_eq!(index.files, 1);
    }

    #[test]
    fn the_place_of_a_symbol_is_the_line_it_is_on() {
        let folder = scratch_project("index-line");
        write(&folder, "lib.rs", "fn first() {}\n\nfn second() {}\n");
        let index = index_in(&[folder], IndexOptions::default());
        let second = index
            .entries
            .iter()
            .find(|entry| entry.name == "second")
            .expect("the second function");
        assert_eq!(second.line, 3);
    }

    #[test]
    fn a_file_that_is_not_source_is_skipped() {
        let folder = scratch_project("index-not-source");
        write(&folder, "notes.md", "# not code\n");
        write(&folder, "data.json", "{\"a\": 1}\n");
        write(&folder, "lib.rs", "fn hello() {}\n");
        let index = index_in(&[folder], IndexOptions::default());
        assert_eq!(index.files, 1);
        assert_eq!(index.skipped, 2);
        assert_eq!(index.entries.len(), 1);
    }

    #[test]
    fn the_symbols_of_every_root_are_in_the_index() {
        let one = scratch_project("index-root-one");
        write(&one, "a.rs", "fn from_one() {}\n");
        let two = scratch_project("index-root-two");
        write(&two, "b.rs", "fn from_two() {}\n");
        let index = index_in(&[one, two], IndexOptions::default());
        let names: Vec<&str> = index
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert!(names.contains(&"from_one"), "{names:?}");
        assert!(names.contains(&"from_two"), "{names:?}");
    }

    #[test]
    fn a_file_in_two_roots_is_one_file() {
        let outer = scratch_project("index-nested-outer");
        let inner = outer.join("inner");
        std::fs::create_dir_all(&inner).expect("the inner folder");
        write(&inner, "a.rs", "fn only_once() {}\n");
        let index = index_in(&[outer.clone(), inner], IndexOptions::default());
        let count = index
            .entries
            .iter()
            .filter(|entry| entry.name == "only_once")
            .count();
        assert_eq!(count, 1);
    }

    #[test]
    fn the_index_stops_when_there_are_too_many_files() {
        let folder = scratch_project("index-too-many");
        for number in 0..5 {
            write(&folder, &format!("file{number}.rs"), "fn hello() {}\n");
        }
        let index = index_in(
            &[folder],
            IndexOptions {
                max_files: 2,
                max_symbols: MAX_SYMBOLS,
            },
        );
        assert!(index.truncated);
        assert_eq!(index.files, 2);
    }

    #[test]
    fn the_index_stops_when_there_are_too_many_symbols() {
        let folder = scratch_project("index-too-many-symbols");
        write(&folder, "a.rs", "fn one() {}\nfn two() {}\nfn three() {}\n");
        let index = index_in(
            &[folder],
            IndexOptions {
                max_files: MAX_FILES,
                max_symbols: 2,
            },
        );
        assert!(index.truncated);
        assert_eq!(index.entries.len(), 2);
    }

    #[test]
    fn the_symbols_that_match_the_text_are_found() {
        let folder = scratch_project("index-match");
        write(&folder, "a.rs", "fn hello() {}\nfn goodbye() {}\n");
        let index = index_in(&[folder], IndexOptions::default());
        let found = index.matching("good");
        assert_eq!(found.len(), 1);
        assert_eq!(index.entries[found[0]].name, "goodbye");
    }

    #[test]
    fn the_case_of_the_letters_does_not_count() {
        let folder = scratch_project("index-case");
        write(&folder, "a.rs", "fn Hello() {}\n");
        let index = index_in(&[folder], IndexOptions::default());
        assert_eq!(index.matching("hello").len(), 1);
    }

    #[test]
    fn the_symbols_that_start_with_the_text_come_first() {
        let folder = scratch_project("index-order");
        write(&folder, "a.rs", "fn say_hello() {}\nfn hello_world() {}\n");
        let index = index_in(&[folder], IndexOptions::default());
        let found = index.matching("hello");
        assert_eq!(found.len(), 2);
        assert_eq!(index.entries[found[0]].name, "hello_world");
        assert_eq!(index.entries[found[1]].name, "say_hello");
    }

    #[test]
    fn an_empty_text_matches_everything() {
        let folder = scratch_project("index-empty");
        write(&folder, "a.rs", "fn hello() {}\n");
        let index = index_in(&[folder], IndexOptions::default());
        assert_eq!(index.matching("  ").len(), 1);
    }

    #[test]
    fn a_query_matches_the_letters_of_a_name_in_order() {
        let folder = scratch_project("index-fuzzy-order");
        write(&folder, "a.rs", "fn hello_world() {}\n");
        let index = index_in(&[folder], IndexOptions::default());
        let found = index.fuzzy("hlw");
        assert_eq!(found.len(), 1, "{:?}", names_of(&index));
        assert_eq!(index.entries[found[0].place].name, "hello_world");
    }

    #[test]
    fn a_query_that_is_not_in_the_name_finds_nothing() {
        let folder = scratch_project("index-fuzzy-none");
        write(&folder, "a.rs", "fn hello() {}\n");
        let index = index_in(&[folder], IndexOptions::default());
        assert!(index.fuzzy("xyz").is_empty());
    }

    #[test]
    fn the_match_that_begins_the_name_comes_first() {
        let folder = scratch_project("index-fuzzy-front");
        write(&folder, "a.rs", "fn x_ab() {}\nfn ab_c() {}\n");
        let index = index_in(&[folder], IndexOptions::default());
        let found = index.fuzzy("ab");
        assert_eq!(found.len(), 2);
        assert_eq!(index.entries[found[0].place].name, "ab_c");
        assert_eq!(index.entries[found[1].place].name, "x_ab");
    }

    #[test]
    fn the_match_that_holds_together_comes_first() {
        let folder = scratch_project("index-fuzzy-together");
        write(&folder, "a.rs", "fn a_x_b() {}\nfn ab_c() {}\n");
        let index = index_in(&[folder], IndexOptions::default());
        let found = index.fuzzy("ab");
        assert_eq!(found.len(), 2);
        assert_eq!(index.entries[found[0].place].name, "ab_c");
        assert_eq!(index.entries[found[1].place].name, "a_x_b");
    }

    #[test]
    fn the_shorter_name_comes_first() {
        let folder = scratch_project("index-fuzzy-short");
        write(&folder, "a.rs", "fn abc() {}\nfn ab() {}\n");
        let index = index_in(&[folder], IndexOptions::default());
        let found = index.fuzzy("ab");
        assert_eq!(found.len(), 2);
        assert_eq!(index.entries[found[0].place].name, "ab");
        assert_eq!(index.entries[found[1].place].name, "abc");
    }

    #[test]
    fn the_files_that_did_not_change_are_not_read_again() {
        let folder = scratch_project("index-refresh-untouched");
        write(&folder, "a.rs", "fn alpha() {}\n");
        write(&folder, "b.rs", "fn beta() {}\n");
        let roots = [folder.clone()];
        let index = index_in(&roots, IndexOptions::default());
        assert_eq!(index.read, 2);

        let again = index.refresh_in(&roots, IndexOptions::default());
        assert_eq!(again.read, 0, "nothing changed, so nothing was read");
        assert_eq!(again.files, 2);
        assert_eq!(names_of(&again), names_of(&index));
    }

    #[test]
    fn a_file_that_changed_is_read_again() {
        let folder = scratch_project("index-refresh-changed");
        write(&folder, "a.rs", "fn alpha() {}\n");
        write(&folder, "b.rs", "fn beta() {}\n");
        let roots = [folder.clone()];
        let index = index_in(&roots, IndexOptions::default());

        write(&folder, "b.rs", "fn gamma_is_a_longer_name() {}\n");
        let again = index.refresh_in(&roots, IndexOptions::default());
        assert_eq!(again.read, 1, "only the file that changed was read");
        let names = names_of(&again);
        assert!(names.contains(&"gamma_is_a_longer_name"), "{names:?}");
        assert!(!names.contains(&"beta"), "{names:?}");
    }

    #[test]
    fn a_file_that_was_added_is_in_the_index_again() {
        let folder = scratch_project("index-refresh-added");
        write(&folder, "a.rs", "fn alpha() {}\n");
        let roots = [folder.clone()];
        let index = index_in(&roots, IndexOptions::default());

        write(&folder, "b.rs", "fn beta_is_new() {}\n");
        let again = index.refresh_in(&roots, IndexOptions::default());
        assert_eq!(again.read, 1);
        let names = names_of(&again);
        assert!(names.contains(&"beta_is_new"), "{names:?}");
    }

    #[test]
    fn a_file_that_was_deleted_is_left_out() {
        let folder = scratch_project("index-refresh-deleted");
        write(&folder, "a.rs", "fn alpha() {}\n");
        write(&folder, "b.rs", "fn beta_is_gone() {}\n");
        let roots = [folder.clone()];
        let index = index_in(&roots, IndexOptions::default());

        std::fs::remove_file(folder.join("b.rs")).expect("the file is removed");
        let again = index.refresh_in(&roots, IndexOptions::default());
        assert_eq!(again.read, 0);
        let names = names_of(&again);
        assert!(!names.contains(&"beta_is_gone"), "{names:?}");
    }

    #[test]
    fn the_index_that_was_written_can_be_read_back() {
        let folder = scratch_project("index-save");
        write(&folder, "a.rs", "fn alpha() {}\nstruct Thing;\n");
        let index = index_in(&[folder], IndexOptions::default());
        let file = scratch_project("index-save-file").join("symbols.txt");
        index.save_to(&file).expect("the index is written");

        let read = SymbolIndex::load_from(&file).expect("the index is read back");
        assert_eq!(read.entries, index.entries);
        assert_eq!(read.files, index.files);
        assert_eq!(read.skipped, index.skipped);
        assert_eq!(read.truncated, index.truncated);
        assert_eq!(read.file_states, index.file_states);
    }

    #[test]
    fn an_index_that_was_read_back_only_reads_the_files_that_changed() {
        let folder = scratch_project("index-save-refresh");
        write(&folder, "a.rs", "fn alpha() {}\n");
        write(&folder, "b.rs", "fn beta() {}\n");
        let roots = [folder.clone()];
        let index = index_in(&roots, IndexOptions::default());
        let file = scratch_project("index-save-refresh-file").join("symbols.txt");
        index.save_to(&file).expect("the index is written");

        let read = SymbolIndex::load_from(&file).expect("the index is read back");
        write(&folder, "b.rs", "fn gamma_is_a_longer_name() {}\n");
        let again = read.refresh_in(&roots, IndexOptions::default());
        assert_eq!(again.read, 1, "only the file that changed was read");
        let names = names_of(&again);
        assert!(names.contains(&"gamma_is_a_longer_name"), "{names:?}");
        assert!(names.contains(&"alpha"), "{names:?}");
    }

    #[test]
    fn a_file_that_is_not_an_index_is_an_error() {
        let folder = scratch_project("index-damaged");
        let file = folder.join("symbols.txt");
        std::fs::write(&file, "this is not an index\n").expect("the file is written");
        let error = SymbolIndex::load_from(&file).expect_err("the file is not read");
        assert!(matches!(error, IndexError::Damaged { .. }), "{error:?}");
    }

    #[test]
    fn an_index_with_a_broken_field_is_an_error() {
        let folder = scratch_project("index-damaged-field");
        let file = folder.join("symbols.txt");
        std::fs::write(
            &file,
            "codeweaver-symbol-index 1\nfiles=not-a-number\nskipped=0\ntruncated=false\n",
        )
        .expect("the file is written");
        let error = SymbolIndex::load_from(&file).expect_err("the file is not read");
        assert!(matches!(error, IndexError::Damaged { .. }), "{error:?}");
    }

    #[test]
    fn an_index_that_is_cut_short_is_an_error() {
        let folder = scratch_project("index-damaged-short");
        let file = folder.join("symbols.txt");
        std::fs::write(&file, "codeweaver-symbol-index 1\nfiles=2\n").expect("the file is written");
        let error = SymbolIndex::load_from(&file).expect_err("the file is not read");
        assert!(matches!(error, IndexError::Damaged { .. }), "{error:?}");
    }

    #[test]
    fn an_index_that_is_not_there_is_an_error() {
        let folder = scratch_project("index-missing");
        let file = folder.join("symbols.txt");
        let error = SymbolIndex::load_from(&file).expect_err("the file is not read");
        assert!(matches!(error, IndexError::Read { .. }), "{error:?}");
    }
}
