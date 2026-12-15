// The debug behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// Sets the debug adapter to use.
    ///
    /// Without this, there is no debugger: the editor says so when a
    /// session is asked for.
    pub fn set_debug_adapter(&mut self, adapter: AdapterConfig) {
        self.debug_state.debug_adapter = Some(adapter);
    }

    /// Gives the breakpoints of a file new places.
    ///
    /// The anchors of a file that was closed died with its buffer; when the
    /// file is opened again, its breakpoints get new ones, and they follow
    /// the text from then on.
    pub(crate) fn track_the_breakpoints_of_the_pane(&mut self, pane: usize) {
        let Some(uri) = self.uri_of_a_pane(pane) else {
            return;
        };
        let lines = self.debug_state.breakpoints.lines_of(&uri);
        self.debug_state.breakpoints.forget_the_places(&uri);
        for line in lines {
            let anchor = {
                let editor = &mut self.panes[pane].editor;
                let offset = editor
                    .buffer()
                    .line_range(line.saturating_sub(1) as usize)
                    .start;
                editor.buffer_mut().anchor(offset, Bias::Right)
            };
            self.debug_state.breakpoints.remember(&uri, line, anchor);
        }
    }

    /// Puts a breakpoint on a line of the file that is open, or takes it away.
    pub(crate) fn toggle_breakpoint_at(&mut self, line: u32) {
        let Some(uri) = self.uri_of_the_open_file() else {
            self.status = Some("没有打开的文件，断点放不了".to_owned());
            return;
        };
        let there = self.debug_state.breakpoints.toggle(&uri, line);
        self.status = Some(if there {
            format!("第 {line} 行有了断点")
        } else {
            format!("第 {line} 行的断点去掉了")
        });
    }

    /// Handles a click in the panel of the debugger.
    ///
    /// A click on a frame of the stack picks that frame: the variables that
    /// are shown are the ones of the frame that is picked, and an
    /// expression is asked about in it.
    ///
    /// Two clicks in a row on the same frame take the person to the place of
    /// that frame in the code.
    ///
    /// Returns whether the click was on a frame: a click that was not is
    /// none of the panel's business.
    pub(crate) fn press_the_debug_panel(&mut self, cursor: Point, size: Size) -> bool {
        if self.visible_bottom_tab() != Some(BottomTab::DebugConsole)
            || self.debug_state.console.is_some()
        {
            // The panel of the task is drawn over the panel of the
            // debugger: the click is not on a frame.
            return false;
        }
        let Some(debug) = self.debug_state.debug.as_ref() else {
            return false;
        };
        if debug.state != DebugState::Stopped {
            return false;
        }
        let frames = debug.frames.len();
        let body = bottom_panel::content(self.window_layout(size).bottom_panel);
        let Some(index) = debug::frame_in_panel(cursor, body, frames) else {
            // The click was not on a frame: it may be on a variable, and a
            // variable that has parts is opened by clicking on it.
            return self.press_the_debug_variable(cursor, body);
        };
        // Two clicks in a row on the same frame are a double click.
        let now = Instant::now();
        let twice = self.debug_state.last_frame_click.is_some_and(|(last, at)| {
            last == index && now.duration_since(at) < Duration::from_millis(500)
        });
        self.debug_state.last_frame_click = Some((index, now));
        if twice {
            self.jump_to_the_frame(index);
            return true;
        }
        let Some(debug) = self.debug_state.debug.as_mut() else {
            return false;
        };
        if debug.select_frame(index) {
            self.status = Some(format!("挑了第 {} 帧", index + 1));
        }
        true
    }

    /// Opens the parts of a variable when the person clicks on it.
    ///
    /// A variable that has parts is asked about once: the parts are kept
    /// until the program walks on. A variable without parts says so, rather
    /// than doing nothing under the finger of the person.
    pub(crate) fn press_the_debug_variable(&mut self, cursor: Point, body: Rect) -> bool {
        let Some(debug) = self.debug_state.debug.as_ref() else {
            return false;
        };
        let rows = debug::rows_of_variables(&debug.variables, &debug.children);
        let Some(index) = debug::variable_in_panel(cursor, body, rows.len()) else {
            return false;
        };
        let Some((variable, _)) = rows.get(index) else {
            return false;
        };
        let name = variable.name.clone();
        let reference = variable.variables_reference;
        let has_parts = variable.has_children();
        let shown = debug.children_are_shown(reference);
        if !has_parts {
            self.status = Some(format!("{name} 没有下一层"));
            return true;
        }
        if shown {
            self.status = Some(format!("{name} 的下一层已经在了"));
            return true;
        }
        let Some(debug) = self.debug_state.debug.as_mut() else {
            return false;
        };
        match debug.ask_for_children(reference) {
            Ok(()) => self.status = Some(format!("正在读 {name} 的下一层")),
            Err(error) => self.status = Some(format!("{name} 的下一层读不到：{error}")),
        }
        true
    }

    /// The breakpoints of a file, as they are drawn in its margin.
    pub(crate) fn breakpoint_marks_of(&self, uri: &str) -> Vec<BreakpointMark> {
        let conditions = self.debug_state.breakpoints.conditions_of(uri);
        self.debug_state
            .breakpoints
            .lines_of(uri)
            .into_iter()
            .map(|line| BreakpointMark {
                line,
                conditional: conditions.contains_key(&line),
                hit_count: self.debug_state.breakpoints.hit_count_of(uri, line),
            })
            .collect()
    }

    /// Asks the agent why the program stopped where it stopped.
    pub(crate) fn ask_about_the_debug_stop(&mut self) {
        let Some(debug) = self.debug_state.debug.as_ref() else {
            self.refuse("现在没有调试会话");
            return;
        };
        if debug.state != debug::DebugState::Stopped {
            self.refuse("程序没有停住");
            return;
        }
        let place = debug.frame.clone().unwrap_or_else(|| debug.program.clone());
        let frames: Vec<String> = debug
            .frames
            .iter()
            .take(20)
            .map(|frame| {
                let file = frame
                    .source
                    .as_ref()
                    .and_then(|source| source.path.as_ref())
                    .map(|path| {
                        std::path::Path::new(path)
                            .file_name()
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.clone())
                    })
                    .unwrap_or_default();
                format!(
                    "#{} {} at {}{}",
                    frame.id,
                    frame.name,
                    file,
                    frame
                        .line
                        .map(|line| format!(":{line}"))
                        .unwrap_or_default()
                )
            })
            .collect();
        let output = ai_ask::the_tail(&debug.output, ai_ask::DEBUG_OUTPUT_LINES);
        let question = ai_ask::about_the_debug_stop(&place, &frames, &output);
        self.ask_the_agent_about(question);
    }

    /// Gives the keyboard back to the editor.
    ///
    /// The terminal has the keyboard while it is the one being typed into.
    /// A panel or a box that opens takes the keyboard: what is typed after
    /// that goes into the panel, not into the terminal.
    pub(crate) fn take_the_keyboard_from_the_terminal(&mut self) {
        self.tasks_state.terminal_has_focus = false;
        self.layout_state.console_has_focus = false;
    }

    /// Handles the keys of the box that asks for an expression.
    ///
    /// Ctrl+Shift+E opens the box. While the box is open it takes every
    /// key: an expression that is typed into the document is not an
    /// expression.
    pub(crate) fn handle_debug_expression_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut box_) = self.debug_state.debug_expression.take() else {
            // The box is not open: Ctrl+Shift+E opens it.
            // A panel that takes every key does not open over another one.
            if self.a_modal_is_open() {
                return false;
            }
            if !(self.modifiers.control_key() && self.modifiers.shift_key()) {
                return false;
            }
            let Some(letter) = key_letter(key) else {
                return false;
            };
            if !letter.eq_ignore_ascii_case(&'e') {
                return false;
            }
            self.ask_for_an_expression();
            return true;
        };

        // Whether the box stays open.
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("没求值".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::Enter) => {
                keep = false;
                self.evaluate_the_expression(box_.text());
            }
            _ => {
                box_.handle_key(key, text, self.modifiers.control_key());
            }
        }
        if keep {
            self.debug_state.debug_expression = Some(box_);
        }
        true
    }

    /// Asks for an expression to be worked out.
    ///
    /// The expression is in the language of the program: the adapter is the
    /// one that knows it. The program has to be stopped, because an
    /// expression is asked about in a frame, and there is no frame while the
    /// program runs.
    pub(crate) fn ask_for_an_expression(&mut self) {
        let Some(debug) = self.debug_state.debug.as_ref() else {
            self.status = Some("没有调试会话，没法求值".to_owned());
            return;
        };
        if debug.state != DebugState::Stopped {
            self.status = Some("程序在跑，停下来才能求值".to_owned());
            return;
        }
        if debug.frame_id.is_none() {
            self.status = Some("还没有拿到栈帧，等一等再求值".to_owned());
            return;
        }
        self.take_the_keyboard_from_the_terminal();
        self.debug_state.debug_expression = Some(CommandBox::titled("求值"));
        self.status = Some("写表达式，回车求值，Esc 取消".to_owned());
    }

    /// Asks the adapter what the expression is worth.
    ///
    /// The answer comes later, on the thread of the adapter: the panel says
    /// it when it arrives.
    pub(crate) fn evaluate_the_expression(&mut self, expression: &str) {
        let expression = expression.trim();
        if expression.is_empty() {
            self.status = Some("表达式不能是空的".to_owned());
            return;
        }
        let Some(debug) = self.debug_state.debug.as_mut() else {
            self.status = Some("没有调试会话，没法求值".to_owned());
            return;
        };
        let Some(frame_id) = debug.frame_id else {
            self.status = Some("还没有栈帧，没法求值".to_owned());
            return;
        };
        // The expression is kept: the answer does not carry it, and the
        // answer has to be said with what was asked.
        debug.evaluating.push(expression.to_owned());
        if let Err(error) = debug.client.evaluate(expression, frame_id) {
            debug.evaluating.pop();
            debug.push_output(&format!("{expression} 求不了：{error}"));
            return;
        }
        self.status = Some(format!("求值：{expression}"));
    }

    /// Starts the program over.
    ///
    /// The adapter decides what that means: some of them start the program
    /// again, some of them say that they cannot, and that is said out
    /// loud.
    pub(crate) fn restart_the_debug_session(&mut self) {
        let Some(debug) = self.debug_state.debug.as_mut() else {
            self.status = Some("没有调试会话，没法重新开始".to_owned());
            return;
        };
        match debug.restart() {
            Ok(()) => self.status = Some("重新开始".to_owned()),
            Err(error) => {
                let error = error.to_string();
                if let Some(debug) = self.debug_state.debug.as_mut() {
                    debug.push_output(&format!("重新开始不了：{error}"));
                }
                self.status = Some(format!("重新开始不了：{error}"));
            }
        }
    }

    /// Handles the keys of the boxes of the debugger.
    ///
    /// There are three of them: the one that asks for an expression to be
    /// worked out, the one that asks for a function to stop in, and the one
    /// that asks for an expression to watch. Each of them takes every key
    /// while it is open: a word that is typed into the document behind a
    /// box is not a word for the box.
    pub(crate) fn handle_debug_box_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        if self.debug_state.function_box.is_some() {
            return self.handle_the_function_box_key(key, text);
        }
        if self.debug_state.watch_box.is_some() {
            return self.handle_the_watch_box_key(key, text);
        }
        self.handle_debug_expression_key(key, text)
    }

    /// Handles the keys of the box that asks for a function to stop in.
    pub(crate) fn handle_the_function_box_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut box_) = self.debug_state.function_box.take() else {
            return false;
        };
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("没放函数断点".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::Enter) => {
                keep = false;
                let name = box_.text().to_owned();
                self.add_the_function(&name);
            }
            _ => {
                box_.handle_key(key, text, self.modifiers.control_key());
            }
        }
        if keep {
            self.debug_state.function_box = Some(box_);
        }
        true
    }

    /// Handles the keys of the box that asks for an expression to watch.
    pub(crate) fn handle_the_watch_box_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut box_) = self.debug_state.watch_box.take() else {
            return false;
        };
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("没监视".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::Enter) => {
                keep = false;
                let expression = box_.text().to_owned();
                self.add_the_watch(&expression);
            }
            _ => {
                box_.handle_key(key, text, self.modifiers.control_key());
            }
        }
        if keep {
            self.debug_state.watch_box = Some(box_);
        }
        true
    }

    /// Turns one of the exceptions on or off.
    ///
    /// The name is the one the adapter gave: the editor does not make them
    /// up, and a name the adapter does not know is said out loud.
    pub(crate) fn toggle_the_exception(&mut self, filter: &str) {
        let Some(debug) = self.debug_state.debug.as_mut() else {
            self.status = Some("没有调试会话".to_owned());
            return;
        };
        if !debug.toggle_the_exception(filter) {
            self.status = Some(format!("适配器不认识这个异常：{filter}"));
            return;
        }
        self.status = Some(if debug.the_exception_is_on(filter) {
            format!("碰到 {filter} 就停")
        } else {
            format!("碰到 {filter} 不停")
        });
    }

    /// Asks for the name of a function the program is to stop in.
    pub(crate) fn ask_for_a_function(&mut self) {
        if self.debug_state.debug.is_none() {
            self.status = Some("没有调试会话，没法放函数断点".to_owned());
            return;
        }
        if self.a_modal_is_open() {
            self.status = Some("有个面板开着，先把它关掉".to_owned());
            return;
        }
        self.take_the_keyboard_from_the_terminal();
        self.debug_state.function_box = Some(CommandBox::titled("函数断点"));
        self.status = Some("写函数名，回车放上，Esc 取消".to_owned());
    }

    /// Puts the function the person named on the list.
    pub(crate) fn add_the_function(&mut self, name: &str) {
        let Some(debug) = self.debug_state.debug.as_mut() else {
            self.status = Some("没有调试会话，没法放函数断点".to_owned());
            return;
        };
        if debug.add_the_function(name) {
            self.status = Some(format!("在 {name} 停下来"));
        } else {
            self.status = Some(format!("{name} 已经放上了"));
        }
    }

    /// Takes a function the program was to stop in away.
    pub(crate) fn forget_the_function(&mut self, name: &str) {
        let Some(debug) = self.debug_state.debug.as_mut() else {
            return;
        };
        if debug.forget_the_function(name) {
            self.status = Some(format!("{name} 不再停了"));
        }
    }

    /// Asks for an expression to watch.
    pub(crate) fn ask_for_a_watch(&mut self) {
        if self.debug_state.debug.is_none() {
            self.status = Some("没有调试会话，没法监视".to_owned());
            return;
        }
        if self.a_modal_is_open() {
            self.status = Some("有个面板开着，先把它关掉".to_owned());
            return;
        }
        self.take_the_keyboard_from_the_terminal();
        self.debug_state.watch_box = Some(CommandBox::titled("监视"));
        self.status = Some("写表达式，回车看着它，Esc 取消".to_owned());
    }

    /// Starts watching the expression the person named.
    pub(crate) fn add_the_watch(&mut self, expression: &str) {
        let expression = expression.trim();
        if expression.is_empty() {
            self.status = Some("表达式不能是空的".to_owned());
            return;
        }
        let Some(debug) = self.debug_state.debug.as_mut() else {
            self.status = Some("没有调试会话，没法监视".to_owned());
            return;
        };
        if !debug.watch(expression) {
            self.status = Some(format!("{expression} 已经在看了"));
            return;
        }
        // The worth of the expression is asked for right away: a person
        // who watches an expression wants to see what it is worth.
        debug.ask_the_watches();
        self.status = Some(format!("监视 {expression}"));
    }

    /// Stops watching an expression.
    pub(crate) fn forget_the_watch(&mut self, expression: &str) {
        let Some(debug) = self.debug_state.debug.as_mut() else {
            return;
        };
        if debug.forget_the_watch(expression) {
            self.status = Some(format!("不再监视 {expression}"));
        }
    }

    /// Opens the console of the debugger.
    ///
    /// The console needs a session: an expression is asked about in a frame,
    /// and there is no frame without one. Without a session the editor says
    /// so instead of opening an empty panel.
    pub(crate) fn open_console(&mut self) {
        if self.debug_state.debug.is_none() {
            self.select_bottom_tab(BottomTab::DebugConsole);
            self.layout_state.console_has_focus = false;
            self.status = Some("没有调试会话，启动调试后可输入表达式".to_owned());
            return;
        }
        self.debug_state.console.get_or_insert_with(Console::new);
        self.select_bottom_tab(BottomTab::DebugConsole);
        self.status = Some("写表达式，回车求值，Esc 返回编辑器".to_owned());
    }

    /// Handles the keys of the console.
    ///
    /// While the console is open it takes every key: a letter that is typed
    /// into it is not a letter of the document behind it.
    pub(crate) fn handle_console_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        if !self.console_receives_input() {
            return false;
        }
        if self.command_of_the_key(key).is_some() {
            self.layout_state.console_has_focus = false;
            return false;
        }
        let Some(mut console) = self.debug_state.console.take() else {
            return false;
        };
        match console.handle_key(key, text, self.modifiers.control_key()) {
            ConsoleCommand::None => {
                self.debug_state.console = Some(console);
            }
            ConsoleCommand::Close => {
                if self.layout_state.bottom_tab.is_some() {
                    self.debug_state.console = Some(console);
                    self.layout_state.console_has_focus = false;
                    self.status = Some("键盘已返回编辑器".to_owned());
                } else {
                    self.debug_state.completions_asked = None;
                    self.status = Some("控制台关掉了".to_owned());
                }
            }
            ConsoleCommand::Evaluate(expression) => {
                self.debug_state.console = Some(console);
                self.evaluate_the_expression(&expression);
            }
            ConsoleCommand::AskForCompletions { text, column } => {
                self.debug_state.console = Some(console);
                self.ask_for_the_names(&text, column);
            }
        }
        true
    }

    /// Asks the adapter what names it offers for the text of the console.
    ///
    /// The names that are in scope are the adapter's business: it is the one
    /// that knows the language of the program.
    ///
    /// One question at a time: a second one would come back after the first,
    /// and the first answer is about a text that is not there any more. The
    /// question that is on its way is asked again when it comes back and the
    /// text has changed in the meantime.
    pub(crate) fn ask_for_the_names(&mut self, text: &str, column: u32) {
        let Some(debug) = self.debug_state.debug.as_mut() else {
            return;
        };
        // The names are the names of a frame, and there is no frame while the
        // program runs: there is nothing to ask about.
        if debug.state != DebugState::Stopped {
            // The question that was on its way is of no use now, and it must
            // not keep the next one from being asked.
            self.debug_state.completions_asked = None;
            return;
        }
        // One question at a time: a second one would come back after the
        // first, and the first answer is about a text that is not there any
        // more. The question that is on its way is asked again when it comes
        // back and the text has changed in the meantime.
        if self.debug_state.completions_asked.is_some() {
            return;
        }
        match debug.ask_for_completions(text, column) {
            Some(Ok(())) => self.debug_state.completions_asked = Some(text.to_owned()),
            Some(Err(error)) => self.status = Some(format!("补全问不了：{error}")),
            // There is no frame yet: the stack has not been read.
            None => {}
        }
    }

    /// Puts a breakpoint on the line of the caret, or takes it away.
    pub(crate) fn toggle_breakpoint(&mut self) {
        let Some(uri) = self.uri_of_the_open_file() else {
            self.status = Some("这个文件没有地址，断点放不了".to_owned());
            return;
        };
        let caret = self.panes[front_tab(&self.groups)].editor.caret().0;
        let line = self.panes[front_tab(&self.groups)]
            .editor
            .buffer()
            .line_of_offset(caret)
            + 1;
        if self.debug_state.breakpoints.toggle(&uri, line as u32) {
            // The place of the breakpoint is remembered, so that it follows
            // the text when the file changes above it.
            self.remember_the_place_of_the_breakpoint(&uri, line as u32);
            self.status = Some(format!(
                "第 {line} 行有了断点（{} 个）",
                self.debug_state.breakpoints.len()
            ));
        } else {
            self.forget_the_place_of_the_breakpoint(&uri, line as u32);
            let count = self.debug_state.breakpoints.len();
            self.status = Some(if count == 0 {
                "断点都撤了".to_owned()
            } else {
                format!("第 {line} 行的断点撤了（{count} 个）")
            });
        }
        // The adapter has to hear about it: a breakpoint it does not know
        // about is a breakpoint that does not stop the program.
        self.tell_the_adapter_about_the_breakpoints(&uri);
    }

    /// Asks about the breakpoint on the line of the caret.
    ///
    /// A condition says what has to be true for the program to stop at that
    /// line: `count > 3` stops the program only when the count is bigger
    /// than three. A hit condition says which time it stops there: `3` stops
    /// the program the third time it comes to that line. An empty answer is
    /// no answer: the breakpoint stops the program every time it comes to
    /// that line.
    pub(crate) fn ask_about_the_breakpoint(&mut self, question: BreakpointQuestion) {
        let Some(uri) = self.uri_of_the_open_file() else {
            self.status = Some("这个文件没有地址，断点放不了".to_owned());
            return;
        };
        let Some(line) = self.the_line_of_the_caret() else {
            self.status = Some("光标不在哪一行，断点放不了".to_owned());
            return;
        };
        if !self.debug_state.breakpoints.lines_of(&uri).contains(&line) {
            self.status = Some(format!("第 {line} 行还没有断点（F9 先放一个）"));
            return;
        }
        let mut box_ = CommandBox::titled(question.title());
        // The answer that is there is put in the box: an answer is changed
        // by writing it again, not by writing it from nothing.
        let there = match question {
            BreakpointQuestion::Condition => self.debug_state.breakpoints.condition_of(&uri, line),
            BreakpointQuestion::HitCondition => {
                self.debug_state.breakpoints.hit_condition_of(&uri, line)
            }
            BreakpointQuestion::LogMessage => {
                self.debug_state.breakpoints.log_message_of(&uri, line)
            }
        };
        if let Some(text) = there {
            box_.set_text(text);
        }
        self.take_the_keyboard_from_the_terminal();
        self.debug_state.breakpoint_box = Some(box_);
        self.debug_state.breakpoint_box_line = Some(line);
        self.debug_state.breakpoint_question = question;
        self.status = Some(question.says().to_owned());
    }

    /// Handles the keys of the box that asks about a breakpoint.
    ///
    /// Ctrl+F9 opens the box for the condition, Ctrl+Shift+F9 for the hit
    /// condition. While the box is open it takes every key: an answer that
    /// is typed into the document is not an answer.
    pub(crate) fn handle_breakpoint_box_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut box_) = self.debug_state.breakpoint_box.take() else {
            // The box is not open: the keys open it.
            // A panel that takes every key does not open over another one.
            if self.a_modal_is_open() {
                return false;
            }
            if !matches!(key, Key::Named(NamedKey::F9)) {
                return false;
            }
            if !self.modifiers.control_key() {
                return false;
            }
            // Ctrl+F9 asks for the condition, Ctrl+Shift+F9 for the hit
            // condition, Ctrl+Alt+F9 for the message: the shift and the
            // alt are other questions.
            let question = if self.modifiers.alt_key() {
                BreakpointQuestion::LogMessage
            } else if self.modifiers.shift_key() {
                BreakpointQuestion::HitCondition
            } else {
                BreakpointQuestion::Condition
            };
            self.ask_about_the_breakpoint(question);
            return true;
        };

        // Whether the box stays open.
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("没改".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::Enter) => {
                keep = false;
                self.set_what_the_breakpoint_answers_to(box_.text());
            }
            _ => {
                box_.handle_key(key, text, self.modifiers.control_key());
            }
        }
        if keep {
            self.debug_state.breakpoint_box = Some(box_);
        } else {
            self.debug_state.breakpoint_box_line = None;
        }
        true
    }

    /// Remembers what was written in the box.
    ///
    /// An empty answer takes the answer away: the breakpoint stops the
    /// program every time it comes to that line again.
    pub(crate) fn set_what_the_breakpoint_answers_to(&mut self, answer: &str) {
        let Some(uri) = self.uri_of_the_open_file() else {
            self.status = Some("这个文件没有地址，断点放不了".to_owned());
            return;
        };
        let Some(line) = self.debug_state.breakpoint_box_line.take() else {
            self.status = Some("不知道是哪个断点，没记住".to_owned());
            return;
        };
        let question = self.debug_state.breakpoint_question;
        let answer = answer.trim();
        match question {
            BreakpointQuestion::Condition => {
                if answer.is_empty() {
                    self.debug_state.breakpoints.set_condition(&uri, line, None);
                    self.status = Some(format!("第 {line} 行的条件去掉了，每次都停"));
                } else {
                    self.debug_state
                        .breakpoints
                        .set_condition(&uri, line, Some(answer));
                    self.status = Some(format!("第 {line} 行的条件：{answer}"));
                }
            }
            BreakpointQuestion::HitCondition => {
                if answer.is_empty() {
                    self.debug_state
                        .breakpoints
                        .set_hit_condition(&uri, line, None);
                    self.status = Some(format!("第 {line} 行每次都停了"));
                } else {
                    self.debug_state
                        .breakpoints
                        .set_hit_condition(&uri, line, Some(answer));
                    self.status = Some(format!("第 {line} 行第 {answer} 次命中才停"));
                }
            }
            BreakpointQuestion::LogMessage => {
                if answer.is_empty() {
                    self.debug_state
                        .breakpoints
                        .set_log_message(&uri, line, None);
                    self.status = Some(format!("第 {line} 行不再记日志，每次都停"));
                } else {
                    self.debug_state
                        .breakpoints
                        .set_log_message(&uri, line, Some(answer));
                    self.status = Some(format!("第 {line} 行记日志：{answer}"));
                }
            }
        }
        // The adapter has to hear about it: an answer it does not know
        // about is an answer that is not worked out.
        self.tell_the_adapter_about_the_breakpoints(&uri);
    }

    /// Remembers where the breakpoint of a line is.    ///
    /// The place is an anchor in the buffer of the file: it follows the text
    /// when the file changes.
    pub(crate) fn remember_the_place_of_the_breakpoint(&mut self, uri: &str, line: u32) {
        let anchor = {
            let editor = &mut self.panes[front_tab(&self.groups)].editor;
            let offset = editor
                .buffer()
                .line_range(line.saturating_sub(1) as usize)
                .start;
            editor.buffer_mut().anchor(offset, Bias::Right)
        };
        self.debug_state.breakpoints.remember(uri, line, anchor);
    }

    /// Forgets where the breakpoint of a line was.
    pub(crate) fn forget_the_place_of_the_breakpoint(&mut self, uri: &str, line: u32) {
        if let Some(anchor) = self.debug_state.breakpoints.forget(uri, line) {
            self.panes[front_tab(&self.groups)]
                .editor
                .buffer_mut()
                .release_anchor(&anchor);
        }
    }

    /// Tells the adapter where the breakpoints of a file are.
    ///
    /// The adapter only stops the program where it was told to: a breakpoint
    /// it does not know about is a breakpoint that does not stop anything.
    /// The conditions go with them: a condition the adapter does not know
    /// about is a condition that is not worked out.
    pub(crate) fn tell_the_adapter_about_the_breakpoints(&mut self, uri: &str) {
        let Some(debug) = self.debug_state.debug.as_mut() else {
            return;
        };
        let breakpoints = self.debug_state.breakpoints.with_conditions_of(uri);
        debug.tell_about_the_breakpoints(uri, &breakpoints);
    }

    /// Moves the breakpoints of the open files to the lines the text is on.
    ///
    /// A breakpoint that was above a line that was added is on the line the
    /// text is on now: a breakpoint that kept its number would be on the
    /// wrong line.
    pub(crate) fn follow_the_breakpoints(&mut self) {
        for pane in 0..self.panes.len() {
            self.follow_the_breakpoints_of(pane);
        }
    }

    /// 开始一个调试会话。
    ///
    /// 跑的是哪个程序、带什么参数、在哪个目录里，是工程里的
    /// `.vscode/launch.json` 说的：第一个配置是 F5 跑的那个，其余的用
    /// `debug.pick` 按名字挑。工程里没有这个文件，就跑当前打开的文件，
    /// 和一直以来的做法一样。
    ///
    /// 已经有会话的时候呢：停在断点上的会话不算在跑，再要一次开始，
    /// 想要的是程序接着走，那就是继续；还在跑的会话才是拒绝。
    pub(crate) fn start_debug_session(&mut self) {
        // 停在断点上的会话已经起了，再按一次开始不是重新开始，而是让它
        // 接着跑：这个由 continue_debug 去做。
        let stopped = self
            .debug_state
            .debug
            .as_ref()
            .is_some_and(|debug| debug.state == DebugState::Stopped);
        if self.debug_state.debug.is_some() {
            if stopped {
                self.continue_debug();
            } else {
                self.status = Some("调试会话已经在跑了".to_owned());
            }
            return;
        }
        match self.the_launch_request() {
            Ok((request, name, notes)) => self.begin_debugging(request, &name, notes),
            Err(said) => self.status = Some(said),
        }
    }

    /// Starts the adapter for one request.
    ///
    /// The request comes from a configuration of the project, or from the file
    /// that is open when the project has none.
    pub(crate) fn begin_debugging(
        &mut self,
        request: mobius_dap::protocol::LaunchRequest,
        name: &str,
        notes: Vec<String>,
    ) {
        let config = match self.the_adapter_of(&request) {
            Ok(config) => config,
            Err(said) => {
                self.status = Some(said);
                return;
            }
        };
        let mut warning = Vec::new();
        if self.debug_state.breakpoints.is_empty() {
            warning.push("没有断点，程序不会停（按 F9 放一个）".to_owned());
        }
        warning.extend(notes);
        match Debugger::start_with(&config, request) {
            Ok(mut debugger) => {
                if let Some(wake) = self.background_wake() {
                    debugger.set_wake(wake);
                }
                self.debug_state.debug = Some(debugger);
                self.debug_state.console = None;
                self.select_bottom_tab(BottomTab::DebugConsole);
                // The counts are of the session: a new session starts the
                // counting again, even though the breakpoints are still there.
                self.debug_state.breakpoints.forget_the_hit_counts();
                // The question about the names is of the session before.
                self.debug_state.completions_asked = None;
                let mut said = format!("调试「{name}」起了，等适配器说准备好了");
                for line in &warning {
                    said.push_str(&format!("；{line}"));
                }
                self.status = Some(said);
            }
            Err(error) => {
                self.status = Some(format!("调试会话起不来：{error}"));
            }
        }
    }

    /// The adapter that is to debug the program.
    ///
    /// A configuration that names a kind (`type`) is debugged by the
    /// extension that brings a debugger of that kind — that is the way VS
    /// Code has it: the name in `launch.json` is the name of the debugger.
    /// A configuration that names no kind is debugged by the adapter the
    /// editor was given (`--dap`).
    ///
    /// A kind that no extension brings is **said out loud**: the program is
    /// not debugged by an adapter that is not there.
    pub(crate) fn the_adapter_of(
        &self,
        request: &mobius_dap::protocol::LaunchRequest,
    ) -> Result<AdapterConfig, String> {
        let Some(kind) = request.kind.as_deref() else {
            let Some(config) = self.debug_state.debug_adapter.clone() else {
                return Err("没有调试适配器（用 --dap <program> 点名）".to_owned());
            };
            return Ok(config);
        };
        let debuggers = extension_host::debuggers_of(&self.extensions_state.extensions);
        let Some(debugger) = debuggers
            .debuggers
            .iter()
            .find(|debugger| debugger.kind == kind)
        else {
            return Err(format!("没有扩展带来 type 是 {kind} 的调试器"));
        };
        Ok(debugger.the_adapter())
    }

    /// What the adapter is to be told when the program starts.
    ///
    /// The configurations of the project are read from
    /// `.vscode/launch.json`; the first one is used. A file that cannot be
    /// read is **said out loud** rather than silently replaced by the file
    /// that is open: a person who wrote a configuration wants to know that it
    /// did not take.
    pub(crate) fn the_launch_request(
        &self,
    ) -> Result<(mobius_dap::protocol::LaunchRequest, String, Vec<String>), String> {
        let pane = &self.panes[front_tab(&self.groups)];
        let Some(path) = pane
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            return Err("这个文件不属于任何工程，没有可以调试的程序".to_owned());
        };
        let Some(root) = self.the_root_of_the_project() else {
            return Err("找不到工程的根目录，读不到 launch.json".to_owned());
        };
        if let Some(loaded) = launch::load(&root) {
            if let Some(configuration) = loaded.configurations.first() {
                let request = configuration.request(&path, &root);
                return Ok((request, configuration.name.clone(), loaded.errors.clone()));
            }
            if !loaded.errors.is_empty() {
                return Err(loaded.errors.join("；"));
            }
            return Err(format!(
                "{} 里没有可以启动的配置",
                launch::path_in(&root).display()
            ));
        }
        // No launch.json: the file that is open, started in its own folder.
        let mut request =
            mobius_dap::protocol::LaunchRequest::new(debug::path_for_the_adapter(&path));
        if let Some(folder) = path.parent() {
            request.cwd = Some(debug::path_for_the_adapter(folder));
        }
        Ok((request, "当前文件".to_owned(), Vec::new()))
    }

    /// Asks which configuration of `launch.json` to run.
    ///
    /// The configurations are read from the project and shown as a list: the
    /// person picks one with the arrow keys, and the panel says what the
    /// program of each one is, so that two names that look alike are still
    /// told apart.
    pub(crate) fn open_launch_picker(&mut self) {
        let Some(root) = self.the_root_of_the_project() else {
            self.status = Some("还没有工程，读不到 launch.json".to_owned());
            return;
        };
        let Some(loaded) = launch::load(&root) else {
            self.status = Some(format!(
                "{} 不在了：写一个再挑配置",
                launch::path_in(&root).display()
            ));
            return;
        };
        if loaded.configurations.is_empty() {
            self.status = Some(if loaded.errors.is_empty() {
                format!("{} 里没有配置", launch::path_in(&root).display())
            } else {
                loaded.errors.join("；")
            });
            return;
        }
        self.take_the_keyboard_from_the_terminal();
        self.status = Some(format!(
            "↑↓ 挑配置（{}），Enter 开始调试，Esc 取消",
            launch::names(&loaded.configurations)
        ));
        self.debug_state.launch_picker = Some(launch::Picker::new(loaded.configurations));
    }

    /// Handles the keys of the list that asks which configuration to run.
    pub(crate) fn handle_launch_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        let Some(mut picker) = self.debug_state.launch_picker.take() else {
            return false;
        };
        match picker.handle_key(key) {
            launch::Pick::None => {
                self.debug_state.launch_picker = Some(picker);
            }
            launch::Pick::Close => {
                self.status = Some("没挑配置".to_owned());
            }
            launch::Pick::Start(_) => {
                if let Some(configuration) = picker.selected().cloned() {
                    self.start_the_configuration(configuration);
                }
            }
        }
        true
    }

    /// Starts one configuration of `launch.json`.
    pub(crate) fn start_the_configuration(&mut self, configuration: launch::Configuration) {
        let Some(root) = self.the_root_of_the_project() else {
            self.status = Some("还没有工程，读不到 launch.json".to_owned());
            return;
        };
        let Some(loaded) = launch::load(&root) else {
            self.status = Some(format!("{} 不在了", launch::path_in(&root).display()));
            return;
        };
        let Some(path) = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            self.status = Some("这个文件不属于任何工程，没有可以调试的程序".to_owned());
            return;
        };
        let request = configuration.request(&path, &root);
        let name = configuration.name.clone();
        self.begin_debugging(request, &name, loaded.errors);
    }

    /// Ends the debug session.
    pub(crate) fn stop_debug_session(&mut self) {
        let Some(mut debug) = self.debug_state.debug.take() else {
            self.status = Some("没有调试会话".to_owned());
            return;
        };
        let _ = debug.client.terminate();
        debug.client.shutdown();
        // The question that was on its way is of no use now.
        self.debug_state.completions_asked = None;
        self.layout_state.console_has_focus = false;
        self.status = Some("调试结束了".to_owned());
    }

    /// Walks the program one step.
    ///
    /// The command table is the one that asks for a step: the keys of the
    /// debugger are not hardcoded here anymore.
    pub(crate) fn step_debug(&mut self, step: DebugStep) {
        let message = match self.debug_state.debug.as_ref() {
            None => Some("没有调试会话".to_owned()),
            Some(debug) if debug.state != DebugState::Stopped => {
                Some("程序没有停住，不能单步".to_owned())
            }
            Some(debug) => {
                let thread_id = debug.thread_id;
                let result = match step {
                    DebugStep::Over => debug.client.next(thread_id),
                    DebugStep::In => debug.client.step_in(thread_id),
                    DebugStep::Out => debug.client.step_out(thread_id),
                };
                match result {
                    Ok(()) => Some("走一步".to_owned()),
                    Err(error) => Some(format!("走不了：{error}")),
                }
            }
        };
        if let Some(message) = message {
            self.status = Some(message);
        }
    }

    /// 让程序继续跑下去。
    ///
    /// 程序得先停住才谈得上继续：还在跑的程序没有什么可继续的，没有会话
    /// 的时候也一样。编辑器把这两种话说出来，而不是让人等一个不会来的
    /// 反应。
    pub(crate) fn continue_debug(&mut self) {
        let message = match self.debug_state.debug.as_ref() {
            None => Some("没有调试会话".to_owned()),
            Some(debug) if debug.state != DebugState::Stopped => {
                Some("程序没有停住，不能继续".to_owned())
            }
            Some(debug) => {
                let thread_id = debug.thread_id;
                match debug.client.continue_(thread_id) {
                    Ok(()) => Some("继续跑".to_owned()),
                    Err(error) => Some(format!("继续不了：{error}")),
                }
            }
        };
        if let Some(message) = message {
            self.status = Some(message);
        }
    }

    /// Collects what the adapter has said.
    ///
    /// The adapter talks on a thread of its own, so what it says is
    /// collected once per frame, the way the output of the task is.
    ///
    /// The session itself is in the debug component: this only hands it the
    /// breakpoints of the editor.
    pub(crate) fn pump_debug(&mut self) -> bool {
        if self.debug_state.debug.is_none() {
            return false;
        }
        // The breakpoints are read before the session is borrowed: the
        // session hands them to the adapter when it says it is ready.
        let breakpoints = self.debug_state.breakpoints.all_with_conditions();
        let (changed, answers) = {
            let Some(debug) = self.debug_state.debug.as_mut() else {
                return false;
            };
            let changed = debug.pump(&breakpoints);
            // The session counts the hits: the adapter says which breakpoints the
            // program stopped at, and the session keeps the count of each of them.
            // The counts are put where the window can show them.
            let counts: Vec<(String, u32, u64)> = debug
                .hit_counts()
                .iter()
                .map(|((path, line), count)| (path.clone(), *line, *count))
                .collect();
            for (path, line, count) in counts {
                let uri = mobius_lsp::protocol::file_uri(std::path::Path::new(&path));
                self.debug_state
                    .breakpoints
                    .set_hit_count(&uri, line, count);
            }
            (changed, debug.drain_completions())
        };
        // The names the adapter offered for the console.
        self.take_the_names(answers);
        changed
    }

    /// Puts the names the adapter offered into the console.
    ///
    /// The answer is about the text that was typed when it was asked for.
    /// Another text now means the answer is of no use: it is thrown away, and
    /// the new text is asked about.
    pub(crate) fn take_the_names(&mut self, answers: Vec<Result<Vec<CompletionItem>, DapError>>) {
        if answers.is_empty() {
            return;
        }
        let asked = self.debug_state.completions_asked.take();
        for answer in answers {
            match answer {
                Ok(names) => {
                    let current = self
                        .debug_state
                        .console
                        .as_ref()
                        .map(|console| console.input().field().text().to_owned());
                    if current.as_deref() == asked.as_deref() {
                        if let Some(console) = self.debug_state.console.as_mut() {
                            console.set_suggestions(names);
                        }
                        continue;
                    }
                    // The text is another one now: the names that were asked
                    // for are of no use, and the new text is asked about.
                    let again = self
                        .debug_state
                        .console
                        .as_ref()
                        .and_then(|console| console.what_to_ask());
                    match again {
                        Some((text, column)) => self.ask_for_the_names(&text, column),
                        None => {
                            if let Some(console) = self.debug_state.console.as_mut() {
                                console.close_suggestions();
                            }
                        }
                    }
                }
                // The adapter said no: the reason is said out loud, or the
                // person waits for names that are not coming.
                Err(error) => self.status = Some(format!("补全问不了：{error}")),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一个有名字的键。
    fn named(key: NamedKey) -> Key<&'static str> {
        Key::Named(key)
    }

    /// 没有会话的时候，继续是没有地方可去的，编辑器要把话说出来。
    #[test]
    fn a_continue_without_a_session_says_so() {
        let mut app = NativeApplication::new(None).expect("the application starts");
        app.continue_debug();

        let status = app.status.clone().expect("the editor says something");
        assert!(status.contains("没有调试会话"), "the status is {status}");
    }

    /// 单步的键归命令表管了：调试器不再拿它们，Shift+F11 也是。
    #[test]
    fn the_stepping_keys_are_not_taken_anymore() {
        let app = NativeApplication::new(None).expect("the application starts");

        // F10 是单步跳过，F11 是单步进去：它们是命令表里的命令，不再是调试器
        // 写死的键。F8 让给了「跳到下一个问题」，那才是 VS Code 给它的键。
        assert_eq!(
            app.command_of_the_key(&named(NamedKey::F10)),
            Some("debug.stepOver".to_owned())
        );
        assert_eq!(
            app.command_of_the_key(&named(NamedKey::F11)),
            Some("debug.stepInto".to_owned())
        );
    }
}
