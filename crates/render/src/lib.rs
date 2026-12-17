mod budget;
mod codicons;
mod fault;
mod frame_stats;
mod gate;
mod gpu;
mod images;
mod scene;
mod schedule;

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::{borrow::Cow, collections::HashMap};

pub use budget::{Degradation, Ledger, Quotas, Use, device_megabytes};
use bytemuck::{Pod, Zeroable};
pub use codicons::the_names as icon_names;
pub use codicons::{codepoint_of as icon_codepoint, how_many_glyphs as icon_count};
pub use fault::{
    DeviceOutcome, MemoryOutcome, SchedulerOutcome, device_drill, memory_drill, scheduler_drill,
};
pub use frame_stats::{FrameStats, report_line};
pub use gate::{Limits, Verdict, judge as judge_the_frame_stats, judge_file};
use glyphon::{
    Attrs, Buffer, Cache, Color as TextColor, Family, FontSystem, Metrics, Resolution, Shaping,
    SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport,
};
pub use gpu::{AdapterChoice, GpuContext};
pub use images::{ImageLayer, TextureError, TextureRegistry};
pub use scene::{
    Color, FrameScene, GlyphRun, ImageId, ImageQuad, Point, Quad, Rect, Size, TextFamily,
    TextStyle, srgb_to_linear,
};
pub use schedule::{Budget, CancelToken, Decision, GpuScheduler, Layer};
use thiserror::Error;
use winit::{dpi::PhysicalSize, window::Window};

const RECT_SHADER: &str = include_str!("rect.wgsl");

/// The font the icons of the chrome are drawn with.
///
/// It is Codicons, the icon font of Visual Studio Code: the file sits next to
/// its license in `editor/assets/codicons`, and the codepoints the editor
/// uses are written down in the icons of the platform layer.
const ICON_FONT: &[u8] = include_bytes!("../../../assets/codicons/codicon.ttf");

/// The open-source editor font shipped with the application.
const JETBRAINS_MONO: &[u8] =
    include_bytes!("../../../assets/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf");

/// Font-family names offered by the settings page. An empty name means the
/// platform's default monospace font.
pub const EDITOR_FONT_FAMILIES: &[(&str, &str)] =
    &[("", "System Default"), ("JetBrains Mono", "JetBrains Mono")];

/// The name the icon font calls itself by.
const ICON_FAMILY: &str = "codicon";

#[derive(Debug, Error)]
pub enum RendererError {
    #[error("failed to create the GPU surface: {0}")]
    CreateSurface(#[from] wgpu::CreateSurfaceError),
    #[error("no compatible GPU adapter was found")]
    AdapterNotFound,
    #[error("failed to create the GPU device: {0}")]
    RequestDevice(#[from] wgpu::RequestDeviceError),
    #[error("the surface does not expose a supported texture format")]
    SurfaceFormatNotFound,
    /// The window has no size yet, so there is nothing to draw into.
    #[error("the window has no size yet")]
    NoSurface,
    #[error("failed to acquire the next surface texture: {0}")]
    Surface(#[from] wgpu::SurfaceError),
    #[error("failed to prepare the text atlas: {0}")]
    PrepareText(#[from] glyphon::PrepareError),
    #[error("failed to render text from the atlas: {0}")]
    RenderText(#[from] glyphon::RenderError),
    /// The device was lost: the driver gave it up.
    ///
    /// Everything on the device is gone — the buffers, the textures, the
    /// pipelines. The editor has to make a new device and draw again.
    #[error("the GPU device was lost: {reason}")]
    DeviceLost { reason: String },
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct QuadInstance {
    rect: [f32; 4],
    color: [f32; 4],
    clip: [f32; 4],
    viewport: [f32; 2],
    radius: f32,
    _padding: f32,
}

struct TextState {
    shaper: TextShaper,
    swash_cache: SwashCache,
    atlas: TextAtlas,
    viewport: Viewport,
    renderer: TextRenderer,
    /// The renderer of the things that are drawn over the text of the window.
    ///
    /// The text of the window is drawn in one round and the text that floats
    /// over it in another, so the two need a renderer each: a renderer holds
    /// the letters of one round only.
    overlay: TextRenderer,
}

/// Owns the resources of one window and consumes immutable `FrameScene`s.
pub struct Renderer {
    /// The device, queue and memory of the process.
    ///
    /// The context is shared by every window: the pipelines, the text atlas
    /// and the frame timing all use the same device, so the memory they take
    /// can be accounted for together.
    gpu: Arc<GpuContext>,
    /// The surface of this window, made from the instance of the context.
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// The present modes this surface offers, so a mode can be checked before
    /// it is asked for.
    present_modes: Vec<wgpu::PresentMode>,
    size: PhysicalSize<u32>,
    rect_pipeline: wgpu::RenderPipeline,
    quad_buffer: wgpu::Buffer,
    quad_capacity: usize,
    /// The buffer of the rectangles that are drawn over the text.
    overlay_quad_buffer: wgpu::Buffer,
    overlay_quad_capacity: usize,
    quad_instances: Vec<QuadInstance>,
    overlay_quad_instances: Vec<QuadInstance>,
    /// Whether the surface does the sRGB encoding itself.
    ///
    /// An sRGB surface takes linear colours and writes the colour of the
    /// screen; a surface of any other format takes what it is given. The
    /// colours of the theme are the colours of the screen, so the renderer has
    /// to know which of the two it is talking to.
    linear_colors: bool,
    text: TextState,
    /// The pictures of the window and the textures they name.
    images: ImageLayer,
    /// What may go on the device this frame.
    scheduler: Arc<Mutex<GpuScheduler>>,
    /// The GPU timing of this run, when `CODEWEAVER_FRAME_STATS` asked for it.
    ///
    /// The measurement waits for the GPU to finish a frame, so it is off by
    /// default: a frame must not wait.
    frame_stats: Option<FrameStats>,
    /// The targets a frame may be drawn into, besides the surface of the
    /// window.
    ///
    /// A target is a texture on the same device: the pixels of a frame that
    /// nobody is looking at yet (a picture that is about to be put in the
    /// window, a frame of a preview) do not need a surface of their own, but
    /// they do need the device.
    targets: Vec<OffscreenTarget>,
    /// The bytes the pictures took the last time they were counted.
    picture_bytes: u64,
}

/// A texture a frame may be drawn into, besides the surface of the window.
///
/// The target lives on the device of the window, so a frame that is drawn
/// into it uses the same pipelines, the same atlas of the glyphs and the same
/// memory as a frame that is drawn into the window.
pub struct OffscreenTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: PhysicalSize<u32>,
}

impl OffscreenTarget {
    /// The size of the target, in physical pixels.
    pub fn size(&self) -> PhysicalSize<u32> {
        self.size
    }

    /// The texture of the target, for the code that reads the pixels back.
    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    /// The view of the target, for the code that draws into it.
    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }
}

/// The measured shape of a run of text.
///
/// The renderer is the only place that knows how the text is actually shaped,
/// so the editor asks it where every character ends up instead of guessing
/// from a font size. Guessing is how a caret ends up between two characters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeasuredText {
    /// The x offset of every byte boundary, in logical pixels.
    ///
    /// The vector has one more entry than the text has bytes: the last entry
    /// is the width of the whole run. The bytes inside one character share
    /// the character's start offset.
    pub boundaries: Vec<f32>,
    /// The width of the run.
    pub width: f32,
}

impl MeasuredText {
    /// The x offset of a byte offset within the measured text.
    pub fn offset_at(&self, byte_offset: usize) -> f32 {
        self.boundaries
            .get(byte_offset)
            .copied()
            .unwrap_or(self.width)
    }
}

/// Measures text the way the renderer draws it.
///
/// Measuring needs the font system and the shaping, but no GPU. Keeping that
/// apart from the renderer means the measurements can be taken on their own —
/// by the benchmarks, and by anything that only needs to know where the
/// characters of a run of text are.
///
/// Shaping a line is the most expensive thing the editor does: a line of
/// thirty characters costs about as much as a frame is allowed to take. The
/// text on screen does not change from frame to frame, so every shaped run is
/// kept and reused.
pub struct TextShaper {
    font_system: FontSystem,
    shapes: ShapeCache,
    han_family: Option<&'static str>,
    monospace_family: Option<String>,
}

/// How many shaped runs are kept at the same time.
///
/// The editor only draws the lines that are on screen, so a few thousand
/// runs are more than enough. When the cache is full the run that has not
/// been used for the longest time is dropped.
const SHAPE_CACHE_CAPACITY: usize = 2048;

/// The key a shaped run is cached under.
///
/// The text is part of the key: two runs with the same text, size and family
/// are shaped the same way.
#[derive(Clone, PartialEq, Eq, Hash)]
struct ShapeKey {
    text: String,
    font_size: u32,
    line_height: u32,
    family: TextFamily,
    width: Option<u32>,
    height: Option<u32>,
}

/// A shaped run of text: the glyphs to draw and where the bytes are.
struct ShapedText {
    /// The buffer the glyphs are drawn from.
    buffer: Buffer,
    /// The x offset of every byte boundary, in the units the text was shaped
    /// at.
    boundaries: Vec<f32>,
    /// The width of the run.
    width: f32,
}

impl ShapedText {
    /// The buffer the glyphs are drawn from.
    fn buffer(&self) -> &Buffer {
        &self.buffer
    }
}

/// A handle to a shaped run in the cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShapeId(usize);

/// One entry of the shape cache.
struct CacheEntry {
    key: ShapeKey,
    shaped: ShapedText,
    /// When the entry was last used, so the oldest one can be dropped.
    used: u64,
}

/// The shaped runs the editor has already paid for.
struct ShapeCache {
    entries: Vec<Option<CacheEntry>>,
    index: HashMap<ShapeKey, usize>,
    free: Vec<usize>,
    clock: u64,
}

impl ShapeCache {
    fn new() -> Self {
        ShapeCache {
            entries: Vec::new(),
            index: HashMap::new(),
            free: Vec::new(),
            clock: 0,
        }
    }

    /// Returns the run for `key`, shaping it when it is not cached yet.
    fn get_or_shape(&mut self, key: ShapeKey, shape: impl FnOnce() -> ShapedText) -> ShapeId {
        self.clock += 1;
        let clock = self.clock;

        if let Some(&index) = self.index.get(&key) {
            if let Some(entry) = self.entries[index].as_mut() {
                entry.used = clock;
            }
            return ShapeId(index);
        }

        let shaped = shape();
        let index = match self.free.pop() {
            Some(index) => {
                self.entries[index] = Some(CacheEntry {
                    key: key.clone(),
                    shaped,
                    used: clock,
                });
                index
            }
            None => {
                if self.entries.len() >= SHAPE_CACHE_CAPACITY {
                    self.drop_the_oldest();
                }
                self.entries.push(Some(CacheEntry {
                    key: key.clone(),
                    shaped,
                    used: clock,
                }));
                self.entries.len() - 1
            }
        };
        self.index.insert(key, index);
        ShapeId(index)
    }

    /// The shaped run a handle points at.
    fn get(&self, id: ShapeId) -> &ShapedText {
        &self
            .entries
            .get(id.0)
            .and_then(|entry| entry.as_ref())
            .expect("the run was cached")
            .shaped
    }

    /// Drops the run that has not been used for the longest time.
    fn drop_the_oldest(&mut self) {
        let oldest = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| entry.as_ref().map(|entry| (entry.used, index)))
            .min_by_key(|(used, _)| *used)
            .map(|(_, index)| index);
        if let Some(index) = oldest
            && let Some(entry) = self.entries[index].take()
        {
            self.index.remove(&entry.key);
            self.free.push(index);
        }
    }
}

impl Default for TextShaper {
    fn default() -> Self {
        Self::new()
    }
}

impl TextShaper {
    pub fn new() -> Self {
        let mut font_system = FontSystem::new();
        // The icon font is not installed on the machine: it is part of the
        // editor, and it is loaded from memory every time the editor starts.
        font_system.db_mut().load_font_data(ICON_FONT.to_vec());
        font_system.db_mut().load_font_data(JETBRAINS_MONO.to_vec());
        let han_family = [
            "Microsoft YaHei",
            "Noto Sans CJK SC",
            "Noto Sans SC",
            "PingFang SC",
        ]
        .into_iter()
        .find(|name| {
            font_system
                .db()
                .faces()
                .any(|face| face.families.iter().any(|(family, _)| family == name))
        });
        TextShaper {
            font_system,
            shapes: ShapeCache::new(),
            han_family,
            monospace_family: None,
        }
    }

    /// Selects the concrete family used for editor and terminal text.
    pub fn set_monospace_family(&mut self, family: Option<&str>) {
        let family = family.filter(|name| !name.is_empty()).map(str::to_owned);
        if self.monospace_family != family {
            self.monospace_family = family;
            self.clear_cache();
        }
    }

    /// Measures a run of text at `font_size`.
    ///
    /// The measurement uses the same shaping path as the drawing, so a caret
    /// placed with these numbers lands exactly on the glyph.
    pub fn measure(&mut self, text: &str, font_size: f32, family: TextFamily) -> MeasuredText {
        // The line height only moves the text up and down; the horizontal
        // positions the caret needs do not depend on it.
        self.measure_line(text, font_size, font_size * 1.3, family)
    }

    /// Measures a run of text at the line height the drawing uses.
    ///
    /// The line height is part of the shape key, so measuring with the height
    /// of the row lets the drawing of that row reuse the shape.
    pub fn measure_line(
        &mut self,
        text: &str,
        font_size: f32,
        line_height: f32,
        family: TextFamily,
    ) -> MeasuredText {
        let key = ShapeKey {
            text: text.to_owned(),
            font_size: font_size.to_bits(),
            line_height: line_height.to_bits(),
            family,
            width: None,
            height: None,
        };
        let TextShaper {
            font_system,
            shapes,
            han_family,
            monospace_family,
        } = self;
        let id = shapes.get_or_shape(key, || {
            shape_text(
                font_system,
                text,
                font_size,
                line_height,
                family,
                *han_family,
                monospace_family.as_deref(),
                None,
                None,
            )
        });
        let shaped = shapes.get(id);
        MeasuredText {
            boundaries: shaped.boundaries.clone(),
            width: shaped.width,
        }
    }

    /// Drops every shaped run.
    ///
    /// The shapes are only wrong when the font or the size changes, and then
    /// all of them are wrong at once.
    pub fn clear_cache(&mut self) {
        self.shapes = ShapeCache::new();
    }

    /// Shapes a run of text the way the drawing does, and keeps it.
    ///
    /// The size of the run is part of the shape: the drawing gives a run a
    /// width so the renderer does not wrap the text a second time.
    pub fn shape(
        &mut self,
        text: &str,
        font_size: f32,
        line_height: f32,
        family: TextFamily,
        width: Option<f32>,
        height: Option<f32>,
    ) -> ShapeId {
        let key = ShapeKey {
            text: text.to_owned(),
            font_size: font_size.to_bits(),
            line_height: line_height.to_bits(),
            family,
            width: width.map(f32::to_bits),
            height: height.map(f32::to_bits),
        };
        let TextShaper {
            font_system,
            shapes,
            han_family,
            monospace_family,
        } = self;
        shapes.get_or_shape(key, || {
            shape_text(
                font_system,
                text,
                font_size,
                line_height,
                family,
                *han_family,
                monospace_family.as_deref(),
                width,
                height,
            )
        })
    }
}

/// Whether a character belongs to the CJK text that is drawn with the
/// preferred Han family.
///
/// The punctuation is part of this set on purpose: a Chinese paragraph has a
/// comma after nearly every clause. Leaving `，` and `。` outside would split
/// every clause into spans of its own, and the shaping would do a run per
/// clause instead of a run per paragraph.
fn is_han(ch: char) -> bool {
    matches!(ch as u32,
        0x2000..=0x206F   // general punctuation: … and —
        | 0x2E80..=0x2FFF // CJK radicals
        | 0x3000..=0x303F // CJK symbols and punctuation
        | 0x3040..=0x30FF // kana
        | 0x3400..=0x4DBF // extension A
        | 0x4E00..=0x9FFF // unified ideographs
        | 0xF900..=0xFAFF // compatibility ideographs
        | 0xFF00..=0xFFEF // halfwidth and fullwidth forms
        | 0x20000..=0x2EE5F // extensions B and later
        | 0x2F800..=0x2FA1F // compatibility supplement
        | 0x30000..=0x323AF // extensions G and later
    )
}

#[test]
fn common_han_glyphs_use_the_preferred_family_in_mixed_text() {
    let mut shaper = TextShaper::new();
    let Some(name) = shaper.han_family else {
        return;
    };
    let text = "A当前状态0已经包含";
    let shaped = shape_text(
        &mut shaper.font_system,
        text,
        14.0,
        22.0,
        TextFamily::Monospace,
        Some(name),
        None,
        None,
        None,
    );
    let mut han_count = 0;
    for run in shaped.buffer().layout_runs() {
        for glyph in run.glyphs {
            if text[glyph.start..].chars().next().is_some_and(is_han) {
                let face = shaper.font_system.db().face(glyph.font_id).unwrap();
                assert!(face.families.iter().any(|(family, _)| family == name));
                han_count += 1;
            }
        }
    }
    assert_eq!(han_count, 8);
}

#[test]
fn chinese_punctuation_uses_the_preferred_family_too() {
    let mut shaper = TextShaper::new();
    let Some(name) = shaper.han_family else {
        return;
    };
    let text = "很多时候，悲剧。";
    let shaped = shape_text(
        &mut shaper.font_system,
        text,
        14.0,
        22.0,
        TextFamily::Monospace,
        Some(name),
        None,
        None,
        None,
    );
    let mut count = 0;
    for run in shaped.buffer().layout_runs() {
        for glyph in run.glyphs {
            let face = shaper.font_system.db().face(glyph.font_id).unwrap();
            assert!(
                face.families.iter().any(|(family, _)| family == name),
                "the glyph at {} used another family",
                glyph.start
            );
            count += 1;
        }
    }
    assert_eq!(count, text.chars().count());
}

#[test]
fn measuring_a_row_at_its_line_height_reuses_the_shape_for_the_drawing() {
    let mut shaper = TextShaper::new();
    shaper.measure_line("abc", 14.0, 20.0, TextFamily::Monospace);
    let entries = shaper.shapes.index.len();
    let _ = shaper.shape(
        "abc",
        14.0,
        20.0,
        TextFamily::Monospace,
        None,
        None,
    );
    assert_eq!(shaper.shapes.index.len(), entries);
}

/// Shapes a run of text and works out where its byte boundaries are.
///
/// The eight arguments are what a shaping call needs: the font system, the
/// text, and the style and width it is shaped at.
#[allow(clippy::too_many_arguments)]
fn shape_text(
    font_system: &mut FontSystem,
    text: &str,
    font_size: f32,
    line_height: f32,
    family: TextFamily,
    han_family: Option<&str>,
    monospace_family: Option<&str>,
    width: Option<f32>,
    height: Option<f32>,
) -> ShapedText {
    let mut buffer = Buffer::new(font_system, Metrics::new(font_size, line_height));
    if let Some(width) = width {
        buffer.set_size(font_system, Some(width), height);
    }
    let attrs = Attrs::new().family(match family {
        TextFamily::SansSerif => Family::SansSerif,
        TextFamily::Monospace => monospace_family.map_or(Family::Monospace, Family::Name),
        TextFamily::Icon => Family::Name(ICON_FAMILY),
    });
    if let Some(name) =
        han_family.filter(|_| family == TextFamily::Monospace && text.chars().any(is_han))
    {
        let mut start = 0;
        let mut han = text.chars().next().is_some_and(is_han);
        let mut spans = Vec::new();
        let style = |han| {
            if han {
                attrs.clone().family(Family::Name(name))
            } else {
                attrs.clone()
            }
        };
        for (offset, ch) in text.char_indices() {
            if is_han(ch) != han {
                spans.push((&text[start..offset], style(han)));
                start = offset;
                han = !han;
            }
        }
        spans.push((&text[start..], style(han)));
        buffer.set_rich_text(font_system, spans, &attrs, Shaping::Advanced, None);
    } else {
        buffer.set_text(font_system, text, &attrs, Shaping::Advanced);
    }
    buffer.shape_until_scroll(font_system, false);

    // The x offset of the start of every character cluster.
    let mut marks: Vec<Option<f32>> = vec![None; text.len() + 1];
    let mut run_width: f32 = 0.0;
    for run in buffer.layout_runs() {
        for glyph in run.glyphs {
            if glyph.start < marks.len() {
                marks[glyph.start] = Some(glyph.x);
            }
        }
        // Every run of a line reports the width of the whole line, so the
        // runs are not added up: a line with two scripts has two runs, and
        // adding them would make the line twice as wide as it is.
        run_width = run_width.max(run.line_w);
    }
    if let Some(last) = marks.last_mut() {
        *last = Some(run_width);
    }

    // The bytes inside one character have no glyph of their own; they
    // share the character's start offset.
    let mut last = 0.0;
    let mut boundaries = Vec::with_capacity(marks.len());
    for mark in marks {
        let offset = match mark {
            Some(offset) => {
                last = offset;
                offset
            }
            None => last,
        };
        boundaries.push(offset);
    }

    ShapedText {
        buffer,
        boundaries,
        width: run_width,
    }
}

impl Renderer {
    /// Changes the font used by every monospace run in this window.
    pub fn set_editor_font_family(&mut self, family: Option<&str>) {
        self.text.shaper.set_monospace_family(family);
    }

    /// Measures the height of wrapped text before viewport clipping.
    pub fn wrapped_text_height(&mut self, text: &str, width: f32, style: TextStyle) -> f32 {
        let shaper = &mut self.text.shaper;
        let id = shaper.shape(
            text,
            style.font_size,
            style.line_height,
            style.family,
            Some(width),
            None,
        );
        shaper.shapes.get(id).buffer().layout_runs().count() as f32 * style.line_height
    }

    /// Measures a run of text the way the renderer would draw it.
    ///
    /// The measurement uses the same shaping path as the drawing, so a caret
    /// placed with these numbers lands exactly on the glyph.
    pub fn measure_text(&mut self, text: &str, font_size: f32, family: TextFamily) -> MeasuredText {
        self.text.shaper.measure(text, font_size, family)
    }

    /// Measures a run at the line height and scale the drawing uses.
    ///
    /// The shape is made at the physical size, and the offsets are brought
    /// back to logical pixels. The key is the one the drawing asks for, so the
    /// row is not shaped a second time when it is drawn.
    pub fn measure_text_with_line_height(
        &mut self,
        text: &str,
        font_size: f32,
        line_height: f32,
        family: TextFamily,
        scale: f32,
    ) -> MeasuredText {
        let mut measured = self.text.shaper.measure_line(
            text,
            font_size * scale,
            line_height * scale,
            family,
        );
        if scale != 1.0 && scale > 0.0 {
            for boundary in &mut measured.boundaries {
                *boundary /= scale;
            }
            measured.width /= scale;
        }
        measured
    }

    /// The textures the window can draw.
    ///
    /// A picture is uploaded here once and named by the scenes that show it;
    /// the registry owns the GPU memory and gives it back on `remove`.
    pub fn textures_mut(&mut self) -> &mut TextureRegistry {
        self.images.registry_mut()
    }

    /// Uploads a picture and names it.
    ///
    /// The picture is `width * height * 4` bytes of RGBA in the colour of the
    /// screen. The registry has a budget: a picture that does not fit gives
    /// back the ones that have not been drawn for a while, and a picture that
    /// is on screen is never one of them.
    ///
    /// This is the way the **platform** puts a picture of its own on the
    /// screen: the icon of an extension, for instance, is a picture the
    /// extension brought with it.
    pub fn insert_image(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<ImageId, images::TextureError> {
        let inserted = self.images.registry_mut().insert(
            &self.gpu.device,
            &self.gpu.queue,
            width,
            height,
            rgba,
        )?;
        Ok(inserted.id)
    }

    /// The mode the window presents with.
    pub fn present_mode(&self) -> wgpu::PresentMode {
        self.config.present_mode
    }

    /// What may go on the device this frame.
    ///
    /// The interactive and background layers of the editor ask this before
    /// they submit: an answer that can wait a frame is worth less than a
    /// frame that arrives on time.
    ///
    /// The scheduler is **shared**: the window draws on the device, and the
    /// work of the AI (the completion of a line, the index of a project) is
    /// asked about on threads of its own. One scheduler, so that the shares
    /// of the three layers are the shares of one device.
    pub fn scheduler(&self) -> Arc<Mutex<GpuScheduler>> {
        Arc::clone(&self.scheduler)
    }

    /// Asks whether a piece of work may go now.
    ///
    /// The submitter is the one that owns the work: the editor asks the
    /// scheduler, the scheduler says yes or no, and the owner does the work
    /// or waits for the next frame
    /// ([ADR-0012](../../docs/adr/0012-gpu-resource-model.md) §2).
    pub fn ask(&self, layer: Layer, cost_ms: f32) -> Decision {
        self.lock_the_scheduler().try_submit(layer, cost_ms)
    }

    /// The scheduler, with the lock on it.
    fn lock_the_scheduler(&self) -> std::sync::MutexGuard<'_, GpuScheduler> {
        self.scheduler
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// The memory of the device, split by what it is used for.
    pub fn ledger(&self) -> std::sync::MutexGuard<'_, Ledger> {
        self.gpu.ledger()
    }

    /// The quotas of the device.
    pub fn quotas(&self) -> Quotas {
        self.gpu.quotas()
    }

    /// The degradations that happened: a use of the memory that did not fit.
    pub fn degradations(&mut self) -> Vec<crate::budget::Degradation> {
        self.gpu.ledger_mut().take_degradations()
    }

    /// Changes how the window presents, if the surface offers the mode.
    ///
    /// What the user feels is decided here more than anywhere else: waiting
    /// for the screen adds up to a frame of delay, showing the newest frame
    /// as soon as it exists does not.
    pub fn set_present_mode(&mut self, mode: wgpu::PresentMode) -> bool {
        if !self.present_modes.contains(&mode) {
            return false;
        }
        if self.config.present_mode == mode {
            return true;
        }
        self.config.present_mode = mode;
        self.config.desired_maximum_frame_latency = if mode == wgpu::PresentMode::Fifo {
            2
        } else {
            1
        };
        self.surface.configure(&self.gpu.device, &self.config);
        true
    }

    /// Whether the device was lost, and what it said about it.
    ///
    /// The device is lost when the driver gives it up. Everything on it is
    /// gone then, and the editor cannot draw anything with it: the caller has
    /// to make a new device and draw again.
    pub fn device_is_lost(&self) -> bool {
        self.gpu.device_lost().is_some()
    }

    /// Why the device was lost, when it was.
    pub fn device_lost_reason(&self) -> Option<String> {
        self.gpu.device_lost()
    }

    /// Destroys the device on purpose.
    ///
    /// This is the fault the roadmap asks to survive
    /// ([GPU_AI_ROADMAP](../../docs/GPU_AI_ROADMAP.md) §2): a device that is
    /// lost **on purpose**. The device is really destroyed — not a flag, not a
    /// simulation — so the editor's own path is the one that hears about it:
    /// the callback of the device writes the reason down, and the editor
    /// makes another device and draws again.
    ///
    /// The drill ([`crate::device_drill`]) does the same thing without a
    /// window; this is the one the editor itself uses, so that the window
    /// can be part of the measurement.
    pub fn lose_the_device(&self) {
        // The editor is told at once that the device is gone: the frame that
        // comes after the loss must not touch a device that answers nothing.
        self.gpu.destroyed.store(true, Ordering::Relaxed);
        self.gpu.device.destroy();
    }

    /// Asks the device whether it is still there.
    ///
    /// The device says that it was lost through a callback, and the callback
    /// is called when the device is polled. Without this poll the editor
    /// would keep drawing into a device that answers nothing, and would
    /// never hear that the device was lost at all.
    ///
    /// The poll does not wait for anything: it only looks at what is already
    /// there.
    pub fn poll_the_device(&self) {
        let _ = self.gpu.device.poll(wgpu::PollType::Poll);
    }
}

impl Renderer {
    pub async fn new(gpu: Arc<GpuContext>, window: Arc<Window>) -> Result<Self, RendererError> {
        let size = window.inner_size();
        // The window has its own surface; the device and the memory are the
        // ones of the context, which every window shares.
        let surface = gpu.surface_for(window)?;

        let capabilities = surface.get_capabilities(&gpu.adapter);
        // The surface of the window keeps the sRGB encoding, so the hardware
        // turns what goes into it into the colour of the screen: the colours
        // that go in are the linear ones (see `Color::to_linear`), and what
        // comes out is the colour of the theme, to the bit.
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::is_srgb)
            .or_else(|| capabilities.formats.first().copied())
            .ok_or(RendererError::SurfaceFormatNotFound)?;
        let present = present_mode(&capabilities);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: present,
            alpha_mode: capabilities.alpha_modes[0],
            view_formats: vec![],
            // Two frames are what a window that is drawn only when something
            // changed wants: one in flight, one being shown. A mode that does
            // not wait for the screen gets one, so a keystroke is not queued
            // behind a frame that will never be seen.
            desired_maximum_frame_latency: if present == wgpu::PresentMode::Fifo {
                2
            } else {
                1
            },
        };
        surface.configure(&gpu.device, &config);

        let rect_pipeline = create_rect_pipeline(&gpu.device, format);
        let quad_capacity = 64;
        let quad_buffer = create_quad_buffer(&gpu.device, quad_capacity);
        let overlay_quad_buffer = create_quad_buffer(&gpu.device, quad_capacity);
        let cache = Cache::new(&gpu.device);
        let mut atlas = TextAtlas::new(&gpu.device, &gpu.queue, &cache, format);
        let viewport = Viewport::new(&gpu.device, &cache);
        let renderer = TextRenderer::new(
            &mut atlas,
            &gpu.device,
            wgpu::MultisampleState::default(),
            None,
        );
        // The letters of the overlay are drawn in another round, so they need
        // a renderer of their own. The atlas is shared: the letters of both
        // rounds live in the same texture.
        let overlay = TextRenderer::new(
            &mut atlas,
            &gpu.device,
            wgpu::MultisampleState::default(),
            None,
        );
        let text = TextState {
            shaper: TextShaper::new(),
            swash_cache: SwashCache::new(),
            atlas,
            viewport,
            renderer,
            overlay,
        };

        let frame_stats = FrameStats::new(&gpu.device, &gpu.queue, gpu.choice().name());
        let images = ImageLayer::with_limit(&gpu.device, format, gpu.quotas().images);
        let scheduler = Arc::new(Mutex::new(GpuScheduler::new(Budget::from_env())));

        Ok(Self {
            gpu,
            surface,
            config,
            present_modes: capabilities.present_modes.clone(),
            size,
            rect_pipeline,
            quad_buffer,
            quad_capacity,
            overlay_quad_buffer,
            overlay_quad_capacity: quad_capacity,
            quad_instances: Vec::new(),
            overlay_quad_instances: Vec::new(),
            linear_colors: format.is_srgb(),
            text,
            images,
            scheduler,
            frame_stats,
            targets: Vec::new(),
            picture_bytes: 0,
        })
    }

    /// Gives the surface the size the window has.
    ///
    /// A size the surface already has changes nothing: the buffers of the
    /// surface are not thrown away, and the frames that are on their way to
    /// the screen are not lost with them. A window is told about its size
    /// more than once, and every one of those times would cost a new set of
    /// buffers.
    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            return;
        }
        if size.width == self.size.width && size.height == self.size.height {
            return;
        }
        self.size = size;
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.gpu.device, &self.config);
    }

    pub fn logical_size(&self, scale_factor: f64) -> Size {
        Size::new(
            self.size.width as f32 / scale_factor as f32,
            self.size.height as f32 / scale_factor as f32,
        )
    }

    pub fn render(&mut self, scene: &FrameScene, scale_factor: f64) -> Result<(), RendererError> {
        if self.size.width == 0 || self.size.height == 0 {
            return Ok(());
        }
        // A device that was lost cannot draw anything: every resource on it is
        // gone. Saying so is better than drawing into a device that answers
        // nothing — the caller has to make a new one.
        if self.gpu.destroyed.load(Ordering::Relaxed) {
            return Err(RendererError::DeviceLost {
                reason: "the device was destroyed".to_owned(),
            });
        }
        if let Some(reason) = self.gpu.device_lost() {
            return Err(RendererError::DeviceLost { reason });
        }
        // A new frame: every layer gets its share of the device again.
        self.lock_the_scheduler().begin_frame();
        let scale = scale_factor as f32;
        let counts = self.prepare_the_frame(scene, scale)?;

        let output = match self.surface.get_current_texture() {
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                // The swap chain can become invalid even at the same size.
                self.surface.configure(&self.gpu.device, &self.config);
                self.surface.get_current_texture()?
            }
            result => result?,
        };
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.draw_into(scene, counts, &view)?;
        output.present();
        self.after_the_frame();
        Ok(())
    }

    /// Draws a frame into a texture of the device, without showing it.
    ///
    /// The frame is the frame of the window: the same scene, the same size,
    /// the same atlas of the glyphs. What is different is where the pixels
    /// go — into a texture that the caller may read back, upload into the
    /// registry of the pictures or keep for later — and that nobody waits
    /// for a screen to turn around.
    ///
    /// This is the **second target** of the device. The surface of the window
    /// is the first one; the AI and the pictures need a place of their own
    /// that does not fight the window for the swap chain.
    pub fn render_to_texture(
        &mut self,
        scene: &FrameScene,
        scale_factor: f64,
    ) -> Result<(), RendererError> {
        if self.size.width == 0 || self.size.height == 0 {
            return Err(RendererError::NoSurface);
        }
        if let Some(reason) = self.gpu.device_lost() {
            return Err(RendererError::DeviceLost { reason });
        }
        self.lock_the_scheduler().begin_frame();
        let scale = scale_factor as f32;
        let counts = self.prepare_the_frame(scene, scale)?;
        // The view is copied out of the target: the target belongs to the
        // renderer, and the borrow of it must not last into the drawing.
        let view = self.target_for_the_frame().view().clone();
        self.draw_into(scene, counts, &view)?;
        self.after_the_frame();
        Ok(())
    }

    /// The target a frame that is not shown is drawn into.
    ///
    /// The target is made once and kept: a texture that is made again for
    /// every frame would cost a new allocation every frame, and the memory
    /// of the target is part of the budget of the device.
    fn target_for_the_frame(&mut self) -> &OffscreenTarget {
        let size = self.size;
        let format = self.config.format;
        if self.targets.is_empty() {
            let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("codeweaver-offscreen"),
                size: wgpu::Extent3d {
                    width: size.width,
                    height: size.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.targets.push(OffscreenTarget {
                texture,
                view,
                size,
            });
        }
        self.targets.first().expect("the target was just made")
    }

    /// The target of the frames that are not shown, when there is one.
    pub fn offscreen_target(&self) -> Option<&OffscreenTarget> {
        self.targets.first()
    }

    /// The device of the window.
    pub fn device(&self) -> &wgpu::Device {
        &self.gpu.device
    }

    /// The queue of the window.
    pub fn queue(&self) -> &wgpu::Queue {
        &self.gpu.queue
    }

    /// Everything a frame needs before it is drawn: the rectangles, the text
    /// and the pictures.
    fn prepare_the_frame(
        &mut self,
        scene: &FrameScene,
        scale: f32,
    ) -> Result<(u32, u32), RendererError> {
        let instances = &mut self.quad_instances;
        instances.clear();
        instances.reserve(scene.quads.len() + 1);
        // The ground of the window is a rectangle of its own, and it is drawn
        // before everything else.
        if let Some(ground) = ground_quad(scene.clear, scale, self.size, self.linear_colors) {
            instances.push(ground);
        }
        instances.extend(
            scene
                .quads
                .iter()
                .filter_map(|quad| quad_instance(quad, scale, self.size, self.linear_colors)),
        );
        let overlay_instances = &mut self.overlay_quad_instances;
        overlay_instances.clear();
        overlay_instances.reserve(scene.overlay_quads.len());
        overlay_instances.extend(
            scene
                .overlay_quads
                .iter()
                .filter_map(|quad| quad_instance(quad, scale, self.size, self.linear_colors)),
        );
        let quad_count = instances.len() as u32;
        let overlay_quad_count = overlay_instances.len() as u32;
        upload_quads(
            &self.gpu.device,
            &self.gpu.queue,
            instances,
            &mut self.quad_buffer,
            &mut self.quad_capacity,
        );
        upload_quads(
            &self.gpu.device,
            &self.gpu.queue,
            overlay_instances,
            &mut self.overlay_quad_buffer,
            &mut self.overlay_quad_capacity,
        );
        self.prepare_text(scene, scale)?;
        self.images.prepare(
            &self.gpu.device,
            &self.gpu.queue,
            &scene.images,
            scale,
            (self.size.width, self.size.height),
        );
        Ok((quad_count, overlay_quad_count))
    }

    /// Draws the prepared frame into the view it is given.
    fn draw_into(
        &mut self,
        scene: &FrameScene,
        counts: (u32, u32),
        view: &wgpu::TextureView,
    ) -> Result<(), RendererError> {
        let (quad_count, overlay_quad_count) = counts;
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("codeweaver-frame-encoder"),
            });
        // The pass carries the two timestamps when the run asked for frame
        // timing. They are written by the GPU, so they do not cost the frame
        // anything beyond the queries themselves.
        let timestamp_writes = self.frame_stats.as_ref().map(|stats| stats.writes());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("codeweaver-scene-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(scene.clear.into()),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes,
                occlusion_query_set: None,
            });
            if quad_count != 0 {
                pass.set_pipeline(&self.rect_pipeline);
                pass.set_vertex_buffer(0, self.quad_buffer.slice(..));
                pass.draw(0..6, 0..quad_count);
            }
            // The pictures sit between the rectangles and the text: a preview
            // is under the chrome that frames it, and under the words that
            // name it.
            self.images.draw(&mut pass);
            self.text
                .renderer
                .render(&self.text.atlas, &self.text.viewport, &mut pass)?;
            // The rectangles that float over the window are drawn after its
            // text: a menu that opens over the file tree covers the tree, and
            // not the other way round.
            if overlay_quad_count != 0 {
                pass.set_pipeline(&self.rect_pipeline);
                pass.set_vertex_buffer(0, self.overlay_quad_buffer.slice(..));
                pass.draw(0..6, 0..overlay_quad_count);
            }
            // The text of those rectangles is drawn last of all.
            self.text
                .overlay
                .render(&self.text.atlas, &self.text.viewport, &mut pass)?;
        }
        // The resolve of the pass's timestamps goes out with the pass: a
        // timestamp is only readable on the queue that wrote it.
        if let Some(stats) = &self.frame_stats {
            stats.encode(&mut encoder);
        }
        self.gpu.queue.submit([encoder.finish()]);
        Ok(())
    }

    /// What is done after a frame has gone out.
    fn after_the_frame(&mut self) {
        let gpu_ms = self
            .frame_stats
            .as_mut()
            .and_then(|stats| stats.after_submit(&self.gpu.device));
        if let Some(gpu_ms) = gpu_ms {
            // The frame's own share is charged to the real-time layer. It is
            // never deferred — a frame that is late is a stutter — but going
            // over the budget is counted for the regression checks.
            self.lock_the_scheduler()
                .try_submit(Layer::Realtime, gpu_ms);
        }
        self.text.atlas.trim();
        self.count_the_pictures();
    }

    /// Counts the pictures against the quota of the pictures.
    ///
    /// The registry of the pictures holds the truth about how much memory they
    /// take; the ledger holds the truth about how much of the device there
    /// is. The two are told the difference, so that the ledger knows what the
    /// window is holding.
    fn count_the_pictures(&mut self) {
        let used = self.images.registry().used_bytes();
        let counted = self.picture_bytes;
        if used == counted {
            return;
        }
        if used > counted {
            let _ = self
                .gpu
                .ledger_mut()
                .charge(Use::Images, used - counted, "the pictures");
        } else {
            self.gpu.ledger_mut().release(Use::Images, counted - used);
        }
        self.picture_bytes = used;
    }

    fn prepare_text(&mut self, scene: &FrameScene, scale: f32) -> Result<(), RendererError> {
        self.text.viewport.update(
            &self.gpu.queue,
            Resolution {
                width: self.size.width,
                height: self.size.height,
            },
        );

        // Every run is shaped once and then kept: the text on screen does not
        // change from frame to frame, and shaping a line is the most
        // expensive thing the editor does.
        let mut ids = Vec::with_capacity(scene.glyph_runs.len());
        for run in &scene.glyph_runs {
            let width = (!run.no_wrap).then_some(run.bounds.size.width * scale);
            let height = (!run.no_wrap).then_some(run.bounds.size.height * scale);
            ids.push(self.text.shaper.shape(
                &run.text,
                run.font_size * scale,
                run.line_height * scale,
                run.family,
                width,
                height,
            ));
        }
        let mut overlay_ids = Vec::with_capacity(scene.overlay_glyph_runs.len());
        for run in &scene.overlay_glyph_runs {
            let width = (!run.no_wrap).then_some(run.bounds.size.width * scale);
            let height = (!run.no_wrap).then_some(run.bounds.size.height * scale);
            overlay_ids.push(self.text.shaper.shape(
                &run.text,
                run.font_size * scale,
                run.line_height * scale,
                run.family,
                width,
                height,
            ));
        }

        let TextState {
            shaper,
            swash_cache,
            atlas,
            viewport,
            renderer,
            overlay,
        } = &mut self.text;
        let TextShaper {
            font_system,
            shapes,
            ..
        } = shaper;
        let areas: Vec<_> = scene
            .glyph_runs
            .iter()
            .zip(&ids)
            .map(|(run, id)| TextArea {
                buffer: shapes.get(*id).buffer(),
                left: run.bounds.origin.x * scale,
                top: run.bounds.origin.y * scale,
                scale: 1.0,
                bounds: TextBounds {
                    left: (run.clip.origin.x * scale) as i32,
                    top: (run.clip.origin.y * scale) as i32,
                    right: (run.clip.max_x() * scale) as i32,
                    bottom: (run.clip.max_y() * scale) as i32,
                },
                default_color: TextColor::rgba(
                    (run.color.r * 255.0) as u8,
                    (run.color.g * 255.0) as u8,
                    (run.color.b * 255.0) as u8,
                    (run.color.a * 255.0) as u8,
                ),
                custom_glyphs: &[],
            })
            .collect();
        let overlay_areas: Vec<_> = scene
            .overlay_glyph_runs
            .iter()
            .zip(&overlay_ids)
            .map(|(run, id)| TextArea {
                buffer: shapes.get(*id).buffer(),
                left: run.bounds.origin.x * scale,
                top: run.bounds.origin.y * scale,
                scale: 1.0,
                bounds: TextBounds {
                    left: (run.clip.origin.x * scale) as i32,
                    top: (run.clip.origin.y * scale) as i32,
                    right: (run.clip.max_x() * scale) as i32,
                    bottom: (run.clip.max_y() * scale) as i32,
                },
                default_color: TextColor::rgba(
                    (run.color.r * 255.0) as u8,
                    (run.color.g * 255.0) as u8,
                    (run.color.b * 255.0) as u8,
                    (run.color.a * 255.0) as u8,
                ),
                custom_glyphs: &[],
            })
            .collect();
        renderer.prepare(
            &self.gpu.device,
            &self.gpu.queue,
            font_system,
            atlas,
            viewport,
            areas,
            swash_cache,
        )?;
        // The letters of the overlay are prepared before the window is drawn:
        // the atlas is written to, and a texture that is written to cannot be
        // read in the same pass.
        overlay.prepare(
            &self.gpu.device,
            &self.gpu.queue,
            font_system,
            atlas,
            viewport,
            overlay_areas,
            swash_cache,
        )?;
        Ok(())
    }
}

/// Puts the rectangles of one round into the buffer of that round.
fn upload_quads(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    instances: &[QuadInstance],
    buffer: &mut wgpu::Buffer,
    capacity: &mut usize,
) {
    if instances.len() > *capacity {
        *capacity = instances.len().next_power_of_two();
        *buffer = create_quad_buffer(device, *capacity);
    }
    if !instances.is_empty() {
        queue.write_buffer(buffer, 0, bytemuck::cast_slice(instances));
    }
}

/// The rectangle that covers the whole window with the colour of the ground.
///
/// The window is cleared before it is drawn, and the backends do not write
/// that colour in one way: one writes it as it is, the other turns it into
/// the colour of the screen first. The ground of the window is therefore a
/// rectangle like every other, and it comes out the same on every backend.
fn ground_quad(
    clear: Color,
    scale: f32,
    viewport: PhysicalSize<u32>,
    linear_colors: bool,
) -> Option<QuadInstance> {
    let bounds = Rect::new(
        0.0,
        0.0,
        viewport.width as f32 / scale,
        viewport.height as f32 / scale,
    );
    quad_instance(
        &Quad {
            bounds,
            color: clear,
            clip: bounds,
            radius: 0.0,
        },
        scale,
        viewport,
        linear_colors,
    )
}

fn quad_instance(
    quad: &Quad,
    scale: f32,
    viewport: PhysicalSize<u32>,
    linear_colors: bool,
) -> Option<QuadInstance> {
    let viewport_size = [viewport.width as f32, viewport.height as f32];
    let clip = quad.clip.intersection(Rect::new(
        0.0,
        0.0,
        viewport.width as f32 / scale,
        viewport.height as f32 / scale,
    ))?;
    Some(QuadInstance {
        rect: [
            quad.bounds.origin.x * scale,
            quad.bounds.origin.y * scale,
            quad.bounds.size.width * scale,
            quad.bounds.size.height * scale,
        ],
        // The colour of the block goes into the surface in the linear space
        // when the surface keeps the sRGB encoding: the hardware turns the
        // linear colour back into the colour of the theme when it writes it
        // out. A surface that is not sRGB writes what it is given, so the
        // colour of the theme goes in as it is.
        color: if linear_colors {
            quad.color.to_linear().into()
        } else {
            quad.color.into()
        },
        clip: [
            clip.origin.x * scale,
            clip.origin.y * scale,
            clip.max_x() * scale,
            clip.max_y() * scale,
        ],
        viewport: viewport_size,
        radius: quad.radius * scale,
        _padding: 0.0,
    })
}

/// The environment variable that asks for a present mode.
pub const PRESENT_MODE_VARIABLE: &str = "CODEWEAVER_PRESENT_MODE";

/// The present mode a run asked for, or the one that waits for the screen.
///
/// `fifo` tears nothing and locks a frame to the refresh; `mailbox` shows the
/// newest frame without waiting for the screen; `immediate` may tear but never
/// queues. The waiting mode is the default, and a mode the surface does not
/// offer is not used: asking for it would fail to configure the surface.
fn present_mode(capabilities: &wgpu::SurfaceCapabilities) -> wgpu::PresentMode {
    let asked = mobius_env::text(PRESENT_MODE_VARIABLE);
    let wanted = asked
        .as_deref()
        .and_then(parse_present_mode)
        .unwrap_or(wgpu::PresentMode::Fifo);
    if capabilities.present_modes.contains(&wanted) {
        wanted
    } else {
        wgpu::PresentMode::Fifo
    }
}

/// The present mode a name stands for.
fn parse_present_mode(name: &str) -> Option<wgpu::PresentMode> {
    match name.trim().to_ascii_lowercase().as_str() {
        "fifo" => Some(wgpu::PresentMode::Fifo),
        "mailbox" => Some(wgpu::PresentMode::Mailbox),
        "immediate" => Some(wgpu::PresentMode::Immediate),
        _ => None,
    }
}

fn create_quad_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("codeweaver-quad-instances"),
        size: (capacity * std::mem::size_of::<QuadInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn create_rect_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("codeweaver-rect-shader"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(RECT_SHADER)),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("codeweaver-rect-pipeline-layout"),
        bind_group_layouts: &[],
        push_constant_ranges: &[],
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("codeweaver-rect-pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<QuadInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x2, 4 => Float32
                ],
            }],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT_SIZE: f32 = 16.0;

    #[test]
    fn a_present_mode_is_named_in_any_case() {
        assert_eq!(parse_present_mode("FIFO"), Some(wgpu::PresentMode::Fifo));
        assert_eq!(
            parse_present_mode(" mailbox "),
            Some(wgpu::PresentMode::Mailbox)
        );
        assert_eq!(
            parse_present_mode("immediate"),
            Some(wgpu::PresentMode::Immediate)
        );
        // A name that is not a mode is not silently turned into one.
        assert_eq!(parse_present_mode("vsync"), None);
    }

    /// The way the hardware turns a linear colour back into the colour of the
    /// screen.
    fn to_srgb(value: f32) -> f32 {
        if value <= 0.0031308 {
            value * 12.92
        } else {
            1.055 * value.powf(1.0 / 2.4) - 0.055
        }
    }

    #[test]
    fn the_colour_of_a_theme_is_the_colour_on_the_screen() {
        // The ground of the document of VS Code: #1F1F1F.
        let theme = Color::rgb(31.0 / 255.0, 31.0 / 255.0, 31.0 / 255.0);
        let linear = theme.to_linear();
        // The hardware writes the linear colour into the sRGB surface of the
        // window: what the person sees is the colour of the theme, and not a
        // colour that is brighter than it.
        assert!((to_srgb(linear.r) - theme.r).abs() < 0.0001);
        assert!((to_srgb(linear.g) - theme.g).abs() < 0.0001);
        assert!((to_srgb(linear.b) - theme.b).abs() < 0.0001);
    }

    #[test]
    fn the_letters_and_the_blocks_of_colour_are_of_one_colour() {
        // The text of the window is put through the same curve by the
        // renderer of the letters, so a letter and the block behind it are of
        // one colour.
        let theme = Color::rgb(204.0 / 255.0, 204.0 / 255.0, 204.0 / 255.0);
        let linear = theme.to_linear();
        assert!((to_srgb(linear.r) - 204.0 / 255.0).abs() < 0.0001);
    }

    #[test]
    fn the_colour_of_a_block_goes_into_the_surface_in_the_linear_space() {
        let quad = Quad {
            bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
            color: Color::rgb(0.5, 0.25, 1.0),
            clip: Rect::new(0.0, 0.0, 10.0, 10.0),
            radius: 0.0,
        };
        let instance = quad_instance(&quad, 1.0, PhysicalSize::new(10, 10), true)
            .expect("the rectangle is on the screen");
        assert!((instance.color[0] - 0.21404114).abs() < 0.0001);
        assert!((instance.color[1] - 0.05087638).abs() < 0.0001);
        assert!((instance.color[2] - 1.0).abs() < 0.0001);
        assert!((instance.color[3] - 1.0).abs() < 0.0001);
    }

    #[test]
    fn a_surface_that_is_not_srgb_gets_the_colour_of_the_theme() {
        // Nothing converts the colour on the way to a surface of that kind, so
        // the colour that goes in has to be the colour of the screen already.
        let quad = Quad {
            bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
            color: Color::rgb(0.5, 0.25, 1.0),
            clip: Rect::new(0.0, 0.0, 10.0, 10.0),
            radius: 0.0,
        };
        let instance = quad_instance(&quad, 1.0, PhysicalSize::new(10, 10), false)
            .expect("the rectangle is on the screen");
        assert!((instance.color[0] - 0.5).abs() < 0.0001);
        assert!((instance.color[1] - 0.25).abs() < 0.0001);
        assert!((instance.color[2] - 1.0).abs() < 0.0001);
    }

    #[test]
    fn the_ground_of_the_window_covers_the_whole_window() {
        let ground = ground_quad(
            Color::rgb(0.047, 0.055, 0.071),
            2.0,
            PhysicalSize::new(800, 600),
            true,
        )
        .expect("the ground is on the screen");
        // The window is 800 by 600 pixels, and the screen is twice as dense.
        assert_eq!(ground.rect, [0.0, 0.0, 800.0, 600.0]);
        assert_eq!(ground.clip, [0.0, 0.0, 800.0, 600.0]);
    }

    #[test]
    fn the_width_of_a_line_is_the_sum_of_its_characters() {
        let mut shaper = TextShaper::new();
        // A line with two scripts is shaped as more than one run, and every
        // run of a line reports the width of the whole line. Adding the runs
        // up would make the line twice as wide as it is.
        let text = "abc 中文";
        let measured = shaper.measure(text, FONT_SIZE, TextFamily::Monospace);
        let mut characters = 0.0;
        for character in text.chars() {
            characters += shaper
                .measure(&character.to_string(), FONT_SIZE, TextFamily::Monospace)
                .width;
        }
        assert!(
            (measured.width - characters).abs() < 0.5,
            "the line is {} wide, its characters are {characters} wide",
            measured.width
        );
    }

    #[test]
    fn a_measured_line_reports_where_every_byte_is() {
        let mut shaper = TextShaper::new();
        let measured = shaper.measure("abc", FONT_SIZE, TextFamily::Monospace);
        // One more boundary than the text has bytes.
        assert_eq!(measured.boundaries.len(), 4);
        assert_eq!(measured.boundaries[0], 0.0);
        assert!(measured.boundaries[3] > measured.boundaries[2]);
        assert!((measured.boundaries[3] - measured.width).abs() < 0.001);
    }

    #[test]
    fn the_bytes_of_one_character_share_its_start_offset() {
        let mut shaper = TextShaper::new();
        let measured = shaper.measure("中", FONT_SIZE, TextFamily::Monospace);
        // "中" is three bytes.
        assert_eq!(measured.boundaries.len(), 4);
        assert_eq!(measured.boundaries[0], 0.0);
        assert_eq!(measured.boundaries[1], 0.0);
        assert_eq!(measured.boundaries[2], 0.0);
        assert!(measured.boundaries[3] > 0.0);
    }

    #[test]
    fn the_bundled_editor_font_can_be_selected_without_system_installation() {
        let mut shaper = TextShaper::new();
        shaper.set_monospace_family(Some("JetBrains Mono"));
        let id = shaper.shape(
            "editor",
            FONT_SIZE,
            FONT_SIZE * 1.3,
            TextFamily::Monospace,
            None,
            None,
        );
        let font_ids: Vec<_> = shaper
            .shapes
            .get(id)
            .buffer()
            .layout_runs()
            .flat_map(|run| run.glyphs.iter().map(|glyph| glyph.font_id))
            .collect();
        assert!(!font_ids.is_empty());
        assert!(font_ids.iter().all(|id| {
            shaper.font_system.db().face(*id).is_some_and(|face| {
                face.families
                    .iter()
                    .any(|(family, _)| family == "JetBrains Mono")
            })
        }));
    }

    #[test]
    fn a_measured_line_does_not_change_when_it_is_measured_again() {
        let mut shaper = TextShaper::new();
        let first = shaper.measure("abc", FONT_SIZE, TextFamily::Monospace);
        let second = shaper.measure("abc", FONT_SIZE, TextFamily::Monospace);
        assert_eq!(first, second);
    }

    #[test]
    fn an_empty_line_has_no_width() {
        let mut shaper = TextShaper::new();
        let measured = shaper.measure("", FONT_SIZE, TextFamily::Monospace);
        assert_eq!(measured.width, 0.0);
        assert_eq!(measured.boundaries, vec![0.0]);
    }

    #[test]
    fn an_icon_is_one_em_wide_on_the_icon_font() {
        let mut shaper = TextShaper::new();
        // The codepoint the platform layer draws the search lens with. The
        // font of the icons is part of the editor, and its glyphs are one em
        // wide: a glyph that does not come out that wide means the font did
        // not load and the text font answered instead.
        let measured = shaper.measure("\u{ea6d}", FONT_SIZE, TextFamily::Icon);
        assert!(
            (measured.width - FONT_SIZE).abs() < 0.5,
            "the icon is {} wide, the em is {FONT_SIZE}",
            measured.width
        );
    }

    #[test]
    fn every_icon_of_the_chrome_has_a_glyph_in_the_font() {
        let mut shaper = TextShaper::new();
        // A glyph that is not in the font still has an advance in the
        // fallback face, so the width is what tells them apart: every glyph
        // of the icon font is exactly one em wide.
        for glyph in [
            '\u{eaf0}', '\u{ea6d}', '\u{ea68}', '\u{eb91}', '\u{eae6}', '\u{eae9}', '\u{eb51}',
            '\u{ec5e}', '\u{eaea}', '\u{eb57}', '\u{ea7b}', '\u{ebf3}', '\u{eab4}', '\u{eab6}',
            '\u{eab7}', '\u{eab5}',
        ] {
            let measured = shaper.measure(&glyph.to_string(), FONT_SIZE, TextFamily::Icon);
            assert!(
                (measured.width - FONT_SIZE).abs() < 0.5,
                "glyph {glyph:?} is {} wide, the em is {FONT_SIZE}",
                measured.width
            );
        }
    }
}
