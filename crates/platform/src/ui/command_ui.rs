pub(crate) mod command {
    //! The box that asks for a command.
    //!
    //! The task runner knows how to build the project on its own; this box is
    //! for the commands the editor does not know: the ones a person types.
    //!
    //! The commands that were run are kept, so that the last one can be run
    //! again without typing it a second time.

    use crate::rename::RenameBox;

    /// The box that asks for a command.
    pub struct CommandBox {
        /// The command that is being typed.
        text: RenameBox,
        /// Which of the commands in the history the box is on.
        ///
        /// Nothing means that what is in the box is not from the history.
        at: Option<usize>,
    }

    impl CommandBox {
        /// Opens the box, ready to take a command.
        pub fn new() -> Self {
            Self::titled("运行命令")
        }

        /// Opens the box with a title of its own.
        ///
        /// The terminal asks for a line of its own, and says so.
        pub fn titled(title: &str) -> Self {
            CommandBox {
                text: RenameBox::message(title),
                at: None,
            }
        }

        /// The command as it is now.
        pub fn text(&self) -> &str {
            self.text.text()
        }

        /// The text of the box, for the window to draw.
        pub fn field(&self) -> &RenameBox {
            &self.text
        }

        /// Puts a command into the box, the way the history does.
        pub fn set_text(&mut self, text: &str) {
            self.text.set_text(text);
        }

        /// Adds text at the caret of the command.
        ///
        /// The text that an input method composes goes into the box, not into
        /// the document behind it.
        pub fn type_text(&mut self, text: &str) {
            self.text.type_text(text);
        }

        /// Replaces a part of the command with something else.
        ///
        /// `start` and `length` say which part is to be replaced, and they are
        /// counted in bytes.
        pub fn replace(&mut self, start: usize, length: usize, text: &str) {
            self.text.replace(start, length, text);
        }

        /// Gives a key to the text of the command.
        ///
        /// Returns whether the key was one of the box's.
        pub fn handle_key<T: AsRef<str>>(
            &mut self,
            key: &winit::keyboard::Key<T>,
            text: Option<&str>,
            control: bool,
        ) -> bool {
            self.text.handle_key(key, text, control)
        }

        /// The command that was before this one in the history.
        ///
        /// The oldest one is the first that is asked for, and asking for it
        /// again stays there.
        pub fn previous(&mut self, history: &[String]) -> Option<String> {
            if history.is_empty() {
                return None;
            }
            let at = match self.at {
                Some(at) => at.saturating_sub(1),
                None => history.len() - 1,
            };
            self.at = Some(at);
            Some(history[at].clone())
        }

        /// The command that was after this one in the history.
        ///
        /// Past the newest one the box is empty again: what is being typed is
        /// a new command.
        pub fn next(&mut self, history: &[String]) -> Option<String> {
            let at = self.at?;
            let next = at + 1;
            if next >= history.len() {
                self.at = None;
                return Some(String::new());
            }
            self.at = Some(next);
            Some(history[next].clone())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_box_starts_empty_and_says_what_it_asks_for() {
            let box_ = CommandBox::new();
            assert_eq!(box_.text(), "");
            assert_eq!(box_.field().title(), "运行命令");
        }

        #[test]
        fn the_history_is_walked_back_and_forth() {
            let history = vec!["cargo build".to_owned(), "npm test".to_owned()];
            let mut box_ = CommandBox::new();

            // The newest one comes first.
            assert_eq!(box_.previous(&history).as_deref(), Some("npm test"));
            assert_eq!(box_.previous(&history).as_deref(), Some("cargo build"));
            // The oldest one stays there.
            assert_eq!(box_.previous(&history).as_deref(), Some("cargo build"));

            assert_eq!(box_.next(&history).as_deref(), Some("npm test"));
            // Past the newest one the box is empty again.
            assert_eq!(box_.next(&history).as_deref(), Some(""));
        }

        #[test]
        fn there_is_no_history_to_walk() {
            let mut box_ = CommandBox::new();
            assert_eq!(box_.previous(&[]), None);
            assert_eq!(box_.next(&[]), None);
        }
    }
}

pub(crate) mod command_palette {
    //! The panel that lists the commands of the editor.
    //!
    //! It is opened with `Ctrl+Shift+P`, the way VS Code opens its own: the
    //! panel shows every command the editor has, the person writes a few letters
    //! to narrow the list down, and the command that is picked is run.
    //!
    //! Running a command from the panel is the same thing as pressing its key:
    //! both go through the one place that knows what a command does.

    use mobius_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
    use mobius_ui::TextMeasurer;
    use winit::keyboard::{Key, NamedKey};

    use crate::commands::{Command, CommandRegistry, Context};
    use crate::i18n::{self, Translator};
    use crate::picker_layout::{self, HEADER_HEIGHT, ITEM_HEIGHT, PADDING, VISIBLE};
    use crate::rename::RenameBox;
    use crate::theme::Palette;
    use crate::when::ContextKeys;

    /// The width of the panel.
    const WIDTH: f32 = 640.0;

    /// What the panel wants the editor to do.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum PaletteCommand {
        /// Nothing.
        None,
        /// The panel is closed.
        Close,
        /// The command with that id is to be run.
        Run(String),
    }

    /// One command of the list.
    #[derive(Clone, Debug)]
    pub struct PaletteRow {
        /// The command itself.
        pub command: Command,
        /// Whether it can be used right now.
        pub enabled: bool,
    }

    /// The text of a command in the language of the interface.
    ///
    /// A key that no language has gives the key itself back, and a key that only
    /// the Chinese texts have gives the Chinese text. The title the command has
    /// is the last resort: a command always has a name that a person can read.
    fn translate(text: &str, fallback: &str) -> String {
        if text.starts_with("command.") {
            return fallback.to_owned();
        }
        text.to_owned()
    }

    /// The panel that lists the commands of the editor.
    pub struct CommandPalette {
        /// The text that is written to narrow the list down.
        input: RenameBox,
        /// Every command that is on offer.
        rows: Vec<PaletteRow>,
        /// The rows that are shown now, as places in `rows`.
        shown: Vec<usize>,
        /// Headless search, navigation, recency, and execution lifecycle.
        model: mobius_ui::command_palette::CommandPalette<String>,
        model_registry: mobius_ui::command::CommandRegistry<String, String>,
    }

    impl CommandPalette {
        /// Opens the panel with the commands that the editor has.
        ///
        /// The commands are shown in groups, the way a person reads them: the
        /// group of the command comes first, and the title of the command inside
        /// the group.
        ///
        /// The titles and the groups are **translated** into the language of the
        /// interface, so that the panel is looked for in the language it is
        /// written in. A command whose title has no translation keeps the title
        /// it has.
        pub fn open(
            registry: &CommandRegistry,
            context: &Context,
            keys: &ContextKeys,
            translator: &Translator,
            recent: &[String],
        ) -> Self {
            let mut rows: Vec<PaletteRow> = registry
                .all()
                .iter()
                .map(|command| {
                    let mut command = command.clone();
                    command.title = translate(
                        translator.t(&i18n::command_key(&command.id)),
                        &command.title,
                    );
                    command.category = translate(
                        translator.t(&i18n::category_key(&command.category)),
                        &command.category,
                    );
                    PaletteRow {
                        enabled: command.when.allows_with(context, keys),
                        command,
                    }
                })
                .collect();
            rows.sort_by(|left, right| {
                left.command
                    .category
                    .cmp(&right.command.category)
                    .then_with(|| left.command.title.cmp(&right.command.title))
            });
            let mut model_registry = mobius_ui::command::CommandRegistry::default();
            let mut model_context = Vec::new();
            let mut metadata = Vec::new();
            for row in &rows {
                let enabled_key = format!("enabled:{}", row.command.id);
                if row.enabled {
                    model_context.push(enabled_key.clone());
                }
                model_registry.register(mobius_ui::command::Command {
                    id: row.command.id.clone(),
                    label: row.command.title.clone(),
                    visible_when: Vec::new(),
                    enabled_when: vec![enabled_key],
                    disabled_when: Vec::new(),
                    checked_when: None,
                });
                metadata.push(mobius_ui::command_palette::PaletteMetadata {
                    id: row.command.id.clone(),
                    category: (!row.command.category.is_empty())
                        .then(|| row.command.category.clone()),
                    keywords: vec![row.command.id.clone()],
                    argument_hint: None,
                });
            }
            model_registry.set_context(model_context);
            let mut model = mobius_ui::command_palette::CommandPalette::new(metadata, 100);
            model.set_recent(recent.iter().cloned());
            model.search("", &model_registry);
            // The panel shows a window of the commands: the window follows the
            // command that is picked, so that the command that is picked is
            // always one of the commands that are on the screen.
            model.set_visible_rows(VISIBLE);
            let mut palette = Self {
                input: RenameBox::message("命令"),
                rows,
                shown: Vec::new(),
                model,
                model_registry,
            };
            palette.sync_shown();
            palette
        }

        /// The commands that are shown now.
        pub fn rows(&self) -> Vec<&PaletteRow> {
            self.shown
                .iter()
                .filter_map(|index| self.rows.get(*index))
                .collect()
        }

        /// The commands that are on the screen now.
        ///
        /// The list of the commands is longer than the panel: the panel shows a
        /// window of it, and the window follows the command that is picked.
        pub fn window_rows(&self) -> Vec<&PaletteRow> {
            self.model
                .visible_range()
                .filter_map(|index| {
                    let row = *self.shown.get(index)?;
                    self.rows.get(row)
                })
                .collect()
        }

        /// How many commands are on the screen now.
        pub fn window_len(&self) -> usize {
            self.model.visible_range().len()
        }

        /// Which of the commands is the first one that is on the screen.
        pub fn first_visible(&self) -> usize {
            self.model.first_visible()
        }

        pub fn command_at(&self, point: Point, viewport: Rect) -> Option<&Command> {
            let row = picker_layout::layout(viewport, WIDTH, self.window_len())
                .row_at([point.x, point.y])?;
            // The row under the pointer is a place in the window; the place in
            // the whole list is the first of the window plus that place.
            let index = self.first_visible() + row;
            let entry = self.rows.get(*self.shown.get(index)?)?;
            entry.enabled.then_some(&entry.command)
        }

        pub fn panel_bounds(&self, viewport: Rect) -> Rect {
            let [x, y, width, height] =
                picker_layout::layout(viewport, WIDTH, self.window_len()).bounds();
            Rect::new(x, y, width, height)
        }

        /// Which of the shown commands is picked.
        pub fn selected(&self) -> usize {
            self.model.cursor().unwrap_or(0)
        }

        /// Which of the commands that are on the screen is picked.
        pub fn selected_in_window(&self) -> usize {
            self.selected().saturating_sub(self.first_visible())
        }

        /// The command that is picked.
        pub fn selected_command(&self) -> Option<&Command> {
            self.shown
                .get(self.selected())
                .and_then(|index| self.rows.get(*index))
                .map(|row| &row.command)
        }

        /// The command at that place in the list.
        ///
        /// A click gives a place on the screen; the panel turns it into a place
        /// in the list with [`row_at`] and then asks for the command.
        pub fn command_at_row(&self, row: usize) -> Option<&Command> {
            self.shown
                .get(row)
                .and_then(|index| self.rows.get(*index))
                .map(|entry| &entry.command)
        }

        /// Puts the text in the box and keeps the commands that hold it.
        ///
        /// The quick open uses the panel as the list of its commands: the text is
        /// what is written in the box of the picker, without the `>` in front of
        /// it.
        pub fn set_the_text(&mut self, text: &str) {
            self.input.set_text(text);
            self.filter();
        }

        /// The text that is written in the box.
        pub fn input(&self) -> &RenameBox {
            &self.input
        }

        /// Puts composed text into the box.
        ///
        /// A machine with a Chinese input method does not send the letters one by
        /// one: it sends the text that was composed. The text goes into the box
        /// of the panel, the way it goes into the other boxes of the editor, and
        /// the list follows it.
        pub fn type_text(&mut self, text: &str) {
            self.input.type_text(text);
            self.filter();
        }

        /// Whether the panel has any command to show.
        pub fn is_empty(&self) -> bool {
            self.rows.is_empty()
        }

        /// Gives a key to the panel.
        pub fn handle_key<T: AsRef<str>>(
            &mut self,
            key: &Key<T>,
            text: Option<&str>,
            control: bool,
        ) -> PaletteCommand {
            match key {
                Key::Named(NamedKey::Escape) => return PaletteCommand::Close,
                Key::Named(NamedKey::Enter) => {
                    let selected = self.selected();
                    // A command that is not on the screen is not run: the person
                    // cannot see it, and cannot know what is being run.
                    if !self.model.is_visible(selected) {
                        return PaletteCommand::None;
                    }
                    let Some(mobius_ui::command_palette::PaletteEvent::Execute {
                        command,
                        token,
                        ..
                    }) = self.model.choose(selected)
                    else {
                        return PaletteCommand::None;
                    };
                    self.model.finish_execution(token, Ok(()));
                    return PaletteCommand::Run(command);
                }
                Key::Named(NamedKey::ArrowDown) => {
                    self.select_next();
                    return PaletteCommand::None;
                }
                Key::Named(NamedKey::ArrowUp) => {
                    self.select_previous();
                    return PaletteCommand::None;
                }
                _ => {}
            }
            // Everything else goes into the box: the list follows the text.
            self.input.handle_key(key, text, control);
            self.filter();
            PaletteCommand::None
        }

        /// Keeps the commands that hold what is written.
        ///
        /// The case of the letters does not count: `for` finds「格式化」as well
        /// as `FOR`. The group is looked at too: the name of an extension finds
        /// the commands of that extension.
        ///
        /// The letters of the word do not have to stand next to each other:
        /// `fb` finds `formatBar`, the way VS Code finds it. The command that
        /// matches the word best comes first, and the commands that were used
        /// lately come before the others when nothing has been written.
        fn filter(&mut self) {
            self.model
                .search(self.input.text().trim(), &self.model_registry);
            self.sync_shown();
        }

        /// The commands in the order they are shown when nothing has been written.
        ///
        /// The commands that were used lately come first, the newest first. The
        /// rest keep the order of their groups.
        fn sync_shown(&mut self) {
            self.shown = self
                .model
                .matches()
                .iter()
                .filter_map(|entry| self.rows.iter().position(|row| row.command.id == entry.id))
                .collect();
        }

        /// Picks the command after this one.
        pub fn select_next(&mut self) {
            self.model.move_cursor(true);
        }

        /// Picks the command before this one.
        pub fn select_previous(&mut self) {
            self.model.move_cursor(false);
        }
    }

    /// Draws the panel over the window.
    ///
    /// The panel floats over the window: the editor is still there behind it,
    /// the way it is in VS Code. The panel is drawn in the overlay layer, so it
    /// is over the text of the editor and not under it.
    pub fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        palette: &CommandPalette,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        let rows = palette.window_rows();
        let layout = picker_layout::layout(viewport, WIDTH, rows.len());
        let [x, y, width, height] = layout.bounds();
        let panel = Rect::new(x, y, width, height);
        {
            let mut painter = crate::ui_painter::UiPainter::new(
                scene,
                viewport,
                crate::ui_painter::PaintLayer::Overlay,
            );
            painter.fill(panel, theme.window.quick_input_background);
            // A line around the box: the box is over the text of the editor,
            // and its edge is what says where it ends.
            let border = theme.window.widget_border;
            painter.fill(
                Rect::new(panel.origin.x, panel.origin.y, panel.size.width, 1.0),
                border,
            );
            painter.fill(
                Rect::new(panel.origin.x, panel.max_y() - 1.0, panel.size.width, 1.0),
                border,
            );
            painter.fill(
                Rect::new(panel.origin.x, panel.origin.y, 1.0, panel.size.height),
                border,
            );
            painter.fill(
                Rect::new(panel.max_x() - 1.0, panel.origin.y, 1.0, panel.size.height),
                border,
            );
            // The line on the top of the box: it says that the box has the focus.
            painter.fill(
                Rect::new(panel.origin.x, panel.origin.y, panel.size.width, 2.0),
                theme.window.focus_border,
            );

            // The line the text is written in.
            let header = Rect::new(
                panel.origin.x + PADDING,
                panel.origin.y + PADDING,
                panel.size.width - PADDING * 2.0,
                HEADER_HEIGHT,
            );
            let label = "命令";
            let label_width = measurer.measure(label, 13.0).width;
            painter.text_style(
                label.to_owned(),
                Rect::new(
                    header.origin.x,
                    header.origin.y + 6.0,
                    label_width + 4.0,
                    20.0,
                ),
                TextStyle {
                    clip: viewport,
                    // The name of the box is said in the quiet colour of the theme.
                    color: theme.window.description_foreground,
                    font_size: 13.0,
                    line_height: 20.0,
                    family: TextFamily::SansSerif,
                },
            );
            let text = palette.input().text();
            let shown_text = if text.is_empty() {
                "（还没有写）"
            } else {
                text
            };
            let input_bounds = [
                header.origin.x + label_width + 8.0,
                header.origin.y + 4.0,
                (header.size.width - label_width - 16.0).max(1.0),
                24.0,
            ];
            let metrics = measurer.measure(text, 14.0);
            let input_layout = mobius_ui::text_input::TextInputLayout::new(
                input_bounds,
                &metrics,
                palette.input().caret(),
                20.0,
                [0.0, 2.0],
                None,
                0.0,
            );
            let origin = input_layout.text_origin();
            let clip = input_layout.text_viewport();
            painter.text_style(
                shown_text.to_owned(),
                Rect::new(origin[0], origin[1], metrics.width.max(clip[2]), clip[3]),
                TextStyle {
                    clip: Rect::new(clip[0], clip[1], clip[2], clip[3]),
                    color: if text.is_empty() {
                        // The text that is not written yet is a hint, not a text.
                        theme.window.input_placeholder_foreground
                    } else {
                        theme.window.input_foreground
                    },
                    font_size: 14.0,
                    line_height: 20.0,
                    family: TextFamily::SansSerif,
                },
            );
            let caret = input_layout.caret_rect(1.0, 20.0);
            painter.fill(
                Rect::new(caret[0], caret[1], caret[2], caret[3]),
                theme.window.focus_border,
            );
        }
        // The commands.
        draw_rows(
            scene,
            viewport,
            panel,
            &rows,
            palette.selected_in_window(),
            layout.first_row_y(),
            measurer,
            theme,
        );
    }

    /// Draws the commands of a list.
    ///
    /// The rows stand under a box: the panel of the commands draws them under
    /// its own header, and the picker of the files draws them when the box asks
    /// for commands. The rows are drawn over the text of the window, because the
    /// picker floats over the document.
    ///
    /// The rows that are given are the rows that are on the screen: the caller
    /// says how many fit, and which of them is the one that is picked.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_rows(
        scene: &mut FrameScene,
        viewport: Rect,
        panel: Rect,
        rows: &[&PaletteRow],
        selected: usize,
        first_y: f32,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        let mut painter = crate::ui_painter::UiPainter::new(
            scene,
            viewport,
            crate::ui_painter::PaintLayer::Overlay,
        );
        for (index, row) in rows.iter().enumerate() {
            let y = first_y + index as f32 * ITEM_HEIGHT;
            if index == selected {
                // The row that is picked is the one that stands out.
                painter.fill(
                    Rect::new(panel.origin.x, y, panel.size.width, ITEM_HEIGHT),
                    theme.window.quick_input_list_focus_background,
                );
            }
            // A command that cannot be used is drawn dim: it is there, but it is
            // not for now.
            let color = if row.enabled {
                theme.window.list_foreground
            } else {
                theme.window.text_faint
            };
            // The group the command belongs to is written before its name: the
            // person sees which group the command is in — for a command of an
            // extension, that group is the name of the extension.
            let left = panel.origin.x + PADDING + 4.0;
            let group = row.command.category.clone();
            let group_width = if group.is_empty() {
                0.0
            } else {
                measurer.measure(&group, 12.0).width
            };
            if !group.is_empty() {
                painter.text_style(
                    group,
                    Rect::new(left, y + 5.0, group_width + 2.0, 16.0),
                    TextStyle {
                        clip: viewport,
                        color: theme.window.description_foreground,
                        font_size: 12.0,
                        line_height: 16.0,
                        family: TextFamily::SansSerif,
                    },
                );
            }
            painter.text_style(
                row.command.title.clone(),
                Rect::new(
                    left + group_width + if group_width > 0.0 { 6.0 } else { 0.0 },
                    y + 2.0,
                    (panel.size.width * 0.7 - group_width).max(20.0),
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
            if let Some(keybinding) = row.command.keybinding.as_ref() {
                let keys = keybinding.text();
                let width = measurer.measure(&keys, 12.0).width;
                painter.text_style(
                    keys,
                    Rect::new(
                        panel.origin.x + panel.size.width - width - PADDING - 4.0,
                        y + 4.0,
                        width + 2.0,
                        18.0,
                    ),
                    TextStyle {
                        clip: viewport,
                        // The keys of the command are said quietly: they are the
                        // detail of the command, not the command itself.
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
        use crate::commands::When;

        fn registry() -> CommandRegistry {
            let mut registry = CommandRegistry::new();
            registry
                .register(
                    Command::new("editor.format", "格式化文档", "编辑")
                        .with_key("alt+shift+f")
                        .expect("the key is read"),
                )
                .expect("the command is added");
            registry
                .register(
                    Command::new("editor.rename", "重命名", "编辑").when(When::HasNameAtCaret),
                )
                .expect("the command is added");
            registry
                .register(
                    Command::new("terminal.open", "打开终端", "终端")
                        .with_key("ctrl+shift+t")
                        .expect("the key is read"),
                )
                .expect("the command is added");
            registry
        }

        /// The translator the tests use: the language of the editor itself.
        fn translator() -> Translator {
            Translator::new(i18n::Locale::ZhCn)
        }

        /// A registry with more commands than the panel shows at once.
        fn a_long_registry(count: usize) -> CommandRegistry {
            let mut registry = CommandRegistry::new();
            for number in 0..count {
                registry
                    .register(Command::new(
                        &format!("test.command{number}"),
                        &format!("命令 {number}"),
                        "测试",
                    ))
                    .expect("the command is added");
            }
            registry
        }

        /// A panel that shows more commands than fit on the screen.
        fn a_long_palette() -> CommandPalette {
            CommandPalette::open(
                &a_long_registry(25),
                &Context::default(),
                &ContextKeys::new(),
                &translator(),
                &[],
            )
        }

        #[test]
        fn the_panel_lists_the_commands_of_the_editor() {
            let palette = CommandPalette::open(
                &registry(),
                &Context::default(),
                &ContextKeys::new(),
                &translator(),
                &[],
            );
            let titles: Vec<&str> = palette
                .rows()
                .into_iter()
                .map(|row| row.command.title.as_str())
                .collect();
            // The commands are shown in groups: the group comes first, and the
            // title inside the group.
            assert_eq!(titles, vec!["打开终端", "格式化文档", "重命名"]);
        }

        #[test]
        fn writing_in_the_box_narrows_the_list_down() {
            let mut palette = CommandPalette::open(
                &registry(),
                &Context::default(),
                &ContextKeys::new(),
                &translator(),
                &[],
            );
            for letter in ["t", "e", "r"] {
                palette.handle_key(&Key::Character(letter), Some(letter), false);
            }
            let titles: Vec<&str> = palette
                .rows()
                .iter()
                .map(|row| row.command.title.as_str())
                .collect();
            assert_eq!(titles, vec!["打开终端"]);
        }

        #[test]
        fn the_letters_are_matched_without_the_case_counting() {
            let mut palette = CommandPalette::open(
                &registry(),
                &Context::default(),
                &ContextKeys::new(),
                &translator(),
                &[],
            );
            palette.handle_key(&Key::Character("F"), Some("F"), false);
            let titles: Vec<&str> = palette
                .rows()
                .iter()
                .map(|row| row.command.title.as_str())
                .collect();
            assert_eq!(titles, vec!["格式化文档"]);
        }

        #[test]
        fn a_command_that_cannot_be_used_is_still_listed() {
            let palette = CommandPalette::open(
                &registry(),
                &Context::default(),
                &ContextKeys::new(),
                &translator(),
                &[],
            );
            let rename = palette
                .rows()
                .into_iter()
                .find(|row| row.command.id == "editor.rename")
                .expect("the command is listed");
            assert!(!rename.enabled, "there is no name at the caret");
        }

        #[test]
        fn the_enter_key_runs_the_command_that_is_picked() {
            let mut palette = CommandPalette::open(
                &registry(),
                &Context::default(),
                &ContextKeys::new(),
                &translator(),
                &[],
            );
            // The first command of the list is picked: the down key takes the
            // next one.
            palette.handle_key(&Key::<&str>::Named(NamedKey::ArrowDown), None, false);
            let command = palette.handle_key(&Key::<&str>::Named(NamedKey::Enter), None, false);
            assert_eq!(command, PaletteCommand::Run("editor.format".to_owned()));
        }

        #[test]
        fn the_group_of_a_command_is_what_is_written_to_find_it() {
            let mut palette = CommandPalette::open(
                &registry(),
                &Context::default(),
                &ContextKeys::new(),
                &translator(),
                &[],
            );
            // The group is part of what the panel looks for: the name of an
            // extension finds the commands of that extension.
            for letter in ["终", "端"] {
                palette.handle_key(&Key::Character(letter), Some(letter), false);
            }
            let titles: Vec<&str> = palette
                .rows()
                .iter()
                .map(|row| row.command.title.as_str())
                .collect();
            assert_eq!(titles, vec!["打开终端"]);
        }

        #[test]
        fn the_group_of_a_command_is_carried_by_its_row() {
            let palette = CommandPalette::open(
                &registry(),
                &Context::default(),
                &ContextKeys::new(),
                &translator(),
                &[],
            );
            let row = palette
                .rows()
                .into_iter()
                .find(|row| row.command.id == "editor.format")
                .expect("the command is listed");
            assert_eq!(row.command.category, "编辑", "the group is in the row");
        }

        /// The panel floats over the window: the editor is still there behind
        /// it, the way it is in VS Code.
        #[test]
        fn the_panel_floats_over_the_window() {
            let palette = CommandPalette::open(
                &registry(),
                &Context::default(),
                &ContextKeys::new(),
                &translator(),
                &[],
            );
            let viewport = Rect::new(0.0, 0.0, 1200.0, 800.0);
            let mut scene = FrameScene::default();
            let mut measurer = mobius_ui::MonospaceMeasurer::new(8.0);
            let theme = crate::theme::builtin::registry().default_theme().palette;
            draw(&mut scene, viewport, &palette, &mut measurer, &theme);

            // The window is not covered: nothing fills it up.
            assert!(
                !scene.quads.iter().any(|quad| {
                    quad.bounds.size.width >= viewport.size.width
                        && quad.bounds.size.height >= viewport.size.height
                }),
                "the panel covers the whole window"
            );
            // The panel is over the text of the editor: its ground and its
            // words are drawn after the words of the window.
            let panel = palette.panel_bounds(viewport);
            assert!(
                scene.overlay_quads.iter().any(|quad| {
                    quad.bounds == panel && quad.color == theme.window.quick_input_background
                }),
                "the ground of the panel is not drawn over the window"
            );
            assert!(
                scene.glyph_runs.is_empty(),
                "the words of the panel are under the words of the editor"
            );
            assert!(
                !scene.overlay_glyph_runs.is_empty(),
                "the words of the panel are drawn"
            );
        }

        #[test]
        fn the_escape_key_closes_the_panel() {
            let mut palette = CommandPalette::open(
                &registry(),
                &Context::default(),
                &ContextKeys::new(),
                &translator(),
                &[],
            );
            assert_eq!(
                palette.handle_key(&Key::<&str>::Named(NamedKey::Escape), None, false),
                PaletteCommand::Close
            );
        }

        #[test]
        fn the_letters_of_the_word_may_stand_apart() {
            let mut palette = CommandPalette::open(
                &registry(),
                &Context::default(),
                &ContextKeys::new(),
                &translator(),
                &[],
            );
            // The word is in the id of the command, spread over it: `fmt` finds
            // `editor.format`, the way VS Code finds it.
            for letter in ["f", "m", "t"] {
                palette.handle_key(&Key::Character(letter), Some(letter), false);
            }
            let ids: Vec<&str> = palette
                .rows()
                .iter()
                .map(|row| row.command.id.as_str())
                .collect();
            assert_eq!(ids, vec!["editor.format"]);
        }

        #[test]
        fn the_commands_that_were_used_lately_come_first() {
            let palette = CommandPalette::open(
                &registry(),
                &Context::default(),
                &ContextKeys::new(),
                &translator(),
                &["editor.rename".to_owned()],
            );
            let ids: Vec<&str> = palette
                .rows()
                .iter()
                .map(|row| row.command.id.as_str())
                .collect();
            assert_eq!(
                ids,
                vec!["editor.rename", "terminal.open", "editor.format"],
                "the command that was used lately comes first, the rest keep the order of their groups"
            );
        }

        #[test]
        fn the_window_of_the_commands_follows_the_cursor() {
            let mut palette = a_long_palette();
            assert_eq!(
                palette.rows().len(),
                25,
                "the list is longer than the panel"
            );
            assert_eq!(
                palette.window_len(),
                VISIBLE,
                "the panel shows only what fits on the screen"
            );
            assert_eq!(palette.first_visible(), 0, "the window is at the top");

            for _ in 0..15 {
                palette.handle_key(&Key::<&str>::Named(NamedKey::ArrowDown), None, false);
            }
            assert_eq!(palette.selected(), 15);
            assert_eq!(
                palette.first_visible(),
                6,
                "the window followed the cursor down the list"
            );
            assert_eq!(
                palette.window_len(),
                VISIBLE,
                "the panel is the same height it was"
            );
            assert!(
                palette.selected_in_window() < palette.window_len(),
                "the command that is picked is on the screen"
            );
        }

        #[test]
        fn the_enter_key_runs_the_command_that_is_highlighted() {
            let mut palette = a_long_palette();
            // The cursor walks past the bottom of the panel: the window follows
            // it, so the command that is picked is still on the screen.
            for _ in 0..15 {
                palette.handle_key(&Key::<&str>::Named(NamedKey::ArrowDown), None, false);
            }
            let highlighted = palette.selected_in_window();
            assert!(
                highlighted < palette.window_len(),
                "the command that is picked is on the screen"
            );
            let seen = palette.window_rows()[highlighted].command.id.clone();

            let command = palette.handle_key(&Key::<&str>::Named(NamedKey::Enter), None, false);
            assert_eq!(
                command,
                PaletteCommand::Run(seen),
                "the enter key runs the command that is highlighted"
            );
        }

        #[test]
        fn a_click_picks_the_command_that_is_under_the_pointer() {
            let mut palette = a_long_palette();
            for _ in 0..15 {
                palette.handle_key(&Key::<&str>::Named(NamedKey::ArrowDown), None, false);
            }
            let viewport = Rect::new(0.0, 0.0, 1200.0, 800.0);
            let panel = palette.panel_bounds(viewport);
            let first_y = panel.origin.y + PADDING + HEADER_HEIGHT;
            // The third row of the window that is on the screen.
            let point = Point {
                x: panel.origin.x + 20.0,
                y: first_y + 2.0 * ITEM_HEIGHT + 4.0,
            };
            let command = palette
                .command_at(point, viewport)
                .expect("a command is under the pointer");
            let expected = palette.window_rows()[2].command.id.clone();
            assert_eq!(command.id, expected, "the click picks the row it is on");
        }
    }
}

pub(crate) mod quick_open {
    //! The file picker opened by Ctrl+P.

    use crate::command_palette::CommandPalette;
    use crate::goto_line::GotoLine;
    use crate::rename::RenameBox;
    use crate::theme::Palette;
    use mobius_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
    use mobius_ui::{
        TextMeasurer,
        action::Direction,
        list_state::{ListItem, ListState, SelectionMode},
        quick_pick_state::{QuickPickAction, QuickPickItem, QuickPickRow, QuickPickState},
    };
    use mobius_workspace::ignore::{self, IgnoreRules};
    use mobius_workspace::index::SymbolEntry;
    use mobius_workspace::tree;
    use mobius_workspace::worktree::Worktree;
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{self, Receiver, TryRecvError};
    use std::time::{Duration, Instant};
    use winit::keyboard::{Key, NamedKey};

    const ROW_HEIGHT: f32 = 24.0;
    const REFRESH_INTERVAL: Duration = Duration::from_secs(1);
    const VISIBLE_ROWS: usize = 12;
    /// The width of the picker.
    const WIDTH: f32 = 640.0;
    /// The room the text that is written in is given before the list starts.
    const HEADER_HEIGHT: f32 = 40.0;
    /// The line between the text and the last row.
    const BOTTOM_PADDING: f32 = 2.0;
    /// How far below the top of the text the picker sits.
    const TOP_GAP: f32 = 12.0;
    /// The most files that are listed: a project that has more than this is not
    /// made easier to search by listing all of them.
    const MAX_FILES: usize = 5000;

    /// What the picker shows now.
    ///
    /// The first character of the box says: a `>` asks for the commands of the
    /// editor, a `:` asks for a line, an `@` asks for a symbol in the open file, and anything else
    /// asks for the files of the project. The character stays in the box, and
    /// deleting it asks for the files again. This is what VS Code does.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Mode {
        /// The files of the project.
        Files,
        /// The commands of the editor.
        Commands,
        /// A line of the file that is open.
        Line,
        Symbols,
    }

    /// What the picker wants the editor to do.
    pub enum Command {
        /// Nothing.
        None,
        /// The picker is closed.
        Close,
        /// The file is opened.
        Open(PathBuf),
        /// The command with that id is run.
        Run(String),
        /// The caret goes to that line, and to that column of it when one is
        /// named.
        GoTo { line: u32, column: Option<u32> },
    }

    pub struct QuickOpen {
        input: RenameBox,
        roots: Vec<PathBuf>,
        files: Vec<PathBuf>,
        file_picker: QuickPickState<PathBuf>,
        symbol_list: ListState<usize>,
        worktree: Worktree,
        /// What git said is ignored, per root. Asking git is slower than walking
        /// the folders, so the answer is asked for once and kept: a refresh walks
        /// the folders again, it does not ask git again.
        git_ignored: Vec<Option<HashSet<String>>>,
        next_refresh: Instant,
        refresh: Option<Receiver<Vec<PathBuf>>>,
        /// The files that were opened lately, the newest first.
        ///
        /// They come before the others when nothing has been written: the person
        /// reaches for the same file every day.
        recent: Vec<PathBuf>,
        /// The commands of the editor, for the `>` in the box.
        ///
        /// It is the same list the command palette shows: the picker does not
        /// know about commands, it asks the panel of the commands for them.
        commands: Option<CommandPalette>,
        /// The lines of the file that is open, for the `:` in the box.
        line: Option<GotoLine>,
        symbols: Vec<SymbolEntry>,
        shown_symbols: Vec<usize>,
    }

    impl QuickOpen {
        #[cfg(test)]
        pub fn new(roots: Vec<PathBuf>) -> Self {
            Self::with_worktree_and_recent(roots, &Worktree::default(), Vec::new(), None)
        }

        pub fn with_worktree_and_recent(
            roots: Vec<PathBuf>,
            worktree: &Worktree,
            recent: Vec<PathBuf>,
            commands: Option<CommandPalette>,
        ) -> Self {
            let git_ignored: Vec<_> = roots
                .iter()
                .map(|root| ignore::ignored_by_git(root))
                .collect();
            let files = list_files(worktree, &roots, &git_ignored);
            let file_picker =
                QuickPickState::new(file_items(&roots, &files, &recent), SelectionMode::Single);
            Self {
                input: RenameBox::message("快速打开"),
                roots,
                files,
                file_picker,
                symbol_list: list_state(Vec::new()),
                worktree: worktree.clone(),
                git_ignored,
                next_refresh: Instant::now() + REFRESH_INTERVAL,
                refresh: None,
                recent,
                commands,
                line: None,
                symbols: Vec::new(),
                shown_symbols: Vec::new(),
            }
        }

        /// Polls the background directory refresh. Returns true when the picker changed.
        pub fn poll_refresh(&mut self, now: Instant) -> bool {
            if let Some(refresh) = &self.refresh {
                let result = match refresh.try_recv() {
                    Ok(files) => Some(files),
                    Err(TryRecvError::Empty) => return false,
                    Err(TryRecvError::Disconnected) => None,
                };
                self.refresh = None;
                self.next_refresh = now + REFRESH_INTERVAL;
                return result.is_some_and(|files| self.replace_files(files));
            }
            if now >= self.next_refresh {
                let roots = self.roots.clone();
                let worktree = self.worktree.clone();
                let git_ignored = self.git_ignored.clone();
                let (sender, receiver) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = sender.send(list_files(&worktree, &roots, &git_ignored));
                });
                self.refresh = Some(receiver);
            }
            false
        }

        fn replace_files(&mut self, files: Vec<PathBuf>) -> bool {
            if files == self.files {
                return false;
            }
            let old_row = self.file_picker.highlighted().unwrap_or(0);
            let old_item_position = self.file_picker.rows()[..old_row]
                .iter()
                .filter(|row| matches!(row, QuickPickRow::Item { .. }))
                .count();
            let selected_path = self.path_at(old_row);
            self.files = files;
            if self.mode() != Mode::Files {
                return false;
            }
            self.file_picker
                .set_items(file_items(&self.roots, &self.files, &self.recent));
            let query = self.the_needle().trim().to_owned();
            self.file_picker.set_query(query);
            if selected_path.is_some_and(|path| !self.files.contains(&path)) {
                self.file_picker
                    .move_highlight(Direction::Start, VISIBLE_ROWS);
                let item_count = self
                    .file_picker
                    .rows()
                    .iter()
                    .filter(|row| matches!(row, QuickPickRow::Item { .. }))
                    .count();
                for _ in 0..old_item_position.min(item_count.saturating_sub(1)) {
                    self.file_picker
                        .move_highlight(Direction::Down, VISIBLE_ROWS);
                }
            }
            true
        }

        #[cfg(test)]
        pub fn shown(&self) -> impl Iterator<Item = &PathBuf> {
            self.file_picker.rows().iter().filter_map(|row| {
                let QuickPickRow::Item { source_index, .. } = row else {
                    return None;
                };
                self.file_picker
                    .items()
                    .get(*source_index)
                    .map(|item| &item.id)
            })
        }
        pub fn selected(&self) -> usize {
            match self.mode() {
                Mode::Files => self.file_picker.highlighted().unwrap_or(0),
                Mode::Commands => self.commands.as_ref().map_or(0, CommandPalette::selected),
                Mode::Line => self.line.as_ref().map_or(0, GotoLine::selected),
                Mode::Symbols => self.symbol_list.cursor().unwrap_or(0),
            }
        }
        pub fn input(&self) -> &RenameBox {
            &self.input
        }

        /// What the box asks for now.
        ///
        /// The first character of the box says it: a `>` asks for the commands,
        /// a `:` for a line of the file that is open.
        pub fn mode(&self) -> Mode {
            match self.input.text().chars().next() {
                Some('>') => Mode::Commands,
                Some(':') => Mode::Line,
                Some('@') => Mode::Symbols,
                _ => Mode::Files,
            }
        }

        /// The name of the box, which says what it is asking for.
        pub fn label(&self) -> &'static str {
            match self.mode() {
                Mode::Files => "快速打开",
                Mode::Commands => "命令",
                Mode::Line => "跳到行",
                Mode::Symbols => "文件符号",
            }
        }

        /// The text the list is filtered by: the text **after** the prefix.
        ///
        /// The prefix stays in the box: the person sees what they asked for, and
        /// deleting it asks for something else.
        fn the_needle(&self) -> &str {
            let text = self.input.text();
            match self.mode() {
                Mode::Files => text,
                Mode::Commands => text.strip_prefix('>').unwrap_or(text),
                Mode::Line => text.strip_prefix(':').unwrap_or(text),
                Mode::Symbols => text.strip_prefix('@').unwrap_or(text),
            }
        }

        /// How many files the list has now.
        pub fn len(&self) -> usize {
            match self.mode() {
                Mode::Files => self.file_picker.rows().len(),
                Mode::Commands => self
                    .commands
                    .as_ref()
                    .map_or(0, |commands| commands.rows().len()),
                Mode::Line => self.line.as_ref().map_or(0, |line| line.len()),
                Mode::Symbols => self.shown_symbols.len(),
            }
        }

        /// Puts other text into the box.
        ///
        /// The first character says what the list shows: a `:` at the start asks
        /// for a line of the file that is open. The box of the jump to a line
        /// opens with it, so that the person is asked for a number and not for a
        /// file.
        pub fn set_the_text(&mut self, text: &str) {
            self.input.set_text(text);
            self.filter();
        }

        /// Whether the list has nothing to show.
        pub fn is_empty(&self) -> bool {
            self.len() == 0
        }

        /// Puts the lines of the file that is open in the box.
        ///
        /// The lines are read by the editor: the picker knows nothing about the
        /// file, only about the numbers.
        pub fn set_the_lines(&mut self, lines: Vec<String>) {
            self.line = Some(GotoLine::new(lines));
            self.filter();
        }

        /// Whether the box has the lines of the file that is open.
        pub fn has_the_lines(&self) -> bool {
            self.line.is_some()
        }

        /// The file at that place in the list, counted from the top of the list.
        ///
        /// A click gives a place on the screen; the panel turns it into a place in
        /// the list with [`row_at`] and then asks for the path.
        pub fn path_at(&self, row: usize) -> Option<PathBuf> {
            let QuickPickRow::Item { source_index, .. } = self.file_picker.rows().get(row)? else {
                return None;
            };
            self.file_picker
                .items()
                .get(*source_index)
                .map(|item| item.id.clone())
        }

        /// What is at that place in the list.
        ///
        /// It is a file, a command, or a line, according to what the box asks
        /// for.
        pub fn command_at(&self, row: usize) -> Command {
            match self.mode() {
                Mode::Files => self
                    .path_at(row)
                    .map(Command::Open)
                    .unwrap_or(Command::None),
                Mode::Commands => self
                    .commands
                    .as_ref()
                    .and_then(|commands| commands.command_at_row(row))
                    .map(|command| Command::Run(command.id.clone()))
                    .unwrap_or(Command::None),
                Mode::Line => self
                    .line
                    .as_ref()
                    .and_then(|line| line.the_place_at(row))
                    .map(|(line, column)| Command::GoTo { line, column })
                    .unwrap_or(Command::None),
                Mode::Symbols => self.shown_symbols.get(row).map_or(Command::None, |&index| {
                    let symbol = &self.symbols[index];
                    Command::GoTo {
                        line: symbol.line as u32,
                        column: None,
                    }
                }),
            }
        }

        fn filter(&mut self) {
            match self.mode() {
                Mode::Files => self.filter_the_files(),
                Mode::Commands => {
                    let needle = self.the_needle().to_owned();
                    if let Some(commands) = self.commands.as_mut() {
                        commands.set_the_text(&needle);
                    }
                }
                Mode::Line => {
                    let needle = self.the_needle().to_owned();
                    if let Some(line) = self.line.as_mut() {
                        line.set_the_text(&needle);
                    }
                }
                Mode::Symbols => self.filter_symbols(),
            }
        }

        pub fn set_symbols(&mut self, symbols: Vec<SymbolEntry>) {
            self.symbols = symbols;
            self.filter_symbols();
        }

        fn filter_symbols(&mut self) {
            let needle = self.the_needle().trim().to_lowercase();
            self.shown_symbols = self
                .symbols
                .iter()
                .enumerate()
                .filter(|(_, symbol)| symbol.name.to_lowercase().contains(&needle))
                .map(|(index, _)| index)
                .collect();
            self.symbol_list.set_items(
                self.shown_symbols
                    .iter()
                    .map(|index| ListItem::new(*index, self.symbols[*index].name.clone())),
            );
            select_first_if_needed(&mut self.symbol_list);
        }

        /// Keeps the files that hold what is written.
        fn filter_the_files(&mut self) {
            let query = self.input.text().trim();
            self.file_picker.set_query(query);
        }
        pub fn handle<T: AsRef<str>>(
            &mut self,
            key: &Key<T>,
            text: Option<&str>,
            control: bool,
        ) -> Command {
            match key {
                Key::Named(NamedKey::Escape) => return Command::Close,
                Key::Named(NamedKey::Enter) => return self.pick(),
                Key::Named(NamedKey::ArrowDown) => {
                    self.move_down();
                    return Command::None;
                }
                Key::Named(NamedKey::ArrowUp) => {
                    self.move_up();
                    return Command::None;
                }
                _ => {}
            }
            self.input.handle_key(key, text, control);
            // The first character of the box says what the list shows, so the
            // list is filtered again: the person may have typed a `>` or a `:`.
            self.filter();
            Command::None
        }

        /// What the picked row means.
        fn pick(&mut self) -> Command {
            match self.mode() {
                Mode::Files => match self.file_picker.choose_highlighted() {
                    Some(QuickPickAction::Choose(path)) => Command::Open(path),
                    _ => Command::None,
                },
                Mode::Commands => self
                    .commands
                    .as_ref()
                    .and_then(|commands| commands.selected_command())
                    .map(|command| Command::Run(command.id.clone()))
                    .unwrap_or(Command::None),
                Mode::Line => self
                    .line
                    .as_ref()
                    .and_then(GotoLine::picked_place)
                    .map(|(line, column)| Command::GoTo { line, column })
                    .unwrap_or(Command::None),
                Mode::Symbols => self.command_at(self.symbol_list.cursor().unwrap_or(0)),
            }
        }

        /// Picks the row after this one.
        fn move_down(&mut self) {
            match self.mode() {
                Mode::Symbols => {
                    self.symbol_list
                        .move_cursor(Direction::Down, false, VISIBLE_ROWS);
                }
                Mode::Files => {
                    self.file_picker
                        .move_highlight(Direction::Down, VISIBLE_ROWS);
                }
                Mode::Commands => {
                    if let Some(commands) = self.commands.as_mut() {
                        commands.select_next();
                    }
                }
                Mode::Line => {
                    if let Some(line) = self.line.as_mut() {
                        line.select_next();
                    }
                }
            }
        }

        /// Picks the row before this one.
        fn move_up(&mut self) {
            match self.mode() {
                Mode::Symbols => {
                    self.symbol_list
                        .move_cursor(Direction::Up, false, VISIBLE_ROWS);
                }
                Mode::Files => {
                    self.file_picker.move_highlight(Direction::Up, VISIBLE_ROWS);
                }
                Mode::Commands => {
                    if let Some(commands) = self.commands.as_mut() {
                        commands.select_previous();
                    }
                }
                Mode::Line => {
                    if let Some(line) = self.line.as_mut() {
                        line.select_previous();
                    }
                }
            }
        }
    }

    fn list_state(items: Vec<ListItem<usize>>) -> ListState<usize> {
        let mut state = ListState::new(items, SelectionMode::Single);
        state.set_wrap(true);
        select_first_if_needed(&mut state);
        state
    }

    fn select_first_if_needed(state: &mut ListState<usize>) {
        if state.cursor().is_none() {
            state.move_cursor(Direction::Start, false, VISIBLE_ROWS);
        }
    }

    fn file_items(
        roots: &[PathBuf],
        files: &[PathBuf],
        recent: &[PathBuf],
    ) -> Vec<QuickPickItem<PathBuf>> {
        let mut ordered = Vec::with_capacity(files.len());
        let available: HashSet<_> = files.iter().collect();
        let recent_files: HashSet<_> = recent.iter().collect();
        let mut seen = HashSet::with_capacity(files.len());
        for path in recent {
            if available.contains(path) && seen.insert(path.clone()) {
                ordered.push(path.clone());
            }
        }
        for path in files {
            if seen.insert(path.clone()) {
                ordered.push(path.clone());
            }
        }
        ordered
            .into_iter()
            .map(|path| {
                let relative = roots
                    .iter()
                    .find_map(|root| path.strip_prefix(root).ok())
                    .unwrap_or(&path);
                let label = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                let description = relative
                    .parent()
                    .map(|parent| parent.to_string_lossy().replace('\\', "/"))
                    .filter(|parent| !parent.is_empty())
                    .unwrap_or_default();
                let group = if recent_files.contains(&path) {
                    Some("最近打开".to_owned())
                } else {
                    None
                };
                QuickPickItem {
                    id: path,
                    label,
                    description,
                    group,
                    enabled: true,
                }
            })
            .collect()
    }

    /// The files of the project that can be picked.
    ///
    /// The list is the same project the explorer and the search see: the build
    /// directories are left out, and so are the files that `.gitignore` (or git
    /// itself) says are not part of the project. A picker that offered the logs of
    /// the last check or the contents of `target` would hide the files a person is
    /// looking for under things that are not source.
    fn list_files(
        worktree: &Worktree,
        roots: &[PathBuf],
        git_ignored: &[Option<HashSet<String>>],
    ) -> Vec<PathBuf> {
        let mut ignored = tree::ignored_directories();
        // The directory is not part of the project, and it is big: walking it
        // would spend the walk on the history of the project instead of on the
        // project.
        ignored.push(".git".to_owned());
        let mut files = Vec::new();
        for (root, ignored_by_git) in roots.iter().zip(git_ignored) {
            collect(
                worktree,
                root,
                root,
                &IgnoreRules::new(),
                &ignored,
                ignored_by_git.as_ref(),
                &mut files,
            );
        }
        files.sort_by_cached_key(|path| (path.to_string_lossy().to_lowercase(), path.clone()));
        files.dedup();
        files
    }

    fn collect(
        worktree: &Worktree,
        root: &Path,
        folder: &Path,
        rules: &IgnoreRules,
        ignored: &[String],
        git_ignored: Option<&HashSet<String>>,
        out: &mut Vec<PathBuf>,
    ) {
        if out.len() >= MAX_FILES {
            return;
        }
        let mut rules = rules.clone();
        rules.read(folder);
        let Ok(entries) = worktree.entries(folder) else {
            return;
        };
        for entry in entries.iter() {
            let path = &entry.path;
            let relative = path
                .strip_prefix(root)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            if entry.kind.is_dir() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                let ignored_directory = format!("{relative}/");
                if tree::is_ignored_directory(name, ignored)
                    || rules.is_ignored(path, true)
                    || git_ignored.is_some_and(|set| set.contains(&ignored_directory))
                {
                    continue;
                }
                collect(worktree, root, path, &rules, ignored, git_ignored, out);
            } else if entry.kind.is_file() {
                if git_ignored.is_some_and(|set| set.contains(&relative))
                    || rules.is_ignored(path, false)
                {
                    continue;
                }
                out.push(path.clone());
            }
            if out.len() >= MAX_FILES {
                break;
            }
        }
    }

    /// The place of the picker on the screen.
    ///
    /// The picker is the same width as the panel of the commands and sits at the
    /// top of the text, centered over the window. It is not put against the left
    /// edge: there it would read as a submenu of the menu of the bar that happened
    /// to be open.
    fn panel_rect(viewport: Rect, body: Rect, rows: usize) -> Rect {
        let width = WIDTH
            .min((viewport.size.width - 40.0).max(200.0))
            .min(viewport.size.width);
        let height =
            HEADER_HEIGHT + rows.clamp(1, VISIBLE_ROWS) as f32 * ROW_HEIGHT + BOTTOM_PADDING;
        Rect::new(
            viewport.origin.x + (viewport.size.width - width) / 2.0,
            body.origin.y + TOP_GAP,
            width,
            height,
        )
    }

    /// The place of the picker on the screen, for the checks and for the drawing.
    pub(crate) fn panel_bounds(viewport: Rect, body: Rect, panel: &QuickOpen) -> Rect {
        panel_rect(viewport, body, panel.len())
    }

    /// The first row of the list that is drawn.
    fn first_row(panel: &QuickOpen) -> usize {
        match panel.mode() {
            Mode::Files | Mode::Symbols => panel.selected().saturating_sub(VISIBLE_ROWS - 1),
            Mode::Commands => panel.commands.as_ref().map_or(0, |commands| {
                commands.selected().saturating_sub(VISIBLE_ROWS - 1)
            }),
            Mode::Line => panel
                .line
                .as_ref()
                .map_or(0, |line| line.selected().saturating_sub(VISIBLE_ROWS - 1)),
        }
    }

    /// The row of the list under that point, as a place in the whole list.
    pub fn row_at(viewport: Rect, body: Rect, panel: &QuickOpen, point: Point) -> Option<usize> {
        let rect = panel_bounds(viewport, body, panel);
        let first = first_row(panel);
        let shown = panel.len().saturating_sub(first).min(VISIBLE_ROWS);
        if !rect.contains(point) || shown == 0 {
            return None;
        }
        let y = point.y - (rect.origin.y + HEADER_HEIGHT);
        if y < 0.0 {
            return None;
        }
        let row = (y / ROW_HEIGHT) as usize;
        (row < shown).then_some(first + row)
    }

    /// Whether that point is anywhere on the picker, list or not.
    pub fn contains(viewport: Rect, body: Rect, panel: &QuickOpen, point: Point) -> bool {
        panel_bounds(viewport, body, panel).contains(point)
    }

    pub fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        body: Rect,
        panel: &QuickOpen,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        let first = first_row(panel);
        let empty = panel.is_empty();
        let rect = panel_bounds(viewport, body, panel);
        // The box of the picker, and the ground it stands on.
        scene.push_overlay_quad(rect, theme.window.quick_input_background, viewport);
        // A line around the box: the box is over the text, and its edge is what
        // says where it ends.
        let border = theme.window.widget_border;
        scene.push_overlay_quad(
            Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
            border,
            viewport,
        );
        scene.push_overlay_quad(
            Rect::new(rect.origin.x, rect.max_y() - 1.0, rect.size.width, 1.0),
            border,
            viewport,
        );
        scene.push_overlay_quad(
            Rect::new(rect.origin.x, rect.origin.y, 1.0, rect.size.height),
            border,
            viewport,
        );
        scene.push_overlay_quad(
            Rect::new(rect.max_x() - 1.0, rect.origin.y, 1.0, rect.size.height),
            border,
            viewport,
        );
        draw_query(scene, rect, panel, measurer, theme);
        match panel.mode() {
            Mode::Files => draw_the_files(scene, viewport, rect, panel, first, measurer, theme),
            Mode::Commands => {
                draw_the_commands(scene, viewport, rect, panel, first, measurer, theme)
            }
            Mode::Line => draw_the_lines(scene, viewport, rect, panel, first, measurer, theme),
            Mode::Symbols => {
                let rows: Vec<_> = panel
                    .shown_symbols
                    .iter()
                    .skip(first)
                    .take(VISIBLE_ROWS)
                    .map(|&index| {
                        let symbol = &panel.symbols[index];
                        (symbol.line, symbol.name.as_str())
                    })
                    .collect();
                crate::goto_line::draw_rows(
                    scene,
                    viewport,
                    rect,
                    rect.origin.y + HEADER_HEIGHT,
                    &rows,
                    panel.selected().saturating_sub(first),
                    measurer,
                    theme,
                );
            }
        }
        if empty {
            let hint = match panel.mode() {
                Mode::Files => "没有匹配的文件",
                Mode::Commands => "没有匹配的命令",
                Mode::Line => "写下行的号",
                Mode::Symbols => "没有可显示的文件符号",
            };
            scene.push_overlay_text(
                hint.to_owned(),
                Rect::new(
                    rect.origin.x + 12.0,
                    rect.origin.y + HEADER_HEIGHT + 2.0,
                    rect.size.width - 24.0,
                    20.0,
                ),
                TextStyle {
                    clip: rect,
                    color: theme.window.description_foreground,
                    font_size: 13.0,
                    line_height: 19.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }

    fn draw_query(
        scene: &mut FrameScene,
        rect: Rect,
        panel: &QuickOpen,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        let input = panel.input();
        let label = panel.label();
        let query = format!("{label}  {}", input.text());
        let font_size = 14.0;
        let metrics = measurer.measure(&query, font_size);
        let width = rect.size.width - 24.0;
        if width <= 1.0 {
            return;
        }
        let clip = Rect::new(rect.origin.x + 12.0, rect.origin.y + 9.0, width, 24.0);
        let layout = mobius_ui::text_input::TextInputLayout::new(
            [
                clip.origin.x,
                clip.origin.y,
                clip.size.width,
                clip.size.height,
            ],
            &metrics,
            label.len() + 2 + input.caret(),
            20.0,
            [0.0, 0.0],
            None,
            0.0,
        );
        let origin = layout.text_origin();
        let text_viewport = layout.text_viewport();
        scene.push_overlay_text(
            query,
            Rect::new(
                origin[0],
                origin[1],
                metrics.width.max(text_viewport[2]),
                text_viewport[3],
            ),
            TextStyle {
                clip,
                color: theme.window.quick_input_foreground,
                font_size,
                line_height: 20.0,
                family: TextFamily::SansSerif,
            },
        );
        let caret = layout.caret_rect(1.0, 16.0);
        scene.push_overlay_quad(
            Rect::new(caret[0], caret[1] + 2.0, caret[2], caret[3]),
            theme.window.quick_input_foreground,
            clip,
        );
    }

    /// Draws the files of the list.
    fn draw_the_files(
        scene: &mut FrameScene,
        viewport: Rect,
        rect: Rect,
        panel: &QuickOpen,
        first: usize,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        let shown = panel
            .file_picker
            .rows()
            .iter()
            .skip(first)
            .take(VISIBLE_ROWS);
        for (row, entry) in shown.enumerate() {
            let y = rect.origin.y + HEADER_HEIGHT + row as f32 * ROW_HEIGHT;
            let QuickPickRow::Item {
                source_index,
                matched_label,
            } = entry
            else {
                let QuickPickRow::Group(group) = entry else {
                    continue;
                };
                scene.push_overlay_text(
                    group.clone(),
                    Rect::new(rect.origin.x + 12.0, y + 3.0, rect.size.width - 24.0, 18.0),
                    TextStyle {
                        clip: rect,
                        color: theme.window.description_foreground,
                        font_size: 11.0,
                        line_height: 17.0,
                        family: TextFamily::SansSerif,
                    },
                );
                continue;
            };
            let Some(item) = panel.file_picker.items().get(*source_index) else {
                continue;
            };
            // The row that is picked is the one that stands out.
            if first + row == panel.selected() {
                scene.push_overlay_quad(
                    Rect::new(rect.origin.x + 1.0, y, rect.size.width - 2.0, ROW_HEIGHT),
                    theme.window.quick_input_list_focus_background,
                    viewport,
                );
            }
            let label_bounds = Rect::new(
                rect.origin.x + 12.0,
                y + 2.0,
                (rect.size.width * 0.55).max(1.0),
                20.0,
            );
            scene.push_overlay_text(
                item.label.clone(),
                label_bounds,
                TextStyle {
                    clip: label_bounds.intersection(rect).unwrap_or(label_bounds),
                    color: theme.window.quick_input_foreground,
                    font_size: 13.0,
                    line_height: 19.0,
                    family: TextFamily::SansSerif,
                },
            );
            let label_metrics = measurer.measure(&item.label, 13.0);
            for range in matched_label {
                let Some(text) = item.label.get(range.clone()) else {
                    continue;
                };
                scene.push_overlay_text(
                    text.to_owned(),
                    Rect::new(
                        label_bounds.origin.x + label_metrics.offset_at(range.start),
                        label_bounds.origin.y,
                        label_metrics.offset_at(range.end) - label_metrics.offset_at(range.start),
                        label_bounds.size.height,
                    ),
                    TextStyle {
                        clip: label_bounds.intersection(rect).unwrap_or(label_bounds),
                        color: theme.window.quick_input_list_focus_foreground,
                        font_size: 13.0,
                        line_height: 19.0,
                        family: TextFamily::SansSerif,
                    },
                );
            }
            // Only the parent directory is the description; repeating the file
            // name here makes duplicate names harder rather than easier to tell apart.
            let measured = measurer.measure(&item.description, 12.0).width;
            scene.push_overlay_text(
                item.description.clone(),
                Rect::new(rect.max_x() - measured - 12.0, y + 3.0, measured, 18.0),
                TextStyle {
                    clip: rect,
                    color: theme.window.description_foreground,
                    font_size: 12.0,
                    line_height: 17.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }

    /// Draws the commands of the list.
    ///
    /// It is the list the command palette draws: the picker does not know about
    /// commands, it asks the panel of the commands for them.
    fn draw_the_commands(
        scene: &mut FrameScene,
        viewport: Rect,
        rect: Rect,
        panel: &QuickOpen,
        first: usize,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        let Some(commands) = panel.commands.as_ref() else {
            return;
        };
        let rows = commands.rows();
        // Only the rows that fit in the picker are drawn: the picker shows a
        // window of the list, and the command that is picked is in it.
        let rows = rows
            .into_iter()
            .skip(first)
            .take(VISIBLE_ROWS)
            .collect::<Vec<_>>();
        crate::command_palette::draw_rows(
            scene,
            viewport,
            rect,
            &rows,
            commands.selected().saturating_sub(first),
            rect.origin.y + HEADER_HEIGHT,
            measurer,
            theme,
        );
    }

    /// Draws the lines of the file that is open.
    fn draw_the_lines(
        scene: &mut FrameScene,
        viewport: Rect,
        rect: Rect,
        panel: &QuickOpen,
        first: usize,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        let Some(line) = panel.line.as_ref() else {
            return;
        };
        let rows = line.rows();
        let rows = rows.into_iter().skip(first).collect::<Vec<_>>();
        crate::goto_line::draw_rows(
            scene,
            viewport,
            rect,
            rect.origin.y + HEADER_HEIGHT,
            &rows,
            line.selected().saturating_sub(first),
            measurer,
            theme,
        );
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::commands::{CommandRegistry, Context};
        use crate::i18n::{self, Translator};
        use crate::when::ContextKeys;
        use std::fs;

        #[test]
        fn quick_open_keeps_a_long_query_caret_inside_the_header() {
            let mut panel = QuickOpen::new(Vec::new());
            let query = "符号".repeat(20);
            panel.handle(&Key::Character(query.as_str()), Some(&query), false);

            let rect = Rect::new(20.0, 10.0, 160.0, 90.0);
            let themes = crate::theme::builtin::registry();
            let theme = &themes.default_theme().palette;
            let mut measurer = mobius_ui::MonospaceMeasurer::new(8.0);
            let mut scene = FrameScene::default();
            draw_query(&mut scene, rect, &panel, &mut measurer, theme);
            let run = &scene.overlay_glyph_runs[0];
            assert!(run.bounds.origin.x < run.clip.origin.x);
            assert_eq!(scene.overlay_quads[0].bounds.max_x(), run.clip.max_x());

            panel.handle::<&str>(&Key::Named(NamedKey::Home), None, false);
            panel.handle::<&str>(&Key::Named(NamedKey::ArrowRight), None, false);
            let mut scene = FrameScene::default();
            draw_query(&mut scene, rect, &panel, &mut measurer, theme);
            let run = &scene.overlay_glyph_runs[0];
            assert_eq!(run.bounds.origin.x, run.clip.origin.x);
            let before_caret = panel.label().chars().count() + 2 + 1;
            assert_eq!(
                scene.overlay_quads[0].bounds.origin.x,
                run.clip.origin.x + before_caret as f32 * 8.0
            );
        }

        /// The panel of the commands, with the commands the checks need.
        fn commands() -> CommandPalette {
            let mut registry = CommandRegistry::new();
            registry
                .register(crate::commands::Command::new(
                    "editor.format",
                    "格式化文档",
                    "编辑",
                ))
                .expect("the command is added");
            registry
                .register(crate::commands::Command::new(
                    "terminal.open",
                    "打开终端",
                    "终端",
                ))
                .expect("the command is added");
            CommandPalette::open(
                &registry,
                &Context::default(),
                &ContextKeys::new(),
                &Translator::new(i18n::Locale::ZhCn),
                &[],
            )
        }

        #[test]
        fn typing_filters_files_and_enter_opens_the_pick() {
            let root = crate::testing::scratch_dir("quick-open-filter");
            fs::write(root.join("alpha.rs"), "").unwrap();
            fs::write(root.join("beta.rs"), "").unwrap();
            let mut panel = QuickOpen::new(vec![root.clone()]);

            panel.handle(&Key::Character("b"), Some("b"), false);

            let shown: Vec<_> = panel.shown().cloned().collect();
            assert_eq!(shown, vec![root.join("beta.rs")]);
            match panel.handle::<&str>(&Key::Named(NamedKey::Enter), None, false) {
                Command::Open(path) => assert_eq!(path, root.join("beta.rs")),
                _ => panic!("the picked file was not opened"),
            }
        }

        #[test]
        fn an_open_picker_refreshes_and_preserves_the_selected_path() {
            let root = crate::testing::scratch_dir("quick-open-refresh");
            let selected = root.join("b.txt");
            let renamed = root.join("d.txt");
            fs::write(&selected, "").unwrap();
            fs::write(root.join("c.txt"), "").unwrap();
            let mut panel = QuickOpen::new(vec![root.clone()]);
            panel.handle(&Key::Character("txt"), Some("txt"), false);

            fs::rename(root.join("c.txt"), &renamed).unwrap();
            fs::write(root.join("a.txt"), "").unwrap();
            fs::write(root.join("ignored.md"), "").unwrap();
            refresh_now(&mut panel);
            assert_eq!(panel.path_at(panel.selected()), Some(selected.clone()));
            assert_eq!(panel.shown().count(), 3);
            assert_eq!(panel.shown().last(), Some(&renamed));

            fs::remove_file(&selected).unwrap();
            refresh_now(&mut panel);
            assert_eq!(panel.path_at(panel.selected()), Some(renamed.clone()));
            assert_eq!(panel.input().text(), "txt");
        }

        fn refresh_now(panel: &mut QuickOpen) {
            assert!(!panel.poll_refresh(panel.next_refresh));
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                if panel.poll_refresh(Instant::now()) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("the picker did not receive an updated file list");
        }

        #[test]
        fn build_products_are_not_listed() {
            let root = crate::testing::scratch_dir("quick-open-ignored");
            fs::create_dir_all(root.join("target")).unwrap();
            fs::write(root.join("target/generated.rs"), "").unwrap();
            fs::write(root.join("main.rs"), "").unwrap();

            let panel = QuickOpen::new(vec![root.clone()]);
            let shown: Vec<_> = panel.shown().cloned().collect();

            assert_eq!(shown, vec![root.join("main.rs")]);
        }

        #[test]
        fn the_files_the_project_ignores_are_not_listed() {
            let root = crate::testing::scratch_dir("quick-open-gitignored");
            fs::write(root.join(".gitignore"), ".dev-logs/\n").unwrap();
            fs::create_dir_all(root.join(".dev-logs")).unwrap();
            fs::write(root.join(".dev-logs/check.log"), "").unwrap();
            fs::write(root.join("main.rs"), "").unwrap();

            let panel = QuickOpen::new(vec![root.clone()]);
            let shown: Vec<_> = panel.shown().cloned().collect();

            assert!(
                shown.contains(&root.join("main.rs")),
                "the source file is listed"
            );
            assert!(
                !shown.iter().any(|path| path
                    .components()
                    .any(|part| part.as_os_str() == ".dev-logs")),
                "the files of an ignored folder are not listed: {shown:?}"
            );
        }

        #[test]
        fn a_click_on_a_row_names_the_file_at_that_row() {
            let root = crate::testing::scratch_dir("quick-open-row");
            fs::write(root.join("a.txt"), "").unwrap();
            fs::write(root.join("b.txt"), "").unwrap();
            let panel = QuickOpen::new(vec![root.clone()]);
            let body = Rect::new(0.0, 80.0, 800.0, 600.0);
            let viewport = Rect::new(0.0, 0.0, 1024.0, 768.0);
            let rect = panel_rect(viewport, body, panel.len());

            // The first file row is directly under the input when there is no
            // special recent-files group.
            let point = Point {
                x: rect.origin.x + 20.0,
                y: rect.origin.y + HEADER_HEIGHT + ROW_HEIGHT / 2.0,
            };
            let row = row_at(viewport, body, &panel, point).expect("the first row is there");
            assert_eq!(panel.path_at(row), Some(root.join("a.txt")));

            // A click above the list is on the box, not on a file.
            assert_eq!(
                row_at(
                    viewport,
                    body,
                    &panel,
                    Point {
                        x: point.x,
                        y: rect.origin.y + 4.0
                    }
                ),
                None
            );
            // A click outside the box is outside the picker.
            assert!(!contains(viewport, body, &panel, Point { x: 2.0, y: 2.0 }));
        }

        #[test]
        fn the_picker_is_centered_over_the_window() {
            let body = Rect::new(300.0, 80.0, 700.0, 600.0);
            let viewport = Rect::new(0.0, 0.0, 1600.0, 900.0);
            let rect = panel_rect(viewport, body, 3);

            assert_eq!(rect.size.width, WIDTH);
            assert_eq!(rect.origin.x, (1600.0 - WIDTH) / 2.0);
            assert!(
                rect.origin.x > body.origin.x + 100.0,
                "it is not glued to the left edge of the text"
            );
        }

        #[test]
        fn the_letters_of_the_word_may_stand_apart() {
            let root = crate::testing::scratch_dir("quick-open-fuzzy");
            fs::write(root.join("zeta.rs"), "").unwrap();
            fs::write(root.join("alpha.rs"), "").unwrap();
            let mut panel = QuickOpen::new(vec![root.clone()]);

            // `zrs` is in `zeta.rs`, spread over it: the file is found even though
            // the letters do not stand next to each other.
            panel.handle(&Key::Character("zrs"), Some("zrs"), false);

            let shown: Vec<_> = panel.shown().cloned().collect();
            assert_eq!(shown, vec![root.join("zeta.rs")]);
        }

        #[test]
        fn the_files_that_were_opened_lately_come_first() {
            let root = crate::testing::scratch_dir("quick-open-recent");
            fs::write(root.join("alpha.rs"), "").unwrap();
            fs::write(root.join("beta.rs"), "").unwrap();
            let panel = QuickOpen::with_worktree_and_recent(
                vec![root.clone()],
                &Worktree::default(),
                vec![root.join("beta.rs")],
                None,
            );

            let shown: Vec<_> = panel.shown().cloned().collect();
            assert_eq!(
                shown,
                vec![root.join("beta.rs"), root.join("alpha.rs")],
                "the file that was opened lately comes first, the rest keep the order they were found in"
            );
        }

        #[test]
        fn recent_files_stay_above_other_matches_and_rows_carry_highlights() {
            let root = crate::testing::scratch_dir("quick-open-recent-filtered");
            let recent = root.join("zeta.rs");
            fs::write(root.join("alpha.rs"), "").unwrap();
            fs::write(&recent, "").unwrap();
            let mut panel = QuickOpen::with_worktree_and_recent(
                vec![root.clone()],
                &Worktree::default(),
                vec![recent.clone()],
                None,
            );

            panel.handle(&Key::Character("a"), Some("a"), false);

            assert_eq!(panel.shown().next(), Some(&recent));
            assert!(matches!(
                panel.file_picker.rows().first(),
                Some(QuickPickRow::Group(group)) if group == "最近打开"
            ));
            assert!(panel.file_picker.rows().iter().any(|row| matches!(
                row,
                QuickPickRow::Item { matched_label, .. } if !matched_label.is_empty()
            )));
        }

        #[test]
        fn duplicate_file_names_are_distinguished_by_parent_description() {
            let root = crate::testing::scratch_dir("quick-open-duplicate-names");
            fs::create_dir_all(root.join("src")).unwrap();
            fs::create_dir_all(root.join("tests")).unwrap();
            fs::write(root.join("src/main.rs"), "").unwrap();
            fs::write(root.join("tests/main.rs"), "").unwrap();
            let panel = QuickOpen::new(vec![root]);
            let descriptions: Vec<_> = panel
                .file_picker
                .items()
                .iter()
                .map(|item| item.description.as_str())
                .collect();

            assert!(descriptions.contains(&"src"));
            assert!(descriptions.contains(&"tests"));
        }

        #[test]
        fn the_greater_than_sign_asks_for_the_commands() {
            let root = crate::testing::scratch_dir("quick-open-commands");
            fs::write(root.join("alpha.rs"), "").unwrap();
            let mut panel = QuickOpen::with_worktree_and_recent(
                vec![root.clone()],
                &Worktree::default(),
                Vec::new(),
                Some(commands()),
            );

            panel.handle(&Key::Character(">"), Some(">"), false);

            assert_eq!(
                panel.mode(),
                Mode::Commands,
                "the box asks for the commands"
            );
            let titles: Vec<String> = panel
                .commands
                .as_ref()
                .expect("the commands are there")
                .rows()
                .iter()
                .map(|row| row.command.title.clone())
                .collect();
            assert!(
                titles.contains(&"格式化文档".to_owned()),
                "the commands are listed: {titles:?}"
            );
        }

        #[test]
        fn the_text_after_the_prefix_is_what_the_list_is_filtered_by() {
            let root = crate::testing::scratch_dir("quick-open-commands-filter");
            fs::write(root.join("alpha.rs"), "").unwrap();
            let mut panel = QuickOpen::with_worktree_and_recent(
                vec![root.clone()],
                &Worktree::default(),
                Vec::new(),
                Some(commands()),
            );

            panel.handle(&Key::Character(">"), Some(">"), false);
            for letter in ["格", "式"] {
                panel.handle(&Key::Character(letter), Some(letter), false);
            }

            let titles: Vec<String> = panel
                .commands
                .as_ref()
                .expect("the commands are there")
                .rows()
                .iter()
                .map(|row| row.command.title.clone())
                .collect();
            assert_eq!(
                titles,
                vec!["格式化文档".to_owned()],
                "only the command that matches is listed"
            );
        }

        #[test]
        fn deleting_the_prefix_asks_for_the_files_again() {
            let root = crate::testing::scratch_dir("quick-open-back-to-files");
            fs::write(root.join("alpha.rs"), "").unwrap();
            let mut panel = QuickOpen::with_worktree_and_recent(
                vec![root.clone()],
                &Worktree::default(),
                Vec::new(),
                Some(commands()),
            );

            panel.handle(&Key::Character(">"), Some(">"), false);
            assert_eq!(panel.mode(), Mode::Commands);

            panel.handle::<&str>(&Key::Named(NamedKey::Backspace), None, false);
            assert_eq!(
                panel.mode(),
                Mode::Files,
                "the files are asked for again when the prefix is deleted"
            );
        }

        #[test]
        fn quick_open_filters_symbols_and_returns_to_files() {
            let mut panel = QuickOpen::new(Vec::new());
            panel.handle(&Key::Character("@"), Some("@"), false);
            panel.handle(&Key::Character("beta"), Some("beta"), false);
            panel.set_symbols(
                [("Alpha", 2), ("Beta", 9)]
                    .into_iter()
                    .map(|(name, line)| SymbolEntry {
                        path: PathBuf::from("module.rs"),
                        name: name.to_owned(),
                        kind: mobius_syntax::SymbolKind::Function,
                        line,
                        column: 1,
                        depth: 0,
                    })
                    .collect(),
            );
            assert_eq!(panel.mode(), Mode::Symbols);
            assert!(matches!(panel.command_at(0), Command::GoTo { line: 9, .. }));
            assert!(matches!(panel.command_at(1), Command::None));
            assert!(matches!(
                panel.handle::<&str>(&Key::Named(NamedKey::Enter), None, false),
                Command::GoTo { line: 9, .. }
            ));
            for _ in 0..5 {
                panel.handle::<&str>(&Key::Named(NamedKey::Backspace), None, false);
            }
            assert_eq!(panel.mode(), Mode::Files);
        }

        #[test]
        fn symbol_navigation_uses_a_visible_wrapping_list_cursor() {
            let mut panel = QuickOpen::new(Vec::new());
            panel.handle(&Key::Character("@"), Some("@"), false);
            panel.set_symbols(
                (1..=20)
                    .map(|line| SymbolEntry {
                        path: PathBuf::from("module.rs"),
                        name: format!("symbol_{line}"),
                        kind: mobius_syntax::SymbolKind::Function,
                        line,
                        column: 1,
                        depth: 0,
                    })
                    .collect(),
            );

            for _ in 0..13 {
                panel.handle::<&str>(&Key::Named(NamedKey::ArrowDown), None, false);
            }
            let first = first_row(&panel);
            assert_eq!(panel.selected(), 13);
            assert!((first..first + VISIBLE_ROWS).contains(&panel.selected()));

            for _ in 0..7 {
                panel.handle::<&str>(&Key::Named(NamedKey::ArrowDown), None, false);
            }
            assert_eq!(panel.selected(), 0, "the ui-kit list cursor wraps");
        }

        #[test]
        fn the_colon_asks_for_a_line_of_the_file_that_is_open() {
            let root = crate::testing::scratch_dir("quick-open-line");
            fs::write(root.join("alpha.rs"), "").unwrap();
            let mut panel = QuickOpen::new(vec![root.clone()]);

            panel.handle(&Key::Character(":"), Some(":"), false);
            assert_eq!(panel.mode(), Mode::Line, "the box asks for a line");
            panel.set_the_lines(
                (1..=30)
                    .map(|number| format!("the line {number}"))
                    .collect(),
            );

            for digit in ["1", "2"] {
                panel.handle(&Key::Character(digit), Some(digit), false);
            }
            match panel.handle::<&str>(&Key::Named(NamedKey::Enter), None, false) {
                Command::GoTo { line, column } => {
                    assert_eq!(line, 12, "the caret goes to the twelfth line");
                    assert_eq!(column, None, "no column was named");
                }
                _ => panic!("the caret did not go to the line"),
            }
        }
    }
}

pub(crate) mod goto_line {
    //! The box that asks for a line of the file that is open.
    //!
    //! It is what the `:` in the box of the quick open asks for: the person
    //! writes the number of a line, the lines that match the number are listed,
    //! and the caret goes to the one that is picked. VS Code does the same, and
    //! the list is what makes it worth doing: the person sees the line before
    //! the caret goes there.
    //!
    //! The text of the lines is given by the editor: the box knows nothing about
    //! the file, only about the numbers.

    use mobius_render::{FrameScene, Rect, TextFamily, TextStyle};
    use mobius_ui::{
        TextMeasurer,
        action::Direction,
        list_state::{ListItem, ListState, SelectionMode},
    };

    use crate::rename::RenameBox;
    use crate::theme::Palette;

    /// The height of one line of the list.
    const ROW_HEIGHT: f32 = 24.0;
    /// How many lines are shown at once.
    const VISIBLE: usize = 10;

    /// The box that asks for a line of the file that is open.
    pub struct GotoLine {
        input: RenameBox,
        /// The text of every line of the file, the first line first.
        lines: Vec<String>,
        /// The lines that are shown, as places in `lines`.
        shown: Vec<usize>,
        list: ListState<usize>,
    }

    impl GotoLine {
        /// A box for a file that has these lines.
        pub fn new(lines: Vec<String>) -> Self {
            let mut box_ = Self {
                input: RenameBox::message("跳到行"),
                lines,
                shown: Vec::new(),
                list: list_state(Vec::new()),
            };
            box_.filter();
            box_
        }

        /// The lines that are shown: the number of the line and its text.
        pub fn rows(&self) -> Vec<(usize, &str)> {
            self.shown
                .iter()
                .filter_map(|index| {
                    let text = self.lines.get(*index)?;
                    Some((index + 1, text.as_str()))
                })
                .collect()
        }

        /// How many lines are shown.
        pub fn len(&self) -> usize {
            self.shown.len()
        }

        /// Which of the lines is picked.
        pub fn selected(&self) -> usize {
            self.list.cursor().unwrap_or(0)
        }

        /// Puts the text in the box and keeps the lines that match it.
        pub fn set_the_text(&mut self, text: &str) {
            self.input.set_text(text);
            self.filter();
        }

        /// The place the caret goes to, as it is written in the box.
        ///
        /// The text is a line number, and a column after a colon: `12` is the
        /// twelfth line, `12:5` is the fifth column of it. A number that is not a
        /// number asks for nothing.
        pub fn the_place(&self) -> Option<(u32, Option<u32>)> {
            let text = self.input.text().trim();
            let (line, column) = match text.split_once(':') {
                Some((line, column)) => (line, Some(column)),
                None => (text, None),
            };
            let line = line.trim().parse::<u32>().ok()?;
            if line == 0 {
                return None;
            }
            let column = column
                .map(|column| column.trim())
                .unwrap_or("")
                .parse::<u32>()
                .ok()
                .filter(|column| *column > 0);
            Some((line, column))
        }

        /// The place accepted by Enter.
        ///
        /// An explicit column belongs to the text itself. Otherwise Enter
        /// accepts the highlighted row, so keyboard navigation and execution
        /// cannot disagree about which line will be opened.
        pub fn picked_place(&self) -> Option<(u32, Option<u32>)> {
            let typed = self.the_place()?;
            if typed.1.is_some() {
                return Some(typed);
            }
            self.the_place_at(self.selected()).or(Some(typed))
        }

        /// The place at that place in the list.
        ///
        /// A line that is picked in the list is the line the caret goes to: the
        /// column is not named there, and the caret goes to the start of the line.
        pub fn the_place_at(&self, row: usize) -> Option<(u32, Option<u32>)> {
            let index = self.shown.get(row)?;
            Some(((*index + 1) as u32, None))
        }

        /// Picks the line after this one.
        pub fn select_next(&mut self) {
            self.list.move_cursor(Direction::Down, false, VISIBLE);
        }

        /// Picks the line before this one.
        pub fn select_previous(&mut self) {
            self.list.move_cursor(Direction::Up, false, VISIBLE);
        }

        /// Keeps the lines whose number holds what is written.
        ///
        /// Only the number is looked at: the person writes the number of a line,
        /// not a piece of its text. A number that is not a number asks for
        /// nothing, and the list is empty.
        fn filter(&mut self) {
            let text = self.input.text().trim();
            let number = text.split(':').next().unwrap_or("").trim();
            if number.is_empty() || !number.chars().all(|letter| letter.is_ascii_digit()) {
                self.shown.clear();
                self.list.set_items(Vec::new());
                return;
            }
            self.shown = (0..self.lines.len())
                .filter(|index| (index + 1).to_string().starts_with(number))
                .collect();
            self.list.set_items(
                self.shown
                    .iter()
                    .map(|index| ListItem::new(*index, (index + 1).to_string())),
            );
            if self.list.cursor().is_none() {
                self.list.move_cursor(Direction::Start, false, VISIBLE);
            }
        }
    }

    fn list_state(items: Vec<ListItem<usize>>) -> ListState<usize> {
        let mut state = ListState::new(items, SelectionMode::Single);
        state.set_wrap(true);
        state
    }

    /// Draws the lines of the list.
    ///
    /// The rows stand under the box: the quick open draws them when the box asks
    /// for a line, and the list starts under the text that is written in.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_rows(
        scene: &mut FrameScene,
        viewport: Rect,
        panel: Rect,
        first_y: f32,
        rows: &[(usize, &str)],
        selected: usize,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        for (index, (number, text)) in rows.iter().take(VISIBLE).enumerate() {
            let y = first_y + index as f32 * ROW_HEIGHT;
            if index == selected {
                scene.push_overlay_quad(
                    Rect::new(panel.origin.x + 1.0, y, panel.size.width - 2.0, ROW_HEIGHT),
                    theme.window.quick_input_list_focus_background,
                    viewport,
                );
            }
            // The number of the line stands in front of it: the person looks for
            // a number, not for a line of text.
            let number_text = number.to_string();
            let number_width = measurer.measure(&number_text, 13.0).width;
            scene.push_overlay_text(
                number_text,
                Rect::new(panel.origin.x + 12.0, y + 2.0, number_width + 4.0, 20.0),
                TextStyle {
                    clip: panel,
                    color: theme.window.description_foreground,
                    font_size: 13.0,
                    line_height: 19.0,
                    family: TextFamily::SansSerif,
                },
            );
            scene.push_overlay_text(
                (*text).to_owned(),
                Rect::new(
                    panel.origin.x + 16.0 + number_width,
                    y + 2.0,
                    (panel.size.width - number_width - 28.0).max(1.0),
                    20.0,
                ),
                TextStyle {
                    clip: panel,
                    color: theme.window.quick_input_foreground,
                    font_size: 13.0,
                    line_height: 19.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }

    /// The text that is written in the box, and the number that is asked for.
    #[cfg(test)]
    mod tests {
        use super::*;

        fn lines() -> Vec<String> {
            (1..=120)
                .map(|number| format!("the line {number}"))
                .collect()
        }

        #[test]
        fn the_lines_that_match_the_number_are_listed() {
            let mut box_ = GotoLine::new(lines());

            box_.set_the_text("12");

            let rows = box_.rows();
            assert_eq!(rows.len(), 2, "the twelfth line and the hundred twentieth");
            assert_eq!(rows[0].0, 12);
            assert_eq!(rows[0].1, "the line 12");
        }

        #[test]
        fn a_number_that_is_a_prefix_of_many_lines_lists_them_all() {
            let mut box_ = GotoLine::new(lines());

            box_.set_the_text("1");

            let rows = box_.rows();
            // One, the ten that follow it, and the twenty-one that start with a
            // hundred: the number is a prefix of all of them.
            assert_eq!(rows.len(), 32, "every line whose number starts with a one");
            assert_eq!(rows[0].0, 1);
            assert_eq!(rows[1].0, 10);
            assert_eq!(rows[10].0, 19);
            assert_eq!(rows[11].0, 100);
        }

        #[test]
        fn the_place_of_the_caret_is_the_line_and_the_column_that_are_written() {
            let mut box_ = GotoLine::new(lines());

            box_.set_the_text("12");
            assert_eq!(box_.the_place(), Some((12, None)));

            box_.set_the_text("12:5");
            assert_eq!(box_.the_place(), Some((12, Some(5))));

            box_.set_the_text("nowhere");
            assert_eq!(
                box_.the_place(),
                None,
                "a number that is not a number asks for nothing"
            );
        }

        #[test]
        fn nothing_is_listed_when_no_number_is_written() {
            let mut box_ = GotoLine::new(lines());

            assert!(box_.len() == 0, "there is nothing to go to yet");

            box_.set_the_text("3");
            assert!(box_.len() > 0, "the lines that match are listed");
        }

        #[test]
        fn filtering_preserves_a_stable_line_and_navigation_wraps() {
            let mut box_ = GotoLine::new(lines());
            box_.set_the_text("1");
            box_.select_next();
            assert_eq!(box_.the_place_at(box_.selected()), Some((10, None)));

            box_.set_the_text("10");
            assert_eq!(
                box_.the_place_at(box_.selected()),
                Some((10, None)),
                "the ui-kit list keeps the selected line by stable identity"
            );

            box_.select_previous();
            assert_eq!(box_.selected(), box_.len() - 1);
            assert_eq!(box_.picked_place(), box_.the_place_at(box_.selected()));

            box_.set_the_text("12:5");
            assert_eq!(box_.picked_place(), Some((12, Some(5))));
        }
    }
}
