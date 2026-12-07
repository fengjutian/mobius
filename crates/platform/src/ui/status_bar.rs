//! The status bar at the bottom of the window.
//!
//! The bar says three things: on the left what is open and what is wrong
//! with it, in the middle what the editor is doing inside, on the right
//! where the caret is.
//!
//! It is at the bottom of the window because that is where it belongs: the
//! text of the document is the thing the person looks at, and a bar above it
//! pushes the text down.

use codeweaver_render::{FrameScene, Rect, TextFamily, TextStyle};
use codeweaver_ui::TextMeasurer;

use crate::theme::Palette;

/// The space on the left of the text.
const PADDING: f32 = 12.0;

/// The room of the bell of the messages.
const BELL: f32 = 16.0;

/// The bell of the messages, when the bar has one.
///
/// The bell is the way the messages of the editor are found: it stands at the
/// far right of the bar, and it has a dot on it while there is something that
/// has not been read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bell {
    /// How many messages have not been read.
    pub unread: usize,
    /// Whether the messages stay off the screen.
    pub do_not_disturb: bool,
}

/// What the status bar says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusBar {
    /// The file that is open, and what is wrong with it.
    pub left: String,
    /// What the editor is doing inside.
    pub middle: String,
    /// Where the caret is, and what the file is.
    pub right: String,
    /// The bell of the messages, when the editor has something to say.
    pub bell: Option<Bell>,
}

impl StatusBar {
    /// Where the bell of the messages is, when the bar has one.
    ///
    /// The drawing and the clicking both go through here: a bell that is
    /// drawn in one place and clicked in another is a bell that cannot be
    /// clicked.
    pub fn the_bell(&self, rect: Rect) -> Option<Rect> {
        self.bell.map(|_| {
            Rect::new(
                rect.max_x() - PADDING - BELL,
                rect.origin.y + 4.0,
                BELL,
                (rect.size.height - 8.0).max(8.0),
            )
        })
    }

    /// The name of the glyph of the bell.
    ///
    /// The same four pictures VS Code uses: a bell, a bell with a dot when
    /// something has not been read, and the two of them with a line through
    /// them when the messages are not to be shown.
    fn the_name_of_the_bell(bell: Bell) -> &'static str {
        match (bell.do_not_disturb, bell.unread) {
            (true, 0) => "bell-slash",
            (true, _) => "bell-slash-dot",
            (false, 0) => "bell",
            (false, _) => "bell-dot",
        }
    }
}

/// Draws the bar.
pub fn draw(
    scene: &mut FrameScene,
    viewport: Rect,
    rect: Rect,
    bar: &StatusBar,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    // The color of the bar.
    scene.push_quad(rect, theme.window.status_bar_background, viewport);
    // The color of the line above the bar.
    scene.push_quad(
        Rect::new(
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            1.0,
        ),
        theme.window.status_bar_border,
        viewport,
    );

    let height = rect.size.height;
    // The bell of the messages stands at the far right of the bar: the things
    // that say something are the last thing a person reads.
    let bell = bar.the_bell(rect);
    let mut x = rect.origin.x + PADDING;
    if !bar.left.is_empty() {
        let width = measurer.measure(&bar.left, 12.0).width;
        scene.push_text(
            bar.left.clone(),
            Rect::new(x, rect.origin.y + 4.0, width + 2.0, height - 4.0),
            TextStyle {
                clip: viewport,
                // The color of the text on the left.
                color: theme.window.status_bar_foreground,
                font_size: 12.0,
                line_height: height - 6.0,
                family: TextFamily::SansSerif,
            },
        );
        x += width + 24.0;
    }
    if !bar.middle.is_empty() {
        let width = measurer.measure(&bar.middle, 12.0).width;
        scene.push_text(
            bar.middle.clone(),
            Rect::new(x, rect.origin.y + 4.0, width + 2.0, height - 4.0),
            TextStyle {
                clip: viewport,
                // The color of the text in the middle.
                color: theme.window.text_faint,
                font_size: 12.0,
                line_height: height - 6.0,
                family: TextFamily::SansSerif,
            },
        );
    }
    if !bar.right.is_empty() {
        let width = measurer.measure(&bar.right, 12.0).width;
        // The text of the right gives the bell its room.
        let room = bell.map_or(0.0, |bell| bell.size.width + 8.0);
        scene.push_text(
            bar.right.clone(),
            Rect::new(
                rect.max_x() - PADDING - room - width,
                rect.origin.y + 4.0,
                width + 2.0,
                height - 4.0,
            ),
            TextStyle {
                clip: viewport,
                // The color of the text on the right.
                color: theme.window.status_bar_item_foreground,
                font_size: 12.0,
                line_height: height - 6.0,
                family: TextFamily::SansSerif,
            },
        );
    }
    // The bell itself.
    if let (Some(bell), Some(rect)) = (bar.bell, bell) {
        let name = StatusBar::the_name_of_the_bell(bell);
        crate::icons::draw_by_name(
            scene,
            viewport,
            rect,
            name,
            theme.window.status_bar_item_foreground,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codeweaver_render::Point;
    use codeweaver_ui::MonospaceMeasurer;

    /// The colors of the window, as the default theme gives them.
    fn theme() -> Palette {
        let window = crate::theme::Window::from_colors(&std::collections::BTreeMap::new());
        Palette {
            text: crate::theme::Text::from_colors(&std::collections::HashMap::new(), &window),
            window,
        }
    }

    #[test]
    fn the_bar_is_drawn_at_the_bottom_of_the_window() {
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(6.0);
        let rect = Rect::new(0.0, 776.0, 1280.0, 24.0);
        let bar = StatusBar {
            left: "main.rs".to_owned(),
            middle: "Buffer v0".to_owned(),
            right: "行 1，列 1".to_owned(),
            bell: None,
        };
        draw(
            &mut scene,
            Rect::new(0.0, 0.0, 1280.0, 800.0),
            rect,
            &bar,
            &mut measurer,
            &theme(),
        );
        assert_eq!(scene.quads[0].bounds, rect);
        assert_eq!(scene.glyph_runs.len(), 3);
    }

    #[test]
    fn an_empty_bar_says_nothing() {
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(6.0);
        let bar = StatusBar::default();
        draw(
            &mut scene,
            Rect::new(0.0, 0.0, 1280.0, 800.0),
            Rect::new(0.0, 776.0, 1280.0, 24.0),
            &bar,
            &mut measurer,
            &theme(),
        );
        assert!(scene.glyph_runs.is_empty());
    }

    #[test]
    fn the_bell_is_at_the_far_right_of_the_bar() {
        let mut scene = FrameScene::default();
        let mut measurer = MonospaceMeasurer::new(6.0);
        let rect = Rect::new(0.0, 776.0, 1280.0, 24.0);
        let bar = StatusBar {
            left: String::new(),
            middle: String::new(),
            right: "行 1，列 1".to_owned(),
            bell: Some(Bell {
                unread: 2,
                do_not_disturb: false,
            }),
        };
        let bell = bar.the_bell(rect).expect("the bar has a bell");
        assert_eq!(bell.max_x(), rect.max_x() - 12.0);
        draw(
            &mut scene,
            Rect::new(0.0, 0.0, 1280.0, 800.0),
            rect,
            &bar,
            &mut measurer,
            &theme(),
        );
        assert_eq!(
            scene.glyph_runs.len(),
            2,
            "the text of the bar and the bell"
        );
        assert_eq!(
            scene.glyph_runs[1].family,
            codeweaver_render::TextFamily::Icon,
            "the bell is a glyph of the icon font"
        );
    }

    #[test]
    fn a_bell_that_is_clicked_is_the_one_that_is_drawn() {
        let rect = Rect::new(0.0, 776.0, 1280.0, 24.0);
        let bar = StatusBar {
            bell: Some(Bell::default()),
            ..StatusBar::default()
        };
        let bell = bar.the_bell(rect).expect("the bar has a bell");
        assert!(bell.contains(Point { x: 1260.0, y: 788.0 }));
        assert!(!bell.contains(Point { x: 1200.0, y: 788.0 }));
    }
}
