//! Dynamic context menus backed by the shared command registry.

use crate::command::{CommandRegistry, Key, KeyChord};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextMenuSpec<CommandId> {
    Command(CommandId),
    Submenu { label: String, entries: Vec<Self> },
    Separator,
    Header(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextMenuEntry<CommandId> {
    Command {
        id: CommandId,
        label: String,
        enabled: bool,
        checked: bool,
        shortcut: Option<String>,
    },
    Submenu {
        label: String,
        entries: Vec<Self>,
    },
    Separator,
    Header(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextMenu<CommandId> {
    entries: Vec<ContextMenuEntry<CommandId>>,
    recent: Vec<CommandId>,
    recent_limit: usize,
}

impl<CommandId: Clone + Eq> ContextMenu<CommandId> {
    pub fn new(recent_limit: usize) -> Self {
        Self {
            entries: Vec::new(),
            recent: Vec::new(),
            recent_limit,
        }
    }

    pub fn entries(&self) -> &[ContextMenuEntry<CommandId>] {
        &self.entries
    }
    pub fn recent(&self) -> &[CommandId] {
        &self.recent
    }

    pub fn rebuild<ContextKey: Clone + Eq>(
        &mut self,
        specs: &[ContextMenuSpec<CommandId>],
        registry: &CommandRegistry<CommandId, ContextKey>,
    ) {
        self.entries = build_entries(specs, registry);
    }

    pub fn recent_entries<ContextKey: Clone + Eq>(
        &self,
        registry: &CommandRegistry<CommandId, ContextKey>,
    ) -> Vec<ContextMenuEntry<CommandId>> {
        build_entries(
            &self
                .recent
                .iter()
                .cloned()
                .map(ContextMenuSpec::Command)
                .collect::<Vec<_>>(),
            registry,
        )
    }

    /// Validates against live command state before returning an activation.
    pub fn activate<ContextKey: Clone + Eq>(
        &mut self,
        id: &CommandId,
        registry: &CommandRegistry<CommandId, ContextKey>,
    ) -> Option<CommandId> {
        let command = registry.execute(id)?;
        self.recent.retain(|candidate| candidate != id);
        self.recent.insert(0, command.clone());
        self.recent.truncate(self.recent_limit);
        Some(command)
    }
}

fn build_entries<CommandId: Clone + Eq, ContextKey: Clone + Eq>(
    specs: &[ContextMenuSpec<CommandId>],
    registry: &CommandRegistry<CommandId, ContextKey>,
) -> Vec<ContextMenuEntry<CommandId>> {
    let mut entries = Vec::new();
    for spec in specs {
        let entry = match spec {
            ContextMenuSpec::Command(id) => {
                let Some(status) = registry.status(id).filter(|status| status.visible) else {
                    continue;
                };
                ContextMenuEntry::Command {
                    id: id.clone(),
                    label: registry.label(id).unwrap_or_default().to_owned(),
                    enabled: status.enabled,
                    checked: status.checked,
                    shortcut: registry.shortcut(id).map(format_sequence),
                }
            }
            ContextMenuSpec::Submenu {
                label,
                entries: children,
            } => {
                let children = build_entries(children, registry);
                if children.iter().all(|entry| {
                    matches!(
                        entry,
                        ContextMenuEntry::Separator | ContextMenuEntry::Header(_)
                    )
                }) {
                    continue;
                }
                ContextMenuEntry::Submenu {
                    label: label.clone(),
                    entries: children,
                }
            }
            ContextMenuSpec::Separator => {
                if entries.is_empty() || matches!(entries.last(), Some(ContextMenuEntry::Separator))
                {
                    continue;
                }
                ContextMenuEntry::Separator
            }
            ContextMenuSpec::Header(label) => ContextMenuEntry::Header(label.clone()),
        };
        entries.push(entry);
    }
    while matches!(entries.last(), Some(ContextMenuEntry::Separator)) {
        entries.pop();
    }
    entries
}

fn format_sequence(sequence: &[KeyChord]) -> String {
    sequence
        .iter()
        .map(format_chord)
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_chord(chord: &KeyChord) -> String {
    let mut parts = Vec::new();
    if chord.modifiers.control {
        parts.push("Ctrl".to_owned());
    }
    if chord.modifiers.alt {
        parts.push("Alt".to_owned());
    }
    if chord.modifiers.shift {
        parts.push("Shift".to_owned());
    }
    if chord.modifiers.meta {
        parts.push("Meta".to_owned());
    }
    parts.push(match &chord.key {
        Key::Character(value) => value.to_uppercase(),
        Key::Enter => "Enter".into(),
        Key::Escape => "Esc".into(),
        Key::Tab => "Tab".into(),
        Key::Space => "Space".into(),
        Key::Backspace => "Backspace".into(),
        Key::Delete => "Delete".into(),
        Key::ArrowUp => "Up".into(),
        Key::ArrowDown => "Down".into(),
        Key::ArrowLeft => "Left".into(),
        Key::ArrowRight => "Right".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::PageUp => "PageUp".into(),
        Key::PageDown => "PageDown".into(),
        Key::Function(number) => format!("F{number}"),
    });
    parts.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{Command, Keybinding, Modifiers};

    fn command<'a>(id: &'a str, label: &'a str) -> Command<&'a str, &'a str> {
        Command {
            id,
            label: label.into(),
            visible_when: vec![],
            enabled_when: vec![],
            disabled_when: vec![],
            checked_when: None,
        }
    }

    #[test]
    fn menu_syncs_command_state_and_shortcut_text() {
        let mut registry = CommandRegistry::default();
        let mut save = command("save", "Save");
        save.checked_when = Some("saved");
        registry.register(save);
        registry.bind(Keybinding {
            command: "save",
            sequence: vec![KeyChord::new(
                Key::character("s"),
                Modifiers {
                    control: true,
                    ..Modifiers::default()
                },
            )],
            when: vec![],
            priority: 0,
        });
        registry.set_context(["saved"]);
        let mut menu = ContextMenu::new(3);
        menu.rebuild(&[ContextMenuSpec::Command("save")], &registry);
        assert!(matches!(&menu.entries()[0], ContextMenuEntry::Command {
            enabled: true, checked: true, shortcut: Some(value), .. } if value == "Ctrl+S"));
    }

    #[test]
    fn invisible_items_and_redundant_separators_are_removed() {
        let mut registry = CommandRegistry::default();
        let mut hidden = command("hidden", "Hidden");
        hidden.visible_when.push("show");
        registry.register(hidden);
        registry.register(command("open", "Open"));
        let mut menu = ContextMenu::new(0);
        menu.rebuild(
            &[
                ContextMenuSpec::Separator,
                ContextMenuSpec::Command("hidden"),
                ContextMenuSpec::Separator,
                ContextMenuSpec::Command("open"),
                ContextMenuSpec::Separator,
            ],
            &registry,
        );
        assert_eq!(menu.entries().len(), 1);
    }

    #[test]
    fn empty_submenus_are_removed_recursively() {
        let registry = CommandRegistry::<&str, &str>::default();
        let mut menu = ContextMenu::new(0);
        menu.rebuild(
            &[ContextMenuSpec::Submenu {
                label: "More".into(),
                entries: vec![ContextMenuSpec::Separator],
            }],
            &registry,
        );
        assert!(menu.entries().is_empty());
    }

    #[test]
    fn activation_tracks_bounded_recent_commands() {
        let mut registry = CommandRegistry::default();
        for id in ["a", "b", "c"] {
            registry.register(command(id, id));
        }
        let mut menu = ContextMenu::new(2);
        menu.activate(&"a", &registry);
        menu.activate(&"b", &registry);
        menu.activate(&"a", &registry);
        menu.activate(&"c", &registry);
        assert_eq!(menu.recent(), ["c", "a"]);
        assert_eq!(menu.recent_entries(&registry).len(), 2);
    }
}
