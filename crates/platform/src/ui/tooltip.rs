//! The channel of tips: the pointer rests on a thing, and a tip appears.
//!
//! The delay and the intent come from the component library
//! ([`mobius_ui::hover_overlay`]); the place of the bubble comes from
//! [`mobius_ui::tooltip`]. This module joins the two to the window: it
//! says what is under the pointer, when the tip is due, and how the
//! bubble is drawn.
//!
//! VS Code shows the same thing with the same rules: the hover of the
//! workbench waits `workbench.hover.delay` milliseconds before it appears
//! (`vscode-main/src/vs/workbench/browser/workbench.contribution.ts:782`),
//! which is five hundred on Windows and Linux, and the delay of the
//! component library is the same five hundred
//! (`crates/ui-kit/src/hover_overlay.rs:25`).

use std::time::Instant;

use mobius_render::{FrameScene, Point, Rect, Renderer, TextFamily};
use mobius_ui::{
    hover_overlay::{HoverOverlayConfig, HoverOverlayState},
    tooltip::{TooltipLayout, TooltipPlacement},
};

use crate::theme::Palette;
use crate::ui_painter::{PaintLayer, UiPainter};

/// The size of the letters of a tip.
const FONT_SIZE: f32 = 12.0;
/// The height of one line of a tip.
const LINE_HEIGHT: f32 = 17.0;
/// The room between the letters of a tip and its edge.
const PADDING_X: f32 = 8.0;
const PADDING_Y: f32 = 6.0;
/// The widest a tip is.
///
/// A tip that is wider than this is broken into lines: a tip that runs
/// off the edge of the window says nothing.
const MAX_WIDTH: f32 = 320.0;
/// The room between the thing and the tip.
const GAP: f32 = 8.0;
/// The room between the tip and the edge of the window.
const MARGIN: f32 = 8.0;
/// The roundness of the corners of the tip.
const RADIUS: f32 = 3.0;

/// A thing that can say what it is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HoverTarget {
    /// Where the thing is drawn.
    pub bounds: Rect,
    /// What the tip says.
    ///
    /// A line that is written on its own is a line of its own on the tip.
    pub text: String,
    /// The side of the thing the tip goes to.
    pub placement: TooltipPlacement,
}

/// The channel of tips.
///
/// It remembers the thing the pointer is on, waits for the delay that the
/// component library asks for, and says when the tip is due.
#[derive(Clone, Debug)]
pub(crate) struct TooltipChannel {
    /// The moment the channel was made: the delays are counted from it.
    started: Instant,
    /// The delay and the intent, from the component library.
    config: HoverOverlayConfig,
    hover: HoverOverlayState,
    /// The thing the pointer is on, whether the tip is on screen or not.
    target: Option<HoverTarget>,
    /// The tip that is on screen.
    tip: Option<HoverTarget>,
    /// Where the pointer was the last time it was seen.
    last_point: Option<[f32; 2]>,
    /// Whether the tip waits for the pointer to move again.
    quiet: bool,
}

impl Default for TooltipChannel {
    fn default() -> Self {
        let config = HoverOverlayConfig::default();
        Self {
            started: Instant::now(),
            hover: HoverOverlayState::new(config),
            config,
            target: None,
            tip: None,
            last_point: None,
            quiet: false,
        }
    }
}

impl TooltipChannel {
    /// The tip that is on screen, if there is one.
    pub(crate) fn tip(&self) -> Option<&HoverTarget> {
        self.tip.as_ref()
    }

    /// Whether a tip is waiting to be shown.
    ///
    /// The window has to keep waking up while this is true: the tip is
    /// shown by a timer, and a window that sleeps does not see the timer
    /// go off.
    pub(crate) fn is_waiting(&self) -> bool {
        self.hover.deadline().is_some()
    }

    /// How long is left before the tip is due, in milliseconds.
    ///
    /// The window waits this long and no longer: a tip that appears a
    /// whole tick late is a tip that feels slow.
    pub(crate) fn time_left(&self) -> Option<u64> {
        let deadline = self.hover.deadline()?;
        let left = (deadline - self.now()) * 1000.0;
        Some(left.ceil().max(0.0) as u64)
    }

    /// Puts the tip away, and keeps it away until the pointer moves.
    ///
    /// The tip of a thing is not wanted when the thing under the pointer
    /// is covered by something else, or when the person has started to
    /// type. It comes back when the pointer moves, the way it comes back
    /// in VS Code: the hover of the workbench is bound to the mouse
    /// moving over the thing
    /// (`vscode-main/src/vs/platform/hover/browser/hoverService.ts:679-684`).
    pub(crate) fn close(&mut self) {
        self.hover.set_anchor(None);
        self.target = None;
        self.tip = None;
        self.quiet = true;
    }

    /// Works out what the pointer is on, and whether the tip is due.
    ///
    /// `pointer` is where the pointer is, in logical pixels, and `targets`
    /// are the things that can say what they are. The tip on screen changes
    /// when the answer does.
    pub(crate) fn update(&mut self, pointer: Option<Point>, targets: &[HoverTarget]) -> bool {
        let now = self.now();
        self.update_at(pointer, targets, now)
    }

    /// The same, with the time given.
    ///
    /// The time is counted from the moment the channel was made. The
    /// tests use this one: a test that waits for a real second is a test
    /// that is slow for everybody.
    pub(crate) fn update_at(
        &mut self,
        pointer: Option<Point>,
        targets: &[HoverTarget],
        now: f32,
    ) -> bool {
        // The thing that is drawn last is the one on top: the tip of the
        // thing under the pointer is the tip of the last one that is
        // under it.
        let found = pointer.and_then(|point| {
            targets
                .iter()
                .rev()
                .find(|target| target.bounds.contains(point))
                .cloned()
        });
        // Another thing under the pointer is another tip: the delay starts
        // again, the way VS Code starts it again. The same thing with
        // other words on it is the same tip: the delay is not started
        // again, or the number on the icon would make the tip flicker.
        let same_place = found.as_ref().map(|target| target.bounds)
            == self.target.as_ref().map(|target| target.bounds);
        if !same_place {
            self.hover.set_anchor(None);
        }
        self.target = found;
        self.hover
            .set_anchor(self.target.as_ref().map(|target| bounds_of(target.bounds)));
        match pointer {
            Some(point) => {
                let here = [point.x, point.y];
                // The tip that was put away comes back when the pointer
                // moves. A tip that comes back by itself, while the person
                // is typing, is a tip in the way of what they are doing.
                if self
                    .last_point
                    .is_none_or(|last| distance(last, here) > self.config.intent_tolerance)
                {
                    self.quiet = false;
                }
                self.last_point = Some(here);
                if !self.quiet {
                    self.hover.pointer_move(here, now);
                }
            }
            None => {
                // The pointer is not on the window: there is nothing to
                // remember about where it was.
                self.last_point = None;
            }
        }
        self.hover.advance(now);
        let tip = if self.hover.is_open() {
            self.target.clone()
        } else {
            None
        };
        let changed = tip != self.tip;
        self.tip = tip;
        changed
    }

    /// The time, counted from the moment the channel was made.
    fn now(&self) -> f32 {
        self.started.elapsed().as_secs_f32()
    }
}

/// Draws the tip over the window.
///
/// The tip is drawn over the text of the window: it floats over the
/// document, the way it floats over the document in VS Code.
pub(crate) fn draw(
    scene: &mut FrameScene,
    viewport: Rect,
    tip: &HoverTarget,
    renderer: &mut Renderer,
    theme: &Palette,
) {
    let mut measure = |text: &str| {
        renderer
            .measure_text(text, FONT_SIZE, TextFamily::SansSerif)
            .width
    };
    let lines = the_lines_of(&tip.text, MAX_WIDTH - PADDING_X * 2.0, &mut measure);
    let text_width = lines
        .iter()
        .map(|line| measure(line))
        .fold(0.0f32, f32::max);
    let width = text_width + PADDING_X * 2.0;
    let height = lines.len() as f32 * LINE_HEIGHT + PADDING_Y * 2.0;

    // The place of the bubble is worked out by the component library: it
    // tries the side that is asked for, and the other side when there is
    // no room.
    let layout = TooltipLayout::new(
        bounds_of(tip.bounds),
        [width, height],
        bounds_of(viewport),
        tip.placement,
        GAP,
        MARGIN,
    );
    let placed = layout.bounds();
    let bubble = Rect::new(placed[0], placed[1], placed[2], placed[3]);

    let mut painter = UiPainter::new(scene, viewport, PaintLayer::Overlay);
    // The edge of the bubble is a rounded rectangle of its own, and the
    // ground of it is drawn over it: a bubble without an edge is hard to
    // tell from the text under it.
    painter.fill_rounded(bubble, theme.window.widget_border, RADIUS);
    painter.fill_rounded(
        Rect::new(
            bubble.origin.x + 1.0,
            bubble.origin.y + 1.0,
            (bubble.size.width - 2.0).max(0.0),
            (bubble.size.height - 2.0).max(0.0),
        ),
        theme.window.widget_background,
        (RADIUS - 1.0).max(0.0),
    );
    for (index, line) in lines.iter().enumerate() {
        painter.text(
            line.clone(),
            Rect::new(
                bubble.origin.x + PADDING_X,
                bubble.origin.y + PADDING_Y + index as f32 * LINE_HEIGHT,
                text_width,
                LINE_HEIGHT,
            ),
            theme.window.foreground,
            FONT_SIZE,
            LINE_HEIGHT,
            TextFamily::SansSerif,
        );
    }
}

/// A rectangle as the four numbers the component library takes.
fn bounds_of(rect: Rect) -> [f32; 4] {
    [
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    ]
}

/// How far apart two places are.
fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Splits the text of a tip into the lines that fit the width.
///
/// A line that is written on its own is a line of its own on the tip. A
/// line that is too wide is broken at the last space in it: a word is
/// not cut in half when it can be, and a word that is longer than the
/// whole tip is cut where it has to be.
fn the_lines_of(text: &str, width: f32, measure: &mut impl FnMut(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        if measure(paragraph) <= width {
            lines.push(paragraph.to_owned());
            continue;
        }
        let chars: Vec<char> = paragraph.chars().collect();
        let mut start = 0usize;
        let mut index = 0usize;
        let mut space = None;
        while index < chars.len() {
            // The space is remembered before the line is measured: a line
            // that ends in a space is broken at that space, and the space
            // is not a part of the line that is written.
            if chars[index] == ' ' {
                space = Some(index);
            }
            let piece: String = chars[start..=index].iter().collect();
            if index > start && measure(&piece) > width {
                let (cut, next) = match space {
                    Some(space) if space > start => (space, space + 1),
                    _ => (index, index),
                };
                lines.push(chars[start..cut].iter().collect());
                start = next;
                space = None;
                index = start;
                continue;
            }
            index += 1;
        }
        lines.push(chars[start..].iter().collect());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use mobius_ui::tooltip::TooltipPlacement;

    /// A measurer that says every letter is a tenth of a unit wide.
    fn width_of(text: &str) -> f32 {
        text.chars().count() as f32 * 0.1
    }

    fn target(bounds: Rect, text: &str) -> HoverTarget {
        HoverTarget {
            bounds,
            text: text.to_owned(),
            placement: TooltipPlacement::Right,
        }
    }

    #[test]
    fn the_tip_waits_for_the_delay_before_it_is_shown() {
        let mut channel = TooltipChannel::default();
        let targets = [target(Rect::new(0.0, 0.0, 40.0, 40.0), "资源管理器")];
        let point = Point { x: 10.0, y: 10.0 };
        // The pointer is on the thing: the tip is not shown yet.
        channel.update_at(Some(point), &targets, 0.0);
        assert!(channel.tip().is_none());
        assert!(channel.is_waiting());
        // The delay has not passed.
        channel.update_at(Some(point), &targets, 0.4);
        assert!(channel.tip().is_none());
        // The delay has passed: the tip is on screen.
        channel.update_at(Some(point), &targets, 0.5);
        assert_eq!(
            channel.tip().map(|tip| tip.text.as_str()),
            Some("资源管理器")
        );
    }

    #[test]
    fn the_tip_goes_away_when_the_pointer_leaves_the_thing() {
        let mut channel = TooltipChannel::default();
        let targets = [target(Rect::new(0.0, 0.0, 40.0, 40.0), "资源管理器")];
        let inside = Point { x: 10.0, y: 10.0 };
        let outside = Point { x: 200.0, y: 200.0 };
        channel.update_at(Some(inside), &targets, 0.0);
        channel.update_at(Some(inside), &targets, 0.5);
        assert!(channel.tip().is_some());
        channel.update_at(Some(outside), &targets, 0.6);
        assert!(channel.tip().is_none());
        assert!(!channel.is_waiting());
    }

    #[test]
    fn another_thing_under_the_pointer_starts_the_delay_again() {
        let mut channel = TooltipChannel::default();
        let targets = [
            target(Rect::new(0.0, 0.0, 40.0, 40.0), "资源管理器"),
            target(Rect::new(0.0, 48.0, 40.0, 40.0), "搜索"),
        ];
        let first = Point { x: 10.0, y: 10.0 };
        let second = Point { x: 10.0, y: 58.0 };
        channel.update_at(Some(first), &targets, 0.0);
        // The delay of the first thing is nearly over.
        channel.update_at(Some(first), &targets, 0.45);
        // The pointer moves to the second one: the delay starts again.
        channel.update_at(Some(second), &targets, 0.5);
        assert!(channel.tip().is_none());
        channel.update_at(Some(second), &targets, 0.99);
        assert!(channel.tip().is_none());
        channel.update_at(Some(second), &targets, 1.0);
        assert_eq!(channel.tip().map(|tip| tip.text.as_str()), Some("搜索"));
    }

    #[test]
    fn the_thing_that_is_drawn_last_is_the_one_on_top() {
        let mut channel = TooltipChannel::default();
        let targets = [
            target(Rect::new(0.0, 0.0, 40.0, 40.0), "下面那个"),
            target(Rect::new(0.0, 0.0, 40.0, 40.0), "上面那个"),
        ];
        let point = Point { x: 10.0, y: 10.0 };
        channel.update_at(Some(point), &targets, 0.0);
        channel.update_at(Some(point), &targets, 0.5);
        assert_eq!(channel.tip().map(|tip| tip.text.as_str()), Some("上面那个"));
    }

    #[test]
    fn the_words_of_a_tip_may_change_without_the_delay_starting_again() {
        let mut channel = TooltipChannel::default();
        let point = Point { x: 10.0, y: 10.0 };
        let mut targets = [target(Rect::new(0.0, 0.0, 40.0, 40.0), "源代码管理")];
        channel.update_at(Some(point), &targets, 0.0);
        // The number of the changes changes: the tip says another number,
        // but the delay is not started again.
        targets[0].text = "源代码管理 - 3 个待提交的更改".to_owned();
        channel.update_at(Some(point), &targets, 0.3);
        channel.update_at(Some(point), &targets, 0.5);
        assert_eq!(
            channel.tip().map(|tip| tip.text.as_str()),
            Some("源代码管理 - 3 个待提交的更改")
        );
    }

    #[test]
    fn a_tip_that_is_put_away_does_not_come_back_by_itself() {
        let mut channel = TooltipChannel::default();
        let targets = [target(Rect::new(0.0, 0.0, 40.0, 40.0), "资源管理器")];
        let point = Point { x: 10.0, y: 10.0 };
        channel.update_at(Some(point), &targets, 0.0);
        channel.close();
        assert!(channel.tip().is_none());
        assert!(!channel.is_waiting());
        channel.update_at(Some(point), &targets, 1.0);
        assert!(channel.tip().is_none());
    }

    #[test]
    fn a_tip_that_was_put_away_comes_back_when_the_pointer_moves() {
        let mut channel = TooltipChannel::default();
        let targets = [target(Rect::new(0.0, 0.0, 40.0, 40.0), "资源管理器")];
        let point = Point { x: 10.0, y: 10.0 };
        let moved = Point { x: 30.0, y: 10.0 };
        channel.update_at(Some(point), &targets, 0.0);
        channel.update_at(Some(point), &targets, 0.5);
        assert!(channel.tip().is_some());
        // A key was pressed: the tip goes away.
        channel.close();
        assert!(channel.tip().is_none());
        // The pointer did not move: the tip does not come back by itself.
        channel.update_at(Some(point), &targets, 1.0);
        assert!(channel.tip().is_none());
        // The pointer moved: the tip is asked for again.
        channel.update_at(Some(moved), &targets, 1.1);
        channel.update_at(Some(moved), &targets, 1.6);
        assert!(channel.tip().is_some());
    }

    #[test]
    fn a_line_that_is_too_wide_is_broken_at_the_last_space() {
        let lines = the_lines_of("one two three four", 0.75, &mut width_of);
        assert_eq!(lines, vec!["one two", "three", "four"]);
    }

    #[test]
    fn a_word_that_is_longer_than_the_tip_is_broken_in_the_middle() {
        let lines = the_lines_of("abcdefgh", 0.35, &mut width_of);
        assert_eq!(lines, vec!["abc", "def", "gh"]);
    }

    #[test]
    fn a_line_that_is_written_on_its_own_is_a_line_of_its_own() {
        let lines = the_lines_of("first\n\nthird", 10.0, &mut width_of);
        assert_eq!(lines, vec!["first", "", "third"]);
    }
}
