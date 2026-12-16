//! The GPU every part of the editor shares.
//!
//! [ADR-0012](../../docs/adr/0012-gpu-resource-model.md) makes the device a
//! resource of the process, not of a window: the frame renderer, the picture
//! registry, frame timing and — later — inference all draw on the same device,
//! the same queue and the same memory. Before this module every `Renderer`
//! built its own `Instance`, `Adapter` and `Device`, so nothing could be
//! accounted for together.
//!
//! The surface of a window is **not** here: every window has one, and the
//! renderer of that window owns it. The context is asked for the surface, and
//! it checks that the adapter can present to it: a device that cannot present
//! to the window it was made for is not a device this editor can use.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use winit::window::Window;

use crate::RendererError;
use crate::budget::{Ledger, Quotas, Use, atlas_side_for};

/// The variable that says which adapter the editor asks for.
pub const ADAPTER_VARIABLE: &str = "CODEWEAVER_ADAPTER";

/// Which adapter the editor asks for.
///
/// [ADR-0012](../../docs/adr/0012-gpu-resource-model.md) §4 says the choice
/// must be made by a policy and not left to the driver: on a machine with two
/// cards, `HighPerformance` may land on either one, and a model that was
/// meant for the good card ends up on the integrated one.
///
/// The **software** adapter is the one CI needs: a runner has no card, and a
/// path that only works with a card is a path that cannot be checked by
/// everybody.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AdapterChoice {
    /// The card that is meant to be fast.
    #[default]
    HighPerformance,
    /// The card that saves power.
    LowPower,
    /// The adapter that is the driver itself: no card needed.
    Software,
}

impl AdapterChoice {
    /// The choice this run was asked for.
    pub fn from_env() -> Self {
        let Some(value) = mobius_env::text(ADAPTER_VARIABLE) else {
            return AdapterChoice::default();
        };
        match value.trim().to_ascii_lowercase().as_str() {
            "software" | "fallback" | "cpu" => AdapterChoice::Software,
            "low-power" | "lowpower" | "integrated" => AdapterChoice::LowPower,
            _ => AdapterChoice::HighPerformance,
        }
    }

    /// The name of the choice, for the log.
    pub fn name(self) -> &'static str {
        match self {
            AdapterChoice::HighPerformance => "high-performance",
            AdapterChoice::LowPower => "low-power",
            AdapterChoice::Software => "software",
        }
    }

    pub(crate) fn power_preference(self) -> wgpu::PowerPreference {
        match self {
            AdapterChoice::HighPerformance => wgpu::PowerPreference::HighPerformance,
            AdapterChoice::LowPower | AdapterChoice::Software => wgpu::PowerPreference::LowPower,
        }
    }

    pub(crate) fn fallback(self) -> bool {
        matches!(self, AdapterChoice::Software)
    }
}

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
        let mut said = self
            .reason
            .lock()
            .unwrap_or_else(|error| error.into_inner());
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
    /// What the device said when it was lost.
    ///
    /// The device is lost when the driver gives it up: a crash of the
    /// graphics driver, a switch of the graphics card, a laptop that changes
    /// its mind about which card to use. Everything on the device is gone
    /// then — the buffers, the textures, the pipelines — and the editor has
    /// to make them again.
    pub(crate) device_lost: DeviceLoss,
    /// The memory of the device, split by what it is used for.
    ///
    /// The ledger belongs to the context and not to the window: the atlas of
    /// the glyphs, the pictures and the model all live on the same device, so
    /// they are accounted for together. It is behind a lock because more than
    /// one window charges to it.
    /// ([ADR-0012](../../docs/adr/0012-gpu-resource-model.md) §3).
    pub(crate) ledger: Mutex<Ledger>,
    /// The adapter that was asked for, so that the log can say it.
    pub(crate) choice: AdapterChoice,
    /// Whether the device was destroyed on purpose.
    ///
    /// The device is really gone when it is: every call on it fails, and the
    /// frame that comes after the loss must not touch it at all. The editor
    /// is told at once, so that the frame after the loss is a frame that is
    /// not drawn instead of a frame that fails in the middle of the driver.
    pub(crate) destroyed: AtomicBool,
}

impl GpuContext {
    /// Makes the device, choosing an adapter that can draw on `window`.
    pub async fn new(window: Arc<Window>) -> Result<Self, RendererError> {
        Self::with_choice(window, AdapterChoice::from_env()).await
    }

    /// Makes the device, choosing the adapter the caller asks for.
    pub async fn with_choice(
        window: Arc<Window>,
        choice: AdapterChoice,
    ) -> Result<Self, RendererError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        // The surface is made and dropped here: the adapter only has to be
        // compatible with the window, and the surface of the window is made
        // again by the renderer that draws into it.
        let candidate = instance.create_surface(window.clone())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: choice.power_preference(),
                force_fallback_adapter: choice.fallback(),
                compatible_surface: Some(&candidate),
            })
            .await
            .map_err(|_| RendererError::AdapterNotFound)?;
        let quotas = Quotas::from_env();
        let limits = limits_for(&quotas, window.inner_size());
        let device_lost = DeviceLoss::default();
        let (device, queue) = make_the_device(&adapter, &limits, &device_lost).await?;
        let ledger = make_the_ledger(quotas);
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            device_lost,
            ledger: Mutex::new(ledger),
            choice,
            destroyed: AtomicBool::new(false),
        })
    }

    /// Another surface on the same device.
    ///
    /// Every window has a surface of its own, and every surface is made from
    /// the instance of this context: the pipelines, the shaders and the atlas
    /// of the glyphs are shared, and the memory of the windows is accounted
    /// for together. The adapter is asked whether it can present to the new
    /// surface — a device that cannot present to a window is not a device this
    /// editor can use.
    pub fn surface_for(
        &self,
        window: Arc<Window>,
    ) -> Result<wgpu::Surface<'static>, RendererError> {
        let surface = self.instance.create_surface(window)?;
        if !self.adapter.is_surface_supported(&surface) {
            return Err(RendererError::AdapterNotFound);
        }
        Ok(surface)
    }

    /// The memory of the device, split by what it is used for.
    pub fn ledger(&self) -> std::sync::MutexGuard<'_, Ledger> {
        self.ledger
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// The memory of the device, to be changed.
    pub fn ledger_mut(&self) -> std::sync::MutexGuard<'_, Ledger> {
        self.ledger()
    }

    /// The quotas of the device.
    pub fn quotas(&self) -> Quotas {
        self.ledger().quotas()
    }

    /// The adapter that was asked for.
    pub fn choice(&self) -> AdapterChoice {
        self.choice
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

/// Makes the device and the queue of a context.
///
/// The drill needs a device of its own to lose: there is no window to lose it
/// with. The drill and the editor therefore ask for the device in the same
/// place — otherwise the drill would be testing another device than the one
/// the editor runs on.
pub(crate) async fn make_the_device(
    adapter: &wgpu::Adapter,
    limits: &wgpu::Limits,
    loss: &DeviceLoss,
) -> Result<(wgpu::Device, wgpu::Queue), RendererError> {
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("codeweaver-device"),
            required_features: required_features(adapter),
            required_limits: limits.clone(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        })
        .await?;
    // The device is asked to say when it is lost: the callback is the only
    // way to hear about it, and hearing about it is the beginning of putting
    // the editor back together.
    let said = loss.clone();
    device.set_device_lost_callback(move |reason, message| {
        said.remember(format!("{reason:?}: {message}"));
    });
    // An error that nobody caught is written down, not a panic.
    //
    // A device that was lost makes every call on it fail, and the editor has
    // to be able to notice that and make another device. A panic here would
    // take the whole editor down before the path of the recovery could run,
    // and the recovery is the whole point of a device that is lost.
    device.on_uncaptured_error(Box::new(|error| {
        tracing::error!("the GPU device had an error that nobody caught: {error}");
    }));
    Ok((device, queue))
}

/// Makes the ledger of a device.
///
/// The room of the atlas of the glyphs and the room of the model are kept:
/// the atlas grows until it reaches the quota, and the model is in another
/// process, so neither of them is the editor's to hand out.
pub(crate) fn make_the_ledger(quotas: Quotas) -> Ledger {
    let mut ledger = Ledger::new(quotas);
    ledger.reserve(Use::Glyphs, quotas.glyphs);
    ledger.reserve(Use::Model, quotas.model);
    ledger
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

/// The limits the device is asked for.
///
/// The one that matters is the size of a texture: the atlas of the glyphs
/// grows until it reaches the limit of the device, so the limit is what keeps
/// the atlas inside the quota of the glyphs. A window that is bigger than the
/// quota allows wins over the quota — a window that cannot be drawn is worse
/// than an atlas that is a little too big — and the log says so.
fn limits_for(quotas: &Quotas, window: winit::dpi::PhysicalSize<u32>) -> wgpu::Limits {
    let mut limits = wgpu::Limits::default();
    // The atlas is two textures: the colours and the masks.
    let by_quota = atlas_side_for(quotas.glyphs, 5);
    let by_window = window.width.max(window.height).max(1).next_power_of_two();
    limits.max_texture_dimension_2d = limits.max_texture_dimension_2d.min(by_quota.max(by_window));
    limits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_of_the_adapter_is_made_by_the_run_and_not_by_the_driver() {
        // The default is the card that is meant to be fast: a machine with two
        // cards must not leave the choice to the driver.
        assert_eq!(AdapterChoice::default(), AdapterChoice::HighPerformance);
        assert_eq!(AdapterChoice::HighPerformance.name(), "high-performance");
    }

    #[test]
    fn the_software_adapter_is_asked_for_by_its_name() {
        assert!(
            AdapterChoice::Software.fallback(),
            "the software adapter is the fallback of the driver"
        );
        assert!(!AdapterChoice::HighPerformance.fallback());
    }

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
