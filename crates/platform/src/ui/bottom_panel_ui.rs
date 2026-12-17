pub(crate) mod bottom_panel {
    use mobius_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
    use mobius_ui::button::ButtonAlignment;

    use crate::theme::Palette;

    pub const HEADER: f32 = 30.0;

    /// The height of the row of the terminals, when there is more than one.
    pub const TERMINAL_ROW: f32 = 22.0;

    /// The width of one terminal of the row of the terminals.
    ///
    /// The width is the same for every one of them: the row is a row of
    /// buttons, and the person has to be able to aim at them.
    pub const TERMINAL_TAB: f32 = 118.0;

    /// Where the terminal with that number is, in the row of the terminals.
    ///
    /// The row sits on the right of the panel: the title of the panel is on
    /// the left, and it is the first thing that is read.
    pub fn the_terminal_tab(panel: Rect, number: usize, total: usize) -> Rect {
        let x = panel.max_x() - 12.0 - (total.saturating_sub(number) as f32) * TERMINAL_TAB;
        Rect::new(x, panel.origin.y + 6.0, TERMINAL_TAB, 20.0)
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Tab {
        Problems,
        Output,
        Terminal,
        DebugConsole,
    }

    const TABS: [Tab; 4] = [Tab::Problems, Tab::Output, Tab::Terminal, Tab::DebugConsole];

    pub struct Preferences {
        pub tab: Tab,
        pub hidden: bool,
        pub height: Option<f32>,
    }

    impl Preferences {
        pub fn parse(data: &[u8]) -> Option<Self> {
            let value: serde_json::Value = serde_json::from_slice(data).ok()?;
            let tab = TABS
                .into_iter()
                .find(|tab| Some(tab.id()) == value["tab"].as_str())?;
            Some(Self {
                tab,
                hidden: value["hidden"].as_bool().unwrap_or(false),
                height: value["height"]
                    .as_f64()
                    .map(|height| height as f32)
                    .filter(|height| height.is_finite() && *height >= 100.0),
            })
        }

        pub fn to_json(&self) -> String {
            serde_json::json!({"tab": self.tab.id(), "hidden": self.hidden, "height": self.height})
                .to_string()
        }
    }

    impl Tab {
        fn id(self) -> &'static str {
            match self {
                Self::Problems => "problems",
                Self::Output => "output",
                Self::Terminal => "terminal",
                Self::DebugConsole => "debug_console",
            }
        }

        pub fn label(self) -> &'static str {
            match self {
                Self::Problems => "问题",
                Self::Output => "输出",
                Self::Terminal => "终端",
                Self::DebugConsole => "调试控制台",
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Action {
        Select(Tab),
        Hide,
    }

    fn buttons(panel: Rect) -> impl Iterator<Item = (Action, Rect)> {
        let close = panel.size.width.min(32.0);
        let widths = [54.0, 54.0, 58.0, 94.0];
        let scale = ((panel.size.width - close) / widths.iter().sum::<f32>()).min(1.0);
        let mut x = panel.origin.x;
        TABS.into_iter()
            .enumerate()
            .map(move |(index, tab)| {
                let width = widths[index] * scale;
                let rect = Rect::new(x, panel.origin.y, width, HEADER);
                x += width;
                (Action::Select(tab), rect)
            })
            .chain(std::iter::once((
                Action::Hide,
                Rect::new(panel.max_x() - close, panel.origin.y, close, HEADER),
            )))
    }

    pub fn hit(panel: Rect, point: Point) -> Option<Action> {
        buttons(panel)
            .find_map(|(action, rect)| crate::button_ui::hit(rect, point).then_some(action))
    }

    pub fn content(panel: Rect) -> Rect {
        Rect::new(
            panel.origin.x,
            panel.origin.y + HEADER,
            panel.size.width,
            (panel.size.height - HEADER).max(0.0),
        )
    }

    pub fn draw(
        scene: &mut FrameScene,
        panel: Rect,
        active: Tab,
        problems: usize,
        theme: &Palette,
    ) {
        let header = Rect::new(panel.origin.x, panel.origin.y, panel.size.width, HEADER);
        // The ground of the strip of tabs.
        scene.push_quad(header, theme.window.widget_background, header);
        scene.push_quad(
            Rect::new(header.origin.x, header.origin.y, header.size.width, 1.0),
            theme.window.panel_border,
            header,
        );
        for (action, rect) in buttons(panel) {
            let selected = action == Action::Select(active);
            if selected {
                // The line of the accent under the tab that is picked.
                scene.push_quad(
                    Rect::new(rect.origin.x, rect.max_y() - 2.0, rect.size.width, 2.0),
                    theme.window.focus_border,
                    header,
                );
            }
            let label = match action {
                Action::Select(Tab::Problems) if problems > 0 => format!("问题 {problems}"),
                Action::Select(tab) => tab.label().to_owned(),
                Action::Hide => {
                    let button = crate::button_ui::layout(
                        rect,
                        [0.0; 2],
                        Some([16.0, 16.0]),
                        [0.0; 2],
                        0.0,
                        ButtonAlignment::Center,
                    );
                    crate::icons::draw(
                        scene,
                        rect,
                        crate::button_ui::rect(
                            button.icon_bounds().expect("the hide button has an icon"),
                        ),
                        crate::icons::Icon::Close,
                        theme.window.text_muted,
                    );
                    continue;
                }
            };
            let button = crate::button_ui::layout(
                rect,
                [(rect.size.width - 10.0).max(1.0), 18.0],
                None,
                [7.0, 6.0],
                0.0,
                ButtonAlignment::Start,
            );
            scene.push_text(
                label,
                crate::button_ui::rect(button.label_bounds()),
                TextStyle {
                    clip: rect,
                    color: if selected {
                        theme.window.text_strong
                    } else {
                        theme.window.text_muted
                    },
                    font_size: 12.0,
                    line_height: 18.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }

    pub fn draw_message(scene: &mut FrameScene, body: Rect, message: &str, theme: &Palette) {
        scene.push_text(
            message,
            Rect::new(
                body.origin.x + 10.0,
                body.origin.y + 9.0,
                (body.size.width - 20.0).max(1.0),
                20.0,
            ),
            TextStyle {
                clip: body,
                color: theme.window.text_quiet,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn narrow_headers_keep_every_tab_and_the_hide_button_clickable() {
            let panel = Rect::new(0.0, 100.0, 232.0, 200.0);
            for (action, rect) in buttons(panel) {
                let point = Point {
                    x: rect.origin.x + rect.size.width / 2.0,
                    y: 110.0,
                };
                assert_eq!(hit(panel, point), Some(action));
            }
            assert_eq!(hit(panel, Point { x: 10.0, y: 140.0 }), None);
        }
    }
}

pub(crate) mod console {
    //! The console of the debugger.
    //!
    //! An expression used to be asked for in a box that closed as soon as it was
    //! answered: to try three expressions a person opened the box three times,
    //! and the answers scrolled away in the panel of the debugger. The console is
    //! the same idea kept open: the transcript of what the adapter said, and a
    //! line to type into, the way a REPL works.
    //!
    //! The console owns only its own state — the text that is being typed, the
    //! expressions that were typed before, and the names the adapter offered for
    //! the text that is being typed. What the adapter said lives in the session of
    //! the debugger, and asking the adapter is the window's job: the console says
    //! *what* to ask, not how.

    use mobius_dap::protocol::CompletionItem;
    use mobius_render::{FrameScene, Rect, TextFamily, TextStyle};
    use mobius_ui::TextMeasurer;
    use winit::keyboard::{Key, NamedKey};

    use crate::command::CommandBox;
    use crate::theme::Palette;

    /// How tall the console is.
    pub const HEIGHT: f32 = 220.0;
    /// The height of the line at the top of the console.
    const HEADER: f32 = 30.0;
    /// The height of the line that is typed into.
    const INPUT: f32 = 32.0;
    /// The height of one line of the transcript.
    const LINE: f32 = 18.0;
    /// How many names are shown at once.
    const SHOWN_SUGGESTIONS: usize = 6;
    /// The height of one name in the list.
    const SUGGESTION: f32 = 20.0;
    /// How wide the list of the names is.
    const SUGGESTION_WIDTH: f32 = 320.0;

    /// What the console wants the window to do.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ConsoleCommand {
        /// Nothing outside the console has to happen.
        None,
        /// The console is closed.
        Close,
        /// The adapter is to be asked what this expression is worth.
        Evaluate(String),
        /// The adapter is to be asked what names it offers for this text.
        ///
        /// The names that are in scope are the adapter's business: it is the one
        /// that knows the language of the program. The console says *what* to ask
        /// about, not how.
        AskForCompletions { text: String, column: u32 },
    }

    /// The console of the debugger.
    pub struct Console {
        /// The line that is being typed.
        input: CommandBox,
        /// The expressions that were typed before, the oldest first.
        history: Vec<String>,
        /// The names the adapter offered for the text that is being typed.
        suggestions: Vec<CompletionItem>,
        /// Which of the names is picked.
        picked: usize,
    }

    impl Console {
        /// A console with nothing typed into it yet.
        pub fn new() -> Self {
            Console {
                input: CommandBox::titled("表达式"),
                history: Vec::new(),
                suggestions: Vec::new(),
                picked: 0,
            }
        }

        /// The line that is being typed, for the window to draw.
        pub fn input(&self) -> &CommandBox {
            &self.input
        }

        /// The expressions that were typed before.
        pub fn history(&self) -> &[String] {
            &self.history
        }

        /// The names the adapter offered, for the window to draw.
        pub fn suggestions(&self) -> &[CompletionItem] {
            &self.suggestions
        }

        /// Which of the names is picked, counted from the first.
        pub fn picked(&self) -> usize {
            self.picked
        }

        /// Puts the names of the adapter into the console.
        ///
        /// The first one is picked: the person is typing, and the name that fits
        /// best is the one that is offered first.
        pub fn set_suggestions(&mut self, suggestions: Vec<CompletionItem>) {
            self.suggestions = suggestions;
            self.picked = 0;
        }

        /// Takes the names away.
        pub fn close_suggestions(&mut self) {
            self.suggestions.clear();
            self.picked = 0;
        }

        /// Moves the pick one name down or one name up.
        ///
        /// The list is short: the pick goes round when it comes to an end.
        pub fn move_the_pick(&mut self, down: bool) {
            if self.suggestions.is_empty() {
                return;
            }
            let count = self.suggestions.len();
            self.picked = if down {
                (self.picked + 1) % count
            } else {
                (self.picked + count - 1) % count
            };
        }

        /// Puts the picked name into the line, in place of the word it replaces.
        ///
        /// Returns whether something was put in.
        pub fn accept_the_pick(&mut self) -> bool {
            let Some(item) = self.suggestions.get(self.picked) else {
                return false;
            };
            let text = item.insert_text().to_owned();
            let (start, length) = match item.replaced_word() {
                Some((start, length)) => {
                    // The adapter says where the word is: the places are counted
                    // in UTF-16 code units, and the text of the editor is bytes.
                    let text = self.input.field().text();
                    let begin = byte_of_utf16(text, start as usize);
                    let end = byte_of_utf16(text, (start + length) as usize);
                    (begin, end.saturating_sub(begin))
                }
                None => {
                    // The adapter did not say: the word before the caret is it.
                    let (start, length) = word_before_the_caret(self.input.field());
                    (start, length)
                }
            };
            self.input.replace(start, length, &text);
            self.close_suggestions();
            true
        }

        /// The text to ask the adapter about, and where the caret is in it.
        ///
        /// Nothing means there is nothing worth asking about: the person has not
        /// started a word yet, and the adapter would answer with every name in
        /// scope, which is of no help to anybody.
        pub fn what_to_ask(&self) -> Option<(String, u32)> {
            let field = self.input.field();
            let text = field.text();
            let caret = field.caret().min(text.len());
            let before = &text[..caret];
            let last = before.chars().last()?;
            if !(last.is_alphanumeric() || last == '_' || last == '.') {
                return None;
            }
            // The place of the caret is counted in UTF-16 code units, from one:
            // the editor said so in the hello.
            Some((text.to_owned(), utf16_units(before) as u32 + 1))
        }

        /// Puts text into the line, the way an input method does.
        ///
        /// The names that fit the new text are asked for again.
        pub fn type_text(&mut self, text: &str) -> ConsoleCommand {
            self.input.type_text(text);
            self.ask_again()
        }

        /// Gives a key to the console.
        ///
        /// The console takes every key while it is open: a letter that is typed
        /// into it is not a letter of the document behind it.
        pub fn handle_key<T: AsRef<str>>(
            &mut self,
            key: &Key<T>,
            text: Option<&str>,
            control: bool,
        ) -> ConsoleCommand {
            match key {
                Key::Named(NamedKey::Escape) => {
                    // The list of the names is closed first: the console is under
                    // it, and it is the one that is left.
                    if !self.suggestions.is_empty() {
                        self.close_suggestions();
                        return ConsoleCommand::None;
                    }
                    return ConsoleCommand::Close;
                }
                Key::Named(NamedKey::Tab) => {
                    // The picked name goes into the line, in place of the word it
                    // replaces.
                    if self.accept_the_pick() {
                        return ConsoleCommand::None;
                    }
                }
                Key::Named(NamedKey::Enter) => {
                    let expression = self.input.text().trim().to_owned();
                    self.close_suggestions();
                    if expression.is_empty() {
                        return ConsoleCommand::None;
                    }
                    // The same expression twice in a row is one entry: the
                    // history is there to save typing, not to repeat itself.
                    if self.history.last() != Some(&expression) {
                        self.history.push(expression.clone());
                    }
                    self.input.set_text("");
                    return ConsoleCommand::Evaluate(expression);
                }
                Key::Named(NamedKey::ArrowUp) => {
                    // While the names are there, the keys move in the list: the
                    // history is for when there are none.
                    if !self.suggestions.is_empty() {
                        self.move_the_pick(false);
                        return ConsoleCommand::None;
                    }
                    if let Some(expression) = self.input.previous(&self.history) {
                        self.input.set_text(&expression);
                    }
                    return ConsoleCommand::None;
                }
                Key::Named(NamedKey::ArrowDown) => {
                    if !self.suggestions.is_empty() {
                        self.move_the_pick(true);
                        return ConsoleCommand::None;
                    }
                    if let Some(expression) = self.input.next(&self.history) {
                        self.input.set_text(&expression);
                    }
                    return ConsoleCommand::None;
                }
                _ => {}
            }
            let before = self.input.text().to_owned();
            self.input.handle_key(key, text, control);
            if self.input.text() == before {
                return ConsoleCommand::None;
            }
            self.ask_again()
        }

        /// Asks for the names that fit the text that is being typed.
        ///
        /// The text changed, so the names that were there are of no use any more:
        /// they are taken away, and the new ones are asked for.
        fn ask_again(&mut self) -> ConsoleCommand {
            match self.what_to_ask() {
                Some((text, column)) => ConsoleCommand::AskForCompletions { text, column },
                None => {
                    self.close_suggestions();
                    ConsoleCommand::None
                }
            }
        }
    }

    impl Default for Console {
        fn default() -> Self {
            Self::new()
        }
    }

    /// The word before the caret, and how long it is.
    ///
    /// The place is in bytes: it is where the word is in the text.
    fn word_before_the_caret(field: &crate::rename::RenameBox) -> (usize, usize) {
        let text = field.text();
        let caret = field.caret().min(text.len());
        let before = &text[..caret];
        let start = before
            .char_indices()
            .rev()
            .find(|(_, character)| !is_part_of_a_word(*character))
            .map(|(index, character)| index + character.len_utf8())
            .unwrap_or(0);
        (start, before.len() - start)
    }

    /// Whether a character is part of a word.
    fn is_part_of_a_word(character: char) -> bool {
        character.is_alphanumeric() || character == '_'
    }

    /// How many UTF-16 code units the text has.
    ///
    /// The protocol counts the places in UTF-16 code units, and the text of the
    /// editor is bytes: the two are not the same.
    fn utf16_units(text: &str) -> usize {
        text.chars().map(char::len_utf16).sum()
    }

    /// The place in the text that is the given number of UTF-16 code units in.
    fn byte_of_utf16(text: &str, units: usize) -> usize {
        let mut counted = 0;
        for (index, character) in text.char_indices() {
            if counted >= units {
                return index;
            }
            counted += character.len_utf16();
        }
        text.len()
    }

    /// The first of the names that are shown.
    ///
    /// The list is longer than the room there is: the picked name has to stay in
    /// sight.
    fn first_shown(suggestions: &[CompletionItem], picked: usize) -> usize {
        let shown = suggestions.len().min(SHOWN_SUGGESTIONS);
        picked
            .saturating_sub(shown.saturating_sub(1))
            .min(suggestions.len() - shown)
    }

    /// Draws the console over the bottom of the window, above the status bar.
    ///
    /// `output` is what the adapter has said, the oldest first; the newest lines
    /// are the ones next to the line that is typed into.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        panel: Rect,
        console: &Console,
        output: &[String],
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        if panel.size.width < 40.0 || panel.size.height < HEADER + INPUT {
            return;
        }

        // The ground of the console.
        scene.push_quad(panel, theme.window.list_background, viewport);
        // The line of the accent under the top of it.
        scene.push_quad(
            Rect::new(panel.origin.x, panel.origin.y, panel.size.width, 1.0),
            theme.window.focus_border,
            viewport,
        );

        // The title of the console, and the keys it takes, on one line.
        scene.push_text(
            "调试控制台".to_owned(),
            Rect::new(panel.origin.x + 12.0, panel.origin.y + 7.0, 160.0, 18.0),
            TextStyle {
                clip: viewport,
                color: theme.window.panel_title_active_foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        let hint = match (console.suggestions().is_empty(), console.history().len()) {
            // While the names are there, the keys move in the list: the hint has
            // to say so, or the person walks the history by accident.
            (false, _) => "↑↓ 挑名字 · Tab 填进去 · Esc 关掉".to_owned(),
            (true, 0) => "Enter 求值 · ↑↓ 历史 · Esc 关闭".to_owned(),
            (true, count) => format!("Enter 求值 · ↑↓ 历史（{count}）· Esc 关闭"),
        };
        let hint_width = measurer.measure(&hint, 11.0).width;
        scene.push_text(
            hint,
            Rect::new(
                (panel.max_x() - hint_width - 12.0).max(panel.origin.x + 12.0),
                panel.origin.y + 8.0,
                hint_width + 2.0,
                16.0,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.text_dim,
                font_size: 11.0,
                line_height: 16.0,
                family: TextFamily::SansSerif,
            },
        );

        // The transcript: the last lines that fit between the title and the line
        // that is typed into.
        let input_top = panel.max_y() - INPUT;
        let transcript_top = panel.origin.y + HEADER;
        let rows = (((input_top - transcript_top) / LINE).floor() as usize).max(1);
        let start = output.len().saturating_sub(rows);
        let mut y = transcript_top;
        for line in &output[start..] {
            scene.push_text(
                line.clone(),
                Rect::new(
                    panel.origin.x + 12.0,
                    y,
                    (panel.size.width - 24.0).max(1.0),
                    LINE,
                ),
                TextStyle {
                    clip: panel,
                    color: theme.window.text_quiet,
                    font_size: 12.0,
                    line_height: LINE,
                    family: TextFamily::Monospace,
                },
            );
            y += LINE;
        }

        // The line that is typed into.
        scene.push_quad(
            Rect::new(panel.origin.x, input_top, panel.size.width, 1.0),
            theme.window.input_border,
            viewport,
        );
        let field = console.input().field();
        let prefix = "› ";
        let prefix_width = measurer.measure(prefix, 13.0).width;
        scene.push_text(
            prefix.to_owned(),
            Rect::new(
                panel.origin.x + 12.0,
                input_top + 8.0,
                prefix_width + 2.0,
                18.0,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.focus_border,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        scene.push_text(
            field.text().to_owned(),
            Rect::new(
                panel.origin.x + 12.0 + prefix_width,
                input_top + 8.0,
                (panel.size.width - 24.0 - prefix_width).max(1.0),
                18.0,
            ),
            TextStyle {
                clip: panel,
                color: theme.window.text_strong,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::Monospace,
            },
        );
        // The caret sits where the next letter will go.
        let before = &field.text()[..field.caret().min(field.text().len())];
        let caret_x = panel.origin.x + 12.0 + prefix_width + measurer.measure(before, 13.0).width;
        scene.push_quad(
            Rect::new(caret_x, input_top + 8.0, 1.5, 16.0),
            theme.window.focus_border,
            viewport,
        );

        // The names the adapter offered are over the line that is typed into:
        // the panel has no room under it.
        draw_suggestions(scene, viewport, panel, input_top, console, measurer, theme);
    }

    /// Draws the list of the names the adapter offered.
    ///
    /// The list is over the line that is typed into, and the name that is picked
    /// is the one that is marked.
    fn draw_suggestions(
        scene: &mut FrameScene,
        viewport: Rect,
        panel: Rect,
        input_top: f32,
        console: &Console,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        let suggestions = console.suggestions();
        if suggestions.is_empty() {
            return;
        }
        let shown = suggestions.len().min(SHOWN_SUGGESTIONS);
        let first = first_shown(suggestions, console.picked());
        let height = shown as f32 * SUGGESTION + 4.0;
        let bottom = (input_top - 2.0).max(panel.origin.y + HEADER);
        let top = (bottom - height).max(panel.origin.y + HEADER);
        let list = Rect::new(
            panel.origin.x + 12.0,
            top,
            SUGGESTION_WIDTH.min(panel.size.width - 24.0).max(1.0),
            bottom - top,
        );
        scene.push_quad(list, theme.window.widget_background, viewport);

        for (index, item) in suggestions.iter().skip(first).take(shown).enumerate() {
            let number = first + index;
            let y = list.origin.y + 2.0 + index as f32 * SUGGESTION;
            if number == console.picked() {
                // The name that is picked is marked.
                scene.push_quad(
                    Rect::new(list.origin.x + 1.0, y, list.size.width - 2.0, SUGGESTION),
                    theme.window.list_active_selection_background,
                    viewport,
                );
            }
            scene.push_text(
                item.label.clone(),
                Rect::new(
                    list.origin.x + 8.0,
                    y + 3.0,
                    (list.size.width - 90.0).max(1.0),
                    16.0,
                ),
                TextStyle {
                    clip: list,
                    color: theme.window.text_strong,
                    font_size: 13.0,
                    line_height: 16.0,
                    family: TextFamily::Monospace,
                },
            );
            // What kind of thing it is, at the end of the row.
            if let Some(kind) = item.kind.as_ref() {
                let width = measurer.measure(kind, 11.0).width;
                scene.push_text(
                    kind.clone(),
                    Rect::new(list.max_x() - width - 8.0, y + 4.0, width + 2.0, 16.0),
                    TextStyle {
                        clip: list,
                        color: theme.window.text_dim,
                        font_size: 11.0,
                        line_height: 16.0,
                        family: TextFamily::SansSerif,
                    },
                );
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use winit::keyboard::NamedKey;

        fn named(key: NamedKey) -> Key<&'static str> {
            Key::Named(key)
        }

        fn typed(console: &mut Console, text: &str) -> ConsoleCommand {
            let mut command = ConsoleCommand::None;
            for letter in text.chars() {
                let letter = letter.to_string();
                command =
                    console.handle_key(&Key::Character(letter.as_str()), Some(&letter), false);
            }
            command
        }

        /// A name the adapter offers.
        fn offered(label: &str, kind: &str, start: u32, length: u32) -> CompletionItem {
            CompletionItem {
                label: label.to_owned(),
                text: None,
                kind: Some(kind.to_owned()),
                start: Some(start),
                length: Some(length),
            }
        }

        #[test]
        fn enter_asks_the_adapter_what_the_expression_is_worth() {
            let mut console = Console::new();
            typed(&mut console, "total + 1");
            let command = console.handle_key(&named(NamedKey::Enter), None, false);
            assert_eq!(command, ConsoleCommand::Evaluate("total + 1".to_owned()));
            assert_eq!(
                console.input().field().text(),
                "",
                "the line is empty again"
            );
            assert_eq!(console.history(), ["total + 1"]);
        }

        #[test]
        fn an_empty_line_is_not_asked_about() {
            let mut console = Console::new();
            let command = console.handle_key(&named(NamedKey::Enter), None, false);
            assert_eq!(command, ConsoleCommand::None);
            assert!(console.history().is_empty());
        }

        #[test]
        fn the_history_is_walked_with_the_up_and_down_keys() {
            let mut console = Console::new();
            typed(&mut console, "one");
            console.handle_key(&named(NamedKey::Enter), None, false);
            typed(&mut console, "two");
            console.handle_key(&named(NamedKey::Enter), None, false);

            console.handle_key(&named(NamedKey::ArrowUp), None, false);
            assert_eq!(console.input().field().text(), "two");
            console.handle_key(&named(NamedKey::ArrowUp), None, false);
            assert_eq!(console.input().field().text(), "one");
            console.handle_key(&named(NamedKey::ArrowDown), None, false);
            assert_eq!(console.input().field().text(), "two");
            console.handle_key(&named(NamedKey::ArrowDown), None, false);
            assert_eq!(console.input().field().text(), "", "back to a new line");
        }

        #[test]
        fn the_same_expression_twice_is_one_entry_of_the_history() {
            let mut console = Console::new();
            typed(&mut console, "value");
            console.handle_key(&named(NamedKey::Enter), None, false);
            typed(&mut console, "value");
            console.handle_key(&named(NamedKey::Enter), None, false);
            assert_eq!(console.history(), ["value"]);
        }

        #[test]
        fn the_escape_key_closes_the_console() {
            let mut console = Console::new();
            assert_eq!(
                console.handle_key(&named(NamedKey::Escape), None, false),
                ConsoleCommand::Close
            );
        }

        #[test]
        fn a_letter_is_kept_for_the_line_that_is_being_typed() {
            let mut console = Console::new();
            typed(&mut console, "ab");
            let command = console.handle_key(&named(NamedKey::ArrowRight), None, false);
            assert_eq!(command, ConsoleCommand::None);
            assert_eq!(console.input().field().text(), "ab");
        }

        #[test]
        fn the_adapter_is_asked_when_a_word_is_being_typed() {
            let mut console = Console::new();
            let command = typed(&mut console, "tot");
            assert_eq!(
                command,
                ConsoleCommand::AskForCompletions {
                    text: "tot".to_owned(),
                    column: 4,
                },
                "the text and the place of the caret go with the question"
            );
        }

        #[test]
        fn nothing_is_asked_when_the_person_has_not_started_a_word() {
            let mut console = Console::new();
            // A space is not a word: the adapter would answer with every name in
            // scope, which is of no help to anybody.
            let command = console.handle_key(&named(NamedKey::Space), None, false);
            assert_eq!(command, ConsoleCommand::None);
        }

        #[test]
        fn a_dot_is_asked_about_too() {
            let mut console = Console::new();
            // After a dot the names of what the dot names are the ones on offer.
            let command = typed(&mut console, "greeting.");
            assert_eq!(
                command,
                ConsoleCommand::AskForCompletions {
                    text: "greeting.".to_owned(),
                    column: 10,
                }
            );
        }

        #[test]
        fn the_place_of_the_caret_is_the_place_in_the_text() {
            let mut console = Console::new();
            typed(&mut console, "tot");
            // The caret goes one to the left, and a letter goes in there.
            console.handle_key(&named(NamedKey::ArrowLeft), None, false);
            let command = console.handle_key(&Key::Character("x"), Some("x"), false);
            assert_eq!(
                command,
                ConsoleCommand::AskForCompletions {
                    text: "toxt".to_owned(),
                    column: 4,
                }
            );
        }

        #[test]
        fn the_names_of_the_adapter_are_shown() {
            let mut console = Console::new();
            console.set_suggestions(vec![
                offered("total", "field", 0, 3),
                offered("totally", "field", 0, 3),
            ]);
            assert_eq!(console.suggestions().len(), 2);
            assert_eq!(console.picked(), 0, "the first name is picked");
        }

        #[test]
        fn the_pick_moves_with_the_up_and_down_keys() {
            let mut console = Console::new();
            console.set_suggestions(vec![
                offered("total", "field", 0, 3),
                offered("totally", "field", 0, 3),
            ]);

            let command = console.handle_key(&named(NamedKey::ArrowDown), None, false);
            assert_eq!(command, ConsoleCommand::None);
            assert_eq!(console.picked(), 1);

            console.handle_key(&named(NamedKey::ArrowUp), None, false);
            assert_eq!(console.picked(), 0);
            // The list is short: the pick goes round when it comes to an end.
            console.handle_key(&named(NamedKey::ArrowUp), None, false);
            assert_eq!(console.picked(), 1);
        }

        #[test]
        fn the_history_is_not_walked_while_the_names_are_there() {
            let mut console = Console::new();
            typed(&mut console, "one");
            console.handle_key(&named(NamedKey::Enter), None, false);
            console.set_suggestions(vec![offered("total", "field", 0, 3)]);

            console.handle_key(&named(NamedKey::ArrowUp), None, false);
            assert_eq!(
                console.input().field().text(),
                "",
                "the text is not the history: the names are there"
            );
        }

        #[test]
        fn the_picked_name_replaces_the_word_it_is_asked_about() {
            let mut console = Console::new();
            typed(&mut console, "x = tot");
            console.set_suggestions(vec![offered("total", "field", 4, 3)]);

            let command = console.handle_key(&named(NamedKey::Tab), None, false);
            assert_eq!(command, ConsoleCommand::None);
            assert_eq!(
                console.input().field().text(),
                "x = total",
                "the word is replaced, not added to"
            );
            assert!(console.suggestions().is_empty(), "the list is closed");
        }

        #[test]
        fn the_name_replaces_the_word_when_the_adapter_says_nothing_about_it() {
            let mut console = Console::new();
            typed(&mut console, "tot");
            console.set_suggestions(vec![CompletionItem {
                label: "total".to_owned(),
                text: None,
                kind: None,
                start: None,
                length: None,
            }]);

            console.handle_key(&named(NamedKey::Tab), None, false);
            assert_eq!(console.input().field().text(), "total");
        }

        #[test]
        fn the_tab_key_does_nothing_when_there_are_no_names() {
            let mut console = Console::new();
            typed(&mut console, "tot");
            let command = console.handle_key(&named(NamedKey::Tab), None, false);
            assert_eq!(command, ConsoleCommand::None);
            assert_eq!(console.input().field().text(), "tot");
        }

        #[test]
        fn the_escape_key_closes_the_names_first() {
            let mut console = Console::new();
            console.set_suggestions(vec![offered("total", "field", 0, 3)]);

            assert_eq!(
                console.handle_key(&named(NamedKey::Escape), None, false),
                ConsoleCommand::None,
                "the list is under the console: it is closed first"
            );
            assert!(console.suggestions().is_empty());
            assert_eq!(
                console.handle_key(&named(NamedKey::Escape), None, false),
                ConsoleCommand::Close
            );
        }

        #[test]
        fn the_names_are_asked_for_again_when_the_text_changes() {
            let mut console = Console::new();
            typed(&mut console, "tot");
            console.set_suggestions(vec![offered("total", "field", 0, 3)]);

            let command = console.handle_key(&Key::Character("a"), Some("a"), false);
            assert_eq!(
                command,
                ConsoleCommand::AskForCompletions {
                    text: "tota".to_owned(),
                    column: 5,
                }
            );
        }

        #[test]
        fn the_names_are_gone_when_the_word_is_over() {
            let mut console = Console::new();
            typed(&mut console, "tot");
            console.set_suggestions(vec![offered("total", "field", 0, 3)]);

            // A space ends the word: the names of the word are of no use.
            let command = console.handle_key(&named(NamedKey::Space), None, false);
            assert_eq!(command, ConsoleCommand::None);
            assert!(console.suggestions().is_empty());
        }
    }
}

pub(crate) mod problem_filter {
    //! The filter of the problems panel.
    //!
    //! A project can have thousands of diagnostics, and a person who wants the
    //! ones about one file or one word should not have to read through all of
    //! them. The filter narrows the list down while it is being typed, the way
    //! the find box of the side bar does.
    //!
    //! The filter matches on the **message** of a diagnostic and on the **path**
    //! of the file it is in. It does not match on the line number: a person who
    //! remembers a line number remembers it exactly, and a filter that matched
    //! "line 12" would hide everything else for no reason.
    //!
    //! The words are matched the way a person expects: the needle can be several
    //! words, and they have to appear **in that order**, each one somewhere after
    //! the one before it. So `unused var` finds a diagnostic that says
    //! "unused variable" but not one that says "variable is unused".

    use std::collections::BTreeMap;

    /// The height of the filter row, in the same pixels as the rows of the panel.
    pub const ROW_HEIGHT: f32 = 22.0;

    /// What the filter is looking for.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct ProblemFilter {
        /// The words that are being looked for.
        needle: String,
        /// Whether the filter is being typed into.
        ///
        /// The filter is only written to when it has the keyboard: a filter that
        /// takes the keys of a panel that does not have them would swallow the
        /// keys of the editor.
        focused: bool,
    }

    impl ProblemFilter {
        /// A filter that lets everything through.
        pub fn new() -> Self {
            Self::default()
        }

        /// What is being looked for.
        pub fn needle(&self) -> &str {
            &self.needle
        }

        /// Whether the filter has the keyboard.
        pub fn focused(&self) -> bool {
            self.focused
        }

        /// Whether the filter is looking for anything at all.
        pub fn is_empty(&self) -> bool {
            self.needle.is_empty()
        }

        /// Gives the filter the keyboard, or takes it away.
        pub fn set_focused(&mut self, focused: bool) {
            self.focused = focused;
        }

        /// Looks for something: the list narrows down to what matches.
        pub fn look_for(&mut self, character: char) {
            self.needle.push(character);
        }

        /// Takes the last character of what is being looked for away.
        pub fn forget_the_last(&mut self) {
            self.needle.pop();
        }

        /// Throws the filter away.
        pub fn clear(&mut self) {
            self.needle.clear();
        }

        /// Whether a diagnostic in this file is one the person is looking for.
        ///
        /// `path` is the path of the file the diagnostic is in, and `message` is
        /// what the diagnostic says.
        pub fn lets_through(&self, path: &str, message: &str) -> bool {
            let words: Vec<String> = self
                .needle
                .split_whitespace()
                .map(|word| word.to_lowercase())
                .collect();
            if words.is_empty() {
                return true;
            }
            let path = path.to_lowercase();
            let message = message.to_lowercase();
            // The words have to come in the order they were typed: each one
            // somewhere after the one before it.
            //
            // The path and the message are searched as **one** text, with the
            // path in front: a person who types "main unused" is looking for a
            // problem in main.rs that says "unused", and the words of the path
            // come before the words of the message because the path comes
            // before the message.
            let haystack = format!("{path} {message}");
            let mut at = 0;
            for word in &words {
                match haystack[at..].find(word.as_str()) {
                    Some(place) => at += place + word.len(),
                    None => return false,
                }
            }
            true
        }

        /// The diagnostics that the filter lets through, by file.
        ///
        /// The files come back sorted by name, and the diagnostics of a file keep
        /// their own order: the order the language server gave them is the order
        /// of the lines.
        pub fn filter<'a, T>(
            &self,
            diagnostics: impl IntoIterator<Item = (&'a String, &'a Vec<T>)>,
            text_of: impl Fn(&T) -> &str,
        ) -> BTreeMap<String, Vec<&'a T>> {
            let mut kept: BTreeMap<String, Vec<&'a T>> = BTreeMap::new();
            for (path, entries) in diagnostics {
                let ones: Vec<&'a T> = entries
                    .iter()
                    .filter(|entry| self.lets_through(path, text_of(entry)))
                    .collect();
                if !ones.is_empty() {
                    kept.insert(path.clone(), ones);
                }
            }
            kept
        }
    }

    /// What the filter row says.
    ///
    /// The row is a find box: it shows the words that are being looked for, and
    /// a caret at the end of them when it has the keyboard.
    pub fn draw(
        scene: &mut mobius_render::FrameScene,
        row: mobius_render::Rect,
        filter: &ProblemFilter,
        theme: &crate::theme::Palette,
    ) {
        use mobius_render::{TextFamily, TextStyle};

        // The row is a box of its own: it says what it is before it says what
        // is in it.
        scene.push_quad(row, theme.window.input_background, row);
        let label = if filter.is_empty() {
            "筛选问题…".to_owned()
        } else {
            filter.needle().to_owned()
        };
        let color = if filter.is_empty() {
            theme.window.text_quiet
        } else {
            theme.window.text_strong
        };
        scene.push_text(
            label,
            mobius_render::Rect::new(
                row.origin.x + 8.0,
                row.origin.y + 3.0,
                (row.size.width - 16.0).max(1.0),
                18.0,
            ),
            TextStyle {
                clip: row,
                color,
                font_size: 12.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        // The caret says the row has the keyboard: a person who typed into the
        // filter wants to see that the words went in.
        if filter.focused() {
            let x = row.origin.x
                + 8.0
                + if filter.is_empty() {
                    0.0
                } else {
                    // The caret sits after the words. The width of a word is not
                    // known here, so the caret is put at the end of the room the
                    // words take, which is close enough to say where it is.
                    (filter.needle().chars().count() as f32) * 7.0
                };
            scene.push_quad(
                mobius_render::Rect::new(x, row.origin.y + 4.0, 1.0, 15.0),
                theme.window.text_strong,
                row,
            );
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn an_empty_filter_lets_everything_through() {
            let filter = ProblemFilter::new();
            assert!(filter.is_empty());
            assert!(filter.lets_through("src/main.rs", "unused variable"));
        }

        #[test]
        fn a_filter_matches_the_message_of_a_diagnostic() {
            let filter = ProblemFilter {
                needle: "unused".to_owned(),
                focused: false,
            };
            assert!(filter.lets_through("src/main.rs", "the variable is unused"));
            assert!(!filter.lets_through("src/main.rs", "cannot find value"));
        }

        #[test]
        fn a_filter_matches_the_path_of_the_file() {
            let filter = ProblemFilter {
                needle: "main".to_owned(),
                focused: false,
            };
            assert!(filter.lets_through("src/main.rs", "something"));
            assert!(!filter.lets_through("src/other.rs", "something"));
        }

        #[test]
        fn the_words_have_to_come_in_the_order_they_were_typed() {
            let filter = ProblemFilter {
                needle: "unused var".to_owned(),
                focused: false,
            };
            assert!(filter.lets_through("a.rs", "unused variable"));
            assert!(!filter.lets_through("a.rs", "variable is unused"));
        }

        #[test]
        fn a_filter_that_finds_nothing_keeps_nothing() {
            let filter = ProblemFilter {
                needle: "nowhere".to_owned(),
                focused: false,
            };
            let mut diagnostics = BTreeMap::new();
            diagnostics.insert(
                "a.rs".to_owned(),
                vec!["unused variable".to_owned(), "cannot find value".to_owned()],
            );
            let kept = filter.filter(&diagnostics, |entry| entry.as_str());
            assert!(kept.is_empty());
        }

        #[test]
        fn a_filter_keeps_the_files_that_still_have_something_in_them() {
            let filter = ProblemFilter {
                needle: "unused".to_owned(),
                focused: false,
            };
            let mut diagnostics = BTreeMap::new();
            diagnostics.insert(
                "a.rs".to_owned(),
                vec!["unused variable".to_owned(), "cannot find value".to_owned()],
            );
            diagnostics.insert("b.rs".to_owned(), vec!["unused import".to_owned()]);
            let kept = filter.filter(&diagnostics, |entry| entry.as_str());
            assert_eq!(kept.len(), 2);
            assert_eq!(kept["a.rs"].len(), 1);
            assert_eq!(kept["b.rs"].len(), 1);
        }

        #[test]
        fn typing_and_forgetting_change_what_is_looked_for() {
            let mut filter = ProblemFilter::new();
            filter.look_for('u');
            filter.look_for('n');
            assert_eq!(filter.needle(), "un");
            filter.forget_the_last();
            assert_eq!(filter.needle(), "u");
            filter.clear();
            assert!(filter.is_empty());
        }

        #[test]
        fn the_filter_row_shows_the_words_that_are_being_looked_for() {
            let mut scene = mobius_render::FrameScene::default();
            let window = crate::theme::Window::from_colors(&std::collections::BTreeMap::new());
            let theme = crate::theme::Palette {
                text: crate::theme::Text::from_colors(&std::collections::HashMap::new(), &window),
                window,
            };
            let mut filter = ProblemFilter::new();
            filter.look_for('u');
            let row = mobius_render::Rect::new(0.0, 0.0, 200.0, ROW_HEIGHT);
            draw(&mut scene, row, &filter, &theme);
            assert!(
                scene.glyph_runs.iter().any(|run| run.text.contains('u')),
                "the words are on the row"
            );
        }
    }
}

pub(crate) mod developer {
    //! The panel that shows what the editor is doing inside.
    //!
    //! The editor says a lot about itself in the status line, and the status
    //! line has room for one line. The things a person working on the editor
    //! wants to see are the ones that do not fit there: every command of the
    //! editor with its key, whether two commands want the same key, whether the
    //! language server is there, and what the log says.
    //!
    //! The panel is a modal: it covers the window, the way the settings panel
    //! does, and it takes the keys while it is open.

    use mobius_render::{FrameScene, Rect, Size, TextFamily, TextStyle};
    use mobius_ui::list::ListViewport;
    use winit::keyboard::{Key, NamedKey};

    use crate::theme::Palette;

    /// The height of one line of the panel.
    const ROW_HEIGHT: f32 = 22.0;
    /// The room the title takes.
    const HEADER: f32 = 46.0;
    /// The room the hint takes.
    const FOOTER: f32 = 32.0;
    /// The room left over between the panel and the edges of the window.
    const MARGIN: f32 = 40.0;

    /// What a line of the panel says.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum LineKind {
        /// The name of a part of the panel.
        Section,
        /// A line of facts.
        Text,
        /// A line that says something is wrong.
        Warning,
        /// A line that says something is right.
        Good,
    }

    /// One line of the panel.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Line {
        /// What the line says.
        pub text: String,
        /// How the line is drawn.
        pub kind: LineKind,
    }

    impl Line {
        /// A line of facts.
        pub fn text(text: impl Into<String>) -> Self {
            Line {
                text: text.into(),
                kind: LineKind::Text,
            }
        }

        /// The name of a part of the panel.
        pub fn section(text: impl Into<String>) -> Self {
            Line {
                text: text.into(),
                kind: LineKind::Section,
            }
        }

        /// A line that says something is wrong.
        pub fn warning(text: impl Into<String>) -> Self {
            Line {
                text: text.into(),
                kind: LineKind::Warning,
            }
        }

        /// A line that says something is right.
        pub fn good(text: impl Into<String>) -> Self {
            Line {
                text: text.into(),
                kind: LineKind::Good,
            }
        }
    }

    /// What the panel wants the editor to do.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DeveloperCommand {
        /// Nothing.
        None,
        /// The panel is closed.
        Close,
    }

    /// The panel that shows what the editor is doing inside.
    #[derive(Clone, Debug, Default)]
    pub struct DeveloperPanel {
        /// The line that is at the top of the panel.
        scroll: usize,
    }

    impl DeveloperPanel {
        /// Opens the panel at the top.
        pub fn new() -> Self {
            DeveloperPanel { scroll: 0 }
        }

        /// The line that is at the top of the panel.
        pub fn scroll(&self) -> usize {
            self.scroll
        }

        fn visible_range(&self, total: usize, capacity: usize) -> std::ops::Range<usize> {
            ListViewport::with_capacity(total, capacity).visible(self.scroll())
        }

        /// Moves the panel up or down.
        ///
        /// The panel does not wrap around: the text below the last line is
        /// nowhere, and a panel that jumps back to the top is a panel the person
        /// loses track of.
        pub fn scroll_by(&mut self, delta: isize, total: usize, visible: usize) {
            let next = self.scroll.saturating_add_signed(delta);
            self.scroll = ListViewport::with_capacity(total, visible)
                .visible(next)
                .start;
        }

        /// Gives a key to the panel.
        ///
        /// The panel takes every key while it is open: a key that is typed
        /// behind a panel is a key nobody sees.
        pub fn handle_key<T: AsRef<str>>(
            &mut self,
            key: &Key<T>,
            total: usize,
            visible: usize,
        ) -> DeveloperCommand {
            match key {
                Key::Named(NamedKey::Escape) => DeveloperCommand::Close,
                Key::Named(NamedKey::ArrowDown) => {
                    self.scroll_by(1, total, visible);
                    DeveloperCommand::None
                }
                Key::Named(NamedKey::ArrowUp) => {
                    self.scroll_by(-1, total, visible);
                    DeveloperCommand::None
                }
                Key::Named(NamedKey::PageDown) => {
                    self.scroll_by(visible as isize, total, visible);
                    DeveloperCommand::None
                }
                Key::Named(NamedKey::PageUp) => {
                    self.scroll_by(-(visible as isize), total, visible);
                    DeveloperCommand::None
                }
                _ => DeveloperCommand::None,
            }
        }
    }

    /// How many lines are on screen at once.
    ///
    /// The panel is as tall as the window allows: a panel that is taller than
    /// the window has lines that cannot be read.
    pub fn visible_rows(size: Size) -> usize {
        ((size.height - HEADER - FOOTER - MARGIN) / ROW_HEIGHT)
            .floor()
            .max(1.0) as usize
    }

    /// Draws the panel over the window.
    ///
    /// The panel covers the window: it is what the person is looking at, and the
    /// text behind it is not.
    pub fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        size: Size,
        panel: &DeveloperPanel,
        lines: &[Line],
        theme: &Palette,
    ) {
        // The cover over the window.
        scene.push_quad(viewport, theme.window.panel_background, viewport);

        let visible = visible_rows(size);
        let width = (size.width * 0.72).clamp(520.0, 960.0);
        let height = HEADER + visible as f32 * ROW_HEIGHT + FOOTER;
        let box_rect = Rect::new(
            (size.width - width) / 2.0,
            (size.height - height) / 2.0,
            width,
            height,
        );
        // The ground of the box.
        scene.push_quad(box_rect, theme.window.widget_background, viewport);
        // The line of the accent at the top of it.
        scene.push_quad(
            Rect::new(
                box_rect.origin.x,
                box_rect.origin.y,
                box_rect.size.width,
                3.0,
            ),
            theme.window.focus_border,
            viewport,
        );
        scene.push_text(
            "开发者面板".to_owned(),
            Rect::new(
                box_rect.origin.x + 20.0,
                box_rect.origin.y + 14.0,
                box_rect.size.width - 40.0,
                24.0,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.panel_title_active_foreground,
                font_size: 16.0,
                line_height: 22.0,
                family: TextFamily::SansSerif,
            },
        );

        // The lines that are on screen.
        let rows = panel.visible_range(lines.len(), visible);
        for (index, line) in lines[rows].iter().enumerate() {
            let y = box_rect.origin.y + HEADER + index as f32 * ROW_HEIGHT;
            let color = match line.kind {
                LineKind::Section => theme.window.text_muted,
                LineKind::Text => theme.window.text_soft,
                LineKind::Warning => theme.window.warning_foreground,
                LineKind::Good => theme.window.success_foreground,
            };
            let font_size = if line.kind == LineKind::Section {
                14.0
            } else {
                13.0
            };
            scene.push_text(
                line.text.clone(),
                Rect::new(
                    box_rect.origin.x + 20.0,
                    y + 2.0,
                    box_rect.size.width - 40.0,
                    ROW_HEIGHT,
                ),
                TextStyle {
                    clip: viewport,
                    color,
                    font_size,
                    line_height: 18.0,
                    family: TextFamily::SansSerif,
                },
            );
        }

        // The keys the panel takes are said at the bottom of it.
        scene.push_text(
            "↑↓ 翻页 · PgUp/PgDn 翻大页 · Esc 关掉".to_owned(),
            Rect::new(
                box_rect.origin.x + 20.0,
                box_rect.origin.y + box_rect.size.height - FOOTER + 4.0,
                box_rect.size.width - 40.0,
                22.0,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.description_foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn panel() -> DeveloperPanel {
            DeveloperPanel::new()
        }

        #[test]
        fn the_panel_starts_at_the_top() {
            assert_eq!(panel().scroll(), 0);
        }

        #[test]
        fn the_escape_key_closes_the_panel() {
            assert_eq!(
                panel().handle_key(&Key::<&str>::Named(NamedKey::Escape), 40, 20),
                DeveloperCommand::Close
            );
        }

        #[test]
        fn the_panel_scrolls_down_and_up() {
            let mut panel = panel();
            panel.scroll_by(1, 40, 20);
            assert_eq!(panel.scroll(), 1);
            panel.scroll_by(-1, 40, 20);
            assert_eq!(panel.scroll(), 0);
        }

        #[test]
        fn the_panel_does_not_scroll_past_the_end() {
            let mut panel = panel();
            panel.scroll_by(1000, 40, 20);
            assert_eq!(panel.scroll(), 20, "the last page is at the end");
            panel.scroll_by(-1000, 40, 20);
            assert_eq!(panel.scroll(), 0);
        }

        #[test]
        fn a_list_that_fits_on_one_screen_does_not_scroll() {
            let mut panel = panel();
            panel.scroll_by(5, 10, 20);
            assert_eq!(panel.scroll(), 0);
        }

        #[test]
        fn a_shrinking_list_still_draws_its_last_full_page() {
            let mut panel = panel();
            panel.scroll_by(100, 40, 20);
            assert_eq!(panel.visible_range(25, 20), 5..25);
        }

        #[test]
        fn the_arrow_keys_move_the_panel() {
            let mut panel = panel();
            panel.handle_key(&Key::<&str>::Named(NamedKey::ArrowDown), 40, 20);
            assert_eq!(panel.scroll(), 1);
            panel.handle_key(&Key::<&str>::Named(NamedKey::PageDown), 40, 20);
            assert_eq!(panel.scroll(), 20);
            panel.handle_key(&Key::<&str>::Named(NamedKey::PageUp), 40, 20);
            assert_eq!(panel.scroll(), 0);
        }

        #[test]
        fn a_line_knows_how_it_is_drawn() {
            assert_eq!(Line::text("一件事").kind, LineKind::Text);
            assert_eq!(Line::section("一部分").kind, LineKind::Section);
            assert_eq!(Line::warning("有问题").kind, LineKind::Warning);
            assert_eq!(Line::good("没问题").kind, LineKind::Good);
        }

        #[test]
        fn the_panel_fits_in_the_window() {
            let size = Size::new(1200.0, 750.0);
            let visible = visible_rows(size);
            assert!(visible > 5, "the window shows more than five lines");
            // The panel is not taller than the window.
            let height = HEADER + visible as f32 * ROW_HEIGHT + FOOTER;
            assert!(height <= size.height, "the panel is {height} tall");
        }
    }
}

pub(crate) mod task_picker {
    //! The picker of the tasks of the project.
    //!
    //! It is opened by the "run the task" command and shows the tasks that the
    //! file of the tasks says, the way VS Code shows them in its own quick pick:
    //! the name of the task, what it does, and the person writes a few letters to
    //! narrow the list down.

    use mobius_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
    use mobius_ui::{
        TextMeasurer,
        action::Direction,
        list_state::{ListItem, ListState, SelectionMode},
    };
    use winit::keyboard::{Key, NamedKey};

    use crate::picker_layout::{self, HEADER_HEIGHT, ITEM_HEIGHT, PADDING};
    use crate::rename::RenameBox;
    use crate::theme::Palette;

    /// The width of the picker.
    const WIDTH: f32 = 640.0;

    /// What the picker wants the editor to do.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum PickerCommand {
        /// Nothing.
        None,
        /// The picker is closed.
        Close,
        /// The task with that number is to be run.
        Run(usize),
    }

    /// One task of the list.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TaskRow {
        /// The name of the task.
        pub label: String,
        /// What the task does, shown on the right.
        pub detail: String,
        /// Whether the task can be run.
        ///
        /// A task of a kind that only an extension knows is shown, but it cannot
        /// be run: the person has to know that it is there.
        pub runnable: bool,
    }

    /// The picker of the tasks.
    pub struct TaskPicker {
        /// The text that is written to narrow the list down.
        input: RenameBox,
        /// Every task that is on offer.
        rows: Vec<TaskRow>,
        /// The rows that are shown now, as places in `rows`.
        shown: Vec<usize>,
        /// Shared selection and keyboard navigation state.
        selection: ListState<usize>,
    }

    impl TaskPicker {
        /// Opens the picker with the tasks that are on offer.
        pub fn open(rows: Vec<TaskRow>) -> Self {
            let mut picker = Self {
                input: RenameBox::message("任务"),
                rows,
                shown: Vec::new(),
                selection: ListState::new([], SelectionMode::Single),
            };
            picker.filter();
            picker
        }

        /// The tasks that are shown now.
        pub fn rows(&self) -> Vec<&TaskRow> {
            self.shown
                .iter()
                .filter_map(|index| self.rows.get(*index))
                .collect()
        }

        /// Which of the shown tasks is picked.
        pub fn selected(&self) -> usize {
            self.selection.cursor().unwrap_or(0)
        }

        /// The number of the task that is picked, as a place in every task.
        pub fn the_number_of_the_picked(&self) -> Option<usize> {
            self.selection.selected().first().copied()
        }

        /// The task at that place on the screen.
        pub fn task_at(&self, point: Point, viewport: Rect) -> Option<usize> {
            let count = self.shown.len();
            let row = picker_layout::layout(viewport, WIDTH, count).row_at([point.x, point.y])?;
            let number = self.shown.get(row)?;
            self.rows
                .get(*number)
                .filter(|task| task.runnable)
                .map(|_| *number)
        }

        /// The text that is written in the box.
        pub fn input(&self) -> &RenameBox {
            &self.input
        }

        /// Gives a key to the picker.
        pub fn handle_key<T: AsRef<str>>(
            &mut self,
            key: &Key<T>,
            text: Option<&str>,
            control: bool,
        ) -> PickerCommand {
            match key {
                Key::Named(NamedKey::Escape) => return PickerCommand::Close,
                Key::Named(NamedKey::Enter) => {
                    let Some(number) = self.the_number_of_the_picked() else {
                        return PickerCommand::None;
                    };
                    if !self.rows[number].runnable {
                        return PickerCommand::None;
                    }
                    return PickerCommand::Run(number);
                }
                Key::Named(NamedKey::ArrowDown) => {
                    self.select_next();
                    return PickerCommand::None;
                }
                Key::Named(NamedKey::ArrowUp) => {
                    self.select_previous();
                    return PickerCommand::None;
                }
                _ => {}
            }
            // Everything else goes into the box: the list follows the text.
            self.input.handle_key(key, text, control);
            self.filter();
            PickerCommand::None
        }

        /// Keeps the tasks that hold what is written.
        ///
        /// The case of the letters does not count, and the letters of the word do
        /// not have to stand next to each other: the way the commands are found
        /// is the way the tasks are found.
        fn filter(&mut self) {
            let needle = self.input.text().trim();
            if needle.is_empty() {
                self.shown = (0..self.rows.len()).collect();
                self.sync_selection();
                return;
            }
            let mut scored: Vec<(i32, usize)> = self
                .rows
                .iter()
                .enumerate()
                .filter_map(|(index, row)| {
                    let score = mobius_ui::fuzzy::the_score_of_a_thing(
                        &row.label,
                        Some(&row.detail),
                        needle,
                    )
                    .map(|found| found.score)?;
                    Some((score, index))
                })
                .collect();
            scored.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
            self.shown = scored.into_iter().map(|(_, index)| index).collect();
            self.sync_selection();
        }

        fn sync_selection(&mut self) {
            self.selection.set_items(
                self.shown
                    .iter()
                    .map(|index| ListItem::new(*index, self.rows[*index].label.clone())),
            );
            self.selection.set_wrap(true);
            self.selection.move_cursor(Direction::Start, false, 1);
        }

        /// Picks the task after this one.
        pub fn select_next(&mut self) {
            self.selection.move_cursor(Direction::Down, false, 1);
        }

        /// Picks the task before this one.
        pub fn select_previous(&mut self) {
            self.selection.move_cursor(Direction::Up, false, 1);
        }
    }

    /// Draws the picker over the window.
    ///
    /// The box of the picker floats over the window: the editor is still
    /// there behind it, the way it is in VS Code.
    pub fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        picker: &TaskPicker,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        let rows = picker.rows();
        let layout = picker_layout::layout(viewport, WIDTH, rows.len());
        let [x, y, width, height] = layout.bounds();
        let panel = Rect::new(x, y, width, height);
        // The box of the picker is drawn over the window, not under the text
        // of the editor.
        crate::picker_ui::floating_box::draw(
            scene,
            viewport,
            panel,
            theme.window.quick_input_background,
            2.0,
            theme,
        );

        // The line the text is written in.
        let header = Rect::new(
            panel.origin.x + PADDING,
            panel.origin.y + PADDING,
            panel.size.width - PADDING * 2.0,
            HEADER_HEIGHT,
        );
        let label = "任务";
        let label_width = measurer.measure(label, 13.0).width;
        scene.push_overlay_text(
            label.to_owned(),
            Rect::new(
                header.origin.x,
                header.origin.y + 6.0,
                label_width + 4.0,
                20.0,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.description_foreground,
                font_size: 13.0,
                line_height: 20.0,
                family: TextFamily::SansSerif,
            },
        );
        let text = picker.input().text();
        let shown_text = if text.is_empty() {
            "（还没有写）"
        } else {
            text
        };
        scene.push_overlay_text(
            shown_text.to_owned(),
            Rect::new(
                header.origin.x + label_width + 8.0,
                header.origin.y + 4.0,
                (header.size.width - label_width - 16.0).max(1.0),
                24.0,
            ),
            TextStyle {
                clip: header,
                color: if text.is_empty() {
                    theme.window.input_placeholder_foreground
                } else {
                    theme.window.input_foreground
                },
                font_size: 14.0,
                line_height: 20.0,
                family: TextFamily::SansSerif,
            },
        );

        // The tasks.
        for (index, row) in rows.iter().take(layout.visible_rows()).enumerate() {
            let y = layout.first_row_y() + index as f32 * ITEM_HEIGHT;
            if index == picker.selected() {
                // The row that is picked is the one that stands out.
                scene.push_overlay_quad(
                    Rect::new(panel.origin.x, y, panel.size.width, ITEM_HEIGHT),
                    theme.window.quick_input_list_focus_background,
                    viewport,
                );
            }
            let color = if row.runnable {
                theme.window.list_foreground
            } else {
                theme.window.text_faint
            };
            let left = panel.origin.x + PADDING + 4.0;
            scene.push_overlay_text(
                row.label.clone(),
                Rect::new(
                    left,
                    y + 2.0,
                    (panel.size.width * 0.6).max(20.0),
                    ITEM_HEIGHT,
                ),
                TextStyle {
                    clip: viewport,
                    color,
                    font_size: 14.0,
                    line_height: 20.0,
                    family: TextFamily::SansSerif,
                },
            );
            if !row.detail.is_empty() {
                let width = measurer.measure(&row.detail, 12.0).width;
                scene.push_overlay_text(
                    row.detail.clone(),
                    Rect::new(
                        panel.max_x() - PADDING - width - 4.0,
                        y + 4.0,
                        width + 2.0,
                        18.0,
                    ),
                    TextStyle {
                        clip: viewport,
                        color: theme.window.description_foreground,
                        font_size: 12.0,
                        line_height: 16.0,
                        family: TextFamily::SansSerif,
                    },
                );
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A key that the window names.
        fn named(key: NamedKey) -> Key<&'static str> {
            Key::Named(key)
        }

        /// A picker with two tasks.
        fn picker() -> TaskPicker {
            TaskPicker::open(vec![
                TaskRow {
                    label: "build".to_owned(),
                    detail: "cargo build".to_owned(),
                    runnable: true,
                },
                TaskRow {
                    label: "test".to_owned(),
                    detail: "cargo test".to_owned(),
                    runnable: true,
                },
            ])
        }

        #[test]
        fn the_tasks_are_shown_in_the_order_they_are_written_in() {
            let picker = picker();
            let rows = picker.rows();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].label, "build");
            assert_eq!(rows[1].label, "test");
            assert_eq!(picker.selected(), 0);
        }

        #[test]
        fn the_up_and_down_keys_walk_through_the_tasks() {
            let mut picker = picker();
            picker.handle_key(&named(NamedKey::ArrowDown), None, false);
            assert_eq!(picker.selected(), 1);
            picker.handle_key(&named(NamedKey::ArrowDown), None, false);
            assert_eq!(picker.selected(), 0, "the list goes round");
            picker.handle_key(&named(NamedKey::ArrowUp), None, false);
            assert_eq!(picker.selected(), 1);
        }

        #[test]
        fn what_is_written_narrows_the_list_down() {
            let mut picker = picker();
            picker.handle_key(&Key::Character("b"), Some("b"), false);
            assert_eq!(picker.rows().len(), 1);
            assert_eq!(picker.rows()[0].label, "build");
        }

        #[test]
        fn the_task_that_is_picked_is_the_one_that_is_run() {
            let mut picker = picker();
            picker.handle_key(&named(NamedKey::ArrowDown), None, false);
            let command = picker.handle_key(&named(NamedKey::Enter), None, false);
            assert_eq!(command, PickerCommand::Run(1));
        }

        #[test]
        fn a_task_that_cannot_be_run_is_not_run() {
            let mut picker = TaskPicker::open(vec![TaskRow {
                label: "npm: build".to_owned(),
                detail: "只有扩展知道这种任务".to_owned(),
                runnable: false,
            }]);
            let command = picker.handle_key(&named(NamedKey::Enter), None, false);
            assert_eq!(command, PickerCommand::None);
        }

        #[test]
        fn the_escape_key_closes_the_picker() {
            let mut picker = picker();
            let command = picker.handle_key(&named(NamedKey::Escape), None, false);
            assert_eq!(command, PickerCommand::Close);
        }

        /// The box of the picker floats over the window: the editor is still
        /// there behind it, the way it is in VS Code.
        #[test]
        fn the_box_of_the_tasks_floats_over_the_window() {
            let picker = picker();
            let viewport = Rect::new(0.0, 0.0, 1200.0, 800.0);
            let mut scene = FrameScene::default();
            let mut measurer = mobius_ui::MonospaceMeasurer::new(8.0);
            let theme = crate::theme::builtin::registry().default_theme().palette;
            draw(&mut scene, viewport, &picker, &mut measurer, &theme);

            // The window is not covered: nothing fills it up.
            assert!(
                !scene.quads.iter().any(|quad| {
                    quad.bounds.size.width >= viewport.size.width
                        && quad.bounds.size.height >= viewport.size.height
                }),
                "the picker covers the whole window"
            );
            // The box is over the text of the editor.
            assert!(
                scene.overlay_quads.iter().any(|quad| {
                    quad.bounds.size.width > 100.0
                        && quad.color == theme.window.quick_input_background
                }),
                "the box of the picker is not drawn over the window"
            );
            assert!(
                scene.glyph_runs.is_empty(),
                "the words of the picker are under the words of the editor"
            );
        }
    }
}

pub(crate) mod profile_picker {
    //! The picker of the terminal profiles.
    //!
    //! It is opened by the "select the default profile" command and shows the
    //! shells that are on offer, the way VS Code shows them: the name of the
    //! profile, the program behind it, and the person writes a few letters to
    //! narrow the list down.
    //!
    //! The profiles the person wrote come first, and the ones the editor found
    //! come after: a shell that was found by the editor is a suggestion, and it
    //! is said to be one.

    use mobius_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
    use mobius_ui::{
        TextMeasurer,
        action::Direction,
        list_state::{ListItem, ListState, SelectionMode},
    };
    use winit::keyboard::{Key, NamedKey};

    use crate::picker_layout::{self, HEADER_HEIGHT, ITEM_HEIGHT, PADDING};
    use crate::rename::RenameBox;
    use crate::theme::Palette;

    /// The width of the picker.
    const WIDTH: f32 = 560.0;

    /// What the picker wants the editor to do.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum PickerCommand {
        /// Nothing.
        None,
        /// The picker is closed.
        Close,
        /// The profile with that number is picked.
        Choose(usize),
    }

    /// One profile of the list.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ProfileRow {
        /// The name of the profile.
        pub label: String,
        /// The program behind it, shown on the right.
        pub detail: String,
        /// Whether it is the one that is used now.
        pub current: bool,
        /// Whether the editor found the program itself.
        pub detected: bool,
    }

    /// The picker of the profiles.
    pub struct ProfilePicker {
        /// What the picker is for, said at the top of the box.
        title: String,
        /// The text that is written to narrow the list down.
        input: RenameBox,
        /// Every profile that is on offer.
        rows: Vec<ProfileRow>,
        /// The rows that are shown now, as places in `rows`.
        shown: Vec<usize>,
        /// Shared selection and keyboard navigation state.
        selection: ListState<usize>,
    }

    impl ProfilePicker {
        /// Opens the picker with the profiles that are on offer.
        pub fn open(title: &str, rows: Vec<ProfileRow>) -> Self {
            let mut picker = Self {
                title: title.to_owned(),
                input: RenameBox::message("终端 profile"),
                rows,
                shown: Vec::new(),
                selection: ListState::new([], SelectionMode::Single),
            };
            picker.filter();
            picker
        }

        /// The profiles that are shown now.
        pub fn rows(&self) -> Vec<&ProfileRow> {
            self.shown
                .iter()
                .filter_map(|index| self.rows.get(*index))
                .collect()
        }

        /// Which of the shown profiles is picked.
        pub fn selected(&self) -> usize {
            self.selection.cursor().unwrap_or(0)
        }

        /// The number of the profile that is picked, as a place in every
        /// profile.
        pub fn the_number_of_the_picked(&self) -> Option<usize> {
            self.selection.selected().first().copied()
        }

        /// The profile at that place on the screen.
        pub fn profile_at(&self, point: Point, viewport: Rect) -> Option<usize> {
            let count = self.shown.len();
            let row = picker_layout::layout(viewport, WIDTH, count).row_at([point.x, point.y])?;
            self.shown.get(row).copied()
        }

        /// The text that is written in the box.
        pub fn input(&self) -> &RenameBox {
            &self.input
        }

        /// Gives a key to the picker.
        pub fn handle_key<T: AsRef<str>>(
            &mut self,
            key: &Key<T>,
            text: Option<&str>,
            control: bool,
        ) -> PickerCommand {
            match key {
                Key::Named(NamedKey::Escape) => return PickerCommand::Close,
                Key::Named(NamedKey::Enter) => {
                    let Some(number) = self.the_number_of_the_picked() else {
                        return PickerCommand::None;
                    };
                    return PickerCommand::Choose(number);
                }
                Key::Named(NamedKey::ArrowDown) => {
                    self.select_next();
                    return PickerCommand::None;
                }
                Key::Named(NamedKey::ArrowUp) => {
                    self.select_previous();
                    return PickerCommand::None;
                }
                _ => {}
            }
            // Everything else goes into the box: the list follows the text.
            self.input.handle_key(key, text, control);
            self.filter();
            PickerCommand::None
        }

        /// Keeps the profiles that hold what is written.
        fn filter(&mut self) {
            let needle = self.input.text().trim();
            if needle.is_empty() {
                self.shown = (0..self.rows.len()).collect();
                self.sync_selection();
                return;
            }
            let mut scored: Vec<(i32, usize)> = self
                .rows
                .iter()
                .enumerate()
                .filter_map(|(index, row)| {
                    let score = mobius_ui::fuzzy::the_score_of_a_thing(
                        &row.label,
                        Some(&row.detail),
                        needle,
                    )
                    .map(|found| found.score)?;
                    Some((score, index))
                })
                .collect();
            scored.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
            self.shown = scored.into_iter().map(|(_, index)| index).collect();
            self.sync_selection();
        }

        fn sync_selection(&mut self) {
            self.selection.set_items(
                self.shown
                    .iter()
                    .map(|index| ListItem::new(*index, self.rows[*index].label.clone())),
            );
            self.selection.set_wrap(true);
            self.selection.move_cursor(Direction::Start, false, 1);
        }

        /// Picks the profile after this one.
        pub fn select_next(&mut self) {
            self.selection.move_cursor(Direction::Down, false, 1);
        }

        /// Picks the profile before this one.
        pub fn select_previous(&mut self) {
            self.selection.move_cursor(Direction::Up, false, 1);
        }
    }

    /// Draws the picker over the window.
    ///
    /// The box of the picker floats over the window: the editor is still
    /// there behind it, the way it is in VS Code.
    pub fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        picker: &ProfilePicker,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        let rows = picker.rows();
        let layout = picker_layout::layout(viewport, WIDTH, rows.len());
        let [x, y, width, height] = layout.bounds();
        let panel = Rect::new(x, y, width, height);
        // The box of the picker is drawn over the window, not under the text
        // of the editor.
        crate::picker_ui::floating_box::draw(
            scene,
            viewport,
            panel,
            theme.window.quick_input_background,
            2.0,
            theme,
        );

        // The line the text is written in.
        let header = Rect::new(
            panel.origin.x + PADDING,
            panel.origin.y + PADDING,
            panel.size.width - PADDING * 2.0,
            HEADER_HEIGHT,
        );
        let label = picker.title.clone();
        let label_width = measurer.measure(&label, 13.0).width;
        scene.push_overlay_text(
            label,
            Rect::new(
                header.origin.x,
                header.origin.y + 6.0,
                label_width + 4.0,
                20.0,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.description_foreground,
                font_size: 13.0,
                line_height: 20.0,
                family: TextFamily::SansSerif,
            },
        );
        let text = picker.input().text();
        let shown_text = if text.is_empty() {
            "（还没有写）"
        } else {
            text
        };
        scene.push_overlay_text(
            shown_text.to_owned(),
            Rect::new(
                header.origin.x + label_width + 8.0,
                header.origin.y + 4.0,
                (header.size.width - label_width - 16.0).max(1.0),
                24.0,
            ),
            TextStyle {
                clip: header,
                color: if text.is_empty() {
                    theme.window.input_placeholder_foreground
                } else {
                    theme.window.input_foreground
                },
                font_size: 14.0,
                line_height: 20.0,
                family: TextFamily::SansSerif,
            },
        );

        // The profiles.
        for (index, row) in rows.iter().take(layout.visible_rows()).enumerate() {
            let y = layout.first_row_y() + index as f32 * ITEM_HEIGHT;
            if index == picker.selected() {
                // The row that is picked is the one that stands out.
                scene.push_overlay_quad(
                    Rect::new(panel.origin.x, y, panel.size.width, ITEM_HEIGHT),
                    theme.window.quick_input_list_focus_background,
                    viewport,
                );
            }
            // The profile that is used now is said out loud: a person who
            // picks another one has to know which one it was.
            let name = if row.current {
                format!("{}（现在用的）", row.label)
            } else {
                row.label.clone()
            };
            let color = if row.current {
                theme.window.text_strong
            } else {
                theme.window.list_foreground
            };
            let left = panel.origin.x + PADDING + 4.0;
            scene.push_overlay_text(
                name,
                Rect::new(
                    left,
                    y + 2.0,
                    (panel.size.width * 0.6).max(20.0),
                    ITEM_HEIGHT,
                ),
                TextStyle {
                    clip: viewport,
                    color,
                    font_size: 14.0,
                    line_height: 20.0,
                    family: TextFamily::SansSerif,
                },
            );
            if !row.detail.is_empty() {
                let detail = if row.detected {
                    format!("{}（自动找到的）", row.detail)
                } else {
                    row.detail.clone()
                };
                let width = measurer.measure(&detail, 12.0).width;
                scene.push_overlay_text(
                    detail,
                    Rect::new(
                        panel.max_x() - PADDING - width - 4.0,
                        y + 4.0,
                        width + 2.0,
                        18.0,
                    ),
                    TextStyle {
                        clip: viewport,
                        color: theme.window.description_foreground,
                        font_size: 12.0,
                        line_height: 16.0,
                        family: TextFamily::SansSerif,
                    },
                );
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A key that the window names.
        fn named(key: NamedKey) -> Key<&'static str> {
            Key::Named(key)
        }

        /// A picker with two profiles.
        fn picker() -> ProfilePicker {
            ProfilePicker::open(
                "默认终端",
                vec![
                    ProfileRow {
                        label: "PowerShell".to_owned(),
                        detail: "powershell.exe".to_owned(),
                        current: true,
                        detected: false,
                    },
                    ProfileRow {
                        label: "Git Bash".to_owned(),
                        detail: "C:\\bin\\bash.exe".to_owned(),
                        current: false,
                        detected: true,
                    },
                ],
            )
        }

        #[test]
        fn the_profiles_are_shown_in_the_order_they_are_given_in() {
            let picker = picker();
            let rows = picker.rows();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].label, "PowerShell");
            assert_eq!(rows[1].label, "Git Bash");
            assert_eq!(picker.selected(), 0);
        }

        #[test]
        fn the_up_and_down_keys_walk_through_the_profiles() {
            let mut picker = picker();
            picker.handle_key(&named(NamedKey::ArrowDown), None, false);
            assert_eq!(picker.selected(), 1);
            picker.handle_key(&named(NamedKey::ArrowUp), None, false);
            assert_eq!(picker.selected(), 0);
        }

        #[test]
        fn what_is_written_narrows_the_list_down() {
            let mut picker = picker();
            picker.handle_key(&Key::Character("g"), Some("g"), false);
            assert_eq!(picker.rows().len(), 1);
            assert_eq!(picker.rows()[0].label, "Git Bash");
        }

        #[test]
        fn the_profile_that_is_picked_is_the_one_that_is_chosen() {
            let mut picker = picker();
            picker.handle_key(&named(NamedKey::ArrowDown), None, false);
            assert_eq!(
                picker.handle_key(&named(NamedKey::Enter), None, false),
                PickerCommand::Choose(1)
            );
        }

        #[test]
        fn the_escape_key_closes_the_picker() {
            let mut picker = picker();
            assert_eq!(
                picker.handle_key(&named(NamedKey::Escape), None, false),
                PickerCommand::Close
            );
        }

        /// The box of the picker floats over the window: the editor is still
        /// there behind it, the way it is in VS Code.
        #[test]
        fn the_box_of_the_profiles_floats_over_the_window() {
            let picker = picker();
            let viewport = Rect::new(0.0, 0.0, 1200.0, 800.0);
            let mut scene = FrameScene::default();
            let mut measurer = mobius_ui::MonospaceMeasurer::new(8.0);
            let theme = crate::theme::builtin::registry().default_theme().palette;
            draw(&mut scene, viewport, &picker, &mut measurer, &theme);

            // The window is not covered: nothing fills it up.
            assert!(
                !scene.quads.iter().any(|quad| {
                    quad.bounds.size.width >= viewport.size.width
                        && quad.bounds.size.height >= viewport.size.height
                }),
                "the picker covers the whole window"
            );
            // The box is over the text of the editor.
            assert!(
                scene.overlay_quads.iter().any(|quad| {
                    quad.bounds.size.width > 100.0
                        && quad.color == theme.window.quick_input_background
                }),
                "the box of the picker is not drawn over the window"
            );
            assert!(
                scene.glyph_runs.is_empty(),
                "the words of the picker are under the words of the editor"
            );
        }
    }
}
