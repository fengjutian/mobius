//! Hover-driven tooltip/popover state with intent, delays, and safe transit geometry.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HoverOverlayPhase {
    #[default]
    Closed,
    PendingOpen,
    Open,
    PendingClose,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoverOverlayConfig {
    pub show_delay: f32,
    pub hide_delay: f32,
    /// Movement beyond this distance restarts the show delay.
    pub intent_tolerance: f32,
    pub follow_pointer: bool,
    pub pointer_offset: [f32; 2],
}

impl Default for HoverOverlayConfig {
    fn default() -> Self {
        Self {
            show_delay: 0.5,
            hide_delay: 0.15,
            intent_tolerance: 4.0,
            follow_pointer: false,
            pointer_offset: [12.0, 18.0],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HoverOverlayAction {
    Open { origin: [f32; 2] },
    Close,
    Reposition { origin: [f32; 2] },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoverOverlayState {
    config: HoverOverlayConfig,
    phase: HoverOverlayPhase,
    anchor: Option<[f32; 4]>,
    overlay: Option<[f32; 4]>,
    pointer: Option<[f32; 2]>,
    intent_origin: Option<[f32; 2]>,
    deadline: Option<f32>,
    safe_transit: bool,
}

impl HoverOverlayState {
    pub fn new(config: HoverOverlayConfig) -> Self {
        validate_config(config);
        Self {
            config,
            phase: HoverOverlayPhase::Closed,
            anchor: None,
            overlay: None,
            pointer: None,
            intent_origin: None,
            deadline: None,
            safe_transit: false,
        }
    }

    pub const fn phase(self) -> HoverOverlayPhase {
        self.phase
    }
    pub const fn is_open(self) -> bool {
        matches!(
            self.phase,
            HoverOverlayPhase::Open | HoverOverlayPhase::PendingClose
        )
    }

    /// Removing the anchor closes immediately and invalidates pending work.
    pub fn set_anchor(&mut self, bounds: Option<[f32; 4]>) -> Option<HoverOverlayAction> {
        if let Some(bounds) = bounds {
            validate_bounds(bounds);
        }
        self.anchor = bounds;
        if bounds.is_none() {
            let was_present = self.phase != HoverOverlayPhase::Closed;
            self.phase = HoverOverlayPhase::Closed;
            self.deadline = None;
            self.intent_origin = None;
            self.safe_transit = false;
            return was_present.then_some(HoverOverlayAction::Close);
        }
        None
    }

    pub fn set_overlay_bounds(&mut self, bounds: Option<[f32; 4]>) {
        if let Some(bounds) = bounds {
            validate_bounds(bounds);
        }
        self.overlay = bounds;
    }

    pub fn set_safe_transit(&mut self, safe: bool, now: f32) {
        validate_time(now);
        self.safe_transit = safe;
        if safe && self.phase == HoverOverlayPhase::PendingClose {
            self.phase = HoverOverlayPhase::Open;
            self.deadline = None;
        } else if !safe && self.phase == HoverOverlayPhase::Open && !self.pointer_inside() {
            self.phase = HoverOverlayPhase::PendingClose;
            self.deadline = Some(now + self.config.hide_delay);
        }
    }

    /// Updates hover intent. Moving farther than `intent_tolerance` while
    /// pending restarts the opening deadline.
    pub fn pointer_move(&mut self, point: [f32; 2], now: f32) -> Option<HoverOverlayAction> {
        assert!(point.into_iter().all(f32::is_finite));
        validate_time(now);
        self.pointer = Some(point);
        let inside = self.pointer_inside();
        if inside {
            self.safe_transit = false;
            match self.phase {
                HoverOverlayPhase::Closed => {
                    self.phase = HoverOverlayPhase::PendingOpen;
                    self.intent_origin = Some(point);
                    self.deadline = Some(now + self.config.show_delay);
                }
                HoverOverlayPhase::PendingOpen => {
                    if self.intent_origin.is_some_and(|origin| {
                        distance(origin, point) > self.config.intent_tolerance
                    }) {
                        self.intent_origin = Some(point);
                        self.deadline = Some(now + self.config.show_delay);
                    }
                }
                HoverOverlayPhase::PendingClose => {
                    self.phase = HoverOverlayPhase::Open;
                    self.deadline = None;
                }
                HoverOverlayPhase::Open if self.config.follow_pointer => {
                    return Some(HoverOverlayAction::Reposition {
                        origin: self.desired_origin(),
                    });
                }
                HoverOverlayPhase::Open => {}
            }
        } else {
            match self.phase {
                HoverOverlayPhase::PendingOpen => {
                    self.phase = HoverOverlayPhase::Closed;
                    self.deadline = None;
                    self.intent_origin = None;
                }
                HoverOverlayPhase::Open if !self.safe_transit => {
                    self.phase = HoverOverlayPhase::PendingClose;
                    self.deadline = Some(now + self.config.hide_delay);
                }
                HoverOverlayPhase::Closed
                | HoverOverlayPhase::Open
                | HoverOverlayPhase::PendingClose => {}
            }
        }
        None
    }

    /// Advances pending transitions. The caller decides when to request the
    /// next frame or timer wakeup from `deadline()`.
    pub fn advance(&mut self, now: f32) -> Option<HoverOverlayAction> {
        validate_time(now);
        if self.deadline.is_none_or(|deadline| now < deadline) {
            return None;
        }
        self.deadline = None;
        match self.phase {
            HoverOverlayPhase::PendingOpen if self.anchor.is_some() && self.pointer_inside() => {
                self.phase = HoverOverlayPhase::Open;
                Some(HoverOverlayAction::Open {
                    origin: self.desired_origin(),
                })
            }
            HoverOverlayPhase::PendingClose if !self.pointer_inside() && !self.safe_transit => {
                self.phase = HoverOverlayPhase::Closed;
                self.intent_origin = None;
                Some(HoverOverlayAction::Close)
            }
            HoverOverlayPhase::PendingOpen => {
                self.phase = HoverOverlayPhase::Closed;
                None
            }
            HoverOverlayPhase::PendingClose => {
                self.phase = HoverOverlayPhase::Open;
                None
            }
            HoverOverlayPhase::Closed | HoverOverlayPhase::Open => None,
        }
    }

    pub const fn deadline(self) -> Option<f32> {
        self.deadline
    }

    pub fn desired_origin(self) -> [f32; 2] {
        if self.config.follow_pointer
            && let Some(pointer) = self.pointer
        {
            return [
                pointer[0] + self.config.pointer_offset[0],
                pointer[1] + self.config.pointer_offset[1],
            ];
        }
        self.anchor
            .map_or([0.0, 0.0], |anchor| [anchor[0], anchor[1] + anchor[3]])
    }

    fn pointer_inside(self) -> bool {
        let Some(pointer) = self.pointer else {
            return false;
        };
        self.anchor.is_some_and(|bounds| contains(bounds, pointer))
            || self.overlay.is_some_and(|bounds| contains(bounds, pointer))
    }
}

/// Whether a point lies in the triangle from `origin` to the submenu's nearest
/// vertical edge. Menus can delay closing while the pointer crosses this area.
pub fn in_submenu_safe_triangle(origin: [f32; 2], point: [f32; 2], submenu: [f32; 4]) -> bool {
    assert!(
        origin
            .into_iter()
            .chain(point)
            .chain(submenu)
            .all(f32::is_finite)
    );
    validate_bounds(submenu);
    let edge_x = if submenu[0] >= origin[0] {
        submenu[0]
    } else {
        submenu[0] + submenu[2]
    };
    point_in_triangle(
        point,
        origin,
        [edge_x, submenu[1]],
        [edge_x, submenu[1] + submenu[3]],
    )
}

fn point_in_triangle(point: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    fn sign(p1: [f32; 2], p2: [f32; 2], p3: [f32; 2]) -> f32 {
        (p1[0] - p3[0]) * (p2[1] - p3[1]) - (p2[0] - p3[0]) * (p1[1] - p3[1])
    }
    let d1 = sign(point, a, b);
    let d2 = sign(point, b, c);
    let d3 = sign(point, c, a);
    let has_negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_negative && has_positive)
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn contains([x, y, width, height]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    px >= x && px < x + width && py >= y && py < y + height
}

fn validate_bounds(bounds: [f32; 4]) {
    assert!(bounds.into_iter().all(f32::is_finite));
    assert!(bounds[2] >= 0.0 && bounds[3] >= 0.0);
}

fn validate_config(config: HoverOverlayConfig) {
    assert!(
        [
            config.show_delay,
            config.hide_delay,
            config.intent_tolerance
        ]
        .into_iter()
        .all(|value| value.is_finite() && value >= 0.0)
    );
    assert!(config.pointer_offset.into_iter().all(f32::is_finite));
}

fn validate_time(time: f32) {
    assert!(time.is_finite() && time >= 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> HoverOverlayState {
        let mut state = HoverOverlayState::new(HoverOverlayConfig::default());
        state.set_anchor(Some([10.0, 20.0, 100.0, 30.0]));
        state
    }

    #[test]
    fn hover_intent_restarts_delay_after_significant_movement() {
        let mut state = state();
        state.pointer_move([20.0, 30.0], 0.0);
        assert_eq!(state.deadline(), Some(0.5));
        state.pointer_move([40.0, 30.0], 0.4);
        assert_eq!(state.deadline(), Some(0.9));
        assert_eq!(state.advance(0.5), None);
        assert_eq!(
            state.advance(0.9),
            Some(HoverOverlayAction::Open {
                origin: [10.0, 50.0]
            })
        );
    }

    #[test]
    fn moving_between_anchor_and_overlay_cancels_delayed_close() {
        let mut state = state();
        state.pointer_move([20.0, 30.0], 0.0);
        state.advance(0.5);
        state.set_overlay_bounds(Some([10.0, 60.0, 150.0, 80.0]));
        state.pointer_move([30.0, 55.0], 0.6);
        assert_eq!(state.phase(), HoverOverlayPhase::PendingClose);
        state.set_safe_transit(true, 0.65);
        assert_eq!(state.phase(), HoverOverlayPhase::Open);
        state.pointer_move([30.0, 70.0], 0.7);
        assert_eq!(state.advance(1.0), None);
        assert!(state.is_open());
    }

    #[test]
    fn leaving_both_regions_closes_after_delay() {
        let mut state = state();
        state.pointer_move([20.0, 30.0], 0.0);
        state.advance(0.5);
        state.pointer_move([300.0, 300.0], 0.6);
        assert_eq!(state.advance(0.74), None);
        assert_eq!(state.advance(0.75), Some(HoverOverlayAction::Close));
        assert_eq!(state.phase(), HoverOverlayPhase::Closed);
    }

    #[test]
    fn following_pointer_emits_reposition_and_anchor_removal_closes() {
        let mut state = HoverOverlayState::new(HoverOverlayConfig {
            follow_pointer: true,
            show_delay: 0.0,
            ..Default::default()
        });
        state.set_anchor(Some([0.0, 0.0, 100.0, 100.0]));
        state.pointer_move([10.0, 10.0], 0.0);
        assert_eq!(
            state.advance(0.0),
            Some(HoverOverlayAction::Open {
                origin: [22.0, 28.0]
            })
        );
        assert_eq!(
            state.pointer_move([20.0, 30.0], 0.1),
            Some(HoverOverlayAction::Reposition {
                origin: [32.0, 48.0]
            })
        );
        assert_eq!(state.set_anchor(None), Some(HoverOverlayAction::Close));
    }

    #[test]
    fn submenu_triangle_covers_motion_toward_nearest_edge() {
        let submenu = [100.0, 20.0, 120.0, 100.0];
        assert!(in_submenu_safe_triangle(
            [50.0, 60.0],
            [80.0, 65.0],
            submenu
        ));
        assert!(!in_submenu_safe_triangle(
            [50.0, 60.0],
            [60.0, 130.0],
            submenu
        ));
    }
}
