//! Read-only GitHub repository browsing. Requests run off the UI thread.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;

use crate::*;

const MAX_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
struct Target {
    repository: String,
    pull: Option<u64>,
}

fn repository_name(value: &str) -> bool {
    let Some((owner, repo)) = value.split_once('/') else {
        return false;
    };
    [owner, repo].into_iter().all(|part| {
        !matches!(part, "" | "." | "..")
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    })
}

fn target(url: &str) -> Option<Target> {
    let url = url.trim().strip_prefix("https://github.com/")?;
    let path = url.split(['?', '#']).next()?.trim_end_matches('/');
    let parts: Vec<_> = path.split('/').collect();
    let (owner, repo, pull) = match parts.as_slice() {
        [owner, repo] => (*owner, *repo, None),
        [owner, repo, "pull", number] | [owner, repo, "pull", number, "files"] => {
            let number = number.parse::<u64>().ok().filter(|number| *number != 0)?;
            (*owner, *repo, Some(number))
        }
        _ => return None,
    };
    let repository = format!("{owner}/{}", repo.strip_suffix(".git").unwrap_or(repo));
    repository_name(&repository).then_some(Target { repository, pull })
}

fn github(repository: &str, resource: &str) -> Result<Value, String> {
    let answer = mobius_extensions::net::fetch(
        "GET",
        &format!("https://api.github.com/repos/{repository}{resource}"),
        None,
    )?;
    if answer.status != 200 {
        let message = serde_json::from_str::<Value>(&answer.body)
            .ok()
            .and_then(|body| body["message"].as_str().map(str::to_owned))
            .unwrap_or_default();
        return Err(format!("GitHub HTTP {} {message}", answer.status));
    }
    serde_json::from_str(&answer.body).map_err(|error| error.to_string())
}

fn object_id(value: &Value) -> Result<&str, String> {
    value
        .as_str()
        .filter(|sha| sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| "GitHub did not return a valid object ID".to_owned())
}

struct Entry {
    name: String,
    sha: String,
    directory: bool,
    size: u64,
}

fn entries(repository: &str, id: &str) -> Result<Vec<Entry>, String> {
    let tree = github(repository, &format!("/git/trees/{id}"))?;
    if tree["truncated"].as_bool() == Some(true) {
        return Err("GitHub truncated the directory listing".to_owned());
    }
    let mut entries = Vec::new();
    for value in tree["tree"]
        .as_array()
        .ok_or("GitHub did not return a tree")?
    {
        let directory = match value["type"].as_str() {
            Some("tree") => true,
            Some("blob") => false,
            _ => continue,
        };
        let Some(name) = value["path"]
            .as_str()
            .filter(|name| !name.is_empty() && !name.contains('/'))
        else {
            continue;
        };
        entries.push(Entry {
            name: name.to_owned(),
            sha: object_id(&value["sha"])?.to_owned(),
            directory,
            size: value["size"].as_u64().unwrap_or(0),
        });
    }
    entries.sort_by(|a, b| {
        b.directory
            .cmp(&a.directory)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

struct Repository {
    label: String,
    repository: String,
    directories: BTreeMap<String, Vec<Entry>>,
    expanded: BTreeSet<String>,
}

impl Repository {
    fn open(target: Target) -> Result<Self, String> {
        let mut repository = target.repository.clone();
        let mut label = repository.clone();
        let root = if let Some(number) = target.pull {
            let pull = github(&repository, &format!("/pulls/{number}"))?;
            let sha = object_id(&pull["head"]["sha"])?;
            label = format!("{label} · PR #{number}");
            let fork = pull["head"]["repo"]["full_name"]
                .as_str()
                .filter(|name| repository_name(name));
            match entries(&repository, sha) {
                Ok(root) => root,
                Err(error) => match fork.filter(|fork| !fork.eq_ignore_ascii_case(&repository)) {
                    Some(fork) => {
                        repository = fork.to_owned();
                        entries(&repository, sha)?
                    }
                    None => return Err(error),
                },
            }
        } else {
            entries(&repository, "HEAD")?
        };
        Ok(Self {
            label,
            repository,
            directories: BTreeMap::from([(String::new(), root)]),
            expanded: BTreeSet::new(),
        })
    }

    fn visible(&self) -> Vec<(&Entry, String, usize)> {
        let mut rows = Vec::new();
        let mut stack = vec![(String::new(), 0, self.directories[""].iter())];
        while let Some((parent, depth, children)) = stack.last_mut() {
            let Some(entry) = children.next() else {
                stack.pop();
                continue;
            };
            let path = if parent.is_empty() {
                entry.name.clone()
            } else {
                format!("{parent}/{}", entry.name)
            };
            let depth = *depth;
            rows.push((entry, path.clone(), depth));
            if self.expanded.contains(&path)
                && let Some(children) = self.directories.get(&path)
            {
                stack.push((path, depth + 1, children.iter()));
            }
        }
        rows
    }
}

fn read_blob(repository: &str, sha: &str) -> Result<String, String> {
    let data = github(repository, &format!("/git/blobs/{sha}"))?;
    let content = data["content"]
        .as_str()
        .ok_or("GitHub did not return file contents")?;
    let encoded: Vec<_> = content
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_FILE_BYTES || bytes.contains(&0) {
        return Err("Only UTF-8 text files up to 1 MiB can be opened".to_owned());
    }
    String::from_utf8(bytes).map_err(|_| "Only UTF-8 text files can be opened".to_owned())
}

enum Response {
    Repository(Repository),
    Directory(String, Vec<Entry>),
    File(String, String),
}

#[derive(Default)]
pub(crate) struct RemoteRepository {
    repository: Option<Repository>,
    pending: Option<Receiver<Result<Response, String>>>,
    pub(crate) scroll: usize,
}

impl NativeApplication {
    pub(crate) fn ask_remote_repository(&mut self) {
        self.take_the_keyboard_from_the_terminal();
        self.agent_state.agent_input_focused = false;
        self.git_state.git_box = Some(git::GitBox {
            asking: git::GitAsking::RemoteUrl,
            input: RenameBox::message(self.settings_state.translator.t("git.remote.url")),
        });
    }

    pub(crate) fn open_remote_repository(&mut self, url: &str) -> bool {
        let Some(target) = target(url) else {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("git.remote.invalid_url")
                    .to_owned(),
            );
            return false;
        };
        self.start_remote_request(move || Repository::open(target).map(Response::Repository));
        true
    }

    fn start_remote_request(
        &mut self,
        request: impl FnOnce() -> Result<Response, String> + Send + 'static,
    ) {
        let (sender, receiver) = mpsc::channel();
        let wake = self.background_wake();
        match std::thread::Builder::new()
            .name("github-repository".into())
            .spawn(move || {
                let _ = sender.send(request());
                if let Some(wake) = wake {
                    wake();
                }
            }) {
            Ok(_) => {
                self.git_state.remote.pending = Some(receiver);
                self.status = Some(
                    self.settings_state
                        .translator
                        .t("git.remote.loading")
                        .to_owned(),
                );
            }
            Err(error) => self.report_remote_error(&error.to_string()),
        }
    }

    fn report_remote_error(&mut self, error: &str) {
        self.status = Some(
            self.settings_state
                .translator
                .t_with("git.remote.error", &[("error", error)]),
        );
    }

    pub(crate) fn close_remote_repository(&mut self) {
        self.git_state.remote = RemoteRepository::default();
    }

    pub(crate) fn pump_remote_repository(&mut self) -> bool {
        let Some(receiver) = &self.git_state.remote.pending else {
            return false;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("GitHub request ended unexpectedly".to_owned()),
        };
        self.git_state.remote.pending = None;
        match result {
            Ok(Response::Repository(repository)) => {
                self.status = Some(repository.label.clone());
                self.git_state.remote.repository = Some(repository);
                self.git_state.remote.scroll = 0;
                self.explorer_state.explorer_filter = None;
                self.explorer_state.filtered_tree = None;
                self.explorer_state.explorer_focus = false;
                self.layout_state
                    .sidebar
                    .show(Section::Builtin(Activity::Files));
            }
            Ok(Response::Directory(path, entries)) => {
                if let Some(repository) = &mut self.git_state.remote.repository {
                    repository.expanded.insert(path.clone());
                    repository.directories.insert(path, entries);
                }
                self.status = None;
            }
            Ok(Response::File(path, text)) => {
                let name = path.rsplit('/').next().unwrap_or(&path);
                let tab = self
                    .tabs_state
                    .tabs
                    .open_scratch(format!("{name} · GitHub"));
                let index = self.tabs_state.tabs.len() - 1;
                let mut pane = EditorPane::scratch(tab, None);
                pane.editor = mobius_editor_core::Editor::new(text);
                pane.read_only = true;
                self.panes.push(pane);
                self.groups.add(index);
                self.activate_tab(index);
                self.status = Some(path);
            }
            Err(error) => self.report_remote_error(&error),
        }
        true
    }

    pub(crate) fn open_remote_entry(&mut self, path: &str) {
        if self.git_state.remote.pending.is_some() {
            return;
        }
        let Some(repository) = &mut self.git_state.remote.repository else {
            return;
        };
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        let Some(entry) = repository
            .directories
            .get(parent)
            .and_then(|entries| entries.iter().find(|entry| entry.name == name))
        else {
            return;
        };
        if entry.directory && repository.directories.contains_key(path) {
            if !repository.expanded.remove(path) {
                repository.expanded.insert(path.to_owned());
            }
            return;
        }
        if entry.size > MAX_FILE_BYTES {
            self.report_remote_error("Only text files up to 1 MiB can be opened");
            return;
        }
        let directory = entry.directory;
        let sha = entry.sha.clone();
        let repository = repository.repository.clone();
        let path = path.to_owned();
        self.start_remote_request(move || {
            if directory {
                entries(&repository, &sha).map(|entries| Response::Directory(path, entries))
            } else {
                read_blob(&repository, &sha).map(|text| Response::File(path, text))
            }
        });
    }

    pub(crate) fn remote_row_count(&self) -> Option<usize> {
        self.git_state
            .remote
            .repository
            .as_ref()
            .map(|repo| repo.visible().len())
    }

    pub(crate) fn remote_rows(&self, panel: Rect) -> Option<Vec<SideBarRow>> {
        let repo = self.git_state.remote.repository.as_ref()?;
        let mut rows = vec![sidebar::Row::text(&repo.label, "")];
        let mut close =
            sidebar::Row::text(self.settings_state.translator.t("git.remote.close"), "");
        close.action = SideBarAction::RunCommand("git.closeRemote".to_owned());
        rows.push(close);
        let visible = repo.visible();
        let list = mobius_ui::list::ListViewport::new(
            visible.len(),
            (panel.size.height - 2.0 * sidebar::ROW_HEIGHT).max(0.0),
            sidebar::ROW_HEIGHT,
        );
        for (entry, path, depth) in &visible[list.visible(self.git_state.remote.scroll)] {
            let mut row = sidebar::Row::text(&entry.name, "");
            row.depth = *depth;
            row.directory = entry.directory;
            row.expanded = repo.expanded.contains(path);
            row.action = SideBarAction::OpenRemoteEntry(path.clone());
            rows.push(row);
        }
        Some(sidebar::list_rows(panel, rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_opens_and_closes_a_remote_tree_and_displays_a_read_only_file() {
        let mut app = NativeApplication::new(None).unwrap();
        let panel = Rect::new(0.0, 0.0, 240.0, 400.0);
        let button = app
            .rows_of_the_files(panel)
            .into_iter()
            .find(|row| row.action == SideBarAction::RunCommand("git.openRemote".to_owned()))
            .unwrap();
        app.press_the_side_bar(button.rect.origin, panel, &[]);
        assert_eq!(
            app.git_state.git_box.take().unwrap().asking,
            git::GitAsking::RemoteUrl
        );

        let repository = Repository {
            label: "owner/repo · PR #42".to_owned(),
            repository: "owner/repo".to_owned(),
            directories: BTreeMap::from([(
                String::new(),
                vec![Entry {
                    name: "README.md".to_owned(),
                    sha: "0".repeat(40),
                    directory: false,
                    size: 5,
                }],
            )]),
            expanded: BTreeSet::new(),
        };
        complete(&mut app, Response::Repository(repository));
        let rows = app.rows_of_the_files(panel);
        assert_eq!(rows[0].title, "owner/repo · PR #42");
        assert_eq!(
            rows[2].action,
            SideBarAction::OpenRemoteEntry("README.md".to_owned())
        );

        complete(
            &mut app,
            Response::File("README.md".to_owned(), "hello".to_owned()),
        );
        assert!(app.the_front_file_is_read_only());
        assert!(app.run_named_command("editor.deleteLines"));
        assert_eq!(app.pane_mut().editor.text(), "hello");
        app.press_the_side_bar(rows[1].rect.origin, panel, &[]);
        assert!(app.remote_rows(panel).is_none());
        assert!(app.the_front_file_is_read_only());
    }

    fn complete(app: &mut NativeApplication, response: Response) {
        let (sender, receiver) = mpsc::channel();
        sender.send(Ok(response)).unwrap();
        app.git_state.remote.pending = Some(receiver);
        assert!(app.pump_remote_repository());
    }

    #[test]
    fn accepts_repository_and_pull_links_only_from_github() {
        assert_eq!(
            target("https://github.com/owner/repo.git"),
            Some(Target {
                repository: "owner/repo".into(),
                pull: None
            })
        );
        assert_eq!(
            target("https://github.com/owner/repo/pull/42/files#diff"),
            Some(Target {
                repository: "owner/repo".into(),
                pull: Some(42)
            })
        );
        for invalid in [
            "https://github.com.evil/owner/repo",
            "https://github.com/owner/../pull/1",
            "https://github.com/owner/repo/issues/1",
        ] {
            assert!(target(invalid).is_none());
        }
    }
}
