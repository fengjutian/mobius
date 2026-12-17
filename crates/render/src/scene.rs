#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            origin: Point { x, y },
            size: Size { width, height },
        }
    }

    pub fn max_x(self) -> f32 {
        self.origin.x + self.size.width
    }
    pub fn max_y(self) -> f32 {
        self.origin.y + self.size.height
    }

    /// Whether the point is inside the rectangle.
    pub fn contains(self, point: Point) -> bool {
        point.x >= self.origin.x
            && point.x <= self.max_x()
            && point.y >= self.origin.y
            && point.y <= self.max_y()
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        let x = self.origin.x.max(other.origin.x);
        let y = self.origin.y.max(other.origin.y);
        let max_x = self.max_x().min(other.max_x());
        let max_y = self.max_y().min(other.max_y());
        (max_x > x && max_y > y).then(|| Self::new(x, y, max_x - x, max_y - y))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    /// The colour in the linear space the surface of the window is in.
    ///
    /// The colours of the editor are the colours of the screen: a theme says
    /// #1F1F1F and #1F1F1F is what the person sees. The surface of the
    /// window keeps the sRGB encoding, so what goes into it is the linear
    /// colour — the hardware turns it back into #1F1F1F when it writes it
    /// out.
    ///
    /// The text of the window is put through the same curve by the renderer
    /// of the letters, so a letter and the block of colour behind it are of
    /// one colour.
    pub fn to_linear(self) -> Self {
        Self {
            r: srgb_to_linear(self.r),
            g: srgb_to_linear(self.g),
            b: srgb_to_linear(self.b),
            a: self.a,
        }
    }
}

/// Turns a colour of the sRGB world into the linear colour the screen wants.
///
/// The curve is the one of the sRGB standard.
pub fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

impl From<Color> for [f32; 4] {
    fn from(color: Color) -> Self {
        [color.r, color.g, color.b, color.a]
    }
}

impl From<Color> for wgpu::Color {
    fn from(color: Color) -> Self {
        Self {
            r: color.r as f64,
            g: color.g as f64,
            b: color.b as f64,
            a: color.a as f64,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quad {
    pub bounds: Rect,
    pub color: Color,
    pub clip: Rect,
    pub radius: f32,
}

/// The name a texture is known by in a [`FrameScene`].
///
/// The scene does not own the texture: it names one, and the renderer's
/// texture registry says what that name means. A scene is therefore cheap to
/// build and to throw away, and the GPU resources live as long as the caller
/// keeps them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ImageId(pub u64);

/// A picture drawn into the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageQuad {
    pub bounds: Rect,
    pub clip: Rect,
    pub id: ImageId,
}

/// The family a run of text is drawn in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextFamily {
    #[default]
    SansSerif,
    Monospace,
    /// The glyphs of the icon font of the editor: Codicons.
    ///
    /// The text of a run in this family is a codepoint of the font, not a
    /// word: the run is as wide as one icon and is drawn on its own.
    Icon,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GlyphRun {
    pub text: String,
    pub bounds: Rect,
    pub clip: Rect,
    pub color: Color,
    pub font_size: f32,
    pub line_height: f32,
    pub family: TextFamily,
    /// Whether the run was already wrapped by the caller.
    ///
    /// The editor wraps its rows itself, so drawing a row must not wrap it a
    /// second time. The run is shaped without a width, which is the same
    /// shape the layout measured: the drawing reuses it instead of shaping
    /// the row again.
    pub no_wrap: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub clip: Rect,
    pub color: Color,
    pub font_size: f32,
    pub line_height: f32,
    pub family: TextFamily,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrameScene {
    pub clear: Color,
    pub quads: Vec<Quad>,
    /// The pictures drawn under the text of the window.
    ///
    /// They are drawn after the rectangles and before the text, which is the
    /// layer a preview of a picture, a video frame or a 3D viewport belongs
    /// to. The textures they name live in the renderer's registry, not here.
    pub images: Vec<ImageQuad>,
    pub glyph_runs: Vec<GlyphRun>,
    /// The things that are drawn over the text of the window.
    ///
    /// The window is drawn in two rounds: first all the rectangles, then all
    /// the text. A thing that is drawn in the first round is therefore
    /// under every piece of text of the window — a panel that floats over
    /// the document would have the text of the document painted over it.
    ///
    /// These are the things that are drawn after the text: a menu that opens
    /// over the file tree covers the file tree.
    pub overlay_quads: Vec<Quad>,
    /// The text that is drawn over the text of the window.
    pub overlay_glyph_runs: Vec<GlyphRun>,
}

impl Default for FrameScene {
    fn default() -> Self {
        Self {
            clear: Color::rgb(0.047, 0.055, 0.071),
            quads: Vec::new(),
            images: Vec::new(),
            glyph_runs: Vec::new(),
            overlay_quads: Vec::new(),
            overlay_glyph_runs: Vec::new(),
        }
    }
}

impl FrameScene {
    pub fn push_quad(&mut self, bounds: Rect, color: Color, clip: Rect) {
        self.push_rounded_quad(bounds, color, clip, 0.0);
    }

    /// Draws a rectangle with a corner radius in logical pixels.
    pub fn push_rounded_quad(&mut self, bounds: Rect, color: Color, clip: Rect, radius: f32) {
        if bounds.intersection(clip).is_some() {
            self.quads.push(Quad {
                bounds,
                color,
                clip,
                radius: radius
                    .max(0.0)
                    .min(bounds.size.width.min(bounds.size.height) * 0.5),
            });
        }
    }

    /// Draws a picture from the renderer's texture registry.
    pub fn push_image(&mut self, bounds: Rect, clip: Rect, id: ImageId) {
        if bounds.intersection(clip).is_some() {
            self.images.push(ImageQuad { bounds, clip, id });
        }
    }

    pub fn push_text(&mut self, text: impl Into<String>, bounds: Rect, style: TextStyle) {
        self.push_glyph_run(text.into(), bounds, style, false);
    }

    /// Draws a run that the caller has already wrapped.
    ///
    /// The shape does not wrap it again, so a row of the editor uses the same
    /// shape the layout measured.
    pub fn push_text_unwrapped(&mut self, text: impl Into<String>, bounds: Rect, style: TextStyle) {
        self.push_glyph_run(text.into(), bounds, style, true);
    }

    fn push_glyph_run(&mut self, text: String, bounds: Rect, style: TextStyle, no_wrap: bool) {
        if !text.is_empty() && bounds.intersection(style.clip).is_some() {
            self.glyph_runs.push(GlyphRun {
                text,
                bounds,
                clip: style.clip,
                color: style.color,
                font_size: style.font_size,
                line_height: style.line_height,
                family: style.family,
                no_wrap,
            });
        }
    }

    /// Draws a rectangle over the text of the window.
    pub fn push_overlay_quad(&mut self, bounds: Rect, color: Color, clip: Rect) {
        if bounds.intersection(clip).is_some() {
            self.overlay_quads.push(Quad {
                bounds,
                color,
                clip,
                radius: 0.0,
            });
        }
    }

    /// Writes text over the text of the window.
    pub fn push_overlay_text(&mut self, text: impl Into<String>, bounds: Rect, style: TextStyle) {
        let text = text.into();
        if !text.is_empty() && bounds.intersection(style.clip).is_some() {
            self.overlay_glyph_runs.push(GlyphRun {
                text,
                bounds,
                clip: style.clip,
                color: style.color,
                font_size: style.font_size,
                line_height: style.line_height,
                family: style.family,
                no_wrap: false,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangle_intersection_clips_all_edges() {
        assert_eq!(
            Rect::new(0.0, 0.0, 10.0, 10.0).intersection(Rect::new(5.0, -2.0, 10.0, 6.0)),
            Some(Rect::new(5.0, 0.0, 5.0, 4.0))
        );
    }

    #[test]
    fn scene_discards_fully_clipped_quads() {
        let mut scene = FrameScene::default();
        scene.push_quad(
            Rect::new(0.0, 0.0, 10.0, 10.0),
            Color::rgb(1.0, 0.0, 0.0),
            Rect::new(20.0, 20.0, 10.0, 10.0),
        );
        assert!(scene.quads.is_empty());
    }

    #[test]
    fn a_rectangle_knows_which_points_it_covers() {
        let rect = Rect::new(10.0, 20.0, 30.0, 40.0);
        assert!(rect.contains(Point { x: 10.0, y: 20.0 }));
        assert!(rect.contains(Point { x: 40.0, y: 60.0 }));
        assert!(!rect.contains(Point { x: 9.0, y: 20.0 }));
        assert!(!rect.contains(Point { x: 10.0, y: 61.0 }));
    }

    #[test]
    fn the_overlay_is_a_round_of_its_own() {
        let mut scene = FrameScene::default();
        let window = Rect::new(0.0, 0.0, 100.0, 100.0);
        scene.push_quad(
            Rect::new(0.0, 0.0, 10.0, 10.0),
            Color::rgb(1.0, 0.0, 0.0),
            window,
        );
        scene.push_overlay_quad(
            Rect::new(0.0, 0.0, 10.0, 10.0),
            Color::rgb(0.0, 1.0, 0.0),
            window,
        );
        // The two rounds are kept apart: the overlay is drawn after the text
        // of the window, and the window is not drawn after the overlay.
        assert_eq!(scene.quads.len(), 1);
        assert_eq!(scene.overlay_quads.len(), 1);
        assert_eq!(scene.quads[0].color, Color::rgb(1.0, 0.0, 0.0));
        assert_eq!(scene.overlay_quads[0].color, Color::rgb(0.0, 1.0, 0.0));
    }

    #[test]
    fn the_text_of_the_overlay_is_kept_apart_as_well() {
        let mut scene = FrameScene::default();
        let window = Rect::new(0.0, 0.0, 100.0, 100.0);
        let style = TextStyle {
            clip: window,
            color: Color::rgb(1.0, 1.0, 1.0),
            font_size: 12.0,
            line_height: 16.0,
            family: TextFamily::SansSerif,
        };
        scene.push_text("window", Rect::new(0.0, 0.0, 50.0, 16.0), style);
        scene.push_overlay_text("menu", Rect::new(0.0, 0.0, 50.0, 16.0), style);
        assert_eq!(scene.glyph_runs.len(), 1);
        assert_eq!(scene.glyph_runs[0].text, "window");
        assert_eq!(scene.overlay_glyph_runs.len(), 1);
        assert_eq!(scene.overlay_glyph_runs[0].text, "menu");
    }
}
