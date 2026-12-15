//! Search, arguments, recency, and asynchronous execution for command palettes.

use crate::command::CommandRegistry;
use crate::picker::{MAX_VISIBLE_ROWS, visible_window};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteMetadata<CommandId> {
    pub id: CommandId,
    pub category: Option<String>,
    pub keywords: Vec<String>,
    pub argument_hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteMatch<CommandId> {
    pub id: CommandId,
    pub label: String,
    pub category: Option<String>,
    pub score: i32,
    pub recent: bool,
    pub enabled: bool,
    source_order: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExecutionToken(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteEvent<CommandId> {
    RequestArgument {
        command: CommandId,
        hint: String,
    },
    Execute {
        command: CommandId,
        argument: Option<String>,
        token: ExecutionToken,
    },
    Completed(CommandId),
    Failed {
        command: CommandId,
        message: String,
    },
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandPalette<CommandId> {
    metadata: Vec<PaletteMetadata<CommandId>>,
    matches: Vec<PaletteMatch<CommandId>>,
    query: String,
    cursor: Option<usize>,
    /// How many rows the caller shows at once.
    visible_rows: usize,
    /// The match that is the first one of the window that is shown.
    first_visible: usize,
    recent: Vec<CommandId>,
    recent_limit: usize,
    awaiting_argument: Option<CommandId>,
    executing: Option<(CommandId, ExecutionToken)>,
    execution_version: u64,
}

impl<CommandId: Clone + Eq> CommandPalette<CommandId> {
    pub fn new(
        metadata: impl IntoIterator<Item = PaletteMetadata<CommandId>>,
        recent_limit: usize,
    ) -> Self {
        Self {
            metadata: metadata.into_iter().collect(),
            matches: Vec::new(),
            query: String::new(),
            cursor: None,
            visible_rows: MAX_VISIBLE_ROWS,
            first_visible: 0,
            recent: Vec::new(),
            recent_limit,
            awaiting_argument: None,
            executing: None,
            execution_version: 0,
        }
    }

    pub fn matches(&self) -> &[PaletteMatch<CommandId>] {
        &self.matches
    }
    pub fn query(&self) -> &str {
        &self.query
    }
    pub const fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// How many rows the panel shows at once.
    ///
    /// The caller says how many rows it draws: the list of the matches is
    /// longer than the panel, and the window of the list follows the match
    /// that is picked, so that the match that is picked is always one of the
    /// rows that are on the screen.
    pub fn visible_rows(&self) -> usize {
        self.visible_rows
    }

    /// The match that is the first one of the window that is shown.
    pub fn first_visible(&self) -> usize {
        self.first_visible
    }

    /// The matches that are on the screen now.
    pub fn visible_range(&self) -> std::ops::Range<usize> {
        let start = self.first_visible.min(self.matches.len());
        let end = (start + self.visible_rows.max(1)).min(self.matches.len());
        start..end
    }

    /// Whether that match is on the screen now.
    pub fn is_visible(&self, index: usize) -> bool {
        self.visible_range().contains(&index)
    }

    /// Says how many rows the panel shows at once.
    ///
    /// The window follows the match that is picked right away, so that the
    /// match that is picked does not go off the screen when the window gets
    /// smaller.
    pub fn set_visible_rows(&mut self, rows: usize) {
        self.visible_rows = rows.max(1);
        self.reveal();
    }

    pub fn recent(&self) -> &[CommandId] {
        &self.recent
    }
    pub fn set_recent(&mut self, recent: impl IntoIterator<Item = CommandId>) {
        self.recent.clear();
        for id in recent {
            if !self.recent.contains(&id) {
                self.recent.push(id);
            }
        }
        self.recent.truncate(self.recent_limit);
    }
    pub fn awaiting_argument(&self) -> Option<&CommandId> {
        self.awaiting_argument.as_ref()
    }
    pub fn is_executing(&self) -> bool {
        self.executing.is_some()
    }

    pub fn set_metadata(&mut self, metadata: impl IntoIterator<Item = PaletteMetadata<CommandId>>) {
        self.metadata = metadata.into_iter().collect();
        self.recent
            .retain(|id| self.metadata.iter().any(|item| item.id == *id));
    }

    pub fn search<ContextKey: Clone + Eq>(
        &mut self,
        query: impl Into<String>,
        registry: &CommandRegistry<CommandId, ContextKey>,
    ) {
        self.query = query.into();
        let needle = self.query.trim().to_lowercase();
        self.matches.clear();
        for (source_order, command) in registry.commands().iter().enumerate() {
            let Some(status) = registry.status(&command.id).filter(|status| status.visible) else {
                continue;
            };
            let metadata = self.metadata.iter().find(|item| item.id == command.id);
            let category = metadata.and_then(|item| item.category.clone());
            let haystacks = std::iter::once(command.label.as_str())
                .chain(category.as_deref())
                .chain(
                    metadata
                        .into_iter()
                        .flat_map(|item| item.keywords.iter().map(String::as_str)),
                );
            let score = if needle.is_empty() {
                0
            } else {
                haystacks
                    .filter_map(|value| fuzzy_score(value, &needle))
                    .max()
                    .unwrap_or(i32::MIN)
            };
            if score == i32::MIN {
                continue;
            }
            self.matches.push(PaletteMatch {
                id: command.id.clone(),
                label: command.label.clone(),
                category,
                score,
                recent: self.recent.contains(&command.id),
                enabled: status.enabled,
                source_order,
            });
        }
        self.matches.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| {
                    recent_position(&self.recent, &left.id)
                        .cmp(&recent_position(&self.recent, &right.id))
                })
                .then_with(|| left.source_order.cmp(&right.source_order))
        });
        self.cursor = (!self.matches.is_empty()).then_some(0);
        // The list is a new list: the match that is picked and the window that
        // is shown both go back to the top.
        self.first_visible = 0;
    }

    pub fn move_cursor(&mut self, forward: bool) -> Option<usize> {
        if self.matches.is_empty() {
            self.cursor = None;
            self.first_visible = 0;
            return None;
        }
        let current = self
            .cursor
            .unwrap_or(if forward { self.matches.len() - 1 } else { 0 });
        self.cursor = Some(if forward {
            (current + 1) % self.matches.len()
        } else {
            current.checked_sub(1).unwrap_or(self.matches.len() - 1)
        });
        self.reveal();
        self.cursor
    }

    pub fn choose(&mut self, index: usize) -> Option<PaletteEvent<CommandId>> {
        if self.executing.is_some() {
            return None;
        }
        let id = self.matches.get(index)?.id.clone();
        if !self.matches[index].enabled {
            return None;
        }
        self.cursor = Some(index);
        self.reveal();
        if let Some(hint) = self
            .metadata
            .iter()
            .find(|item| item.id == id)
            .and_then(|item| item.argument_hint.clone())
        {
            self.awaiting_argument = Some(id.clone());
            return Some(PaletteEvent::RequestArgument { command: id, hint });
        }
        Some(self.begin_execution(id, None))
    }

    pub fn submit_argument(
        &mut self,
        argument: impl Into<String>,
    ) -> Option<PaletteEvent<CommandId>> {
        let command = self.awaiting_argument.take()?;
        let argument = argument.into();
        Some(self.begin_execution(command, Some(argument)))
    }

    pub fn finish_execution(
        &mut self,
        token: ExecutionToken,
        result: Result<(), String>,
    ) -> Option<PaletteEvent<CommandId>> {
        let (command, active) = self.executing.clone()?;
        if active != token {
            return None;
        }
        self.executing = None;
        match result {
            Ok(()) => {
                self.recent.retain(|id| id != &command);
                self.recent.insert(0, command.clone());
                self.recent.truncate(self.recent_limit);
                Some(PaletteEvent::Completed(command))
            }
            Err(message) => Some(PaletteEvent::Failed {
                command,
                message: message.trim().to_owned(),
            }),
        }
    }

    pub fn cancel(&mut self) -> Option<PaletteEvent<CommandId>> {
        if self.awaiting_argument.take().is_none() && self.executing.take().is_none() {
            return None;
        }
        self.execution_version = self.execution_version.wrapping_add(1).max(1);
        Some(PaletteEvent::Cancelled)
    }

    fn begin_execution(
        &mut self,
        command: CommandId,
        argument: Option<String>,
    ) -> PaletteEvent<CommandId> {
        self.execution_version = self.execution_version.wrapping_add(1).max(1);
        let token = ExecutionToken(self.execution_version);
        self.executing = Some((command.clone(), token));
        PaletteEvent::Execute {
            command,
            argument,
            token,
        }
    }

    /// Brings the match that is picked into the window that is shown.
    ///
    /// The window moves down when the match that is picked goes past its
    /// bottom, and up when it goes over its top. This is what VS Code does
    /// with its own list.
    fn reveal(&mut self) {
        let Some(cursor) = self.cursor else {
            self.first_visible = 0;
            return;
        };
        let window = visible_window(
            self.matches.len(),
            self.visible_rows,
            cursor,
            self.first_visible,
        );
        self.first_visible = window.start;
    }
}

fn recent_position<Id: Eq>(recent: &[Id], id: &Id) -> usize {
    recent
        .iter()
        .position(|candidate| candidate == id)
        .unwrap_or(usize::MAX)
}

fn fuzzy_score(value: &str, needle: &str) -> Option<i32> {
    let value = value.to_lowercase();
    let mut search_from = 0;
    let mut score = 0;
    let mut previous = None;
    for character in needle.chars() {
        let offset = value[search_from..].find(character)?;
        let index = search_from + offset;
        score += 10 - offset.min(9) as i32;
        if previous.is_some_and(|previous| previous + character.len_utf8() == index) {
            score += 8;
        }
        previous = Some(index);
        search_from = index + character.len_utf8();
    }
    Some(score)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;

    fn registry() -> CommandRegistry<&'static str, &'static str> {
        let mut registry = CommandRegistry::default();
        for (id, label) in [
            ("open", "Open File"),
            ("format", "Format Document"),
            ("line", "Go to Line"),
        ] {
            registry.register(Command {
                id,
                label: label.into(),
                visible_when: vec![],
                enabled_when: vec![],
                disabled_when: vec![],
                checked_when: None,
            });
        }
        registry
    }

    /// A registry with more commands than the panel shows at once.
    fn a_long_registry(count: usize) -> CommandRegistry<usize, usize> {
        let mut registry = CommandRegistry::default();
        for id in 0..count {
            registry.register(Command {
                id,
                label: format!("Command {id}"),
                visible_when: vec![],
                enabled_when: vec![],
                disabled_when: vec![],
                checked_when: None,
            });
        }
        registry
    }

    #[test]
    fn fuzzy_search_uses_labels_categories_and_keywords() {
        let registry = registry();
        let mut palette = CommandPalette::new(
            [PaletteMetadata {
                id: "format",
                category: Some("Editor".into()),
                keywords: vec!["pretty".into()],
                argument_hint: None,
            }],
            5,
        );
        palette.search("prty", &registry);
        assert_eq!(palette.matches()[0].id, "format");
    }

    #[test]
    fn arguments_are_requested_before_execution() {
        let registry = registry();
        let mut palette = CommandPalette::new(
            [PaletteMetadata {
                id: "line",
                category: None,
                keywords: vec![],
                argument_hint: Some("Line number".into()),
            }],
            5,
        );
        palette.search("line", &registry);
        assert!(matches!(
            palette.choose(0),
            Some(PaletteEvent::RequestArgument {
                command: "line",
                ..
            })
        ));
        assert!(
            matches!(palette.submit_argument("42"), Some(PaletteEvent::Execute {
            command: "line", argument: Some(value), .. }) if value == "42")
        );
    }

    #[test]
    fn completion_tracks_recent_and_rejects_stale_results() {
        let registry = registry();
        let mut palette = CommandPalette::new([], 2);
        palette.search("open", &registry);
        let PaletteEvent::Execute { token, .. } = palette.choose(0).unwrap() else {
            panic!()
        };
        palette.cancel();
        assert_eq!(palette.finish_execution(token, Ok(())), None);
        palette.search("open", &registry);
        let PaletteEvent::Execute { token, .. } = palette.choose(0).unwrap() else {
            panic!()
        };
        assert_eq!(
            palette.finish_execution(token, Ok(())),
            Some(PaletteEvent::Completed("open"))
        );
        assert_eq!(palette.recent(), ["open"]);
    }

    #[test]
    fn disabled_commands_are_listed_but_cannot_execute() {
        let mut registry = CommandRegistry::default();
        registry.register(Command {
            id: "open",
            label: "Open File".into(),
            visible_when: vec![],
            enabled_when: vec!["editor"],
            disabled_when: vec![],
            checked_when: None,
        });
        let mut palette = CommandPalette::new([], 2);
        palette.search("open", &registry);
        assert_eq!(palette.matches().len(), 1);
        assert!(!palette.matches()[0].enabled);
        assert_eq!(palette.choose(0), None);
    }

    #[test]
    fn the_picked_command_is_always_on_the_screen() {
        let registry = a_long_registry(30);
        let mut palette = CommandPalette::new([], 5);
        palette.set_visible_rows(10);
        palette.search("", &registry);
        assert_eq!(palette.matches().len(), 30);
        assert_eq!(palette.visible_range(), 0..10);

        // Down: the window follows the cursor to the bottom of the list.
        for _ in 0..29 {
            palette.move_cursor(true);
            let cursor = palette.cursor().expect("a command is picked");
            assert!(
                palette.is_visible(cursor),
                "the command {cursor} is not on the screen: {:?}",
                palette.visible_range()
            );
            assert_eq!(
                palette.first_visible(),
                cursor.saturating_sub(9),
                "the window follows the cursor"
            );
        }
        assert_eq!(palette.cursor(), Some(29));
        assert_eq!(palette.visible_range(), 20..30);

        // Up: the window goes back to the top with the cursor.
        for _ in 0..29 {
            palette.move_cursor(false);
            let cursor = palette.cursor().expect("a command is picked");
            assert!(
                palette.is_visible(cursor),
                "the command {cursor} is not on the screen: {:?}",
                palette.visible_range()
            );
        }
        assert_eq!(palette.cursor(), Some(0));
        assert_eq!(palette.first_visible(), 0, "the window is at the top again");
        assert_eq!(palette.visible_range(), 0..10);
    }

    #[test]
    fn the_cursor_wraps_around_and_the_window_goes_with_it() {
        let registry = a_long_registry(30);
        let mut palette = CommandPalette::new([], 5);
        palette.set_visible_rows(10);
        palette.search("", &registry);
        for _ in 0..29 {
            palette.move_cursor(true);
        }
        assert_eq!(palette.cursor(), Some(29));
        // Past the end of the list the cursor comes back to the top, and the
        // window comes back with it.
        palette.move_cursor(true);
        assert_eq!(palette.cursor(), Some(0));
        assert_eq!(palette.visible_range(), 0..10);
    }

    #[test]
    fn searching_again_puts_the_cursor_and_the_window_at_the_top() {
        let registry = a_long_registry(30);
        let mut palette = CommandPalette::new([], 5);
        palette.set_visible_rows(10);
        palette.search("", &registry);
        for _ in 0..15 {
            palette.move_cursor(true);
        }
        assert!(palette.first_visible() > 0, "the window has moved down");

        palette.search("Command 2", &registry);
        assert_eq!(palette.cursor(), Some(0), "the cursor is at the top");
        assert_eq!(palette.first_visible(), 0, "the window is at the top");
        assert!(palette.is_visible(0), "the cursor is on the screen");
    }

    #[test]
    fn a_command_that_is_off_the_screen_is_not_visible() {
        let registry = a_long_registry(30);
        let mut palette = CommandPalette::new([], 5);
        palette.set_visible_rows(10);
        palette.search("", &registry);
        assert!(palette.is_visible(0));
        assert!(!palette.is_visible(10));

        for _ in 0..10 {
            palette.move_cursor(true);
        }
        assert_eq!(palette.cursor(), Some(10));
        assert!(palette.is_visible(10), "the window followed the cursor");
        assert!(!palette.is_visible(0));
    }
}
