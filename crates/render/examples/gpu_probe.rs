//! What a frame costs on the GPU, measured instead of guessed.
//!
//! [ADR-0006](../../docs/adr/0006-shape-cache-and-perf-baseline.md) measured
//! the half of a frame that happens before the GPU is involved: measuring,
//! laying out and shaping text. It says nothing about the other half, because
//! nothing measured it. This probe measures that half.
//!
//! It draws the same instanced rectangles, through the same shader
//! (`../src/rect.wgsl`), that the window draws — into an offscreen texture, so
//! it needs neither a window nor a desktop, and can run where the window
//! checks cannot.
//!
//! Three numbers per case:
//!
//! - `gpu`: the timestamp delta inside one render pass. This is the work the
//!   GPU does for the frame's geometry, in milliseconds.
//! - `burst`: wall clock per frame while many frames are in flight at once,
//!   which is what a scrolling window actually sees.
//! - `cpu`: the time to encode and submit one frame, before the GPU touches it.
//!
//! Run with:
//!
//! ```powershell
//! cargo run -p codeweaver-render --example gpu_probe --release
//! ```
//!
//! Timestamps need `Features::TIMESTAMP_QUERY`. When the adapter does not have
//! it, the probe still reports `burst` and `cpu` and says so, rather than
//! inventing a `gpu` number.

use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::Instant;

use bytemuck::{Pod, Zeroable};

/// The shader of the rectangles the renderer draws.
const SHADER: &str = include_str!("../src/rect.wgsl");

/// The width and height of the cells the rectangles are drawn as, in pixels.
///
/// A cell about the size of one monospaced letter, so a case with `n`
/// rectangles covers as much of the screen as `n` letters would.
const CELL_WIDTH: f32 = 8.0;
const CELL_HEIGHT: f32 = 18.0;

/// The frames drawn before a measurement starts, to warm the driver up.
const WARMUP: usize = 3;
/// The frames the timestamp of a case is taken from.
const SAMPLES: usize = 7;
/// The frames a burst submits before it waits for the GPU.
const BURST: usize = 120;

/// One rectangle, in the layout the vertex buffer declares.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    rect: [f32; 4],
    color: [f32; 4],
    clip: [f32; 4],
    viewport: [f32; 2],
    _padding: [f32; 2],
}

/// The measurement of one case, in milliseconds.
struct Row {
    case: String,
    gpu: Option<f64>,
    burst: f64,
    cpu: f64,
}

/// A case: a screen size and a number of rectangles.
struct Case {
    width: u32,
    height: u32,
    quads: u32,
}

impl Case {
    fn label(&self) -> String {
        format!("{}x{}/{} quads", self.width, self.height, self.quads)
    }
}

/// Runs a future on this thread, without pulling an executor in.
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    let mut future = std::pin::pin!(future);
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park(),
        }
    }
}

fn median(samples: &mut [f64]) -> f64 {
    samples.sort_by(|left, right| left.total_cmp(right));
    samples[samples.len() / 2]
}

/// The rectangles of a case.
///
/// They tile the screen like letters on a page. A case with more rectangles
/// than the screen holds keeps drawing over what is already there, which is
/// what a dense page of text does: the cost of that is what the fill rate
/// decides.
fn instances(case: &Case) -> Vec<Instance> {
    let columns = (case.width as f32 / CELL_WIDTH).floor().max(1.0) as u32;
    let rows = (case.height as f32 / CELL_HEIGHT).floor().max(1.0) as u32;
    let on_screen = columns * rows;
    let viewport = [case.width as f32, case.height as f32];
    let clip = [0.0, 0.0, case.width as f32, case.height as f32];

    (0..case.quads)
        .map(|index| {
            let slot = index % on_screen;
            let column = slot % columns;
            let row = (slot / columns) % rows;
            Instance {
                rect: [
                    column as f32 * CELL_WIDTH,
                    row as f32 * CELL_HEIGHT,
                    CELL_WIDTH,
                    CELL_HEIGHT,
                ],
                color: [0.2, 0.3, 0.4, 0.8],
                clip,
                viewport,
                _padding: [0.0; 2],
            }
        })
        .collect()
}

/// The pipeline of the rectangles, the same shape the renderer builds.
fn build_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("gpu-probe-rect-shader"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("gpu-probe-rect-layout"),
        bind_group_layouts: &[],
        push_constant_ranges: &[],
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("gpu-probe-rect-pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Instance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x2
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

/// What one case costs.
struct Rig {
    /// Held so the texture outlives the view that is drawn into it.
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    buffer: wgpu::Buffer,
    queries: Option<wgpu::QuerySet>,
    resolved: wgpu::Buffer,
    readback: wgpu::Buffer,
}

impl Rig {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, case: &Case, timestamps: bool) -> Self {
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gpu-probe-target"),
            size: wgpu::Extent3d {
                width: case.width,
                height: case.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let data = instances(case);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gpu-probe-instances"),
            size: (data.len() * std::mem::size_of::<Instance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // The instances never change between frames: writing them once is what
        // the renderer does too, and leaves the measurement to the drawing.
        let bytes: &[u8] = bytemuck::cast_slice(&data);
        queue.write_buffer(&buffer, 0, bytes);

        let queries = timestamps.then(|| {
            device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("gpu-probe-timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            })
        });
        let resolved = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gpu-probe-resolved"),
            size: 16,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gpu-probe-readback"),
            size: 16,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        Self {
            _texture: texture,
            view,
            buffer,
            queries,
            resolved,
            readback,
        }
    }

    /// Encodes one frame. `timed` says whether this frame's pass is stamped.
    fn encode(
        &self,
        device: &wgpu::Device,
        pipeline: &wgpu::RenderPipeline,
        quads: u32,
        timed: bool,
    ) -> (wgpu::CommandEncoder, bool) {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("gpu-probe-frame"),
        });
        let stamping = timed && self.queries.is_some();
        let timestamp_writes = if stamping {
            self.queries
                .as_ref()
                .map(|queries| wgpu::RenderPassTimestampWrites {
                    query_set: queries,
                    beginning_of_pass_write_index: Some(0),
                    end_of_pass_write_index: Some(1),
                })
        } else {
            None
        };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gpu-probe-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes,
                occlusion_query_set: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            pass.draw(0..6, 0..quads);
        }
        if stamping {
            encoder.resolve_query_set(
                self.queries
                    .as_ref()
                    .expect("the query set of a timed frame"),
                0..2,
                &self.resolved,
                0,
            );
            encoder.copy_buffer_to_buffer(&self.resolved, 0, &self.readback, 0, 16);
        }
        (encoder, stamping)
    }
}

/// Reads the two timestamps of the frame that was just submitted.
fn read_timestamps(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    readback: &wgpu::Buffer,
) -> Option<f64> {
    let slice = readback.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::Wait)
        .expect("the device polls its submission");
    let mapped = receiver.recv().expect("the map callback runs when polled");
    if mapped.is_err() {
        return None;
    }
    let range = slice.get_mapped_range();
    let stamps: &[u64] = bytemuck::cast_slice(&range);
    let (begin, end) = (stamps[0], stamps[1]);
    drop(range);
    readback.unmap();

    // A backend that cannot stamp writes zeros, and a clock that goes
    // backwards is not a measurement either.
    if end <= begin {
        return None;
    }
    let period = queue.get_timestamp_period() as f64;
    Some((end - begin) as f64 * period / 1_000_000.0)
}

/// Measures one case.
fn measure(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &wgpu::RenderPipeline,
    case: &Case,
    timestamps: bool,
) -> Row {
    let rig = Rig::new(device, queue, case, timestamps);

    for _ in 0..WARMUP {
        let (encoder, _) = rig.encode(device, pipeline, case.quads, false);
        queue.submit([encoder.finish()]);
    }

    // The pass itself, taken apart from everything around it.
    let gpu = if timestamps {
        let mut samples = Vec::with_capacity(SAMPLES);
        for _ in 0..SAMPLES {
            let (encoder, timed) = rig.encode(device, pipeline, case.quads, true);
            queue.submit([encoder.finish()]);
            let sample = if timed {
                read_timestamps(device, queue, &rig.readback)
            } else {
                None
            };
            if let Some(ms) = sample {
                samples.push(ms);
            }
        }
        // A device that cannot map its timestamps still has the rest of the
        // numbers; reporting a zero would say the GPU was free.
        if samples.is_empty() {
            None
        } else {
            Some(median(&mut samples))
        }
    } else {
        None
    };

    // One frame, encoded and submitted: the CPU's side of the frame.
    let mut cpu_samples = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let start = Instant::now();
        let (encoder, _) = rig.encode(device, pipeline, case.quads, false);
        queue.submit([encoder.finish()]);
        cpu_samples.push(start.elapsed().as_secs_f64() * 1000.0);
    }

    // Many frames in flight: what a scrolling window actually pays.
    let burst_start = Instant::now();
    for _ in 0..BURST {
        let (encoder, _) = rig.encode(device, pipeline, case.quads, false);
        queue.submit([encoder.finish()]);
    }
    device
        .poll(wgpu::PollType::Wait)
        .expect("the device polls its submissions");
    let burst = burst_start.elapsed().as_secs_f64() * 1000.0 / BURST as f64;

    drop(rig);
    Row {
        case: case.label(),
        gpu,
        burst,
        cpu: median(&mut cpu_samples),
    }
}

fn main() {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
    }))
    .expect("an adapter to measure");
    let info = adapter.get_info();
    println!(
        "adapter:  {} ({:?}, {:?})",
        info.name, info.device_type, info.backend
    );
    println!("driver:   {} {}", info.driver, info.driver_info);

    let features = adapter.features();
    let timestamps = features.contains(wgpu::Features::TIMESTAMP_QUERY);
    println!(
        "stamps:   TIMESTAMP_QUERY {}, inside encoders {}, inside passes {}",
        timestamps,
        features.contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS),
        features.contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES),
    );

    let required = if timestamps {
        wgpu::Features::TIMESTAMP_QUERY
    } else {
        wgpu::Features::empty()
    };
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("gpu-probe-device"),
        required_features: required,
        required_limits: wgpu::Limits::default(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
    }))
    .expect("a device to measure");
    if timestamps {
        println!("period:   {:.1} ns per tick", queue.get_timestamp_period());
    }
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let pipeline = build_pipeline(&device, format);

    let cases = [
        Case {
            width: 1920,
            height: 1080,
            quads: 2_000,
        },
        Case {
            width: 1920,
            height: 1080,
            quads: 10_000,
        },
        Case {
            width: 1920,
            height: 1080,
            quads: 100_000,
        },
        Case {
            width: 3840,
            height: 2160,
            quads: 10_000,
        },
        Case {
            width: 3840,
            height: 2160,
            quads: 100_000,
        },
        // Far past any window the editor draws: this is the case that says
        // where the GPU stops being free, not a case the editor expects.
        Case {
            width: 3840,
            height: 2160,
            quads: 1_000_000,
        },
    ];

    println!();
    println!(
        "{:<28} {:>10} {:>12} {:>10}",
        "case", "gpu (ms)", "burst (ms)", "cpu (ms)"
    );
    println!("{}", "-".repeat(64));
    let mut rows = Vec::new();
    for case in &cases {
        let row = measure(&device, &queue, &pipeline, case, timestamps);
        println!(
            "{:<28} {:>10} {:>12} {:>10}",
            row.case,
            row.gpu
                .map_or_else(|| "n/a".to_owned(), |ms| format!("{ms:.3}")),
            format!("{:.3}", row.burst),
            format!("{:.3}", row.cpu),
        );
        rows.push(row);
    }

    println!();
    match rows.iter().filter_map(|row| row.gpu).reduce(f64::max) {
        Some(worst) => println!(
            "the pass itself stays at or under {worst:.3} ms: {:.0}% of a 16.7 ms frame",
            worst / 16.67 * 100.0
        ),
        None => println!(
            "the adapter cannot stamp its passes, so `gpu` is not measured; \
             `burst` and `cpu` still are"
        ),
    }
    println!(
        "the same figures as a share of a frame: 60 Hz = 16.67 ms, 120 Hz = 8.33 ms, 144 Hz = 6.94 ms"
    );
}
