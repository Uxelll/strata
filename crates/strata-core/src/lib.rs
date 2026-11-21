//! StrataOS Zero-GUI Core Library (`strata_core`).
//!
//! Shared by both `strata-priv-helper` (root Polkit helper, zero GTK linkage)
//! and `strata-desktop` (unprivileged GTK 4 Control Center & System Installer).

pub mod config;
pub mod contract;
pub mod hardware;
pub mod installer;
pub mod json;
pub mod lock;
pub mod schema;
pub mod state;

pub const VERSION: &str = "2.0.0";

#[derive(Clone, Debug)]
pub struct ProgressEvent {
    pub percent: usize,
    pub phase: String,
    pub detail: String,
    pub log_line: Option<String>,
}
