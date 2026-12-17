// The session behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;
use std::sync::{Arc, Mutex, mpsc};

struct ExplorerLoad {
    workspace: mobius_workspace::Workspace,
    path: PathBuf,
    result: mpsc::Sender<(LoadedText, Option<String>)>,
}

pub(crate) struct ExplorerLoader {
    pending: Arc<Mutex<Option<ExplorerLoad>>>,
    wake: mpsc::SyncSender<()>,
}

impl ExplorerLoader {
    fn start(wake_ui: Option<EventLoopProxy<AppEvent>>) -> std::io::Result<Self> {
        let pending: Arc<Mutex<Option<ExplorerLoad>>> = Arc::new(Mutex::new(None));
        let worker_pending = Arc::clone(&pending);
        let (wake, requests) = mpsc::sync_channel(1);
        let worker_wake_ui = wake_ui.clone();
        std::thread::Builder::new()
            .name("mobius-file-open".into())
            .spawn(move || {
                while requests.recv().is_ok() {
                    let request = worker_pending.lock().expect("explorer load slot").take();
                    let Some(request) = request else { continue };
                    let started = std::time::Instant::now();
                    let superseded =
                        || worker_pending.lock().expect("explorer load slot").is_some();
                    let opened = request
                        .workspace
                        .open_cancellable(&request.path, superseded);
                    tracing::debug!(
                        target: "mobius_perf",
                        read_us = started.elapsed().as_micros() as u64,
                        "background document read"
                    );
                    if superseded() {
                        continue;
                    }
                    let (opened, branch) = match opened {
                        Ok(Some(document)) => {
                            let editor = Editor::new(document.saved_text());
                            if superseded() {
                                continue;
                            }
                            let branch = git::repository_root(&request.path)
                                .and_then(|root| git::current_branch(&root).ok())
                                .filter(|name| !name.is_empty());
                            (Ok((document, Some(editor))), branch)
                        }
                        Ok(None) => continue,
                        Err(error) => (Err(error), None),
                    };
                    if request.result.send((opened, branch)).is_ok()
                        && let Some(wake_ui) = worker_wake_ui.as_ref()
                    {
                        let _ = wake_ui.send_event(AppEvent::BackgroundReady);
                    }
                }
            })?;
        Ok(Self { pending, wake })
    }

    fn submit(&self, request: ExplorerLoad) {
        *self.pending.lock().expect("explorer load slot") = Some(request);
        // A queued wake already covers the current contents of the slot.
        let _ = self.wake.try_send(());
    }

    fn cancel_pending(&self) {
        self.pending.lock().expect("explorer load slot").take();
    }
}

#[cfg(test)]
#[test]
fn explorer_loader_keeps_only_the_latest_queued_file() {
    let (wake, requests) = mpsc::sync_channel(1);
    let loader = ExplorerLoader {
        pending: Arc::new(Mutex::new(None)),
        wake,
    };
    let (first, first_result) = mpsc::channel();
    let (last, _) = mpsc::channel();
    loader.submit(ExplorerLoad {
        workspace: mobius_workspace::Workspace::default(),
        path: PathBuf::from("first.log"),
        result: first,
    });
    loader.submit(ExplorerLoad {
        workspace: mobius_workspace::Workspace::default(),
        path: PathBuf::from("last.log"),
        result: last,
    });
    assert_eq!(
        first_result.try_recv().unwrap_err(),
        mpsc::TryRecvError::Disconnected
    );
    assert!(requests.try_recv().is_ok());
    assert_eq!(requests.try_recv(), Err(mpsc::TryRecvError::Empty));
    let pending = loader.pending.lock().unwrap().take().unwrap();
    assert_eq!(pending.path, Path::new("last.log"));
}

pub(super) fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| matches!(value.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg"))
}

fn extension_of(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
}

pub(super) fn is_office_document(path: &Path) -> bool {
    extension_of(path).is_some_and(|extension| {
        matches!(
            extension.as_str(),
            "doc" | "docx" | "docm" | "xls" | "xlsx" | "xlsm" | "xlsb" | "ppt" | "pptx" | "pptm"
        )
    })
}

pub(super) fn is_zip_archive(path: &Path) -> bool {
    extension_of(path).is_some_and(|extension| extension == "zip")
}

pub(super) fn is_common_text_file(path: &Path) -> bool {
    let Some(extension) = extension_of(path) else {
        return path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                matches!(
                    name.to_ascii_lowercase().as_str(),
                    "dockerfile" | "makefile" | "rakefile" | "gemfile" | "license" | "readme"
                )
            });
    };
    matches!(
        extension.as_str(),
        "txt"
            | "text"
            | "log"
            | "csv"
            | "tsv"
            | "toml"
            | "xml"
            | "ini"
            | "cfg"
            | "conf"
            | "config"
            | "env"
            | "properties"
            | "editorconfig"
            | "gitignore"
            | "gitattributes"
            | "sh"
            | "bash"
            | "zsh"
            | "fish"
            | "ps1"
            | "bat"
            | "cmd"
            | "java"
            | "kt"
            | "kts"
            | "cs"
            | "fs"
            | "fsx"
            | "vb"
            | "php"
            | "rb"
            | "swift"
            | "scala"
            | "lua"
            | "r"
            | "sql"
            | "css"
            | "scss"
            | "sass"
            | "less"
            | "vue"
            | "svelte"
            | "graphql"
            | "gql"
            | "proto"
            | "gradle"
            | "cmake"
            | "lock"
            | "diff"
            | "patch"
            | "rst"
            | "tex"
    )
}

impl NativeApplication {
    /// Opens a file in a tab.
    ///
    /// A file that is already open is not opened twice: the tab that is
    /// already there comes to the front instead.
    pub(crate) fn open_file(&mut self, path: &Path) -> bool {
        self.open_file_with_preview(path, false)
    }

    pub(crate) fn open_file_with_preview(&mut self, path: &Path, preview: bool) -> bool {
        self.explorer_open = None;
        if let Some(loader) = &self.explorer_loader {
            loader.cancel_pending();
        }
        // A workspace file is not a text file: it opens a workspace.
        if workspace_file::is_workspace_file(path) {
            return self.open_the_workspace(path);
        }
        if is_supported_image(path) {
            return self.open_the_image(path, preview);
        }
        if video::supports(path) {
            return self.open_the_video(path, preview);
        }
        if is_office_document(path) {
            return self.open_the_office_document(path, preview);
        }
        if is_zip_archive(path) {
            return self.open_the_zip_archive(path, preview);
        }
        if self.the_language_of(path).is_some() || is_common_text_file(path) {
            return self.open_the_text_of_the_file(path, preview);
        }
        self.say_the_file_format_is_not_supported(path);
        false
    }

    fn say_the_file_format_is_not_supported(&mut self, path: &Path) {
        let format = extension_of(path)
            .map(|extension| format!(".{extension}"))
            .unwrap_or_else(|| "无扩展名".to_owned());
        let message = self.settings_state.translator.t_with(
            "tabs.unsupported_format",
            &[("path", &path.display().to_string()), ("format", &format)],
        );
        self.refuse(&message);
    }

    fn open_the_office_document(&mut self, path: &Path, preview: bool) -> bool {
        let text = match office_oxide::extract_text(path) {
            Ok(text) => text,
            Err(error) => {
                let message = self.settings_state.translator.t_with(
                    "tabs.open_failed",
                    &[
                        ("path", &path.display().to_string()),
                        ("error", &error.to_string()),
                    ],
                );
                self.refuse(&message);
                return false;
            }
        };
        self.open_read_only_text(path, preview, &text, "tabs.office_read_only")
    }

    fn open_the_zip_archive(&mut self, path: &Path, preview: bool) -> bool {
        let text = match zip_listing(path) {
            Ok(text) => text,
            Err(error) => {
                let message = self.settings_state.translator.t_with(
                    "tabs.open_failed",
                    &[("path", &path.display().to_string()), ("error", &error)],
                );
                self.refuse(&message);
                return false;
            }
        };
        self.open_read_only_text(path, preview, &text, "tabs.zip_read_only")
    }

    fn open_read_only_text(
        &mut self,
        path: &Path,
        preview: bool,
        text: &str,
        status: &str,
    ) -> bool {
        let workspace = self.workspace.clone();
        let opened = self.open_loaded_text(path, preview, None, || {
            workspace
                .open(path)
                .map(|document| (document, Some(Editor::new(text))))
        });
        if !opened {
            return false;
        }
        self.panes[front_tab(&self.groups)].read_only = true;
        self.status = Some(self.settings_state.translator.t(status).to_owned());
        true
    }

    pub(crate) fn open_from_explorer(&mut self, path: &Path, preview: bool) {
        let Some(window) = self.window.as_ref() else {
            self.open_file_with_preview(path, preview);
            return;
        };
        if workspace_file::is_workspace_file(path)
            || is_supported_image(path)
            || video::supports(path)
            || is_office_document(path)
            || is_zip_archive(path)
            || (self.the_language_of(path).is_none() && !is_common_text_file(path))
            || self
                .tabs_state
                .tabs
                .tabs()
                .iter()
                .any(|tab| tab.path.as_deref() == Some(path))
        {
            self.open_file_with_preview(path, preview);
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        if self.explorer_loader.is_none() {
            self.explorer_loader = ExplorerLoader::start(self.event_proxy.clone()).ok();
        }
        if let Some(loader) = &self.explorer_loader {
            loader.submit(ExplorerLoad {
                workspace: self.workspace.clone(),
                path: path.to_path_buf(),
                result: send,
            });
            self.explorer_open = Some((
                window.id(),
                self.panes[front_tab(&self.groups)].tab,
                path.to_path_buf(),
                preview,
                receive,
            ));
        } else {
            self.open_file_with_preview(path, preview);
        }
    }

    pub(crate) fn pump_explorer_open(&mut self) -> bool {
        let Some((window, tab, path, preview, receive)) = self.explorer_open.take() else {
            return false;
        };
        if self
            .window
            .as_ref()
            .is_none_or(|current| current.id() != window)
            || self
                .panes
                .get(front_tab(&self.groups))
                .is_none_or(|pane| pane.tab != tab)
        {
            return false;
        }
        match receive.try_recv() {
            Ok((opened, branch)) => {
                self.open_loaded_text(&path, preview, Some(branch), || opened);
                true
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                self.explorer_open = Some((window, tab, path, preview, receive));
                false
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
        }
    }

    fn open_the_image(&mut self, path: &Path, preview: bool) -> bool {
        let before = self.tabs_state.tabs.len();
        let tab = self
            .tabs_state
            .tabs
            .open_image(path.to_path_buf(), shell::title_of(path));
        let index = self
            .tabs_state
            .tabs
            .index_of(tab)
            .expect("the image tab was just opened");
        if self.tabs_state.tabs.len() == before {
            if !preview {
                self.tabs_state.tab_state.make_permanent(&tab);
            }
            self.activate_tab(index);
            self.remember_the_file(path);
            return true;
        }
        let decoded = std::fs::read(path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| image::load_from_memory(&bytes).map_err(|error| error.to_string()));
        let picture = match decoded {
            Ok(picture) => picture.to_rgba8(),
            Err(error) => {
                self.tabs_state.tabs.close(tab);
                self.status = Some(format!("无法打开图片 {}：{error}", path.display()));
                return false;
            }
        };
        let (width, height) = picture.dimensions();
        let rgba = picture.into_raw();
        let texture = match self
            .renderer
            .as_mut()
            .map(|renderer| renderer.insert_image(width, height, &rgba))
        {
            Some(Ok(texture)) => Some(texture),
            Some(Err(error)) => {
                self.tabs_state.tabs.close(tab);
                self.status = Some(format!("图片无法上传到显卡：{error:?}"));
                return false;
            }
            None => None,
        };
        let previous = if preview {
            self.groups
                .tabs_of(self.groups.active())
                .iter()
                .copied()
                .find(|other| {
                    self.tabs_state
                        .tab_state
                        .is_preview(&self.panes[*other].tab)
                })
        } else {
            None
        };
        self.tabs_state.images.insert(
            tab,
            OpenImage {
                path: path.to_path_buf(),
                width,
                height,
                texture,
            },
        );
        self.panes.push(EditorPane::scratch(tab, None));
        self.groups.add(index);
        self.activate_tab(index);
        if preview {
            self.tabs_state.tab_state.set_preview(&tab, true);
            if let Some(previous) = previous {
                self.close_tab(previous);
            }
        }
        self.remember_the_file(path);
        self.save_session();
        true
    }

    /// Opens a video in a tab.
    ///
    /// The tab is put in the strip at once, the way an image is: the header
    /// is read and the first picture is decoded afterwards, on the window
    /// thread's own time. A file the decoder cannot read closes its tab again
    /// and says why.
    fn open_the_video(&mut self, path: &Path, preview: bool) -> bool {
        let before = self.tabs_state.tabs.len();
        let tab = self
            .tabs_state
            .tabs
            .open_video(path.to_path_buf(), shell::title_of(path));
        let index = self
            .tabs_state
            .tabs
            .index_of(tab)
            .expect("the video tab was just opened");
        if self.tabs_state.tabs.len() == before {
            if !preview {
                self.tabs_state.tab_state.make_permanent(&tab);
            }
            self.activate_tab(index);
            self.remember_the_file(path);
            return true;
        }
        let player = match video::Player::open(path) {
            Ok(player) => player,
            Err(error) => {
                self.tabs_state.tabs.close(tab);
                let message = self.settings_state.translator.t_with(
                    "tabs.open_failed",
                    &[("path", &path.display().to_string()), ("error", &error)],
                );
                self.refuse(&message);
                return false;
            }
        };
        let width = player.info().width;
        let height = player.info().height;
        let previous = if preview {
            self.groups
                .tabs_of(self.groups.active())
                .iter()
                .copied()
                .find(|other| {
                    self.tabs_state
                        .tab_state
                        .is_preview(&self.panes[*other].tab)
                })
        } else {
            None
        };
        self.tabs_state.videos.insert(
            tab,
            OpenVideo {
                path: path.to_path_buf(),
                player,
                width,
                height,
                texture: None,
            },
        );
        self.panes.push(EditorPane::scratch(tab, None));
        self.groups.add(index);
        self.activate_tab(index);
        if preview {
            self.tabs_state.tab_state.set_preview(&tab, true);
            if let Some(previous) = previous {
                self.close_tab(previous);
            }
        }
        self.remember_the_file(path);
        self.save_session();
        true
    }

    pub(crate) fn upload_pending_images(&mut self) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        for image in self
            .tabs_state
            .images
            .values_mut()
            .filter(|image| image.texture.is_none())
        {
            let Ok(bytes) = std::fs::read(&image.path) else {
                continue;
            };
            let Ok(picture) = image::load_from_memory(&bytes) else {
                continue;
            };
            let rgba = picture.to_rgba8();
            if let Ok(texture) = renderer.insert_image(image.width, image.height, rgba.as_raw()) {
                image.texture = Some(texture);
            }
        }
    }

    /// Remembers that a file was opened, and writes the list down.
    ///
    /// The files of a window that is put back are not remembered: they were
    /// not opened now, and they must not push the files that were opened
    /// lately to the front.
    pub(crate) fn remember_the_file(&mut self, path: &Path) {
        if self.session_state.restoring_window {
            return;
        }
        self.session_state.recent.remember_file(path);
        self.save_the_recent();
    }

    /// Remembers that a command was run, and writes the list down.
    pub(crate) fn remember_the_command(&mut self, id: &str) {
        self.session_state.recent.remember_command(id);
        self.save_the_recent();
    }

    /// Writes the list of the things that were used lately down.
    ///
    /// The list is kept next to the session, in a file of its own.
    pub(crate) fn save_the_recent(&mut self) {
        let Some(path) = self
            .session_state
            .session_path
            .as_ref()
            .map(|session| session.with_file_name(recent::FILE_NAME))
        else {
            return;
        };
        let recent = &self.session_state.recent;
        if self
            .last_saved_recent
            .as_ref()
            .is_some_and(|(saved_path, saved)| {
                saved_path == &path && saved == recent && path.is_file()
            })
        {
            return;
        }
        match recent::write(&path, recent) {
            Ok(()) => self.last_saved_recent = Some((path, recent.clone())),
            Err(error) => {
                self.last_saved_recent = None;
                self.note(&error);
            }
        }
    }

    /// Writes the messages of the commits that were made down.
    ///
    /// They are kept next to the session, in a file of their own.
    pub(crate) fn save_the_commit_messages(&mut self) {
        let Some(path) = self
            .session_state
            .session_path
            .as_ref()
            .map(|session| session.with_file_name(commit_messages::FILE_NAME))
        else {
            return;
        };
        let result = commit_messages::write(&path, &self.session_state.commit_messages);
        if let Err(error) = result {
            self.note(&error);
        }
    }

    /// Starts remembering the shape of the window in the file of the user.
    ///
    /// The entry point calls this when the command line named a file: the
    /// window is not the one of the last run, but it is the window the next
    /// run (which names no file) wants back.
    pub fn record_the_session(&mut self) {
        let Some(path) = session::user_path() else {
            return;
        };
        self.set_session_path(path);
        self.remember_current_project_roots();
        self.save_session();
    }

    /// Puts back the window of the last run, when there is one.
    ///
    /// This is what the entry point calls when the command line named no
    /// file: the shape of the last window is read from the folder the
    /// settings live in, and put back. Returns whether anything was put back.
    pub fn resume_the_session(&mut self) -> bool {
        let Some(path) = session::user_path() else {
            return false;
        };
        self.set_session_path(path.clone());
        let loaded = session::read(&path);
        let mut said: Vec<String> = loaded.errors.clone();
        if loaded.session.is_empty() {
            // A file that is not there is the first run; one that is there
            // and empty is a session where nothing was open.
            if path.is_file() {
                said.push("上次没有开着的文件".to_owned());
            }
            if !said.is_empty() {
                self.status = Some(said.join("；"));
            }
            return false;
        }
        let notes = self.resume(&loaded.session);
        self.remember_current_project_roots();
        let files = loaded.session.files.len();
        let columns = loaded.session.columns.len().max(1);
        let mut message = format!("恢复了 {files} 个文件（{columns} 栏）");
        for line in &notes {
            message.push_str(&format!("；{line}"));
        }
        for error in &loaded.errors {
            message.push_str(&format!("；{error}"));
        }
        self.status = Some(message);
        true
    }

    /// Writes the shape of the window into the session file.
    ///
    /// It is called whenever the shape changes. A window that is remembered
    /// only on a clean exit forgets everything a crash took with it.
    pub(crate) fn save_session(&mut self) {
        let Some(path) = self.session_state.session_path.clone() else {
            return;
        };
        let session = self.session();
        let session_is_saved =
            self.last_saved_session
                .as_ref()
                .is_some_and(|(saved_path, saved)| {
                    saved_path == &path && saved == &session && path.is_file()
                });
        if !session_is_saved {
            match session::write(&path, &session) {
                Ok(()) => {
                    self.last_saved_session = Some((path.clone(), session));
                    self.session_state.session_saving_failed = false;
                }
                Err(said) => {
                    self.last_saved_session = None;
                    // Report a repeated failure only once in the status bar.
                    if !self.session_state.session_saving_failed {
                        self.session_state.session_saving_failed = true;
                        self.status = Some(format!("窗口的样子没有记住：{said}"));
                    }
                    self.note(&format!("会话写不进去：{said}"));
                }
            }
        }
        let layout = serde_json::json!({
            "zen": self.layout_state.zen_mode, "centered": self.layout_state.centered_layout, "fullscreen": self.layout_state.fullscreen,
            "sidebarWidth": self.layout_state.sidebar_width, "agentWidth": self.layout_state.agent_width,
            "sidebarOpen": self.layout_state.sidebar.is_open(), "agentOpen": self.agent_state.agent_panel_open,
            "splits": self.layout_state.split_ratios, "pinned": self.pinned_paths,
        });
        let layout_path = path.with_file_name("workbench-layout.json");
        if self
            .last_saved_workbench_layout
            .as_ref()
            .is_some_and(|(saved_path, saved)| {
                saved_path == &layout_path && saved == &layout && layout_path.is_file()
            })
        {
            return;
        }
        match std::fs::write(&layout_path, layout.to_string()) {
            Ok(()) => self.last_saved_workbench_layout = Some((layout_path, layout)),
            Err(error) => {
                self.last_saved_workbench_layout = None;
                self.note(&format!("无法保存布局：{error}"));
            }
        }
    }

    /// Remembers what the editor is doing, for the report of a crash.
    ///
    /// The report says it, so the person does not have to remember it: the
    /// file that was open, the workspace that was open.
    pub(crate) fn remember_what_the_editor_is_doing(&mut self) {
        let front = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| document.path().display().to_string())
            .unwrap_or_else(|| "没有打开的文件".to_owned());
        let workspace = self
            .session_state
            .open_workspace
            .as_ref()
            .map(|workspace| workspace.name.clone())
            .unwrap_or_else(|| "没有工作区".to_owned());
        let line = format!("在看的文件：{front}；工作区：{workspace}");
        if line != self.session_state.last_remembered_state {
            self.session_state.last_remembered_state = line.clone();
            crash_report::set_state(line);
        }
    }

    /// The folder the project is in: the first root of the tree of files, or
    /// the folder of the file that is open.
    pub(crate) fn the_root_of_the_project(&self) -> Option<PathBuf> {
        if let Some(tree) = self.explorer_state.tree.as_ref()
            && let Some(root) = tree.roots().first()
        {
            return Some((*root).to_path_buf());
        }
        self.panes
            .get(front_tab(&self.groups))
            .and_then(|pane| pane.document.as_ref())
            .and_then(|document| document.path().parent())
            .map(Path::to_path_buf)
    }

    /// The folder the settings of a folder live in: the first root of the
    /// workspace, or the folder of the project.
    ///
    /// A workspace with more than one folder has one set of settings of a
    /// folder: the one of its first root. That is the folder the person
    /// opened first, and it is the one VS Code offers as well.
    pub(crate) fn the_folder_of_the_settings(&self) -> Option<PathBuf> {
        if let Some(workspace) = self.session_state.open_workspace.as_ref()
            && let Some(root) = workspace.roots.first()
        {
            return Some(root.path.clone());
        }
        self.the_root_of_the_project()
    }

    /// Saves the workspace.
    ///
    /// A workspace that is open is written back into the file it was read
    /// from. A project that has no workspace file yet gets one of its own,
    /// named after the folder and put next to it.
    pub(crate) fn save_the_workspace(&mut self) {
        let (path, contents) = match self.session_state.open_workspace.clone() {
            Some(workspace) => (workspace.path.clone(), workspace.contents()),
            None => {
                let Some(root) = self.the_root_of_the_project() else {
                    self.status = Some("还没有工程可以保存：先打开一个文件夹".to_owned());
                    return;
                };
                let Some(name) = root
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                else {
                    self.status = Some(format!("{} 没有名字，存不成工作区", root.display()));
                    return;
                };
                let path = root.join(format!("{name}{}", workspace_file::SUFFIX));
                let contents = workspace_file::Contents {
                    folders: vec![workspace_file::Folder {
                        path: ".".to_owned(),
                        name: None,
                    }],
                    settings: std::collections::BTreeMap::new(),
                };
                (path, contents)
            }
        };
        match workspace_file::write(&path, &contents) {
            Ok(()) => self.status = Some(format!("工作区写到 {}", path.display())),
            Err(error) => self.status = Some(format!("工作区写不进去：{error}")),
        }
    }

    /// Builds the tree of files of the workspace that is open.
    ///
    /// The tree of a workspace is the tree of the folders it names: a folder
    /// that is added or taken out changes it.
    pub(crate) fn rebuild_the_tree_of_the_workspace(&mut self) {
        let Some(workspace) = self.session_state.open_workspace.as_ref() else {
            return;
        };
        let roots = workspace
            .roots
            .iter()
            .map(|root| (root.name.clone(), root.path.clone()))
            .collect();
        self.explorer_state.tree = Some(FileForest::many(roots));
        // The project is the folders of the workspace: a folder that was
        // added or taken out is a different project.
        self.session_state.project_roots = self
            .session_state
            .open_workspace
            .as_ref()
            .map(|workspace| {
                workspace
                    .roots
                    .iter()
                    .map(|root| root.path.clone())
                    .collect()
            })
            .unwrap_or_default();
        self.remember_current_project_roots();
        // The tree is made again, so the folders that were open are opened
        // again: the tree is put back the way it was left.
        self.open_the_folders_that_were_open();
    }

    /// Writes the workspace that is open back into its file.
    ///
    /// The workspace file is the truth of a workspace: a folder that is only
    /// on the screen is not a folder of the project.
    pub(crate) fn write_the_workspace_back(&self) -> Result<(), String> {
        let Some(workspace) = self.session_state.open_workspace.as_ref() else {
            return Err("还没有工作区".to_owned());
        };
        workspace_file::write(&workspace.path, &workspace.contents())
    }

    /// Asks for the path of the folder to add to the workspace.
    ///
    /// The path is taken from the folder of the workspace file itself, unless
    /// it is absolute: a path that is written down in the file means the same
    /// thing wherever the file is.
    pub(crate) fn open_the_add_folder_box(&mut self) {
        if self.session_state.open_workspace.is_none() {
            self.status = Some("还没有工作区，先打开一个工作区文件".to_owned());
            return;
        }
        // The panels that take every key give up their place: the box needs
        // the keyboard, and a box nobody can see is a box nobody can use.
        self.take_over_the_keyboard();
        self.panels_state.add_folder_box = Some(RenameBox::message("文件夹路径"));
        self.status = Some(
            "写文件夹的路径（相对工作区文件所在目录，或写全路径），回车确认，Esc 取消".to_owned(),
        );
    }

    pub(crate) fn open_project_folder(&mut self, path: &Path) -> bool {
        let path = match std::path::absolute(path).and_then(|path| {
            std::fs::read_dir(&path)?;
            Ok(path)
        }) {
            Ok(path) => path,
            Err(error) => {
                self.status = Some(format!("无法打开文件夹 {}：{error}", path.display()));
                return false;
            }
        };
        self.close_remote_repository();
        self.explorer_state.tree = Some(FileForest::single(path.clone()));
        // The project the window is working on is the folder that was opened:
        // the work that is not saved is kept under that project's own name.
        self.session_state.project_roots = vec![path.clone()];
        self.git_state.source_control = None;
        self.open_the_folders_that_were_open();
        self.explorer_state.folder_opened_explicitly = true;
        self.explorer_state.explorer_tree_state.clear_selection();
        self.explorer_state.explorer_focus = false;
        self.remember_recent_project(&path);
        self.status = Some(format!("已打开文件夹 {}", path.display()));
        // The tasks of the project are read: the file of the tasks belongs to
        // the folder that was opened.
        self.read_the_tasks_of_the_project();
        if self.layout_state.sidebar.selected() == Some(&Section::Builtin(Activity::SourceControl))
        {
            self.refresh_source_control_sidebar();
        }
        true
    }

    /// Remembers a project folder independently of how it was opened.
    pub(crate) fn remember_recent_project(&mut self, path: &Path) {
        self.session_state
            .recent_projects
            .retain(|recent| recent != path);
        self.session_state
            .recent_projects
            .insert(0, path.to_owned());
        self.session_state.recent_projects.truncate(8);
        let Some(session) = &self.session_state.session_path else {
            return;
        };
        let result = serde_json::to_vec(&self.session_state.recent_projects)
            .map_err(std::io::Error::other)
            .and_then(|data| {
                let Some(parent) = session.parent() else {
                    return Ok(());
                };
                std::fs::create_dir_all(parent)?;
                std::fs::write(session.with_file_name("recent-projects.json"), data)
            });
        if let Err(error) = result {
            self.note(&format!("无法保存最近项目：{error}"));
        }
    }

    /// Remembers every root represented by the current project or workspace.
    pub(crate) fn remember_current_project_roots(&mut self) {
        let roots = self.session_state.project_roots.clone();
        for root in roots.iter().rev() {
            self.remember_recent_project(root);
        }
    }

    /// Adds a folder to the workspace that is open.
    ///
    /// Returns whether the folder was added: a folder that is not there is
    /// said out loud and not added, and the box stays open so that the path
    /// can be written again.
    pub(crate) fn add_a_folder_to_the_workspace(&mut self, path: &str) -> bool {
        let Some(mut workspace) = self.session_state.open_workspace.take() else {
            self.status = Some("还没有工作区，先打开一个工作区文件".to_owned());
            return false;
        };
        let name = match workspace.add_root(path) {
            Ok(name) => name,
            Err(reason) => {
                self.session_state.open_workspace = Some(workspace);
                self.status = Some(reason);
                return false;
            }
        };
        self.session_state.open_workspace = Some(workspace);
        self.rebuild_the_tree_of_the_workspace();
        match self.write_the_workspace_back() {
            Ok(()) => self.status = Some(format!("把 {name} 加进工作区了")),
            // The tree is already new: the file that could not be written is
            // said out loud, and the person is not held back by it.
            Err(error) => self.status = Some(format!("加进来了，但工作区文件写不进去：{error}")),
        }
        true
    }

    /// Takes a folder out of the workspace that is open.
    pub(crate) fn remove_a_folder_from_the_workspace(&mut self, path: &Path) {
        let Some(mut workspace) = self.session_state.open_workspace.take() else {
            self.status = Some("还没有工作区，先打开一个工作区文件".to_owned());
            return;
        };
        let name = match workspace.remove_root(path) {
            Ok(name) => name,
            Err(reason) => {
                self.session_state.open_workspace = Some(workspace);
                self.status = Some(reason);
                return;
            }
        };
        self.session_state.open_workspace = Some(workspace);
        self.rebuild_the_tree_of_the_workspace();
        match self.write_the_workspace_back() {
            Ok(()) => self.status = Some(format!("把 {name} 从工作区拿掉了")),
            Err(error) => self.status = Some(format!("拿掉了，但工作区文件写不进去：{error}")),
        }
    }

    /// Opens the file of the settings of the workspace, as it is written down.
    ///
    /// The file of a workspace is a file of JSON, and it is opened as the text
    /// it is: the person who asks for it wants to read it and to change it.
    pub(crate) fn open_the_settings_json_of_the_workspace(&mut self) {
        let Some(workspace) = self.session_state.open_workspace.clone() else {
            self.status = Some("没有打开工作区，没有工作区的设置文件".to_owned());
            return;
        };
        self.open_the_json_of_the_settings(workspace.path, "工作区");
    }

    /// Writes a setting into the file of the workspace.
    pub(crate) fn write_the_setting_of_the_workspace(
        &mut self,
        id: &str,
        value: &SettingValue,
    ) -> Result<(), String> {
        let Some(mut workspace) = self.session_state.open_workspace.clone() else {
            return Err("没有打开工作区，这个设置没有地方可写".to_owned());
        };
        workspace
            .settings
            .insert(id.to_owned(), value.to_json().to_string());
        workspace_file::write(&workspace.path, &workspace.contents())
    }

    /// Writes the buffer of a tab over the file, even though the file changed.
    ///
    /// The user was asked and said so; this is the answer to that question.
    pub(crate) fn save_over_tab(&mut self, tab: TabId) {
        let Some(index) = self.tabs_state.tabs.index_of(tab) else {
            return;
        };
        let Some(path) = self.panes[index]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            return;
        };
        let text = self.panes[index].editor.text();
        // The file is read again first, so that the fingerprint the workspace
        // checks against is the one of the file that is on disk now.
        match self.workspace.open(&path) {
            Ok(mut document) => match self.workspace.save(&mut document, &text) {
                Ok(()) => {
                    self.panes[index].document = Some(document);
                    self.detector.watch(
                        self.panes[index].document.as_ref().unwrap().path(),
                        self.panes[index].document.as_ref().unwrap().fingerprint(),
                    );
                    self.status = Some(format!("已覆盖 {}", path.display()));
                }
                Err(error) => {
                    self.status = Some(format!("保存失败：{error}"));
                }
            },
            Err(error) => {
                self.status = Some(format!("保存失败：{error}"));
            }
        }
    }

    /// The paths of the files that are open.
    pub(crate) fn open_paths(&self) -> Vec<String> {
        self.panes
            .iter()
            .filter_map(|pane| pane.document.as_ref())
            .map(|document| document.display_path())
            .collect()
    }

    /// Writes the changes of a file that is not open in the editor to disk.
    pub(crate) fn write_a_file(
        &mut self,
        uri: &str,
        changes: &[(std::ops::Range<TextOffset>, String)],
    ) -> Result<(), String> {
        let Some(path) = mobius_lsp::protocol::uri_to_path(uri) else {
            return Err(format!("{uri} 不是编辑器能写的文件"));
        };
        let mut document = self
            .workspace
            .open(&path)
            .map_err(|error| format!("{} 读不了：{error}", path.display()))?;
        let mut buffer = mobius_text::Buffer::new(document.saved_text());
        // The edits have to be in the order of the text, and they may not
        // overlap.
        let mut sorted = changes.to_vec();
        sorted.sort_by_key(|(range, _)| (range.start, range.end));
        let text_edits = sorted
            .iter()
            .map(|(range, text)| mobius_text::TextEdit::new(range.clone(), text.clone()))
            .collect();
        let transaction = mobius_text::Transaction::new(buffer.version(), text_edits);
        buffer
            .apply(transaction)
            .map_err(|error| format!("{} 改不了：{error}", path.display()))?;
        self.workspace
            .save(&mut document, &buffer.text())
            .map_err(|error| format!("{} 写不进去：{error}", path.display()))
    }

    /// Writes the layout out, when somebody asked for it.
    ///
    /// The checks under `tools/` count pixels in the window, and they have to
    /// know where the parts of the window are. The numbers are written down
    /// once here, and the checks read them: a number that is written down
    /// twice goes wrong, and the menu bar was thirty pixels tall in the
    /// editor and nothing at all in the checks.
    ///
    /// The file is written when the layout changes and not on every frame.
    pub(crate) fn write_the_layout_out(&self, layout: &WindowLayout) {
        let Some(path) = std::env::var_os("CODEWEAVER_LAYOUT_FILE") else {
            return;
        };
        let numbers = self.the_numbers_of_the_layout(layout);
        let text = numbers.to_string();
        if self.session_state.layout_written.borrow().as_deref() == Some(text.as_str()) {
            return;
        }
        let path = PathBuf::from(path);
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if std::fs::write(&path, &text).is_ok() {
            // The file is written with the state of the editor behind it: the
            // state is a cell, so that the layout can be written without the
            // application being made mutable for it.
            *self.session_state.layout_written.borrow_mut() = Some(text);
        }
    }

    /// Remembers the message of a commit that was made.
    ///
    /// The messages are kept per repository, next to the session: the box
    /// that asks for one can offer them again.
    pub(crate) fn remember_the_commit_message(&mut self, root: &std::path::Path, message: &str) {
        self.session_state.commit_messages.remember(root, message);
        self.save_the_commit_messages();
    }

    pub(crate) fn open_quick_open(&mut self) {
        let roots = self.the_roots_to_search();
        if roots.is_empty() {
            self.status = Some("没有可快速打开的工程文件".to_owned());
            return;
        }
        let was_open = self.search_state.quick_open.is_some();
        if !was_open {
            self.focus_control(ui_runtime::focus_id::QUICK_OPEN_INPUT);
        }
        self.take_the_keyboard_from_the_terminal();
        let worktree = self
            .explorer_state
            .tree
            .as_ref()
            .map(FileForest::worktree)
            .unwrap_or_default();
        // The `>` in the box asks for the commands: the picker has the list of
        // the commands from the start, the way VS Code has it.
        let context = self.command_context();
        let keys = self.command_context_keys(&context);
        let commands = CommandPalette::open(
            &self.commands,
            &context,
            &keys,
            &self.settings_state.translator,
            &self.session_state.recent.the_commands(),
        );
        self.search_state.quick_open = Some(QuickOpen::with_worktree_and_recent(
            roots,
            &worktree,
            self.session_state.recent.the_files(),
            Some(commands),
        ));
        self.status = Some(
            "输入文件名过滤，↑↓ 或点击选择，Enter 打开，Esc 关闭；> 找命令，: 跳到行，@ 找文件符号"
                .to_owned(),
        );
    }

    /// Takes back the change that touched several files.
    ///
    /// Every file of that change goes back: this is the one Ctrl+Z that
    /// takes a whole bulk edit back.
    pub(crate) fn undo_the_workspace_change(&mut self) -> bool {
        let outcome = {
            let mut applier = WorkspaceApplier {
                panes: &mut self.panes,
                workspace: &self.workspace,
            };
            self.workspace_undo.undo_with(&mut applier)
        };
        match outcome {
            Ok(Some(group)) => {
                self.sync_dirty_flags();
                for index in 0..self.panes.len() {
                    self.tell_server_about_the_change_of(index);
                }
                self.status = Some(format!("已退回 {} 个文件的改动", group.len()));
                true
            }
            Ok(None) => false,
            Err(error) => {
                self.status = Some(format!("没能退回这次改动：{error}"));
                false
            }
        }
    }

    /// Makes the change that touched several files again.
    pub(crate) fn redo_the_workspace_change(&mut self) -> bool {
        let outcome = {
            let mut applier = WorkspaceApplier {
                panes: &mut self.panes,
                workspace: &self.workspace,
            };
            self.workspace_undo.redo_with(&mut applier)
        };
        match outcome {
            Ok(Some(group)) => {
                self.sync_dirty_flags();
                for index in 0..self.panes.len() {
                    self.tell_server_about_the_change_of(index);
                }
                self.status = Some(format!("已把 {} 个文件的改动再做一遍", group.len()));
                true
            }
            Ok(None) => false,
            Err(error) => {
                self.status = Some(format!("没能再做一遍这次改动：{error}"));
                false
            }
        }
    }

    /// Writes a file that the host of the extensions asked for.
    ///
    /// A file that is **open** is refused: the text on the screen and the
    /// text on the disk would not be the same text, and the person would be
    /// looking at one of them. The write goes through the workspace, so a
    /// file that somebody else changed on the disk is not overwritten.
    pub(crate) fn write_a_file_for_the_host(
        &mut self,
        path: &Path,
        text: &str,
    ) -> Result<(), String> {
        let open = self
            .panes
            .iter()
            .any(|pane| pane.document.as_ref().is_some_and(|d| d.path() == path));
        if open {
            return Err(format!("{} 正开着，请用编辑器改它", path.display()));
        }
        let mut document = self
            .workspace
            .open(path)
            .map_err(|error| format!("{} 读不出来：{error}", path.display()))?;
        self.workspace
            .save(&mut document, text)
            .map_err(|error| format!("{} 写不进去：{error}", path.display()))
    }
}

fn zip_listing(path: &Path) -> Result<String, String> {
    const MAX_ENTRIES: usize = 10_000;
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    let shown = archive.len().min(MAX_ENTRIES);
    let mut text = format!("ZIP archive: {} entries\n\n", archive.len());
    for index in 0..shown {
        let entry = archive.by_index(index).map_err(|error| error.to_string())?;
        let kind = if entry.is_dir() { "dir " } else { "file" };
        let name = entry.name().map_err(|error| error.to_string())?;
        text.push_str(&format!("{kind}\t{:>12}\t{name}\n", entry.size()));
    }
    if archive.len() > MAX_ENTRIES {
        text.push_str(&format!(
            "\n… {} more entries are not shown.\n",
            archive.len() - MAX_ENTRIES
        ));
    }
    Ok(text)
}

#[cfg(test)]
mod image_tests {
    use super::is_supported_image;
    use std::path::Path;

    #[test]
    fn recognizes_the_supported_raster_images_case_insensitively() {
        assert!(is_supported_image(Path::new("cover.PNG")));
        assert!(is_supported_image(Path::new("cover.jpg")));
        assert!(is_supported_image(Path::new("cover.JPEG")));
        assert!(!is_supported_image(Path::new("cover.webp")));
        assert!(!is_supported_image(Path::new("cover.png.txt")));
    }
}
