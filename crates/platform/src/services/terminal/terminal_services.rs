pub(crate) mod terminal {
    //! A shell attached to the operating system's pseudoterminal.

    use std::{
        io::{Read, Write},
        path::Path,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
    };

    use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

    use crate::shell_integration::{Osc633Parser, ShellState};
    use crate::task::{TaskOutput, TaskState};

    type Wake = Arc<dyn Fn() + Send + Sync>;
    type WakeSlot = Arc<Mutex<Option<Wake>>>;

    fn notify(slot: &WakeSlot) {
        let callback = slot.lock().expect("the wake lock is not poisoned").clone();
        if let Some(callback) = callback {
            callback();
        }
    }

    pub struct Terminal {
        master: Option<Box<dyn MasterPty + Send>>,
        child: Option<Box<dyn Child + Send + Sync>>,
        input: Option<Arc<mpsc::SyncSender<Vec<u8>>>>,
        screen: Arc<Mutex<vt100::Parser>>,
        drained: Arc<AtomicBool>,
        exit: Option<TaskState>,
        /// What the shell has said about the commands that ran.
        shell: Arc<Mutex<ShellState>>,
        wake: WakeSlot,
    }

    impl Terminal {
        /// Starts the shell with the environment it inherits.
        ///
        /// The editor starts its own terminal with
        /// [`Terminal::start_with_environment`], which adds the secrets of the
        /// person.
        #[allow(dead_code)]
        pub fn start(
            program: &str,
            args: &[String],
            directory: &Path,
            size: PtySize,
        ) -> anyhow::Result<Self> {
            Self::start_with_environment(program, args, directory, size, &[])
        }

        /// Starts the shell with environment variables of its own.
        ///
        /// The variables are the **extra** ones: the ones the shell already has
        /// are still there. This is how the secrets of the person are given to a
        /// build that runs in the terminal: the value of `github.token` is the
        /// variable `GITHUB_TOKEN`.
        pub fn start_with_environment(
            program: &str,
            args: &[String],
            directory: &Path,
            size: PtySize,
            environment: &[(String, String)],
        ) -> anyhow::Result<Self> {
            let pair = native_pty_system().openpty(size)?;
            let mut reader = pair.master.try_clone_reader()?;
            let mut writer = pair.master.take_writer()?;
            let mut command = CommandBuilder::new(program);
            command.args(args);
            command.cwd(directory);
            command.env("TERM", "xterm");
            for (name, value) in environment {
                command.env(name, value);
            }
            let child = pair.slave.spawn_command(command)?;
            drop(pair.slave);

            let screen = Arc::new(Mutex::new(vt100::Parser::new(size.rows, size.cols, 2_000)));
            let parsed = Arc::clone(&screen);
            let drained = Arc::new(AtomicBool::new(false));
            let read_finished = Arc::clone(&drained);
            let shell = Arc::new(Mutex::new(ShellState::new()));
            let told = Arc::clone(&shell);
            let wake = Arc::new(Mutex::new(None::<Wake>));
            let reader_wake = Arc::clone(&wake);
            let (input, pending) = mpsc::sync_channel::<Vec<u8>>(128);
            let input = Arc::new(input);
            #[cfg(windows)]
            let startup_input = Arc::downgrade(&input);
            std::thread::spawn(move || {
                let mut bytes = [0; 8192];
                // The shell says when a command is done and how it went: the
                // sequences are taken out of the screen and are kept apart.
                let mut sequences = Osc633Parser::new();
                #[cfg(windows)]
                let mut cursor_query = Some(0);
                while let Ok(count) = reader.read(&mut bytes) {
                    if count == 0 {
                        break;
                    }
                    #[cfg(windows)]
                    if let Some(matched) = &mut cursor_query {
                        // ConPTY inherits the cursor and waits for this reply
                        // before it starts presenting the shell's screen.
                        const QUERY: &[u8] = b"\x1b[6n";
                        for &byte in &bytes[..count] {
                            if byte == QUERY[*matched] {
                                *matched += 1;
                                if *matched == QUERY.len() {
                                    if let Some(input) = startup_input.upgrade() {
                                        let _ = input.send(b"\x1b[1;1R".to_vec());
                                    }
                                    cursor_query = None;
                                    break;
                                }
                            } else {
                                *matched = usize::from(byte == QUERY[0]);
                            }
                        }
                    }
                    let (text, events) = sequences.feed_raw(&bytes[..count]);
                    if !events.is_empty() {
                        let mut state = told.lock().expect("the shell lock is not poisoned");
                        for event in &events {
                            state.take(event);
                        }
                    }
                    if !text.is_empty() {
                        parsed.lock().unwrap().process(&text);
                    }
                    notify(&reader_wake);
                }
                read_finished.store(true, Ordering::Release);
                notify(&reader_wake);
            });

            std::thread::spawn(move || {
                while let Ok(bytes) = pending.recv() {
                    if writer.write_all(&bytes).is_err() {
                        break;
                    }
                }
            });
            Ok(Self {
                master: Some(pair.master),
                child: Some(child),
                input: Some(input),
                screen,
                drained,
                exit: None,
                shell,
                wake,
            })
        }

        /// Installs the callback that wakes the owner when terminal output arrives.
        pub fn set_wake(&mut self, wake: Wake) {
            *self.wake.lock().expect("the wake lock is not poisoned") = Some(wake);
        }

        /// What the shell has said about the commands that ran.
        ///
        /// A shell that says nothing leaves the state empty: the editor does
        /// not know where one command ends and the next one begins.
        pub fn shell(&self) -> ShellState {
            self.shell
                .lock()
                .expect("the shell lock is not poisoned")
                .clone()
        }

        pub fn resize(&self, size: PtySize) -> anyhow::Result<()> {
            if let Some(master) = &self.master
                && self.screen.lock().unwrap().screen().size() != (size.rows, size.cols)
            {
                master.resize(size)?;
                self.screen.lock().unwrap().set_size(size.rows, size.cols);
            }
            Ok(())
        }

        pub fn application_cursor(&self) -> bool {
            self.screen.lock().unwrap().screen().application_cursor()
        }

        pub fn write_input(&self, text: &str) -> Result<(), String> {
            let input = self.input.as_ref().ok_or("终端输入已关闭")?;
            self.screen.lock().unwrap().set_scrollback(0);
            input
                .try_send(text.as_bytes().to_vec())
                .map_err(|error| match error {
                    mpsc::TrySendError::Full(_) => "终端输入队列已满".to_owned(),
                    mpsc::TrySendError::Disconnected(_) => "终端输入已关闭".to_owned(),
                })
        }

        pub fn scroll(&self, lines: isize) {
            let mut parser = self.screen.lock().unwrap();
            let offset = parser.screen().scrollback().saturating_add_signed(lines);
            parser.set_scrollback(offset);
        }

        pub fn output(&mut self) -> TaskOutput {
            if let Some(child) = self.child.as_mut() {
                self.exit = match child.try_wait() {
                    Ok(Some(status)) => Some(TaskState::Finished(status.exit_code() as i32)),
                    Ok(None) => None,
                    Err(error) => Some(TaskState::Failed(error.to_string())),
                };
                if self.exit.is_some() {
                    self.input.take();
                    if let Some(master) = self.master.take() {
                        std::thread::spawn(move || drop(master));
                    }
                    if matches!(self.exit, Some(TaskState::Finished(_))) {
                        self.child.take();
                    }
                }
            }
            let state = if self.drained.load(Ordering::Acquire) {
                self.exit.clone().unwrap_or_default()
            } else {
                TaskState::Running
            };
            let parser = self.screen.lock().unwrap();
            let screen = parser.screen();
            let lines = screen.rows(0, screen.size().1).collect();
            TaskOutput { lines, state }
        }

        pub fn cursor(&self) -> Option<(u16, u16)> {
            let parser = self.screen.lock().unwrap();
            let screen = parser.screen();
            (screen.scrollback() == 0 && !screen.hide_cursor()).then(|| screen.cursor_position())
        }
    }

    impl Drop for Terminal {
        fn drop(&mut self) {
            self.input.take();
            let master = self.master.take();
            if let Some(mut child) = self.child.take() {
                std::thread::spawn(move || {
                    if !matches!(child.try_wait(), Ok(Some(_))) {
                        let _ = child.kill();
                    }
                    drop(master);
                    let _ = child.wait();
                });
            }
        }
    }
}

pub(crate) mod shell {
    //! The chrome around the text: the tab strip.
    //!
    //! It is drawn and clicked, so the place of a tab has to be worked out the
    //! same way twice — once to draw, once to hit test. That is why the layout
    //! lives here and not in the drawing code: a tab that is drawn in one place
    //! and clicked in another is a tab that cannot be clicked.
    //!
    //! The side bar is not here: it is a part of the window in its own right
    //! (`sidebar`).

    use std::path::{Path, PathBuf};

    use mobius_render::{Point, Rect};
    use mobius_ui::{TextMeasurer, tabs::TabStripLayout};
    use mobius_workbench::{Tab, TabId, TabKind};

    /// The padding on both sides of the text of a tab.
    pub const TAB_PADDING: f32 = 12.0;
    /// The space a tab needs for the dot that says it has unsaved changes.
    pub const DIRTY_SPACE: f32 = 12.0;
    /// The room the close button of a tab takes.
    pub const CLOSE_ROOM: f32 = 26.0;
    /// The size of the close button itself.
    pub const CLOSE_SIZE: f32 = 14.0;
    /// The visual breathing room between the close button and the tab edge.
    pub const CLOSE_TRAILING_PADDING: f32 = TAB_PADDING;
    /// The room the mark of a page takes in the tab.
    pub const ICON_ROOM: f32 = 18.0;

    pub fn tab_icon_room(kind: TabKind) -> f32 {
        if matches!(
            kind,
            TabKind::File | TabKind::Image | TabKind::Video | TabKind::Settings | TabKind::Welcome
        ) {
            ICON_ROOM
        } else {
            0.0
        }
    }

    /// One tab of the strip, and where it is drawn.
    #[derive(Clone, Debug)]
    pub struct TabItem {
        pub id: TabId,
        pub title: String,
        /// The file behind the tab, used to choose its file-type mark.
        pub path: Option<PathBuf>,
        /// What kind of thing the tab shows.
        ///
        /// A page of the editor is not a file, and it is drawn with the mark of
        /// what it is.
        pub kind: TabKind,
        /// Whether the tab is the one on screen.
        pub active: bool,
        /// Where the tab is drawn.
        pub rect: Rect,
        /// Where the unsaved-changes marker is drawn.
        ///
        /// Dirty tabs reserve a separate slot immediately before the close
        /// button. Keeping this geometry beside the close-button geometry
        /// prevents the two trailing controls from being painted on top of
        /// each other.
        pub dirty_marker: Option<Rect>,
        /// Where the close button of the tab is.
        ///
        /// The button is on the right of the tab, the way VS Code puts it: a tab
        /// without a visible way to close it is a tab a person closes by hunting
        /// for the key.
        pub close: Rect,
    }

    /// The tabs of the window, and where they are.
    #[derive(Clone, Debug)]
    pub struct TabStrip {
        pub items: Vec<TabItem>,
        layout: TabStripLayout,
    }

    impl Default for TabStrip {
        fn default() -> Self {
            Self {
                items: Vec::new(),
                layout: TabStripLayout::new([0.0; 4], [], 0.0),
            }
        }
    }

    impl TabStrip {
        /// Works out where every tab is drawn.
        ///
        /// The tabs are laid out from left to right and stop before the agent
        /// panel; a tab that does not fit is not drawn at all, because a strip
        /// that runs under the panel would hide the tabs behind it.
        ///
        /// The tabs are the ones of **one column** of the window: a column has
        /// its own tabs, and the ones of the other column are not on its strip.
        /// Each of them carries the flag that says whether it has changes that
        /// are not on disk yet.
        pub fn layout(
            tabs: &[(Tab, bool)],
            active: usize,
            strip: Rect,
            measurer: &mut dyn TextMeasurer,
        ) -> TabStrip {
            let widths = tabs.iter().map(|(tab, dirty)| {
                TAB_PADDING * 2.0
                    + CLOSE_ROOM
                    + measurer.measure(&tab.title, 13.0).width
                    + if *dirty { DIRTY_SPACE } else { 0.0 }
                    + tab_icon_room(tab.kind)
            });
            let layout = TabStripLayout::new(
                [
                    strip.origin.x,
                    strip.origin.y,
                    strip.size.width,
                    strip.size.height,
                ],
                widths,
                0.0,
            );
            let strip_right = strip.origin.x + strip.size.width;
            let items = tabs
                .iter()
                .enumerate()
                .map_while(|(index, (tab, dirty))| {
                    let [x, y, width, height] = layout.tab_bounds(index)?;
                    if x + width > strip_right {
                        return None;
                    }
                    let [close_x, close_y, close_width, close_height] = layout.close_bounds(
                        index,
                        [CLOSE_SIZE, CLOSE_SIZE],
                        CLOSE_TRAILING_PADDING,
                    )?;
                    let dirty_marker = dirty.then(|| {
                        Rect::new(
                            close_x - DIRTY_SPACE,
                            y + (height - DIRTY_SPACE) / 2.0,
                            DIRTY_SPACE,
                            DIRTY_SPACE,
                        )
                    });
                    Some(TabItem {
                        id: tab.id,
                        title: tab.title.clone(),
                        path: tab.path.clone(),
                        kind: tab.kind,
                        active: index == active,
                        rect: Rect::new(x, y, width, height),
                        dirty_marker,
                        close: Rect::new(close_x, close_y, close_width, close_height),
                    })
                })
                .collect();
            TabStrip { items, layout }
        }

        /// The tab that was clicked, if one was.
        pub fn hit(&self, point: Point) -> Option<TabId> {
            self.layout
                .tab_at([point.x, point.y])
                .and_then(|index| self.items.get(index))
                .map(|item| item.id)
        }

        /// The tab whose close button was clicked, if one was.
        ///
        /// The button is checked before the tab itself: a click on the button is
        /// not a click that says "show me this file".
        pub fn hit_close(&self, point: Point) -> Option<TabId> {
            self.layout
                .close_at(
                    [point.x, point.y],
                    [CLOSE_SIZE, CLOSE_SIZE],
                    CLOSE_TRAILING_PADDING,
                )
                .and_then(|index| self.items.get(index))
                .map(|item| item.id)
        }

        /// The visible tab before which a dragged tab should be inserted.
        pub fn insertion_before(&self, pointer_x: f32) -> Option<TabId> {
            self.items
                .get(self.layout.insertion_index(pointer_x))
                .map(|item| item.id)
        }
    }

    /// The name of a file, without its directory.
    ///
    /// The tab shows the name of the file, not the path: a tab that shows the
    /// whole path is a tab nobody can read at a glance.
    pub fn title_of(path: &Path) -> String {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.to_owned())
            .unwrap_or_else(|| path.display().to_string())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn files_and_editor_pages_reserve_room_for_their_marks() {
            assert_eq!(tab_icon_room(TabKind::File), ICON_ROOM);
            assert_eq!(tab_icon_room(TabKind::Image), ICON_ROOM);
            assert_eq!(tab_icon_room(TabKind::Settings), ICON_ROOM);
            assert_eq!(tab_icon_room(TabKind::Welcome), ICON_ROOM);
            assert_eq!(tab_icon_room(TabKind::Scratch), 0.0);
            assert_eq!(tab_icon_room(TabKind::Shortcuts), 0.0);
        }

        #[test]
        fn tabs_have_the_same_leading_and_trailing_padding() {
            assert_eq!(CLOSE_TRAILING_PADDING, TAB_PADDING);
        }
    }
}

pub(crate) mod shell_integration {
    //! The integration between the editor and the shell.
    //!
    //! VS Code asks the shell to say when a command starts, when it is done
    //! and how it went. The shell says it with escape codes that mean nothing
    //! to a person: `OSC 633`. The editor reads them, takes them out of the
    //! text on the screen, and keeps them apart.
    //!
    //! | Sequence | What it means |
    //! |---|---|
    //! | `OSC 633 ; A` | the shell is ready for a command |
    //! | `OSC 633 ; B` | the command starts |
    //! | `OSC 633 ; C` | the command is running, what comes out is its output |
    //! | `OSC 633 ; D ; <code>` | the command is done, the code says how it went |
    //! | `OSC 633 ; E ; <line>` | the line of the command |
    //! | `OSC 633 ; P ; <key>=<value>` | a property, such as the folder |
    //!
    //! The parser is the one VS Code has in its agent host: it keeps the
    //! order of the text and the events apart, and it holds the half of a
    //! sequence that was cut in two by the end of a read.
    //!
    //! A shell that says nothing is still a shell: the editor shows its
    //! output as it is, and simply does not know where one command ends and
    //! the next one begins.

    /// The escape that starts a sequence.
    const ESC: u8 = 0x1b;
    /// The bell, which ends a sequence.
    const BEL: u8 = 0x07;
    /// The two bytes that start a sequence.
    const OSC_START: [u8; 2] = [ESC, b']'];

    /// What the shell said.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ShellEvent {
        /// The shell is ready for a command.
        PromptStart,
        /// The command is about to run.
        CommandStart,
        /// The command is running: what comes out belongs to it.
        CommandExecuted,
        /// The command is done. The code says how it went.
        CommandFinished(Option<i32>),
        /// The line of the command.
        CommandLine(String),
        /// A property of the command, such as the folder it is in.
        Property(String, String),
    }

    /// A piece of what came out of the terminal.
    ///
    /// The order matters: the text that came before an event belongs to the
    /// command **before** the event, and the text that came after belongs to
    /// the command after it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    #[allow(dead_code)]
    pub enum Segment {
        /// Text that is shown on the screen.
        Text(String),
        /// Something the shell said.
        Event(ShellEvent),
    }

    /// A piece of what came out of the terminal, with the bytes as they came.
    ///
    /// The text of a terminal is bytes: a byte that is not text is not the
    /// editor's business.
    enum RawSegment {
        Text(Vec<u8>),
        Event(ShellEvent),
    }

    /// Reads the sequences of the shell out of what the terminal shows.
    ///
    /// The parser is stateful: a sequence that is cut in two by the end of a
    /// read is kept until the rest of it comes.
    #[derive(Clone, Debug, Default)]
    pub struct Osc633Parser {
        /// The half of a sequence that has come so far.
        pending: String,
        /// Whether a sequence is being read at the moment.
        inside: bool,
        /// Whether the last byte was an escape that may end the sequence.
        pending_escape: bool,
    }

    impl Osc633Parser {
        /// A parser that has not read anything yet.
        pub fn new() -> Self {
            Self::default()
        }

        /// Reads what came out of the terminal.
        ///
        /// The text is taken out of the sequences: the screen shows what the
        /// person wrote and what the commands said, and nothing else.
        #[allow(dead_code)]
        pub fn feed(&mut self, data: &[u8]) -> Vec<Segment> {
            self.feed_parts(data)
                .into_iter()
                .map(|part| match part {
                    RawSegment::Text(text) => {
                        Segment::Text(String::from_utf8_lossy(&text).into_owned())
                    }
                    RawSegment::Event(event) => Segment::Event(event),
                })
                .collect()
        }

        /// Reads what came out of the terminal, keeping the bytes as they are.
        ///
        /// The text is given back as it came, and the events are given back
        /// in the order they came: the text that came before an event
        /// belongs to the command **before** the event.
        pub fn feed_raw(&mut self, data: &[u8]) -> (Vec<u8>, Vec<ShellEvent>) {
            let mut text = Vec::new();
            let mut events = Vec::new();
            for part in self.feed_parts(data) {
                match part {
                    RawSegment::Text(bytes) => text.extend_from_slice(&bytes),
                    RawSegment::Event(event) => events.push(event),
                }
            }
            (text, events)
        }

        /// Reads what came out of the terminal, keeping the order.
        fn feed_parts(&mut self, data: &[u8]) -> Vec<RawSegment> {
            let mut segments = Vec::new();
            let mut text: Vec<u8> = Vec::new();
            let mut index = 0;
            while index < data.len() {
                if self.inside {
                    match self.take_the_body(data, index) {
                        Body::Done {
                            next,
                            payload,
                            terminator,
                        } => {
                            index = next;
                            self.inside = false;
                            self.take_it(&payload, &mut segments, &mut text, terminator);
                        }
                        Body::Waiting { next, payload } => {
                            index = next;
                            self.pending = payload;
                        }
                        Body::EscapeAtEnd { next, payload } => {
                            index = next;
                            self.pending = payload;
                            self.pending_escape = true;
                        }
                    }
                    continue;
                }
                // Not inside a sequence: look for the start of the next one.
                match find(&data[index..], &OSC_START) {
                    Some(place) => {
                        text.extend_from_slice(&data[index..index + place]);
                        index += place + 2;
                        self.pending.clear();
                        self.inside = true;
                    }
                    None => {
                        text.extend_from_slice(&data[index..]);
                        index = data.len();
                    }
                }
            }
            if !text.is_empty() {
                segments.push(RawSegment::Text(text));
            }
            segments
        }

        /// Takes one sequence out of the text, or puts it back.
        ///
        /// A sequence of ours is always taken out: the person must not see
        /// it. A sequence of somebody else goes back as it was.
        fn take_it(
            &self,
            payload: &str,
            segments: &mut Vec<RawSegment>,
            text: &mut Vec<u8>,
            terminator: Option<u8>,
        ) {
            let Some(rest) = payload.strip_prefix("633;") else {
                text.extend_from_slice(&OSC_START);
                text.extend_from_slice(payload.as_bytes());
                if let Some(terminator) = terminator {
                    text.push(terminator);
                }
                return;
            };
            let Some(event) = the_event(rest) else {
                // It is one of ours, but it says nothing we know: it is taken
                // out of the screen all the same.
                return;
            };
            // The text that came before the event is pushed out first: the
            // order of the text and the events is the order of the stream.
            if !text.is_empty() {
                segments.push(RawSegment::Text(std::mem::take(text)));
            }
            segments.push(RawSegment::Event(event));
        }

        /// Reads the body of a sequence, up to its end.
        fn take_the_body(&self, data: &[u8], start: usize) -> Body {
            let mut payload = self.pending.clone();
            let mut index = start;
            while index < data.len() {
                let byte = data[index];
                if byte == BEL {
                    payload.push_str(&String::from_utf8_lossy(&data[start..index]));
                    return Body::Done {
                        next: index + 1,
                        payload,
                        terminator: Some(BEL),
                    };
                }
                if byte == ESC {
                    payload.push_str(&String::from_utf8_lossy(&data[start..index]));
                    if index + 1 >= data.len() {
                        return Body::EscapeAtEnd {
                            next: data.len(),
                            payload,
                        };
                    }
                    if data[index + 1] == b'\\' {
                        return Body::Done {
                            next: index + 2,
                            payload,
                            terminator: Some(b'\\'),
                        };
                    }
                    // The escape is not the end of the sequence: the sequence
                    // ends here anyway.
                    return Body::Done {
                        next: index,
                        payload,
                        terminator: None,
                    };
                }
                index += 1;
            }
            payload.push_str(&String::from_utf8_lossy(&data[start..]));
            Body::Waiting {
                next: data.len(),
                payload,
            }
        }
    }

    /// The end of a sequence.
    enum Body {
        /// The sequence is complete.
        Done {
            next: usize,
            payload: String,
            terminator: Option<u8>,
        },
        /// The sequence is not complete yet.
        Waiting { next: usize, payload: String },
        /// The sequence ends with an escape that may be the end of it.
        EscapeAtEnd { next: usize, payload: String },
    }

    /// The place of a piece of bytes in a bigger piece.
    fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        if needle.len() > haystack.len() {
            return None;
        }
        (0..=haystack.len() - needle.len())
            .find(|&place| &haystack[place..place + needle.len()] == needle)
    }

    /// The event of a sequence, when it says one.
    fn the_event(payload: &str) -> Option<ShellEvent> {
        let (command, arguments) = match payload.find(';') {
            Some(place) => (&payload[..place], &payload[place + 1..]),
            None => (payload, ""),
        };
        // The command is one letter, the way VS Code writes it.
        if command.chars().count() != 1 {
            return None;
        }
        match command {
            "A" => Some(ShellEvent::PromptStart),
            "B" => Some(ShellEvent::CommandStart),
            "C" => Some(ShellEvent::CommandExecuted),
            "D" => Some(ShellEvent::CommandFinished(arguments.parse::<i32>().ok())),
            "E" => {
                let line = match arguments.find(';') {
                    Some(place) => &arguments[..place],
                    None => arguments,
                };
                Some(ShellEvent::CommandLine(the_text(line)))
            }
            "P" => {
                let property = match arguments.find(';') {
                    Some(place) => &arguments[..place],
                    None => arguments,
                };
                let property = the_text(property);
                let place = property.find('=')?;
                Some(ShellEvent::Property(
                    property[..place].to_owned(),
                    property[place + 1..].to_owned(),
                ))
            }
            _ => None,
        }
    }

    /// Reads the text of a sequence, where `\\` is a backslash and `\xAB`
    /// is the character with that code.
    fn the_text(text: &str) -> String {
        if !text.contains('\\') {
            return text.to_owned();
        }
        let mut result = String::new();
        let mut characters = text.chars().peekable();
        while let Some(character) = characters.next() {
            if character != '\\' {
                result.push(character);
                continue;
            }
            match characters.peek() {
                Some('\\') => {
                    characters.next();
                    result.push('\\');
                }
                Some('x') | Some('X') => {
                    characters.next();
                    let mut digits = String::new();
                    for _ in 0..2 {
                        match characters.peek() {
                            Some(digit) if digit.is_ascii_hexdigit() => {
                                digits.push(*digit);
                                characters.next();
                            }
                            _ => break,
                        }
                    }
                    match u8::from_str_radix(&digits, 16) {
                        Ok(code) if digits.len() == 2 => result.push(code as char),
                        _ => {
                            result.push('\\');
                            result.push('x');
                            result.push_str(&digits);
                        }
                    }
                }
                _ => result.push('\\'),
            }
        }
        result
    }

    /// The shell of a profile.
    ///
    /// The two PowerShells of Windows are one thing here: the script is the
    /// same for both, and so are the arguments it is started with.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ShellKind {
        Bash,
        Zsh,
        Pwsh,
    }

    impl ShellKind {
        /// The shell of that program.
        ///
        /// The name of the program is what is looked at: a path of Git Bash
        /// ends with `bash.exe`, and that is a bash.
        pub fn of(path: &str) -> Option<Self> {
            let name = path
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or(path)
                .to_lowercase();
            if name.contains("bash") {
                return Some(ShellKind::Bash);
            }
            if name.contains("zsh") {
                return Some(ShellKind::Zsh);
            }
            if name.contains("pwsh") || name.contains("powershell") {
                return Some(ShellKind::Pwsh);
            }
            None
        }

        /// The name of the file the script of the shell is written in.
        pub fn the_suffix(self) -> &'static str {
            match self {
                ShellKind::Bash | ShellKind::Zsh => "sh",
                ShellKind::Pwsh => "ps1",
            }
        }

        /// The arguments the shell is started with, so that it reads the
        /// script.
        ///
        /// The way VS Code starts them is the way they are started here: bash
        /// reads a file of its own, and PowerShell is told to read a script —
        /// **inside a try and a catch**, because the execution policy of
        /// Windows may refuse it. A shell that starts and says nothing is
        /// worth more than a shell that does not start at all.
        pub fn the_arguments(self, script: &std::path::Path) -> Vec<String> {
            let place = script.display().to_string();
            match self {
                ShellKind::Bash => vec!["--init-file".to_owned(), place],
                // The integration of zsh needs a folder of its own to put the
                // files of the shell in: that is not done yet, and the shell
                // is started the ordinary way.
                ShellKind::Zsh => vec!["-i".to_owned()],
                ShellKind::Pwsh => vec![
                    "-NoLogo".to_owned(),
                    "-NoExit".to_owned(),
                    "-Command".to_owned(),
                    format!("try {{ . \"{place}\" }} catch {{}}"),
                ],
            }
        }

        /// Whether the shell reads a script of its own when it starts.
        pub fn takes_a_script(self) -> bool {
            !matches!(self, ShellKind::Zsh)
        }

        /// The script that tells the editor what the shell is doing.
        ///
        /// The script is run by the shell itself, at the start of every
        /// command: the way VS Code does it.
        pub fn the_script(self) -> &'static str {
            match self {
                ShellKind::Bash | ShellKind::Zsh => BASH_SCRIPT,
                ShellKind::Pwsh => POWERSHELL_SCRIPT,
            }
        }
    }

    /// The script of bash and of zsh.
    ///
    /// The prompt of the shell is where the editor is told that a command is
    /// done: the exit code of the command is still there at that moment.
    const BASH_SCRIPT: &str = r#"
    # The editor needs to know when a command is done and how it went.
    # The sequences are the ones VS Code uses.
    __codeweaver_status=0
    __codeweaver_prompt_end() {
      __codeweaver_status=$?
      printf '\033]633;D;%s\007' "$__codeweaver_status"
    }
    __codeweaver_prompt_start() {
      printf '\033]633;A\007'
      printf '\033]633;P;Cwd=%s\007' "$PWD"
    }
    PROMPT_COMMAND="__codeweaver_prompt_end;__codeweaver_prompt_start"
    "#;

    /// The script of PowerShell.
    const POWERSHELL_SCRIPT: &str = r#"
    # The editor needs to know when a command is done and how it went.
    # The sequences are the ones VS Code uses.
    function global:prompt {
        $codeweaverExitCode = $global:?
        $global:LASTEXITCODE = $global:?
        $escape = [char]27
        $bell = [char]7
        "$escape]633;D;$codeweaverExitCode$bell" +
        "$escape]633;A$bell" +
        "$escape]633;P;Cwd=$($pwd.Path)$bell" +
        $prompt
    }
    "#;

    /// What the editor knows about the shell of a terminal.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct ShellState {
        /// Whether the shell has said anything at all: a shell that says
        /// nothing is a shell the editor does not understand.
        pub integrated: bool,
        /// The line of the command that is running.
        pub current_command: Option<String>,
        /// The code the last command finished with.
        pub last_exit_code: Option<i32>,
        /// The folder the shell is in.
        pub cwd: Option<String>,
        /// The commands that ran, and how they went.
        pub runs: Vec<CommandRun>,
    }

    /// A command that ran in the shell.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct CommandRun {
        /// The line of the command.
        pub line: String,
        /// The code it finished with, when the shell said one.
        pub exit_code: Option<i32>,
    }

    impl ShellState {
        /// A state that knows nothing.
        pub fn new() -> Self {
            Self::default()
        }

        /// Takes what the shell said.
        pub fn take(&mut self, event: &ShellEvent) {
            self.integrated = true;
            match event {
                ShellEvent::PromptStart => {
                    self.current_command = None;
                }
                ShellEvent::CommandStart => {}
                ShellEvent::CommandExecuted => {}
                ShellEvent::CommandFinished(code) => {
                    self.last_exit_code = *code;
                    let line = self.current_command.clone().unwrap_or_default();
                    self.runs.push(CommandRun {
                        line,
                        exit_code: *code,
                    });
                    // Only the last few commands are kept: the terminal is a
                    // place for the last thing that happened.
                    if self.runs.len() > 50 {
                        self.runs.remove(0);
                    }
                }
                ShellEvent::CommandLine(line) => {
                    self.current_command = Some(line.clone());
                }
                ShellEvent::Property(key, value) => {
                    if key == "Cwd" {
                        self.cwd = Some(value.clone());
                    }
                }
            }
        }

        /// Takes everything the parser found.
        pub fn take_all(&mut self, segments: &[Segment]) {
            for segment in segments {
                if let Segment::Event(event) = segment {
                    self.take(event);
                }
            }
        }

        /// Whether the last command went well.
        pub fn the_last_one_went_well(&self) -> Option<bool> {
            self.last_exit_code.map(|code| code == 0)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn the_text_of(segments: &[Segment]) -> String {
            segments
                .iter()
                .filter_map(|segment| match segment {
                    Segment::Text(text) => Some(text.as_str()),
                    Segment::Event(_) => None,
                })
                .collect()
        }

        fn the_events_of(segments: &[Segment]) -> Vec<ShellEvent> {
            segments
                .iter()
                .filter_map(|segment| match segment {
                    Segment::Event(event) => Some(event.clone()),
                    Segment::Text(_) => None,
                })
                .collect()
        }

        #[test]
        fn a_sequence_is_taken_out_of_the_text() {
            let mut parser = Osc633Parser::new();
            let segments = parser.feed(b"hello \x1b]633;A\x07 world");
            assert_eq!(the_text_of(&segments), "hello  world");
            assert_eq!(the_events_of(&segments), vec![ShellEvent::PromptStart]);
        }

        #[test]
        fn the_code_of_a_command_is_read() {
            let mut parser = Osc633Parser::new();
            let segments = parser.feed(b"\x1b]633;D;127\x07");
            assert_eq!(
                the_events_of(&segments),
                vec![ShellEvent::CommandFinished(Some(127))]
            );
        }

        #[test]
        fn a_sequence_that_is_cut_in_two_is_read_all_the_same() {
            let mut parser = Osc633Parser::new();
            let first = parser.feed(b"text \x1b]633;D;");
            assert!(
                first
                    .iter()
                    .all(|segment| matches!(segment, Segment::Text(_)))
            );
            let second = parser.feed(b"0\x07 more");
            assert_eq!(
                the_events_of(&second),
                vec![ShellEvent::CommandFinished(Some(0))]
            );
            assert_eq!(the_text_of(&second), " more");
        }

        #[test]
        fn the_order_of_the_text_and_the_events_is_kept() {
            let mut parser = Osc633Parser::new();
            let segments = parser.feed(b"before \x1b]633;B\x07 after");
            match &segments[..] {
                [
                    Segment::Text(before),
                    Segment::Event(ShellEvent::CommandStart),
                    Segment::Text(after),
                ] => {
                    assert_eq!(before, "before ");
                    assert_eq!(after, " after");
                }
                other => panic!("the order is not kept: {other:?}"),
            }
        }

        #[test]
        fn a_sequence_of_somebody_else_stays_on_the_screen() {
            let mut parser = Osc633Parser::new();
            let segments = parser.feed(b"\x1b]0;title\x07");
            assert_eq!(the_text_of(&segments), "\x1b]0;title\x07");
            assert!(the_events_of(&segments).is_empty());
        }

        #[test]
        fn the_line_of_a_command_is_read() {
            let mut parser = Osc633Parser::new();
            let segments = parser.feed(b"\x1b]633;E;cargo build\x07");
            assert_eq!(
                the_events_of(&segments),
                vec![ShellEvent::CommandLine("cargo build".to_owned())]
            );
        }

        #[test]
        fn the_folder_of_the_shell_is_read() {
            let mut parser = Osc633Parser::new();
            let segments = parser.feed(b"\x1b]633;P;Cwd=/home/person\x07");
            assert_eq!(
                the_events_of(&segments),
                vec![ShellEvent::Property(
                    "Cwd".to_owned(),
                    "/home/person".to_owned()
                )]
            );
        }

        #[test]
        fn a_backslash_in_the_text_of_a_sequence_is_read_back() {
            let mut parser = Osc633Parser::new();
            let segments = parser.feed(b"\x1b]633;E;C:\\dir\\file\x07");
            assert_eq!(
                the_events_of(&segments),
                vec![ShellEvent::CommandLine("C:\\dir\\file".to_owned())]
            );
        }

        #[test]
        fn the_state_keeps_what_the_shell_said() {
            let mut state = ShellState::new();
            state.take(&ShellEvent::CommandLine("cargo build".to_owned()));
            state.take(&ShellEvent::CommandFinished(Some(0)));
            state.take(&ShellEvent::Property("Cwd".to_owned(), "/tmp".to_owned()));
            assert_eq!(state.last_exit_code, Some(0));
            assert_eq!(state.cwd.as_deref(), Some("/tmp"));
            assert_eq!(state.runs.len(), 1);
            assert_eq!(state.runs[0].line, "cargo build");
            assert_eq!(state.the_last_one_went_well(), Some(true));
        }

        #[test]
        fn a_command_that_failed_is_said_out_loud() {
            let mut state = ShellState::new();
            state.take(&ShellEvent::CommandFinished(Some(1)));
            assert_eq!(state.the_last_one_went_well(), Some(false));
        }

        #[test]
        fn the_shells_are_told_apart_by_their_program() {
            assert_eq!(ShellKind::of("C:\\bin\\bash.exe"), Some(ShellKind::Bash));
            assert_eq!(ShellKind::of("/bin/zsh"), Some(ShellKind::Zsh));
            assert_eq!(ShellKind::of("pwsh.exe"), Some(ShellKind::Pwsh));
            assert_eq!(ShellKind::of("cmd.exe"), None);
        }

        #[test]
        fn the_script_of_bash_says_the_sequences_of_vs_code() {
            let script = ShellKind::Bash.the_script();
            assert!(script.contains("633;A"), "{script}");
            assert!(script.contains("633;D"), "{script}");
            assert!(script.contains("PROMPT_COMMAND"), "{script}");
        }

        #[test]
        fn the_script_of_powershell_says_the_sequences_of_vs_code() {
            let script = ShellKind::Pwsh.the_script();
            assert!(script.contains("633;A"), "{script}");
            assert!(script.contains("633;D"), "{script}");
        }
    }
}

pub(crate) mod task {
    //! Running a task and watching what it says.
    //!
    //! A task is a program that is started on its own: the editor does not wait
    //! for it and does not do its work in its own process. The output of the task
    //! is read on a thread of its own and put into a buffer that the window reads
    //! once per frame, the way the output of the agent is read.
    //!
    //! The task is stopped when the editor goes away: a task that keeps running
    //! after the window is closed is a task nobody is watching.

    use std::{
        io::{BufRead, BufReader, Write},
        path::Path,
        process::{Child, ChildStdin, Command, Stdio},
        sync::{Arc, Mutex},
        time::Duration,
    };

    use crate::rename::RenameBox;

    type Wake = Arc<dyn Fn() + Send + Sync>;
    type WakeSlot = Arc<Mutex<Option<Wake>>>;

    /// What a task is doing now.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub enum TaskState {
        /// The task is still running.
        #[default]
        Running,
        /// The task is done, and this is the code it finished with.
        ///
        /// A code of zero is a task that went well.
        Finished(i32),
        /// The user ended the session.
        Stopped,
        /// The task could not be run at all.
        Failed(String),
    }

    /// What the task has said so far.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct TaskOutput {
        /// The lines the task has said, the oldest first.
        pub lines: Vec<String>,
        /// What the task is doing now.
        pub state: TaskState,
    }

    /// One terminal of the row of the terminals.
    ///
    /// The row is drawn above the screen of the terminal: it says how many
    /// terminals there are, and which one is the one that is shown.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TerminalTab {
        /// The name of the profile the terminal was started with.
        pub label: String,
        /// The number the terminal has.
        pub number: usize,
        /// Whether its shell is still running.
        pub running: bool,
    }

    /// The output panel of a task, as the window draws it.
    pub struct TaskPanel<'a> {
        pub terminal_cursor: Option<(u16, u16)>,
        pub terminal: bool,
        /// The lines the task has said.
        pub lines: &'a [String],
        /// What the task is doing now.
        pub state: &'a TaskState,
        /// What the task was asked to do.
        pub title: &'a str,
        /// The line that is being typed into the task, when it takes input.
        pub input: Option<&'a RenameBox>,
        /// Whether the keyboard is in the line that is being typed.
        ///
        /// A line that is not being typed into is drawn dimmer, and without a
        /// caret: the person has to see that what he types goes somewhere else.
        pub focused: bool,
        /// The terminals of the panel, when the panel is a terminal.
        pub terminals: &'a [TerminalTab],
        /// Which of the terminals is the one that is shown.
        pub active_terminal: usize,
        /// What the shell said about the last command: the code it finished
        /// with, and the folder it is in.
        ///
        /// It is empty when the shell says nothing: a shell that does not
        /// talk has nothing to say.
        pub shell_note: &'a str,
    }

    impl TaskPanel<'_> {
        /// What the task is doing, in words.
        ///
        /// A task that fails says how it failed: the code it finished with is
        /// the first thing a person wants to know.
        pub fn state_text(state: &TaskState) -> String {
            match state {
                TaskState::Running => "正在跑…".to_owned(),
                TaskState::Finished(0) => "跑完了".to_owned(),
                TaskState::Stopped => "已结束".to_owned(),
                TaskState::Finished(code) => format!("失败了，退出码 {code}"),
                TaskState::Failed(reason) => format!("跑不起来：{reason}"),
            }
        }

        /// Whether the task went well.
        pub fn is_failure(state: &TaskState) -> bool {
            match state {
                TaskState::Running => false,
                TaskState::Finished(0) | TaskState::Stopped => false,
                TaskState::Finished(_) | TaskState::Failed(_) => true,
            }
        }
    }

    /// A task that is running.
    pub struct Task {
        /// What the task has said.
        output: Arc<Mutex<TaskOutput>>,
        /// The process of the task, so that it can be stopped.
        child: Arc<Mutex<Option<Child>>>,
        /// The standard input of the task, when the task takes input.
        ///
        /// A terminal is a task whose input is a pipe: what the person types
        /// goes into it. The tests are what reads it back today.
        #[allow(dead_code)]
        input: Arc<Mutex<Option<ChildStdin>>>,
        /// Wakes the owner when output or process state changes.
        wake: WakeSlot,
    }

    impl Task {
        /// Starts a program and watches what it says.
        ///
        /// The program is started in `directory`. The standard output and the
        /// standard error of the task are read together, so that the order of
        /// the lines is the order the task said them in.
        ///
        /// This is the plain one: the task gets the environment it inherits.
        /// The editor starts its own tasks with
        /// [`Task::start_with_environment`], which adds the secrets of the person.
        #[allow(dead_code)]
        pub fn start(
            program: &str,
            args: &[String],
            directory: &Path,
        ) -> Result<Self, std::io::Error> {
            Self::start_with(program, args, directory, false, &[])
        }

        /// Starts a program with environment variables of its own, and watches
        /// what it says.
        ///
        /// The variables are the **extra** ones: the ones the process already has
        /// are still there. This is how the secrets of the person are given to a
        /// build: the value of `github.token` is the variable `GITHUB_TOKEN`, and
        /// the build reads it instead of finding it in a file that git can see.
        pub fn start_with_environment(
            program: &str,
            args: &[String],
            directory: &Path,
            environment: &[(String, String)],
        ) -> Result<Self, std::io::Error> {
            Self::start_with(program, args, directory, false, environment)
        }

        /// Starts a program that takes input, and watches what it says.
        ///
        /// The standard input of the program is a pipe: what the person types
        /// goes into it. This is what a terminal is; the tests are what starts a
        /// task this way today.
        #[allow(dead_code)]
        pub fn start_with_input(
            program: &str,
            args: &[String],
            directory: &Path,
        ) -> Result<Self, std::io::Error> {
            Self::start_with(program, args, directory, true, &[])
        }

        /// Starts a program, and says whether it takes input.
        fn start_with(
            program: &str,
            args: &[String],
            directory: &Path,
            takes_input: bool,
            environment: &[(String, String)],
        ) -> Result<Self, std::io::Error> {
            let mut command = Command::new(program);
            command
                .args(args)
                .current_dir(directory)
                .stdin(if takes_input {
                    Stdio::piped()
                } else {
                    Stdio::null()
                })
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            for (name, value) in environment {
                command.env(name, value);
            }
            let mut child = command.spawn()?;
            let stdout = child.stdout.take().expect("stdout was piped");
            let stderr = child.stderr.take().expect("stderr was piped");
            let input = child.stdin.take();

            let output = Arc::new(Mutex::new(TaskOutput::default()));
            let wake = Arc::new(Mutex::new(None::<Wake>));
            // The output is read on threads of its own: a task that says a lot
            // must not hold the window.
            for stream in [
                Box::new(stdout) as Box<dyn std::io::Read + Send>,
                Box::new(stderr),
            ] {
                let output = Arc::clone(&output);
                let output_wake = Arc::clone(&wake);
                std::thread::spawn(move || {
                    let reader = BufReader::new(stream);
                    for line in reader.lines().map_while(Result::ok) {
                        output
                            .lock()
                            .expect("the output lock is not poisoned")
                            .lines
                            .push(line);
                        let callback = output_wake
                            .lock()
                            .expect("the wake lock is not poisoned")
                            .clone();
                        if let Some(callback) = callback {
                            callback();
                        }
                    }
                });
            }

            // The child is shared with the thread that waits for it: the thread
            // asks whether it is done, and the editor may stop it.
            let child = Arc::new(Mutex::new(Some(child)));
            let waiter = Arc::clone(&child);
            let finished = Arc::clone(&output);
            let finished_wake = Arc::clone(&wake);
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(100));
                    let mut guard = waiter.lock().expect("the child lock is not poisoned");
                    let Some(child) = guard.as_mut() else {
                        return;
                    };
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            let code = status.code().unwrap_or(-1);
                            let mut output =
                                finished.lock().expect("the output lock is not poisoned");
                            output.state = TaskState::Finished(code);
                            drop(output);
                            if let Some(callback) = finished_wake
                                .lock()
                                .expect("the wake lock is not poisoned")
                                .clone()
                            {
                                callback();
                            }
                            return;
                        }
                        Ok(None) => {}
                        Err(error) => {
                            let mut output =
                                finished.lock().expect("the output lock is not poisoned");
                            output.state = TaskState::Failed(error.to_string());
                            drop(output);
                            if let Some(callback) = finished_wake
                                .lock()
                                .expect("the wake lock is not poisoned")
                                .clone()
                            {
                                callback();
                            }
                            return;
                        }
                    }
                }
            });

            Ok(Task {
                output,
                child,
                input: Arc::new(Mutex::new(input)),
                wake,
            })
        }

        /// Installs the callback that wakes the owner when the task changes.
        pub fn set_wake(&mut self, wake: Wake) {
            *self.wake.lock().expect("the wake lock is not poisoned") = Some(wake);
        }

        /// What the task has said so far.
        pub fn output(&self) -> TaskOutput {
            self.output
                .lock()
                .expect("the output lock is not poisoned")
                .clone()
        }

        /// Whether the task is still running.
        pub fn is_running(&self) -> bool {
            self.output().state == TaskState::Running
        }

        /// Writes a line into the task.
        ///
        /// The task says nothing about it: a program that reads its input is
        /// the one that says something. The tests are what writes today.
        #[allow(dead_code)]
        pub fn write_input(&self, text: &str) -> Result<(), String> {
            let mut guard = self.input.lock().expect("the input lock is not poisoned");
            let Some(input) = guard.as_mut() else {
                return Err("这个任务不收输入".to_owned());
            };
            input
                .write_all(text.as_bytes())
                .and_then(|_| input.flush())
                .map_err(|error| format!("写不进去：{error}"))
        }

        /// Puts a line into what the task has said.
        ///
        /// A shell that reads its input from a pipe echoes nothing: the editor
        /// says the line itself, so that the panel shows what was typed. The
        /// tests are what calls it today.
        #[allow(dead_code)]
        pub fn echo(&self, line: &str) {
            let mut output = self.output.lock().expect("the output lock is not poisoned");
            output.lines.push(line.to_owned());
        }

        /// Stops the task.
        pub fn stop(&self) {
            let mut guard = self.child.lock().expect("the child lock is not poisoned");
            if let Some(child) = guard.as_mut() {
                let _ = child.kill();
            }
        }
    }

    impl Drop for Task {
        fn drop(&mut self) {
            // A task that keeps running after the editor is gone is a task
            // nobody is watching.
            self.stop();
        }
    }

    /// The shell of the machine.
    ///
    /// It is a shell and not a terminal: the program is started with its input
    /// as a pipe, so that what the person types goes into it. A program that
    /// wants the whole screen (an editor of its own) does not work in it.
    pub fn shell_command() -> (&'static str, Vec<String>) {
        #[cfg(windows)]
        {
            ("cmd.exe", Vec::new())
        }
        #[cfg(not(windows))]
        {
            ("sh", Vec::new())
        }
    }

    /// The command that builds the project the given folder belongs to.
    ///
    /// The command is the one the manifest of the project says: a Rust project
    /// is built with cargo, a Node one with npm, a Go one with go. A folder that
    /// has none of them has nothing to run.
    pub fn build_command(root: &Path) -> Option<(String, Vec<String>)> {
        if root.join("Cargo.toml").is_file() {
            return Some(("cargo".to_owned(), vec!["build".to_owned()]));
        }
        if root.join("package.json").is_file() {
            return Some(("npm".to_owned(), vec!["run".to_owned(), "build".to_owned()]));
        }
        if root.join("go.mod").is_file() {
            return Some(("go".to_owned(), vec!["build".to_owned()]));
        }
        None
    }

    /// Splits a command line into the program and its arguments.
    ///
    /// The rules are the ones of a shell: blanks separate the arguments, and
    /// what is in quotes is **one** argument, whatever is in it.
    pub fn split_command(line: &str) -> Result<(String, Vec<String>), String> {
        let mut parts: Vec<String> = Vec::new();
        let mut current = String::new();
        // Whether something was written: an empty pair of quotes is an
        // argument, even though it is empty.
        let mut written = false;
        // The quote that is open, if one is.
        let mut quote: Option<char> = None;

        for character in line.chars() {
            match quote {
                Some(mark) => {
                    if character == mark {
                        quote = None;
                    } else {
                        current.push(character);
                    }
                }
                None => {
                    if character == '"' || character == '\'' {
                        quote = Some(character);
                        written = true;
                    } else if character.is_whitespace() {
                        if written {
                            parts.push(std::mem::take(&mut current));
                            written = false;
                        }
                    } else {
                        current.push(character);
                        written = true;
                    }
                }
            }
        }
        if let Some(mark) = quote {
            return Err(format!("引号 {mark} 没关上"));
        }
        if written {
            parts.push(current);
        }
        let Some(program) = parts.first().cloned() else {
            return Err("命令是空的".to_owned());
        };
        let args = parts[1..].to_vec();
        Ok((program, args))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::testing::scratch_dir;

        /// Waits for the task to say something, and gives up after a while.
        fn wait_for_output(task: &Task, wanted: impl Fn(&TaskOutput) -> bool) -> TaskOutput {
            let deadline = std::time::Instant::now() + Duration::from_secs(20);
            loop {
                let output = task.output();
                if wanted(&output) {
                    return output;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "the task did not say what it was asked to say"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        }

        #[test]
        fn a_task_that_takes_input_reads_what_is_written_to_it() {
            let directory = scratch_dir("task-input");
            let task = Task::start_with_input(
                "cmd",
                &[
                    "/v:on".to_owned(),
                    "/c".to_owned(),
                    "set /p answer= && echo you said !answer!".to_owned(),
                ],
                &directory,
            )
            .expect("the task starts");

            task.write_input("hello\n").expect("the input is written");

            let output = wait_for_output(&task, |output| {
                output
                    .lines
                    .iter()
                    .any(|line| line.contains("you said hello"))
            });
            assert!(
                output
                    .lines
                    .iter()
                    .any(|line| line.contains("you said hello")),
                "got {:?}",
                output.lines
            );
        }

        #[test]
        fn task_output_wakes_its_owner() {
            let directory = scratch_dir("task-wake");
            let mut task = Task::start_with_input(
                "cmd",
                &[
                    "/c".to_owned(),
                    "set /p answer= && echo !answer!".to_owned(),
                ],
                &directory,
            )
            .expect("the task starts");
            let (sent, received) = std::sync::mpsc::channel();
            task.set_wake(Arc::new(move || {
                let _ = sent.send(());
            }));

            task.write_input("wake\n").expect("the input is written");

            received
                .recv_timeout(Duration::from_secs(10))
                .expect("output wakes the owner");
        }

        #[test]
        fn a_task_that_does_not_take_input_says_so() {
            let directory = scratch_dir("task-no-input");
            let task = Task::start("cmd", &["/c".to_owned(), "echo hi".to_owned()], &directory)
                .expect("the task starts");
            let error = task
                .write_input("hello\n")
                .expect_err("the task does not take input");
            assert!(error.contains("不收输入"), "got {error}");
        }

        #[test]
        fn what_the_editor_says_is_in_what_the_task_has_said() {
            let directory = scratch_dir("task-echo");
            let task = Task::start("cmd", &["/c".to_owned(), "echo hi".to_owned()], &directory)
                .expect("the task starts");
            task.echo("the line that was typed");
            let output = task.output();
            assert!(
                output.lines.contains(&"the line that was typed".to_owned()),
                "got {:?}",
                output.lines
            );
        }

        #[test]
        fn the_shell_of_the_machine_is_the_shell_of_the_machine() {
            let (program, args) = shell_command();
            assert!(!program.is_empty());
            assert!(args.is_empty(), "the shell takes no arguments");
        }

        #[test]
        fn a_task_says_what_it_has_to_say() {
            let directory = scratch_dir("task-output");
            let task = Task::start(
                "cmd",
                &["/c".to_owned(), "echo hello from the task".to_owned()],
                &directory,
            )
            .expect("the task starts");

            let output = wait_for_output(&task, |output| {
                output
                    .lines
                    .iter()
                    .any(|line| line.contains("hello from the task"))
            });
            assert!(
                output
                    .lines
                    .iter()
                    .any(|line| line.contains("hello from the task")),
                "got {:?}",
                output.lines
            );
        }

        #[test]
        fn a_task_that_fails_says_so() {
            let directory = scratch_dir("task-failure");
            let task = Task::start("cmd", &["/c".to_owned(), "exit 3".to_owned()], &directory)
                .expect("the task starts");

            let output = wait_for_output(&task, |output| output.state != TaskState::Running);
            assert_eq!(output.state, TaskState::Finished(3));
        }

        #[test]
        fn a_task_that_cannot_be_started_is_refused() {
            let directory = scratch_dir("task-missing");
            let outcome = Task::start("this-program-is-not-there", &[], &directory);
            assert!(
                outcome.is_err(),
                "the editor has to say why it cannot run it"
            );
        }

        #[test]
        fn the_build_command_is_the_one_the_manifest_says() {
            let directory = scratch_dir("task-build");
            assert!(build_command(&directory).is_none());

            std::fs::write(directory.join("Cargo.toml"), "[package]\n").unwrap();
            let (program, args) = build_command(&directory).expect("there is a build command");
            assert_eq!(program, "cargo");
            assert_eq!(args, vec!["build".to_owned()]);

            let directory = scratch_dir("task-build-node");
            std::fs::write(directory.join("package.json"), "{}\n").unwrap();
            let (program, args) = build_command(&directory).expect("there is a build command");
            assert_eq!(program, "npm");
            assert_eq!(args, vec!["run".to_owned(), "build".to_owned()]);
        }

        #[test]
        fn a_command_line_is_split_into_the_program_and_its_arguments() {
            let (program, args) =
                split_command("cargo build --release").expect("the line is split");
            assert_eq!(program, "cargo");
            assert_eq!(args, vec!["build".to_owned(), "--release".to_owned()]);
        }

        #[test]
        fn what_is_in_quotes_is_one_argument() {
            let (program, args) =
                split_command("\"C:\\Program Files\\tool.exe\" --flag").expect("the line is split");
            assert_eq!(program, "C:\\Program Files\\tool.exe");
            assert_eq!(args, vec!["--flag".to_owned()]);

            let (program, args) =
                split_command("echo \"one argument\"").expect("the line is split");
            assert_eq!(program, "echo");
            assert_eq!(args, vec!["one argument".to_owned()]);
        }

        #[test]
        fn a_quote_that_is_not_closed_is_said_out_loud() {
            let error = split_command("echo \"one argument").expect_err("the line is wrong");
            assert!(error.contains("没关上"), "got {error}");
        }

        #[test]
        fn an_empty_command_has_no_program() {
            let error = split_command("   ").expect_err("there is no command");
            assert!(error.contains("空"), "got {error}");
        }
    }
}

pub(crate) mod problem_matcher {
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

    use crate::tasks_json::MatcherSpec;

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
    #[derive(Debug)]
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
    #[derive(Debug)]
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
            let default_severity = value["severity"].as_str().and_then(Severity::of_a_word);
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
            "$rustc" => (
                "rust",
                vec![
                    ("$rustc-message", PatternSpec::RustcMessage),
                    ("$rustc-place", PatternSpec::RustcPlace),
                ],
            ),
            "$gcc" => ("gcc", vec![("$gcc", PatternSpec::Gcc)]),
            "$tsc" => ("ts", vec![("$tsc", PatternSpec::Tsc)]),
            "$eslint-compact" => (
                "eslint",
                vec![("$eslint-compact", PatternSpec::EslintCompact)],
            ),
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
                r"^\s*-->\s*(.+?):(\d+)(?::(\d+))?\s*$",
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
                r"^(.+?):(\d+)(?::(\d+))?:\s+(fatal error|error|warning|note):\s+(.*)$",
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
                r"^(.+?)\((\d+),(\d+)\):\s+(error|warning|info)\s+(.*)$",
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
                r"^([^:]*: )?(.+?):(\d+)(:(\d+))?: (.*)$",
                Some(2),
                Some(3),
                Some(5),
                None,
                None,
                Some(6),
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
            assert_eq!(
                problem.column, 1,
                "a place without a column is in the first one"
            );
        }

        #[test]
        fn a_line_that_is_not_a_problem_is_skipped() {
            let mut matcher = rustc(Path::new("C:/work"));
            assert_eq!(matcher.feed("   Compiling foo v0.1.0"), None);
            assert_eq!(
                matcher.feed("    Finished dev [unoptimized] target(s)"),
                None
            );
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
            assert_eq!(matcher.feed("./src/a.js"), None);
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
            let error =
                Matcher::named("$nope", Path::new(".")).expect_err("there is no such matcher");
            assert!(error.contains("$nope"), "got {error}");
        }
    }
}
