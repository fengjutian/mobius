pub(crate) mod picker_layout {
    use mobius_render::Rect;
    use mobius_ui::picker::PickerLayout;

    pub(crate) use mobius_ui::picker::{
        HEADER_HEIGHT, ITEM_HEIGHT, MAX_VISIBLE_ROWS as VISIBLE, PADDING,
    };

    pub(crate) fn layout(viewport: Rect, preferred_width: f32, rows: usize) -> PickerLayout {
        PickerLayout::new(
            [
                viewport.origin.x,
                viewport.origin.y,
                viewport.size.width,
                viewport.size.height,
            ],
            preferred_width,
            rows,
        )
    }
}

pub(crate) mod floating_box {
    //! The box of a picker that floats over the window.
    //!
    //! The box is drawn in the overlay layer, so it is over the text of the
    //! editor and not under it: the editor stays visible behind the box, the
    //! way it stays visible behind the box of the quick open in VS Code.

    use mobius_render::{Color, FrameScene, Rect};

    use crate::theme::Palette;

    /// Draws the box of a picker that floats over the window.
    ///
    /// `focus_line` is the height of the line of colour on the top of the
    /// box: it says that the box has the focus.
    pub(crate) fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        panel: Rect,
        background: Color,
        focus_line: f32,
        theme: &Palette,
    ) {
        scene.push_overlay_quad(panel, background, viewport);
        // A line around the box: the box is over the text of the editor,
        // and its edge is what says where it ends.
        let border = theme.window.widget_border;
        scene.push_overlay_quad(
            Rect::new(panel.origin.x, panel.origin.y, panel.size.width, 1.0),
            border,
            viewport,
        );
        scene.push_overlay_quad(
            Rect::new(panel.origin.x, panel.max_y() - 1.0, panel.size.width, 1.0),
            border,
            viewport,
        );
        scene.push_overlay_quad(
            Rect::new(panel.origin.x, panel.origin.y, 1.0, panel.size.height),
            border,
            viewport,
        );
        scene.push_overlay_quad(
            Rect::new(panel.max_x() - 1.0, panel.origin.y, 1.0, panel.size.height),
            border,
            viewport,
        );
        // The line on the top of the box: it says that the box has the focus.
        // A box without a line of its own says nothing about the focus.
        if focus_line > 0.0 {
            scene.push_overlay_quad(
                Rect::new(panel.origin.x, panel.origin.y, panel.size.width, focus_line),
                theme.window.focus_border,
                viewport,
            );
        }
    }
}

pub(crate) mod folder_picker {
    //! The dialog that asks for a folder.
    //!
    //! The dialog of Windows waits for the person to pick a folder, and it
    //! waits on the thread that opened it. When that thread is the thread of
    //! the window, the window stops answering while the dialog waits: Windows
    //! says the window does not answer, and the menu that opened the dialog
    //! stays on the screen.
    //!
    //! So the dialog runs on a thread of its own. The window keeps drawing
    //! while the person looks for a folder, and it hears about the answer the
    //! next time it wakes up.
    //!
    //! This is the way the open source editors do it: VS Code asks Electron
    //! for the dialog of the system, and `rfd` asks the shell of Windows for
    //! `IFileOpenDialog` from a thread of its own.

    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, TryRecvError, channel};

    /// What the dialog answered.
    pub enum Answer {
        /// The person picked a folder.
        Picked(PathBuf),
        /// The person closed the dialog without picking a folder.
        Cancelled,
        /// The dialog could not be opened.
        Failed(String),
    }

    /// A dialog that is waiting for an answer.
    pub struct Pending {
        answers: Receiver<Answer>,
    }

    impl Pending {
        /// Opens the dialog on a thread of its own.
        ///
        /// `parent` is the handle of the window the dialog belongs to, as
        /// Windows knows it. The dialog then stays above that window, and it is
        /// closed together with it.
        pub fn start(parent: Option<isize>, wake: Option<Arc<dyn Fn() + Send + Sync>>) -> Self {
            let answers = start_on_a_thread_of_its_own(move || open_the_dialog_for(parent), wake);
            Self { answers }
        }

        /// Takes the answer, if the dialog has one already.
        ///
        /// The answer comes when the person has closed the dialog, so most of
        /// the time there is nothing here yet.
        pub fn poll(&self) -> Option<Answer> {
            match self.answers.try_recv() {
                Ok(answer) => Some(answer),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(Answer::Failed("文件夹选择器没有回答".to_owned()))
                }
            }
        }
    }

    /// Runs the work on a thread of its own and hands back the channel it
    /// answers on.
    ///
    /// The work takes its time - the person looks for a folder for as long as
    /// they want - and the window must not wait for it.
    fn start_on_a_thread_of_its_own<T: Send + 'static>(
        work: impl FnOnce() -> T + Send + 'static,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Receiver<T> {
        let (sender, answers) = channel();
        std::thread::spawn(move || {
            let _ = sender.send(work());
            if let Some(wake) = wake {
                wake();
            }
        });
        answers
    }

    /// Opens the dialog of the system and waits for the answer.
    fn open_the_dialog_for(parent: Option<isize>) -> Answer {
        #[cfg(windows)]
        {
            open_the_dialog(parent)
        }
        #[cfg(not(windows))]
        {
            let _ = parent;
            Answer::Failed("这个系统上还没有文件夹选择器".to_owned())
        }
    }

    /// Opens the dialog of the shell and waits for the answer.
    #[cfg(windows)]
    fn open_the_dialog(parent: Option<isize>) -> Answer {
        use windows::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
        };

        // The shell talks through COM, and COM has to be started on the thread
        // that uses it. The shell shows the dialog on the thread that opens it,
        // so that thread has to be a single-threaded apartment.
        let started =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        if started.is_err() {
            return Answer::Failed(format!("COM 没有启动起来：{}", started.message()));
        }
        let answer = unsafe { ask_the_shell(parent) };
        unsafe { CoUninitialize() };
        answer
    }

    /// Asks the shell of Windows for a folder.
    #[cfg(windows)]
    unsafe fn ask_the_shell(parent: Option<isize>) -> Answer {
        use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
        use windows::Win32::UI::Shell::{
            FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog,
            IFileOpenDialog, SIGDN_FILESYSPATH,
        };
        use windows::core::{HRESULT, IUnknown, PCWSTR};

        let dialog: IFileOpenDialog = match unsafe {
            CoCreateInstance(&FileOpenDialog, None::<&IUnknown>, CLSCTX_INPROC_SERVER)
        } {
            Ok(dialog) => dialog,
            Err(error) => return Answer::Failed(format!("文件夹选择器没有打开：{error}")),
        };
        if let Err(error) =
            unsafe { dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST) }
        {
            return Answer::Failed(format!("文件夹选择器不能用：{error}"));
        }
        let mut title: Vec<u16> = "打开文件夹".encode_utf16().collect();
        title.push(0);
        let _ = unsafe { dialog.SetTitle(PCWSTR(title.as_ptr())) };
        // The dialog belongs to the window of the editor: it stays above that
        // window, and it is closed together with it.
        let owner = match parent {
            Some(hwnd) => HWND(hwnd as *mut std::ffi::c_void),
            None => HWND::default(),
        };
        if let Err(error) = unsafe { dialog.Show(owner) } {
            // The person closed the dialog without picking anything: that is not
            // a failure of the dialog.
            if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                return Answer::Cancelled;
            }
            return Answer::Failed(format!("文件夹选择器没有回答：{error}"));
        }
        let item = match unsafe { dialog.GetResult() } {
            Ok(item) => item,
            Err(error) => return Answer::Failed(format!("文件夹选择器没有给出结果：{error}")),
        };
        let name = match unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) } {
            Ok(name) => name,
            Err(error) => return Answer::Failed(format!("文件夹的名字读不出来：{error}")),
        };
        let text = unsafe { wide_text(name.0) };
        unsafe { CoTaskMemFree(Some(name.0.cast())) };
        match text {
            Some(text) if !text.is_empty() => Answer::Picked(PathBuf::from(text)),
            _ => Answer::Cancelled,
        }
    }

    /// Reads a string of the shell, which is a wide string with a null at the end.
    #[cfg(windows)]
    unsafe fn wide_text(pointer: *mut u16) -> Option<String> {
        if pointer.is_null() {
            return None;
        }
        let mut length = 0usize;
        while unsafe { *pointer.add(length) } != 0 {
            length += 1;
        }
        let text = unsafe { std::slice::from_raw_parts(pointer, length) };
        Some(String::from_utf16_lossy(text))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The window must not wait for the dialog.
        ///
        /// The person may look for a folder for a long time. When the window
        /// waited for the answer on its own thread, the window would stop
        /// answering and Windows would say that it does not answer.
        #[test]
        fn the_work_runs_on_a_thread_of_its_own() {
            let started = std::time::Instant::now();
            let answers = start_on_a_thread_of_its_own(
                || {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    Answer::Cancelled
                },
                None,
            );
            assert!(
                started.elapsed() < std::time::Duration::from_millis(200),
                "the work did not hold the one that started it"
            );
            assert!(
                answers.try_recv().is_err(),
                "the answer is not there while the work is still going"
            );
        }

        #[test]
        fn the_answer_wakes_the_owner_after_it_is_queued() {
            let (sender, receiver) = std::sync::mpsc::channel();
            let answers = start_on_a_thread_of_its_own(
                || Answer::Cancelled,
                Some(Arc::new(move || {
                    let _ = sender.send(());
                })),
            );

            receiver
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("the owner is woken");
            assert!(
                matches!(answers.try_recv(), Ok(Answer::Cancelled)),
                "the answer was queued before the wake"
            );
        }

        /// The shell of Windows has to be able to make the dialog, and the
        /// dialog has to ask for a folder and not for a file.
        ///
        /// The dialog is never shown here: showing it would wait for a person
        /// that is not there. The test only asks the shell for one and reads
        /// back what it was told to do.
        #[cfg(windows)]
        #[test]
        fn the_shell_makes_a_dialog_that_picks_folders() {
            use windows::Win32::System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
                CoCreateInstance, CoInitializeEx, CoUninitialize,
            };
            use windows::Win32::UI::Shell::{
                FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog,
                IFileOpenDialog,
            };
            use windows::core::IUnknown;

            unsafe {
                let started =
                    CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
                assert!(started.is_ok(), "COM starts: {started:?}");
                // The dialog has to be gone before COM is shut down: a COM
                // object that is let go after that points at nothing.
                {
                    let dialog: IFileOpenDialog =
                        CoCreateInstance(&FileOpenDialog, None::<&IUnknown>, CLSCTX_INPROC_SERVER)
                            .expect("the shell makes the dialog");
                    dialog
                        .SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
                        .expect("the dialog takes the options");
                    let options = dialog.GetOptions().expect("the dialog says its options");
                    assert!(
                        options.contains(FOS_PICKFOLDERS),
                        "the dialog asks for folders"
                    );
                }
                CoUninitialize();
            }
        }
    }
}

pub(crate) mod list_box {
    //! 浮在正文上的一份名单。
    //!
    //! 有些事要人挑一个：最近打开过的文件、重新打开时用的编码。挑的是哪一样
    //! 是上层的事，这个盒子只管把名单摆出来，让人用键盘挑一项。
    //!
    //! 盒子自己不做任何事：它给出被挑中的那一项，上层拿着那一项去办。

    use std::path::PathBuf;

    /// 名单里的一项背后是的东西。
    ///
    /// 名单上写的是给人看的说法，这里面才是那件事本身：上层拿着它去打开文件，
    /// 或者去改这个文件被读成什么样子。
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Payload {
        /// 一个文件。
        File(PathBuf),
        /// 一种编码，写给设置用的名字。
        Encoding(String),
    }

    /// 名单里的一项。
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ListItem {
        /// 摆在前面的大字：文件的名字，编码的名字。
        pub title: String,
        /// 摆在大字下面的小字：文件在哪里，编码是什么。
        pub subtitle: String,
        /// 这一项背后是的东西。
        pub payload: Payload,
    }

    /// 浮在正文上的名单。
    #[derive(Clone, Debug)]
    pub struct ListBox {
        /// 名单问的是什么。
        title: String,
        /// 名单上的东西，从上到下就是摆出来的顺序。
        items: Vec<ListItem>,
        /// 挑的是第几项。
        selected: usize,
    }

    impl ListBox {
        /// Opens the list with those things in it.
        pub fn new(title: &str, items: Vec<ListItem>) -> Self {
            ListBox {
                title: title.to_owned(),
                items,
                selected: 0,
            }
        }

        /// 名单问的是什么。
        pub fn title(&self) -> &str {
            &self.title
        }

        /// 名单上的东西。
        pub fn items(&self) -> &[ListItem] {
            &self.items
        }

        /// 挑的是第几项。
        pub fn selected(&self) -> usize {
            self.selected
        }

        /// 被挑中的那一项。
        pub fn selected_item(&self) -> Option<&ListItem> {
            self.items.get(self.selected)
        }

        /// 挑下一项。
        ///
        /// 最后一项就是到底了：后面没有东西了，指着它走只是白走。
        pub fn select_next(&mut self) {
            if self.selected + 1 < self.items.len() {
                self.selected += 1;
            }
        }

        /// 挑上一项。
        ///
        /// 第一项就是开头了：前面没有东西了。
        pub fn select_previous(&mut self) {
            if self.selected > 0 {
                self.selected -= 1;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// 一份有两项的名单。
        fn a_list() -> ListBox {
            ListBox::new(
                "打开最近",
                vec![
                    ListItem {
                        title: "main.rs".to_owned(),
                        subtitle: "D:/work/editor/src/main.rs".to_owned(),
                        payload: Payload::File(PathBuf::from("D:/work/editor/src/main.rs")),
                    },
                    ListItem {
                        title: "lib.rs".to_owned(),
                        subtitle: "D:/work/editor/src/lib.rs".to_owned(),
                        payload: Payload::File(PathBuf::from("D:/work/editor/src/lib.rs")),
                    },
                ],
            )
        }

        #[test]
        fn a_new_list_picks_the_first_thing() {
            let list = a_list();
            assert_eq!(list.selected(), 0);
            assert_eq!(
                list.selected_item().map(|item| item.title.as_str()),
                Some("main.rs")
            );
            assert_eq!(list.title(), "打开最近");
        }

        #[test]
        fn the_arrows_walk_the_list() {
            let mut list = a_list();
            list.select_next();
            assert_eq!(
                list.selected_item().map(|item| item.title.as_str()),
                Some("lib.rs")
            );
            list.select_previous();
            assert_eq!(
                list.selected_item().map(|item| item.title.as_str()),
                Some("main.rs")
            );
        }

        #[test]
        fn the_end_of_the_list_is_the_end() {
            let mut list = a_list();
            list.select_next();
            list.select_next();
            assert_eq!(list.selected(), 1, "there is nothing after the last thing");
            list.select_previous();
            list.select_previous();
            assert_eq!(
                list.selected(),
                0,
                "there is nothing before the first thing"
            );
        }

        #[test]
        fn a_list_with_nothing_in_it_picks_nothing() {
            let list = ListBox::new("空的", Vec::new());
            assert!(list.selected_item().is_none());
            assert!(list.items().is_empty());
        }
    }
}

pub(crate) mod workspace_box {
    //! The box that asks which folder of a workspace goes.
    //!
    //! A workspace names several folders, and "take one of them out" cannot be
    //! answered by a name that is already known: the box lists the folders of
    //! the workspace and lets the person pick one.
    //!
    //! The box is a thing of its own: it has no window in it, and it does not
    //! know what happens to the folder that is picked.

    use std::path::PathBuf;

    /// One folder of a workspace, as the box shows it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct RootItem {
        /// The name the folder is shown with.
        pub name: String,
        /// Where the folder is on disk.
        pub path: PathBuf,
    }

    /// The box that asks which folder of the workspace is taken out.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct RootBox {
        /// The folders of the workspace, in the order the workspace has them.
        roots: Vec<RootItem>,
        /// Which one is picked, counted from the first one.
        selected: usize,
    }

    impl RootBox {
        /// Opens the box with the folders of a workspace.
        pub fn new(roots: Vec<RootItem>) -> Self {
            RootBox { roots, selected: 0 }
        }

        /// The folders the box shows.
        pub fn roots(&self) -> &[RootItem] {
            &self.roots
        }

        /// Which one is picked, counted from the first one.
        pub fn selected(&self) -> usize {
            self.selected
        }

        /// The one that is picked.
        pub fn selected_root(&self) -> Option<&RootItem> {
            self.roots.get(self.selected)
        }

        /// Picks the one after this one.
        ///
        /// The last one is the end of the list: there is nothing after it.
        pub fn select_next(&mut self) {
            if self.selected + 1 < self.roots.len() {
                self.selected += 1;
            }
        }

        /// Picks the one before this one.
        ///
        /// The first one is the beginning of the list: there is nothing before
        /// it.
        pub fn select_previous(&mut self) {
            if self.selected > 0 {
                self.selected -= 1;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A box with two folders in it.
        fn a_box() -> RootBox {
            RootBox::new(vec![
                RootItem {
                    name: "editor".to_owned(),
                    path: PathBuf::from("C:/work/editor"),
                },
                RootItem {
                    name: "console".to_owned(),
                    path: PathBuf::from("C:/work/console"),
                },
            ])
        }

        #[test]
        fn a_new_box_picks_the_first_folder() {
            let box_ = a_box();
            assert_eq!(box_.selected(), 0);
            assert_eq!(
                box_.selected_root().map(|root| root.name.as_str()),
                Some("editor")
            );
        }

        #[test]
        fn the_folder_after_the_one_that_is_picked_is_picked() {
            let mut box_ = a_box();
            box_.select_next();
            assert_eq!(
                box_.selected_root().map(|root| root.name.as_str()),
                Some("console")
            );
        }

        #[test]
        fn the_folder_before_the_one_that_is_picked_is_picked() {
            let mut box_ = a_box();
            box_.select_next();
            box_.select_previous();
            assert_eq!(
                box_.selected_root().map(|root| root.name.as_str()),
                Some("editor")
            );
        }

        #[test]
        fn the_end_of_the_list_is_the_end() {
            let mut box_ = a_box();
            box_.select_next();
            box_.select_next();
            assert_eq!(box_.selected(), 1, "there is no folder after the last one");
            box_.select_previous();
            box_.select_previous();
            assert_eq!(
                box_.selected(),
                0,
                "there is no folder before the first one"
            );
        }

        #[test]
        fn a_box_with_one_folder_in_it_stays_where_it_is() {
            let mut box_ = RootBox::new(vec![RootItem {
                name: "editor".to_owned(),
                path: PathBuf::from("C:/work/editor"),
            }]);
            box_.select_previous();
            assert_eq!(box_.selected(), 0);
            box_.select_next();
            assert_eq!(box_.selected(), 0);
        }

        #[test]
        fn a_box_with_nothing_in_it_picks_nothing() {
            let box_ = RootBox::new(Vec::new());
            assert!(box_.selected_root().is_none());
            assert!(box_.roots().is_empty());
        }
    }
}
