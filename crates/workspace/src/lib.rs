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
pub mod ignore;
pub mod index;
pub mod search;
pub mod secrets;
pub mod semantic;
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
    /// The ending of a text, when it is written with one ending throughout.
    ///
    /// A file that mixes `\n` and `\r\n` is read as it is: turning it into a
    /// file of one ending would rewrite lines nobody touched.
    fn of(text: &str) -> Self {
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
                        return LineEnding::Lf;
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
        if crlf && !lone_lf {
            LineEnding::Crlf
        } else {
            LineEnding::Lf
        }
    }

    /// The text as the editor sees it: `\n` between the lines.
    fn to_the_editor(self, text: &str) -> String {
        match self {
            LineEnding::Lf => text.to_owned(),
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
    /// Whether the file starts with a byte-order mark.
    ///
    /// The mark is not part of the text, but it was part of the file and it
    /// is written back: a file that loses it is a file that changed for no
    /// reason.
    has_bom: bool,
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

    /// Whether `text` differs from what is on disk.
    pub fn is_dirty(&self, text: &str) -> bool {
        text != self.saved_text
    }

    /// The bytes the file has when `text` is written to it.
    fn as_the_file_has_it(&self, text: &str) -> String {
        let mut written = String::with_capacity(text.len() + 3);
        if self.has_bom {
            written.push('\u{feff}');
        }
        written.push_str(&self.line_ending.to_the_file(text));
        written
    }
}

/// Reads and writes the files of a workspace.
#[derive(Clone, Debug, Default)]
pub struct Workspace {
    root: Option<PathBuf>,
}

impl Workspace {
    /// A workspace rooted at `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Workspace {
            root: Some(root.into()),
        }
    }

    /// A workspace with no root, used for single files.
    pub fn detached() -> Self {
        Workspace { root: None }
    }

    /// The workspace root, if it has one.
    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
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
        let (text, has_bom) = decode_utf8(path, &bytes)?;
        let line_ending = LineEnding::of(&text);
        let fingerprint = Fingerprint::of(path)?;
        Ok(Document {
            path: path.to_path_buf(),
            saved_text: line_ending.to_the_editor(&text),
            fingerprint,
            line_ending,
            has_bom,
        })
    }

    /// Writes `text` to the document's file.
    ///
    /// The write is refused when the file changed on disk since it was
    /// opened: overwriting somebody else's change is worse than failing. A
    /// file that is no longer there changed too, and writing it back would
    /// bring back a file that was deleted on purpose.
    pub fn save(&self, document: &mut Document, text: &str) -> Result<(), WorkspaceError> {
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
    pub fn save_as(
        &self,
        document: &mut Document,
        path: &Path,
        text: &str,
    ) -> Result<(), WorkspaceError> {
        write_text(path, &document.as_the_file_has_it(text))?;
        document.path = path.to_path_buf();
        document.saved_text = text.to_owned();
        document.fingerprint = Fingerprint::of(path)?;
        Ok(())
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

/// Decodes bytes as UTF-8 text, and says whether a byte-order mark was there.
///
/// The mark is not part of the text; it is remembered so that the file is
/// written back with the mark it came with.
fn decode_utf8(path: &Path, bytes: &[u8]) -> Result<(String, bool), WorkspaceError> {
    let (bytes, has_bom) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(rest) => (rest, true),
        None => (bytes, false),
    };
    let text = String::from_utf8(bytes.to_vec()).map_err(|_| WorkspaceError::NotUtf8 {
        path: path.to_path_buf(),
    })?;
    Ok((text, has_bom))
}

/// Writes text to a file.
fn write_text(path: &Path, text: &str) -> Result<(), WorkspaceError> {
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
        assert_eq!(document.saved_text(), original);

        workspace.save(&mut document, original).unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            original.as_bytes(),
            "a file of mixed endings is not rewritten"
        );
    }

    #[test]
    fn rejects_a_file_that_is_not_utf8() {
        let path = scratch("binary.bin");
        fs::write(&path, [0xFF, 0xFE, 0x00]).unwrap();
        let error = Workspace::detached().open(&path).unwrap_err();
        assert!(matches!(error, WorkspaceError::NotUtf8 { .. }));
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
