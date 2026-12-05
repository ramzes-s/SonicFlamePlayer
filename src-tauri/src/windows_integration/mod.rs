//! windows_integration/mod.rs — Windows OS Integration & Graceful Shutdown
//!
//! Includes:
//! 1. Windows Sleep Blocker (SetThreadExecutionState via Win32)
//! 2. Clean Application Shutdown & SQLite WAL Checkpoint (TRUNCATE)

use log::info;
use crate::commands::playback::AppState;

#[cfg(target_os = "windows")]
mod smtc;

#[cfg(target_os = "windows")]
pub use smtc::{init as init_smtc, set_playing as smtc_set_playing, set_position as smtc_set_position, set_stopped as smtc_set_stopped, shutdown as smtc_shutdown, update_track as smtc_update_track};

#[cfg(not(target_os = "windows"))]
pub fn init_smtc(_hwnd_isize: isize, _app: tauri::AppHandle, _player: std::sync::Arc<crate::audio::AudioPlayer>) {}
#[cfg(not(target_os = "windows"))]
pub fn smtc_update_track(_title: String, _artist: String, _album: String, _filepath: String, _duration_ms: u64, _position_ms: u64, _playing: bool) {}
#[cfg(not(target_os = "windows"))]
pub fn smtc_set_playing(_playing: bool, _position_ms: Option<u64>) {}
#[cfg(not(target_os = "windows"))]
pub fn smtc_set_stopped() {}
#[cfg(not(target_os = "windows"))]
pub fn smtc_set_position(_position_ms: u64) {}
#[cfg(not(target_os = "windows"))]
pub fn smtc_shutdown() {}

#[cfg(target_os = "windows")]
mod win32 {
    pub const ES_CONTINUOUS: u32 = 0x80000000;
    pub const ES_SYSTEM_REQUIRED: u32 = 0x00000001;

    extern "system" {
        pub fn SetThreadExecutionState(esFlags: u32) -> u32;
    }
}

pub fn enable_sleep_blocking() {
    #[cfg(target_os = "windows")]
    unsafe {
        win32::SetThreadExecutionState(win32::ES_CONTINUOUS | win32::ES_SYSTEM_REQUIRED);
    }
}

pub fn disable_sleep_blocking() {
    #[cfg(target_os = "windows")]
    unsafe {
        win32::SetThreadExecutionState(win32::ES_CONTINUOUS);
    }
}

/// Executes clean application teardown:
/// - Fades out & stops audio player stream
/// - Flushes SQLite WAL to main DB file via PRAGMA wal_checkpoint(TRUNCATE)
/// - Restores normal Windows power management
pub fn graceful_shutdown(state: &AppState) {
    info!("Starting graceful application shutdown...");

    // 1. Stop audio playback
    let _ = state.player.stop();

    // 2. Disable sleep blocker and clear Windows SMTC media session
    disable_sleep_blocking();
    smtc_shutdown();

    // 3. Flush SQLite WAL
    if let Ok(conn) = state.db.get() {
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        info!("SQLite WAL checkpoint (TRUNCATE) completed.");
    }

    info!("Graceful shutdown complete.");
}
