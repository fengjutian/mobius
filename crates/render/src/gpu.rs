//! The GPU every part of the editor shares.
//!
//! [ADR-0012](../../docs/adr/0012-gpu-resource-model.md) makes the device a
//! resource of the process, not of a window: the frame renderer, the picture
//! registry, frame timing and — later — inference all draw on the same device,
//! the same queue and the same memory. Before this module every `Renderer`
//! built its own `Instance`, `Adapter` and `Device`, so nothing could be
//! accounted for together.
//!
//! The surface of the first window lives here too, because the adapter was
//! chosen to be compatible with it: a device that cannot present to the window
//! it was made for is not a device this editor can use.

use std::sync::Arc;

use winit::window::Window;

use crate::RendererError;

/// The instance, adapter, device and queue the editor runs on.
pub struct GpuContext {
    pub(crate) instance: wgpu::Instance,
    pub(crate) adapter: wgpu::Adapter,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    /// The surface of the window the context was made for.
    ///
    /// Later windows can make their own surface from [`Self::instance`]; this
    /// one is kept because the adapter had to be compatible with it.
    pub(crate) surface: wgpu::Surface<'static>,
}

impl GpuContext {
    /// Makes the device, choosing an adapter that can draw on `window`.
    pub async fn new(window: Arc<Window>) -> Result<Self, RendererError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window)?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: Some(&surface),
            })
            .await
            .map_err(|_| RendererError::AdapterNotFound)?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("codeweaver-device"),
                required_features: required_features(&adapter),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
            })
            .await?;
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            surface,
        })
    }

    pub fn instance(&self) -> &wgpu::Instance {
        &self.instance
    }

    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn surface(&self) -> &wgpu::Surface<'static> {
        &self.surface
    }

    /// What the device calls itself: for the log, not for a decision.
    pub fn info(&self) -> wgpu::AdapterInfo {
        self.adapter.get_info()
    }

    /// What the device can do.
    pub fn features(&self) -> wgpu::Features {
        self.adapter.features()
    }

    /// The size the device can hold in a single buffer.
    pub fn max_buffer_size(&self) -> u64 {
        self.device.limits().max_buffer_size
    }
}

/// The device features this run asks for.
///
/// Frame timing is the only optional one: it needs `TIMESTAMP_QUERY`, and the
/// device is asked for it only when the run asked for the measurement. Asking
/// for a feature the adapter does not have makes the device fail to exist, so
/// the support is checked here and not assumed.
fn required_features(adapter: &wgpu::Adapter) -> wgpu::Features {
    let mut features = wgpu::Features::empty();
    if crate::frame_stats::requested()
        && adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY)
    {
        features |= wgpu::Features::TIMESTAMP_QUERY;
    }
    features
}
