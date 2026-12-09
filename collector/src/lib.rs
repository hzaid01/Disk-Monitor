//! Reads Windows (Delivery Optimization, BITS, Windows Update) and runs the user's actions.
//! APIs and their admin needs are from SPIKE_RESULTS.md. Every function here blocks: call it off the UI thread.

mod actions;
mod net;
mod scan;
mod sources;
mod usn;

pub use net::NetTrace;
pub use scan::{background_priority, scan};
pub use usn::UsnJournal;

pub use actions::{cancel_bits, clear_do_cache, delete_path, do_bandwidth, do_cache_bytes, is_admin, open_update_settings, pause_updates, relaunch_as_admin, set_do_bandwidth_kbs, set_update_hidden};
pub use sources::{PendingUpdate, read_bits, read_do, read_updates};

pub type Result<T> = std::result::Result<T, String>;

/// COM must be initialised on every thread that touches BITS / Windows Update. MTA: these calls block anyway.
fn com_init() {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    // S_FALSE / RPC_E_CHANGED_MODE just mean COM is already set up on this thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}
