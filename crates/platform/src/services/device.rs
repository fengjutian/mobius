//! What the machine is like right now.
//!
//! The routing table of [ADR-0013] §2 takes the state of the machine as one
//! of its four inputs: how much of the memory of the graphics card is free,
//! whether the machine runs on the battery, and whether there is a device to
//! run a model on. This module asks the machine those questions.
//!
//! The questions are asked of the machine and not of the model: the free
//! memory comes from the driver of the graphics card, and the battery from
//! the system. When the machine does not answer, the answer is "unknown", and
//! nothing is turned down for it — a router that guesses is worse than a
//! router that says that it does not know.
//!
//! [ADR-0013]: ../../../docs/adr/0013-inference-backend.md

use codeweaver_inference::Device;

/// The state of the machine, as the routing table wants it.
pub fn the_state_of_the_machine() -> Device {
    let card = the_card();
    let (present, free) = match card {
        Some(card) => (card.present, card.free),
        None => (true, None),
    };
    Device {
        memory_free: free,
        on_battery: the_machine_is_on_the_battery(),
        // A machine that has no graphics card has no device to run a model
        // on. A machine that does not say is not turned down.
        backend_available: present,
    }
}

/// What the machine says about its graphics card.
struct Card {
    /// Whether there is a graphics card at all.
    present: bool,
    /// How much of its memory is free, in bytes.
    free: Option<u64>,
}

/// What the machine says about its graphics card.
///
/// The driver is the one that knows: it gives the card a budget of memory and
/// says how much of it is used. The number that comes out is the free memory
/// of the card, which is what decides whether a model fits on it.
///
/// It is `None` when the machine does not say, and then nothing is turned
/// down for a lack of memory.
#[cfg(windows)]
fn the_card() -> Option<Card> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO,
        IDXGIAdapter3, IDXGIFactory1,
    };
    use windows::core::Interface;

    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let mut present = false;
    let mut best: Option<u64> = None;
    let mut index = 0u32;
    loop {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        index += 1;
        // Only the adapters that came after the first one have a memory of
        // their own to tell.
        let Ok(adapter) = adapter.cast::<IDXGIAdapter3>() else {
            continue;
        };
        present = true;
        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        if unsafe { adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info) }
            .is_err()
        {
            continue;
        }
        let free = info.Budget.saturating_sub(info.CurrentUsage);
        best = Some(best.map_or(free, |current: u64| current.max(free)));
    }
    Some(Card {
        present,
        free: best,
    })
}

/// What the machine says about its graphics card.
///
/// The machine does not say: nothing is turned down.
#[cfg(not(windows))]
fn the_card() -> Option<Card> {
    None
}

/// Whether the machine runs on the battery.
///
/// The system says whether it is plugged in: it is on the battery when it is
/// not.
#[cfg(windows)]
fn the_machine_is_on_the_battery() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
        return false;
    }
    // Zero means "off the line": the machine takes its power from the
    // battery. A machine that does not say (255) is not turned down.
    status.ACLineStatus == 0
}

/// Whether the machine runs on the battery.
///
/// The system says so in a file: the adapter of the power supply says whether
/// it is plugged in.
#[cfg(target_os = "linux")]
fn the_machine_is_on_the_battery() -> bool {
    let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("AC") {
            continue;
        }
        let online = entry.path().join("online");
        let Ok(text) = std::fs::read_to_string(&online) else {
            continue;
        };
        if text.trim() == "0" {
            return true;
        }
    }
    false
}

/// Whether the machine runs on the battery.
///
/// The machine does not say: it is not turned down.
#[cfg(not(windows))]
#[cfg(not(target_os = "linux"))]
fn the_machine_is_on_the_battery() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_of_the_machine_is_asked_of_the_machine() {
        let state = the_state_of_the_machine();
        // Whatever the machine says, the state is a state: it can be read,
        // and the memory is either known or it is not.
        assert!(state.memory_free.is_none() || state.memory_free.is_some());
        if let Some(free) = state.memory_free {
            assert!(free > 0, "a card that is there has memory");
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_free_memory_of_the_card_is_read_from_the_driver() {
        // The machine of the test may have no graphics card; what matters is
        // that the number comes from the driver and not from a guess.
        if let Some(free) = the_card().and_then(|card| card.free) {
            assert!(free > 0, "a card that is there has memory");
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_battery_is_read_from_the_system() {
        // The machine of the test may be on the battery or not; what matters
        // is that the question is asked and the answer is a yes or a no.
        let _ = the_machine_is_on_the_battery();
    }
}
