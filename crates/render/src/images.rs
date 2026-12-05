//! The layer the pictures of a window are drawn in.
//!
//! [ADR-0012](../../docs/adr/0012-gpu-resource-model.md) makes the window able
//! to show what other parts of the editor produce: a preview of a picture, a
//! frame of a video, the output of a 3D viewport. Until this module existed a
//! frame could only hold rectangles and text, so none of those could reach the
//! screen at all.
//!
//! The split is deliberate: a [`FrameScene`](crate::FrameScene) names a texture
//! by [`ImageId`](crate::ImageId) and knows nothing about the GPU, while
//! [`TextureRegistry`] owns the textures and their bind groups. A scene can be
//! built on any thread that has the data, and thrown away without touching the
//! GPU.
//!
//! Pictures are drawn after the rectangles and before the text, so a preview
//! sits under the chrome that frames it.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};

use crate::scene::{ImageId, ImageQuad, Rect};

const IMAGE_SHADER: &str = include_str!("images.wgsl");

/// The format the registry stores pictures in.
///
/// sRGB, so a picture that is already in the colour of the screen is written
/// into it unchanged, and the sampler hands the shader linear colour the way
/// the surface expects it.
const IMAGE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// One picture, in the layout the vertex buffer declares.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ImageInstance {
    rect: [f32; 4],
    clip: [f32; 4],
    viewport: [f32; 2],
    _padding: [f32; 2],
}

/// One texture and the bind group that lets a shader sample it.
struct Picture {
    /// Held so the texture outlives the view the bind group points at.
    _texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    /// How much memory the texture takes, in bytes.
    bytes: u64,
    /// The frame this picture was last drawn in.
    last_used: u64,
}

/// What one upload cost, and what it had to give up.
pub struct Inserted {
    pub id: ImageId,
    /// The pictures that were given back to make room. A caller that still
    /// holds one of these names knows its picture is gone, and can say so.
    pub evicted: Vec<ImageId>,
}

/// Why a picture could not be uploaded.
#[derive(Debug, PartialEq, Eq)]
pub enum TextureError {
    /// The pictures that are not in use this frame were not enough.
    OverBudget {
        /// The bytes the new picture needs.
        requested: u64,
        /// The bytes the registry already holds.
        used: u64,
        /// The bytes the registry may hold.
        limit: u64,
    },
}

/// How many frames a picture has to go unused before it may be given back.
///
/// Two frames, because a picture that was drawn in the last frame is very
/// likely to be drawn in this one: evicting it would make a preview flicker
/// while it is being looked at.
const COLD_FRAMES: u64 = 2;

/// The textures a window can draw, named by [`ImageId`].
pub struct TextureRegistry {
    next: u64,
    pictures: HashMap<ImageId, Picture>,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// The bytes the pictures take.
    used: u64,
    /// The bytes they may take.
    limit: u64,
    /// The frame the layer is drawing.
    frame: u64,
}

impl TextureRegistry {
    /// A registry with the default budget.
    pub fn new(device: &wgpu::Device) -> Self {
        Self::with_limit(device, budget())
    }

    /// A registry with the budget the caller was given.
    ///
    /// The budget comes from the ledger of the device
    /// ([ADR-0012](../../docs/adr/0012-gpu-resource-model.md) §3), so the
    /// pictures and the glyphs are counted against the same memory.
    pub fn with_limit(device: &wgpu::Device, limit: u64) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("codeweaver-image-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("codeweaver-image-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        Self {
            next: 1,
            pictures: HashMap::new(),
            layout,
            sampler,
            used: 0,
            limit,
            frame: 0,
        }
    }

    /// Uploads a picture and names it.
    ///
    /// `rgba` is `width * height * 4` bytes in the colour of the screen. The
    /// caller owns the size: a mismatch is a programming error, and it is
    /// reported as one rather than drawn as a stretched or truncated picture.
    ///
    /// The registry has a budget, and a picture that does not fit gives back
    /// the ones that have not been drawn for a while. A picture that is on
    /// screen is never one of them.
    pub fn insert(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<Inserted, TextureError> {
        let expected = width as usize * height as usize * 4;
        assert_eq!(
            rgba.len(),
            expected,
            "a {width}x{height} picture is {expected} bytes of RGBA, not {}",
            rgba.len()
        );
        let bytes = expected as u64;
        let evicted = self.make_room(bytes)?;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("codeweaver-image"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: IMAGE_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("codeweaver-image"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let id = ImageId(self.next);
        self.next += 1;
        self.used += bytes;
        self.pictures.insert(
            id,
            Picture {
                _texture: texture,
                bind_group,
                bytes,
                last_used: self.frame,
            },
        );
        Ok(Inserted { id, evicted })
    }

    /// Gives back the pictures that have not been drawn for a while, until
    /// `needed` more bytes fit.
    ///
    /// A picture that is on screen is never given back: its name is in the
    /// scene the layer is about to draw, and dropping it would blank a preview
    /// the user is looking at. When the cold pictures are not enough, the
    /// upload is refused instead — the caller knows what it can live without,
    /// and the registry does not.
    fn make_room(&mut self, needed: u64) -> Result<Vec<ImageId>, TextureError> {
        if self.used + needed <= self.limit {
            return Ok(Vec::new());
        }
        let candidates: Vec<(ImageId, u64, u64)> = self
            .pictures
            .iter()
            .filter(|(_, picture)| picture.last_used + COLD_FRAMES <= self.frame)
            .map(|(id, picture)| (*id, picture.bytes, picture.last_used))
            .collect();
        let chosen = evictions_to_make_room(candidates, needed, self.used, self.limit).ok_or(
            TextureError::OverBudget {
                requested: needed,
                used: self.used,
                limit: self.limit,
            },
        )?;
        for id in &chosen {
            if let Some(picture) = self.pictures.remove(id) {
                self.used -= picture.bytes;
            }
        }
        Ok(chosen)
    }

    /// Starts a frame: the pictures drawn from here on are the ones in use.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }

    /// Says a picture was drawn this frame, so it is not given back yet.
    pub fn touch(&mut self, id: ImageId) {
        if let Some(picture) = self.pictures.get_mut(&id) {
            picture.last_used = self.frame;
        }
    }

    /// Whether the registry knows this name.
    pub fn contains(&self, id: ImageId) -> bool {
        self.pictures.contains_key(&id)
    }

    /// The bytes the pictures take.
    pub fn used_bytes(&self) -> u64 {
        self.used
    }

    /// The bytes the pictures may take.
    pub fn limit_bytes(&self) -> u64 {
        self.limit
    }

    /// Changes the budget. Taking it below what is used does not drop
    /// anything: the next upload makes the room.
    pub fn set_limit(&mut self, bytes: u64) {
        self.limit = bytes;
    }

    /// Forgets a picture and gives its memory back.
    pub fn remove(&mut self, id: ImageId) -> bool {
        match self.pictures.remove(&id) {
            Some(picture) => {
                self.used -= picture.bytes;
                true
            }
            None => false,
        }
    }

    pub fn len(&self) -> usize {
        self.pictures.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pictures.is_empty()
    }

    fn bind_group(&self, id: ImageId) -> Option<&wgpu::BindGroup> {
        self.pictures.get(&id).map(|picture| &picture.bind_group)
    }
}

/// The pictures to give back so that `needed` more bytes fit.
///
/// The coldest picture goes first. An empty list means nothing has to go;
/// `None` means even giving back all of them would not be enough, and the
/// upload should be refused rather than drawn with less than it asked for.
fn evictions_to_make_room(
    mut candidates: Vec<(ImageId, u64, u64)>,
    needed: u64,
    used: u64,
    limit: u64,
) -> Option<Vec<ImageId>> {
    candidates.sort_by_key(|(id, _, last_used)| (*last_used, *id));
    let mut freed = 0;
    let mut chosen = Vec::new();
    for (id, bytes, _) in candidates {
        if used + needed <= limit + freed {
            break;
        }
        freed += bytes;
        chosen.push(id);
    }
    if used + needed <= limit + freed {
        Some(chosen)
    } else {
        None
    }
}

/// The budget the run was asked for, in bytes.
///
/// The budget of the pictures is one of the four quotas of the device
/// ([ADR-0012](../../docs/adr/0012-gpu-resource-model.md) §3), so the pictures
/// and the glyphs are counted against the same memory. The variable that
/// names it wins over the table.
fn budget() -> u64 {
    crate::budget::Quotas::from_env().images
}

/// The pipeline, the instance buffer and the textures of one window.
pub struct ImageLayer {
    pipeline: wgpu::RenderPipeline,
    registry: TextureRegistry,
    instances: Vec<ImageInstance>,
    commands: Vec<ImageId>,
    buffer: wgpu::Buffer,
    capacity: usize,
}

impl ImageLayer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        Self::with_limit(device, format, budget())
    }

    /// A layer whose pictures may take `limit` bytes.
    pub fn with_limit(device: &wgpu::Device, format: wgpu::TextureFormat, limit: u64) -> Self {
        let registry = TextureRegistry::with_limit(device, limit);
        let pipeline = build_pipeline(device, format, &registry.layout);
        let capacity = 16;
        Self {
            pipeline,
            registry,
            instances: Vec::new(),
            commands: Vec::new(),
            buffer: create_buffer(device, capacity),
            capacity,
        }
    }

    pub fn registry_mut(&mut self) -> &mut TextureRegistry {
        &mut self.registry
    }

    pub fn registry(&self) -> &TextureRegistry {
        &self.registry
    }

    /// Turns the pictures of a scene into the instances of this frame.
    ///
    /// A picture the registry does not know is skipped rather than drawn as
    /// something else: a scene and a registry live different lives, and the
    /// scene may name a texture that has already been given back.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        images: &[ImageQuad],
        scale: f32,
        viewport: (u32, u32),
    ) {
        self.instances.clear();
        self.commands.clear();
        self.instances.reserve(images.len());
        self.commands.reserve(images.len());
        self.registry.begin_frame();
        for image in images {
            if !self.registry.contains(image.id) {
                continue;
            }
            let Some(bounds) = clip_to_viewport(image, scale, viewport) else {
                continue;
            };
            // A picture the scene is drawing is in use: it must not be given
            // back by an upload that happens later in this same frame.
            self.registry.touch(image.id);
            self.commands.push(image.id);
            self.instances.push(bounds);
        }
        if self.instances.len() > self.capacity {
            self.capacity = self.instances.len().next_power_of_two();
            self.buffer = create_buffer(device, self.capacity);
        }
        if !self.instances.is_empty() {
            queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&self.instances));
        }
    }

    /// Draws the pictures prepared this frame, in the order they were pushed.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.commands.is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        for (index, id) in self.commands.iter().enumerate() {
            let Some(bind_group) = self.registry.bind_group(*id) else {
                continue;
            };
            pass.set_bind_group(0, bind_group, &[]);
            let instance = index as u32;
            pass.draw(0..6, instance..instance + 1);
        }
    }
}

/// The instance of one picture, in physical pixels, or `None` when it is off
/// the window.
fn clip_to_viewport(image: &ImageQuad, scale: f32, viewport: (u32, u32)) -> Option<ImageInstance> {
    let bounds = Rect::new(
        image.bounds.origin.x * scale,
        image.bounds.origin.y * scale,
        image.bounds.size.width * scale,
        image.bounds.size.height * scale,
    );
    let clip = Rect::new(
        image.clip.origin.x * scale,
        image.clip.origin.y * scale,
        image.clip.size.width * scale,
        image.clip.size.height * scale,
    );
    let intersection = bounds.intersection(clip)?;
    if intersection.size.width <= 0.0 || intersection.size.height <= 0.0 {
        return None;
    }
    Some(ImageInstance {
        rect: [
            bounds.origin.x,
            bounds.origin.y,
            bounds.size.width,
            bounds.size.height,
        ],
        clip: [clip.origin.x, clip.origin.y, clip.max_x(), clip.max_y()],
        viewport: [viewport.0 as f32, viewport.1 as f32],
        _padding: [0.0; 2],
    })
}

fn create_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("codeweaver-image-instances"),
        size: (capacity * std::mem::size_of::<ImageInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn build_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    image_layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("codeweaver-image-shader"),
        source: wgpu::ShaderSource::Wgsl(IMAGE_SHADER.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("codeweaver-image-pipeline-layout"),
        bind_group_layouts: &[image_layout],
        push_constant_ranges: &[],
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("codeweaver-image-pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<ImageInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x4, 1 => Float32x4, 2 => Float32x2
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

    #[test]
    fn a_picture_off_the_window_is_not_drawn() {
        let window = Rect::new(0.0, 0.0, 100.0, 100.0);
        let off = ImageQuad {
            bounds: Rect::new(200.0, 200.0, 10.0, 10.0),
            clip: window,
            id: ImageId(1),
        };
        assert!(clip_to_viewport(&off, 1.0, (100, 100)).is_none());
    }

    #[test]
    fn a_picture_is_scaled_and_clipped_before_it_is_drawn() {
        let window = Rect::new(0.0, 0.0, 50.0, 50.0);
        let image = ImageQuad {
            bounds: Rect::new(0.0, 0.0, 100.0, 100.0),
            clip: window,
            id: ImageId(1),
        };
        let instance = clip_to_viewport(&image, 2.0, (100, 100)).expect("on the window");
        // The bounds are in physical pixels: the picture is twice as wide.
        assert_eq!(instance.rect, [0.0, 0.0, 200.0, 200.0]);
        // The clip is the window, also in physical pixels.
        assert_eq!(instance.clip, [0.0, 0.0, 100.0, 100.0]);
        assert_eq!(instance.viewport, [100.0, 100.0]);
    }

    #[test]
    fn nothing_is_given_back_when_the_picture_fits() {
        let chosen = evictions_to_make_room(vec![(ImageId(1), 100, 0)], 100, 0, 1_000);
        assert_eq!(chosen, Some(Vec::new()));
    }

    #[test]
    fn the_coldest_picture_goes_first() {
        // 800 bytes are used and 400 more are needed, so 200 have to go; the
        // picture that was drawn longest ago is enough on its own.
        let candidates = vec![(ImageId(2), 400, 5), (ImageId(1), 400, 3)];
        let chosen = evictions_to_make_room(candidates, 400, 800, 1_000)
            .expect("the coldest picture is enough");
        assert_eq!(chosen, vec![ImageId(1)]);
    }

    #[test]
    fn an_upload_that_cannot_fit_is_refused() {
        // Even giving back the only cold picture leaves the registry over its
        // budget by 100 bytes.
        let candidates = vec![(ImageId(1), 100, 0)];
        assert_eq!(evictions_to_make_room(candidates, 500, 700, 1_000), None);
    }
}
