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

use std::sync::{Arc, Mutex};

use winit::window::Window;

use crate::RendererError;

/// What the device said when it was lost.
///
/// The reason is written down **once**: the callback of the device may be
/// called again, and the first reason is the one that says what happened.
/// A device that is working has no reason at all, and that is how the editor
/// knows that there is nothing to rebuild.
#[derive(Clone, Debug, Default)]
pub(crate) struct DeviceLoss {
    reason: Arc<Mutex<Option<String>>>,
}

impl DeviceLoss {
    /// Writes down why the device was lost.
    pub(crate) fn remember(&self, reason: String) {
        let mut said = self.reason.lock().unwrap_or_else(|error| error.into_inner());
        if said.is_none() {
            *said = Some(reason);
        }
    }

    /// Whether the device was lost, and what it said about it.
    pub(crate) fn reason(&self) -> Option<String> {
        self.reason
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }
}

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
    /// What the device said when it was lost.
    ///
    /// The device is lost when the driver gives it up: a crash of the
    /// graphics driver, a switch of the graphics card, a laptop that changes
    /// its mind about which card to use. Everything on the device is gone
    /// then — the buffers, the textures, the pipelines — and the editor has
    /// to make them again.
    pub(crate) device_lost: DeviceLoss,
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
        // The device is asked to say when it is lost: the callback is the
        // only way to hear about it, and hearing about it is the beginning
        // of putting the editor back together.
        let device_lost = DeviceLoss::default();
        let said = device_lost.clone();
        device.set_device_lost_callback(move |reason, message| {
            said.remember(format!("{reason:?}: {message}"));
        });
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            surface,
            device_lost,
        })
    }

    /// Whether the device was lost, and what it said about it.
    pub fn device_lost(&self) -> Option<String> {
        self.device_lost.reason()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_that_is_working_is_not_lost() {
        let loss = DeviceLoss::default();
        assert_eq!(loss.reason(), None);
    }

    #[test]
    fn a_device_that_is_lost_says_why() {
        let loss = DeviceLoss::default();
        loss.remember("Unknown: the driver gave up".to_owned());
        assert_eq!(
            loss.reason().as_deref(),
            Some("Unknown: the driver gave up"),
            "the reason is said out loud"
        );
    }

    #[test]
    fn the_first_reason_is_the_one_that_counts() {
        // The callback of the device may be called again: the first reason is
        // the one that says what happened.
        let loss = DeviceLoss::default();
        loss.remember("first".to_owned());
        loss.remember("second".to_owned());
        assert_eq!(loss.reason().as_deref(), Some("first"));
    }

    #[test]
    fn the_loss_is_seen_by_everyone_who_holds_it() {
        // The callback and the renderer hold the same thing: what the
        // callback writes is what the renderer reads.
        let loss = DeviceLoss::default();
        let other = loss.clone();
        loss.remember("the device is gone".to_owned());
        assert_eq!(other.reason().as_deref(), Some("the device is gone"));
    }
}
