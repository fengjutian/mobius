use mobius_render::{FrameScene, Point, Rect, TextFamily, TextStyle};

use crate::theme::Palette;

pub const HEADER: f32 = 30.0;

/// The height of the row of the terminals, when there is more than one.
pub const TERMINAL_ROW: f32 = 22.0;

/// The width of one terminal of the row of the terminals.
///
/// The width is the same for every one of them: the row is a row of
/// buttons, and the person has to be able to aim at them.
pub const TERMINAL_TAB: f32 = 118.0;

/// Where the terminal with that number is, in the row of the terminals.
///
/// The row sits on the right of the panel: the title of the panel is on
/// the left, and it is the first thing that is read.
pub fn the_terminal_tab(panel: Rect, number: usize, total: usize) -> Rect {
    let x = panel.max_x() - 12.0 - (total.saturating_sub(number) as f32) * TERMINAL_TAB;
    Rect::new(x, panel.origin.y + 6.0, TERMINAL_TAB, 20.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Problems,
    Output,
    Terminal,
    DebugConsole,
}

const TABS: [Tab; 4] = [Tab::Problems, Tab::Output, Tab::Terminal, Tab::DebugConsole];

pub struct Preferences {
    pub tab: Tab,
    pub hidden: bool,
    pub height: Option<f32>,
}

impl Preferences {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_slice(data).ok()?;
        let tab = TABS.into_iter().find(|tab| Some(tab.id()) == value["tab"].as_str())?;
        Some(Self {
            tab,
            hidden: value["hidden"].as_bool().unwrap_or(false),
            height: value["height"].as_f64().map(|height| height as f32)
                .filter(|height| height.is_finite() && *height >= 100.0),
        })
    }

    pub fn to_json(&self) -> String {
        serde_json::json!({"tab": self.tab.id(), "hidden": self.hidden, "height": self.height}).to_string()
    }
}

impl Tab {
    fn id(self) -> &'static str {
        match self {
            Self::Problems => "problems",
            Self::Output => "output",
            Self::Terminal => "terminal",
            Self::DebugConsole => "debug_console",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Problems => "问题",
            Self::Output => "输出",
            Self::Terminal => "终端",
            Self::DebugConsole => "调试控制台",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Select(Tab),
    Hide,
}

fn buttons(panel: Rect) -> impl Iterator<Item = (Action, Rect)> {
    let close = panel.size.width.min(32.0);
    let widths = [54.0, 54.0, 58.0, 94.0];
    let scale = ((panel.size.width - close) / widths.iter().sum::<f32>()).min(1.0);
    let mut x = panel.origin.x;
    TABS.into_iter().enumerate().map(move |(index, tab)| {
        let width = widths[index] * scale;
        let rect = Rect::new(x, panel.origin.y, width, HEADER);
        x += width;
        (Action::Select(tab), rect)
    }).chain(std::iter::once((
        Action::Hide,
        Rect::new(panel.max_x() - close, panel.origin.y, close, HEADER),
    )))
}

pub fn hit(panel: Rect, point: Point) -> Option<Action> {
    buttons(panel).find_map(|(action, rect)| rect.contains(point).then_some(action))
}

pub fn content(panel: Rect) -> Rect {
    Rect::new(panel.origin.x, panel.origin.y + HEADER, panel.size.width,
        (panel.size.height - HEADER).max(0.0))
}

pub fn draw(scene: &mut FrameScene, panel: Rect, active: Tab, problems: usize, theme: &Palette) {
    let header = Rect::new(panel.origin.x, panel.origin.y, panel.size.width, HEADER);
    // The ground of the strip of tabs.
    scene.push_quad(header, theme.window.widget_background, header);
    scene.push_quad(
        Rect::new(header.origin.x, header.origin.y, header.size.width, 1.0),
        theme.window.panel_border,
        header,
    );
    for (action, rect) in buttons(panel) {
        let selected = action == Action::Select(active);
        if selected {
            // The line of the accent under the tab that is picked.
            scene.push_quad(Rect::new(rect.origin.x, rect.max_y() - 2.0, rect.size.width, 2.0),
                theme.window.focus_border, header);
        }
        let label = match action {
            Action::Select(Tab::Problems) if problems > 0 => format!("问题 {problems}"),
            Action::Select(tab) => tab.label().to_owned(),
            Action::Hide => {
                crate::icons::draw(
                    scene, rect,
                    Rect::new(rect.origin.x + (rect.size.width - 16.0) / 2.0,
                        rect.origin.y + (rect.size.height - 16.0) / 2.0, 16.0, 16.0),
                    crate::icons::Icon::Close, theme.window.text_muted,
                );
                continue;
            }
        };
        scene.push_text(label, Rect::new(rect.origin.x + 7.0, rect.origin.y + 6.0,
            (rect.size.width - 10.0).max(1.0), 18.0), TextStyle {
            clip: rect,
            color: if selected { theme.window.text_strong } else { theme.window.text_muted },
            font_size: 12.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        });
    }
}

pub fn draw_message(scene: &mut FrameScene, body: Rect, message: &str, theme: &Palette) {
    scene.push_text(message, Rect::new(body.origin.x + 10.0, body.origin.y + 9.0,
        (body.size.width - 20.0).max(1.0), 20.0), TextStyle {
        clip: body,
        color: theme.window.text_quiet,
        font_size: 13.0,
        line_height: 18.0,
        family: TextFamily::SansSerif,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_headers_keep_every_tab_and_the_hide_button_clickable() {
        let panel = Rect::new(0.0, 100.0, 232.0, 200.0);
        for (action, rect) in buttons(panel) {
            let point = Point { x: rect.origin.x + rect.size.width / 2.0, y: 110.0 };
            assert_eq!(hit(panel, point), Some(action));
        }
        assert_eq!(hit(panel, Point { x: 10.0, y: 140.0 }), None);
    }
}
