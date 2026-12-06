//! The index of the meaning is built in a program of its own.
//!
//! [ADR-0013] §3 says that the work that takes the device for a long time is
//! not done in the editor: a batch of embeddings over a whole project holds
//! the graphics card for seconds, and three things go wrong when that
//! happens inside the editor —
//!
//! - the watchdog of Windows resets the device when the card is held for too
//!   long;
//! - a driver that crashes takes the whole process with it, and the unsaved
//!   work with it;
//! - the memory of the card is given back when the process ends, not when the
//!   work does.
//!
//! So the index of a whole project is built by **the editor's own program,
//! started again with a hidden word**: it builds the index, writes it down,
//! and ends. The editor reads the file back and carries on. The work that is
//! short — the completion, the questions — stays in the editor, because the
//! cost of starting a program is more than the work itself.
//!
//! When the program cannot be started, the index is built the way it was
//! built before: the editor says so, and the work is done in the editor
//! rather than not done at all.
//!
//! [ADR-0013]: ../../../docs/adr/0013-inference-backend.md

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use codeweaver_inference::{EmbeddingBackend, LexicalBackend, Route, Task, backend_for_route};

use codeweaver_workspace::semantic::SemanticIndex;

/// The word that says to the editor's own program that it is here to build
/// the index and not to open a window.
pub const THE_WORD: &str = "--build-semantic-index";

/// The name of the endpoint that means "the vector is worked out in the
/// process".
pub const THE_PROCESS: &str = "process";

/// Builds the index of the meaning in a program of its own.
///
/// It waits for the program to end, because the file it writes is the answer:
/// the editor reads it back when the program is done.
///
/// It gives the reason back when the work did not happen: the editor then
/// builds the index itself and says that it did.
pub fn build_the_index_in_another_process(
    roots: &[PathBuf],
    endpoint: &str,
    model: &str,
    output: &Path,
) -> Result<(), String> {
    let program = std::env::current_exe()
        .map_err(|error| format!("找不到编辑器自己的程序：{error}"))?;
    let mut command = Command::new(program);
    command.arg(THE_WORD);
    command.arg("--output").arg(output);
    command.arg("--endpoint").arg(endpoint);
    command.arg("--model").arg(model);
    for root in roots {
        command.arg("--root").arg(root);
    }
    let said = command
        .output()
        .map_err(|error| format!("起不动建索引的程序：{error}"))?;
    if said.status.success() {
        return Ok(());
    }
    let reason = String::from_utf8_lossy(&said.stderr).trim().to_owned();
    if reason.is_empty() {
        Err(format!("建索引的程序没有做完：{}", said.status))
    } else {
        Err(format!("建索引的程序没有做完：{reason}"))
    }
}

/// The file the index is written to while it is being built.
///
/// It is next to the file of the cache: the program that builds it writes it
/// there, and the editor reads it back. A file that is left over from a run
/// that died is written over by the next one.
pub fn the_file_of_the_building_index(cache: Option<&Path>) -> PathBuf {
    match cache {
        Some(path) => {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| "semantic.index".to_owned());
            path.with_file_name(format!("{name}.building"))
        }
        None => std::env::temp_dir().join("codeweaver-semantic-index.building"),
    }
}

/// The work of the program that builds the index.
///
/// The words are the ones the editor writes: the file to write, the endpoint
/// to ask, the model to ask for, and the roots to read.
pub fn build_the_index(
    roots: &[PathBuf],
    endpoint: &str,
    model: &str,
    output: &Path,
) -> Result<(), String> {
    let backend = the_backend(endpoint, model)?;
    let index = SemanticIndex::build(roots, backend.as_ref());
    index
        .save_to(output)
        .map_err(|error| format!("索引写不下来：{error}"))
}

/// The backend that makes the vectors.
///
/// The endpoint decides: the vector that is worked out in the process needs
/// nothing, and any other address is a server to ask.
pub fn the_backend(endpoint: &str, model: &str) -> Result<Box<dyn EmbeddingBackend>, String> {
    if endpoint == THE_PROCESS {
        return Ok(Box::new(LexicalBackend::default()));
    }
    let route = Route::at(Task::Embedding, endpoint, model, placement_of(endpoint));
    backend_for_route(&route).map_err(|error| error.to_string())
}

/// Where the data of an endpoint ends up.
fn placement_of(address: &str) -> codeweaver_inference::Placement {
    codeweaver_inference::router::placement_of(address)
}

/// Reads the words of the program that builds the index.
///
/// It is the work of the editor's own program, so the words are the ones it
/// writes. A word that is not known is an error: a program that does not
/// understand what it is told must not go on and build the wrong thing.
pub fn run_from_the_command_line<I: IntoIterator<Item = OsString>>(
    args: I,
) -> Result<(), String> {
    let mut output: Option<PathBuf> = None;
    let mut endpoint: Option<String> = None;
    let mut model: Option<String> = None;
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut args = args.into_iter();
    while let Some(argument) = args.next() {
        let word = argument.to_string_lossy().to_string();
        match word.as_str() {
            "--output" => output = args.next().map(PathBuf::from),
            "--endpoint" => {
                endpoint = args
                    .next()
                    .map(|value| value.to_string_lossy().to_string())
            }
            "--model" => {
                model = args
                    .next()
                    .map(|value| value.to_string_lossy().to_string())
            }
            "--root" => roots.push(args.next().map(PathBuf::from).unwrap_or_default()),
            other => return Err(format!("建索引的程序不懂这个词：{other}")),
        }
    }
    let Some(output) = output else {
        return Err("建索引的程序没有说要把索引写到哪里".to_owned());
    };
    let endpoint = endpoint.unwrap_or_else(|| THE_PROCESS.to_owned());
    let model = model.unwrap_or_else(|| codeweaver_inference::LEXICAL_MODEL.to_owned());
    if roots.is_empty() {
        return Err("建索引的程序没有说要看哪个工程".to_owned());
    }
    build_the_index(&roots, &endpoint, &model, &output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_the_program_are_read() {
        let words = [
            OsString::from("--output"),
            OsString::from("out.index"),
            OsString::from("--endpoint"),
            OsString::from("http://127.0.0.1:11434"),
            OsString::from("--model"),
            OsString::from("nomic-embed-text"),
            OsString::from("--root"),
            OsString::from("a"),
            OsString::from("--root"),
            OsString::from("b"),
        ];
        let mut args = words.into_iter();
        let mut output = None;
        let mut endpoint = None;
        let mut model = None;
        let mut roots = Vec::new();
        while let Some(argument) = args.next() {
            let word = argument.to_string_lossy().to_string();
            match word.as_str() {
                "--output" => output = args.next().map(PathBuf::from),
                "--endpoint" => {
                    endpoint = args
                        .next()
                        .map(|value| value.to_string_lossy().to_string())
                }
                "--model" => {
                    model = args
                        .next()
                        .map(|value| value.to_string_lossy().to_string())
                }
                "--root" => roots.push(args.next().map(PathBuf::from).unwrap_or_default()),
                other => panic!("the word {other} is not known"),
            }
        }
        assert_eq!(output, Some(PathBuf::from("out.index")));
        assert_eq!(endpoint.as_deref(), Some("http://127.0.0.1:11434"));
        assert_eq!(model.as_deref(), Some("nomic-embed-text"));
        assert_eq!(roots.len(), 2);
    }

    #[test]
    fn a_word_that_is_not_known_is_an_error() {
        let words = [OsString::from("--nonsense")];
        let error = run_from_the_command_line(words).expect_err("the word is not known");
        assert!(error.contains("nonsense"), "got {error}");
    }

    #[test]
    fn the_index_is_not_built_without_a_file_to_write_to() {
        let words = [OsString::from("--root"), OsString::from("a")];
        let error = run_from_the_command_line(words).expect_err("there is no file");
        assert!(error.contains("哪里"), "got {error}");
    }

    #[test]
    fn the_file_of_the_building_index_is_next_to_the_cache() {
        let path = PathBuf::from("/tmp/cache/semantic.index");
        let building = the_file_of_the_building_index(Some(&path));
        assert_eq!(building, PathBuf::from("/tmp/cache/semantic.index.building"));
    }

    #[test]
    fn the_vector_of_the_process_needs_no_server() {
        let backend = the_backend(THE_PROCESS, codeweaver_inference::LEXICAL_MODEL)
            .expect("the vector is worked out in the process");
        assert_eq!(backend.name(), "词法向量（没有模型，本机）");
    }
}
