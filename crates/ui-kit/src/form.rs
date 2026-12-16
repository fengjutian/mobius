//! Form field lifecycle, versioned validation, submission, and common control state.

use crate::{action::Direction, text_field::TextFieldState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValidationToken(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSnapshot {
    pub dirty: bool,
    pub touched: bool,
    pub disabled: bool,
    pub read_only: bool,
    pub validating: bool,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FieldState<T> {
    value: T,
    initial: T,
    touched: bool,
    disabled: bool,
    read_only: bool,
    validating: bool,
    validation_version: u64,
    errors: Vec<String>,
}

impl<T: Clone + PartialEq> FieldState<T> {
    pub fn new(value: T) -> Self {
        Self {
            initial: value.clone(),
            value,
            touched: false,
            disabled: false,
            read_only: false,
            validating: false,
            validation_version: 0,
            errors: Vec::new(),
        }
    }

    pub fn value(&self) -> &T {
        &self.value
    }
    pub fn errors(&self) -> &[String] {
        &self.errors
    }
    pub fn dirty(&self) -> bool {
        self.value != self.initial
    }
    pub const fn touched(&self) -> bool {
        self.touched
    }
    pub const fn disabled(&self) -> bool {
        self.disabled
    }
    pub const fn read_only(&self) -> bool {
        self.read_only
    }
    pub const fn validating(&self) -> bool {
        self.validating
    }
    pub fn valid(&self) -> bool {
        self.disabled || self.errors.is_empty()
    }

    pub fn set_value(&mut self, value: T) -> bool {
        if self.disabled || self.read_only || self.value == value {
            return false;
        }
        self.value = value;
        self.errors.clear();
        self.validating = false;
        self.validation_version = self.validation_version.wrapping_add(1);
        true
    }

    pub fn touch(&mut self) -> bool {
        let changed = !self.touched;
        self.touched = true;
        changed
    }

    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
    }
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    pub fn reset(&mut self) {
        self.value = self.initial.clone();
        self.touched = false;
        self.validating = false;
        self.errors.clear();
        self.validation_version = self.validation_version.wrapping_add(1);
    }

    pub fn commit_initial(&mut self) {
        self.initial = self.value.clone();
    }

    pub fn set_errors(&mut self, errors: impl IntoIterator<Item = String>) {
        self.errors = normalized_errors(errors);
        self.validating = false;
    }

    pub fn begin_validation(&mut self) -> ValidationToken {
        self.validation_version = self.validation_version.wrapping_add(1).max(1);
        self.validating = true;
        ValidationToken(self.validation_version)
    }

    /// Applies only the newest asynchronous validation result.
    pub fn apply_validation(
        &mut self,
        token: ValidationToken,
        errors: impl IntoIterator<Item = String>,
    ) -> bool {
        if token.0 != self.validation_version {
            return false;
        }
        self.errors = normalized_errors(errors);
        self.validating = false;
        true
    }

    pub fn snapshot(&self) -> FieldSnapshot {
        FieldSnapshot {
            dirty: self.dirty(),
            touched: self.touched,
            disabled: self.disabled,
            read_only: self.read_only,
            validating: self.validating,
            errors: self.errors.clone(),
        }
    }
}

fn normalized_errors(errors: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut normalized = Vec::new();
    for error in errors {
        let error = error.trim().to_owned();
        if !error.is_empty() && !normalized.contains(&error) {
            normalized.push(error);
        }
    }
    normalized
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubmitState {
    #[default]
    Idle,
    Submitting,
    Succeeded,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubmitToken(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormState<FieldId> {
    fields: Vec<(FieldId, FieldSnapshot)>,
    submit_state: SubmitState,
    submit_version: u64,
    submit_error: Option<String>,
}

impl<FieldId: Clone + Eq> Default for FormState<FieldId> {
    fn default() -> Self {
        Self {
            fields: Vec::new(),
            submit_state: SubmitState::Idle,
            submit_version: 0,
            submit_error: None,
        }
    }
}

impl<FieldId: Clone + Eq> FormState<FieldId> {
    pub fn sync_field<T: Clone + PartialEq>(&mut self, id: FieldId, field: &FieldState<T>) {
        let snapshot = field.snapshot();
        if let Some((_, existing)) = self
            .fields
            .iter_mut()
            .find(|(candidate, _)| *candidate == id)
        {
            *existing = snapshot;
        } else {
            self.fields.push((id, snapshot));
        }
    }

    pub fn remove_field(&mut self, id: &FieldId) -> bool {
        let before = self.fields.len();
        self.fields.retain(|(candidate, _)| candidate != id);
        before != self.fields.len()
    }

    pub fn dirty(&self) -> bool {
        self.fields
            .iter()
            .any(|(_, field)| !field.disabled && field.dirty)
    }
    pub fn validating(&self) -> bool {
        self.fields
            .iter()
            .any(|(_, field)| !field.disabled && field.validating)
    }
    pub fn valid(&self) -> bool {
        self.fields
            .iter()
            .all(|(_, field)| field.disabled || field.errors.is_empty())
    }
    pub const fn submit_state(&self) -> SubmitState {
        self.submit_state
    }
    pub fn submit_error(&self) -> Option<&str> {
        self.submit_error.as_deref()
    }

    pub fn error_summary(&self, touched_only: bool) -> Vec<(FieldId, String)> {
        self.fields
            .iter()
            .flat_map(|(id, field)| {
                let visible = !field.disabled && (!touched_only || field.touched);
                field
                    .errors
                    .iter()
                    .filter(move |_| visible)
                    .map(move |error| (id.clone(), error.clone()))
            })
            .collect()
    }

    pub fn begin_submit(&mut self) -> Option<SubmitToken> {
        if !self.valid() || self.validating() || self.submit_state == SubmitState::Submitting {
            return None;
        }
        self.submit_version = self.submit_version.wrapping_add(1).max(1);
        self.submit_state = SubmitState::Submitting;
        self.submit_error = None;
        Some(SubmitToken(self.submit_version))
    }

    pub fn finish_submit(&mut self, token: SubmitToken, result: Result<(), String>) -> bool {
        if token.0 != self.submit_version || self.submit_state != SubmitState::Submitting {
            return false;
        }
        match result {
            Ok(()) => {
                self.submit_state = SubmitState::Succeeded;
                self.submit_error = None;
            }
            Err(error) => {
                self.submit_state = SubmitState::Failed;
                self.submit_error = Some(error);
            }
        }
        true
    }

    pub fn reset_submit(&mut self) {
        self.submit_version = self.submit_version.wrapping_add(1);
        self.submit_state = SubmitState::Idle;
        self.submit_error = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderState {
    value: f32,
    minimum: f32,
    maximum: f32,
    step: f32,
    page_step: f32,
}

impl SliderState {
    pub fn new(value: f32, minimum: f32, maximum: f32, step: f32) -> Self {
        assert!(
            [value, minimum, maximum, step]
                .into_iter()
                .all(f32::is_finite)
        );
        assert!(maximum >= minimum && step > 0.0);
        let mut state = Self {
            value: minimum,
            minimum,
            maximum,
            step,
            page_step: step * 10.0,
        };
        state.set(value);
        state
    }
    pub const fn value(self) -> f32 {
        self.value
    }
    pub fn ratio(self) -> f32 {
        if self.maximum == self.minimum {
            0.0
        } else {
            (self.value - self.minimum) / (self.maximum - self.minimum)
        }
    }
    pub fn set(&mut self, value: f32) -> bool {
        assert!(value.is_finite());
        let steps = ((value - self.minimum) / self.step).round();
        let next = (self.minimum + steps * self.step).clamp(self.minimum, self.maximum);
        let changed = (self.value - next).abs() > f32::EPSILON;
        self.value = next;
        changed
    }
    pub fn set_ratio(&mut self, ratio: f32) -> bool {
        assert!(ratio.is_finite());
        self.set(self.minimum + (self.maximum - self.minimum) * ratio.clamp(0.0, 1.0))
    }
    pub fn move_value(&mut self, direction: Direction) -> bool {
        match direction {
            Direction::Start => self.set(self.minimum),
            Direction::End => self.set(self.maximum),
            Direction::Previous | Direction::Left | Direction::Down => {
                self.set(self.value - self.step)
            }
            Direction::Next | Direction::Right | Direction::Up => self.set(self.value + self.step),
            Direction::PageUp => self.set(self.value + self.page_step),
            Direction::PageDown => self.set(self.value - self.page_step),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberInputState {
    field: TextFieldState,
    minimum: Option<i64>,
    maximum: Option<i64>,
    step: i64,
    value: Option<i64>,
    invalid: bool,
}

impl NumberInputState {
    pub fn new(value: i64, minimum: Option<i64>, maximum: Option<i64>, step: i64) -> Self {
        assert!(step > 0);
        assert!(minimum.zip(maximum).is_none_or(|(min, max)| max >= min));
        let value = clamp_i64(value, minimum, maximum);
        Self {
            field: TextFieldState::new(value.to_string()),
            minimum,
            maximum,
            step,
            value: Some(value),
            invalid: false,
        }
    }
    pub fn field(&self) -> &TextFieldState {
        &self.field
    }
    pub fn field_mut(&mut self) -> &mut TextFieldState {
        &mut self.field
    }
    pub const fn value(&self) -> Option<i64> {
        self.value
    }
    pub const fn invalid(&self) -> bool {
        self.invalid
    }
    pub fn commit(&mut self) -> bool {
        let parsed = self.field.text().trim().parse::<i64>().ok();
        let Some(parsed) = parsed else {
            self.invalid = true;
            return false;
        };
        let value = clamp_i64(parsed, self.minimum, self.maximum);
        self.value = Some(value);
        self.invalid = false;
        self.field.select_all();
        self.field.insert(&value.to_string());
        true
    }
    pub fn step_by(&mut self, amount: i64) -> bool {
        let base = self.value.unwrap_or_else(|| self.minimum.unwrap_or(0));
        let next = clamp_i64(
            base.saturating_add(self.step.saturating_mul(amount)),
            self.minimum,
            self.maximum,
        );
        if self.value == Some(next) && !self.invalid {
            return false;
        }
        self.value = Some(next);
        self.invalid = false;
        self.field.select_all();
        self.field.insert(&next.to_string());
        true
    }
}

fn clamp_i64(value: i64, minimum: Option<i64>, maximum: Option<i64>) -> i64 {
    value
        .max(minimum.unwrap_or(i64::MIN))
        .min(maximum.unwrap_or(i64::MAX))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment<Id> {
    pub id: Id,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SegmentedState<Id> {
    segments: Vec<Segment<Id>>,
    selected: Option<Id>,
}

impl<Id: Clone + Eq> SegmentedState<Id> {
    pub fn new(segments: impl IntoIterator<Item = Segment<Id>>, selected: Option<Id>) -> Self {
        let segments: Vec<_> = segments.into_iter().collect();
        let selected = selected.filter(|id| {
            segments
                .iter()
                .any(|segment| segment.enabled && segment.id == *id)
        });
        Self { segments, selected }
    }
    pub fn selected(&self) -> Option<&Id> {
        self.selected.as_ref()
    }
    pub fn select(&mut self, id: &Id) -> bool {
        if !self
            .segments
            .iter()
            .any(|segment| segment.enabled && segment.id == *id)
            || self.selected.as_ref() == Some(id)
        {
            return false;
        }
        self.selected = Some(id.clone());
        true
    }
    pub fn move_selection(&mut self, direction: Direction) -> Option<Id> {
        let enabled: Vec<_> = self
            .segments
            .iter()
            .filter(|segment| segment.enabled)
            .map(|segment| segment.id.clone())
            .collect();
        if enabled.is_empty() {
            self.selected = None;
            return None;
        }
        let current = self
            .selected
            .as_ref()
            .and_then(|id| enabled.iter().position(|candidate| candidate == id));
        let next = match direction {
            Direction::Start | Direction::PageUp => 0,
            Direction::End | Direction::PageDown => enabled.len() - 1,
            Direction::Previous | Direction::Left | Direction::Up => current
                .map_or(enabled.len() - 1, |index| {
                    index.checked_sub(1).unwrap_or(enabled.len() - 1)
                }),
            Direction::Next | Direction::Right | Direction::Down => {
                current.map_or(0, |index| (index + 1) % enabled.len())
            }
        };
        self.selected = Some(enabled[next].clone());
        self.selected.clone()
    }
}

/// Equal-width geometry for a segmented selector.
#[derive(Clone, Debug, PartialEq)]
pub struct SegmentedLayout {
    bounds: [f32; 4],
    segments: Vec<[f32; 4]>,
}

impl SegmentedLayout {
    pub fn new(bounds: [f32; 4], count: usize) -> Self {
        let width = if count == 0 {
            0.0
        } else {
            bounds[2].max(0.0) / count as f32
        };
        let segments = (0..count)
            .map(|index| {
                [
                    bounds[0] + width * index as f32,
                    bounds[1],
                    width,
                    bounds[3].max(0.0),
                ]
            })
            .collect();
        Self { bounds, segments }
    }

    pub fn bounds(&self) -> [f32; 4] {
        self.bounds
    }

    pub fn segments(&self) -> &[[f32; 4]] {
        &self.segments
    }

    pub fn hit(&self, point: [f32; 2]) -> Option<usize> {
        self.segments.iter().position(|rect| {
            point[0] >= rect[0]
                && point[0] < rect[0] + rect[2]
                && point[1] >= rect[1]
                && point[1] < rect[1] + rect[3]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_track_lifecycle_and_reject_stale_validation() {
        let mut field = FieldState::new("old".to_owned());
        assert!(field.set_value("new".to_owned()));
        field.touch();
        let stale = field.begin_validation();
        let current = field.begin_validation();
        assert!(!field.apply_validation(stale, ["stale".into()]));
        assert!(field.apply_validation(current, [" Required ".into(), "Required".into()]));
        assert_eq!(field.errors(), &["Required"]);
        assert!(field.dirty() && field.touched());
        field.reset();
        assert_eq!(field.value(), "old");
    }

    #[test]
    fn form_aggregates_errors_and_versions_submission() {
        let mut name = FieldState::new(String::new());
        name.touch();
        name.set_errors(["Name is required".into()]);
        let mut form = FormState::default();
        form.sync_field("name", &name);
        assert!(!form.valid());
        assert_eq!(
            form.error_summary(true),
            vec![("name", "Name is required".into())]
        );
        assert_eq!(form.begin_submit(), None);
        name.set_errors([]);
        form.sync_field("name", &name);
        let token = form.begin_submit().unwrap();
        assert!(form.finish_submit(token, Ok(())));
        assert_eq!(form.submit_state(), SubmitState::Succeeded);
    }

    #[test]
    fn slider_snaps_and_supports_keyboard_steps() {
        let mut slider = SliderState::new(4.9, 0.0, 10.0, 2.0);
        assert_eq!(slider.value(), 4.0);
        assert!(slider.move_value(Direction::Right));
        assert_eq!(slider.value(), 6.0);
        slider.set_ratio(1.0);
        assert_eq!(slider.value(), 10.0);
    }

    #[test]
    fn number_input_reports_parse_errors_and_clamps_commits() {
        let mut number = NumberInputState::new(5, Some(0), Some(10), 2);
        number.field_mut().select_all();
        number.field_mut().insert("99");
        assert!(number.commit());
        assert_eq!(number.value(), Some(10));
        number.field_mut().select_all();
        number.field_mut().insert("nope");
        assert!(!number.commit());
        assert!(number.invalid());
        assert!(number.step_by(-1));
        assert_eq!(number.value(), Some(8));
    }

    #[test]
    fn segmented_control_skips_disabled_and_wraps() {
        let mut state = SegmentedState::new(
            [
                Segment {
                    id: 1,
                    enabled: true,
                },
                Segment {
                    id: 2,
                    enabled: false,
                },
                Segment {
                    id: 3,
                    enabled: true,
                },
            ],
            Some(1),
        );
        assert_eq!(state.move_selection(Direction::Right), Some(3));
        assert_eq!(state.move_selection(Direction::Right), Some(1));
        assert!(!state.select(&2));
    }

    #[test]
    fn segmented_layout_divides_bounds_and_hits_each_segment() {
        let layout = SegmentedLayout::new([10.0, 20.0, 120.0, 24.0], 2);
        assert_eq!(
            layout.segments(),
            &[[10.0, 20.0, 60.0, 24.0], [70.0, 20.0, 60.0, 24.0]]
        );
        assert_eq!(layout.hit([20.0, 30.0]), Some(0));
        assert_eq!(layout.hit([100.0, 30.0]), Some(1));
        assert_eq!(layout.hit([140.0, 30.0]), None);
    }
}
