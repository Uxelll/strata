//! Build-time Nix Schema Contract (`modules/contract.nix` -> `STRATA_CONTRACT_JSON`).
//!
//! Single source of truth: every enum list, reserved username, and allowed preseed key
//! is deserialized zero-copy from the embedded `'static` JSON with zero `Box::leak`.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const CONTRACT_JSON: &str = include_str!(env!("STRATA_CONTRACT_JSON"));

#[derive(Deserialize)]
struct UsernameSection<'a> {
    #[serde(borrow)]
    reserved: Vec<&'a str>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawContract<'a> {
    schema_version: i64,
    #[serde(borrow)]
    editions: Vec<&'a str>,
    #[serde(borrow)]
    username: UsernameSection<'a>,
    #[serde(borrow)]
    profiles: Vec<&'a str>,
    #[serde(borrow)]
    palettes: Vec<&'a str>,
    #[serde(borrow)]
    kernels: Vec<&'a str>,
    #[serde(borrow)]
    schedulers: Vec<&'a str>,
    #[serde(borrow)]
    virtualization_types: Vec<&'a str>,
    #[serde(borrow)]
    gpu_vendors: Vec<&'a str>,
    #[serde(borrow)]
    hardening_levels: Vec<&'a str>,
    #[serde(borrow)]
    persistence_presets: Vec<&'a str>,
    #[serde(borrow)]
    dns_modes: Vec<&'a str>,
    #[serde(borrow)]
    dns_over_tls_modes: Vec<&'a str>,
    #[serde(borrow)]
    dnssec_modes: Vec<&'a str>,
    #[serde(borrow)]
    recovery_schedules: Vec<&'a str>,
    #[serde(borrow)]
    desktop_environments: Vec<&'a str>,
    #[serde(borrow)]
    audio_profiles: Vec<&'a str>,
    #[serde(borrow)]
    features: Vec<&'a str>,
    #[serde(borrow)]
    tack_names: Vec<&'a str>,
    #[serde(borrow)]
    preseed_allowed_keys: Vec<&'a str>,
    #[serde(borrow)]
    retired_fields: BTreeMap<&'a str, Vec<&'a str>>,
}

pub struct Contract {
    pub schema_version: i64,
    editions: Vec<&'static str>,
    reserved_usernames: Vec<&'static str>,
    profiles: Vec<&'static str>,
    palettes: Vec<&'static str>,
    kernels: Vec<&'static str>,
    schedulers: Vec<&'static str>,
    virtualization_types: Vec<&'static str>,
    gpu_vendors: Vec<&'static str>,
    hardening_levels: Vec<&'static str>,
    persistence_presets: Vec<&'static str>,
    dns_modes: Vec<&'static str>,
    dns_over_tls_modes: Vec<&'static str>,
    dnssec_modes: Vec<&'static str>,
    recovery_schedules: Vec<&'static str>,
    desktop_environments: Vec<&'static str>,
    audio_profiles: Vec<&'static str>,
    features: Vec<&'static str>,
    pub(crate) tack_names: Vec<&'static str>,
    preseed_allowed_keys: Vec<&'static str>,
    pub(crate) retired_fields: BTreeMap<&'static str, Vec<&'static str>>,
}

static CONTRACT: OnceLock<Contract> = OnceLock::new();

pub fn contract() -> &'static Contract {
    CONTRACT.get_or_init(|| {
        let raw: RawContract<'static> = serde_json::from_str(CONTRACT_JSON).unwrap_or_else(|e| {
            eprintln!("fatal: embedded STRATA_CONTRACT_JSON is invalid: {e}");
            std::process::exit(1);
        });
        Contract {
            schema_version: raw.schema_version,
            editions: raw.editions,
            reserved_usernames: raw.username.reserved,
            profiles: raw.profiles,
            palettes: raw.palettes,
            kernels: raw.kernels,
            schedulers: raw.schedulers,
            virtualization_types: raw.virtualization_types,
            gpu_vendors: raw.gpu_vendors,
            hardening_levels: raw.hardening_levels,
            persistence_presets: raw.persistence_presets,
            dns_modes: raw.dns_modes,
            dns_over_tls_modes: raw.dns_over_tls_modes,
            dnssec_modes: raw.dnssec_modes,
            recovery_schedules: raw.recovery_schedules,
            desktop_environments: raw.desktop_environments,
            audio_profiles: raw.audio_profiles,
            features: raw.features,
            tack_names: raw.tack_names,
            preseed_allowed_keys: raw.preseed_allowed_keys,
            retired_fields: raw.retired_fields,
        }
    })
}

pub fn editions() -> &'static [&'static str] {
    &contract().editions
}
pub fn reserved_usernames() -> &'static [&'static str] {
    &contract().reserved_usernames
}
pub fn profiles() -> &'static [&'static str] {
    &contract().profiles
}
pub fn palettes() -> &'static [&'static str] {
    &contract().palettes
}
pub fn kernels() -> &'static [&'static str] {
    &contract().kernels
}
pub fn schedulers() -> &'static [&'static str] {
    &contract().schedulers
}
pub fn virt_types() -> &'static [&'static str] {
    &contract().virtualization_types
}
pub fn gpu_vendors() -> &'static [&'static str] {
    &contract().gpu_vendors
}
pub fn hardening_levels() -> &'static [&'static str] {
    &contract().hardening_levels
}
pub fn persistence_presets() -> &'static [&'static str] {
    &contract().persistence_presets
}
pub fn dns_modes() -> &'static [&'static str] {
    &contract().dns_modes
}
pub fn dns_over_tls_modes() -> &'static [&'static str] {
    &contract().dns_over_tls_modes
}
pub fn dnssec_modes() -> &'static [&'static str] {
    &contract().dnssec_modes
}
pub fn recovery_schedules() -> &'static [&'static str] {
    &contract().recovery_schedules
}
pub fn desktop_environments() -> &'static [&'static str] {
    &contract().desktop_environments
}

pub fn audio_profiles() -> &'static [&'static str] {
    &contract().audio_profiles
}
pub fn features() -> &'static [&'static str] {
    &contract().features
}
pub fn preseed_allowed_keys() -> &'static [&'static str] {
    &contract().preseed_allowed_keys
}
