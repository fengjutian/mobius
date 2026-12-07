//! Reading the problems out of what a task says.
//!
//! A task that says nothing about where it failed leaves the person guessing.
//! VS Code reads the problems out of the output with a **problem matcher**:
//! a pattern that says what a line of an error looks like, and which part of
//! that line is the file, which the line, and which the message.
//!
//! The matchers that are known are the ones VS Code has
//! (`vs/workbench/contrib/tasks/common/problemMatcher.ts`): `$gcc`, `$tsc`,
//! `$eslint-compact`, `$go` and the rest. `$rustc` is ours: the shape of the
//! output of `rustc` is not in that list, and this editor is a Rust one.
//!
//! A matcher may also be **written out** in the file of the tasks, the way
//! VS Code allows:
//!
//! ```json
//! {
//!   "owner": "my-tool",
//!   "pattern": {
//!     "regexp": "^(.*):(\\d+): (.*)$",
//!     "file": 1, "line": 2, "message": 3
//!   }
//! }
//! ```

use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::Value;

use crate::config::tasks_json::MatcherSpec;

/// How bad a problem is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// The program did not do what it should.
    Error,
    /// The program did what it should, but something is off.
    Warning,
    /// Something worth knowing.
    Info,
}

impl Severity {
    /// The name of the severity, as it is written in a matcher.
    pub fn of_a_word(word: &str) -> Option<Self> {
        match word.to_lowercase().as_str() {
            "error" | "fatal error" => Some(Severity::Error),
            "warning" | "warn" => Some(Severity::Warning),
            "info" => Some(Severity::Info),
            _ => None,
        }
    }

    /// The name of the severity in the language of the interface.
    pub fn text(self) -> &'static str {
        match self {
            Severity::Error => "错误",
            Severity::Warning => "警告",
            Severity::Info => "提示",
        }
    }
}

/// A problem that a task found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The file the problem is in.
    pub path: PathBuf,
    /// The line of the file, counted from one.
    pub line: u32,
    /// The column of the line, counted from one.
    pub column: u32,
    /// How bad it is.
    pub severity: Severity,
    /// What the problem is.
    pub message: String,
    /// The name the tool gave the problem, when it gave one.
    pub code: Option<String>,
    /// Which tool found it.
    pub source: String,
}

/// One pattern of a matcher.
struct Pattern {
    regex: Regex,
    /// Which group of the match is the file.
    file: Option<usize>,
    /// Which group is the line.
    line: Option<usize>,
    /// Which group is the column.
    column: Option<usize>,
    /// Which group holds the line and the column together.
    location: Option<usize>,
    /// Which group is the severity.
    severity: Option<usize>,
    /// Which group is the message.
    message: Option<usize>,
    /// Which group is the name of the problem.
    code: Option<usize>,
    /// Whether the pattern may match more than once.
    ///
    /// The last pattern of a matcher may loop: the file is said once and
    /// then every error under it is one problem.
    loops: bool,
}

/// What the patterns that have matched so far gave.
#[derive(Clone, Debug, Default)]
struct Parts {
    file: Option<String>,
    line: Option<u32>,
    column: Option<u32>,
    severity: Option<Severity>,
    message: Option<String>,
    code: Option<String>,
}

/// A matcher: the patterns that read the problems out of the output.
pub struct Matcher {
    patterns: Vec<Pattern>,
    /// Which tool the problems are from.
    source: String,
    /// The folder the paths that are not whole are read against.
    root: PathBuf,
    /// Which pattern is expected now.
    at: usize,
    /// What the patterns that have matched gave.
    parts: Parts,
    /// The severity of the problems, when the matcher says one.
    default_severity: Option<Severity>,
}

impl Matcher {
    /// The matcher that is called that.
    ///
    /// The names are the ones VS Code has, plus `$rustc` for this editor.
    pub fn named(name: &str, root: &Path) -> Result<Self, String> {
        let (patterns, source) = the_known_matcher(name)?;
        Ok(Self {
            patterns,
            source,
            root: root.to_path_buf(),
            at: 0,
            parts: Parts::default(),
            default_severity: None,
        })
    }

    /// The matcher that one entry of the file of the tasks holds.
    pub fn of_a_spec(spec: &MatcherSpec, root: &Path) -> Result<Self, String> {
        match spec {
            MatcherSpec::Named(name) => Self::named(name, root),
            MatcherSpec::Custom(value) => Self::of_a_written_one(value, root),
        }
    }

    /// The matcher that is written out in the file of the tasks.
    pub fn of_a_written_one(value: &Value, root: &Path) -> Result<Self, String> {
        let source = value["owner"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| "external".to_owned());
        let default_severity = value["severity"]
            .as_str()
            .and_then(Severity::of_a_word);
        let pattern = &value["pattern"];
        let patterns = match pattern {
            Value::Array(list) => {
                let mut patterns = Vec::new();
                for item in list {
                    patterns.push(the_pattern_of(item)?);
                }
                patterns
            }
            Value::Object(_) => vec![the_pattern_of(pattern)?],
            _ => return Err("匹配器里没有 pattern".to_owned()),
        };
        if patterns.is_empty() {
            return Err("匹配器里没有 pattern".to_owned());
        }
        Ok(Self {
            patterns,
            source,
            root: root.to_path_buf(),
            at: 0,
            parts: Parts::default(),
            default_severity,
        })
    }

    /// Which tool the problems are from.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Reads one line of the output of the task.
    ///
    /// A line may be part of a problem that is spread over more than one
    /// line: the matcher remembers what it has read and gives the problem
    /// back when the last line of it has come.
    pub fn feed(&mut self, line: &str) -> Option<Problem> {
        // The pattern that is expected now.
        if let Some(captures) = self.patterns[self.at].regex.captures(line) {
            return self.take(&captures, self.at);
        }
        // The line may be the beginning of a new sequence.
        if let Some(captures) = self.patterns[0].regex.captures(line) {
            self.parts = Parts::default();
            return self.take(&captures, 0);
        }
        // Nothing of it: the sequence that was being read is broken.
        self.parts = Parts::default();
        self.at = 0;
        None
    }

    /// What the match gave.
    fn take(&mut self, captures: &regex::Captures<'_>, at: usize) -> Option<Problem> {
        self.parts.add(captures, &self.patterns[at]);
        if at + 1 < self.patterns.len() {
            self.at = at + 1;
            return None;
        }
        let parts = self.parts.clone();
        // The last pattern may loop: the next line may be another problem
        // under the same file.
        if !self.patterns[at].loops {
            self.at = 0;
            self.parts = Parts::default();
        }
        self.the_problem_of(parts)
    }

    /// The problem that the parts hold.
    fn the_problem_of(&self, parts: Parts) -> Option<Problem> {
        let file = parts.file?;
        let message = parts.message?;
        let severity = parts
            .severity
            .or(self.default_severity)
            .unwrap_or(Severity::Error);
        let path = self.the_path_of(&file);
        Some(Problem {
            path,
            line: parts.line.unwrap_or(1),
            column: parts.column.unwrap_or(1),
            severity,
            message,
            code: parts.code,
            source: self.source.clone(),
        })
    }

    /// The file the problem is in.
    ///
    /// A path that is not whole is read against the folder of the project:
    /// the task was run there, and that is where its files are.
    fn the_path_of(&self, file: &str) -> PathBuf {
        let path = PathBuf::from(file);
        if path.is_absolute() {
            return path;
        }
        self.root.join(path)
    }
}

impl Parts {
    /// What the match gave.
    fn add(&mut self, captures: &regex::Captures<'_>, pattern: &Pattern) {
        if let Some(index) = pattern.file
            && let Some(text) = the_group(captures, index)
        {
            self.file = Some(text);
        }
        if let Some(index) = pattern.line
            && let Some(number) = the_number(captures, index)
        {
            self.line = Some(number);
        }
        if let Some(index) = pattern.column
            && let Some(number) = the_number(captures, index)
        {
            self.column = Some(number);
        }
        if let Some(index) = pattern.location
            && let Some(text) = the_group(captures, index)
        {
            let (line, column) = the_line_and_the_column(&text);
            self.line = Some(line);
            self.column = Some(column);
        }
        if let Some(index) = pattern.severity
            && let Some(text) = the_group(captures, index)
            && let Some(severity) = Severity::of_a_word(&text)
        {
            self.severity = Some(severity);
        }
        if let Some(index) = pattern.message
            && let Some(text) = the_group(captures, index)
        {
            self.message = Some(text);
        }
        if let Some(index) = pattern.code
            && let Some(text) = the_group(captures, index)
        {
            self.code = Some(text.trim_matches(|c| c == '[' || c == ']').to_owned());
        }
    }
}

/// The text of one group of the match.
fn the_group(captures: &regex::Captures<'_>, index: usize) -> Option<String> {
    captures.get(index).map(|group| group.as_str().to_owned())
}

/// The number of one group of the match.
fn the_number(captures: &regex::Captures<'_>, index: usize) -> Option<u32> {
    captures
        .get(index)
        .and_then(|group| group.as_str().trim().parse::<u32>().ok())
}

/// The line and the column of a place that is written as one group.
///
/// The place may be `12`, `12,5` or `12,5,13,7`: the first two are the
/// beginning of the problem, the last two its end.
fn the_line_and_the_column(place: &str) -> (u32, u32) {
    let parts: Vec<&str> = place.split(',').collect();
    let number = |at: usize| -> u32 {
        parts
            .get(at)
            .and_then(|part| part.trim().parse::<u32>().ok())
            .unwrap_or(1)
    };
    (number(0), number(1))
}

/// The pattern that one entry of a written matcher holds.
fn the_pattern_of(value: &Value) -> Result<Pattern, String> {
    let Some(text) = value["regexp"].as_str() else {
        return Err("匹配器的 pattern 里没有 regexp".to_owned());
    };
    let regex = Regex::new(text).map_err(|error| format!("匹配器的正则写错了：{error}"))?;
    Ok(Pattern {
        regex,
        file: the_index_of(value, "file"),
        line: the_index_of(value, "line"),
        column: the_index_of(value, "character").or_else(|| the_index_of(value, "column")),
        location: the_index_of(value, "location"),
        severity: the_index_of(value, "severity"),
        message: the_index_of(value, "message"),
        code: the_index_of(value, "code"),
        loops: value["loop"].as_bool().unwrap_or(false),
    })
}

/// Which group of the match a field names.
fn the_index_of(value: &Value, name: &str) -> Option<usize> {
    value[name].as_u64().map(|index| index as usize)
}

/// The matchers that are known.
fn the_known_matcher(name: &str) -> Result<(Vec<Pattern>, String), String> {
    let (source, patterns): (&str, Vec<(&str, PatternSpec)>) = match name {
        "$rustc" => ("rust", vec![("$rustc-message", PatternSpec::RustcMessage), ("$rustc-place", PatternSpec::RustcPlace)]),
        "$gcc" => ("gcc", vec![("$gcc", PatternSpec::Gcc)]),
        "$tsc" => ("ts", vec![("$tsc", PatternSpec::Tsc)]),
        "$eslint-compact" => ("eslint", vec![("$eslint-compact", PatternSpec::EslintCompact)]),
        "$eslint-stylish" => (
            "eslint",
            vec![
                ("$eslint-stylish-file", PatternSpec::EslintStylishFile),
                ("$eslint-stylish-problem", PatternSpec::EslintStylishProblem),
            ],
        ),
        "$go" => ("go", vec![("$go", PatternSpec::Go)]),
        "$msCompile" => ("cpp", vec![("$msCompile", PatternSpec::MsCompile)]),
        _ => return Err(format!("没有叫「{name}」的匹配器")),
    };
    let mut compiled = Vec::new();
    for (label, spec) in patterns {
        compiled.push(the_pattern_of_the_kind(spec, label)?);
    }
    Ok((compiled, source.to_owned()))
}

/// The shape of one of the matchers that are known.
enum PatternSpec {
    /// The line of a message of `rustc`.
    RustcMessage,
    /// The line that says where the message of `rustc` is.
    RustcPlace,
    /// The line of an error of a C compiler.
    Gcc,
    /// The line of an error of the TypeScript compiler.
    Tsc,
    /// The line of an error of eslint, in its short form.
    EslintCompact,
    /// The line that names the file the errors are in.
    EslintStylishFile,
    /// The line of an error of eslint, in its long form.
    EslintStylishProblem,
    /// The line of an error of the Go compiler.
    Go,
    /// The line of an error of the Microsoft compiler.
    MsCompile,
}

/// The pattern of one of the matchers that are known.
fn the_pattern_of_the_kind(spec: PatternSpec, label: &str) -> Result<Pattern, String> {
    let (regexp, file, line, column, location, severity, message, code, loops) = match spec {
        PatternSpec::RustcMessage => (
            r"^(error|warning)(\[[^\]]+\])?:\s*(.*)$",
            None,
            None,
            None,
            None,
            Some(1),
            Some(3),
            Some(2),
            false,
        ),
        PatternSpec::RustcPlace => (
            r"^\s*-->\s*(.+):(\d+)(?::(\d+))?\s*$",
            Some(1),
            Some(2),
            Some(3),
            None,
            None,
            None,
            None,
            false,
        ),
        PatternSpec::Gcc => (
            r"^(.+):(\d+)(?::(\d+))?:\s+(fatal error|error|warning|note):\s+(.*)$",
            Some(1),
            Some(2),
            Some(3),
            None,
            Some(4),
            Some(5),
            None,
            false,
        ),
        PatternSpec::Tsc => (
            r"^(.+)\((\d+),(\d+)\):\s+(error|warning|info)\s+(.*)$",
            Some(1),
            Some(2),
            Some(3),
            None,
            Some(4),
            Some(5),
            None,
            false,
        ),
        PatternSpec::EslintCompact => (
            r"^(.+):\sline\s(\d+),\scol\s(\d+),\s(Error|Warning|Info)\s-\s(.+)\s\((.+)\)$",
            Some(1),
            Some(2),
            Some(3),
            None,
            Some(4),
            Some(5),
            Some(6),
            false,
        ),
        PatternSpec::EslintStylishFile => (
            r"^((?:[a-zA-Z]:)*[./\\]+.*?)$",
            Some(1),
            None,
            None,
            None,
            None,
            None,
            None,
            false,
        ),
        PatternSpec::EslintStylishProblem => (
            r"^\s+(\d+):(\d+)\s+(error|warning|info)\s+(.+?)(?:\s\s+(.*))?$",
            None,
            Some(1),
            Some(2),
            None,
            Some(3),
            Some(4),
            Some(5),
            true,
        ),
        PatternSpec::Go => (
            r"^([^:]*: )?((.:)?[^:]*):(\d+)(:(\d+))?: (.*)$",
            Some(2),
            Some(4),
            Some(6),
            None,
            None,
            Some(7),
            None,
            false,
        ),
        PatternSpec::MsCompile => (
            r"^\s*(?:\s*\d+>)?(\S.*?)(?:\((\d+|\d+,\d+|\d+,\d+,\d+,\d+)\))?\s*:\s+(?:(\S+)\s+)?((?:fatal +)?error|warning|info)\s+(\w+\d+)?\s*:\s*(.*)$",
            Some(1),
            None,
            None,
            Some(2),
            Some(4),
            Some(6),
            Some(5),
            false,
        ),
    };
    let regex = Regex::new(regexp).map_err(|error| format!("{label} 写错了：{error}"))?;
    Ok(Pattern {
        regex,
        file,
        line,
        column,
        location,
        severity,
        message,
        code,
        loops,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The matcher of the output of `rustc`.
    fn rustc(root: &Path) -> Matcher {
        Matcher::named("$rustc", root).expect("the matcher is known")
    }

    #[test]
    fn the_output_of_rustc_is_read() {
        let mut matcher = rustc(Path::new("C:/work"));
        assert_eq!(matcher.feed("error[E0308]: mismatched types"), None);
        let problem = matcher
            .feed("  --> src/main.rs:4:18")
            .expect("the problem is found");
        assert_eq!(problem.path, PathBuf::from("C:/work/src/main.rs"));
        assert_eq!(problem.line, 4);
        assert_eq!(problem.column, 18);
        assert_eq!(problem.severity, Severity::Error);
        assert_eq!(problem.message, "mismatched types");
        assert_eq!(problem.code.as_deref(), Some("E0308"));
        assert_eq!(problem.source, "rust");
    }

    #[test]
    fn a_warning_of_rustc_is_read_as_well() {
        let mut matcher = rustc(Path::new("C:/work"));
        assert_eq!(matcher.feed("warning: unused variable: `x`"), None);
        let problem = matcher
            .feed(" --> src/main.rs:2:9")
            .expect("the problem is found");
        assert_eq!(problem.severity, Severity::Warning);
        assert_eq!(problem.message, "unused variable: `x`");
        assert_eq!(problem.line, 2);
    }

    #[test]
    fn the_place_of_a_problem_may_have_no_column() {
        let mut matcher = rustc(Path::new("C:/work"));
        assert_eq!(matcher.feed("error: something"), None);
        let problem = matcher
            .feed(" --> src/main.rs:7")
            .expect("the problem is found");
        assert_eq!(problem.line, 7);
        assert_eq!(problem.column, 1, "a place without a column is in the first one");
    }

    #[test]
    fn a_line_that_is_not_a_problem_is_skipped() {
        let mut matcher = rustc(Path::new("C:/work"));
        assert_eq!(matcher.feed("   Compiling foo v0.1.0"), None);
        assert_eq!(matcher.feed("    Finished dev [unoptimized] target(s)"), None);
    }

    #[test]
    fn a_line_that_breaks_the_sequence_does_not_make_a_problem() {
        let mut matcher = rustc(Path::new("C:/work"));
        // The warning at the end of a build says nothing about a place.
        assert_eq!(matcher.feed("warning: 2 warnings emitted"), None);
        assert_eq!(matcher.feed("error: could not compile `foo`"), None);
    }

    #[test]
    fn the_output_of_a_c_compiler_is_read() {
        let mut matcher = Matcher::named("$gcc", Path::new(".")).expect("the matcher is known");
        let problem = matcher
            .feed("main.c:5:5: error: expected ';' before '}' token")
            .expect("the problem is found");
        assert_eq!(problem.path, PathBuf::from("./main.c"));
        assert_eq!(problem.line, 5);
        assert_eq!(problem.column, 5);
        assert_eq!(problem.severity, Severity::Error);
        assert_eq!(problem.message, "expected ';' before '}' token");
    }

    #[test]
    fn the_output_of_the_typescript_compiler_is_read() {
        let mut matcher = Matcher::named("$tsc", Path::new(".")).expect("the matcher is known");
        let problem = matcher
            .feed("src/a.ts(3,10): error TS2304: Cannot find name 'x'.")
            .expect("the problem is found");
        assert_eq!(problem.line, 3);
        assert_eq!(problem.column, 10);
        assert_eq!(problem.message, "TS2304: Cannot find name 'x'.");
    }

    #[test]
    fn the_short_form_of_eslint_is_read() {
        let mut matcher =
            Matcher::named("$eslint-compact", Path::new(".")).expect("the matcher is known");
        let problem = matcher
            .feed("src/a.js: line 3, col 10, Error - 'x' is not defined (no-undef)")
            .expect("the problem is found");
        assert_eq!(problem.line, 3);
        assert_eq!(problem.column, 10);
        assert_eq!(problem.severity, Severity::Error);
        assert_eq!(problem.code.as_deref(), Some("no-undef"));
    }

    #[test]
    fn the_long_form_of_eslint_gives_one_problem_for_every_error() {
        let mut matcher =
            Matcher::named("$eslint-stylish", Path::new(".")).expect("the matcher is known");
        assert_eq!(matcher.feed("src/a.js"), None);
        let first = matcher
            .feed("  3:10  error  'x' is not defined  no-undef")
            .expect("the first problem is found");
        assert_eq!(first.path, PathBuf::from("./src/a.js"));
        assert_eq!(first.line, 3);
        assert_eq!(first.column, 10);
        // The file is said once: the next error is under it too.
        let second = matcher
            .feed("  7:2  error  'y' is not defined  no-undef")
            .expect("the second problem is found");
        assert_eq!(second.line, 7);
        assert_eq!(second.path, PathBuf::from("./src/a.js"));
    }

    #[test]
    fn a_matcher_that_is_written_out_is_read() {
        let value: Value = serde_json::json!({
            "owner": "my-tool",
            "severity": "warning",
            "pattern": {
                "regexp": "^(.*):(\\d+): (.*)$",
                "file": 1,
                "line": 2,
                "message": 3
            }
        });
        let mut matcher = Matcher::of_a_written_one(&value, Path::new("."))
            .expect("the matcher is written out");
        let problem = matcher
            .feed("src/a.txt:12: something is wrong")
            .expect("the problem is found");
        assert_eq!(problem.path, PathBuf::from("./src/a.txt"));
        assert_eq!(problem.line, 12);
        assert_eq!(problem.message, "something is wrong");
        assert_eq!(
            problem.severity,
            Severity::Warning,
            "the matcher says what the problems are"
        );
        assert_eq!(problem.source, "my-tool");
    }

    #[test]
    fn a_matcher_that_is_written_wrong_is_refused() {
        let value: Value = serde_json::json!({ "owner": "x", "pattern": { "regexp": "([a-" } });
        let error = Matcher::of_a_written_one(&value, Path::new("."))
            .expect_err("the pattern is wrong");
        assert!(error.contains("正则"), "got {error}");
    }

    #[test]
    fn a_matcher_that_is_not_known_is_refused() {
        let error = Matcher::named("$nope", Path::new(".")).expect_err("there is no such matcher");
        assert!(error.contains("$nope"), "got {error}");
    }
}
