//! Build-time Nix Schema Contract (`modules/contract.nix` -> `STRATA_CONTRACT_JSON`).
//!
//! Single source of truth: every enum list, reserved username, and allowed preseed key
//! is parsed once at runtime from the Nix-generated JSON embedded at compile time.

use crate::json::JsonValue;
use std::sync::OnceLock;

const CONTRACT_JSON: &str = include_str!(env!("STRATA_CONTRACT_JSON"));

pub struct Contract {
    pub schema_version: i64,
    pub reserved_usernames: &'static [&'static str],
    pub profiles: &'static [&'static str],
    pub palettes: &'static [&'static str],
    pub kernels: &'static [&'static str],
    pub schedulers: &'static [&'static str],
    pub virtualization_types: &'static [&'static str],
    pub gpu_vendors: &'static [&'static str],
    pub hardening_levels: &'static [&'static str],
    pub persistence_presets: &'static [&'static str],
    pub dns_modes: &'static [&'static str],
    pub dns_over_tls_modes: &'static [&'static str],
    pub dnssec_modes: &'static [&'static str],
    pub recovery_schedules: &'static [&'static str],
    pub audio_profiles: &'static [&'static str],
    pub features: &'static [&'static str],
    pub preseed_allowed_keys: &'static [&'static str],
}

fn leak_str_list(doc: &JsonValue, path: &[&str]) -> &'static [&'static str] {
    let arr = doc
        .get_path(path)
        .and_then(|v| v.as_array())
        .unwrap_or_else(|| panic!("missing contract array at {:?}", path));
    let leaked: Vec<&'static str> = arr
        .iter()
        .filter_map(|v| v.as_str())
        .map(|s| -> &'static str { Box::leak(s.to_string().into_boxed_str()) })
        .collect();
    Box::leak(leaked.into_boxed_slice())
}

static CONTRACT: OnceLock<Contract> = OnceLock::new();

pub fn contract() -> &'static Contract {
    CONTRACT.get_or_init(|| {
        let doc = JsonValue::parse(CONTRACT_JSON)
            .expect("embedded STRATA_CONTRACT_JSON must be valid JSON");
        Contract {
            schema_version: doc
                .get("schemaVersion")
                .and_then(|v| v.as_i64())
                .unwrap_or(2),
            reserved_usernames: leak_str_list(&doc, &["username", "reserved"]),
            profiles: leak_str_list(&doc, &["profiles"]),
            palettes: leak_str_list(&doc, &["palettes"]),
            kernels: leak_str_list(&doc, &["kernels"]),
            schedulers: leak_str_list(&doc, &["schedulers"]),
            virtualization_types: leak_str_list(&doc, &["virtualizationTypes"]),
            gpu_vendors: leak_str_list(&doc, &["gpuVendors"]),
            hardening_levels: leak_str_list(&doc, &["hardeningLevels"]),
            persistence_presets: leak_str_list(&doc, &["persistencePresets"]),
            dns_modes: leak_str_list(&doc, &["dnsModes"]),
            dns_over_tls_modes: leak_str_list(&doc, &["dnsOverTlsModes"]),
            dnssec_modes: leak_str_list(&doc, &["dnssecModes"]),
            recovery_schedules: leak_str_list(&doc, &["recoverySchedules"]),
            audio_profiles: leak_str_list(&doc, &["audioProfiles"]),
            features: leak_str_list(&doc, &["features"]),
            preseed_allowed_keys: leak_str_list(&doc, &["preseedAllowedKeys"]),
        }
    })
}

pub fn reserved_usernames() -> &'static [&'static str] {
    contract().reserved_usernames
}
pub fn profiles() -> &'static [&'static str] {
    contract().profiles
}
pub fn palettes() -> &'static [&'static str] {
    contract().palettes
}
pub fn kernels() -> &'static [&'static str] {
    contract().kernels
}
pub fn schedulers() -> &'static [&'static str] {
    contract().schedulers
}
pub fn virt_types() -> &'static [&'static str] {
    contract().virtualization_types
}
pub fn gpu_vendors() -> &'static [&'static str] {
    contract().gpu_vendors
}
pub fn hardening_levels() -> &'static [&'static str] {
    contract().hardening_levels
}
pub fn persistence_presets() -> &'static [&'static str] {
    contract().persistence_presets
}
pub fn dns_modes() -> &'static [&'static str] {
    contract().dns_modes
}
pub fn dns_over_tls_modes() -> &'static [&'static str] {
    contract().dns_over_tls_modes
}
pub fn dnssec_modes() -> &'static [&'static str] {
    contract().dnssec_modes
}
pub fn recovery_schedules() -> &'static [&'static str] {
    contract().recovery_schedules
}
pub fn audio_profiles() -> &'static [&'static str] {
    contract().audio_profiles
}
pub fn features() -> &'static [&'static str] {
    contract().features
}
pub fn preseed_allowed_keys() -> &'static [&'static str] {
    contract().preseed_allowed_keys
}
