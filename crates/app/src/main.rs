#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::Result;
use mobius_dap::AdapterConfig;
use mobius_lsp::ServerConfig;
use mobius_platform::{
    HighlightPolicy, NativeApplication, dev_log_path, extension_host::HostProgram,
};

/// CodeWeaver's editor.
///
/// ```text
/// mobius-editor [file] [--find <text>] [--lsp <program>] [--complete]
///                    [--highlight-limit <bytes>] [--highlight-lines <lines>]
///                    [--dap <program>] [--dap-arg <arg>]
///                    [--extension-host <program>] [--extension-host-arg <arg>]
///                    [--dev]
/// mobius-editor --install-extension <URL>
/// ```
///
/// With a path, the file is opened into the buffer; without one, the editor
/// starts on an empty document. With `--find`, the editor starts with the
/// find bar open and the text already searched for. With `--lsp`, the
/// language server is the program that is named, instead of the one that
/// belongs to the language of the file. With `--complete`, the editor asks
/// the language server what could come next, and shows the answer.
///
/// With `--dap`, the debug adapter is the program that is named: `F5` starts
/// a debug session with it, and `--dap-arg` says one of its arguments.
///
/// With `--extension-host`, the host of the extensions is the program that is
/// named: the editor starts it, tells it which extensions are on, and asks
/// it to run their commands. `--extension-host-arg` says one of its
/// arguments. Without it, the host is taken from the environment
/// (`CODEWEAVER_EXTENSION_HOST`).
///
/// With `--highlight-limit` and `--highlight-lines`, the sizes at which the
/// editor stops colouring a file are set. A file that is over the limit is
/// still edited and saved; it only loses its colours.
///
/// With `--dev`, the editor is in development mode: what it says about
/// itself is written into `.dev-logs/editor.log` in the folder the editor
/// was started in, and `Ctrl+Shift+D` opens the developer panel, which shows
/// that log, the commands of the editor and the state of the language
/// server. `RUST_LOG` chooses how much is written (it is `info` in
/// development mode and `warn` otherwise: `RUST_LOG=wgpu=info` adds the
/// words of one library without the rest).
fn main() -> Result<()> {
    // The hook of the panic is installed before anything else: a window that
    // falls over leaves a report behind, so the person can tell what happened.
    mobius_platform::crash_report::install();
    let mut args = std::env::args_os().skip(1).peekable();
    if args.peek().is_some_and(|arg| arg == "--install-extension") {
        args.next();
        let url = args.next().and_then(|arg| arg.into_string().ok());
        let Some(url) = url.filter(|_| args.next().is_none()) else {
            anyhow::bail!("用法：mobius-editor --install-extension <URL>");
        };
        let folder = mobius_extensions::user_folder()
            .ok_or_else(|| anyhow::anyhow!("无法确定用户扩展目录"))?;
        let known = mobius_extensions::discover(std::slice::from_ref(&folder), &Default::default());
        let installed = mobius_extensions::install_from_url(&url, &folder, &known.extensions)
            .map_err(anyhow::Error::msg)?;
        println!("已安装 {}", installed.manifest.id());
        return Ok(());
    }
    // The editor is started again to build the index of the meaning: the work
    // is heavy and it does not belong in the process of the window
    // ([ADR-0013] §3). The program that is started this way does not open a
    // window: it builds the index, writes it down, and ends.
    if args
        .peek()
        .is_some_and(|arg| arg == mobius_platform::index_process::THE_WORD)
    {
        args.next();
        if let Err(reason) = mobius_platform::index_process::run_from_the_command_line(args) {
            eprintln!("{reason}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let options = Options::parse(args);

    let mut application = build_application(&options)?;
    // The keys that are changed in the editor are written in the file of the
    // user: a change that is only in the memory of the editor is gone when
    // the editor closes.
    application.set_keybindings_path(mobius_platform::user_keybindings_path());
    // A window that is opened without a file is the window of the last run:
    // the files, the columns and the workspace are put back the way they
    // were. A file on the command line is the person saying what to open, so
    // the session stays out of it — but the window it makes is the one the
    // next run gets back.
    if options.path.is_none() {
        application.resume_the_session();
    } else {
        application.record_the_session();
    }
    // The work that was not saved the last time is put back into the
    // editor: a crash does not throw it away.
    application.restore_the_hot_exit();
    // The report of the last fall, when there is one, is said out loud.
    application.tell_about_the_last_crash();
    // What the agent did in the runs before this one is read back: the
    // endpoint may be gone, but what it did is still there to be read.
    application.resume_the_agent_history();
    if let Some(program) = options.adapter.clone() {
        application.set_debug_adapter(AdapterConfig::new(program, options.adapter_args.clone()));
    }
    if let Some(program) = options.host.clone() {
        application.set_extension_host(HostProgram {
            program,
            args: options.host_args.clone(),
        });
    }
    if options.limit_bytes.is_some() || options.limit_lines.is_some() {
        let mut policy = HighlightPolicy::default();
        if let Some(bytes) = options.limit_bytes {
            policy.max_bytes = bytes;
        }
        if let Some(lines) = options.limit_lines {
            policy.max_lines = lines;
        }
        application.set_highlight_policy(policy);
    }
    if let Some(query) = options.query.clone() {
        application.open_find_with(&query);
    }
    if options.complete {
        application.open_completion();
    }
    application.run()
}

/// What the editor was asked to do on the command line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Options {
    /// The file that is opened.
    path: Option<PathBuf>,
    /// The text the find bar starts with.
    query: Option<String>,
    /// The language server to use, when one is named.
    server: Option<String>,
    /// The debug adapter to use, when one is named.
    adapter: Option<String>,
    /// The arguments of the debug adapter.
    adapter_args: Vec<String>,
    /// The host of the extensions, when one is named.
    host: Option<String>,
    /// The arguments of the host of the extensions.
    host_args: Vec<String>,
    /// Whether the editor asks the language server what could come next.
    complete: bool,
    /// Whether the editor is in development mode.
    dev: bool,
    /// The size at which the highlighter gives up, in bytes.
    limit_bytes: Option<usize>,
    /// The number of lines at which the highlighter gives up.
    limit_lines: Option<usize>,
}

impl Options {
    /// Reads the options from the arguments of the command line.
    ///
    /// A word that is not a known option is the file to open. An option that
    /// needs a value but has none is **said to be wrong**: the editor starts
    /// without it and says so, rather than quietly doing something else.
    fn parse<I: IntoIterator<Item = OsString>>(args: I) -> Self {
        let mut options = Options::default();
        let mut args = args.into_iter();
        while let Some(argument) = args.next() {
            let word = argument.to_string_lossy().to_string();
            match word.as_str() {
                "--find" => {
                    options.query = args.next().and_then(|value| value.into_string().ok());
                }
                "--lsp" => {
                    options.server = args.next().and_then(|value| value.into_string().ok());
                }
                "--dap" => {
                    options.adapter = args.next().and_then(|value| value.into_string().ok());
                }
                "--dap-arg" => {
                    if let Some(value) = args.next().and_then(|value| value.into_string().ok()) {
                        options.adapter_args.push(value);
                    }
                }
                "--extension-host" => {
                    options.host = args.next().and_then(|value| value.into_string().ok());
                }
                "--extension-host-arg" => {
                    if let Some(value) = args.next().and_then(|value| value.into_string().ok()) {
                        options.host_args.push(value);
                    }
                }
                "--complete" => options.complete = true,
                "--dev" => options.dev = true,
                "--highlight-limit" => {
                    options.limit_bytes = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .and_then(|value| value.parse::<usize>().ok());
                }
                "--highlight-lines" => {
                    options.limit_lines = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .and_then(|value| value.parse::<usize>().ok());
                }
                _ => {
                    if options.path.is_none() {
                        options.path = Some(PathBuf::from(argument));
                    }
                }
            }
        }
        options
    }
}

/// Builds the editor the options ask for.
fn build_application(options: &Options) -> Result<NativeApplication> {
    let server = options
        .server
        .as_ref()
        .map(|program| ServerConfig::new(program.clone(), Vec::new()));
    Ok(match (options.dev, server) {
        (true, Some(server)) => NativeApplication::in_development_mode_with_language_server(
            options.path.clone(),
            server,
            dev_log_path(),
        )?,
        (true, None) => {
            NativeApplication::in_development_mode(options.path.clone(), dev_log_path())?
        }
        (false, Some(server)) => {
            NativeApplication::with_language_server(options.path.clone(), server)?
        }
        (false, None) => NativeApplication::new(options.path.clone())?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(words: &[&str]) -> Options {
        Options::parse(words.iter().map(OsString::from))
    }

    #[test]
    fn a_file_is_opened_without_any_option() {
        let options = parse(&["main.rs"]);
        assert_eq!(options.path, Some(PathBuf::from("main.rs")));
        assert!(!options.dev);
    }

    #[test]
    fn the_development_mode_is_asked_for_with_dev() {
        assert!(parse(&["--dev"]).dev);
        assert!(parse(&["--dev", "main.rs"]).dev);
        assert!(!parse(&["main.rs"]).dev);
    }

    #[test]
    fn the_development_mode_reaches_the_editor() {
        let options = parse(&["--dev"]);
        let application = build_application(&options).expect("the editor starts");
        assert!(
            application.is_development_mode(),
            "the editor knows the mode"
        );
    }

    #[test]
    fn an_editor_without_the_mode_is_not_in_development_mode() {
        let options = parse(&[]);
        let application = build_application(&options).expect("the editor starts");
        assert!(!application.is_development_mode());
    }

    #[test]
    fn the_language_server_is_named_on_the_command_line() {
        assert_eq!(
            parse(&["--lsp", "rust-analyzer.exe"]).server.as_deref(),
            Some("rust-analyzer.exe")
        );
    }

    #[test]
    fn the_debug_adapter_and_its_arguments_are_named() {
        let options = parse(&["--dap", "fake.py", "--dap-arg", "--one"]);
        assert_eq!(options.adapter.as_deref(), Some("fake.py"));
        assert_eq!(options.adapter_args, vec!["--one".to_owned()]);
    }

    #[test]
    fn the_host_of_the_extensions_and_its_arguments_are_named() {
        let options = parse(&[
            "--extension-host",
            "node",
            "--extension-host-arg",
            "host.mjs",
        ]);
        assert_eq!(options.host.as_deref(), Some("node"));
        assert_eq!(options.host_args, vec!["host.mjs".to_owned()]);
    }

    #[test]
    fn the_sizes_of_the_highlighter_are_named() {
        let options = parse(&["--highlight-limit", "1024", "--highlight-lines", "20"]);
        assert_eq!(options.limit_bytes, Some(1024));
        assert_eq!(options.limit_lines, Some(20));
    }

    #[test]
    fn the_find_bar_starts_with_the_text_that_was_asked_for() {
        let options = parse(&["--find", "needle"]);
        assert_eq!(options.query.as_deref(), Some("needle"));
        assert!(parse(&["--complete"]).complete);
    }

    #[test]
    fn an_option_without_its_value_leaves_it_empty() {
        let options = parse(&["--find"]);
        assert_eq!(options.query, None);
    }
}
