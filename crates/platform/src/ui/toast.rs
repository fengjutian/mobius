//! The messages that float over the window, and the list of every message.
//!
//! A **toast** is a message that stands in the corner of the window for a
//! while: the editor says something, and the person does not have to be
//! looking at the status bar to see it. The **notification center** is the
//! list of every message the editor has said, so that a message that was
//! missed is not lost.
//!
//! The times and the numbers are the ones of VS Code
//! (`vs/workbench/browser/parts/notifications/notificationsToasts.ts`): three
//! messages on the screen at once, and a message that is worth more stays
//! longer — ten seconds for a word of advice, fifteen for a mistake.

use std::time::{Duration, Instant};

use mobius_render::{Color, FrameScene, Point, Rect, TextFamily, TextStyle};
use mobius_ui::{
    TextMeasurer,
    button::{ButtonAlignment, ButtonLayout},
    notification::{
        Notification, NotificationAction, NotificationOptions, NotificationSeverity,
        NotificationState,
    },
    toast_stack::{ToastCorner, ToastStackLayout},
};

use crate::theme::Palette;

/// How many messages are on the screen at once.
///
/// The same number VS Code shows: a corner of the window that is full of
/// messages is a corner that cannot be read.
pub const MAX_ON_SCREEN: usize = 3;

/// How many messages the list keeps.
///
/// The list is a history, not a diary: a person who wants to know what the
/// editor said an hour ago does not need a hundred messages, and a program
/// that keeps every message forever is a program that eats memory.
const MAX_HISTORY: usize = 100;

/// The width of a message.
const WIDTH: f32 = 420.0;
/// The height of one line of the text of a message.
const LINE: f32 = 18.0;
/// The space inside a message.
const PADDING: f32 = 12.0;
/// The space between two messages.
const GAP: f32 = 8.0;
/// The height of a button of a message.
const BUTTON: f32 = 24.0;
/// The size of the icon of a message.
const ICON: f32 = 16.0;
/// The size of the text of a message.
const FONT: f32 = 13.0;

/// The width of the list of the messages.
const CENTER_WIDTH: f32 = 420.0;
/// The height of the title of the list.
const CENTER_HEADER: f32 = 32.0;
/// The height of one message in the list.
const CENTER_ROW: f32 = 40.0;
/// How many messages the list shows at once.
const CENTER_VISIBLE: usize = 6;

/// How long a message that is said twice in a row is said once.
///
/// How loud a message is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// Something the editor wants to say.
    Info,
    /// Something that may become a mistake.
    Warning,
    /// Something that went wrong.
    Error,
}

impl Severity {
    /// The name of the glyph of that kind of message in the icon font.
    pub fn icon(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }

    /// How long the message stays on the screen.
    ///
    /// The same times VS Code uses: the worse the message is, the longer it
    /// stays, so that a person who was looking away has the time to read it.
    pub fn lifetime(self) -> Duration {
        match self {
            Severity::Info => Duration::from_secs(10),
            Severity::Warning => Duration::from_secs(12),
            Severity::Error => Duration::from_secs(15),
        }
    }

    /// The color of that kind of message.
    pub fn color(self, theme: &Palette) -> Color {
        match self {
            Severity::Info => theme.window.info_foreground,
            Severity::Warning => theme.window.warning_foreground,
            Severity::Error => theme.window.error_foreground,
        }
    }
}

/// A button of a message.
///
/// The button does not do anything itself: it names a command, and the
/// command table of the editor runs it. A button of a message is therefore
/// the same kind of thing as a row of the panel of the commands or a key of
/// the keyboard: a way of asking the editor to do one thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastButton {
    /// The name of the button.
    pub title: String,
    /// The id of the command that runs when the button is pressed.
    pub command: String,
}

impl ToastButton {
    /// A button that runs a command.
    pub fn new(title: &str, command: &str) -> Self {
        Self {
            title: title.to_owned(),
            command: command.to_owned(),
        }
    }
}

/// One message of the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    /// What the editor says.
    pub text: String,
    /// How loud it is.
    pub severity: Severity,
    /// The buttons of the message.
    pub buttons: Vec<ToastButton>,
    /// When the message goes away on its own.
    ///
    /// `None` when it stays until it is closed by hand.
    pub until: Option<Instant>,
}

/// The messages of the editor: the ones on the screen and every one of them.
#[derive(Clone, Debug)]
pub struct Toasts {
    state: NotificationState<String>,
    started: Instant,
}

impl Default for Toasts {
    fn default() -> Self {
        Self {
            state: NotificationState::new(MAX_ON_SCREEN, MAX_HISTORY),
            started: Instant::now(),
        }
    }
}

impl Toasts {
    /// Says something.
    pub fn say(&mut self, text: &str, severity: Severity) {
        self.say_with_buttons(text, severity, Vec::new());
    }

    /// Says something, with buttons on it.
    pub fn say_with_buttons(&mut self, text: &str, severity: Severity, buttons: Vec<ToastButton>) {
        let until = Some(Instant::now() + severity.lifetime());
        self.say_until(text, severity, until, buttons);
    }

    /// Says something, and says when it goes away on its own.
    ///
    /// `None` means that the message stays until it is closed by hand.
    pub fn say_until(
        &mut self,
        text: &str,
        severity: Severity,
        until: Option<Instant>,
        buttons: Vec<ToastButton>,
    ) {
        let now = Instant::now();
        let duration = until.map(|until| until.saturating_duration_since(now).as_secs_f32());
        self.state.push(
            text,
            NotificationOptions {
                severity: severity.into(),
                duration,
                progress: None,
                actions: buttons
                    .into_iter()
                    .map(|button| NotificationAction {
                        id: button.command,
                        label: button.title,
                    })
                    .collect(),
            },
            self.time(now),
        );
    }

    /// The messages that are on the screen.
    pub fn the_visible(&self) -> Vec<Toast> {
        self.state
            .visible_ids()
            .iter()
            .rev()
            .filter_map(|id| self.state.notification(*id))
            .map(|notification| self.toast(notification))
            .collect()
    }

    /// Every message, the newest first.
    pub fn the_history(&self) -> Vec<Toast> {
        self.state
            .history()
            .iter()
            .map(|notification| self.toast(notification))
            .collect()
    }

    /// How many messages have not been read.
    pub fn the_unread(&self) -> usize {
        self.state.unread_count()
    }

    /// Takes away the messages whose time is up.
    ///
    /// It says whether anything went: the window has to be drawn again when
    /// something went, or a message that should have gone stays on the screen.
    pub fn expire(&mut self, now: Instant) -> bool {
        !self.state.advance(self.time(now)).is_empty()
    }

    /// Opens the list of the messages.
    pub fn open(&mut self) {
        self.state.open_center();
    }

    /// Closes the list of the messages.
    pub fn close(&mut self) {
        self.state.close_center();
    }

    /// Takes every message away.
    pub fn clear(&mut self) {
        self.state.clear_history();
    }

    /// Takes one message off the screen.
    ///
    /// The message stays in the list: the list is the history of what the
    /// editor said, and a message that was closed is still a message.
    pub fn dismiss(&mut self, index: usize) {
        let ids: Vec<_> = self.state.visible_ids().iter().rev().copied().collect();
        if let Some(id) = ids.get(index) {
            self.state.close(*id);
        }
    }

    /// Takes one message out of the list.
    pub fn forget(&mut self, index: usize) {
        if let Some(id) = self
            .state
            .history()
            .get(index)
            .map(|notification| notification.id)
        {
            self.state.remove(id);
        }
    }

    /// Picks the message after this one.
    ///
    /// Only the messages that the list shows are walked through: a message
    /// that is not on the screen is not a message the keyboard can be on.
    pub fn pick_next(&mut self) {
        let count = self.state.history().len().min(CENTER_VISIBLE);
        if count == 0 {
            return;
        }
        let picked = (self.picked() + 1) % count;
        self.state.select_center(picked);
    }

    /// Picks the message before this one.
    pub fn pick_previous(&mut self) {
        let count = self.state.history().len().min(CENTER_VISIBLE);
        if count == 0 {
            return;
        }
        let picked = if self.picked() == 0 {
            count - 1
        } else {
            self.picked() - 1
        };
        self.state.select_center(picked);
    }

    /// The message the keyboard is on in the list.
    pub fn the_picked(&self) -> Option<Toast> {
        self.state
            .history()
            .get(self.picked())
            .map(|notification| self.toast(notification))
    }

    pub fn center_open(&self) -> bool {
        self.state.center_open()
    }

    pub fn picked(&self) -> usize {
        self.state.center_selected().unwrap_or(0)
    }

    pub fn do_not_disturb(&self) -> bool {
        self.state.do_not_disturb()
    }

    pub fn toggle_do_not_disturb(&mut self) {
        self.state.set_do_not_disturb(!self.state.do_not_disturb());
    }

    fn time(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.started).as_secs_f32()
    }

    fn toast(&self, notification: &Notification<String>) -> Toast {
        Toast {
            text: notification.message.clone(),
            severity: notification.severity.into(),
            buttons: notification
                .actions
                .iter()
                .map(|action| ToastButton::new(&action.label, &action.id))
                .collect(),
            until: notification
                .deadline()
                .map(|deadline| self.started + Duration::from_secs_f32(deadline)),
        }
    }
}

impl From<Severity> for NotificationSeverity {
    fn from(value: Severity) -> Self {
        match value {
            Severity::Info => Self::Info,
            Severity::Warning => Self::Warning,
            Severity::Error => Self::Error,
        }
    }
}

impl From<NotificationSeverity> for Severity {
    fn from(value: NotificationSeverity) -> Self {
        match value {
            NotificationSeverity::Info | NotificationSeverity::Success => Self::Info,
            NotificationSeverity::Warning => Self::Warning,
            NotificationSeverity::Error => Self::Error,
        }
    }
}

/// One message on the screen, and the places of the things on it.
#[derive(Clone, Debug, PartialEq)]
pub struct ToastBox {
    /// The number of the message, as a place in the messages on the screen.
    pub index: usize,
    /// The place of the message.
    pub rect: Rect,
    /// How loud the message is.
    pub severity: Severity,
    /// The lines of the text of the message.
    pub lines: Vec<String>,
    /// The place of every button of the message, and its name.
    pub buttons: Vec<(Rect, String)>,
    /// The place of the cross that closes the message.
    pub close: Rect,
}

/// Where the things of the messages are on the screen.
///
/// The drawing and the clicking both go through here: a button that is drawn
/// in one place and clicked in another is a button that cannot be clicked.
pub fn the_boxes(area: Rect, toasts: &Toasts, measurer: &mut dyn TextMeasurer) -> Vec<ToastBox> {
    let visible = toasts.the_visible();
    if visible.is_empty() {
        return Vec::new();
    }
    let width = WIDTH.min((area.size.width - PADDING * 2.0).max(160.0));
    let text_width = (width - PADDING * 2.0 - ICON - 8.0).max(40.0);
    let prepared: Vec<_> = visible
        .iter()
        .enumerate()
        .rev()
        .map(|(index, toast)| {
            let lines = the_lines_of(&toast.text, text_width, measurer);
            let height = the_height_of(toast, lines.len());
            (index, toast, lines, height)
        })
        .collect();
    let sizes: Vec<_> = prepared
        .iter()
        .map(|(_, _, _, height)| [width, *height])
        .collect();
    let stack = ToastStackLayout::new(
        [
            area.origin.x,
            area.origin.y,
            area.size.width,
            area.size.height,
        ],
        &sizes,
        ToastCorner::BottomRight,
        PADDING,
        GAP,
        MAX_ON_SCREEN,
    );
    let mut boxes = Vec::new();
    // The newest message is the one at the bottom of the corner, the way VS
    // Code puts it: the message that is read last is the one that is read.
    for (position, (index, toast, lines, _)) in prepared.into_iter().enumerate() {
        let Some([x, y, width, height]) = stack.toast_bounds(position) else {
            break;
        };
        let rect = Rect::new(x, y, width, height);
        // The buttons are at the bottom of the message, one after the other.
        let mut buttons = Vec::new();
        if !toast.buttons.is_empty() {
            let mut x = rect.origin.x + PADDING;
            let y = rect.max_y() - PADDING - BUTTON;
            for button in &toast.buttons {
                let label = measurer.measure(&button.title, 12.0);
                let width =
                    ButtonLayout::ideal_size([label.width, BUTTON - 6.0], None, [8.0, 3.0], 0.0)[0];
                buttons.push((Rect::new(x, y, width, BUTTON), button.title.clone()));
                x += width + 8.0;
            }
        }
        let close = Rect::new(
            rect.max_x() - PADDING - ICON,
            rect.origin.y + PADDING,
            ICON,
            ICON,
        );
        boxes.push(ToastBox {
            index,
            rect,
            severity: toast.severity,
            lines,
            buttons,
            close,
        });
    }
    boxes.reverse();
    boxes
}

/// What a click on a message means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastHit {
    /// The button of that message.
    Button(usize, usize),
    /// The cross that closes that message.
    Close(usize),
}

/// The button of a message that was pressed.
pub fn hit_toast(boxes: &[ToastBox], point: Point) -> Option<ToastHit> {
    for box_ in boxes {
        for (number, (rect, _)) in box_.buttons.iter().enumerate() {
            if button_layout(*rect, [8.0, 3.0]).hit([point.x, point.y], [0.0, 0.0]) {
                return Some(ToastHit::Button(box_.index, number));
            }
        }
        if crate::button_ui::hit(box_.close, point) {
            return Some(ToastHit::Close(box_.index));
        }
    }
    None
}

/// Where the things of the list of the messages are.
#[derive(Clone, Debug, PartialEq)]
pub struct Center {
    /// The place of the list.
    pub rect: Rect,
    /// The place of the button that takes every message away.
    pub clear: Rect,
    /// The place of the button that keeps the messages off the screen.
    pub quiet: Rect,
    /// The place of every message in the list, and its number.
    pub rows: Vec<(Rect, usize)>,
}

/// Where the list of the messages is on the screen.
pub fn the_center(area: Rect, toasts: &Toasts) -> Center {
    let width = CENTER_WIDTH.min((area.size.width - PADDING * 2.0).max(160.0));
    let history = toasts.the_history();
    let count = history.len().min(CENTER_VISIBLE);
    let height = CENTER_HEADER + count as f32 * CENTER_ROW + PADDING;
    let rect = Rect::new(
        area.max_x() - PADDING - width,
        (area.max_y() - PADDING - height).max(area.origin.y),
        width,
        height,
    );
    let clear = Rect::new(rect.origin.x + PADDING, rect.origin.y + 6.0, 84.0, 20.0);
    let quiet = Rect::new(
        rect.origin.x + PADDING + 92.0,
        rect.origin.y + 6.0,
        104.0,
        20.0,
    );
    let mut rows = Vec::new();
    for (index, _) in history.iter().take(CENTER_VISIBLE).enumerate() {
        let y = rect.origin.y + CENTER_HEADER + index as f32 * CENTER_ROW;
        rows.push((
            Rect::new(
                rect.origin.x + PADDING,
                y,
                (width - PADDING * 2.0).max(20.0),
                CENTER_ROW,
            ),
            index,
        ));
    }
    Center {
        rect,
        clear,
        quiet,
        rows,
    }
}

/// What a click on the list of the messages means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CenterHit {
    /// Take every message away.
    Clear,
    /// Keep the messages off the screen, or let them come.
    Quiet,
    /// The message of that row.
    Row(usize),
}

/// The thing of the list of the messages that was pressed.
pub fn hit_center(center: &Center, point: Point) -> Option<CenterHit> {
    if button_layout(center.clear, [8.0, 2.0]).hit([point.x, point.y], [0.0, 0.0]) {
        return Some(CenterHit::Clear);
    }
    if button_layout(center.quiet, [8.0, 2.0]).hit([point.x, point.y], [0.0, 0.0]) {
        return Some(CenterHit::Quiet);
    }
    for (rect, index) in &center.rows {
        if rect.contains(point) {
            return Some(CenterHit::Row(*index));
        }
    }
    None
}

/// Draws the messages that are on the screen.
pub fn draw(
    scene: &mut FrameScene,
    viewport: Rect,
    area: Rect,
    toasts: &Toasts,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    // The list of the messages takes the corner: two things in the same corner
    // is one thing too many.
    if toasts.center_open() {
        return;
    }
    for box_ in the_boxes(area, toasts, measurer) {
        draw_one(scene, viewport, &box_, theme);
    }
}

/// Draws one message.
fn draw_one(scene: &mut FrameScene, viewport: Rect, box_: &ToastBox, theme: &Palette) {
    let color = box_.severity.color(theme);
    // The ground of the message. It is drawn over the text of the window: a
    // message that floats over the document covers the document.
    scene.push_overlay_quad(box_.rect, theme.window.widget_background, viewport);
    // The line around it: a message that floats without a border is hard to
    // tell from the text under it.
    for edge in [
        Rect::new(
            box_.rect.origin.x,
            box_.rect.origin.y,
            box_.rect.size.width,
            1.0,
        ),
        Rect::new(
            box_.rect.origin.x,
            box_.rect.max_y() - 1.0,
            box_.rect.size.width,
            1.0,
        ),
        Rect::new(
            box_.rect.origin.x,
            box_.rect.origin.y,
            1.0,
            box_.rect.size.height,
        ),
        Rect::new(
            box_.rect.max_x() - 1.0,
            box_.rect.origin.y,
            1.0,
            box_.rect.size.height,
        ),
    ] {
        scene.push_overlay_quad(edge, theme.window.widget_border, viewport);
    }
    // The bar of the kind of the message on the left: it says how loud the
    // message is without reading it.
    scene.push_overlay_quad(
        Rect::new(
            box_.rect.origin.x + 1.0,
            box_.rect.origin.y + 1.0,
            3.0,
            box_.rect.size.height - 2.0,
        ),
        color,
        viewport,
    );
    // The icon of the kind of the message.
    draw_an_icon(
        scene,
        viewport,
        Rect::new(
            box_.rect.origin.x + PADDING,
            box_.rect.origin.y + PADDING,
            ICON,
            ICON,
        ),
        box_.severity.icon(),
        color,
    );
    // The text of the message.
    let left = box_.rect.origin.x + PADDING + ICON + 8.0;
    for (number, line) in box_.lines.iter().enumerate() {
        let y = box_.rect.origin.y + PADDING + number as f32 * LINE;
        scene.push_overlay_text(
            line.clone(),
            Rect::new(
                left,
                y,
                (box_.rect.max_x() - left - PADDING).max(20.0),
                LINE,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.list_foreground,
                font_size: FONT,
                line_height: LINE,
                family: TextFamily::SansSerif,
            },
        );
    }
    // The cross that closes the message.
    let close_button = crate::button_ui::layout(
        box_.close,
        [0.0; 2],
        Some([ICON, ICON]),
        [0.0; 2],
        0.0,
        ButtonAlignment::Center,
    );
    crate::icons::draw_overlay(
        scene,
        viewport,
        rect_of(
            close_button
                .icon_bounds()
                .expect("the toast close button has an icon"),
        ),
        crate::icons::Icon::Close,
        theme.window.text_faint,
    );
    // The buttons of the message.
    for (rect, title) in &box_.buttons {
        let button = button_layout(*rect, [8.0, 3.0]);
        let label = rect_of(button.label_bounds());
        scene.push_overlay_quad(*rect, theme.window.button_background, viewport);
        scene.push_overlay_text(
            title.clone(),
            label,
            TextStyle {
                clip: viewport,
                color: theme.window.button_foreground,
                font_size: 12.0,
                line_height: label.size.height,
                family: TextFamily::SansSerif,
            },
        );
    }
}

/// Draws the glyph of that name over the text of the window.
///
/// The icons of the editor are drawn in the layer under the text, and a
/// message floats over the text: its icon has to be drawn in the layer over
/// it, or the ground of the message covers it.
fn draw_an_icon(scene: &mut FrameScene, viewport: Rect, rect: Rect, name: &str, color: Color) {
    let Some(glyph) = crate::icons::codepoint_of_name(name) else {
        return;
    };
    let size = rect.size.width.min(rect.size.height).max(1.0);
    let bounds = Rect::new(
        rect.origin.x + (rect.size.width - size) / 2.0,
        rect.origin.y + (rect.size.height - size) / 2.0,
        size,
        size,
    );
    scene.push_overlay_text(
        glyph.to_string(),
        bounds,
        TextStyle {
            clip: viewport,
            color,
            font_size: size,
            line_height: size,
            family: TextFamily::Icon,
        },
    );
}

/// Draws the list of every message the editor has said.
pub fn draw_center(
    scene: &mut FrameScene,
    viewport: Rect,
    area: Rect,
    toasts: &Toasts,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    let center = the_center(area, toasts);
    // The ground of the list.
    scene.push_overlay_quad(center.rect, theme.window.quick_input_background, viewport);
    // The line on the top: the list has the keyboard.
    scene.push_overlay_quad(
        Rect::new(
            center.rect.origin.x,
            center.rect.origin.y,
            center.rect.size.width,
            2.0,
        ),
        theme.window.focus_border,
        viewport,
    );
    // The title of the list, and the two buttons of it.
    scene.push_overlay_text(
        "通知".to_owned(),
        Rect::new(
            center.rect.origin.x + PADDING,
            center.rect.origin.y + 7.0,
            60.0,
            20.0,
        ),
        TextStyle {
            clip: viewport,
            color: theme.window.panel_title_active_foreground,
            font_size: 13.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );
    draw_a_button(scene, viewport, center.clear, "全部清除", theme);
    draw_a_button(
        scene,
        viewport,
        center.quiet,
        if toasts.do_not_disturb() {
            "不打扰：开"
        } else {
            "不打扰：关"
        },
        theme,
    );
    // The messages, the newest first.
    let history = toasts.the_history();
    for (number, (rect, index)) in center.rows.iter().enumerate() {
        let Some(toast) = history.get(*index) else {
            continue;
        };
        if number == toasts.picked() {
            scene.push_overlay_quad(
                *rect,
                theme.window.quick_input_list_focus_background,
                viewport,
            );
        }
        let color = toast.severity.color(theme);
        draw_an_icon(
            scene,
            viewport,
            Rect::new(rect.origin.x, rect.origin.y + 4.0, ICON, ICON),
            toast.severity.icon(),
            color,
        );
        let left = rect.origin.x + ICON + 8.0;
        let width = (rect.max_x() - left).max(20.0);
        let lines = the_lines_of(&toast.text, width, measurer);
        for (line_number, line) in lines.iter().take(2).enumerate() {
            let y = rect.origin.y + 3.0 + line_number as f32 * LINE;
            scene.push_overlay_text(
                line.clone(),
                Rect::new(left, y, width, LINE),
                TextStyle {
                    clip: viewport,
                    color: theme.window.list_foreground,
                    font_size: FONT,
                    line_height: LINE,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }
}

/// Draws one small button of the list.
fn draw_a_button(scene: &mut FrameScene, viewport: Rect, rect: Rect, title: &str, theme: &Palette) {
    let button = button_layout(rect, [8.0, 2.0]);
    let label = rect_of(button.label_bounds());
    scene.push_overlay_quad(rect, theme.window.button_background, viewport);
    scene.push_overlay_text(
        title.to_owned(),
        label,
        TextStyle {
            clip: viewport,
            color: theme.window.button_foreground,
            font_size: 12.0,
            line_height: label.size.height,
            family: TextFamily::SansSerif,
        },
    );
}

fn button_layout(rect: Rect, padding: [f32; 2]) -> ButtonLayout {
    ButtonLayout::new(
        [
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ],
        [
            (rect.size.width - padding[0] * 2.0).max(0.0),
            (rect.size.height - padding[1] * 2.0).max(0.0),
        ],
        None,
        padding,
        0.0,
        ButtonAlignment::Center,
    )
}

fn rect_of([x, y, width, height]: [f32; 4]) -> Rect {
    Rect::new(x, y, width, height)
}

/// The height of a message with that many lines.
fn the_height_of(toast: &Toast, lines: usize) -> f32 {
    let mut height = PADDING * 2.0 + lines as f32 * LINE;
    if !toast.buttons.is_empty() {
        height += BUTTON + 8.0;
    }
    height
}

/// The lines of the text of a message, wrapped to the width of the message.
///
/// The words are kept whole where they can be: a word that is broken in two
/// is a word that cannot be read. Chinese has no spaces, so every character
/// is a word of its own and the text is broken where it has to be.
fn the_lines_of(text: &str, width: f32, measurer: &mut dyn TextMeasurer) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for chunk in the_chunks_of(text) {
        let candidate = if line.is_empty() {
            chunk.to_owned()
        } else {
            format!("{line}{chunk}")
        };
        if measurer.measure(&candidate, FONT).width > width && !line.is_empty() {
            lines.push(std::mem::take(&mut line));
            line.push_str(chunk.trim_start());
        } else {
            line = candidate;
        }
    }
    if !line.trim().is_empty() {
        lines.push(line);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// The text in pieces: a run of spaces, or one character that is not a space.
fn the_chunks_of(text: &str) -> Vec<&str> {
    let mut chunks = Vec::new();
    let mut start = 0;
    let mut space = text.chars().next().is_some_and(char::is_whitespace);
    for (index, character) in text.char_indices() {
        let is_space = character.is_whitespace();
        if is_space != space {
            chunks.push(&text[start..index]);
            start = index;
            space = is_space;
        }
    }
    if start < text.len() {
        chunks.push(&text[start..]);
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;
    use mobius_ui::MonospaceMeasurer;

    /// The colors of the window, as the default theme gives them.
    fn theme() -> Palette {
        let window = crate::theme::Window::from_colors(&std::collections::BTreeMap::new());
        Palette {
            text: crate::theme::Text::from_colors(&std::collections::HashMap::new(), &window),
            window,
        }
    }

    /// The window the messages float over.
    fn area() -> Rect {
        Rect::new(0.0, 0.0, 1280.0, 776.0)
    }

    #[test]
    fn a_message_that_is_said_is_on_the_screen_and_in_the_list() {
        let mut toasts = Toasts::default();
        toasts.say("保存不了这个文件", Severity::Error);
        assert_eq!(toasts.the_visible().len(), 1);
        assert_eq!(toasts.the_history().len(), 1);
        assert_eq!(toasts.the_visible()[0].text, "保存不了这个文件");
        assert_eq!(toasts.the_unread(), 1);
    }

    #[test]
    fn the_newest_message_is_the_last_one_on_the_screen() {
        let mut toasts = Toasts::default();
        toasts.say("第一句", Severity::Info);
        toasts.say("第二句", Severity::Info);
        let visible = toasts.the_visible();
        assert_eq!(visible[0].text, "第一句");
        assert_eq!(visible[1].text, "第二句");
        // The list is the other way round: the newest is first.
        assert_eq!(toasts.the_history()[0].text, "第二句");
    }

    #[test]
    fn three_messages_are_on_the_screen_at_once_and_no_more() {
        let mut toasts = Toasts::default();
        for number in 0..5 {
            toasts.say(&format!("第 {number} 句"), Severity::Info);
        }
        assert_eq!(toasts.the_visible().len(), MAX_ON_SCREEN);
        // The oldest one is the one that goes: the corner is not a wall.
        assert_eq!(toasts.the_visible()[0].text, "第 2 句");
        // The list keeps them all.
        assert_eq!(toasts.the_history().len(), 5);
    }

    #[test]
    fn the_same_message_said_twice_in_a_row_is_said_once() {
        let mut toasts = Toasts::default();
        toasts.say("同一个错", Severity::Error);
        toasts.say("同一个错", Severity::Error);
        assert_eq!(toasts.the_history().len(), 1);
    }

    #[test]
    fn a_message_goes_away_when_its_time_is_up() {
        let mut toasts = Toasts::default();
        toasts.say("一会儿就没了", Severity::Info);
        let until = toasts.the_visible()[0]
            .until
            .expect("the message has a time");
        assert!(!toasts.expire(until - Duration::from_millis(1)));
        assert!(toasts.expire(until + Duration::from_millis(1)));
        assert!(toasts.the_visible().is_empty());
        // The list still has it: the list is the history.
        assert_eq!(toasts.the_history().len(), 1);
    }

    #[test]
    fn a_mistake_stays_on_the_screen_longer_than_a_word_of_advice() {
        assert!(Severity::Error.lifetime() > Severity::Warning.lifetime());
        assert!(Severity::Warning.lifetime() > Severity::Info.lifetime());
    }

    #[test]
    fn a_message_that_is_given_no_time_stays_until_it_is_closed() {
        let mut toasts = Toasts::default();
        toasts.say_until("不走", Severity::Info, None, Vec::new());
        assert_eq!(toasts.the_visible().len(), 1);
        assert!(
            !toasts.expire(Instant::now() + Duration::from_secs(3600)),
            "it does not go away on its own"
        );
        assert_eq!(toasts.the_visible().len(), 1, "it is still there");
    }

    #[test]
    fn the_keys_walk_through_the_messages_that_the_list_shows() {
        let mut toasts = Toasts::default();
        for number in 0..(CENTER_VISIBLE + 2) {
            toasts.say(&format!("第 {number} 句"), Severity::Info);
        }
        toasts.open();
        for _ in 0..(CENTER_VISIBLE + 2) {
            toasts.pick_next();
        }
        assert!(
            toasts.picked() < CENTER_VISIBLE,
            "the keyboard stays on a message that is on the screen"
        );
    }

    #[test]
    fn the_list_counts_what_has_not_been_read_until_it_is_opened() {
        let mut toasts = Toasts::default();
        toasts.say("第一句", Severity::Info);
        toasts.say("第二句", Severity::Info);
        assert_eq!(toasts.the_unread(), 2);
        toasts.open();
        assert_eq!(toasts.the_unread(), 0, "the person has seen them");
        assert!(toasts.center_open());
    }

    #[test]
    fn a_message_that_is_not_disturbing_stays_off_the_screen() {
        let mut toasts = Toasts::default();
        toasts.toggle_do_not_disturb();
        toasts.say("安静一点", Severity::Info);
        assert!(toasts.the_visible().is_empty(), "it is not on the screen");
        assert_eq!(toasts.the_history().len(), 1, "but it is written down");
    }

    #[test]
    fn the_messages_are_in_the_corner_of_the_window() {
        let mut toasts = Toasts::default();
        toasts.say("在角上", Severity::Info);
        let mut measurer = MonospaceMeasurer::new(6.0);
        let boxes = the_boxes(area(), &toasts, &mut measurer);
        assert_eq!(boxes.len(), 1);
        let rect = boxes[0].rect;
        assert_eq!(rect.max_x(), area().max_x() - PADDING);
        assert_eq!(rect.max_y(), area().max_y() - PADDING);
    }

    #[test]
    fn the_button_of_a_message_is_where_it_is_drawn() {
        let mut toasts = Toasts::default();
        toasts.say_with_buttons(
            "文件进了回收站",
            Severity::Info,
            vec![ToastButton::new("撤销", "explorer.undoDelete")],
        );
        let mut measurer = MonospaceMeasurer::new(6.0);
        let boxes = the_boxes(area(), &toasts, &mut measurer);
        let (rect, title) = &boxes[0].buttons[0];
        assert_eq!(title, "撤销");
        let middle = Point {
            x: rect.origin.x + rect.size.width / 2.0,
            y: rect.origin.y + rect.size.height / 2.0,
        };
        assert_eq!(
            hit_toast(&boxes, middle),
            Some(ToastHit::Button(0, 0)),
            "the button is pressed where it is drawn"
        );
    }

    #[test]
    fn the_cross_of_a_message_closes_it() {
        let mut toasts = Toasts::default();
        toasts.say("关掉我", Severity::Info);
        let mut measurer = MonospaceMeasurer::new(6.0);
        let boxes = the_boxes(area(), &toasts, &mut measurer);
        let close = boxes[0].close;
        let middle = Point {
            x: close.origin.x + close.size.width / 2.0,
            y: close.origin.y + close.size.height / 2.0,
        };
        assert_eq!(hit_toast(&boxes, middle), Some(ToastHit::Close(0)));
    }

    #[test]
    fn the_list_of_the_messages_shows_every_one_of_them() {
        let mut toasts = Toasts::default();
        for number in 0..8 {
            toasts.say(&format!("第 {number} 句"), Severity::Info);
        }
        let center = the_center(area(), &toasts);
        assert_eq!(center.rows.len(), CENTER_VISIBLE, "only what fits is shown");
        // The newest is the first row.
        assert_eq!(center.rows[0].1, 0);
        assert!(center.rows[0].0.max_y() <= center.rect.max_y());
    }

    #[test]
    fn the_buttons_of_the_list_are_where_they_are_drawn() {
        let mut toasts = Toasts::default();
        toasts.say("一句", Severity::Info);
        let center = the_center(area(), &toasts);
        let clear = Point {
            x: center.clear.origin.x + 2.0,
            y: center.clear.origin.y + 2.0,
        };
        assert_eq!(hit_center(&center, clear), Some(CenterHit::Clear));
        let quiet = Point {
            x: center.quiet.origin.x + 2.0,
            y: center.quiet.origin.y + 2.0,
        };
        assert_eq!(hit_center(&center, quiet), Some(CenterHit::Quiet));
    }

    #[test]
    fn the_keys_walk_through_the_list_of_the_messages() {
        let mut toasts = Toasts::default();
        toasts.say("第一句", Severity::Info);
        toasts.say("第二句", Severity::Info);
        toasts.open();
        assert_eq!(toasts.picked(), 0);
        toasts.pick_next();
        assert_eq!(toasts.picked(), 1);
        toasts.pick_next();
        assert_eq!(toasts.picked(), 0, "the list goes round");
        toasts.pick_previous();
        assert_eq!(toasts.picked(), 1);
    }

    #[test]
    fn the_messages_are_drawn_over_the_window() {
        let mut toasts = Toasts::default();
        toasts.say("看得见", Severity::Warning);
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(6.0);
        draw(
            &mut scene,
            Rect::new(0.0, 0.0, 1280.0, 800.0),
            area(),
            &toasts,
            &mut measurer,
            &theme(),
        );
        assert!(
            !scene.overlay_quads.is_empty(),
            "the ground of the message is drawn over the window"
        );
        assert!(
            scene
                .overlay_glyph_runs
                .iter()
                .any(|run| run.text.contains("看得见")),
            "the text of the message is written"
        );
    }

    #[test]
    fn the_list_is_drawn_when_it_is_open() {
        let mut toasts = Toasts::default();
        toasts.say("在列表里", Severity::Info);
        toasts.open();
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(6.0);
        draw_center(
            &mut scene,
            Rect::new(0.0, 0.0, 1280.0, 800.0),
            area(),
            &toasts,
            &mut measurer,
            &theme(),
        );
        assert!(
            scene
                .overlay_glyph_runs
                .iter()
                .any(|run| run.text.contains("通知")),
            "the title of the list is written"
        );
    }
}
