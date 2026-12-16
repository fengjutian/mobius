// The panels behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// Says to the person that the thing cannot be done.
    ///
    /// The log is not enough: a question that cannot be asked has to be
    /// refused on the screen, or the editor looks like it did nothing.
    pub(crate) fn refuse(&mut self, message: &str) {
        self.status = Some(message.to_owned());
        self.note(message);
        // The message is a toast as well: the status bar is one line, and the
        // next thing the editor says takes its place. A mistake that is only
        // written in the status bar is a mistake that is gone.
        self.toasts.say(message, toast::Severity::Error);
    }

    /// Says something in the corner of the window.
    ///
    /// It is the way the editor says something that is not a mistake: a thing
    /// that worked, a thing that is going to take a while, a thing the person
    /// should know about.
    pub(crate) fn announce(&mut self, message: &str, severity: toast::Severity) {
        self.toasts.say(message, severity);
    }

    /// Opens or closes the list of the messages.
    pub(crate) fn toggle_the_list_of_the_messages(&mut self) {
        if self.toasts.center_open {
            self.close_the_list_of_the_messages();
        } else {
            self.open_the_list_of_the_messages();
        }
    }

    /// Opens the list of the messages.
    pub(crate) fn open_the_list_of_the_messages(&mut self) {
        self.toasts.open();
        self.status = Some("通知中心打开了".to_owned());
    }

    /// Closes the list of the messages.
    pub(crate) fn close_the_list_of_the_messages(&mut self) {
        self.toasts.close();
        self.status = Some("通知中心关掉了".to_owned());
    }

    /// What the editor says about the quiet mode.
    pub(crate) fn the_said_of_the_quiet_mode(&self) -> String {
        if self.toasts.do_not_disturb {
            "不打扰模式开了：消息只写下来，不浮在角上".to_owned()
        } else {
            "不打扰模式关了".to_owned()
        }
    }

    /// Handles a click on the messages or on the list of them.
    ///
    /// It says whether the click was one of them: a click that is not on a
    /// message belongs to the thing under it.
    pub(crate) fn press_a_message(&mut self, cursor: Point, size: Size) -> bool {
        // The list of the messages is over the window: while it is open it
        // takes the click, and a click outside of it closes it.
        if self.toasts.center_open {
            let area = self.the_area_of_the_messages(size);
            let center = toast::the_center(area, &self.toasts);
            match toast::hit_center(&center, cursor) {
                Some(toast::CenterHit::Clear) => {
                    self.toasts.clear();
                    self.status = Some("消息都清掉了".to_owned());
                }
                Some(toast::CenterHit::Quiet) => {
                    self.toasts.do_not_disturb = !self.toasts.do_not_disturb;
                    let said = self.the_said_of_the_quiet_mode();
                    self.status = Some(said);
                }
                Some(toast::CenterHit::Row(index)) => {
                    // A message that is taken off the list is a message that
                    // the person has dealt with.
                    self.toasts.forget(index);
                }
                None => {
                    self.toasts.close();
                }
            }
            return true;
        }
        // The bell of the messages is in the bar at the bottom of the window.
        let layout = self.window_layout(size);
        let bar = self.status_bar_text();
        let mut status = status_bar::StatusBarElement::new(&bar, &self.theme.palette);
        crate::ui_element::Element::layout(
            &mut status,
            &mut crate::ui_element::LayoutContext {
                viewport: Rect::new(0.0, 0.0, size.width, size.height),
            },
            layout.status_bar,
        );
        if matches!(
            crate::ui_element::Element::hit_test(&status, cursor),
            Some(status_bar::Hit::Bell)
        ) {
            self.toggle_the_list_of_the_messages();
            return true;
        }
        // The messages themselves.
        let area = self.the_area_of_the_messages(size);
        let mut fallback = mobius_ui::MonospaceMeasurer::new(8.0);
        let mut shaped = self
            .renderer
            .as_mut()
            .map(|renderer| RendererMeasurer::new(renderer, TextFamily::SansSerif));
        let measurer: &mut dyn mobius_ui::TextMeasurer = match shaped.as_mut() {
            Some(shaped) => shaped,
            None => &mut fallback,
        };
        let boxes = toast::the_boxes(area, &self.toasts, measurer);
        match toast::hit_toast(&boxes, cursor) {
            Some(toast::ToastHit::Button(index, number)) => {
                let command = self
                    .toasts
                    .the_visible()
                    .get(index)
                    .and_then(|toast| toast.buttons.get(number))
                    .map(|button| button.command.clone());
                self.toasts.dismiss(index);
                if let Some(command) = command {
                    self.run_the_command(&command);
                }
            }
            Some(toast::ToastHit::Close(index)) => self.toasts.dismiss(index),
            None => return false,
        }
        true
    }

    /// Handles the keys of the list of the messages.
    ///
    /// The list takes every key while it is open: a key that is typed into
    /// the document is not a key of the list.
    pub(crate) fn handle_the_list_of_the_messages<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        if !self.toasts.center_open {
            return false;
        }
        match key {
            Key::Named(NamedKey::Escape) => {
                self.toasts.close();
                self.status = Some("通知中心关掉了".to_owned());
            }
            Key::Named(NamedKey::ArrowDown) => self.toasts.pick_next(),
            Key::Named(NamedKey::ArrowUp) => self.toasts.pick_previous(),
            Key::Named(NamedKey::Enter) => {
                // The first button of the message that is picked runs: a
                // message that offers something offers it here too.
                let command = self
                    .toasts
                    .the_picked()
                    .and_then(|toast| toast.buttons.first())
                    .map(|button| button.command.clone());
                if let Some(command) = command {
                    self.run_the_command(&command);
                }
            }
            _ => {}
        }
        true
    }

    /// Takes away the messages whose time is up.
    ///
    /// It says whether anything went: the window has to be drawn again when
    /// something went, or a message that should have gone stays on the screen.
    pub(crate) fn pump_the_messages(&mut self) -> bool {
        self.toasts.expire(std::time::Instant::now())
    }

    /// Whether the file that is in front may be changed.
    ///
    /// A file that is too big for the editor to keep up with is opened
    /// read-only: it can be read and searched in, but not changed.
    pub(crate) fn the_front_file_is_read_only(&self) -> bool {
        self.panes[front_tab(&self.groups)].read_only
    }

    /// Refuses a change to a file that is read-only, and says why.
    ///
    /// Returns whether the change was refused.
    pub(crate) fn refuse_the_change_to_a_read_only_file(&mut self) -> bool {
        if !self.the_front_file_is_read_only() {
            return false;
        }
        self.status = Some("这个文件太大，只能看，不能改".to_owned());
        true
    }

    /// Asks about the next file that has changes in it.
    ///
    /// It is asked while the window is closing: the window goes when every
    /// file has been dealt with, and it stays when there is nothing left to
    /// deal with.
    pub(crate) fn ask_about_the_next_dirty_file(&mut self) {
        self.sync_dirty_flags();
        if let Some(tab) = self.the_first_dirty_tab() {
            self.panels_state.prompt = Some(Prompt::CloseDirty { tab });
            return;
        }
        // Every file has been dealt with: the window may go.
        self.tabs_state.close_the_window_is_wanted = true;
    }

    /// Asks the user whether a tab with unsaved changes may be closed.
    ///
    /// A tab without unsaved changes is closed right away; one with them is
    /// a question for the user, because throwing their work away is not the
    /// editor's decision to make.
    pub(crate) fn request_close(&mut self, index: usize) {
        self.sync_dirty_flags();
        let Some(tab) = self.tabs_state.tabs.tabs().get(index) else {
            return;
        };
        match close_decision(tab) {
            CloseDecision::Close => self.close_tab(index),
            CloseDecision::Ask => {
                self.panels_state.prompt = Some(Prompt::CloseDirty { tab: tab.id });
            }
        }
    }

    /// Looks at the files that are open and notices the ones that changed.
    ///
    /// The change is not applied: the user is asked what to do with it. A
    /// file that is overwritten without asking is a file somebody's work is
    /// lost in.
    pub(crate) fn poll_disk(&mut self) -> bool {
        let tree_changed = self.poll_explorer_tree();
        let changes = self.detector.poll();
        if changes.is_empty() {
            return tree_changed;
        }
        for change in changes {
            let (path, removed) = match change {
                ExternalChange::Modified { path } => (path, false),
                ExternalChange::Removed { path } => (path, true),
            };
            let Some(index) = self
                .panes
                .iter()
                .position(|pane| pane.document.as_ref().is_some_and(|d| d.path() == path))
            else {
                continue;
            };
            let tab = self.panes[index].tab;
            self.panels_state.prompt = Some(Prompt::ChangedOnDisk { tab, removed });
        }
        true
    }

    /// Asks for a folder by hand, when the dialog of the system is not there.
    pub(crate) fn ask_for_a_folder_by_hand(&mut self) {
        self.take_over_the_keyboard();
        self.panels_state.add_folder_box = Some(RenameBox::message("打开文件夹"));
        self.status = Some("输入文件夹路径，按 Enter 打开".to_owned());
    }

    /// Asks which folder of the workspace is taken out.
    ///
    /// A workspace may name several folders, so "take one out" cannot be
    /// answered by a name that is already known: the roots are listed and one
    /// of them is picked.
    pub(crate) fn open_the_remove_root_box(&mut self) {
        let Some(workspace) = self.session_state.open_workspace.as_ref() else {
            self.status = Some("还没有工作区，先打开一个工作区文件".to_owned());
            return;
        };
        if workspace.roots.is_empty() {
            self.status = Some("这个工作区里没有文件夹可以拿掉".to_owned());
            return;
        }
        let roots = workspace
            .roots
            .iter()
            .map(|root| RootItem {
                name: root.name.clone(),
                path: root.path.clone(),
            })
            .collect();
        self.take_over_the_keyboard();
        self.panels_state.remove_root_box = Some(RootBox::new(roots));
        self.status = Some("挑一个要拿掉的文件夹，回车确认，Esc 取消".to_owned());
    }

    /// 把最近打开过的文件摆出来，让人挑一个。
    ///
    /// VS Code 的 File 菜单里有这一条：刚关掉的那个文件常常是要再打开的，
    /// 翻最近的那一份比翻整个磁盘快。名单按打开的先后排，最新的在最上面。
    pub(crate) fn open_the_recent_files_box(&mut self) {
        let files = self.session_state.recent.the_files();
        if files.is_empty() {
            self.status = Some("还没有打开过文件".to_owned());
            return;
        }
        let items = files
            .into_iter()
            .map(|path| ListItem {
                title: path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.to_string_lossy().to_string()),
                subtitle: path.to_string_lossy().to_string(),
                payload: ListPayload::File(path),
            })
            .collect();
        self.take_over_the_keyboard();
        self.panels_state.list_box = Some(ListBox::new("打开最近", items));
        self.status = Some("挑一个文件，回车打开，Esc 取消".to_owned());
    }

    /// 把各种编码摆出来，让人挑一种来重新打开这个文件。
    ///
    /// 文件是 GBK 写的，却被当成 UTF-8 打开时，看见的都是乱码。这时候要的
    /// 是「用另一种编码重新打开」，而不是去改设置里那个对所有文件都管用的
    /// 编码：这一次的读法只是这一个文件的。
    pub(crate) fn open_the_encoding_box(&mut self) {
        let tab = front_tab(&self.groups);
        if self.panes[tab].document.is_none() {
            self.status = Some("这个标签页里没有文件".to_owned());
            return;
        }
        let items = Encoding::the_choices()
            .into_iter()
            .map(|(label, description)| ListItem {
                title: label.to_owned(),
                subtitle: description.to_owned(),
                payload: ListPayload::Encoding(label.to_owned()),
            })
            .collect();
        self.take_over_the_keyboard();
        self.panels_state.list_box = Some(ListBox::new("用别的编码重新打开", items));
        self.status = Some("挑一种编码，回车重新打开这个文件".to_owned());
    }

    /// 给名单一个键。
    ///
    /// 名单开着的时候它拿走每一个键：打进文档的东西不是名单里的东西。上下
    /// 的箭头在名单上走，回车办那件事，Esc 把名单收了。
    pub(crate) fn handle_list_box_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        let Some(mut list) = self.panels_state.list_box.take() else {
            return false;
        };
        // Whether the list stays open.
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("算了".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::ArrowDown) => list.select_next(),
            Key::Named(NamedKey::ArrowUp) => list.select_previous(),
            Key::Named(NamedKey::Enter) => {
                keep = false;
                match list.selected_item().map(|item| item.payload.clone()) {
                    Some(ListPayload::File(path)) => {
                        self.open_file(&path);
                        self.status = Some(format!("已打开 {}", path.display()));
                    }
                    Some(ListPayload::Encoding(label)) => self.reopen_the_file_with(&label),
                    None => self.status = Some("名单里没有东西".to_owned()),
                }
            }
            _ => {}
        }
        if keep {
            self.panels_state.list_box = Some(list);
        }
        true
    }

    /// 用另一种编码把这个文件重新打开。
    ///
    /// 文件本身没有变，变的是读它的方式：先按新的编码把它读一遍，再把读出来
    /// 的文字放回标签页里。设置里那个对所有文件都管用的编码不动——这一次的
    /// 读法是这一个文件的。
    pub(crate) fn reopen_the_file_with(&mut self, label: &str) {
        let Some(encoding) = Encoding::of_label(label) else {
            self.status = Some(format!("不认识的编码：{label}"));
            return;
        };
        let tab = front_tab(&self.groups);
        let Some(path) = self.panes[tab]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            self.status = Some("这个标签页里没有文件".to_owned());
            return;
        };
        let opened = match self.workspace.open_with(&path, encoding) {
            Ok(document) => document,
            Err(error) => {
                self.status = Some(format!("打不开 {}：{error}", path.display()));
                return;
            }
        };
        let text = opened.saved_text().to_owned();
        let pane = &mut self.panes[tab];
        pane.editor.load_text(text);
        pane.document = Some(opened);
        self.status = Some(format!(
            "用 {} 重新打开了 {}",
            encoding.name(),
            path.display()
        ));
    }

    /// Gives a key to the boxes that change the folders of the workspace.
    ///
    /// While one of them is open it takes every key: a path that is typed
    /// into the document is not a path, and a folder that is picked out of the
    /// document is not a folder of the workspace.
    pub(crate) fn handle_workspace_box_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        if self.panels_state.add_folder_box.is_some() {
            return self.handle_add_folder_box_key(key, text);
        }
        if self.panels_state.remove_root_box.is_some() {
            return self.handle_remove_root_box_key(key);
        }
        false
    }

    /// Gives a key to the box that asks for the path of a folder.
    pub(crate) fn handle_add_folder_box_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut box_) = self.panels_state.add_folder_box.take() else {
            return false;
        };
        // Whether the box stays open.
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("已取消文件夹操作".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::Enter) => {
                let path = box_.text().trim().to_owned();
                if path.is_empty() {
                    self.status = Some("要写文件夹的路径".to_owned());
                } else {
                    keep = !if self.session_state.open_workspace.is_some() {
                        self.add_a_folder_to_the_workspace(&path)
                    } else {
                        self.open_project_folder(Path::new(&path))
                    };
                }
            }
            _ => {
                box_.handle_key(key, text, self.modifiers.control_key());
            }
        }
        if keep {
            self.panels_state.add_folder_box = Some(box_);
        }
        true
    }

    /// Gives a key to the box that asks which folder is taken out.
    pub(crate) fn handle_remove_root_box_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        let Some(mut box_) = self.panels_state.remove_root_box.take() else {
            return false;
        };
        // Whether the box stays open.
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("算了，没有拿掉文件夹".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::ArrowDown) => box_.select_next(),
            Key::Named(NamedKey::ArrowUp) => box_.select_previous(),
            Key::Named(NamedKey::Enter) => {
                keep = false;
                match box_.selected_root() {
                    Some(root) => {
                        let path = root.path.clone();
                        self.remove_a_folder_from_the_workspace(&path);
                    }
                    None => self.status = Some("没有文件夹可以拿掉".to_owned()),
                }
            }
            _ => {}
        }
        if keep {
            self.panels_state.remove_root_box = Some(box_);
        }
        true
    }

    /// Handles the keys of the question the window is asking.
    ///
    /// While the window is asking, it takes every key: a question that can be
    /// answered by typing into the document is not a question.
    pub(crate) fn handle_prompt_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        let Some(prompt) = self.panels_state.prompt else {
            return false;
        };
        let letter = match key {
            Key::Character(character) => character
                .as_ref()
                .chars()
                .next()
                .map(|letter| letter.to_ascii_lowercase()),
            _ => None,
        };
        match (prompt, letter) {
            (Prompt::CloseDirty { tab }, Some('s')) => {
                self.panels_state.prompt = None;
                self.save_tab(tab);
                if self
                    .tabs_state
                    .tabs
                    .index_of(tab)
                    .is_some_and(|index| !self.panes[index].is_dirty())
                {
                    self.close_tab_by_id(tab);
                    if self.tabs_state.closing_the_window {
                        // The window is waiting for the rest of the files.
                        self.ask_about_the_next_dirty_file();
                    } else if self.tabs_state.closing_all_tabs {
                        self.close_tabs_in_bulk(false);
                    }
                } else {
                    self.tabs_state.closing_all_tabs = false;
                    // The file could not be saved: the window stays, and the
                    // work of the person stays with it.
                    self.tabs_state.closing_the_window = false;
                }
            }
            (Prompt::CloseDirty { tab }, Some('d')) => {
                self.panels_state.prompt = None;
                self.close_tab_by_id(tab);
                if self.tabs_state.closing_the_window {
                    self.ask_about_the_next_dirty_file();
                } else if self.tabs_state.closing_all_tabs {
                    self.close_tabs_in_bulk(false);
                }
            }
            (Prompt::ChangedOnDisk { tab, removed }, Some('r')) => {
                self.panels_state.prompt = None;
                if removed {
                    self.close_tab_by_id(tab);
                } else {
                    self.reload_tab(tab);
                }
            }
            (Prompt::ChangedOnDisk { tab, .. }, Some('s')) => {
                self.panels_state.prompt = None;
                self.save_over_tab(tab);
            }
            (Prompt::ChangedOnDisk { tab, .. }, Some('c')) => {
                self.panels_state.prompt = None;
                self.compare_the_file_on_disk(tab);
            }
            (Prompt::ChangedOnDisk { tab, .. }, Some('a')) => {
                self.panels_state.prompt = None;
                self.open_the_save_as_box(tab);
            }
            // Anything else leaves the question without an answer, which is
            // the same as saying "not now".
            _ => {
                self.panels_state.prompt = None;
                self.tabs_state.closing_all_tabs = false;
                // The window stays: the question was not answered.
                self.tabs_state.closing_the_window = false;
            }
        }
        true
    }

    /// Puts the file on disk next to the text of the editor.
    ///
    /// The file was changed on disk while it was open: the two versions are
    /// put next to each other, so that the person can see what happened
    /// before deciding what to do.
    pub(crate) fn compare_the_file_on_disk(&mut self, tab: TabId) {
        let Some(index) = self.tabs_state.tabs.index_of(tab) else {
            return;
        };
        let Some(path) = self.panes[index]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            self.status = Some("这个标签还没有文件".to_owned());
            return;
        };
        // The file is read again, so that the comparison is with the file
        // as it is on disk now.
        let disk = match self.workspace.open(&path) {
            Ok(document) => document.saved_text().to_owned(),
            Err(error) => {
                self.status = Some(format!("没法比较：{error}"));
                return;
            }
        };
        let buffer = self.panes[index].editor.text();
        let rows = compare::the_differences(&disk, &buffer);
        let changed = compare::how_many_changed(&rows);
        self.panels_state.compare = Some(Compare {
            path: path.display().to_string(),
            rows,
        });
        self.status = Some(format!(
            "磁盘上的文件和编辑器里的差 {changed} 处：Esc 关掉比较"
        ));
    }

    /// Asks for the path of the file to write the buffer to.
    ///
    /// The box starts with the path the file has now, so that the name of
    /// the file is the first thing the person changes.
    pub(crate) fn open_the_save_as_box(&mut self, tab: TabId) {
        let Some(index) = self.tabs_state.tabs.index_of(tab) else {
            return;
        };
        if self.panes[index].read_only && self.panes[index].document.is_none() {
            self.status = Some(
                self.settings_state
                    .translator
                    .t("git.remote.read_only")
                    .to_owned(),
            );
            return;
        }
        let path = self.panes[index]
            .document
            .as_ref()
            .map(|document| document.path().display().to_string())
            .unwrap_or_default();
        let mut box_ = RenameBox::message("另存为：写到哪个文件");
        box_.set_text(&path);
        self.panels_state.save_as_box = Some(box_);
    }

    /// Writes the buffer of a tab to another file.
    ///
    /// The tab keeps its place in the strip and points at the new file: the
    /// person is still working on the same text.
    pub(crate) fn save_as_tab(&mut self, index: usize, path: &Path) -> bool {
        let Some(tab) = self.tabs_state.tabs.tabs().get(index).map(|tab| tab.id) else {
            return false;
        };
        let text = self.panes[index].editor.text();
        // A buffer that has no file yet gets one that is not on the disk.
        let mut document = match self.panes[index].document.take() {
            Some(document) => document,
            None => self.workspace.a_new_document(path),
        };
        // The new file is written with the ending the person asked for; a
        // file that mixes two endings keeps them, the way a save does.
        if !document.mixed_endings() {
            document.set_line_ending(self.settings_state.eol.line_ending(document.line_ending()));
        }
        match self.workspace.save_as(&mut document, path, &text) {
            Ok(()) => {
                self.panes[index].document = Some(document);
                // The file is watched from its new state.
                if let Some(document) = self.panes[index].document.as_ref() {
                    self.detector.watch(document.path(), document.fingerprint());
                }
                // The tab points at the file that was written.
                self.tabs_state.tabs.set_the_file_of(
                    tab,
                    path.to_path_buf(),
                    shell::title_of(path),
                );
                self.refresh_crumbs_of(index);
                self.sync_dirty_flags();
                self.status = Some(format!("已另存为 {}", path.display()));
                true
            }
            Err(error) => {
                self.panes[index].document = Some(document);
                self.status = Some(format!("另存为失败：{error}"));
                false
            }
        }
    }

    /// Gives a key to the box that asks for the path to write to.
    pub(crate) fn handle_save_as_box_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut box_) = self.panels_state.save_as_box.take() else {
            return false;
        };
        // Whether the box stays open.
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("算了，没有另存".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::Enter) => {
                let path = box_.text().trim().to_owned();
                if path.is_empty() {
                    self.status = Some("要写文件的路径".to_owned());
                } else {
                    let index = front_tab(&self.groups);
                    keep = !self.save_as_tab(index, Path::new(&path));
                }
            }
            _ => {
                box_.handle_key(key, text, self.modifiers.control_key());
            }
        }
        if keep {
            self.panels_state.save_as_box = Some(box_);
        }
        true
    }

    /// Picks the next piece of context in or out.
    ///
    /// The context list is short and the user is looking at the panel, so
    /// one key that walks through the list is enough to choose what goes
    /// with the prompt.
    pub(crate) fn cycle_agent_context(&mut self) -> bool {
        let Some(session) = self.agent_state.agent.as_ref() else {
            return false;
        };
        let count = session.panel().context.len();
        if count == 0 {
            return false;
        }
        let next = (self.panels_state.selected_context + 1) % count;
        self.panels_state.selected_context = next;
        self.toggle_agent_context(next);
        true
    }

    /// Decides about the block that is picked.
    pub(crate) fn decide_selected_hunk(&mut self, decision: HunkDecision) -> bool {
        self.decide_hunk(self.panels_state.selected_hunk, decision)
    }

    /// Settles one conflict: the buffer's version or the agent's.
    ///
    /// The last conflict settles the whole thing: the merged text is
    /// written into the buffer as one transaction.
    pub(crate) fn settle_conflict(&mut self, choice: mobius_diff::Choice) -> bool {
        let Some(pending) = self.panels_state.conflicts.as_mut() else {
            return false;
        };
        let index = pending.selected;
        if index >= pending.merge.conflicts.len() {
            return false;
        }
        pending.choices.push(choice);
        pending.selected += 1;

        let settled = pending.selected >= pending.merge.conflicts.len();
        let path = pending.path.clone();
        if !settled {
            return true;
        }

        let text = diff_review::merged_text(&pending.merge, &pending.choices);
        let conflicts = self.panels_state.conflicts.take();
        let _ = conflicts;

        let pane = &mut self.panes[front_tab(&self.groups)];
        let length = pane.editor.buffer().len();
        let range = TextOffset(0)..length;
        if pane.editor.replace_ranges(vec![range], &text).is_err() {
            return true;
        }
        // The tab now says that it has changes that are not on disk.
        self.sync_dirty_flags();

        let message = format!("冲突已合并，写入 {path}");
        let session = self
            .agent_state
            .agent
            .as_mut()
            .expect("the session is there");
        session.panel_mut().record_applied(message.clone());
        self.status = Some(message);
        true
    }

    pub(crate) fn bottom_panel_height(&self) -> f32 {
        match self.visible_bottom_tab() {
            Some(BottomTab::DebugConsole) => console::HEIGHT + bottom_panel::HEADER,
            Some(_) => TASK_PANEL_HEIGHT + bottom_panel::HEADER,
            None => 0.0,
        }
    }

    /// Gives a key to the box that asks for the new name.
    ///
    /// While the box is open it takes every key: a name that is typed into
    /// the document is not a name.
    ///
    /// Returns `true` when the key belonged to the box.
    pub(crate) fn handle_rename_box_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut rename) = self.panels_state.rename_box.take() else {
            return false;
        };

        let mut handled = true;
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("取消了重命名".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::Enter) => {
                keep = false;
                self.request_rename(&rename);
            }
            Key::Named(NamedKey::Backspace) => rename.backspace(),
            Key::Named(NamedKey::Delete) => rename.delete(),
            Key::Named(NamedKey::ArrowLeft) => rename.left(),
            Key::Named(NamedKey::ArrowRight) => rename.right(),
            Key::Named(NamedKey::Home) => rename.home(),
            Key::Named(NamedKey::End) => rename.end(),
            _ => {
                // The keys that change the text are the box's own.
                handled = rename.handle_key(key, text, self.modifiers.control_key());
            }
        }
        if keep {
            self.panels_state.rename_box = Some(rename);
        }
        handled
    }

    /// Reads the panel again, with the file and the piece that were picked.
    pub(crate) fn put_the_panel_back(
        &mut self,
        panel: &mut GitPanel,
        root: &Path,
        view: GitView,
        file: usize,
        picked: usize,
    ) {
        match self.load_the_git_panel(root, view, file) {
            Ok(mut fresh) => {
                fresh.hunk_selected = picked.min(fresh.hunks.len().saturating_sub(1));
                *panel = fresh;
            }
            Err(error) => self.status = Some(format!("改动读不了：{error}")),
        }
    }

    /// Reads the panel again and puts it back.
    ///
    /// The file that is picked stays picked: the person is in the middle of
    /// something and should not lose their place.
    pub(crate) fn read_the_panel_again(
        &mut self,
        panel: &mut GitPanel,
        root: &Path,
        view: GitView,
        file: usize,
    ) {
        if let Ok(fresh) = self.load_the_git_panel(root, view, file) {
            *panel = fresh;
        }
    }

    /// Opens the panel that lists the commands.
    ///
    /// The panel is the one the person writes a few letters into to find a
    /// command. It is opened by Ctrl+Shift+P and by the command of its own
    /// in the panel, the way VS Code opens its own.
    pub(crate) fn open_palette(&mut self) {
        // Only one panel at a time: the box that asks for a new name and the
        // box that asks for a command give up their place.
        let was_open = self.search_state.palette.is_some();
        self.panels_state.rename_box = None;
        self.panels_state.command_box = None;
        if !was_open {
            self.focus_control(ui_runtime::focus_id::COMMAND_PALETTE_INPUT);
        }
        self.take_the_keyboard_from_the_terminal();
        let context = self.command_context();
        let keys = self.command_context_keys(&context);
        let palette = CommandPalette::open(
            &self.commands,
            &context,
            &keys,
            &self.settings_state.translator,
            &self.session_state.recent.the_commands(),
        );
        self.status = Some(if palette.is_empty() {
            "这个编辑器还没有命令".to_owned()
        } else {
            "写几个字找命令，上下键挑，回车就跑，Esc 取消".to_owned()
        });
        self.search_state.palette = Some(palette);
    }
}
