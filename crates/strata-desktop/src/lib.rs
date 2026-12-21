//! StrataOS Native GPUI Desktop Control Center & System Installer Library (`strata_desktop`).
//!
//! Builds on `strata_core` (zero-GUI core) to provide hardware probing, Btrfs snapshot
//! management, system diagnostics & drift auditing, multi-toolkit theming, live/preseed
//! installation, and native GPUI desktop UI.

#![forbid(unsafe_code)]

pub use strata_core::{
    config, contract, hardware, installer, json, lock, schema, state, ProgressEvent, VERSION,
};

pub mod appstream;
pub mod devenv;
pub mod doctor;
pub mod lifecycle;
pub mod packages;
pub mod snapshot;
pub mod tack;
pub mod telemetry;
pub mod theme;
pub mod ui;

/// Returns true if a supported display server (`WAYLAND_DISPLAY`, `DISPLAY`, or
/// `ZED_HEADLESS`) is configured for GPUI initialization.
pub fn init_check() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var_os("ZED_HEADLESS").is_some()
}
