// The parts of `NativeApplication` that more than one area needs.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// Creates the application, opening `path` when one is given.
    pub fn new(path: Option<PathBuf>) -> Result<Self> {
        Self::build(path, None, None)
    }

    /// Creates the application in development mode.
    ///
    /// In development mode the editor writes what it says about itself into
    /// a file, and the developer panel shows that file, the commands of the
    /// editor and the state of the language server.
    ///
    /// The log belongs to this run: it is emptied when the editor starts.
    pub fn in_development_mode(path: Option<PathBuf>, log: PathBuf) -> Result<Self> {
        Self::build(path, None, Some(log))
    }

    pub fn run(mut self) -> Result<()> {
        // The host is started here: the extensions are known by now, and the
        // host has to be told which ones are on.
        self.start_extension_host();
        let event_loop = EventLoop::new().context("failed to create the native event loop")?;
        event_loop
            .run_app(&mut self)
            .context("native event loop failed")
    }

    /// The editor's buffer.
    pub fn editor(&self) -> &Editor {
        &self.panes[front_tab(&self.groups)].editor
    }

    /// The editor's buffer, for the callers that edit it.
    pub fn editor_mut(&mut self) -> &mut Editor {
        &mut self.panes[front_tab(&self.groups)].editor
    }

    /// Tells the person that the editor fell over the last time it ran.
    ///
    /// The report of the fall is on the machine; the person is told where it
    /// is, because a report nobody knows about is a report that is never
    /// read.
    pub fn tell_about_the_last_crash(&mut self) {
        let Some(path) = crash_report::newest() else {
            return;
        };
        self.status = Some(format!("上一次编辑器崩了，报告在 {}", path.display()));
        self.note(&format!("上一次崩溃的报告：{}", path.display()));
    }

    /// Puts the work that was not saved back into the editor.
    ///
    /// This is what the entry point calls when the editor starts: the
    /// backups of the last run are read, and the text of the files that were
    /// being worked on is put back into the editor. The file on the disk is
    /// not touched — the person decides what to do with the text that came
    /// back, and saving it goes through the same road as every other save.
    ///
    /// Returns how many files were put back.
    pub fn restore_the_hot_exit(&mut self) -> usize {
        if self.settings_state.hot_exit_mode == hot_exit::Mode::Off {
            return 0;
        }
        let Some(folder) = self.settings_state.hot_exit_folder.clone().or_else(hot_exit::folder) else {
            return 0;
        };
        self.settings_state.hot_exit_folder = Some(folder.clone());
        let mut restored = 0;
        let mut changed = 0;
        for backup in hot_exit::read_all(&folder) {
            // A file that is not on the disk any more is not put back: the
            // work was about a file that is gone.
            if !backup.path.is_file() {
                continue;
            }
            // A file that was changed behind the editor's back while the
            // work was in the backup is put back all the same, but the
            // person is told: what comes back is the text of that moment,
            // not the text that is on the disk now.
            if backup.mtime != 0 && hot_exit::mtime_of(&backup.path) != backup.mtime {
                changed += 1;
            }
            if self.index_of_the_file(&backup.path).is_none() && !self.open_file(&backup.path) {
                continue;
            }
            let Some(index) = self.index_of_the_file(&backup.path) else {
                continue;
            };
            let length = self.panes[index].editor.buffer().len();
            if self.panes[index]
                .editor
                .replace_ranges(vec![TextOffset(0)..length], &backup.text)
                .is_err()
            {
                continue;
            }
            restored += 1;
        }
        if restored > 0 {
            self.sync_dirty_flags();
            self.tell_server_about_the_change();
            self.status = Some(if changed > 0 {
                format!("从上次退出恢复了 {restored} 个文件（{changed} 个在磁盘上被改过）")
            } else {
                format!("从上次退出恢复了 {restored} 个文件")
            });
        }
        restored
    }

    /// Asks the language server what could come next at the caret.
    ///
    /// This is what the editor does when it is started with `--complete`, so
    /// that the list of completions can be looked at without a keyboard.
    pub fn open_completion(&mut self) {
        self.request_completion(lsp::CompletionTrigger::Invoked);
    }
}