//! Recording, overriding, validating, and persisting user keybindings.

use crate::command::{CommandRegistry, KeyChord, Keybinding};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeybindingOverride<CommandId, ContextKey> {
    pub command: CommandId,
    /// `None` explicitly disables the command's default bindings.
    pub sequence: Option<Vec<KeyChord>>,
    pub when: Vec<ContextKey>,
    pub priority: i16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeybindingProfile<CommandId, ContextKey> {
    pub version: u32,
    pub overrides: Vec<KeybindingOverride<CommandId, ContextKey>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingConflict<CommandId> {
    pub sequence: Vec<KeyChord>,
    pub commands: Vec<CommandId>,
    pub priority: i16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordingEvent {
    Started,
    ChordAdded { count: usize },
    Completed(Vec<KeyChord>),
    TimedOut,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Recording {
    sequence: Vec<KeyChord>,
    last_input_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeybindingEditor<CommandId, ContextKey> {
    defaults: Vec<Keybinding<CommandId, ContextKey>>,
    overrides: Vec<KeybindingOverride<CommandId, ContextKey>>,
    recording: Option<Recording>,
    recording_timeout_ms: u64,
    maximum_chords: usize,
}

impl<CommandId: Clone + Eq, ContextKey: Clone + Eq> KeybindingEditor<CommandId, ContextKey> {
    pub fn new(defaults: impl IntoIterator<Item = Keybinding<CommandId, ContextKey>>) -> Self {
        Self {
            defaults: defaults.into_iter().collect(),
            overrides: Vec::new(),
            recording: None,
            recording_timeout_ms: 1_500,
            maximum_chords: 4,
        }
    }

    pub fn overrides(&self) -> &[KeybindingOverride<CommandId, ContextKey>] {
        &self.overrides
    }
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }
    pub fn set_recording_policy(&mut self, timeout_ms: u64, maximum_chords: usize) {
        assert!(maximum_chords > 0);
        self.recording_timeout_ms = timeout_ms;
        self.maximum_chords = maximum_chords;
    }

    pub fn begin_recording(&mut self, now_ms: u64) -> RecordingEvent {
        self.recording = Some(Recording {
            sequence: Vec::new(),
            last_input_ms: now_ms,
        });
        RecordingEvent::Started
    }

    pub fn record_chord(&mut self, chord: KeyChord, now_ms: u64) -> Option<RecordingEvent> {
        let recording = self.recording.as_mut()?;
        recording.sequence.push(chord);
        recording.last_input_ms = now_ms;
        if recording.sequence.len() >= self.maximum_chords {
            let sequence = self.recording.take()?.sequence;
            Some(RecordingEvent::Completed(sequence))
        } else {
            Some(RecordingEvent::ChordAdded {
                count: recording.sequence.len(),
            })
        }
    }

    pub fn finish_recording(&mut self) -> Option<RecordingEvent> {
        let recording = self.recording.take()?;
        if recording.sequence.is_empty() {
            Some(RecordingEvent::Cancelled)
        } else {
            Some(RecordingEvent::Completed(recording.sequence))
        }
    }

    pub fn poll_recording(&mut self, now_ms: u64) -> Option<RecordingEvent> {
        let recording = self.recording.as_ref()?;
        if now_ms.saturating_sub(recording.last_input_ms) <= self.recording_timeout_ms {
            return None;
        }
        self.recording = None;
        Some(RecordingEvent::TimedOut)
    }

    pub fn cancel_recording(&mut self) -> Option<RecordingEvent> {
        self.recording.take().map(|_| RecordingEvent::Cancelled)
    }

    pub fn set_override(&mut self, binding: KeybindingOverride<CommandId, ContextKey>) -> bool {
        if binding.sequence.as_ref().is_some_and(Vec::is_empty) {
            return false;
        }
        self.overrides
            .retain(|item| !(item.command == binding.command && item.when == binding.when));
        self.overrides.push(binding);
        true
    }

    pub fn restore_default(&mut self, command: &CommandId, when: &[ContextKey]) -> bool {
        let before = self.overrides.len();
        self.overrides
            .retain(|item| &item.command != command || item.when != when);
        before != self.overrides.len()
    }

    pub fn restore_all(&mut self) {
        self.overrides.clear();
    }

    pub fn effective_bindings(&self) -> Vec<Keybinding<CommandId, ContextKey>> {
        let mut effective: Vec<_> = self
            .defaults
            .iter()
            .filter(|binding| {
                !self
                    .overrides
                    .iter()
                    .any(|item| item.command == binding.command && item.when == binding.when)
            })
            .cloned()
            .collect();
        effective.extend(self.overrides.iter().filter_map(|item| {
            Some(Keybinding {
                command: item.command.clone(),
                sequence: item.sequence.clone()?,
                when: item.when.clone(),
                priority: item.priority,
            })
        }));
        effective
    }

    pub fn conflicts(&self) -> Vec<BindingConflict<CommandId>> {
        let bindings = self.effective_bindings();
        let mut conflicts = Vec::new();
        for (index, binding) in bindings.iter().enumerate() {
            let mut commands = vec![binding.command.clone()];
            for other in &bindings[index + 1..] {
                if binding.sequence == other.sequence
                    && binding.priority == other.priority
                    && !commands.contains(&other.command)
                {
                    commands.push(other.command.clone());
                }
            }
            if commands.len() > 1
                && !conflicts.iter().any(|item: &BindingConflict<CommandId>| {
                    item.sequence == binding.sequence && item.priority == binding.priority
                })
            {
                conflicts.push(BindingConflict {
                    sequence: binding.sequence.clone(),
                    commands,
                    priority: binding.priority,
                });
            }
        }
        conflicts
    }

    pub fn apply(&self, registry: &mut CommandRegistry<CommandId, ContextKey>) {
        registry.replace_bindings(self.effective_bindings());
    }

    pub fn export_profile(&self) -> KeybindingProfile<CommandId, ContextKey> {
        KeybindingProfile {
            version: 1,
            overrides: self.overrides.clone(),
        }
    }

    pub fn import_profile(&mut self, profile: KeybindingProfile<CommandId, ContextKey>) -> bool {
        if profile.version != 1
            || profile
                .overrides
                .iter()
                .any(|item| item.sequence.as_ref().is_some_and(Vec::is_empty))
        {
            return false;
        }
        self.overrides.clear();
        for item in profile.overrides {
            self.set_override(item);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{Command, Key, Modifiers};

    fn chord(key: &str) -> KeyChord {
        KeyChord::new(Key::character(key), Modifiers::default())
    }
    fn binding<'a>(command: &'a str, key: &str) -> Keybinding<&'a str, &'a str> {
        Keybinding {
            command,
            sequence: vec![chord(key)],
            when: vec![],
            priority: 0,
        }
    }

    #[test]
    fn recording_completes_at_limit_and_times_out() {
        let mut editor = KeybindingEditor::<&str, &str>::new([]);
        editor.set_recording_policy(100, 2);
        editor.begin_recording(0);
        assert_eq!(
            editor.record_chord(chord("k"), 10),
            Some(RecordingEvent::ChordAdded { count: 1 })
        );
        assert!(
            matches!(editor.record_chord(chord("c"), 20), Some(RecordingEvent::Completed(value)) if value.len() == 2)
        );
        editor.begin_recording(30);
        assert_eq!(editor.poll_recording(131), Some(RecordingEvent::TimedOut));
    }

    #[test]
    fn override_and_disable_replace_matching_defaults() {
        let mut editor = KeybindingEditor::new([binding("save", "s"), binding("open", "o")]);
        editor.set_override(KeybindingOverride {
            command: "save",
            sequence: Some(vec![chord("w")]),
            when: vec![],
            priority: 10,
        });
        editor.set_override(KeybindingOverride {
            command: "open",
            sequence: None,
            when: vec![],
            priority: 0,
        });
        let effective = editor.effective_bindings();
        assert_eq!(effective.len(), 1);
        assert_eq!(effective[0].sequence, [chord("w")]);
    }

    #[test]
    fn conflicts_and_profile_round_trip_are_explicit() {
        let mut editor = KeybindingEditor::new([binding("a", "x"), binding("b", "x")]);
        assert_eq!(editor.conflicts().len(), 1);
        editor.set_override(KeybindingOverride {
            command: "a",
            sequence: Some(vec![chord("z")]),
            when: vec![],
            priority: 0,
        });
        let profile = editor.export_profile();
        editor.restore_all();
        assert!(editor.import_profile(profile));
        assert_eq!(editor.overrides().len(), 1);
    }

    #[test]
    fn applying_editor_replaces_registry_bindings() {
        let mut registry = CommandRegistry::default();
        registry.register(Command {
            id: "save",
            label: "Save".into(),
            visible_when: vec![],
            enabled_when: vec![],
            disabled_when: vec![],
            checked_when: None,
        });
        let editor = KeybindingEditor::new([binding("save", "s")]);
        editor.apply(&mut registry);
        assert_eq!(registry.bindings().len(), 1);
    }
}
