//! Workspace services: files on disk.
//!
//! The editor's UI never touches the file system directly — it calls this
//! crate's API, which keeps the "UI only depends on service interfaces" rule
//! from the architecture document true.
//!
//! A [`Document`] is a file plus the state needed to write it back safely:
//! the text it was loaded with, and a fingerprint of the file as it was on
//! disk. The fingerprint is what stops the editor from silently overwriting a
//! file that something else changed in the meantime.
//!
//! Two models sit next to it: [`FileTree`], the tree of the workspace that
//! the file panel draws, and [`ChangeDetector`], which reports the files that
//! changed on disk while they were open.
//!
//! A third service lives beside them: [`search`], which finds text in the
//! files of the project, and [`index`], which writes down the symbols that
//! the project defines.

pub mod cache;
pub mod dirwatch;
pub mod encoding;
pub mod files;
pub mod git;
pub mod ignore;
pub mod index;
pub mod search;
pub mod secrets;
pub mod semantic;
pub mod trash;
pub mod tree;
pub mod watch;
pub mod worktree;

#[cfg(test)]
mod testing;

pub use index::{IndexOptions, SymbolEntry, SymbolIndex};
pub use search::{SearchHit, SearchOptions, SearchResults};
pub use semantic::{SemanticChanges, SemanticChunk, SemanticIndex};
pub use tree::{FileForest, FileTree, NodeKind, TreeNode};
pub use watch::{ChangeDetector, ExternalChange};

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// What went wrong while reading or writing a file.
#[derive(Debug, thiserror::Error)]
pub enum WorkspaceError {
    #[error("could not read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not write {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} is not valid UTF-8 text")]
    NotUtf8 { path: PathBuf },
    #[error("{path} was changed on disk since it was opened; saving would overwrite those changes")]
    ChangedOnDisk { path: PathBuf },
    #[error("{path} is already there; writing to it would take the file away from whoever has it")]
    AlreadyThere { path: PathBuf },
    #[error(
        "{path} is written in {encoding}; the text cannot be written in it without losing something"
    )]
    CannotBeWritten { path: PathBuf, encoding: Encoding },
    #[error("the file system is not available: {0}")]
    Io(#[from] std::io::Error),
}

/// The state of a file on disk, used to detect outside changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fingerprint {
    /// The file's length in bytes.
    pub len: u64,
    /// The file's modification time.
    pub modified: Option<SystemTime>,
}

impl Fingerprint {
    /// Reads the fingerprint of a file.
    pub fn of(path: &Path) -> Result<Self, WorkspaceError> {
        let metadata = fs::metadata(path).map_err(|source| WorkspaceError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(Fingerprint {
            len: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

/// How a file breaks its lines.
///
/// The editor works on text whose lines end with `\n`, whatever the file was
/// written with: every model above this one — the text, the layout, the
/// search — counts a line by its `\n` and treats a `\r` as a character of the
/// line. A file that is written with `\r\n` is therefore read with the
/// carriage returns taken off, and they are put back when it is saved. The
/// file on disk keeps the endings it had.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineEnding {
    /// Lines end with `\n`.
    #[default]
    Lf,
    /// Lines end with `\r\n`, the way Windows writes them.
    Crlf,
}

impl LineEnding {
    /// The ending of a text, and whether it mixes two endings.
    ///
    /// A file that mixes `\n` and `\r\n` is read as it is: turning it into a
    /// file of one ending would rewrite lines nobody touched. The second half
    /// of the answer says that this happened, so that the person can be told
    /// before the file is written back with one ending.
    ///
    /// A file with no line breaks does not mix anything: its ending is the
    /// one the editor counts by, `\n`, and nothing is said about it.
    pub fn of_with_mixed(text: &str) -> (Self, bool) {
        let bytes = text.as_bytes();
        let mut crlf = false;
        let mut lone_lf = false;
        let mut index = 0;
        while index < bytes.len() {
            match bytes[index] {
                b'\r' => {
                    if bytes.get(index + 1) != Some(&b'\n') {
                        // A carriage return that is not a line break: the text
                        // is not a plain Windows text, so it is left alone.
                        return (LineEnding::Lf, false);
                    }
                    crlf = true;
                    index += 2;
                }
                b'\n' => {
                    lone_lf = true;
                    index += 1;
                }
                _ => index += 1,
            }
        }
        match (crlf, lone_lf) {
            (true, true) => (LineEnding::Lf, true),
            (true, false) => (LineEnding::Crlf, false),
            _ => (LineEnding::Lf, false),
        }
    }

    /// The name of the ending, the way a person reads it.
    pub fn name(self) -> &'static str {
        match self {
            LineEnding::Lf => "LF",
            LineEnding::Crlf => "CRLF",
        }
    }

    /// The text as the editor sees it: `\n` between the lines.
    fn to_the_editor(self, text: String) -> String {
        match self {
            LineEnding::Lf => text,
            LineEnding::Crlf => text.replace("\r\n", "\n"),
        }
    }

    /// The text as the file has it on disk.
    fn to_the_file(self, text: &str) -> String {
        match self {
            LineEnding::Lf => text.to_owned(),
            LineEnding::Crlf => text.replace('\n', "\r\n"),
        }
    }
}

/// Which line ending a file is written with, as the person asked for it.
///
/// The setting is `files.eol`, and its values are VS Code's: `"\n"`, `"\r\n"`
/// and `"auto"`. `auto` is the ending the file had when it was opened, which
/// the editor reads for itself; the other two say what the file is to be
/// written with whoever wrote it before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Eol {
    /// Keep the ending the file had when it was opened.
    #[default]
    Auto,
    /// Write the file with `\n`.
    Lf,
    /// Write the file with `\r\n`.
    Crlf,
}

impl Eol {
    /// The names the setting takes, the way VS Code writes them.
    pub const IDS: [&'static str; 3] = ["auto", "\n", "\r\n"];

    /// Reads the setting.
    ///
    /// `None` means the text is not one of the three names: a setting that is
    /// written wrong must be named, and must not be taken for `auto`.
    ///
    /// The two endings are written in the file of the settings as the ending
    /// itself — the way VS Code writes them — and they are read back here
    /// without trimming: trimming a newline leaves nothing to read.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "\n" => return Some(Eol::Lf),
            "\r\n" => return Some(Eol::Crlf),
            _ => {}
        }
        match text.trim() {
            "auto" => Some(Eol::Auto),
            "\\n" | "lf" | "LF" => Some(Eol::Lf),
            "\\r\\n" | "crlf" | "CRLF" => Some(Eol::Crlf),
            _ => None,
        }
    }

    /// The name of the setting, the way it is written down.
    ///
    /// The two endings are written as the ending itself, which is what VS Code
    /// writes and what a file of settings that works there contains.
    pub fn id(self) -> &'static str {
        match self {
            Eol::Auto => "auto",
            Eol::Lf => "\n",
            Eol::Crlf => "\r\n",
        }
    }

    /// The name of the setting, for the person.
    ///
    /// The endings are spelled out: a box that shows a line break shows
    /// nothing at all, and a choice that cannot be read is a choice nobody
    /// can make.
    pub fn label(self) -> &'static str {
        match self {
            Eol::Auto => "自动（跟文件原来的）",
            Eol::Lf => "LF（\\n）",
            Eol::Crlf => "CRLF（\\r\\n）",
        }
    }

    /// The ending a file is written with.
    ///
    /// `opened` is the ending the file had when it was opened, which is what
    /// `auto` means.
    pub fn line_ending(self, opened: LineEnding) -> LineEnding {
        match self {
            Eol::Auto => opened,
            Eol::Lf => LineEnding::Lf,
            Eol::Crlf => LineEnding::Crlf,
        }
    }
}

/// The encoding of a file.
///
/// The rules of reading and writing the encodings live in [`encoding`]: there
/// are enough of them, and enough to be said about them, to deserve a module
/// of their own. This is the name the rest of the editor uses for them.
pub use encoding::Encoding;

/// A file opened in the editor.
#[derive(Clone, Debug)]
pub struct Document {
    path: PathBuf,
    /// The text the file had when it was opened, with `\n` line endings.
    saved_text: String,
    /// The file's state on disk when it was opened.
    fingerprint: Fingerprint,
    /// The line endings the file is written with.
    line_ending: LineEnding,
    /// Whether the file had both endings when it was opened.
    ///
    /// A file that mixes them is written back with one ending, so the person
    /// is told: lines nobody touched are rewritten.
    mixed_endings: bool,
    /// The encoding the file is written in.
    ///
    /// The file is written back in the encoding it was read in: a file that
    /// changes its encoding is a file that changed for no reason.
    encoding: Encoding,
}

impl Document {
    /// The file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The file's path, ready to show to a person.
    ///
    /// Windows' verbatim prefix (`\\?\`) is an implementation detail of the
    /// path API; showing it in a status line helps nobody.
    pub fn display_path(&self) -> String {
        display_path(&self.path)
    }

    /// The text the file had when it was opened.
    pub fn saved_text(&self) -> &str {
        &self.saved_text
    }

    /// The file's state on disk when it was opened.
    pub fn fingerprint(&self) -> Fingerprint {
        self.fingerprint
    }

    /// The line endings the file is written with.
    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    /// Whether the file had both endings when it was opened.
    pub fn mixed_endings(&self) -> bool {
        self.mixed_endings
    }

    /// Says which ending the file is written with.
    ///
    /// The setting `files.eol` decides this: when it names an ending, the file
    /// is written with that one, and the document remembers it. The text of
    /// the buffer is not changed by this: the editor only ever holds one kind
    /// of line break, and the ending belongs to the file.
    pub fn set_line_ending(&mut self, ending: LineEnding) {
        self.line_ending = ending;
    }

    /// The encoding the file is written in.
    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    /// Whether `text` differs from what is on disk.
    pub fn is_dirty(&self, text: &str) -> bool {
        text != self.saved_text
    }

    /// The bytes the file has when `text` is written to it.
    fn as_the_file_has_it(&self, text: &str) -> Vec<u8> {
        self.encoding.encode(&self.line_ending.to_the_file(text))
    }
}

/// Reads and writes the files of a workspace.
#[derive(Clone, Debug, Default)]
pub struct Workspace {
    root: Option<PathBuf>,
    /// The encoding the person named for the files of this workspace.
    ///
    /// `None` means the editor works it out from the file itself, which is
    /// what happens for almost every file. `Some` is the person saying what
    /// the files are: it is used for the files that do not say what they are.
    encoding: Option<Encoding>,
}

impl Workspace {
    /// A workspace rooted at `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Workspace {
            root: Some(root.into()),
            encoding: None,
        }
    }

    /// A workspace with no root, used for single files.
    pub fn detached() -> Self {
        Workspace {
            root: None,
            encoding: None,
        }
    }

    /// The workspace root, if it has one.
    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// The encoding the person named for the files of this workspace.
    ///
    /// `None` means that the editor looks at each file and works out what it
    /// is written in.
    pub fn encoding(&self) -> Option<Encoding> {
        self.encoding
    }

    /// Says what the files of this workspace are written in.
    ///
    /// This is the setting `files.encoding` of the person: an encoding for
    /// the files that do not say what they are. It does not force a file that
    /// is valid UTF-8 to be read as something else — a UTF-8 file spells out
    /// exactly one text, and reading it with any other rule is a guess where
    /// no guess is needed.
    pub fn set_the_encoding(&mut self, encoding: Option<Encoding>) {
        self.encoding = encoding;
    }

    /// Reads a file.
    ///
    /// The content is read first and the fingerprint is taken last, so the
    /// state that is recorded is the state of the text that was read. The
    /// other way round would record the state of a moment the text does not
    /// belong to, and a change between the two would go unnoticed.
    ///
    /// The text is handed over with `\n` line endings and without its
    /// byte-order mark, and both are put back when the file is written: the
    /// rest of the editor only ever sees one kind of line break.
    pub fn open(&self, path: &Path) -> Result<Document, WorkspaceError> {
        let bytes = read_bytes(path)?;
        self.open_bytes(path, bytes)
    }

    /// Opens a document with cancellation checks between chunks of disk I/O.
    /// Returns no document when a newer request supersedes this one.
    pub fn open_cancellable(
        &self,
        path: &Path,
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<Document>, WorkspaceError> {
        let result = (|| {
            let mut file = fs::File::open(path)?;
            let mut bytes = Vec::new();
            let mut chunk = vec![0; 256 * 1024];
            loop {
                if cancelled() {
                    return Ok(None);
                }
                match file.read(&mut chunk) {
                    Ok(0) => return Ok(Some(bytes)),
                    Ok(count) => bytes.extend_from_slice(&chunk[..count]),
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                }
            }
        })()
        .map_err(|source| WorkspaceError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        match result {
            Some(bytes) if !cancelled() => self.open_bytes(path, bytes).map(Some),
            _ => Ok(None),
        }
    }

    fn open_bytes(&self, path: &Path, bytes: Vec<u8>) -> Result<Document, WorkspaceError> {
        // What the file says is believed first; then the encoding the person
        // named, and only then the guess of the detector. The file is written
        // back with the encoding it was read in, so a file that changes its
        // encoding does not change for no reason.
        let encoding = Encoding::detect_or(&bytes, self.encoding);
        self.the_document_of(path, bytes, encoding)
    }

    /// Reads a file with an encoding that is named for this file alone.
    ///
    /// Some files are written in an encoding that nobody can work out: the
    /// person says which one it is, and this file is read with it. The other
    /// files of the workspace are not touched by that: the setting of the
    /// workspace says what the files that do not know are written in, and
    /// this is a file that does know.
    pub fn open_with(&self, path: &Path, encoding: Encoding) -> Result<Document, WorkspaceError> {
        let bytes = read_bytes(path)?;
        self.the_document_of(path, bytes, encoding)
    }

    /// The document of a file whose bytes have been read.
    ///
    /// The encoding is already decided here: the one the file was read with
    /// is the one it is written back with.
    fn the_document_of(
        &self,
        path: &Path,
        bytes: Vec<u8>,
        encoding: Encoding,
    ) -> Result<Document, WorkspaceError> {
        // Valid UTF-8 can reuse the file's byte allocation.
        let text = if encoding == Encoding::Utf8 {
            String::from_utf8(bytes).unwrap_or_else(|error| encoding.decode(error.as_bytes()))
        } else {
            encoding.decode(&bytes)
        };
        let (line_ending, mixed_endings) = LineEnding::of_with_mixed(&text);
        let fingerprint = Fingerprint::of(path)?;
        Ok(Document {
            path: path.to_path_buf(),
            saved_text: line_ending.to_the_editor(text),
            fingerprint,
            line_ending,
            mixed_endings,
            encoding,
        })
    }

    /// Writes `text` to the document's file.
    ///
    /// The write is refused when the file changed on disk since it was
    /// opened: overwriting somebody else's change is worse than failing. A
    /// file that is no longer there changed too, and writing it back would
    /// bring back a file that was deleted on purpose.
    pub fn save(&self, document: &mut Document, text: &str) -> Result<(), WorkspaceError> {
        // A text that the encoding of the file cannot hold would lose
        // something on the way to the disk: the write is refused instead.
        if !document.encoding.holds(text) {
            return Err(WorkspaceError::CannotBeWritten {
                path: document.path.clone(),
                encoding: document.encoding,
            });
        }
        match Fingerprint::of(&document.path) {
            Ok(current) if current != document.fingerprint => {
                return Err(WorkspaceError::ChangedOnDisk {
                    path: document.path.clone(),
                });
            }
            Ok(_) => {}
            // The state on disk cannot be read: the file is gone, or it is
            // locked by something else. Neither is the state the buffer was
            // written against, so the write is refused rather than risking an
            // overwrite.
            Err(_) => {
                return Err(WorkspaceError::ChangedOnDisk {
                    path: document.path.clone(),
                });
            }
        }

        write_text(&document.path, &document.as_the_file_has_it(text))?;

        document.saved_text = text.to_owned();
        document.fingerprint = Fingerprint::of(&document.path)?;
        Ok(())
    }

    /// Writes `text` to a different path and points the document at it.
    ///
    /// The file that is written may not be there yet: writing over a file
    /// that is already there would take it away from whoever has it, and the
    /// person is told so instead.
    pub fn save_as(
        &self,
        document: &mut Document,
        path: &Path,
        text: &str,
    ) -> Result<(), WorkspaceError> {
        if path != document.path && path.exists() {
            return Err(WorkspaceError::AlreadyThere {
                path: path.to_path_buf(),
            });
        }
        if !document.encoding.holds(text) {
            return Err(WorkspaceError::CannotBeWritten {
                path: path.to_path_buf(),
                encoding: document.encoding,
            });
        }
        write_text(path, &document.as_the_file_has_it(text))?;
        document.path = path.to_path_buf();
        document.saved_text = text.to_owned();
        document.fingerprint = Fingerprint::of(path)?;
        Ok(())
    }

    /// A document for a file that is not on disk yet.
    ///
    /// The file is written when the document is saved. Its text is empty, so
    /// everything the buffer holds is new.
    ///
    /// The encoding is the one the person named for this workspace, when they
    /// named one: a new file in a workspace of GBK files is a GBK file. With
    /// nobody saying anything, the file is written in UTF-8.
    pub fn a_new_document(&self, path: &Path) -> Document {
        Document {
            path: path.to_path_buf(),
            saved_text: String::new(),
            fingerprint: Fingerprint {
                len: 0,
                modified: None,
            },
            line_ending: LineEnding::default(),
            mixed_endings: false,
            encoding: self.encoding.unwrap_or_default(),
        }
    }
}

/// Renders a path for a person to read.
///
/// Windows' verbatim prefix (`\\?\`) is an implementation detail of the path
/// API; showing it in a status line helps nobody.
pub fn display_path(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(restored) => restored.to_owned(),
        None => text,
    }
}

/// Reads a file's bytes.
fn read_bytes(path: &Path) -> Result<Vec<u8>, WorkspaceError> {
    let mut file = fs::File::open(path).map_err(|source| WorkspaceError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|source| WorkspaceError::Read {
            path: path.to_path_buf(),
            source,
        })?;
    Ok(bytes)
}

/// Writes text to a file.
fn write_text(path: &Path, text: &[u8]) -> Result<(), WorkspaceError> {
    fs::write(path, text).map_err(|source| WorkspaceError::Write {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch file inside the workspace's own directory.
    fn scratch(name: &str) -> PathBuf {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-scratch");
        fs::create_dir_all(&directory).expect("the scratch directory can be created");
        directory.join(name)
    }

    #[test]
    fn opens_and_saves_a_file() {
        let path = scratch("open-save.txt");
        fs::write(&path, "hello\n").unwrap();
        let workspace = Workspace::detached();

        let mut document = workspace.open(&path).unwrap();
        assert_eq!(document.saved_text(), "hello\n");
        assert!(!document.is_dirty("hello\n"));
        assert!(document.is_dirty("hello world\n"));

        workspace.save(&mut document, "hello world\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "hello world\n");
        assert!(!document.is_dirty("hello world\n"));
    }

    #[test]
    fn a_document_can_be_written_to_another_file() {
        let path = scratch("save-as-source.txt");
        let other = scratch("save-as-target.txt");
        let _ = fs::remove_file(&other);
        fs::write(&path, "hello\n").unwrap();
        let workspace = Workspace::detached();

        let mut document = workspace.open(&path).unwrap();
        workspace
            .save_as(&mut document, &other, "hello world\n")
            .unwrap();
        assert_eq!(fs::read_to_string(&other).unwrap(), "hello world\n");
        assert_eq!(document.path(), other.as_path());
        assert_eq!(document.saved_text(), "hello world\n");
        assert!(!document.is_dirty("hello world\n"));
        // The file it was written to is watched from its new state.
        assert_eq!(document.fingerprint(), Fingerprint::of(&other).unwrap());
    }

    #[test]
    fn a_file_that_is_already_there_is_not_written_over() {
        let path = scratch("save-as-keep-source.txt");
        let other = scratch("save-as-keep-target.txt");
        fs::write(&path, "hello\n").unwrap();
        fs::write(&other, "keep me\n").unwrap();
        let workspace = Workspace::detached();

        let mut document = workspace.open(&path).unwrap();
        let outcome = workspace.save_as(&mut document, &other, "hello world\n");
        assert!(
            matches!(outcome, Err(WorkspaceError::AlreadyThere { .. })),
            "the file that is already there is not taken away"
        );
        assert_eq!(fs::read_to_string(&other).unwrap(), "keep me\n");
        assert_eq!(
            document.path(),
            path.as_path(),
            "the document still points at its own file"
        );
    }

    #[test]
    fn a_buffer_that_has_no_file_yet_can_be_written_to_one() {
        let path = scratch("new-document.txt");
        let _ = fs::remove_file(&path);
        let workspace = Workspace::detached();

        let mut document = workspace.a_new_document(&path);
        assert!(document.is_dirty("written\n"));
        workspace
            .save_as(&mut document, &path, "written\n")
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "written\n");
        assert!(!document.is_dirty("written\n"));
    }

    #[test]
    fn strips_a_byte_order_mark() {
        let path = scratch("bom.txt");
        fs::write(&path, [0xEF, 0xBB, 0xBF, b'h', b'i']).unwrap();
        let document = Workspace::detached().open(&path).unwrap();
        assert_eq!(document.saved_text(), "hi");
    }

    #[test]
    fn a_byte_order_mark_survives_a_save() {
        let path = scratch("bom-round-trip.txt");
        fs::write(&path, [0xEF, 0xBB, 0xBF, b'h', b'i']).unwrap();
        let workspace = Workspace::detached();
        let mut document = workspace.open(&path).unwrap();

        workspace.save(&mut document, "hello").unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            b"\xEF\xBB\xBFhello",
            "the file keeps the mark it came with"
        );
    }

    #[test]
    fn a_windows_file_is_read_with_line_feeds_and_written_with_carriage_returns() {
        let path = scratch("crlf.txt");
        fs::write(&path, "first\r\nsecond\r\n").unwrap();
        let workspace = Workspace::detached();
        let mut document = workspace.open(&path).unwrap();

        assert_eq!(
            document.saved_text(),
            "first\nsecond\n",
            "the editor only ever sees line feeds"
        );
        assert_eq!(document.line_ending(), LineEnding::Crlf);

        workspace.save(&mut document, "first\nSECOND\n").unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            b"first\r\nSECOND\r\n",
            "the file is written the way it was written before"
        );
    }

    #[test]
    fn a_file_that_mixes_its_endings_is_read_as_it_is() {
        let path = scratch("mixed-endings.txt");
        let original = "one\r\ntwo\nthree\r\n";
        fs::write(&path, original).unwrap();
        let workspace = Workspace::detached();
        let mut document = workspace.open(&path).unwrap();

        assert_eq!(document.line_ending(), LineEnding::Lf);
        assert!(
            document.mixed_endings(),
            "the file had both endings when it was opened"
        );
        assert_eq!(document.saved_text(), original);

        workspace.save(&mut document, original).unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            original.as_bytes(),
            "a file of mixed endings is not rewritten"
        );
    }

    #[test]
    fn the_ending_a_file_is_written_with_can_be_changed() {
        let path = scratch("eol-convert.txt");
        fs::write(&path, "one\ntwo\n").unwrap();
        let workspace = Workspace::detached();
        let mut document = workspace.open(&path).unwrap();
        assert!(!document.mixed_endings());

        // The person asked for CRLF in the settings: the file is written that
        // way, and the document remembers it for the writes after this one.
        document.set_line_ending(LineEnding::Crlf);
        workspace.save(&mut document, "one\ntwo\n").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"one\r\ntwo\r\n");
        assert_eq!(document.line_ending(), LineEnding::Crlf);

        document.set_line_ending(LineEnding::Lf);
        workspace.save(&mut document, "one\ntwo\n").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"one\ntwo\n");
    }

    #[test]
    fn the_setting_of_the_line_ending_takes_the_names_vs_code_uses() {
        assert_eq!(Eol::parse("auto"), Some(Eol::Auto));
        assert_eq!(Eol::parse("\n"), Some(Eol::Lf));
        assert_eq!(Eol::parse("\\n"), Some(Eol::Lf));
        assert_eq!(Eol::parse("\r\n"), Some(Eol::Crlf));
        assert_eq!(Eol::parse("\\r\\n"), Some(Eol::Crlf));
        assert_eq!(Eol::parse("crlf"), Some(Eol::Crlf));
        assert_eq!(
            Eol::parse("windows"),
            None,
            "a value that is written wrong is not auto"
        );

        assert_eq!(Eol::Auto.id(), "auto");
        assert_eq!(Eol::Lf.id(), "\n");
        assert_eq!(Eol::Crlf.id(), "\r\n");
        assert!(Eol::Auto.label().contains("自动"));
        assert!(Eol::Lf.label().contains("LF"));
        for eol in [Eol::Auto, Eol::Lf, Eol::Crlf] {
            assert_eq!(
                Eol::parse(eol.id()),
                Some(eol),
                "every name is read back as the ending it names"
            );
        }
    }

    #[test]
    fn the_setting_of_the_line_ending_says_what_a_file_is_written_with() {
        assert_eq!(Eol::Auto.line_ending(LineEnding::Crlf), LineEnding::Crlf);
        assert_eq!(Eol::Auto.line_ending(LineEnding::Lf), LineEnding::Lf);
        assert_eq!(Eol::Lf.line_ending(LineEnding::Crlf), LineEnding::Lf);
        assert_eq!(Eol::Crlf.line_ending(LineEnding::Lf), LineEnding::Crlf);
    }

    #[test]
    fn a_file_of_one_ending_does_not_say_it_mixes_them() {
        let path = scratch("one-ending.txt");
        fs::write(&path, "one\r\ntwo\r\n").unwrap();
        let document = Workspace::detached().open(&path).unwrap();

        assert!(!document.mixed_endings());
        assert_eq!(document.line_ending(), LineEnding::Crlf);
    }

    #[test]
    fn a_file_that_is_written_in_utf16_opens_and_is_written_back() {
        let path = scratch("utf16.txt");
        // The mark of UTF-16, little endian, and the text in it.
        let mut bytes = vec![0xFF, 0xFE];
        for unit in "hello\n".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        fs::write(&path, &bytes).unwrap();
        let workspace = Workspace::detached();

        let mut document = workspace.open(&path).unwrap();
        assert_eq!(document.saved_text(), "hello\n");
        assert_eq!(document.encoding(), Encoding::Utf16Le);

        workspace.save(&mut document, "hello world\n").unwrap();
        let written = fs::read(&path).unwrap();
        assert_eq!(&written[..2], &[0xFF, 0xFE], "the mark is written back");
        let mut expected = vec![0xFF, 0xFE];
        for unit in "hello world\n".encode_utf16() {
            expected.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(written, expected);
    }

    #[test]
    fn a_file_that_is_written_in_utf16_the_other_way_round_opens_too() {
        let path = scratch("utf16-be.txt");
        let mut bytes = vec![0xFE, 0xFF];
        for unit in "hello\n".encode_utf16() {
            bytes.extend_from_slice(&unit.to_be_bytes());
        }
        fs::write(&path, &bytes).unwrap();

        let document = Workspace::detached().open(&path).unwrap();
        assert_eq!(document.saved_text(), "hello\n");
        assert_eq!(document.encoding(), Encoding::Utf16Be);
    }

    #[test]
    fn a_file_that_is_not_utf8_opens_as_one_byte_for_every_character() {
        let path = scratch("latin1.txt");
        // The bytes of the file are the characters of the text: this is what
        // a file that does not say what it is looks like.
        fs::write(&path, [b'h', b'i', 0xE9]).unwrap();
        let workspace = Workspace::detached();

        let mut document = workspace.open(&path).unwrap();
        assert_eq!(document.saved_text(), "hi\u{e9}");
        assert_eq!(document.encoding(), Encoding::Latin1);

        // The file is written back the way it came.
        workspace.save(&mut document, "hi\u{e9}").unwrap();
        assert_eq!(fs::read(&path).unwrap(), vec![b'h', b'i', 0xE9]);
    }

    #[test]
    fn a_file_in_gbk_opens_and_is_written_back_the_same_way() {
        let path = scratch("gbk.txt");
        // The bytes of "你好，世界" in GBK, and the newline after it.
        let bytes = vec![
            0xC4, 0xE3, 0xBA, 0xC3, 0xA3, 0xAC, 0xCA, 0xC0, 0xBD, 0xE7, 0x0A,
        ];
        fs::write(&path, &bytes).unwrap();
        let workspace = Workspace::detached();

        let mut document = workspace.open(&path).unwrap();
        assert_eq!(
            document.saved_text(),
            "你好，世界\n",
            "the bytes say what they say"
        );
        assert_eq!(document.encoding(), Encoding::Gbk);

        // The file is written back the way it came: the same bytes, in the
        // same encoding.
        workspace.save(&mut document, "你好，世界\n").unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn a_file_in_shift_jis_opens_too() {
        let path = scratch("shift-jis.txt");
        // The bytes of "こんにちは" in Shift_JIS.
        let bytes = vec![
            0x82, 0xB1, 0x82, 0xF1, 0x82, 0xC9, 0x82, 0xBF, 0x82, 0xCD, 0x0A,
        ];
        fs::write(&path, &bytes).unwrap();

        let document = Workspace::detached().open(&path).unwrap();
        assert_eq!(document.saved_text(), "こんにちは\n");
        assert_eq!(document.encoding(), Encoding::ShiftJis);
    }

    #[test]
    fn the_encoding_the_person_named_is_used_for_the_files_that_do_not_say() {
        let path = scratch("named-encoding.txt");
        // The bytes of "你好" in GBK.
        let bytes = vec![0xC4, 0xE3, 0xBA, 0xC3];
        fs::write(&path, &bytes).unwrap();

        let mut workspace = Workspace::detached();
        workspace.set_the_encoding(Some(Encoding::Gbk));
        assert_eq!(workspace.encoding(), Some(Encoding::Gbk));

        let mut document = workspace.open(&path).unwrap();
        assert_eq!(document.saved_text(), "你好");
        assert_eq!(document.encoding(), Encoding::Gbk);

        // The file is written back in the encoding it was read in.
        workspace.save(&mut document, "你们好").unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            vec![0xC4, 0xE3, 0xC3, 0xC7, 0xBA, 0xC3],
            "the file is still GBK"
        );
    }

    #[test]
    fn a_new_file_of_a_workspace_of_gbk_is_written_in_gbk() {
        let path = scratch("new-in-gbk.txt");
        let _ = fs::remove_file(&path);
        let mut workspace = Workspace::detached();
        workspace.set_the_encoding(Some(Encoding::Gbk));

        let mut document = workspace.a_new_document(&path);
        assert_eq!(document.encoding(), Encoding::Gbk);
        workspace.save_as(&mut document, &path, "你好").unwrap();
        assert_eq!(fs::read(&path).unwrap(), vec![0xC4, 0xE3, 0xBA, 0xC3]);
    }

    #[test]
    fn a_text_that_the_encoding_cannot_hold_is_not_written() {
        let path = scratch("latin1-chinese.txt");
        // The byte is not a character of UTF-8: the file is not UTF-8.
        fs::write(&path, [b'h', 0xE9]).unwrap();
        let workspace = Workspace::detached();

        let mut document = workspace.open(&path).unwrap();
        assert_eq!(document.encoding(), Encoding::Latin1);
        let error = workspace.save(&mut document, "hi\u{4e2d}").unwrap_err();
        assert!(
            matches!(error, WorkspaceError::CannotBeWritten { .. }),
            "the text would lose a character on the way to the disk"
        );
        assert_eq!(
            fs::read(&path).unwrap(),
            vec![b'h', 0xE9],
            "the file is left alone"
        );
    }

    #[test]
    fn refuses_to_overwrite_a_file_that_changed_on_disk() {
        let path = scratch("changed.txt");
        fs::write(&path, "first\n").unwrap();
        let workspace = Workspace::detached();
        let mut document = workspace.open(&path).unwrap();

        // Something else writes the file after the editor opened it.
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&path, "second, and longer\n").unwrap();

        let error = workspace.save(&mut document, "mine\n").unwrap_err();
        assert!(matches!(error, WorkspaceError::ChangedOnDisk { .. }));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "second, and longer\n",
            "the outside change must survive"
        );
    }

    #[test]
    fn refuses_to_save_a_file_that_was_deleted() {
        let path = scratch("deleted.txt");
        fs::write(&path, "first\n").unwrap();
        let workspace = Workspace::detached();
        let mut document = workspace.open(&path).unwrap();

        // Something else deletes the file after the editor opened it.
        fs::remove_file(&path).unwrap();

        let error = workspace.save(&mut document, "mine\n").unwrap_err();
        assert!(
            matches!(error, WorkspaceError::ChangedOnDisk { .. }),
            "a deleted file is a changed file, got {error:?}"
        );
        assert!(
            !path.exists(),
            "saving must not bring a deleted file back to life"
        );
    }

    #[test]
    fn reports_a_missing_file() {
        let error = Workspace::detached()
            .open(&scratch("does-not-exist.txt"))
            .unwrap_err();
        assert!(matches!(error, WorkspaceError::Read { .. }));
    }

    #[test]
    fn the_display_path_drops_the_windows_verbatim_prefix() {
        assert_eq!(
            display_path(Path::new(r"\\?\C:\repo\main.rs")),
            r"C:\repo\main.rs"
        );
        assert_eq!(
            display_path(Path::new(r"C:\repo\main.rs")),
            r"C:\repo\main.rs"
        );
    }
}
