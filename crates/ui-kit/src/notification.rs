//! Toast lifecycle, deduplication, progress, actions, and notification-center state.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NotificationId(u64);

impl NotificationId {
    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationSeverity {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationAction<ActionId> {
    pub id: ActionId,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notification<ActionId> {
    pub id: NotificationId,
    pub message: String,
    pub severity: NotificationSeverity,
    pub count: usize,
    pub progress: Option<f32>,
    pub actions: Vec<NotificationAction<ActionId>>,
    pub read: bool,
    pub persistent: bool,
    deadline: Option<f32>,
    paused_remaining: Option<f32>,
}

impl<ActionId> Notification<ActionId> {
    pub const fn deadline(&self) -> Option<f32> {
        self.deadline
    }
    pub const fn paused(&self) -> bool {
        self.paused_remaining.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationEvent<ActionId> {
    Shown(NotificationId),
    Updated(NotificationId),
    Closed(NotificationId),
    Action {
        notification: NotificationId,
        action: ActionId,
    },
}

#[derive(Clone, Debug)]
pub struct NotificationOptions<ActionId> {
    pub severity: NotificationSeverity,
    /// `None` creates a persistent notification.
    pub duration: Option<f32>,
    pub progress: Option<f32>,
    pub actions: Vec<NotificationAction<ActionId>>,
}

impl<ActionId> Default for NotificationOptions<ActionId> {
    fn default() -> Self {
        Self {
            severity: NotificationSeverity::Info,
            duration: Some(5.0),
            progress: None,
            actions: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct NotificationState<ActionId> {
    history: Vec<Notification<ActionId>>,
    visible: Vec<NotificationId>,
    next_id: u64,
    max_visible: usize,
    max_history: usize,
    do_not_disturb: bool,
    center_open: bool,
    center_selected: Option<usize>,
}

impl<ActionId: Clone + Eq> NotificationState<ActionId> {
    pub fn new(max_visible: usize, max_history: usize) -> Self {
        Self {
            history: Vec::new(),
            visible: Vec::new(),
            next_id: 0,
            max_visible,
            max_history,
            do_not_disturb: false,
            center_open: false,
            center_selected: None,
        }
    }

    pub fn history(&self) -> &[Notification<ActionId>] {
        &self.history
    }
    pub fn visible_ids(&self) -> &[NotificationId] {
        &self.visible
    }
    pub fn center_open(&self) -> bool {
        self.center_open
    }
    pub const fn center_selected(&self) -> Option<usize> {
        self.center_selected
    }
    pub const fn do_not_disturb(&self) -> bool {
        self.do_not_disturb
    }
    pub fn unread_count(&self) -> usize {
        self.history
            .iter()
            .filter(|notification| !notification.read)
            .count()
    }

    pub fn notification(&self, id: NotificationId) -> Option<&Notification<ActionId>> {
        self.history
            .iter()
            .find(|notification| notification.id == id)
    }

    /// Adds or merges a notification with the same message and severity.
    pub fn push(
        &mut self,
        message: impl Into<String>,
        options: NotificationOptions<ActionId>,
        now: f32,
    ) -> (NotificationId, NotificationEvent<ActionId>) {
        validate_time(now);
        if let Some(duration) = options.duration {
            assert!(duration.is_finite() && duration >= 0.0);
        }
        if let Some(progress) = options.progress {
            assert!(progress.is_finite());
        }
        let message = message.into();
        if let Some(index) = self.history.iter().position(|notification| {
            notification.message == message && notification.severity == options.severity
        }) {
            let id = self.history[index].id;
            let mut notification = self.history.remove(index);
            notification.count += 1;
            notification.progress = options.progress.map(|value| value.clamp(0.0, 1.0));
            notification.actions = options.actions;
            notification.persistent = options.duration.is_none();
            notification.deadline = options.duration.map(|duration| now + duration);
            notification.paused_remaining = None;
            notification.read = false;
            self.history.insert(0, notification);
            self.visible.retain(|visible| *visible != id);
            self.maybe_show(id);
            return (id, NotificationEvent::Updated(id));
        }
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let id = NotificationId(self.next_id);
        self.history.insert(
            0,
            Notification {
                id,
                message,
                severity: options.severity,
                count: 1,
                progress: options.progress.map(|value| value.clamp(0.0, 1.0)),
                actions: options.actions,
                read: false,
                persistent: options.duration.is_none(),
                deadline: options.duration.map(|duration| now + duration),
                paused_remaining: None,
            },
        );
        self.trim_history();
        self.maybe_show(id);
        (id, NotificationEvent::Shown(id))
    }

    pub fn close(&mut self, id: NotificationId) -> Option<NotificationEvent<ActionId>> {
        let existed = self.visible.contains(&id)
            || self
                .history
                .iter()
                .any(|notification| notification.id == id);
        if !existed {
            return None;
        }
        self.visible.retain(|visible| *visible != id);
        if let Some(notification) = self
            .history
            .iter_mut()
            .find(|notification| notification.id == id)
        {
            notification.read = true;
            notification.deadline = None;
            notification.paused_remaining = None;
        }
        self.promote();
        Some(NotificationEvent::Closed(id))
    }

    /// Removes one notification from both the visible stack and history.
    pub fn remove(&mut self, id: NotificationId) -> Option<NotificationEvent<ActionId>> {
        let index = self
            .history
            .iter()
            .position(|notification| notification.id == id)?;
        self.history.remove(index);
        self.visible.retain(|visible| *visible != id);
        if let Some(selected) = self.center_selected {
            self.center_selected = if self.history.is_empty() {
                None
            } else {
                Some(selected.min(self.history.len() - 1))
            };
        }
        self.promote();
        Some(NotificationEvent::Closed(id))
    }

    pub fn advance(&mut self, now: f32) -> Vec<NotificationEvent<ActionId>> {
        validate_time(now);
        let expired: Vec<_> = self
            .visible
            .iter()
            .copied()
            .filter(|id| {
                self.notification(*id)
                    .and_then(Notification::deadline)
                    .is_some_and(|deadline| now >= deadline)
            })
            .collect();
        expired
            .into_iter()
            .filter_map(|id| self.close(id))
            .collect()
    }

    pub fn set_hovered(&mut self, id: NotificationId, hovered: bool, now: f32) -> bool {
        validate_time(now);
        let Some(notification) = self
            .history
            .iter_mut()
            .find(|notification| notification.id == id)
        else {
            return false;
        };
        if hovered {
            if notification.paused_remaining.is_some() {
                return false;
            }
            let Some(deadline) = notification.deadline.take() else {
                return false;
            };
            notification.paused_remaining = Some((deadline - now).max(0.0));
        } else {
            let Some(remaining) = notification.paused_remaining.take() else {
                return false;
            };
            notification.deadline = Some(now + remaining);
        }
        true
    }

    pub fn set_progress(
        &mut self,
        id: NotificationId,
        progress: f32,
    ) -> Option<NotificationEvent<ActionId>> {
        assert!(progress.is_finite());
        let notification = self
            .history
            .iter_mut()
            .find(|notification| notification.id == id)?;
        notification.progress = Some(progress.clamp(0.0, 1.0));
        Some(NotificationEvent::Updated(id))
    }

    pub fn invoke_action(
        &self,
        notification: NotificationId,
        action: &ActionId,
    ) -> Option<NotificationEvent<ActionId>> {
        self.notification(notification)?
            .actions
            .iter()
            .find(|candidate| candidate.id == *action)
            .map(|candidate| NotificationEvent::Action {
                notification,
                action: candidate.id.clone(),
            })
    }

    pub fn set_do_not_disturb(&mut self, enabled: bool) {
        if self.do_not_disturb == enabled {
            return;
        }
        self.do_not_disturb = enabled;
        if enabled {
            self.visible.clear();
        } else {
            self.promote();
        }
    }

    pub fn open_center(&mut self) {
        self.center_open = true;
        for notification in &mut self.history {
            notification.read = true;
        }
        self.center_selected = (!self.history.is_empty()).then_some(0);
    }

    pub fn close_center(&mut self) {
        self.center_open = false;
        self.center_selected = None;
    }

    pub fn move_center_selection(&mut self, next: bool) -> Option<usize> {
        if !self.center_open || self.history.is_empty() {
            self.center_selected = None;
            return None;
        }
        let current = self.center_selected.unwrap_or(0);
        let selected = if next {
            (current + 1) % self.history.len()
        } else {
            current.checked_sub(1).unwrap_or(self.history.len() - 1)
        };
        self.center_selected = Some(selected);
        Some(selected)
    }

    pub fn select_center(&mut self, index: usize) -> bool {
        if !self.center_open || index >= self.history.len() {
            return false;
        }
        let changed = self.center_selected != Some(index);
        self.center_selected = Some(index);
        changed
    }

    pub fn clear_history(&mut self) -> Vec<NotificationEvent<ActionId>> {
        let ids: Vec<_> = self
            .history
            .iter()
            .map(|notification| notification.id)
            .collect();
        self.history.clear();
        self.visible.clear();
        self.center_selected = None;
        ids.into_iter().map(NotificationEvent::Closed).collect()
    }

    fn maybe_show(&mut self, id: NotificationId) {
        if self.do_not_disturb || self.max_visible == 0 {
            return;
        }
        self.visible.insert(0, id);
        self.visible.truncate(self.max_visible);
    }

    fn promote(&mut self) {
        if self.do_not_disturb {
            return;
        }
        for notification in &self.history {
            if self.visible.len() >= self.max_visible {
                break;
            }
            if !notification.read && !self.visible.contains(&notification.id) {
                self.visible.push(notification.id);
            }
        }
    }

    fn trim_history(&mut self) {
        if self.history.len() <= self.max_history {
            return;
        }
        let removed: Vec<_> = self
            .history
            .drain(self.max_history..)
            .map(|notification| notification.id)
            .collect();
        self.visible.retain(|id| !removed.contains(id));
    }
}

fn validate_time(time: f32) {
    assert!(time.is_finite() && time >= 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_messages_merge_and_reset_expiration() {
        let mut state: NotificationState<u32> = NotificationState::new(3, 20);
        let (id, _) = state.push("Saved", NotificationOptions::default(), 0.0);
        let (same, event) = state.push("Saved", NotificationOptions::default(), 2.0);
        assert_eq!(id, same);
        assert_eq!(event, NotificationEvent::Updated(id));
        assert_eq!(state.notification(id).unwrap().count, 2);
        assert_eq!(state.notification(id).unwrap().deadline(), Some(7.0));
    }

    #[test]
    fn hover_pauses_and_resumes_remaining_lifetime() {
        let mut state: NotificationState<u32> = NotificationState::new(3, 20);
        let (id, _) = state.push("Build", NotificationOptions::default(), 0.0);
        assert!(state.set_hovered(id, true, 3.0));
        assert!(state.notification(id).unwrap().paused());
        assert!(state.advance(20.0).is_empty());
        assert!(state.set_hovered(id, false, 20.0));
        assert!(state.advance(21.9).is_empty());
        assert_eq!(state.advance(22.0), vec![NotificationEvent::Closed(id)]);
    }

    #[test]
    fn progress_actions_and_persistent_notifications_are_explicit() {
        let mut state = NotificationState::new(3, 20);
        let options = NotificationOptions {
            duration: None,
            progress: Some(0.1),
            actions: vec![NotificationAction {
                id: 7,
                label: "Cancel".into(),
            }],
            ..Default::default()
        };
        let (id, _) = state.push("Downloading", options, 0.0);
        assert_eq!(
            state.set_progress(id, 1.5),
            Some(NotificationEvent::Updated(id))
        );
        assert_eq!(state.notification(id).unwrap().progress, Some(1.0));
        assert_eq!(
            state.invoke_action(id, &7),
            Some(NotificationEvent::Action {
                notification: id,
                action: 7
            })
        );
        assert!(state.advance(100.0).is_empty());
    }

    #[test]
    fn do_not_disturb_keeps_history_and_center_marks_it_read() {
        let mut state: NotificationState<u32> = NotificationState::new(2, 20);
        state.set_do_not_disturb(true);
        state.push("One", NotificationOptions::default(), 0.0);
        state.push("Two", NotificationOptions::default(), 0.0);
        assert!(state.visible_ids().is_empty());
        assert_eq!(state.unread_count(), 2);
        state.set_do_not_disturb(false);
        assert_eq!(state.visible_ids().len(), 2);
        state.open_center();
        assert_eq!(state.unread_count(), 0);
        assert_eq!(state.move_center_selection(true), Some(1));
        assert_eq!(state.move_center_selection(true), Some(0));
    }

    #[test]
    fn visible_and_history_limits_are_independent() {
        let mut state: NotificationState<u32> = NotificationState::new(2, 3);
        for index in 0..5 {
            state.push(
                format!("Message {index}"),
                NotificationOptions::default(),
                0.0,
            );
        }
        assert_eq!(state.visible_ids().len(), 2);
        assert_eq!(state.history().len(), 3);
        assert_eq!(state.clear_history().len(), 3);
    }

    #[test]
    fn removing_one_history_item_repairs_the_center_selection() {
        let mut state: NotificationState<u32> = NotificationState::new(2, 20);
        let (old, _) = state.push("Old", NotificationOptions::default(), 0.0);
        let (new, _) = state.push("New", NotificationOptions::default(), 0.0);
        state.open_center();
        assert!(state.select_center(1));
        assert_eq!(state.remove(old), Some(NotificationEvent::Closed(old)));
        assert_eq!(state.center_selected(), Some(0));
        assert_eq!(state.history()[0].id, new);
    }
}
