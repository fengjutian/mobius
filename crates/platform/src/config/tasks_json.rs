//! The tasks of the project, as they are written in `.vscode/tasks.json`.
//!
//! A task is a program that the person wants to run: a build, a test, a
//! linter. The file that says which tasks there are is the one VS Code reads
//! too, and the fields are the ones it reads
//! (`vs/workbench/contrib/tasks/common/jsonSchema_v2.ts`):
//!
//! ```json
//! {
//!   "version": "2.0.0",
//!   "tasks": [
//!     {
//!       "label": "build",
//!       "type": "shell",
//!       "command": "cargo build",
//!       "args": ["--release"],
//!       "options": { "cwd": "${workspaceFolder}" },
//!       "group": { "kind": "build", "isDefault": true },
//!       "dependsOn": ["deps"],
//!       "problemMatcher": ["$rustc"]
//!     }
//!   ]
//! }
//! ```
//!
//! Only the tasks that can be run are kept: a task of a kind that only an
//! extension knows is said out loud, not silently dropped.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The name of the file the tasks are written in.
pub const FILE_NAME: &str = "tasks.json";

/// The kind of a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskKind {
    /// The command is run by a shell.
    Shell,
    /// The command is run as a program of its own.
    Process,
    /// A kind that only an extension knows.
    Other(String),
}

/// The group a task belongs to.
///
/// The group says what the task is **for**: a build task is the one the
/// "run the build task" command runs, a test task is the one the "run the
/// test task" command runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskGroup {
    /// A build task.
    Build {
        /// Whether it is the one that is run when nothing else is named.
        is_default: bool,
    },
    /// A test task.
    Test {
        /// Whether it is the one that is run when nothing else is named.
        is_default: bool,
    },
}

/// When the output of the task is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reveal {
    /// The panel of the output is opened.
    #[default]
    Always,
    /// The panel is not opened, but it is there when it is asked for.
    Silent,
    /// The panel is not opened at all.
    Never,
}

/// How the task is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Presentation {
    /// When the output is shown.
    pub reveal: Reveal,
    /// Whether the output is cleared before the task starts.
    pub clear: bool,
}

/// A problem matcher: either the name of a known one, or one written out.
#[derive(Clone, Debug, PartialEq)]
pub enum MatcherSpec {
    /// The name of a matcher that is known: `$rustc`, `$gcc`, and the like.
    Named(String),
    /// A matcher that is written out in the file of the tasks.
    Custom(Value),
}

/// A task of the project.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskDefinition {
    /// The name of the task, as the person wrote it.
    pub label: String,
    /// Whether the command is run by a shell or as a program of its own.
    pub kind: TaskKind,
    /// The command itself.
    pub command: String,
    /// The arguments of the command.
    pub args: Vec<String>,
    /// The folder the command is run in, when the file says one.
    pub cwd: Option<String>,
    /// The group the task belongs to.
    pub group: Option<TaskGroup>,
    /// The tasks that have to run before this one.
    pub depends_on: Vec<String>,
    /// Whether the tasks that this one depends on run one after another.
    pub depends_in_order: bool,
    /// The matchers that read the problems out of what the task says.
    pub problem_matchers: Vec<MatcherSpec>,
    /// How the task is shown.
    pub presentation: Presentation,
    /// Whether the task stays alive in the background.
    pub is_background: bool,
    /// The description of the task, shown next to its name.
    pub detail: Option<String>,
    /// Whether the task is kept out of the list.
    pub hidden: bool,
    /// The fields of the task that belong to the extension.
    ///
    /// A task of a kind that an extension brings has fields of its own: they
    /// are the ones the extension asked for, and they are handed to the
    /// extension when the task is run.
    pub properties: BTreeMap<String, Value>,
}

/// The fields of a task that the editor reads itself.
///
/// The fields that are not in here belong to the extension that brings the
/// kind of the task.
const THE_EDITOR_OWNS: &[&str] = &[
    "label",
    "type",
    "command",
    "args",
    "options",
    "group",
    "dependsOn",
    "dependsOrder",
    "problemMatcher",
    "presentation",
    "isBackground",
    "detail",
    "hide",
];

/// The tasks of the project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tasks {
    /// The tasks, in the order they are written in.
    pub tasks: Vec<TaskDefinition>,
}

/// The tasks of the project that are read from a file.
///
/// A task that is written wrong is named and the rest of the file is read:
/// one broken task does not take the others with it.
pub fn parse(text: &str) -> (Tasks, Vec<String>) {
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => {
            return (
                Tasks::default(),
                vec![format!("任务的文件读不出来：{error}")],
            );
        }
    };
    let Some(list) = value["tasks"].as_array() else {
        return (
            Tasks::default(),
            vec!["任务的文件里没有 tasks 列表".to_owned()],
        );
    };
    let mut tasks = Vec::new();
    let mut errors = Vec::new();
    for (number, task) in list.iter().enumerate() {
        match the_definition_of(task) {
            Ok(definition) => tasks.push(definition),
            Err(error) => errors.push(format!("第 {} 个任务：{error}", number + 1)),
        }
    }
    (Tasks { tasks }, errors)
}

/// The tasks of the project that are read from a file.
///
/// A file that is not there is not a mistake: the project has no tasks of its
/// own then.
pub fn read(path: &Path) -> (Tasks, Vec<String>) {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (Tasks::default(), Vec::new());
        }
        Err(error) => {
            return (
                Tasks::default(),
                vec![format!("{} 读不出来：{error}", path.display())],
            );
        }
    };
    let (tasks, errors) = parse(&text);
    if errors.is_empty() {
        return (tasks, errors);
    }
    let name = path.display().to_string();
    (
        tasks,
        errors
            .into_iter()
            .map(|error| format!("{name}：{error}"))
            .collect(),
    )
}

/// The task that one entry of the file holds.
fn the_definition_of(task: &Value) -> Result<TaskDefinition, String> {
    let Some(label) = task["label"]
        .as_str()
        .map(str::trim)
        .filter(|label| !label.is_empty())
    else {
        return Err("没有名字".to_owned());
    };
    let kind = the_kind_of(task["type"].as_str());
    // A task of a kind that only an extension knows is run by that
    // extension: the command in the file names the command of the extension,
    // and it may be left out.
    let command = match kind {
        TaskKind::Other(_) => match task.get("command") {
            None | Some(Value::Null) => String::new(),
            Some(command) => the_command_of(command)?,
        },
        _ => the_command_of(&task["command"])?,
    };
    let args = the_arguments_of(&task["args"]);
    let cwd = task["options"]["cwd"]
        .as_str()
        .map(str::trim)
        .filter(|cwd| !cwd.is_empty())
        .map(str::to_owned);
    let group = the_group_of(&task["group"]);
    let depends_on = the_dependencies_of(&task["dependsOn"]);
    let depends_in_order = task["dependsOrder"].as_str() == Some("sequence");
    let problem_matchers = the_matchers_of(&task["problemMatcher"]);
    let presentation = the_presentation_of(&task["presentation"]);
    let is_background = task["isBackground"].as_bool().unwrap_or(true);
    let detail = task["detail"]
        .as_str()
        .map(str::trim)
        .filter(|detail| !detail.is_empty())
        .map(str::to_owned);
    let hidden = task["hide"].as_bool().unwrap_or(false);
    // The fields that are not the editor's own belong to the extension that
    // brings the kind of the task.
    let properties: BTreeMap<String, Value> = task
        .as_object()
        .map(|table| {
            table
                .iter()
                .filter(|(name, _)| !THE_EDITOR_OWNS.contains(&name.as_str()))
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default();
    Ok(TaskDefinition {
        label: label.to_owned(),
        kind,
        command,
        args,
        cwd,
        group,
        depends_on,
        depends_in_order,
        problem_matchers,
        presentation,
        is_background,
        detail,
        hidden,
        properties,
    })
}

/// The kind of the task.
///
/// A task without a kind is a program of its own: that is what the schema of
/// VS Code says (`"default": "process"`).
fn the_kind_of(kind: Option<&str>) -> TaskKind {
    match kind {
        Some("shell") => TaskKind::Shell,
        Some("process") => TaskKind::Process,
        Some(other) => TaskKind::Other(other.to_owned()),
        None => TaskKind::Process,
    }
}

/// The command of the task.
///
/// The command may be written as a list: the parts are joined with a space,
/// the way VS Code does it.
fn the_command_of(command: &Value) -> Result<String, String> {
    if let Some(text) = command.as_str() {
        let text = text.trim();
        if text.is_empty() {
            return Err("命令是空的".to_owned());
        }
        return Ok(text.to_owned());
    }
    if let Some(list) = command.as_array() {
        let parts: Vec<String> = list
            .iter()
            .filter_map(|part| part.as_str().map(str::trim))
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect();
        if parts.is_empty() {
            return Err("命令是空的".to_owned());
        }
        return Ok(parts.join(" "));
    }
    Err("没有命令".to_owned())
}

/// The arguments of the command.
fn the_arguments_of(args: &Value) -> Vec<String> {
    args.as_array()
        .map(|list| {
            list.iter()
                .filter_map(|argument| argument.as_str())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The group the task belongs to.
fn the_group_of(group: &Value) -> Option<TaskGroup> {
    if let Some(kind) = group.as_str() {
        return match kind {
            "build" => Some(TaskGroup::Build { is_default: false }),
            "test" => Some(TaskGroup::Test { is_default: false }),
            _ => None,
        };
    }
    let kind = group["kind"].as_str()?;
    let is_default = group["isDefault"].as_bool().unwrap_or(false);
    match kind {
        "build" => Some(TaskGroup::Build { is_default }),
        "test" => Some(TaskGroup::Test { is_default }),
        _ => None,
    }
}

/// The tasks that have to run before this one.
///
/// The name of a task may be written as a string, as an object with a `type`
/// in it, or as a list of both.
fn the_dependencies_of(depends_on: &Value) -> Vec<String> {
    match depends_on {
        Value::String(label) => vec![label.clone()],
        Value::Array(list) => list
            .iter()
            .filter_map(|item| match item {
                Value::String(label) => Some(label.clone()),
                Value::Object(_) => item["label"].as_str().map(str::to_owned),
                _ => None,
            })
            .collect(),
        Value::Object(_) => depends_on["label"]
            .as_str()
            .map(|label| vec![label.to_owned()])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The matchers that read the problems out of what the task says.
fn the_matchers_of(matchers: &Value) -> Vec<MatcherSpec> {
    match matchers {
        Value::String(name) => vec![MatcherSpec::Named(name.clone())],
        Value::Array(list) => list
            .iter()
            .filter_map(|item| match item {
                Value::String(name) => Some(MatcherSpec::Named(name.clone())),
                Value::Object(_) => Some(MatcherSpec::Custom(item.clone())),
                _ => None,
            })
            .collect(),
        Value::Object(_) => vec![MatcherSpec::Custom(matchers.clone())],
        _ => Vec::new(),
    }
}

/// How the task is shown.
fn the_presentation_of(presentation: &Value) -> Presentation {
    let reveal = match presentation["reveal"].as_str() {
        Some("silent") => Reveal::Silent,
        Some("never") => Reveal::Never,
        _ => Reveal::Always,
    };
    let clear = presentation["clear"].as_bool().unwrap_or(false);
    Presentation { reveal, clear }
}

/// The variables a task may use in its command, its arguments and its folder.
///
/// The names are the ones VS Code uses
/// (`vs/workbench/contrib/tasks/common/terminalTaskSystem.ts`): the folder of
/// the project, the file that is open, the home of the person, and the
/// variables of the machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Variables {
    values: BTreeMap<String, String>,
    /// The folders of the project, by the name they are known by.
    folders: BTreeMap<String, PathBuf>,
}

impl Variables {
    /// The variables of a project.
    ///
    /// The file that is open is the one the variables of the file are about;
    /// without a file those variables are simply not there.
    pub fn of_the_project(root: &Path, file: Option<&Path>) -> Self {
        let mut variables = Variables::default();
        variables.put("workspaceFolder", &root.to_string_lossy());
        if let Some(name) = root.file_name().and_then(|name| name.to_str()) {
            variables.put("workspaceFolderBasename", name);
            variables
                .folders
                .insert(name.to_owned(), root.to_path_buf());
        }
        if let Some(file) = file {
            variables.put("file", &file.to_string_lossy());
            if let Some(name) = file.file_name().and_then(|name| name.to_str()) {
                variables.put("fileBasename", name);
                let stem = file.file_stem().and_then(|stem| stem.to_str());
                if let Some(stem) = stem {
                    variables.put("fileBasenameNoExtension", stem);
                }
                if let Some((_, extension)) = name.rsplit_once('.') {
                    variables.put("fileExtname", extension);
                }
            }
            if let Some(folder) = file.parent() {
                variables.put("fileDirname", &folder.to_string_lossy());
            }
        }
        if let Ok(current) = std::env::current_dir() {
            variables.put("cwd", &current.to_string_lossy());
        }
        if let Some(home) = the_home_of_the_person() {
            variables.put("userHome", &home);
        }
        variables.put("pathSeparator", if cfg!(windows) { "\\" } else { "/" });
        variables.put("/", "/");
        variables
    }

    /// Puts a variable in.
    pub fn put(&mut self, name: &str, value: &str) {
        self.values.insert(name.to_owned(), value.to_owned());
    }

    /// The value of a variable.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    /// The folder of the project that is called that.
    pub fn the_folder(&self, name: &str) -> Option<&Path> {
        self.folders.get(name).map(PathBuf::as_path)
    }

    /// Puts the variables of the text into it.
    ///
    /// A variable that is not known is left as it is: the person may want to
    /// see that it was not filled in.
    pub fn substitute(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find("${") {
            out.push_str(&rest[..at]);
            let after = &rest[at + 2..];
            let Some(end) = after.find('}') else {
                out.push_str(&rest[at..]);
                return out;
            };
            let name = &after[..end];
            match self.the_value_of(name) {
                Some(value) => out.push_str(&value),
                None => {
                    out.push_str("${");
                    out.push_str(name);
                    out.push('}');
                }
            }
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        out
    }

    /// The value of one variable, by its name.
    fn the_value_of(&self, name: &str) -> Option<String> {
        if let Some(variable) = name.strip_prefix("env:") {
            return std::env::var(variable).ok();
        }
        // A folder of the project may be named: `${workspaceFolder:name}`.
        if let Some(folder) = name.strip_prefix("workspaceFolder:") {
            return self
                .the_folder(folder)
                .map(|folder| folder.to_string_lossy().into_owned());
        }
        self.get(name).map(str::to_owned)
    }
}

/// The home of the person, when the machine says where it is.
fn the_home_of_the_person() -> Option<String> {
    #[cfg(windows)]
    {
        std::env::var("USERPROFILE").ok()
    }
    #[cfg(not(windows))]
    {
        std::env::var("HOME").ok()
    }
}

/// The tasks that a task depends on, in the order they have to run.
///
/// The order is the order the names are written in. A task that depends on
/// itself, or that depends on a task that does not exist, is named: the
/// person has to know that the task will not do what it says.
pub fn the_order_of_the_dependencies(
    tasks: &[TaskDefinition],
    label: &str,
) -> (Vec<TaskDefinition>, Vec<String>) {
    let mut order: Vec<TaskDefinition> = Vec::new();
    let mut errors = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut queue = Vec::new();
    if let Some(task) = tasks.iter().find(|task| task.label == label) {
        queue.extend(task.depends_on.iter().cloned());
    }
    while let Some(name) = queue.first().cloned() {
        queue.remove(0);
        if name == label {
            errors.push(format!("{label} 依赖它自己"));
            continue;
        }
        if seen.contains(&name) {
            continue;
        }
        let Some(task) = tasks.iter().find(|task| task.label == name) else {
            errors.push(format!("{label} 依赖的任务「{name}」不在文件里"));
            continue;
        };
        seen.push(name);
        order.push(task.clone());
        queue.extend(task.depends_on.iter().cloned());
    }
    (order, errors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_is_read_from_the_file() {
        let (tasks, errors) = parse(
            r#"{
              "version": "2.0.0",
              "tasks": [
                {
                  "label": "build",
                  "type": "shell",
                  "command": "cargo build",
                  "args": ["--release"],
                  "options": { "cwd": "${workspaceFolder}" },
                  "group": { "kind": "build", "isDefault": true },
                  "dependsOn": ["deps"],
                  "problemMatcher": ["$rustc"]
                }
              ]
            }"#,
        );
        assert!(errors.is_empty(), "got {errors:?}");
        assert_eq!(tasks.tasks.len(), 1);
        let task = &tasks.tasks[0];
        assert_eq!(task.label, "build");
        assert_eq!(task.kind, TaskKind::Shell);
        assert_eq!(task.command, "cargo build");
        assert_eq!(task.args, vec!["--release".to_owned()]);
        assert_eq!(task.cwd.as_deref(), Some("${workspaceFolder}"));
        assert_eq!(task.group, Some(TaskGroup::Build { is_default: true }));
        assert_eq!(task.depends_on, vec!["deps".to_owned()]);
        assert_eq!(
            task.problem_matchers,
            vec![MatcherSpec::Named("$rustc".to_owned())]
        );
        assert!(task.is_background, "a task stays alive by default");
    }

    #[test]
    fn a_task_without_a_kind_is_a_program_of_its_own() {
        let (tasks, errors) = parse(r#"{ "tasks": [{ "label": "x", "command": "x" }] }"#);
        assert!(errors.is_empty(), "got {errors:?}");
        assert_eq!(tasks.tasks[0].kind, TaskKind::Process);
    }

    #[test]
    fn the_group_may_be_written_as_a_word() {
        let (tasks, errors) =
            parse(r#"{ "tasks": [{ "label": "x", "command": "x", "group": "test" }] }"#);
        assert!(errors.is_empty(), "got {errors:?}");
        assert_eq!(
            tasks.tasks[0].group,
            Some(TaskGroup::Test { is_default: false })
        );
    }

    #[test]
    fn the_dependencies_may_be_written_in_several_ways() {
        let (tasks, errors) = parse(
            r#"{ "tasks": [
                { "label": "a", "command": "a", "dependsOn": "b" },
                { "label": "b", "command": "b", "dependsOn": ["c", { "label": "d" }] }
            ] }"#,
        );
        assert!(errors.is_empty(), "got {errors:?}");
        assert_eq!(tasks.tasks[0].depends_on, vec!["b".to_owned()]);
        assert_eq!(
            tasks.tasks[1].depends_on,
            vec!["c".to_owned(), "d".to_owned()]
        );
    }

    #[test]
    fn a_task_without_a_name_is_named_and_the_rest_is_read() {
        let (tasks, errors) =
            parse(r#"{ "tasks": [ { "command": "x" }, { "label": "good", "command": "y" } ] }"#);
        assert_eq!(errors.len(), 1, "got {errors:?}");
        assert!(errors[0].contains("没有名字"), "got {:?}", errors);
        assert_eq!(tasks.tasks.len(), 1);
        assert_eq!(tasks.tasks[0].label, "good");
    }

    #[test]
    fn a_task_without_a_command_is_named_and_the_rest_is_read() {
        let (tasks, errors) =
            parse(r#"{ "tasks": [ { "label": "x" }, { "label": "good", "command": "y" } ] }"#);
        assert_eq!(errors.len(), 1, "got {errors:?}");
        assert!(errors[0].contains("没有命令"), "got {:?}", errors);
        assert_eq!(tasks.tasks.len(), 1);
    }

    #[test]
    fn the_command_may_be_written_as_a_list() {
        let (tasks, errors) = parse(r#"{ "tasks": [{ "label": "x", "command": ["a", "b"] }] }"#);
        assert!(errors.is_empty(), "got {errors:?}");
        assert_eq!(tasks.tasks[0].command, "a b");
    }

    #[test]
    fn the_variables_of_the_text_are_put_in() {
        let variables = Variables {
            values: BTreeMap::from([("workspaceFolder".to_owned(), "C:/work".to_owned())]),
            folders: BTreeMap::new(),
        };
        assert_eq!(
            variables.substitute("cd ${workspaceFolder}/src"),
            "cd C:/work/src"
        );
    }

    #[test]
    fn a_variable_that_is_not_known_is_left_as_it_is() {
        let variables = Variables::default();
        assert_eq!(variables.substitute("a ${nope} b"), "a ${nope} b");
        assert_eq!(variables.substitute("a ${unclosed"), "a ${unclosed");
    }

    #[test]
    fn the_folder_of_the_project_is_known() {
        let variables = Variables::of_the_project(Path::new("C:\\work\\project"), None);
        assert_eq!(variables.get("workspaceFolder"), Some("C:\\work\\project"));
        assert_eq!(variables.get("workspaceFolderBasename"), Some("project"));
        assert_eq!(
            variables.substitute("cd ${workspaceFolder}"),
            "cd C:\\work\\project"
        );
    }

    #[test]
    fn the_dependencies_come_in_the_order_they_are_written_in() {
        let (tasks, errors) = parse(
            r#"{ "tasks": [
                { "label": "build", "command": "b", "dependsOn": ["one", "two"] },
                { "label": "one", "command": "o" },
                { "label": "two", "command": "t", "dependsOn": ["three"] },
                { "label": "three", "command": "h" }
            ] }"#,
        );
        assert!(errors.is_empty(), "got {errors:?}");
        let (order, errors) = the_order_of_the_dependencies(&tasks.tasks, "build");
        assert!(errors.is_empty(), "got {errors:?}");
        let labels: Vec<&str> = order.iter().map(|task| task.label.as_str()).collect();
        assert_eq!(labels, vec!["one", "two", "three"]);
    }

    #[test]
    fn a_dependency_that_is_not_there_is_named() {
        let (tasks, _) =
            parse(r#"{ "tasks": [{ "label": "build", "command": "b", "dependsOn": ["gone"] }] }"#);
        let (_, errors) = the_order_of_the_dependencies(&tasks.tasks, "build");
        assert_eq!(errors.len(), 1, "got {errors:?}");
        assert!(errors[0].contains("gone"), "got {:?}", errors);
    }

    #[test]
    fn a_task_that_depends_on_itself_is_named() {
        let (tasks, _) =
            parse(r#"{ "tasks": [{ "label": "build", "command": "b", "dependsOn": ["build"] }] }"#);
        let (_, errors) = the_order_of_the_dependencies(&tasks.tasks, "build");
        assert_eq!(errors.len(), 1, "got {errors:?}");
        assert!(errors[0].contains("它自己"), "got {:?}", errors);
    }

    #[test]
    fn a_file_that_is_not_there_is_not_a_mistake() {
        let folder = crate::testing::scratch_dir("tasks-json-missing");
        let (tasks, errors) = read(&folder.join(FILE_NAME));
        assert!(errors.is_empty(), "got {errors:?}");
        assert!(tasks.tasks.is_empty());
    }
    #[test]
    fn a_task_of_a_kind_that_only_an_extension_knows_may_have_no_command() {
        // The extension runs the task: the file does not have to say how.
        let (tasks, errors) = parse(
            r#"{
              "version": "2.0.0",
              "tasks": [
                {
                  "label": "build",
                  "type": "one",
                  "script": "build.js"
                }
              ]
            }"#,
        );
        assert!(errors.is_empty(), "got {errors:?}");
        assert_eq!(tasks.tasks.len(), 1);
        assert_eq!(tasks.tasks[0].kind, TaskKind::Other("one".to_owned()));
        assert_eq!(tasks.tasks[0].command, "");
        // The fields that are not the editor's own belong to the extension.
        assert_eq!(
            tasks.tasks[0].properties.get("script"),
            Some(&Value::String("build.js".to_owned()))
        );
    }

    #[test]
    fn a_task_of_the_kinds_the_editor_knows_still_needs_a_command() {
        let (tasks, errors) = parse(
            r#"{
              "version": "2.0.0",
              "tasks": [ { "label": "build", "type": "shell" } ]
            }"#,
        );
        assert!(tasks.tasks.is_empty(), "the task is not kept");
        assert!(!errors.is_empty(), "the mistake is named");
    }
}
