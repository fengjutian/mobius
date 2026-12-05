//! Proves that a picture put into the texture registry comes out of the GPU.
//!
//! [ADR-0012](../../docs/adr/0012-gpu-resource-model.md) gives the window a
//! way to show what other parts of the editor produce. That claim is only
//! worth something if the pixel really arrives: a shader, a bind group and a
//! vertex layout can each be subtly wrong and still compile. This draws a
//! picture into an offscreen texture with no window, reads the pixel back and
//! compares it with what was uploaded.
//!
//! Run with:
//!
//! ```powershell
//! cargo run -p codeweaver-render --example image_probe --release
//! ```

use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use codeweaver_render::{FrameScene, ImageLayer, Rect};

/// The size of the offscreen window, in pixels.
const WIDTH: u32 = 64;
const HEIGHT: u32 = 64;
/// The colour that is uploaded, in the colour of the screen.
const UPLOADED: [u8; 4] = [0, 128, 255, 255];
/// How far a channel may be from what was uploaded.
///
/// The picture goes through two conversions on the way out (sRGB texture to
/// linear for the shader, linear back to sRGB for the target), so the byte
/// that comes back is within a rounding step of the byte that went in.
const TOLERANCE: i32 = 2;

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

fn main() {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
    }))
    .expect("an adapter to draw on");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("image-probe-device"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
    }))
    .expect("a device to draw on");

    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut layer = ImageLayer::new(&device, format);

    // A 4x4 picture of one colour: big enough that linear sampling cannot land
    // between two texels, small enough that the test is one pixel.
    let pixels: Vec<u8> = UPLOADED.iter().copied().cycle().take(4 * 4 * 4).collect();
    let inserted = layer
        .registry_mut()
        .insert(&device, &queue, 4, 4, &pixels)
        .expect("a 4x4 picture fits in the budget");
    assert!(inserted.evicted.is_empty());
    let id = inserted.id;

    let mut scene = FrameScene::default();
    let window = Rect::new(0.0, 0.0, WIDTH as f32, HEIGHT as f32);
    // Half the window, so the edge of the picture is in the middle of it.
    scene.push_image(Rect::new(0.0, 0.0, 32.0, 32.0), window, id);

    layer.prepare(&device, &queue, &scene.images, 1.0, (WIDTH, HEIGHT));

    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("image-probe-target"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());

    // 64 pixels of RGBA are 256 bytes, which is the alignment a copy asks for.
    let bytes_per_row = WIDTH * 4;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("image-probe-readback"),
        size: (bytes_per_row * HEIGHT) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("image-probe-frame"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("image-probe-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        layer.draw(&mut pass);
    }
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(HEIGHT),
            },
        },
        wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);

    let slice = readback.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::Wait)
        .expect("the device finishes the frame");
    receiver
        .recv()
        .expect("the map callback runs when polled")
        .expect("the readback maps");
    let range = slice.get_mapped_range();

    let at = |x: u32, y: u32| -> [u8; 4] {
        let start = (y * bytes_per_row + x * 4) as usize;
        [
            range[start],
            range[start + 1],
            range[start + 2],
            range[start + 3],
        ]
    };
    // Inside the picture.
    let inside = at(16, 16);
    // Outside it, where the window was cleared.
    let outside = at(48, 48);
    drop(range);
    readback.unmap();

    println!("uploaded: {UPLOADED:?}");
    println!("inside:   {inside:?}");
    println!("outside:  {outside:?}");

    let mut failures = Vec::new();
    for (channel, (got, want)) in inside.iter().zip(UPLOADED.iter()).enumerate() {
        if (*got as i32 - *want as i32).abs() > TOLERANCE {
            failures.push(format!("channel {channel}: {got} is not {want}"));
        }
    }
    if outside != [0, 0, 0, 255] {
        failures.push(format!("outside the picture is {outside:?}, not black"));
    }
    if failures.is_empty() {
        println!("the picture reached the pixels");
        return;
    }
    for failure in failures {
        eprintln!("{failure}");
    }
    std::process::exit(1);
}
