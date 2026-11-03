//! StrataOS Native Control Plane Library (`strata_cli`).
//! Zero-external-dependency implementation providing RFC 8259 JSON parsing/serialization,
//! 4-layer configuration resolution, Schema v1/v2 validation, transactional manifest
//! mutation, Btrfs snapshot management, system diagnostics (`doctor`/`audit`),
//! live/preseed installation (`strata-install`), and multi-toolkit runtime theming (`strata-theme`).

pub mod config;
pub mod doctor;
pub mod installer;
pub mod json;
pub mod lifecycle;
pub mod schema;
pub mod snapshot;
pub mod state;
pub mod term;
pub mod theme;

pub const VERSION: &str = "2.0.0";

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILURE: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_LOCKED: i32 = 4;
pub const EXIT_CANCELLED: i32 = 130;
