//! StrataOS Native GTK 4 Desktop Control Center & System Installer Library (`strata_desktop`).
//!
//! Builds on `strata_core` (zero-GUI core) to provide hardware probing, Btrfs snapshot
//! management, system diagnostics & drift auditing, multi-toolkit theming, live/preseed
//! installation, and native GTK 4 desktop UI.

pub use strata_core::{
    config, contract, hardware, installer, json, lock, schema, state, ProgressEvent, VERSION,
};

pub mod doctor;
pub(crate) mod gtk_ffi;
pub use gtk_ffi::init_check;
pub mod lifecycle;
pub mod packages;
pub mod snapshot;
pub mod theme;
pub mod ui;
