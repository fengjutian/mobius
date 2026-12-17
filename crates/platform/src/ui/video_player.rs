//! The page that shows a video, and the bar that plays it.
//!
//! The bar is made of the shared button and progress geometry: the play
//! button is a [`ButtonLayout`], the track is a [`ProgressLayout`]. This file
//! only says where they go and what a click on them means.

use mobius_render::{FrameScene, ImageId, Point, Rect, TextFamily, TextStyle};
use mobius_ui::TextMeasurer;
use mobius_ui::button::ButtonAlignment;
use mobius_ui::progress::ProgressLayout;

use crate::button_ui;
use crate::services::video::{time_at, timestamp};
use crate::theme::Palette;

/// How high the bar below the picture is.
pub const CONTROLS: f32 = 48.0;
/// The room between the edge of the page and the first and last thing on it.
const MARGIN: f32 = 16.0;
/// The width of the button that plays and pauses.
const PLAY_WIDTH: f32 = 72.0;
/// The height of that button.
const PLAY_HEIGHT: f32 = 28.0;
/// The room the time on the right takes.
const TIME_WIDTH: f32 = 104.0;
/// How high the track of the progress is drawn.
const TRACK_HEIGHT: f32 = 4.0;
/// How far above and below the drawn track a click still means the track.
const TRACK_SLOP: f32 = 10.0;
/// The room around the picture inside the page.
const PICTURE_PADDING: f32 = 16.0;

/// Where the parts of the page of a video sit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoLayout {
    /// The picture, above the bar.
    pub picture: Rect,
    /// The bar itself.
    pub controls: Rect,
    /// The button that plays and pauses.
    pub play: Rect,
    /// The track of the play head, as it is drawn.
    pub track: Rect,
    /// The time, to the right of the track.
    pub time: Rect,
}

/// Lays out the page of a video inside the page of its column.
pub fn layout(area: Rect) -> VideoLayout {
    let controls_height = CONTROLS.min(area.size.height.max(0.0));
    let controls = Rect::new(
        area.origin.x,
        area.max_y() - controls_height,
        area.size.width,
        controls_height,
    );
    let picture = Rect::new(
        area.origin.x,
        area.origin.y,
        area.size.width,
        (area.size.height - controls_height).max(0.0),
    );
    let middle = controls.origin.y + controls.size.height / 2.0;
    let play_width = PLAY_WIDTH.min(controls.size.width);
    let play = Rect::new(
        controls.origin.x + MARGIN.min(controls.size.width),
        middle - PLAY_HEIGHT / 2.0,
        play_width,
        PLAY_HEIGHT.min(controls.size.height),
    );
    let time_width = TIME_WIDTH.min((controls.size.width / 3.0).max(1.0));
    let time = Rect::new(
        controls.max_x() - MARGIN.min(controls.size.width) - time_width,
        middle - 9.0,
        time_width,
        18.0,
    );
    let track_left = (play.max_x() + 12.0).min(time.origin.x - 12.0);
    let track_right = (time.origin.x - 12.0).max(track_left + 1.0);
    let track = Rect::new(
        track_left.max(controls.origin.x),
        middle - TRACK_HEIGHT / 2.0,
        (track_right - track_left.max(controls.origin.x)).max(1.0),
        TRACK_HEIGHT,
    );
    VideoLayout {
        picture,
        controls,
        play,
        track,
        time,
    }
}

/// What a point on the page of a video does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// Play if standing still, pause otherwise.
    Toggle,
    /// Go to this place in the video, in seconds.
    Seek(f64),
}

/// What a click at `point` asks for.
pub fn hit(area: Rect, point: Point, duration: f64) -> Option<Action> {
    let layout = layout(area);
    if button_ui::hit(layout.play, point) {
        return Some(Action::Toggle);
    }
    if duration > 0.0 {
        let reach = Rect::new(
            layout.track.origin.x,
            layout.track.origin.y - TRACK_SLOP,
            layout.track.size.width,
            layout.track.size.height + TRACK_SLOP * 2.0,
        );
        if reach.contains(point) {
            let fraction =
                ((point.x - layout.track.origin.x) / layout.track.size.width).clamp(0.0, 1.0);
            return Some(Action::Seek(time_at(fraction, duration)));
        }
    }
    None
}

/// The words the page shows, already translated by the caller.
pub struct Words<'a> {
    pub play: &'a str,
    pub pause: &'a str,
    pub loading: &'a str,
}

/// Draws the picture of the video and its bar.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    scene: &mut FrameScene,
    area: Rect,
    frame: Option<(ImageId, u32, u32)>,
    duration: f64,
    position: f64,
    playing: bool,
    error: Option<&str>,
    words: &Words<'_>,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    scene.push_quad(area, theme.window.editor_background, area);
    let layout = layout(area);
    if let Some(error) = error {
        let text = error.to_owned();
        let width = measurer
            .measure(&text, 13.0)
            .width
            .min(layout.picture.size.width);
        scene.push_text(
            text,
            Rect::new(
                layout.picture.origin.x + (layout.picture.size.width - width) / 2.0,
                layout.picture.origin.y + layout.picture.size.height / 2.0 - 9.0,
                width.max(1.0),
                18.0,
            ),
            TextStyle {
                clip: layout.picture,
                color: theme.window.error_foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    } else if let Some((image, width, height)) = frame {
        draw_picture(scene, layout.picture, image, width, height);
    } else {
        let text = words.loading.to_owned();
        let width = measurer
            .measure(&text, 13.0)
            .width
            .min(layout.picture.size.width);
        scene.push_text(
            text,
            Rect::new(
                layout.picture.origin.x + (layout.picture.size.width - width) / 2.0,
                layout.picture.origin.y + layout.picture.size.height / 2.0 - 9.0,
                width.max(1.0),
                18.0,
            ),
            TextStyle {
                clip: layout.picture,
                color: theme.window.disabled_foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    }

    // The bar below the picture.
    scene.push_quad(layout.controls, theme.window.panel_background, area);
    let label = if playing { words.pause } else { words.play };
    let width = measurer.measure(label, 12.0).width;
    let button = button_ui::layout(
        layout.play,
        [width, 14.0],
        None,
        [8.0, 6.0],
        0.0,
        ButtonAlignment::Center,
    );
    scene.push_rounded_quad(
        layout.play,
        if error.is_some() {
            theme.window.disabled_foreground
        } else {
            theme.window.button_background
        },
        area,
        4.0,
    );
    let bounds = button.label_bounds();
    scene.push_text(
        label.to_owned(),
        Rect::new(bounds[0], bounds[1], bounds[2].max(1.0), bounds[3]),
        TextStyle {
            clip: layout.play,
            color: theme.window.button_foreground,
            font_size: 12.0,
            line_height: 14.0,
            family: TextFamily::SansSerif,
        },
    );

    let fraction = if duration > 0.0 {
        (position / duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let progress = ProgressLayout::new(
        [
            layout.track.origin.x,
            layout.track.origin.y,
            layout.track.size.width,
            layout.track.size.height,
        ],
        fraction,
    );
    let [x, y, width, height] = progress.track_bounds();
    scene.push_rounded_quad(
        Rect::new(x, y, width, height),
        theme.window.panel_header_background,
        area,
        2.0,
    );
    let [x, y, width, height] = progress.fill_bounds();
    if width > 0.0 {
        scene.push_rounded_quad(
            Rect::new(x, y, width, height),
            theme.window.focus_border,
            area,
            2.0,
        );
    }
    let time = if duration > 0.0 {
        format!("{} / {}", timestamp(position), timestamp(duration))
    } else {
        timestamp(position)
    };
    let width = measurer.measure(&time, 12.0).width;
    scene.push_text(
        time,
        Rect::new(
            layout.time.max_x() - width,
            layout.time.origin.y,
            width.max(1.0),
            18.0,
        ),
        TextStyle {
            clip: layout.time,
            color: theme.window.panel_title_inactive_foreground,
            font_size: 12.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );
}

fn draw_picture(scene: &mut FrameScene, area: Rect, image: ImageId, width: u32, height: u32) {
    if width == 0 || height == 0 {
        return;
    }
    let available_width = (area.size.width - PICTURE_PADDING * 2.0).max(1.0);
    let available_height = (area.size.height - PICTURE_PADDING * 2.0).max(1.0);
    let scale = (available_width / width as f32).min(available_height / height as f32);
    let shown_width = width as f32 * scale;
    let shown_height = height as f32 * scale;
    let bounds = Rect::new(
        area.origin.x + (area.size.width - shown_width) / 2.0,
        area.origin.y + (area.size.height - shown_height) / 2.0,
        shown_width,
        shown_height,
    );
    scene.push_image(bounds, area, image);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::new(0.0, 0.0, 600.0, 400.0)
    }

    #[test]
    fn the_bar_is_under_the_picture() {
        let layout = layout(area());
        assert_eq!(layout.controls.origin.y, 400.0 - CONTROLS);
        assert_eq!(layout.controls.max_y(), 400.0);
        assert_eq!(layout.picture.size.height, 400.0 - CONTROLS);
        assert_eq!(layout.play.origin.x, MARGIN);
        assert!(layout.time.max_x() <= 600.0 - MARGIN + 0.01);
    }

    #[test]
    fn a_click_on_the_play_button_toggles_and_a_click_on_the_track_seeks() {
        let page = area();
        let layout = layout(page);
        let play = Point {
            x: layout.play.origin.x + layout.play.size.width / 2.0,
            y: layout.play.origin.y + layout.play.size.height / 2.0,
        };
        assert_eq!(hit(page, play, 10.0), Some(Action::Toggle));
        let half = Point {
            x: layout.track.origin.x + layout.track.size.width / 2.0,
            y: layout.track.origin.y + layout.track.size.height / 2.0,
        };
        match hit(page, half, 10.0) {
            Some(Action::Seek(seconds)) => assert!((seconds - 5.0).abs() < 0.05),
            other => panic!("expected a seek, got {other:?}"),
        }
    }

    #[test]
    fn a_click_beside_the_track_does_nothing() {
        let page = area();
        let layout = layout(page);
        let beside = Point {
            x: layout.track.origin.x + layout.track.size.width / 2.0,
            y: layout.picture.max_y() - 20.0,
        };
        assert_eq!(hit(page, beside, 10.0), None);
    }

    #[test]
    fn a_video_of_unknown_length_can_be_played_but_not_seeked() {
        let page = area();
        let layout = layout(page);
        let on_the_track = Point {
            x: layout.track.origin.x + 10.0,
            y: layout.track.origin.y + 2.0,
        };
        assert_eq!(hit(page, on_the_track, 0.0), None);
    }

    #[test]
    fn a_tiny_page_does_not_make_negative_rectangles() {
        for (width, height) in [(1.0, 1.0), (0.0, 0.0), (40.0, 40.0), (10.0, 200.0)] {
            let layout = layout(Rect::new(0.0, 0.0, width, height));
            assert!(layout.picture.size.width >= 0.0 && layout.picture.size.height >= 0.0);
            assert!(layout.play.size.width >= 0.0 && layout.play.size.height >= 0.0);
            assert!(layout.track.size.width > 0.0 && layout.track.size.height > 0.0);
        }
    }
}
