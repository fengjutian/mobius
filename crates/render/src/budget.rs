//! The memory of the device, split by what it is used for.
//!
//! [ADR-0012](../../docs/adr/0012-gpu-resource-model.md) §3 gives four
//! quotas: the glyph atlas, the images and video frames, the model weights
//! and the KV cache, and the scratch buffers. The quotas are **policy**, not
//! constants: a device with 4 GB gets the table of the ADR, a device with
//! 24 GB gets the same table scaled up, and the scale is written into the log
//! at startup so that a number that is not the default can be explained.
//!
//! The rule that matters is not "the quota is there" but "**going over it has
//! a name**". A `create_texture` that fails with `OutOfMemory` is not a
//! policy; it is a crash with a message. So every use of the memory is
//! **charged** to the ledger here, and a charge that does not fit is a
//! *degradation event*: the caller is told what did not fit and decides what
//! to do about it.
//!
//! The model class is a **reservation**. The model itself runs in another
//! process ([ADR-0013](../../docs/adr/0013-inference-backend.md)), so the
//! editor cannot see how much of it is on the card; what the editor can do
//! is keep the room for it, so that the textures of the window do not take
//! the memory the model needs.

use std::env;

/// What a stretch of memory is used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Use {
    /// The atlas of the glyphs.
    Glyphs,
    /// The pictures and the frames of the video.
    Images,
    /// The weights of the model and its KV cache.
    Model,
    /// The buffers that are used for a moment and given back.
    Scratch,
}

impl Use {
    /// Every use, in the order the ledger holds them.
    pub const ALL: [Use; 4] = [Use::Glyphs, Use::Images, Use::Model, Use::Scratch];

    /// The name of the use, for the log and for the degradation events.
    pub fn name(self) -> &'static str {
        match self {
            Use::Glyphs => "glyphs",
            Use::Images => "images",
            Use::Model => "model",
            Use::Scratch => "scratch",
        }
    }

    fn index(self) -> usize {
        match self {
            Use::Glyphs => 0,
            Use::Images => 1,
            Use::Model => 2,
            Use::Scratch => 3,
        }
    }
}

/// The four quotas of a device, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quotas {
    /// The atlas of the glyphs.
    pub glyphs: u64,
    /// The pictures and the frames of the video.
    pub images: u64,
    /// The weights of the model and its KV cache.
    pub model: u64,
    /// The buffers that are used for a moment.
    pub scratch: u64,
}

impl Quotas {
    /// The table of a device with four gigabytes
    /// ([ADR-0012](../../docs/adr/0012-gpu-resource-model.md) §3).
    pub const BASE: Quotas = Quotas {
        glyphs: 256 * MEGABYTE,
        images: 1024 * MEGABYTE,
        model: 2048 * MEGABYTE,
        scratch: 512 * MEGABYTE,
    };

    /// The quotas of a device with `total_megabytes` of memory.
    ///
    /// The table of the ADR is the table of a four gigabyte device, so the
    /// scale is that device's size. The sum of the four is a little less
    /// than the whole of the memory: the driver, the desktop and the person
    /// need the rest.
    pub fn scaled_to(total_megabytes: u64) -> Quotas {
        let total = total_megabytes.max(1);
        let base = 4096u64;
        let scale = |quota: u64| quota.saturating_mul(total) / base;
        Quotas {
            glyphs: scale(Quotas::BASE.glyphs),
            images: scale(Quotas::BASE.images),
            model: scale(Quotas::BASE.model),
            scratch: scale(Quotas::BASE.scratch),
        }
    }

    /// The quotas this run was asked for.
    ///
    /// The size of the device comes from `CODEWEAVER_GPU_MEMORY_MB`: the size
    /// of the card cannot be asked from the driver through wgpu, so the
    /// person who knows the machine says it. Every quota can be overridden on
    /// its own, and an override wins over the scale.
    pub fn from_env() -> Quotas {
        let total = device_megabytes();
        let mut quotas = Quotas::scaled_to(total);
        if let Some(value) = number(GLYPH_VARIABLE) {
            quotas.glyphs = value * MEGABYTE;
        }
        if let Some(value) = number(IMAGE_VARIABLE) {
            quotas.images = value * MEGABYTE;
        }
        if let Some(value) = number(MODEL_VARIABLE) {
            quotas.model = value * MEGABYTE;
        }
        if let Some(value) = number(SCRATCH_VARIABLE) {
            quotas.scratch = value * MEGABYTE;
        }
        quotas
    }

    /// The quota of one use.
    pub fn limit(self, purpose: Use) -> u64 {
        match purpose {
            Use::Glyphs => self.glyphs,
            Use::Images => self.images,
            Use::Model => self.model,
            Use::Scratch => self.scratch,
        }
    }

    /// The sum of the four quotas.
    pub fn total(self) -> u64 {
        self.glyphs + self.images + self.model + self.scratch
    }

    /// The line the log says, so that a number that is not the default can be
    /// explained later.
    pub fn describe(self) -> String {
        format!(
            "glyphs={} MiB images={} MiB model={} MiB scratch={} MiB (total {} MiB)",
            self.glyphs / MEGABYTE,
            self.images / MEGABYTE,
            self.model / MEGABYTE,
            self.scratch / MEGABYTE,
            self.total() / MEGABYTE,
        )
    }
}

/// A megabyte, in bytes.
const MEGABYTE: u64 = 1024 * 1024;

/// The size of the memory of the device.
pub const MEMORY_VARIABLE: &str = "CODEWEAVER_GPU_MEMORY_MB";
/// The quota of the atlas of the glyphs.
pub const GLYPH_VARIABLE: &str = "CODEWEAVER_GLYPH_BUDGET_MB";
/// The quota of the pictures and the frames.
pub const IMAGE_VARIABLE: &str = "CODEWEAVER_TEXTURE_BUDGET_MB";
/// The room kept for the model.
pub const MODEL_VARIABLE: &str = "CODEWEAVER_MODEL_VRAM_MB";
/// The quota of the scratch buffers.
pub const SCRATCH_VARIABLE: &str = "CODEWEAVER_SCRATCH_BUDGET_MB";

/// What happened when a charge did not fit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Degradation {
    /// The use that ran out.
    pub purpose: Use,
    /// The bytes that were asked for.
    pub requested: u64,
    /// The bytes that were already there.
    pub used: u64,
    /// The bytes the use may have.
    pub limit: u64,
    /// What wanted the memory.
    pub what: String,
}

impl Degradation {
    /// The line the log says.
    pub fn line(&self) -> String {
        format!(
            "{} memory is over: {} wanted {} MiB, {} MiB of {} MiB is used",
            self.purpose.name(),
            self.what,
            self.requested / MEGABYTE,
            self.used / MEGABYTE,
            self.limit / MEGABYTE,
        )
    }
}

/// What the device is holding, and what it may hold.
#[derive(Debug)]
pub struct Ledger {
    quotas: Quotas,
    used: [u64; 4],
    degradations: Vec<Degradation>,
}

impl Ledger {
    /// A ledger with the given quotas.
    pub fn new(quotas: Quotas) -> Self {
        Self {
            quotas,
            used: [0; 4],
            degradations: Vec::new(),
        }
    }

    /// The quotas this ledger holds to.
    pub fn quotas(&self) -> Quotas {
        self.quotas
    }

    /// The bytes one use holds.
    pub fn used(&self, purpose: Use) -> u64 {
        self.used[purpose.index()]
    }

    /// The bytes one use may still take.
    pub fn free(&self, purpose: Use) -> u64 {
        self.quotas
            .limit(purpose)
            .saturating_sub(self.used(purpose))
    }

    /// The bytes the device holds, of every use.
    ///
    /// The reservations are in it too: the room kept for the model is memory
    /// the device is not free to hand out, even though the editor is not
    /// holding it.
    pub fn used_total(&self) -> u64 {
        self.used.iter().sum()
    }

    /// Charges a use of the memory.
    ///
    /// A charge that fits is taken and nothing is said. A charge that does not
    /// fit is **not** taken: the memory is not there, and pretending that it
    /// is would make the number a lie. Instead the ledger writes down a
    /// degradation and says no, so that the caller can drop the picture, skip
    /// the glyph or route the request to another machine.
    pub fn charge(&mut self, purpose: Use, bytes: u64, what: &str) -> Result<(), Degradation> {
        if self.used(purpose) + bytes <= self.quotas.limit(purpose) {
            self.used[purpose.index()] += bytes;
            return Ok(());
        }
        let degradation = Degradation {
            purpose,
            requested: bytes,
            used: self.used(purpose),
            limit: self.quotas.limit(purpose),
            what: what.to_owned(),
        };
        self.degradations.push(degradation.clone());
        Err(degradation)
    }

    /// Gives the memory back.
    pub fn release(&mut self, purpose: Use, bytes: u64) {
        let used = &mut self.used[purpose.index()];
        *used = used.saturating_sub(bytes);
    }

    /// Keeps the room of a use for somebody else.
    ///
    /// Some of the memory is not the editor's to hand out: the atlas of the
    /// glyphs may grow until it reaches the quota, and the model lives in
    /// another process. Those are **reservations**: the room is kept, so that
    /// the pictures of the window cannot take it, and it is not counted as
    /// something the editor is holding right now.
    pub fn reserve(&mut self, purpose: Use, bytes: u64) {
        let used = &mut self.used[purpose.index()];
        *used = (*used).saturating_add(bytes);
    }

    /// Writes down that a use of the memory did not fit.
    ///
    /// The caller is the one that knows what did not fit — the registry of the
    /// pictures, the atlas of the glyphs — and the ledger is the one that
    /// holds the list, so that the log says it once and not every frame.
    pub fn degrade(&mut self, purpose: Use, requested: u64, used: u64, what: &str) {
        let degradation = Degradation {
            purpose,
            requested,
            used,
            limit: self.quotas.limit(purpose),
            what: what.to_owned(),
        };
        self.degradations.push(degradation);
    }

    /// The degradations that happened so far.
    pub fn degradations(&self) -> &[Degradation] {
        &self.degradations
    }

    /// Takes the degradations that happened, so that the caller can say them
    /// once and the log does not say the same thing every frame.
    pub fn take_degradations(&mut self) -> Vec<Degradation> {
        std::mem::take(&mut self.degradations)
    }
}

/// The largest side of the atlas of the glyphs that fits in a quota.
///
/// The atlas of the glyphs is a square texture, and the texture is what takes
/// the memory: `side² × channels` bytes. The atlas grows by doubling, so the
/// largest side that still fits in the quota is the cap it may grow to — a
/// glyph that does not fit is not drawn, and the editor says so instead of
/// taking the memory of somebody else.
///
/// The atlas is two textures — the colours and the masks — so the channels of
/// the two are added up before the side is worked out.
pub fn atlas_side_for(quota_bytes: u64, channels: usize) -> u32 {
    let channels = channels.max(1) as u64;
    let side = (quota_bytes / channels).max(1);
    // The square root without the floating point: the number is small enough
    // for the multiplication to be safe.
    let mut root = 1u64;
    while root.saturating_mul(root) <= side {
        root += 1;
    }
    // `root` is the first number whose square is above the limit, so the
    // largest side that fits is one less.
    (root - 1).max(1) as u32
}

/// The size of the memory of the device, in megabytes.
///
/// It is what the run was told (`CODEWEAVER_GPU_MEMORY_MB`), or the four
/// gigabytes of the table of the ADR. The drill of the faults needs it: the
/// memory is full at 95% of it.
pub fn device_megabytes() -> u64 {
    number(MEMORY_VARIABLE).unwrap_or(4096)
}

/// The number the environment says, if it says one.
fn number(variable: &str) -> Option<u64> {
    env::var(variable)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_of_the_adr_is_the_table_of_a_four_gigabyte_device() {
        let quotas = Quotas::scaled_to(4096);
        assert_eq!(quotas.glyphs, 256 * MEGABYTE);
        assert_eq!(quotas.images, 1024 * MEGABYTE);
        assert_eq!(quotas.model, 2048 * MEGABYTE);
        assert_eq!(quotas.scratch, 512 * MEGABYTE);
    }

    #[test]
    fn a_bigger_device_gets_a_bigger_table() {
        let quotas = Quotas::scaled_to(24 * 1024);
        assert_eq!(quotas.glyphs, 6 * 256 * MEGABYTE);
        assert_eq!(quotas.images, 6 * 1024 * MEGABYTE);
        // The room of the whole device is more than the sum of the four: the
        // driver and the desktop need the rest.
        assert!(quotas.total() < 24 * 1024 * MEGABYTE);
    }

    #[test]
    fn a_charge_that_fits_is_taken() {
        let mut ledger = Ledger::new(Quotas::BASE);
        assert!(ledger.charge(Use::Images, 1024, "a picture").is_ok());
        assert_eq!(ledger.used(Use::Images), 1024);
        assert!(ledger.degradations().is_empty());
    }

    #[test]
    fn a_charge_that_does_not_fit_is_refused_and_said() {
        let mut ledger = Ledger::new(Quotas::BASE);
        let said = ledger
            .charge(Use::Images, Quotas::BASE.images + 1, "a picture")
            .expect_err("the memory is not there");
        assert_eq!(said.purpose, Use::Images);
        assert_eq!(ledger.used(Use::Images), 0, "the memory was not taken");
        assert_eq!(ledger.degradations().len(), 1);
        assert!(said.line().contains("images"), "got {}", said.line());
    }

    #[test]
    fn the_memory_that_is_given_back_can_be_taken_again() {
        let mut ledger = Ledger::new(Quotas::BASE);
        ledger.charge(Use::Glyphs, 4096, "the atlas").ok();
        ledger.release(Use::Glyphs, 4096);
        assert_eq!(ledger.used(Use::Glyphs), 0);
        assert!(ledger.charge(Use::Glyphs, 4096, "the atlas").is_ok());
    }

    #[test]
    fn the_room_of_the_model_is_kept_for_the_model() {
        let quotas = Quotas::scaled_to(4096);
        let mut ledger = Ledger::new(quotas);
        // The pictures may not eat the room of the model: the model is in
        // another process, and the editor cannot see how much of it is there.
        assert!(
            ledger
                .charge(Use::Images, quotas.images, "the pictures")
                .is_ok()
        );
        assert_eq!(ledger.free(Use::Model), quotas.model);
        assert_eq!(ledger.used(Use::Model), 0);
    }

    #[test]
    fn the_degradations_are_taken_once() {
        let mut ledger = Ledger::new(Quotas::BASE);
        ledger
            .charge(Use::Scratch, Quotas::BASE.scratch + 1, "a buffer")
            .ok();
        assert_eq!(ledger.take_degradations().len(), 1);
        assert!(ledger.degradations().is_empty());
    }
}
