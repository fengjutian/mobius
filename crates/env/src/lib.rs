//! The environment variables the editor reads.
//!
//! A variable is an interface that no compiler checks. It cannot be renamed
//! with a refactoring tool, its value cannot be typed, and a value that cannot
//! be read is silently the default — which is the worst of the three, because
//! the person who set it believes it took effect.
//!
//! This crate is the one place that says **which** variables exist, what each
//! one means, which value is used when it is not set, and which scope reads
//! it. The list is not documentation that drifts: [`the_test`] walks the tree
//! and fails when a `CODEWEAVER_*` literal is read without being written down
//! here, so a new variable cannot be added without an entry.
//!
//! The readers go through the four functions below instead of `std::env`
//! directly, so that a value which cannot be read says so in the log instead
//! of quietly becoming the default.
//!
//! The list is a **contract**: once a variable is released it cannot be
//! renamed or removed without breaking the runs of everybody who set it. A
//! variable that is only for a check is marked [`Scope::Harness`] precisely to
//! keep that promise narrow.

use std::env;

/// Who a variable is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// A person runs the editor with it, and it changes what the editor does.
    ///
    /// These are the ones that are hard to take back: a released variable is
    /// an interface.
    Product,
    /// A check of the repository uses it: an example, a test, a drill.
    ///
    /// Nothing outside the repository is expected to set these.
    Harness,
}

/// One variable of the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Variable {
    /// The name, exactly as it is written in the environment.
    pub name: &'static str,
    /// What it is for, in one line.
    pub what: &'static str,
    /// The value in force when it is not set.
    ///
    /// `"unset"` means the feature is off, or the code asks for something the
    /// variable does not describe.
    pub default: &'static str,
    /// Who reads it.
    pub scope: Scope,
    /// The module that reads it, for the person who has to change it.
    pub read_by: &'static str,
}

/// Every variable of the editor, in the order of their names.
///
/// The order is checked by a test: a list that is not sorted is a list that
/// hides its own duplicates.
pub const VARIABLES: &[Variable] = &[
    Variable {
        name: "CODEWEAVER_ACP_ARGS",
        what: "The arguments of the command that starts the agent endpoint",
        default: "unset",
        scope: Scope::Product,
        read_by: "platform::services::agent",
    },
    Variable {
        name: "CODEWEAVER_ACP_COMMAND",
        what: "The command that starts the agent endpoint",
        default: "unset",
        scope: Scope::Product,
        read_by: "inference",
    },
    Variable {
        name: "CODEWEAVER_ACP_CWD",
        what: "The folder the agent endpoint is started in",
        default: "unset",
        scope: Scope::Product,
        read_by: "platform::services::agent",
    },
    Variable {
        name: "CODEWEAVER_ACP_RUNTIME_ID",
        what: "The name of the runtime the agent session is started with",
        default: "unset",
        scope: Scope::Product,
        read_by: "platform::app::agent",
    },
    Variable {
        name: "CODEWEAVER_ADAPTER",
        what: "Which GPU adapter is asked for: high-performance, low-power or software",
        default: "high-performance",
        scope: Scope::Product,
        read_by: "render::gpu",
    },
    Variable {
        name: "CODEWEAVER_AGENT_LOCAL",
        what: "Whether the agent endpoint is on this machine",
        default: "unset",
        scope: Scope::Product,
        read_by: "inference::router",
    },
    Variable {
        name: "CODEWEAVER_COMPLETION_BUDGET_MS",
        what: "How long a line completion may take before it is given up",
        default: "unset",
        scope: Scope::Product,
        read_by: "inference::completion",
    },
    Variable {
        name: "CODEWEAVER_COMPLETION_MODEL",
        what: "The model the line completion asks",
        default: "unset",
        scope: Scope::Product,
        read_by: "inference::completion",
    },
    Variable {
        name: "CODEWEAVER_COMPLETION_URL",
        what: "The endpoint of the line completion",
        default: "unset",
        scope: Scope::Product,
        read_by: "inference::completion",
    },
    Variable {
        name: "CODEWEAVER_DATA_DIR",
        what: "The folder the checks keep their data in",
        default: "unset",
        scope: Scope::Harness,
        read_by: "platform::examples::acp_real_runtime",
    },
    Variable {
        name: "CODEWEAVER_DEBUGPY_PYTHON",
        what: "The interpreter the Python adapter is started with",
        default: "unset",
        scope: Scope::Harness,
        read_by: "platform::tests::real_adapter",
    },
    Variable {
        name: "CODEWEAVER_E2E_PATCH",
        what: "Whether the bridge of the end-to-end check sends the patch that the check expects",
        default: "unset",
        scope: Scope::Harness,
        read_by: "the bridge fixture of platform::examples::agent_end_to_end",
    },
    Variable {
        name: "CODEWEAVER_EMBEDDING_MODEL",
        what: "The model the index of the meaning asks",
        default: "unset",
        scope: Scope::Product,
        read_by: "inference",
    },
    Variable {
        name: "CODEWEAVER_EMBEDDING_URL",
        what: "The endpoint of the index of the meaning",
        default: "unset",
        scope: Scope::Product,
        read_by: "inference",
    },
    Variable {
        name: "CODEWEAVER_EXTENSION_HOST",
        what: "The program that runs the extensions",
        default: "unset",
        scope: Scope::Product,
        read_by: "platform::services::extension_host",
    },
    Variable {
        name: "CODEWEAVER_EXTENSION_HOST_ARGS",
        what: "The arguments of the program that runs the extensions",
        default: "unset",
        scope: Scope::Product,
        read_by: "platform::services::extension_host",
    },
    Variable {
        name: "CODEWEAVER_EXTENSION_HOST_PROGRAM",
        what: "The program a check runs the host with",
        default: "unset",
        scope: Scope::Harness,
        read_by: "platform::tests::real_extension_host",
    },
    Variable {
        name: "CODEWEAVER_EXTENSION_HOST_SCRIPT",
        what: "The script a check runs the host with",
        default: "unset",
        scope: Scope::Harness,
        read_by: "platform::tests::real_extension_host",
    },
    Variable {
        name: "CODEWEAVER_EXTENSION_ID",
        what: "The extension the host is running",
        default: "unset",
        scope: Scope::Product,
        read_by: "extension-host::wasm",
    },
    Variable {
        name: "CODEWEAVER_FAULT_DEVICE_LOSS",
        what: "Whether the device of the window is destroyed on purpose",
        default: "unset",
        scope: Scope::Harness,
        read_by: "platform::fault",
    },
    Variable {
        name: "CODEWEAVER_FAULT_REPORT",
        what: "Where the report of the fault drill is written",
        default: "unset",
        scope: Scope::Harness,
        read_by: "platform::fault",
    },
    Variable {
        name: "CODEWEAVER_FRAME_INTERVAL_MS",
        what: "The refresh interval of the screen the frame statistics are read with",
        default: "unset",
        scope: Scope::Product,
        read_by: "render::frame_stats",
    },
    Variable {
        name: "CODEWEAVER_FRAME_STATS",
        what: "The file the frame statistics are written to, when they are measured",
        default: "unset",
        scope: Scope::Product,
        read_by: "render::frame_stats",
    },
    Variable {
        name: "CODEWEAVER_GATE_LATE_RATE",
        what: "How many frames may miss their slot before the gate fails",
        default: "0.001",
        scope: Scope::Harness,
        read_by: "render::gate",
    },
    Variable {
        name: "CODEWEAVER_GATE_P95_MS",
        what: "The p95 of the GPU time of a frame the gate holds to",
        default: "2.0",
        scope: Scope::Harness,
        read_by: "render::gate",
    },
    Variable {
        name: "CODEWEAVER_GLYPH_BUDGET_MB",
        what: "How much of the device the atlas of the glyphs may have",
        default: "256",
        scope: Scope::Product,
        read_by: "render::budget",
    },
    Variable {
        name: "CODEWEAVER_GPU_BUDGET_MS",
        what: "How much GPU time one submission may take",
        default: "4.0",
        scope: Scope::Product,
        read_by: "render::schedule",
    },
    Variable {
        name: "CODEWEAVER_GPU_MEMORY_MB",
        what: "How much memory the device has, because wgpu cannot be asked",
        default: "4096",
        scope: Scope::Product,
        read_by: "render::budget",
    },
    Variable {
        name: "CODEWEAVER_LAYOUT_FILE",
        what: "The file the layout of the window is written to for the checks",
        default: "unset",
        scope: Scope::Harness,
        read_by: "platform::app::session",
    },
    Variable {
        name: "CODEWEAVER_MODEL_VRAM_MB",
        what: "How much of the device is kept for the model and its cache",
        default: "2048",
        scope: Scope::Product,
        read_by: "render::budget",
    },
    Variable {
        name: "CODEWEAVER_PRESENT_MODE",
        what: "How a frame is shown: fifo, mailbox or immediate",
        default: "fifo",
        scope: Scope::Product,
        read_by: "render",
    },
    Variable {
        name: "CODEWEAVER_REPOSITORY",
        what: "The repository the example of the agent runs in",
        default: "unset",
        scope: Scope::Harness,
        read_by: "platform::examples::acp_real_runtime",
    },
    Variable {
        name: "CODEWEAVER_REPO_ROOT",
        what: "The checkout a check runs against",
        default: "unset",
        scope: Scope::Harness,
        read_by: "agent-acp::tests::acp_contract, platform::examples::agent_end_to_end",
    },
    Variable {
        name: "CODEWEAVER_SCRATCH_BUDGET_MB",
        what: "How much of the device the buffers that are used for a moment may have",
        default: "512",
        scope: Scope::Product,
        read_by: "render::budget",
    },
    Variable {
        name: "CODEWEAVER_TEST_ENV",
        what: "The environment the fake language server is started with",
        default: "unset",
        scope: Scope::Harness,
        read_by: "lsp::bin::fake-lsp-server, lsp::tests::client",
    },
    Variable {
        name: "CODEWEAVER_TEST_NODE",
        what: "The node the checks that need one run with",
        default: "unset",
        scope: Scope::Harness,
        read_by: "platform::app::tests",
    },
    Variable {
        name: "CODEWEAVER_TEXTURE_BUDGET_MB",
        what: "How much of the device the pictures and the frames of the video may have",
        default: "1024",
        scope: Scope::Product,
        read_by: "render::budget",
    },
    Variable {
        name: "CODEWEAVER_WASM_CPU_BUDGET",
        what: "How much processor time an extension may take",
        default: "unset",
        scope: Scope::Product,
        read_by: "extension-host::wasm",
    },
    Variable {
        name: "CODEWEAVER_WASM_MEMORY_MB",
        what: "How much memory an extension may have",
        default: "unset",
        scope: Scope::Product,
        read_by: "extension-host::wasm",
    },
    Variable {
        name: "CODEWEAVER_WORKTREE_ROOT",
        what: "The folder the example of the agent makes its worktrees in",
        default: "unset",
        scope: Scope::Harness,
        read_by: "platform::examples::acp_real_runtime",
    },
];

/// The entry of a variable, when it is written down.
pub fn named(name: &str) -> Option<&'static Variable> {
    VARIABLES.iter().find(|variable| variable.name == name)
}

/// The text of a variable, trimmed, when it is set to something.
///
/// An empty value is not a value: it is read as unset, which is the reading
/// that does not make a feature appear with nothing in it.
pub fn text(name: &str) -> Option<String> {
    let raw = env::var(name).ok()?;
    if raw.trim().is_empty() {
        return None;
    }
    Some(raw)
}

/// The number of a variable, when it is set to a positive whole number.
///
/// A value that is set but cannot be read is **said out loud** and then read
/// as unset: a run that was given `4 GB` instead of `4096` must not go on as
/// if it had been given nothing without saying so.
pub fn number(name: &str) -> Option<u64> {
    let raw = env::var(name).ok()?;
    match parse_number(&raw) {
        Some(value) => Some(value),
        None => {
            tracing::warn!(
                "{name} is set to {raw:?}, which is not a positive whole number; it is ignored"
            );
            None
        }
    }
}

/// The number of a variable, when it is set to a positive fraction.
pub fn float(name: &str) -> Option<f32> {
    let raw = env::var(name).ok()?;
    match parse_float(&raw) {
        Some(value) => Some(value),
        None => {
            tracing::warn!(
                "{name} is set to {raw:?}, which is not a positive number; it is ignored"
            );
            None
        }
    }
}

/// Whether a variable is set to a value that means "on".
///
/// The value is read the way a person writes one: `0`, `false`, `no` and
/// `off` mean off, and so does an empty value; everything else means on.
pub fn flag(name: &str) -> bool {
    match env::var(name) {
        Ok(raw) => parse_flag(&raw),
        Err(_) => false,
    }
}

/// Whether a variable is set at all, whatever it is set to.
pub fn is_set(name: &str) -> bool {
    env::var_os(name).is_some()
}

/// A positive whole number, or nothing.
fn parse_number(raw: &str) -> Option<u64> {
    raw.trim().parse::<u64>().ok().filter(|value| *value > 0)
}

/// A positive fraction, or nothing.
fn parse_float(raw: &str) -> Option<f32> {
    raw.trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0)
}

/// Whether the text of a variable means "on".
fn parse_flag(raw: &str) -> bool {
    let raw = raw.trim();
    if raw.is_empty() {
        return false;
    }
    !matches!(
        raw.to_ascii_lowercase().as_str(),
        "0" | "false" | "no" | "off"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    #[test]
    fn every_variable_is_named_once() {
        let mut seen = BTreeSet::new();
        for variable in VARIABLES {
            assert!(
                seen.insert(variable.name),
                "{} is written down twice",
                variable.name
            );
        }
    }

    #[test]
    fn the_names_are_in_order() {
        let mut sorted: Vec<&str> = VARIABLES.iter().map(|variable| variable.name).collect();
        let written = sorted.clone();
        sorted.sort_unstable();
        assert_eq!(written, sorted, "the list of the variables is not sorted");
    }

    #[test]
    fn every_variable_says_what_it_is_for() {
        for variable in VARIABLES {
            assert!(
                !variable.what.trim().is_empty(),
                "{} does not say what it is for",
                variable.name
            );
            assert!(
                !variable.default.trim().is_empty(),
                "{} does not say what it is when it is not set",
                variable.name
            );
            assert!(
                !variable.read_by.trim().is_empty(),
                "{} does not say who reads it",
                variable.name
            );
        }
    }

    /// The promise of the crate: a variable cannot be read without an entry.
    ///
    /// The tree is walked instead of trusted: a literal is a literal, and the
    /// one that is read from an environment this module never heard of is the
    /// one that is wrong.
    #[test]
    fn every_variable_the_tree_reads_is_written_down() {
        // The tests of a crate run from the folder of the crate, and the
        // crates are two folders above this one.
        let root = Path::new("../..").join("crates");
        assert!(
            root.is_dir(),
            "the tree of the crates is not next to this crate: {}",
            root.display()
        );
        let mut found = BTreeSet::new();
        walk(&root, &mut found);
        let known: BTreeSet<String> = VARIABLES
            .iter()
            .map(|variable| variable.name.to_owned())
            .collect();
        let unknown: Vec<&String> = found.difference(&known).collect();
        assert!(
            unknown.is_empty(),
            "these variables are read but are not written down in VARIABLES: {unknown:?}"
        );
    }

    fn walk(folder: &Path, found: &mut BTreeSet<String>) {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                // The build output of the crates that are built on their own
                // is not source, and it is not small.
                if path.file_name().is_some_and(|name| name == "target") {
                    continue;
                }
                walk(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                collect(&text, found);
            }
        }
    }

    /// Reads the string literals of a file and keeps the variable names in them.
    fn collect(text: &str, found: &mut BTreeSet<String>) {
        let mut rest = text;
        while let Some(start) = rest.find('"') {
            rest = &rest[start + 1..];
            let Some(end) = rest.find('"') else {
                return;
            };
            let literal = &rest[..end];
            rest = &rest[end + 1..];
            let Some(name) = literal.strip_prefix("CODEWEAVER_") else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            if name.chars().all(|letter| {
                letter.is_ascii_uppercase() || letter.is_ascii_digit() || letter == '_'
            }) {
                found.insert(literal.to_owned());
            }
        }
    }

    #[test]
    fn an_empty_value_is_not_a_value() {
        assert_eq!(parse_number(""), None);
        assert_eq!(parse_number("  "), None);
        assert!(!parse_flag(""));
        assert!(!parse_flag("  "));
    }

    #[test]
    fn a_number_is_read_the_way_a_person_writes_one() {
        assert_eq!(parse_number("4096"), Some(4096));
        assert_eq!(parse_number(" 8192 "), Some(8192));
        // A quota of zero is a quota that is not there: it is not a number.
        assert_eq!(parse_number("0"), None);
        assert_eq!(parse_number("-4"), None);
        assert_eq!(parse_number("4 GB"), None);
        assert_eq!(parse_number("4.0"), None);
    }

    #[test]
    fn a_fraction_is_read_the_way_a_person_writes_one() {
        assert_eq!(parse_float("2"), Some(2.0));
        assert_eq!(parse_float("0.001"), Some(0.001));
        assert_eq!(parse_float("0"), None);
        assert_eq!(parse_float("inf"), None);
        assert_eq!(parse_float("NaN"), None);
        assert_eq!(parse_float("two"), None);
    }

    #[test]
    fn a_flag_is_off_when_it_says_off() {
        assert!(parse_flag("1"));
        assert!(parse_flag("yes"));
        assert!(parse_flag("true"));
        assert!(parse_flag("on"));
        assert!(!parse_flag("0"));
        assert!(!parse_flag("FALSE"));
        assert!(!parse_flag("no"));
        assert!(!parse_flag("off"));
    }

    #[test]
    fn a_name_that_is_not_written_down_is_not_found() {
        // Built from two pieces on purpose: a whole literal would be a variable
        // that the walk of the tree finds and this list does not have.
        let unknown = concat!("CODEWEAVER_", "A_VARIABLE_THAT_DOES_NOT_EXIST");
        assert!(named("CODEWEAVER_GPU_MEMORY_MB").is_some());
        assert!(named(unknown).is_none());
    }

    /// The readers must not panic on a machine that sets nothing.
    #[test]
    fn nothing_set_is_nothing_read() {
        let name = concat!("CODEWEAVER_", "A_VARIABLE_THAT_IS_NEVER_SET");
        assert_eq!(text(name), None);
        assert_eq!(number(name), None);
        assert_eq!(float(name), None);
        assert!(!flag(name));
        assert!(!is_set(name));
    }

    /// The path of a crate of the tree, for the check that walks it.
    #[allow(dead_code)]
    fn the_tree() -> PathBuf {
        Path::new("..").join("crates")
    }
}
