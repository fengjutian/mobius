//! Geometry and state for modal dialogs and multi-step wizards.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogDismiss {
    Escape,
    Backdrop,
    CancelAction,
    Programmatic,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogEvent<ActionId> {
    Opened,
    Action(ActionId),
    Dismissed(DialogDismiss),
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialogTask(u64);

/// Renderer-independent lifecycle and action policy for a modal dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogState<ActionId> {
    open: bool,
    dismiss_on_escape: bool,
    dismiss_on_backdrop: bool,
    default_action: Option<ActionId>,
    cancel_action: Option<ActionId>,
    busy: bool,
    task_version: u64,
    error: Option<String>,
}

impl<ActionId: Clone + Eq> Default for DialogState<ActionId> {
    fn default() -> Self {
        Self {
            open: false,
            dismiss_on_escape: true,
            dismiss_on_backdrop: true,
            default_action: None,
            cancel_action: None,
            busy: false,
            task_version: 0,
            error: None,
        }
    }
}

impl<ActionId: Clone + Eq> DialogState<ActionId> {
    pub fn new(default_action: Option<ActionId>, cancel_action: Option<ActionId>) -> Self {
        Self {
            default_action,
            cancel_action,
            ..Self::default()
        }
    }
    pub const fn is_open(&self) -> bool {
        self.open
    }
    pub const fn is_busy(&self) -> bool {
        self.busy
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub fn set_dismiss_policy(&mut self, escape: bool, backdrop: bool) {
        self.dismiss_on_escape = escape;
        self.dismiss_on_backdrop = backdrop;
    }
    pub fn open(&mut self) -> Option<DialogEvent<ActionId>> {
        if self.open {
            return None;
        }
        self.open = true;
        self.error = None;
        Some(DialogEvent::Opened)
    }
    pub fn activate(&self, action: &ActionId) -> Option<DialogEvent<ActionId>> {
        (self.open && !self.busy).then(|| DialogEvent::Action(action.clone()))
    }
    pub fn activate_default(&self) -> Option<DialogEvent<ActionId>> {
        self.default_action
            .as_ref()
            .and_then(|action| self.activate(action))
    }
    /// Escape activates an explicit cancel action before falling back to dismissal.
    pub fn escape(&mut self) -> Option<DialogEvent<ActionId>> {
        if !self.open || self.busy || !self.dismiss_on_escape {
            return None;
        }
        if let Some(action) = self.cancel_action.clone() {
            return Some(DialogEvent::Action(action));
        }
        self.dismiss(DialogDismiss::Escape)
    }
    pub fn backdrop(&mut self) -> Option<DialogEvent<ActionId>> {
        if !self.dismiss_on_backdrop {
            return None;
        }
        self.dismiss(DialogDismiss::Backdrop)
    }
    pub fn dismiss(&mut self, reason: DialogDismiss) -> Option<DialogEvent<ActionId>> {
        if !self.open || self.busy {
            return None;
        }
        self.open = false;
        self.error = None;
        Some(DialogEvent::Dismissed(reason))
    }
    pub fn begin_task(&mut self) -> Option<DialogTask> {
        if !self.open || self.busy {
            return None;
        }
        self.task_version = self.task_version.wrapping_add(1).max(1);
        self.busy = true;
        self.error = None;
        Some(DialogTask(self.task_version))
    }
    /// Completes only the newest task; success optionally closes the dialog.
    pub fn finish_task(
        &mut self,
        task: DialogTask,
        result: Result<(), String>,
        close_on_success: bool,
    ) -> Option<DialogEvent<ActionId>> {
        if !self.busy || task.0 != self.task_version {
            return None;
        }
        self.busy = false;
        match result {
            Ok(()) if close_on_success => self.dismiss(DialogDismiss::Programmatic),
            Ok(()) => None,
            Err(error) => {
                let error = error.trim().to_owned();
                self.error = (!error.is_empty()).then(|| error.clone());
                Some(DialogEvent::Failed(error))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WizardStep<StepId> {
    pub id: StepId,
    pub enabled: bool,
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WizardState<StepId> {
    steps: Vec<WizardStep<StepId>>,
    current: usize,
    furthest: usize,
}

impl<StepId: Clone + Eq> WizardState<StepId> {
    pub fn new(steps: impl IntoIterator<Item = WizardStep<StepId>>) -> Self {
        let steps: Vec<_> = steps.into_iter().collect();
        assert!(!steps.is_empty(), "a wizard needs at least one step");
        for index in 0..steps.len() {
            assert!(
                !steps[..index].iter().any(|step| step.id == steps[index].id),
                "wizard step identifiers must be unique"
            );
        }
        let current = steps
            .iter()
            .position(|step| step.enabled)
            .expect("a wizard needs an enabled step");
        Self {
            steps,
            current,
            furthest: current,
        }
    }
    pub fn current(&self) -> &StepId {
        &self.steps[self.current].id
    }
    pub fn steps(&self) -> &[WizardStep<StepId>] {
        &self.steps
    }
    pub fn is_first(&self) -> bool {
        self.previous_index().is_none()
    }
    pub fn is_last(&self) -> bool {
        self.next_index().is_none()
    }
    pub fn can_advance(&self) -> bool {
        self.steps[self.current].complete && !self.is_last()
    }
    pub fn visited(&self, id: &StepId) -> bool {
        self.steps
            .iter()
            .position(|step| &step.id == id)
            .is_some_and(|index| index <= self.furthest)
    }
    pub fn set_complete(&mut self, id: &StepId, complete: bool) -> bool {
        let Some(step) = self.steps.iter_mut().find(|step| &step.id == id) else {
            return false;
        };
        let changed = step.complete != complete;
        step.complete = complete;
        changed
    }
    pub fn advance(&mut self) -> Option<&StepId> {
        if !self.steps[self.current].complete {
            return None;
        }
        let next = self.next_index()?;
        self.current = next;
        self.furthest = self.furthest.max(next);
        Some(self.current())
    }
    pub fn previous(&mut self) -> Option<&StepId> {
        self.current = self.previous_index()?;
        Some(self.current())
    }
    /// Allows revisiting reached steps, but not skipping into unvisited steps.
    pub fn go_to(&mut self, id: &StepId) -> bool {
        let Some(index) = self
            .steps
            .iter()
            .position(|step| &step.id == id && step.enabled)
        else {
            return false;
        };
        if index > self.furthest {
            return false;
        }
        self.current = index;
        true
    }
    fn next_index(&self) -> Option<usize> {
        (self.current + 1..self.steps.len()).find(|index| self.steps[*index].enabled)
    }
    fn previous_index(&self) -> Option<usize> {
        (0..self.current)
            .rev()
            .find(|index| self.steps[*index].enabled)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogStyle {
    pub preferred_width: f32,
    pub max_width: f32,
    pub margin: f32,
    pub padding: f32,
    pub title_height: f32,
    pub footer_height: f32,
    pub section_gap: f32,
    pub action_gap: f32,
}

impl Default for DialogStyle {
    fn default() -> Self {
        Self {
            preferred_width: 480.0,
            max_width: 640.0,
            margin: 24.0,
            padding: 20.0,
            title_height: 28.0,
            footer_height: 32.0,
            section_gap: 16.0,
            action_gap: 8.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DialogLayout {
    panel: [f32; 4],
    title: [f32; 4],
    body: [f32; 4],
    footer: [f32; 4],
    actions: Vec<[f32; 4]>,
}

impl DialogLayout {
    /// Centers a dialog in `viewport`, shrinking the body before chrome.
    pub fn new(
        viewport: [f32; 4],
        preferred_body_height: f32,
        action_widths: &[f32],
        style: DialogStyle,
    ) -> Self {
        validate(viewport, preferred_body_height, action_widths, style);
        let available_width = (viewport[2] - style.margin * 2.0).max(0.0);
        let width = style
            .preferred_width
            .min(style.max_width)
            .min(available_width);
        let fixed_height = style.padding * 2.0
            + style.title_height
            + style.section_gap * 2.0
            + style.footer_height;
        let available_height = (viewport[3] - style.margin * 2.0).max(0.0);
        let body_height = preferred_body_height.min((available_height - fixed_height).max(0.0));
        let height = (fixed_height + body_height).min(viewport[3]);
        let panel = [
            viewport[0] + (viewport[2] - width) / 2.0,
            viewport[1] + (viewport[3] - height) / 2.0,
            width,
            height,
        ];
        let inner_x = panel[0] + style.padding;
        let inner_width = (panel[2] - style.padding * 2.0).max(0.0);
        let title = [
            inner_x,
            panel[1] + style.padding,
            inner_width,
            style.title_height,
        ];
        let body = [
            inner_x,
            title[1] + title[3] + style.section_gap,
            inner_width,
            body_height,
        ];
        let footer = [
            inner_x,
            body[1] + body[3] + style.section_gap,
            inner_width,
            style.footer_height,
        ];
        let total_actions = action_widths.iter().sum::<f32>()
            + style.action_gap * action_widths.len().saturating_sub(1) as f32;
        let mut x = footer[0] + (footer[2] - total_actions).max(0.0);
        let actions = action_widths
            .iter()
            .map(|width| {
                let bounds = [x, footer[1], *width, footer[3]];
                x += *width + style.action_gap;
                bounds
            })
            .collect();
        Self {
            panel,
            title,
            body,
            footer,
            actions,
        }
    }

    pub fn panel_bounds(&self) -> [f32; 4] {
        self.panel
    }
    pub fn title_bounds(&self) -> [f32; 4] {
        self.title
    }
    pub fn body_bounds(&self) -> [f32; 4] {
        self.body
    }
    pub fn footer_bounds(&self) -> [f32; 4] {
        self.footer
    }
    pub fn action_bounds(&self, index: usize) -> Option<[f32; 4]> {
        self.actions.get(index).copied()
    }
    pub fn action_at(&self, point: [f32; 2]) -> Option<usize> {
        assert!(point.into_iter().all(f32::is_finite));
        self.actions
            .iter()
            .position(|bounds| contains(*bounds, point))
    }
}

fn validate(viewport: [f32; 4], body: f32, actions: &[f32], style: DialogStyle) {
    assert!(viewport.into_iter().all(f32::is_finite));
    assert!(viewport[2] >= 0.0 && viewport[3] >= 0.0);
    assert!(body.is_finite() && body >= 0.0);
    assert!(
        actions
            .iter()
            .all(|value| value.is_finite() && *value >= 0.0)
    );
    for value in [
        style.preferred_width,
        style.max_width,
        style.margin,
        style.padding,
        style.title_height,
        style.footer_height,
        style.section_gap,
        style.action_gap,
    ] {
        assert!(value.is_finite() && value >= 0.0);
    }
}

fn contains([x, y, width, height]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    px >= x && px < x + width && py >= y && py < y + height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_centers_sections_and_end_aligns_actions() {
        let layout = DialogLayout::new(
            [0.0, 0.0, 800.0, 600.0],
            160.0,
            &[80.0, 96.0],
            Default::default(),
        );
        assert_eq!(layout.panel_bounds(), [160.0, 154.0, 480.0, 292.0]);
        assert_eq!(layout.title_bounds(), [180.0, 174.0, 440.0, 28.0]);
        assert_eq!(layout.body_bounds(), [180.0, 218.0, 440.0, 160.0]);
        assert_eq!(layout.action_bounds(0), Some([436.0, 394.0, 80.0, 32.0]));
        assert_eq!(layout.action_bounds(1), Some([524.0, 394.0, 96.0, 32.0]));
        assert_eq!(layout.action_at([550.0, 410.0]), Some(1));
    }

    #[test]
    fn body_shrinks_to_keep_dialog_inside_a_small_viewport() {
        let layout = DialogLayout::new([10.0, 20.0, 240.0, 180.0], 500.0, &[], Default::default());
        assert_eq!(layout.panel_bounds(), [34.0, 44.0, 192.0, 132.0]);
        assert_eq!(layout.body_bounds()[3], 0.0);
        assert_eq!(layout.action_at([0.0, 0.0]), None);
    }

    #[test]
    fn dialog_routes_default_cancel_and_dismiss_actions() {
        let mut state = DialogState::new(Some("save"), Some("cancel"));
        assert_eq!(state.open(), Some(DialogEvent::Opened));
        assert_eq!(state.activate_default(), Some(DialogEvent::Action("save")));
        assert_eq!(state.escape(), Some(DialogEvent::Action("cancel")));
        assert!(state.is_open());
        assert_eq!(
            state.backdrop(),
            Some(DialogEvent::Dismissed(DialogDismiss::Backdrop))
        );
    }

    #[test]
    fn dialog_blocks_dismissal_while_task_is_running() {
        let mut state = DialogState::<()>::default();
        state.open();
        let task = state.begin_task().unwrap();
        assert_eq!(state.escape(), None);
        assert_eq!(
            state.finish_task(task, Err(" retry ".into()), true),
            Some(DialogEvent::Failed("retry".into()))
        );
        assert_eq!(state.error(), Some("retry"));
        assert!(state.is_open());
    }

    #[test]
    fn successful_task_can_close_dialog() {
        let mut state = DialogState::<()>::default();
        state.open();
        let task = state.begin_task().unwrap();
        assert_eq!(
            state.finish_task(task, Ok(()), true),
            Some(DialogEvent::Dismissed(DialogDismiss::Programmatic))
        );
        assert!(!state.is_open());
    }

    #[test]
    fn wizard_requires_completion_and_skips_disabled_steps() {
        let mut wizard = WizardState::new([
            WizardStep {
                id: "source",
                enabled: true,
                complete: false,
            },
            WizardStep {
                id: "optional",
                enabled: false,
                complete: false,
            },
            WizardStep {
                id: "confirm",
                enabled: true,
                complete: false,
            },
        ]);
        assert_eq!(wizard.advance(), None);
        wizard.set_complete(&"source", true);
        assert_eq!(wizard.advance(), Some(&"confirm"));
        assert!(wizard.visited(&"confirm"));
        assert_eq!(wizard.previous(), Some(&"source"));
        assert!(wizard.go_to(&"confirm"));
    }
}
