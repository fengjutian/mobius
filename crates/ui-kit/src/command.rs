//! Context-aware commands and platform-independent keybinding sequences.

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Character(String),
    Enter,
    Escape,
    Tab,
    Space,
    Backspace,
    Delete,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Home,
    End,
    PageUp,
    PageDown,
    Function(u8),
}

impl Key {
    pub fn character(value: impl Into<String>) -> Self {
        Self::Character(value.into().to_lowercase())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub key: Key,
    pub modifiers: Modifiers,
}

impl KeyChord {
    pub fn new(key: Key, modifiers: Modifiers) -> Self {
        Self { key, modifiers }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command<CommandId, ContextKey> {
    pub id: CommandId,
    pub label: String,
    pub visible_when: Vec<ContextKey>,
    pub enabled_when: Vec<ContextKey>,
    pub disabled_when: Vec<ContextKey>,
    pub checked_when: Option<ContextKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandStatus {
    pub visible: bool,
    pub enabled: bool,
    pub checked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keybinding<CommandId, ContextKey> {
    pub command: CommandId,
    pub sequence: Vec<KeyChord>,
    pub when: Vec<ContextKey>,
    /// Higher priority wins when multiple active bindings have the same sequence.
    pub priority: i16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeybindingConflict<CommandId> {
    pub sequence: Vec<KeyChord>,
    pub commands: Vec<CommandId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeybindingEvent<CommandId> {
    Pending,
    Execute(CommandId),
    Cancelled,
    Unmatched,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandRegistry<CommandId, ContextKey> {
    commands: Vec<Command<CommandId, ContextKey>>,
    bindings: Vec<Keybinding<CommandId, ContextKey>>,
    context: Vec<ContextKey>,
    pending: Vec<KeyChord>,
    pending_since_ms: Option<u64>,
    sequence_timeout_ms: u64,
}

impl<CommandId: Clone + Eq, ContextKey: Clone + Eq> Default
    for CommandRegistry<CommandId, ContextKey>
{
    fn default() -> Self {
        Self {
            commands: Vec::new(),
            bindings: Vec::new(),
            context: Vec::new(),
            pending: Vec::new(),
            pending_since_ms: None,
            sequence_timeout_ms: 1_000,
        }
    }
}

impl<CommandId: Clone + Eq, ContextKey: Clone + Eq> CommandRegistry<CommandId, ContextKey> {
    pub fn commands(&self) -> &[Command<CommandId, ContextKey>] {
        &self.commands
    }
    pub fn bindings(&self) -> &[Keybinding<CommandId, ContextKey>] {
        &self.bindings
    }

    pub fn set_sequence_timeout(&mut self, timeout_ms: u64) {
        self.sequence_timeout_ms = timeout_ms;
    }

    pub fn register(&mut self, command: Command<CommandId, ContextKey>) -> bool {
        if self
            .commands
            .iter()
            .any(|existing| existing.id == command.id)
        {
            return false;
        }
        self.commands.push(command);
        true
    }

    pub fn unregister(&mut self, id: &CommandId) -> bool {
        let before = self.commands.len();
        self.commands.retain(|command| &command.id != id);
        self.bindings.retain(|binding| &binding.command != id);
        before != self.commands.len()
    }

    pub fn bind(&mut self, binding: Keybinding<CommandId, ContextKey>) -> bool {
        if binding.sequence.is_empty()
            || !self
                .commands
                .iter()
                .any(|command| command.id == binding.command)
        {
            return false;
        }
        self.bindings.push(binding);
        true
    }

    pub fn replace_bindings(
        &mut self,
        bindings: impl IntoIterator<Item = Keybinding<CommandId, ContextKey>>,
    ) {
        self.bindings.clear();
        for binding in bindings {
            self.bind(binding);
        }
        self.cancel_pending();
    }

    pub fn set_context(&mut self, active: impl IntoIterator<Item = ContextKey>) {
        self.context.clear();
        for key in active {
            if !self.context.contains(&key) {
                self.context.push(key);
            }
        }
        self.cancel_pending();
    }

    pub fn status(&self, id: &CommandId) -> Option<CommandStatus> {
        let command = self.commands.iter().find(|command| &command.id == id)?;
        let visible = command
            .visible_when
            .iter()
            .all(|key| self.context.contains(key));
        let enabled = visible
            && command
                .enabled_when
                .iter()
                .all(|key| self.context.contains(key))
            && !command
                .disabled_when
                .iter()
                .any(|key| self.context.contains(key));
        let checked = command
            .checked_when
            .as_ref()
            .is_some_and(|key| self.context.contains(key));
        Some(CommandStatus {
            visible,
            enabled,
            checked,
        })
    }

    pub fn label(&self, id: &CommandId) -> Option<&str> {
        self.commands
            .iter()
            .find(|command| &command.id == id)
            .map(|command| command.label.as_str())
    }

    /// Returns the highest-priority active binding for shortcut presentation.
    pub fn shortcut(&self, id: &CommandId) -> Option<&[KeyChord]> {
        self.bindings
            .iter()
            .filter(|binding| {
                &binding.command == id && binding.when.iter().all(|key| self.context.contains(key))
            })
            .max_by_key(|binding| binding.priority)
            .map(|binding| binding.sequence.as_slice())
    }

    pub fn execute(&self, id: &CommandId) -> Option<CommandId> {
        self.status(id)
            .is_some_and(|status| status.enabled)
            .then(|| id.clone())
    }

    pub fn key_down(&mut self, chord: KeyChord, now_ms: u64) -> KeybindingEvent<CommandId> {
        if self
            .pending_since_ms
            .is_some_and(|started| now_ms.saturating_sub(started) > self.sequence_timeout_ms)
        {
            self.cancel_pending();
        }
        self.pending.push(chord);
        self.pending_since_ms.get_or_insert(now_ms);
        let mut candidates: Vec<_> = self
            .bindings
            .iter()
            .filter(|binding| {
                binding.when.iter().all(|key| self.context.contains(key))
                    && binding.sequence.starts_with(&self.pending)
                    && self
                        .status(&binding.command)
                        .is_some_and(|status| status.enabled)
            })
            .collect();
        if candidates.is_empty() {
            self.cancel_pending();
            return KeybindingEvent::Unmatched;
        }
        let has_longer = candidates
            .iter()
            .any(|binding| binding.sequence.len() > self.pending.len());
        candidates.retain(|binding| binding.sequence.len() == self.pending.len());
        if candidates.is_empty() || has_longer {
            return KeybindingEvent::Pending;
        }
        candidates.sort_by_key(|binding| std::cmp::Reverse(binding.priority));
        let command = candidates[0].command.clone();
        self.cancel_pending();
        KeybindingEvent::Execute(command)
    }

    pub fn poll_timeout(&mut self, now_ms: u64) -> Option<KeybindingEvent<CommandId>> {
        let started = self.pending_since_ms?;
        if now_ms.saturating_sub(started) <= self.sequence_timeout_ms {
            return None;
        }
        self.cancel_pending();
        Some(KeybindingEvent::Cancelled)
    }

    pub fn cancel_pending(&mut self) -> bool {
        let changed = !self.pending.is_empty();
        self.pending.clear();
        self.pending_since_ms = None;
        changed
    }

    /// Reports equal-priority bindings that can be active in the same context.
    pub fn conflicts(&self) -> Vec<KeybindingConflict<CommandId>> {
        let mut conflicts = Vec::new();
        for (index, binding) in self.bindings.iter().enumerate() {
            let mut commands = vec![binding.command.clone()];
            for other in &self.bindings[index + 1..] {
                if binding.sequence == other.sequence
                    && binding.priority == other.priority
                    && contexts_overlap(&binding.when, &other.when)
                    && !commands.contains(&other.command)
                {
                    commands.push(other.command.clone());
                }
            }
            if commands.len() > 1
                && !conflicts
                    .iter()
                    .any(|item: &KeybindingConflict<CommandId>| item.sequence == binding.sequence)
            {
                conflicts.push(KeybindingConflict {
                    sequence: binding.sequence.clone(),
                    commands,
                });
            }
        }
        conflicts
    }
}

// Positive context requirements always overlap: their union can be active together.
fn contexts_overlap<T>(_left: &[T], _right: &[T]) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(id: &str) -> Command<&str, &str> {
        Command {
            id,
            label: id.into(),
            visible_when: vec![],
            enabled_when: vec![],
            disabled_when: vec![],
            checked_when: None,
        }
    }
    fn chord(value: &str) -> KeyChord {
        KeyChord::new(Key::character(value), Modifiers::default())
    }

    #[test]
    fn context_drives_shared_command_status() {
        let mut registry = CommandRegistry::default();
        let mut save = command("save");
        save.enabled_when.push("editor");
        save.disabled_when.push("readonly");
        save.checked_when = Some("autosave");
        registry.register(save);
        registry.set_context(["editor", "autosave"]);
        assert_eq!(
            registry.status(&"save"),
            Some(CommandStatus {
                visible: true,
                enabled: true,
                checked: true
            })
        );
        registry.set_context(["editor", "readonly"]);
        assert_eq!(registry.execute(&"save"), None);
    }

    #[test]
    fn multi_chord_binding_waits_then_executes() {
        let mut registry = CommandRegistry::default();
        registry.register(command("comment"));
        registry.bind(Keybinding {
            command: "comment",
            sequence: vec![chord("k"), chord("c")],
            when: vec![],
            priority: 0,
        });
        assert_eq!(registry.key_down(chord("k"), 10), KeybindingEvent::Pending);
        assert_eq!(
            registry.key_down(chord("c"), 20),
            KeybindingEvent::Execute("comment")
        );
    }

    #[test]
    fn context_and_priority_resolve_active_binding() {
        let mut registry = CommandRegistry::default();
        registry.register(command("global"));
        registry.register(command("editor"));
        registry.bind(Keybinding {
            command: "global",
            sequence: vec![chord("x")],
            when: vec![],
            priority: 0,
        });
        registry.bind(Keybinding {
            command: "editor",
            sequence: vec![chord("x")],
            when: vec!["editor"],
            priority: 10,
        });
        registry.set_context(["editor"]);
        assert_eq!(
            registry.key_down(chord("x"), 0),
            KeybindingEvent::Execute("editor")
        );
    }

    #[test]
    fn timeout_and_conflicts_are_explicit() {
        let mut registry = CommandRegistry::default();
        registry.set_sequence_timeout(100);
        registry.register(command("a"));
        registry.register(command("b"));
        for id in ["a", "b"] {
            registry.bind(Keybinding {
                command: id,
                sequence: vec![chord("k"), chord("x")],
                when: vec![],
                priority: 0,
            });
        }
        assert_eq!(registry.conflicts().len(), 1);
        assert_eq!(registry.key_down(chord("k"), 10), KeybindingEvent::Pending);
        assert_eq!(registry.poll_timeout(111), Some(KeybindingEvent::Cancelled));
    }
}
