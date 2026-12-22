//! StrataOS Canonical Schema v2 Validator.
//! Driven directly by `crate::contract` (generated from `modules/contract.nix`).

use crate::contract::{
    audio_profiles, dns_modes, dns_over_tls_modes, dnssec_modes, editions, features, gpu_vendors,
    hardening_levels, kernels, palettes, persistence_presets, preseed_allowed_keys, profiles,
    recovery_schedules, reserved_usernames, schedulers, virt_types,
};
use crate::json::JsonValue;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TackRevision {
    pub rev: String,
    pub nar_hash: String,
}

impl TackRevision {
    fn valid(&self) -> bool {
        self.rev.len() == 40
            && self
                .rev
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            && self.nar_hash.strip_prefix("sha256-").is_some_and(|s| {
                let bytes = s.as_bytes();
                bytes.len() == 44
                    && bytes[..42]
                        .iter()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/'))
                    && b"AEIMQUYcgkosw048".contains(&bytes[42])
                    && bytes[43] == b'='
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct TackSelection {
    pub current: TackRevision,
    #[serde(default)]
    pub previous: Option<TackRevision>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct TackSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub pins: std::collections::BTreeMap<String, TackSelection>,
}

impl TackSettings {
    pub fn from_manifest(doc: &JsonValue) -> Result<Self, String> {
        let Some(value) = doc.get("tack") else {
            return Ok(Self::default());
        };
        if !value.is_object() {
            return Err("Invalid Tack settings: expected an object".into());
        }
        if let Some(pins) = value.get("pins").and_then(JsonValue::as_object) {
            for (name, selection) in pins {
                if !selection.is_object()
                    || !selection.get("current").is_some_and(JsonValue::is_object)
                    || !matches!(
                        selection.get("previous"),
                        None | Some(JsonValue::Null | JsonValue::Object(_))
                    )
                {
                    return Err(format!("Invalid Tack selection: {name}"));
                }
            }
        }
        let settings: Self = serde_json::from_str(&value.to_string_compact())
            .map_err(|e| format!("Invalid Tack settings: {e}"))?;
        for (name, pin) in &settings.pins {
            if !crate::contract::contract()
                .tack_names
                .contains(&name.as_str())
                || !pin.current.valid()
                || !pin.previous.as_ref().is_none_or(TackRevision::valid)
            {
                return Err(format!("Invalid Tack selection: {name}"));
            }
        }
        Ok(settings)
    }
}

pub const DSCP_MODES: &[&str] = &["ef", "cs5", "cs6"];
pub const DESKTOP_MOTION_PROFILES: &[&str] = &["standard", "reduced-motion"];
pub const VRR_MODES: &[&str] = &["automatic", "always", "never"];
pub const ROTATIONS: &[&str] = &["normal", "left", "right", "inverted"];

pub(crate) fn has_strict_dns_conflict(dns: Option<&str>, dns_over_tls: Option<&str>) -> bool {
    dns.unwrap_or("system") == "system" && dns_over_tls == Some("strict")
}

pub fn is_valid_hostname(s: &str) -> bool {
    if s.is_empty() || s.len() > 63 {
        return false;
    }
    let bytes = s.as_bytes();
    if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        return false;
    }
    if !bytes[bytes.len() - 1].is_ascii_lowercase() && !bytes[bytes.len() - 1].is_ascii_digit() {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

pub fn is_valid_username(s: &str) -> bool {
    if s.is_empty() || s.len() > 31 {
        return false;
    }
    if reserved_usernames().contains(&s) {
        return false;
    }
    let bytes = s.as_bytes();
    if !(bytes[0].is_ascii_lowercase() || bytes[0] == b'_') {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-')
}

pub fn is_valid_timezone(s: &str) -> bool {
    if s.is_empty() || s.starts_with('/') || s.contains("..") {
        return false;
    }
    if s == "UTC" || s == "GMT" {
        return true;
    }
    let valid_seg = |seg: &str| -> bool {
        !seg.is_empty()
            && seg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'+' || b == b'-')
    };
    if let Some(rest) = s.strip_prefix("Etc/") {
        return valid_seg(rest);
    }
    let parts: Vec<&str> = s.split('/').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return false;
    }
    let valid_region = matches!(
        parts[0],
        "Africa"
            | "America"
            | "Antarctica"
            | "Arctic"
            | "Asia"
            | "Atlantic"
            | "Australia"
            | "Europe"
            | "Indian"
            | "Pacific"
    );
    valid_region && parts[1..].iter().all(|p| valid_seg(p))
}

pub fn is_valid_pkg_attr(s: &str) -> bool {
    if s.is_empty()
        || s.starts_with('.')
        || s.ends_with('.')
        || s.starts_with('-')
        || s.contains("..")
    {
        return false;
    }
    s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'+' || b == b'.')
}

pub fn is_valid_system_persist_path(p: &str) -> bool {
    if !p.starts_with('/') || p.len() <= 1 || p.ends_with('/') {
        return false;
    }
    if p.contains("//") || p.contains("..") || p.contains('\n') || p.contains('\0') {
        return false;
    }
    if p == "/persist"
        || p.starts_with("/persist/")
        || p == "/nix"
        || p.starts_with("/nix/")
        || p == "/etc/strata"
        || p.starts_with("/etc/strata/")
    {
        return false;
    }
    p.split('/')
        .skip(1)
        .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

pub fn is_valid_user_persist_path(p: &str) -> bool {
    if p.is_empty() || p.starts_with('/') || p.ends_with('/') {
        return false;
    }
    if p.contains("//") || p.contains("..") || p.contains('\n') || p.contains('\0') {
        return false;
    }
    p.split('/')
        .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

pub fn is_valid_pci_bus_id(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("PCI:") else {
        return false;
    };
    let parts: Vec<&str> = rest.split(':').collect();
    if parts.len() != 3 {
        return false;
    }
    parts
        .iter()
        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

pub fn is_valid_ssh_key(s: &str) -> bool {
    if s.is_empty()
        || s.contains('\n')
        || s.contains('\r')
        || s.as_bytes()
            .first()
            .map(|b| b.is_ascii_whitespace())
            .unwrap_or(true)
    {
        return false;
    }
    let Some((key_type, rest)) = s.split_once(' ') else {
        return false;
    };
    let blob = rest.split([' ', '\t']).next().unwrap_or("");
    let valid_type = matches!(
        key_type,
        "ssh-ed25519"
            | "ssh-rsa"
            | "ecdsa-sha2-nistp256"
            | "ecdsa-sha2-nistp384"
            | "ecdsa-sha2-nistp521"
            | "sk-ssh-ed25519@openssh.com"
            | "sk-ecdsa-sha2-nistp256@openssh.com"
    );
    valid_type
        && !blob.is_empty()
        && blob
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
}

fn parse_strict_port(seg: &str) -> Option<u32> {
    if seg.is_empty() || seg.starts_with('0') || !seg.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port = seg.parse::<u32>().ok()?;
    (1..=65535).contains(&port).then_some(port)
}

pub fn is_valid_port_spec(s: &str) -> bool {
    if let Some((lo_s, hi_s)) = s.split_once('-') {
        let Some(lo) = parse_strict_port(lo_s) else {
            return false;
        };
        let Some(hi) = parse_strict_port(hi_s) else {
            return false;
        };
        lo <= hi
    } else {
        parse_strict_port(s).is_some()
    }
}

pub fn is_valid_rtt(s: &str) -> bool {
    let num_part = if let Some(n) = s.strip_suffix("us") {
        n
    } else if let Some(n) = s.strip_suffix("ms") {
        n
    } else if let Some(n) = s.strip_suffix('s') {
        n
    } else {
        return false;
    };
    !num_part.is_empty() && num_part.bytes().all(|b| b.is_ascii_digit())
}

fn check_bool(doc: &JsonValue, path: &[&str], label: &str, errors: &mut Vec<String>) {
    if let Some(val) = doc.get_path(path) {
        if val.as_bool().is_none() {
            errors.push(format!("{} must be a boolean", label));
        }
    }
}

fn check_int_range(
    doc: &JsonValue,
    path: &[&str],
    min: i64,
    max: i64,
    label: &str,
    errors: &mut Vec<String>,
) {
    if let Some(val) = doc.get_path(path) {
        match val.as_i64() {
            Some(v) if (min..=max).contains(&v) => {}
            _ => errors.push(format!(
                "{} must be an integer between {} and {}",
                label, min, max
            )),
        }
    }
}

fn check_enum(
    doc: &JsonValue,
    path: &[&str],
    allowed: &[&str],
    label: &str,
    errors: &mut Vec<String>,
) {
    if let Some(val) = doc.get_path(path) {
        match val.as_str() {
            Some(s) if allowed.contains(&s) => {}
            _ => errors.push(format!("{} must be one of: {}", label, allowed.join(", "))),
        }
    }
}

fn check_port_list(doc: &JsonValue, path: &[&str], label: &str, errors: &mut Vec<String>) {
    if let Some(val) = doc.get_path(path) {
        if let Some(arr) = val.as_array() {
            for p in arr {
                match p.as_str() {
                    Some(s) if is_valid_port_spec(s) => {}
                    _ => errors.push(format!(
                        "{} contains an invalid port or range (expected 1..65535 without leading zeros)",
                        label
                    )),
                }
            }
        } else {
            errors.push(format!("{} must be an array of strings", label));
        }
    }
}

pub fn validate_manifest(doc: &JsonValue) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    if doc.as_object().is_none() {
        return Err(vec!["manifest root must be a JSON object".into()]);
    }

    if let Some(sv) = doc.get("schemaVersion") {
        if sv.as_i64() != Some(2) {
            errors.push("schemaVersion must be integer 2".into());
        }
    }

    if let Some(ed) = doc.get("edition") {
        match ed.as_str() {
            Some(s) if editions().contains(&s) => {}
            _ => errors.push(format!("edition must be one of: {}", editions().join(", "))),
        }
    }

    if let Some(h) = doc.get("hostname") {
        match h.as_str() {
            Some(s) if is_valid_hostname(s) => {}
            _ => {
                errors.push("hostname must match RFC 1123 lowercase format (e.g. 'strata')".into())
            }
        }
    }

    if let Some(u) = doc.get("username") {
        match u.as_str() {
            Some(s) if is_valid_username(s) => {}
            Some(s) if reserved_usernames().contains(&s) => {
                errors.push(format!("username '{}' is a reserved system account", s));
            }
            _ => errors
                .push("username must match ^[a-z_][a-z0-9_-]{0,30}$ and not be reserved".into()),
        }
    }

    if let Some(tz) = doc.get("timezone") {
        match tz.as_str() {
            Some(s) if is_valid_timezone(s) => {}
            _ => errors.push(
                "timezone must be a valid IANA identifier (e.g. 'UTC', 'Europe/Berlin', 'America/New_York')"
                    .into(),
            ),
        }
    }

    if let Some(p) = doc.get("profile") {
        match p.as_str() {
            Some(s) if profiles().contains(&s) => {}
            _ => errors.push(format!("profile must be one of: {}", profiles().join(", "))),
        }
    }

    let disk_val = doc.get_path(&["storage", "disk"]);
    match disk_val.and_then(|v| v.as_str()) {
        Some(d)
            if d.starts_with("/dev/")
                && d.len() > 5
                && !d.contains("..")
                && !d.contains("//")
                && d.bytes().all(|b| {
                    b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'.')
                }) => {}
        _ => errors.push("storage.disk must be a valid block device path under /dev/".into()),
    }

    if let Some(zp) = doc.get_path(&["storage", "zramPercent"]) {
        match zp.as_i64() {
            Some(v) if (10..=200).contains(&v) => {}
            _ => errors.push("storage.zramPercent must be an integer between 10 and 200".into()),
        }
    }
    if let Some(zm) = doc.get_path(&["storage", "zramMaxGiB"]) {
        match zm.as_i64() {
            Some(v) if v >= 1 => {}
            _ => errors.push("storage.zramMaxGiB must be a positive integer".into()),
        }
    }
    for (key, label) in [
        ("tmpfsRootSize", "storage.tmpfsRootSize"),
        ("tmpfsTmpSize", "storage.tmpfsTmpSize"),
    ] {
        if let Some(val) = doc.get_path(&["storage", key]) {
            let valid = val.as_str().is_some_and(|s| {
                if let Some(pct) = s.strip_suffix('%') {
                    pct.parse::<u64>().is_ok_and(|n| (1..=100).contains(&n))
                } else {
                    let num = s.trim_end_matches(['k', 'K', 'm', 'M', 'g', 'G']);
                    s.len() - num.len() <= 1 && num.parse::<u64>().is_ok_and(|n| n > 0)
                }
            });
            if !valid {
                errors.push(format!("{label} must be a positive tmpfs size (e.g. '25%' or '4G')"));
            }
        }
    }
    check_bool(doc, &["storage", "smartd"], "storage.smartd", &mut errors);
    check_bool(doc, &["storage", "tpm2Unlock"], "storage.tpm2Unlock", &mut errors);
    check_bool(doc, &["storage", "btrfsAutoBalance"], "storage.btrfsAutoBalance", &mut errors);
    let enc_on = doc.bool_at(&["storage", "encryption"]).unwrap_or(false);
    if doc.bool_at(&["storage", "tpm2Unlock"]) == Some(true) && !enc_on {
        errors.push("storage.tpm2Unlock requires storage.encryption = true".into());
    }

    if let Some(dp) = doc.get_path(&["desktop", "profile"]) {
        match dp.as_str() {
            Some(s) if DESKTOP_MOTION_PROFILES.contains(&s) => {}
            _ => errors.push(format!(
                "desktop.profile must be one of: {}",
                DESKTOP_MOTION_PROFILES.join(", ")
            )),
        }
    }
    check_enum(
        doc,
        &["desktop", "environment"],
        crate::contract::desktop_environments(),
        "desktop.environment",
        &mut errors,
    );
    check_enum(
        doc,
        &["desktop", "audioProfile"],
        audio_profiles(),
        "desktop.audioProfile",
        &mut errors,
    );
    check_bool(
        doc,
        &["desktop", "kdeConnect"],
        "desktop.kdeConnect",
        &mut errors,
    );
    if let Some(nl) = doc.get_path(&["desktop", "nightLight"]) {
        if nl.as_object().is_none() {
            errors.push("desktop.nightLight must be an object".into());
        } else {
            check_bool(
                doc,
                &["desktop", "nightLight", "enable"],
                "desktop.nightLight.enable",
                &mut errors,
            );
            check_int_range(
                doc,
                &["desktop", "nightLight", "temperature"],
                1500,
                6500,
                "desktop.nightLight.temperature",
                &mut errors,
            );
        }
    }

    if let Some(pal) = doc.get_path(&["theme", "palette"]) {
        match pal.as_str() {
            Some(s) if palettes().contains(&s) => {}
            _ => errors.push(format!(
                "theme.palette must be one of: {}",
                palettes().join(", ")
            )),
        }
    }

    let gpu_val = doc.get_path(&["hardware", "gpu"]);
    let mut has_nvidia = false;
    let mut has_intel = false;
    let mut has_amd = false;
    if let Some(arr) = gpu_val.and_then(|v| v.as_array()) {
        for item in arr {
            match item.as_str() {
                Some(g) if gpu_vendors().contains(&g) => {
                    if g == "nvidia" {
                        has_nvidia = true;
                    }
                    if g == "intel" {
                        has_intel = true;
                    }
                    if g == "amd" {
                        has_amd = true;
                    }
                }
                _ => errors.push("hardware.gpu entries must be 'intel', 'amd', or 'nvidia'".into()),
            }
        }
    } else if gpu_val.is_some() {
        errors.push("hardware.gpu must be an array of strings".into());
    }

    let prime_obj = doc.get_path(&["hardware", "prime"]);
    let mut nvidia_bus_ok = false;
    let mut intel_bus_ok = false;
    let mut amd_bus_ok = false;
    if let Some(p) = prime_obj {
        if p.as_object().is_none() && !p.is_null() {
            errors.push("hardware.prime must be an object".into());
        } else {
            for field in ["intelBusId", "amdgpuBusId", "nvidiaBusId"] {
                if let Some(val) = p.get(field) {
                    if !val.is_null() {
                        if let Some(s) = val.as_str() {
                            if is_valid_pci_bus_id(s) {
                                match field {
                                    "nvidiaBusId" => nvidia_bus_ok = true,
                                    "intelBusId" => intel_bus_ok = true,
                                    "amdgpuBusId" => amd_bus_ok = true,
                                    _ => {}
                                }
                            } else {
                                errors.push(format!(
                                    "prime.{} '{}' must match PCI:bus:device:function (decimal)",
                                    field, s
                                ));
                            }
                        } else {
                            errors.push(format!("prime.{} must be string or null", field));
                        }
                    }
                }
            }
        }
    }
    let igpu_bus_ok = (has_intel && intel_bus_ok) || (has_amd && amd_bus_ok);
    if has_nvidia && (has_intel || has_amd) && !(nvidia_bus_ok && igpu_bus_ok) {
        errors.push(
            "Hybrid GPU (nvidia + intel/amd) requires hardware.prime.nvidiaBusId and matching intelBusId/amdgpuBusId"
                .into(),
        );
    }

    if let Some(v) = doc.get_path(&["hardware", "virtualization"]) {
        match v.as_str() {
            Some(s) if virt_types().contains(&s) => {}
            _ => errors.push(format!(
                "hardware.virtualization must be one of: {}",
                virt_types().join(", ")
            )),
        }
    }

    if let Some(k) = doc.get_path(&["hardware", "kernel"]) {
        match k.as_str() {
            Some(s) if kernels().contains(&s) => {}
            _ => errors.push("hardware.kernel must be 'latest' or 'lts'".into()),
        }
    }
    check_bool(
        doc,
        &["hardware", "thunderbolt"],
        "hardware.thunderbolt",
        &mut errors,
    );
    check_bool(
        doc,
        &["hardware", "sensors"],
        "hardware.sensors",
        &mut errors,
    );
    if let Some(lim) = doc.get_path(&["hardware", "batteryChargeLimit"]) {
        if !lim.is_null() {
            check_int_range(
                doc,
                &["hardware", "batteryChargeLimit"],
                40,
                100,
                "hardware.batteryChargeLimit",
                &mut errors,
            );
        }
    }

    if let Some(h) = doc.get_path(&["security", "hardening"]) {
        match h.as_str() {
            Some(s) if hardening_levels().contains(&s) => {}
            _ => errors.push(format!(
                "security.hardening must be one of: {}",
                hardening_levels().join(", ")
            )),
        }
    }
    check_port_list(
        doc,
        &["security", "allowedTcpPorts"],
        "security.allowedTcpPorts",
        &mut errors,
    );
    check_port_list(
        doc,
        &["security", "allowedUdpPorts"],
        "security.allowedUdpPorts",
        &mut errors,
    );
    check_bool(
        doc,
        &["security", "apparmor"],
        "security.apparmor",
        &mut errors,
    );
    check_bool(
        doc,
        &["security", "usbGuard"],
        "security.usbGuard",
        &mut errors,
    );
    check_bool(doc, &["security", "fido2"], "security.fido2", &mut errors);
    check_bool(doc, &["security", "auditd"], "security.auditd", &mut errors);

    let mut extra_user_ssh_keys = 0usize;
    if let Some(users_val) = doc.get("extraUsers") {
        if let Some(arr) = users_val.as_array() {
            for u in arr {
                if let Some(keys_val) = u.get("authorizedKeys") {
                    if let Some(keys) = keys_val.as_array() {
                        for k in keys {
                            match k.as_str() {
                                Some(s) if is_valid_ssh_key(s) => extra_user_ssh_keys += 1,
                                _ => errors.push(
                                    "extraUsers[].authorizedKeys contains an invalid OpenSSH public key"
                                        .into(),
                                ),
                            }
                        }
                    } else {
                        errors
                            .push("extraUsers[].authorizedKeys must be an array of strings".into());
                    }
                }
            }
        }
    }

    if let Some(ssh) = doc.get_path(&["security", "ssh"]) {
        if ssh.as_object().is_some() {
            let enabled = ssh.get("enable").and_then(|v| v.as_bool()).unwrap_or(false);
            let pw_auth = ssh
                .get("passwordAuthentication")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let mut key_count = extra_user_ssh_keys;
            if let Some(keys_val) = ssh.get("authorizedKeys") {
                if let Some(keys) = keys_val.as_array() {
                    for k in keys {
                        match k.as_str() {
                            Some(s) if is_valid_ssh_key(s) => key_count += 1,
                            _ => errors.push(
                                "security.ssh.authorizedKeys contains an invalid OpenSSH public key"
                                    .into(),
                            ),
                        }
                    }
                } else {
                    errors.push("security.ssh.authorizedKeys must be an array of strings".into());
                }
            }
            if enabled && !pw_auth && key_count == 0 {
                errors.push(
                    "SSH lockout prevention: passwordAuthentication cannot be false when authorizedKeys is empty"
                        .into(),
                );
            }
            check_int_range(
                doc,
                &["security", "ssh", "port"],
                1,
                65535,
                "security.ssh.port",
                &mut errors,
            );
        } else {
            errors.push("security.ssh must be an object".into());
        }
    }

    if let Some(feat_obj) = doc.get("features") {
        if feat_obj.as_object().is_none() {
            errors.push("features must be an object".into());
        } else {
            for &feat in features() {
                check_bool(
                    doc,
                    &["features", feat],
                    &format!("features.{}", feat),
                    &mut errors,
                );
            }
        }
    }

    if let Some(preset) = doc.get_path(&["persistence", "preset"]) {
        match preset.as_str() {
            Some(s) if persistence_presets().contains(&s) => {}
            _ => errors.push(format!(
                "persistence.preset must be one of: {}",
                persistence_presets().join(", ")
            )),
        }
    }
    for sys_field in ["directories", "files"] {
        if let Some(val) = doc.get_path(&["persistence", sys_field]) {
            if let Some(arr) = val.as_array() {
                for item in arr {
                    match item.as_str() {
                        Some(p) if is_valid_system_persist_path(p) => {}
                        _ => errors.push(format!(
                            "persistence.{} entries must be normalized absolute paths without '..', '//', '/persist', '/nix', or '/etc/strata'",
                            sys_field
                        )),
                    }
                }
            } else {
                errors.push(format!(
                    "persistence.{} must be an array of strings",
                    sys_field
                ));
            }
        }
    }
    for usr_field in ["directories", "files"] {
        if let Some(val) = doc.get_path(&["persistence", "user", usr_field]) {
            if let Some(arr) = val.as_array() {
                for item in arr {
                    match item.as_str() {
                        Some(p) if is_valid_user_persist_path(p) => {}
                        _ => errors.push(format!(
                            "persistence.user.{} entries must be normalized relative paths without leading '/', '.', or '..'",
                            usr_field
                        )),
                    }
                }
            } else {
                errors.push(format!(
                    "persistence.user.{} must be an array of strings",
                    usr_field
                ));
            }
        }
    }
    let extract_strs = |path: &[&str]| -> Vec<&str> {
        doc.get_path(path)
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|x| x.as_str()).collect())
            .unwrap_or_default()
    };
    let sys_dirs = extract_strs(&["persistence", "directories"]);
    let sys_files = extract_strs(&["persistence", "files"]);
    let mut sys_overlap: Vec<&str> = Vec::new();
    for d in sys_dirs {
        if sys_files.contains(&d) && !sys_overlap.contains(&d) {
            sys_overlap.push(d);
            errors.push(format!(
                "persistence path '{}' cannot appear in both persistence.directories and persistence.files",
                d
            ));
        }
    }
    let user_dirs = extract_strs(&["persistence", "user", "directories"]);
    let user_files = extract_strs(&["persistence", "user", "files"]);
    let mut user_overlap: Vec<&str> = Vec::new();
    for d in user_dirs {
        if user_files.contains(&d) && !user_overlap.contains(&d) {
            user_overlap.push(d);
            errors.push(format!(
                "persistence user path '{}' cannot appear in both persistence.user.directories and persistence.user.files",
                d
            ));
        }
    }

    if let Some(dns) = doc.get_path(&["network", "dns"]) {
        match dns.as_str() {
            Some(s) if dns_modes().contains(&s) => {}
            _ => errors.push(format!(
                "network.dns must be one of: {}",
                dns_modes().join(", ")
            )),
        }
    }
    check_enum(
        doc,
        &["network", "dnsOverTls"],
        dns_over_tls_modes(),
        "network.dnsOverTls",
        &mut errors,
    );
    check_enum(
        doc,
        &["network", "dnssec"],
        dnssec_modes(),
        "network.dnssec",
        &mut errors,
    );
    if has_strict_dns_conflict(
        doc.get_path(&["network", "dns"])
            .and_then(JsonValue::as_str),
        doc.get_path(&["network", "dnsOverTls"])
            .and_then(JsonValue::as_str),
    ) {
        errors.push(
            "network.dnsOverTls = 'strict' requires a DoT-capable network.dns provider (cloudflare, quad9, or mullvad), not 'system'"
                .into(),
        );
    }
    check_bool(doc, &["network", "mdns"], "network.mdns", &mut errors);
    check_bool(
        doc,
        &["network", "macRandomization"],
        "network.macRandomization",
        &mut errors,
    );
    check_bool(
        doc,
        &["network", "tailscale"],
        "network.tailscale",
        &mut errors,
    );
    check_bool(doc, &["network", "nts"], "network.nts", &mut errors);
    if let Some(up) = doc.get_path(&["network", "sqm", "uploadMbit"]) {
        match up.as_i64() {
            Some(v) if v >= 1 => {}
            _ => errors.push("network.sqm.uploadMbit must be a positive integer".into()),
        }
    }
    if let Some(dn) = doc.get_path(&["network", "sqm", "downloadMbit"]) {
        match dn.as_i64() {
            Some(v) if v >= 0 => {}
            _ => errors.push("network.sqm.downloadMbit must be a non-negative integer".into()),
        }
    }
    if let Some(rtt) = doc.get_path(&["network", "sqm", "rtt"]) {
        match rtt.as_str() {
            Some(s) if is_valid_rtt(s) => {}
            _ => errors.push("network.sqm.rtt must match '<integer>(us|ms|s)'".into()),
        }
    }
    let qos_enabled = doc.bool_at(&["network", "qos", "enable"]).unwrap_or(true);
    if let Some(dscp) = doc.get_path(&["network", "qos", "dscp"]) {
        match dscp.as_str() {
            Some(s) if DSCP_MODES.contains(&s) => {}
            _ => errors.push(format!(
                "network.qos.dscp must be one of: {}",
                DSCP_MODES.join(", ")
            )),
        }
    }
    if let Some(prio) = doc.get_path(&["network", "qos", "priority"]) {
        match prio.as_i64() {
            Some(v) if (0..=7).contains(&v) => {}
            _ => errors.push("network.qos.priority must be an integer between 0 and 7".into()),
        }
    }
    if let Some(ports_val) = doc.get_path(&["network", "qos", "udpPorts"]) {
        if let Some(ports) = ports_val.as_array() {
            if qos_enabled && ports.is_empty() {
                errors.push("network.qos.udpPorts must not be empty when QoS is enabled".into());
            }
            for p in ports {
                match p.as_str() {
                    Some(s) if is_valid_port_spec(s) => {}
                    _ => {
                        errors.push("network.qos.udpPorts contains an invalid port or range".into())
                    }
                }
            }
        } else {
            errors.push("network.qos.udpPorts must be an array of strings".into());
        }
    }

    if let Some(sched) = doc.get_path(&["performance", "scheduler"]) {
        match sched.as_str() {
            Some(s) if schedulers().contains(&s) => {}
            _ => errors.push(format!(
                "performance.scheduler must be one of: {}",
                schedulers().join(", ")
            )),
        }
    }
    if let Some(sc_max) = doc.get_path(&["performance", "shaderCacheMaxGiB"]) {
        match sc_max.as_i64() {
            Some(v) if (1..=64).contains(&v) => {}
            _ => errors
                .push("performance.shaderCacheMaxGiB must be an integer between 1 and 64".into()),
        }
    }
    check_bool(
        doc,
        &["performance", "nixDaemonIsolation"],
        "performance.nixDaemonIsolation",
        &mut errors,
    );
    check_bool(
        doc,
        &["performance", "gamemode"],
        "performance.gamemode",
        &mut errors,
    );
    check_bool(
        doc,
        &["performance", "thermald"],
        "performance.thermald",
        &mut errors,
    );
    check_bool(
        doc,
        &["performance", "irqbalance"],
        "performance.irqbalance",
        &mut errors,
    );
    check_int_range(
        doc,
        &["performance", "oomdMemoryPressureLimit"],
        50,
        95,
        "performance.oomdMemoryPressureLimit",
        &mut errors,
    );

    if let Some(rec) = doc.get("recovery") {
        if rec.as_object().is_none() {
            errors.push("recovery must be an object".into());
        } else {
            check_bool(doc, &["recovery", "enable"], "recovery.enable", &mut errors);
            check_enum(
                doc,
                &["recovery", "schedule"],
                recovery_schedules(),
                "recovery.schedule",
                &mut errors,
            );
            check_int_range(
                doc,
                &["recovery", "retention"],
                1,
                90,
                "recovery.retention",
                &mut errors,
            );
            check_int_range(
                doc,
                &["recovery", "minFreePercent"],
                5,
                50,
                "recovery.minFreePercent",
                &mut errors,
            );
            check_bool(
                doc,
                &["recovery", "preRebuildSnapshot"],
                "recovery.preRebuildSnapshot",
                &mut errors,
            );
            check_bool(
                doc,
                &["recovery", "bootHealthCheck"],
                "recovery.bootHealthCheck",
                &mut errors,
            );
        }
    }

    if let Some(orch) = doc.get("orchestration") {
        if orch.as_object().is_none() {
            errors.push("orchestration must be an object".into());
        } else {
            check_bool(
                doc,
                &["orchestration", "enable"],
                "orchestration.enable",
                &mut errors,
            );
            check_int_range(
                doc,
                &["orchestration", "backgroundCpuWeight"],
                10,
                100,
                "orchestration.backgroundCpuWeight",
                &mut errors,
            );
            check_int_range(
                doc,
                &["orchestration", "backgroundIoWeight"],
                10,
                100,
                "orchestration.backgroundIoWeight",
                &mut errors,
            );
            check_int_range(
                doc,
                &["orchestration", "backgroundMemoryHighPct"],
                15,
                80,
                "orchestration.backgroundMemoryHighPct",
                &mut errors,
            );
            check_int_range(
                doc,
                &["orchestration", "interactiveMemoryLowPct"],
                5,
                50,
                "orchestration.interactiveMemoryLowPct",
                &mut errors,
            );
        }
    }

    for kf in ["layout", "variant", "options"] {
        if let Some(val) = doc.get_path(&["keyboard", kf]) {
            match val.as_str() {
                Some(s) => {
                    if s.contains('"') || s.contains('\'') || s.contains('\\') || s.contains('\n') {
                        errors.push(format!(
                            "keyboard.{} must not contain quotes, backslashes, or newlines",
                            kf
                        ));
                    }
                }
                None => errors.push(format!("keyboard.{} must be a string", kf)),
            }
        }
    }

    if let Err(message) = TackSettings::from_manifest(doc) {
        errors.push(message);
    }
    if let Some(pkgs_val) = doc.get("extraPackages") {
        if let Some(arr) = pkgs_val.as_array() {
            for item in arr {
                match item.as_str() {
                    Some(pkg) if is_valid_pkg_attr(pkg) => {}
                    _ => errors.push(
                        "extraPackages entries must be valid Nix package attribute names (alphanumeric, '_', '-', '+')"
                            .into(),
                    ),
                }
            }
        } else {
            errors.push("extraPackages must be an array of strings".into());
        }
    }

    if let Some(mons_val) = doc.get_path(&["desktop", "monitors"]) {
        if let Some(arr) = mons_val.as_array() {
            for mon in arr {
                let out_ok = mon
                    .get("output")
                    .and_then(|v| v.as_str())
                    .map(|s| !s.is_empty() && !s.contains(char::is_whitespace))
                    .unwrap_or(false);
                if !out_ok {
                    errors.push(
                        "desktop.monitors[].output must be a non-empty connector name".into(),
                    );
                }
                if let Some(vrr_val) = mon.get("vrr") {
                    if !matches!(vrr_val, JsonValue::Null) {
                        match vrr_val.as_str() {
                            Some(vrr) if VRR_MODES.contains(&vrr) => {}
                            _ => errors.push(format!(
                                "desktop.monitors[].vrr must be one of: {}",
                                VRR_MODES.join(", ")
                            )),
                        }
                    }
                }
                if let Some(rot_val) = mon.get("rotation") {
                    if !matches!(rot_val, JsonValue::Null) {
                        match rot_val.as_str() {
                            Some(rot) if ROTATIONS.contains(&rot) => {}
                            _ => errors.push(format!(
                                "desktop.monitors[].rotation must be one of: {}",
                                ROTATIONS.join(", ")
                            )),
                        }
                    }
                }
            }
        } else {
            errors.push("desktop.monitors must be an array of monitor objects".into());
        }
    }

    let mut seen_users: BTreeSet<String> = BTreeSet::new();
    if let Some(primary) = doc.get("username").and_then(|v| v.as_str()) {
        seen_users.insert(primary.to_string());
    }
    if let Some(users_val) = doc.get("extraUsers") {
        if let Some(arr) = users_val.as_array() {
            for u in arr {
                match u.get("username").and_then(|v| v.as_str()) {
                    Some(s) if is_valid_username(s) => {
                        if !seen_users.insert(s.to_string()) {
                            errors.push(format!(
                                "duplicate username '{}' across username and extraUsers",
                                s
                            ));
                        }
                    }
                    Some(s) if reserved_usernames().contains(&s) => {
                        errors.push(format!("extraUsers username '{}' is a reserved system account", s));
                    }
                    _ => errors.push(
                        "extraUsers[].username must match ^[a-z_][a-z0-9_-]{0,30}$ and not be reserved"
                            .into(),
                    ),
                }
            }
        } else {
            errors.push("extraUsers must be an array of objects".into());
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

pub fn validate_preseed(doc: &JsonValue) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let Some(entries) = doc.as_object() else {
        return Err(vec!["preseed root must be a JSON object".into()]);
    };
    let allowed = preseed_allowed_keys();
    for (k, _) in entries {
        if !allowed.contains(&k.as_str()) {
            errors.push(format!("unknown preseed key '{}'", k));
        }
    }
    if let Err(mut manifest_errs) = validate_manifest(doc) {
        errors.append(&mut manifest_errs);
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Ensures required Schema v2 defaults are populated on a manifest object.
pub fn normalize_to_v2(doc: &JsonValue) -> JsonValue {
    let mut out = doc.clone();
    for (&section, keys) in &crate::contract::contract().retired_fields {
        let target = if section.is_empty() {
            &mut out
        } else if let Some(value) = out.get_mut(section) {
            value
        } else {
            continue;
        };
        for key in keys {
            target.remove(key);
        }
    }
    out.set("schemaVersion", JsonValue::Number(2.0));

    for (key, def) in [
        ("hostname", "strata"),
        ("username", "user"),
        ("timezone", "UTC"),
        ("locale", "en_US.UTF-8"),
        ("profile", "desktop"),
    ] {
        if out.get(key).and_then(|v| v.as_str()).is_none() {
            out.set(key, JsonValue::String(def.into()));
        }
    }

    if out.get_path(&["theme", "palette"]).is_none() {
        let default_palette = if out.get("edition").and_then(|v| v.as_str()) == Some("origin") {
            "origin-stone"
        } else {
            "obsidian-cyan"
        };
        out.set_path(
            &["theme", "palette"],
            JsonValue::String(default_palette.into()),
        );
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_v2_manifest() {
        let raw = include_str!(env!("STRATA_MANIFEST_EXAMPLE_JSON"));
        let val = JsonValue::parse(raw).expect("example manifest parses");
        assert_eq!(validate_manifest(&val), Ok(()));
    }

    #[test]
    fn test_preseed_dns_validation_uses_effective_edition_defaults() {
        let mut doc = JsonValue::parse(
            r#"{"edition":"origin","storage":{"disk":"/dev/vda"},"network":{"dns":"system"}}"#,
        )
        .unwrap();
        assert_eq!(validate_preseed(&doc), Ok(()));
        doc.set_path(
            &["network", "dnsOverTls"],
            JsonValue::String("strict".into()),
        );
        let errors = validate_preseed(&doc).unwrap_err();
        assert!(errors.iter().any(|e| e.contains("dnsOverTls = 'strict'")));

        doc.set_path(
            &["network", "dnsOverTls"],
            JsonValue::String("opportunistic".into()),
        );
        assert_eq!(validate_preseed(&doc), Ok(()));

        doc.set(
            "network",
            JsonValue::parse(r#"{"dnsOverTls":"strict"}"#).unwrap(),
        );
        assert!(validate_preseed(&doc)
            .unwrap_err()
            .iter()
            .any(|e| e.contains("dnsOverTls = 'strict'")));
        doc.set("edition", JsonValue::String("standard".into()));
        let errors = validate_preseed(&doc).unwrap_err();
        assert!(errors.iter().any(|e| e.contains("dnsOverTls = 'strict'")));
    }

    #[test]
    fn test_valid_origin_manifest_and_edition_guard() {
        let raw = include_str!(env!("STRATA_MANIFEST_ORIGIN_JSON"));
        let val = JsonValue::parse(raw).expect("origin manifest parses");
        assert_eq!(validate_manifest(&val), Ok(()));
        assert_eq!(val.get("edition").and_then(|v| v.as_str()), Some("origin"));

        let mut bad = val.clone();
        bad.set("edition", JsonValue::String("enterprise-bloat".into()));
        let errs = validate_manifest(&bad).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("edition")));
    }

    #[test]
    fn test_reject_reserved_user_and_bad_disk() {
        let bad = JsonValue::parse(
            r#"{
              "schemaVersion": 2,
              "hostname": "Bad_Host",
              "username": "root",
              "storage": { "disk": "sda" }
            }"#,
        )
        .unwrap();
        let errs = validate_manifest(&bad).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("hostname")));
        assert!(errs.iter().any(|e| e.contains("reserved")));
        assert!(errs.iter().any(|e| e.contains("storage.disk")));
    }

    #[test]
    fn test_reject_hybrid_gpu_without_prime() {
        let bad = JsonValue::parse(
            r#"{
              "schemaVersion": 2,
              "hostname": "strata",
              "username": "alice",
              "storage": { "disk": "/dev/nvme0n1" },
              "hardware": { "gpu": ["intel", "nvidia"] }
            }"#,
        )
        .unwrap();
        let errs = validate_manifest(&bad).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("Hybrid GPU")));
    }

    #[test]
    fn test_reject_ssh_lockout() {
        let bad = JsonValue::parse(
            r#"{
              "schemaVersion": 2,
              "hostname": "strata",
              "username": "alice",
              "storage": { "disk": "/dev/vda" },
              "security": {
                "ssh": {
                  "enable": true,
                  "passwordAuthentication": false,
                  "authorizedKeys": []
                }
              }
            }"#,
        )
        .unwrap();
        let errs = validate_manifest(&bad).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("lockout")));
    }

    #[test]
    fn test_contract_parity_timezone_packages_monitors_and_persist() {
        assert!(is_valid_timezone("UTC"));
        assert!(is_valid_timezone("Europe/Berlin"));
        assert!(is_valid_timezone("America/Argentina/Buenos_Aires"));
        assert!(!is_valid_timezone("Mars/Olympus_Mons"));
        assert!(!is_valid_username("greeter"));
        assert!(!is_valid_username("plasmalogin"));
        assert!(!is_valid_username("avahi"));
        assert!(is_valid_pkg_attr("ripgrep"));
        assert!(is_valid_pkg_attr("kdePackages.kate"));
        assert!(!is_valid_pkg_attr("../escape"));
        assert!(!is_valid_pkg_attr("bad pkg"));
        assert!(is_valid_system_persist_path("/srv/containers"));
        assert!(!is_valid_system_persist_path("//"));
        assert!(!is_valid_system_persist_path("/persist/foo"));
        assert!(is_valid_user_persist_path("Work/Notes"));
        assert!(!is_valid_user_persist_path("./Work"));
        assert!(!is_valid_user_persist_path("Work/"));
    }

    #[test]
    fn test_reject_overlapping_persistence_dir_and_file() {
        let bad = JsonValue::parse(
            r#"{
              "schemaVersion": 2,
              "hostname": "strata",
              "username": "alice",
              "storage": { "disk": "/dev/vda" },
              "persistence": {
                "directories": ["/etc/shared"],
                "files": ["/etc/shared"],
                "user": {
                  "directories": [".gtkrc-2.0"],
                  "files": [".gtkrc-2.0"]
                }
              }
            }"#,
        )
        .unwrap();
        let errs = validate_manifest(&bad).unwrap_err();
        assert!(errs
            .iter()
            .any(|e| e.contains("/etc/shared") && e.contains("persistence.directories")));
        assert!(errs
            .iter()
            .any(|e| e.contains(".gtkrc-2.0") && e.contains("persistence.user.directories")));
    }

    #[test]
    fn test_validate_storage_desktop_network_and_performance_bounds() {
        let bad = JsonValue::parse(
            r#"{
              "schemaVersion": 2,
              "hostname": "strata",
              "username": "alice",
              "storage": { "disk": "/dev/vda", "zramPercent": 5, "zramMaxGiB": 0 },
              "desktop": { "profile": "cinematic" },
              "performance": { "shaderCacheMaxGiB": 128 },
              "network": {
                "sqm": { "uploadMbit": 0, "downloadMbit": -1 },
                "qos": { "enable": true, "dscp": "af11", "priority": 9, "udpPorts": [] }
              }
            }"#,
        )
        .unwrap();
        let errs = validate_manifest(&bad).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("zramPercent")));
        assert!(errs.iter().any(|e| e.contains("zramMaxGiB")));
        assert!(errs.iter().any(|e| e.contains("desktop.profile")));
        assert!(errs.iter().any(|e| e.contains("shaderCacheMaxGiB")));
        assert!(errs.iter().any(|e| e.contains("uploadMbit")));
        assert!(errs.iter().any(|e| e.contains("downloadMbit")));
        assert!(errs.iter().any(|e| e.contains("qos.dscp")));
        assert!(errs.iter().any(|e| e.contains("qos.priority")));
        assert!(errs.iter().any(|e| e.contains("udpPorts")));

        // Empty udpPorts is valid when network.qos.enable == false
        let qos_off = JsonValue::parse(
            r#"{
              "schemaVersion": 2,
              "hostname": "strata",
              "username": "alice",
              "storage": { "disk": "/dev/vda" },
              "network": {
                "qos": { "enable": false, "udpPorts": [] }
              }
            }"#,
        )
        .unwrap();
        assert_eq!(validate_manifest(&qos_off), Ok(()));
    }

    #[test]
    fn test_duplicate_users_strict_ports_ssh_keys_and_scalar_types() {
        assert!(!is_valid_port_spec("+80"));
        assert!(!is_valid_port_spec("080"));
        assert!(!is_valid_port_spec("0"));
        assert!(!is_valid_port_spec("80-090"));
        assert!(is_valid_port_spec("80-443"));

        assert!(!is_valid_ssh_key(
            "  ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGb4 user@host"
        ));
        assert!(!is_valid_ssh_key(
            "ssh-ed25519  AAAAC3NzaC1lZDI1NTE5AAAAIGb4 user@host"
        ));
        assert!(is_valid_ssh_key(
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGb4 user@host"
        ));

        let bad = JsonValue::parse(
            r#"{
              "schemaVersion": 2,
              "hostname": "strata",
              "username": "alice",
              "storage": { "disk": "/dev/vda" },
              "keyboard": { "layout": 42 },
              "desktop": { "monitors": [{ "output": "DP-1", "vrr": true }] },
              "extraUsers": [
                { "username": "alice", "authorizedKeys": ["bad-key"] }
              ]
            }"#,
        )
        .unwrap();
        let errs = validate_manifest(&bad).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("keyboard.layout")));
        assert!(errs.iter().any(|e| e.contains("monitors[].vrr")));
        assert!(errs
            .iter()
            .any(|e| e.contains("duplicate username 'alice'")));
        assert!(errs
            .iter()
            .any(|e| e.contains("extraUsers[].authorizedKeys")));
    }

    #[test]
    fn test_expanded_subsystem_validation_and_cross_field_rules() {
        let valid = JsonValue::parse(
            r#"{
              "schemaVersion": 2,
              "hostname": "strata",
              "username": "alice",
              "storage": { "disk": "/dev/nvme0n1", "encryption": true, "smartd": true, "tpm2Unlock": true, "btrfsAutoBalance": true },
              "desktop": { "audioProfile": "low-latency", "kdeConnect": true, "nightLight": { "enable": true, "temperature": 3800 } },
              "hardware": { "thunderbolt": true, "sensors": true, "batteryChargeLimit": 80 },
              "security": { "hardening": "strict", "allowedTcpPorts": ["8080", "8000-8010"], "allowedUdpPorts": ["51820"], "apparmor": true, "usbGuard": true, "fido2": true, "auditd": true, "ssh": { "enable": true, "port": 2222, "passwordAuthentication": true } },
              "features": { "virtualization": true, "waydroid": true, "scanning": true, "nixLd": true },
              "network": { "dns": "cloudflare", "dnsOverTls": "strict", "dnssec": "strict", "mdns": true, "macRandomization": true, "tailscale": true, "nts": true },
              "performance": { "nixDaemonIsolation": true, "gamemode": true, "thermald": true, "irqbalance": false, "oomdMemoryPressureLimit": 75 },
              "recovery": { "enable": true, "schedule": "hourly", "retention": 24, "minFreePercent": 15, "preRebuildSnapshot": true, "bootHealthCheck": true }
            }"#,
        )
        .unwrap();
        assert_eq!(validate_manifest(&valid), Ok(()));
        assert_eq!(validate_preseed(&valid), Ok(()));

        let bad = JsonValue::parse(
            r#"{
              "schemaVersion": 2,
              "hostname": "strata",
              "username": "alice",
              "storage": { "disk": "/dev/vda", "encryption": false, "tpm2Unlock": true, "btrfsAutoBalance": "yes" },
              "desktop": { "environment": "unknown", "audioProfile": "ultra", "nightLight": { "enable": true, "temperature": 1200 } },
              "hardware": { "batteryChargeLimit": 25 },
              "security": { "allowedTcpPorts": ["080"], "allowedUdpPorts": ["500-100"], "auditd": "strict", "ssh": { "port": 70000 } },
              "features": { "virtualization": "yes" },
              "network": { "dns": "system", "dnsOverTls": "strict", "dnssec": "bogus", "nts": 1 },
              "performance": { "oomdMemoryPressureLimit": 40 },
              "recovery": { "schedule": "yearly", "retention": 120, "minFreePercent": 80, "preRebuildSnapshot": "always", "bootHealthCheck": 0 }
            }"#,
        )
        .unwrap();
        let errs = validate_manifest(&bad).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("tpm2Unlock")));
        assert!(errs.iter().any(|e| e.contains("storage.btrfsAutoBalance")));
        assert!(errs.iter().any(|e| e.contains("desktop.environment")));
        assert!(errs.iter().any(|e| e.contains("audioProfile")));
        assert!(errs.iter().any(|e| e.contains("nightLight.temperature")));
        assert!(errs.iter().any(|e| e.contains("batteryChargeLimit")));
        assert!(errs.iter().any(|e| e.contains("allowedTcpPorts")));
        assert!(errs.iter().any(|e| e.contains("allowedUdpPorts")));
        assert!(errs.iter().any(|e| e.contains("security.auditd")));
        assert!(errs.iter().any(|e| e.contains("security.ssh.port")));
        assert!(errs.iter().any(|e| e.contains("features.virtualization")));
        assert!(errs.iter().any(|e| e.contains("dnsOverTls = 'strict'")));
        assert!(errs.iter().any(|e| e.contains("network.dnssec")));
        assert!(errs.iter().any(|e| e.contains("network.nts")));
        assert!(errs.iter().any(|e| e.contains("oomdMemoryPressureLimit")));
        assert!(errs.iter().any(|e| e.contains("recovery.schedule")));
        assert!(errs.iter().any(|e| e.contains("recovery.retention")));
        assert!(errs.iter().any(|e| e.contains("recovery.minFreePercent")));
        assert!(errs
            .iter()
            .any(|e| e.contains("recovery.preRebuildSnapshot")));
        assert!(errs.iter().any(|e| e.contains("recovery.bootHealthCheck")));
    }

    #[test]
    fn test_tack_settings_validation() {
        let hash = format!("sha256-{}=", "A".repeat(43));
        let rev = "a".repeat(40);
        let base = |tack: &str| {
            JsonValue::parse(&format!(
                r#"{{"schemaVersion":2,"storage":{{"disk":"/dev/vda"}}{tack}}}"#
            ))
            .unwrap()
        };
        let valid_tack = format!(
            r#","tack":{{"enabled":true,"pins":{{"btop":{{"current":{{"rev":"{rev}","narHash":"{hash}"}},"previous":null}}}}}}"#
        );
        let doc = base(&valid_tack);
        assert_eq!(validate_manifest(&doc), Ok(()));
        assert_eq!(validate_preseed(&doc), Ok(()));

        assert_eq!(
            validate_manifest(&base(r#","tack":{"enabled":false}"#)),
            Ok(())
        );
        assert_eq!(
            validate_manifest(&base(&format!(
                r#","tack":{{"pins":{{"btop":{{"current":{{"rev":"{rev}","narHash":"{hash}"}}}}}}}}"#
            ))),
            Ok(())
        );

        let revision = serde_json::json!({"rev": rev, "narHash": hash});
        let positional = serde_json::json!([rev, hash]);
        for tack in [
            serde_json::json!([true, {}]),
            serde_json::json!({"pins": {"btop": [revision, null]}}),
            serde_json::json!({"pins": {"btop": {"current": positional}}}),
            serde_json::json!({"pins": {"btop": {"current": revision, "previous": positional}}}),
        ] {
            let doc = base(&format!(r#","tack":{tack}"#));
            assert!(TackSettings::from_manifest(&doc).is_err(), "{tack}");
        }

        for bad in [
            r#","tack":{"enabled":"yes"}"#.to_string(),
            r#","tack":{"pins":[]}"#.to_string(),
            r#","tack":{"pins":{"unknown":{"current":{"rev":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","narHash":"sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="}}}}"#.to_string(),
            format!(
                r#","tack":{{"pins":{{"btop":{{"current":{{"rev":"{}","narHash":"{hash}"}}}}}}}}"#,
                "A".repeat(40)
            ),
            format!(
                r#","tack":{{"pins":{{"btop":{{"current":{{"rev":"{}","narHash":"{hash}"}}}}}}}}"#,
                "a".repeat(39)
            ),
            r#","tack":{"pins":{"btop":{"current":{"rev":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","narHash":"sha256-invalid"}}}}"#.to_string(),
            r#","tack":{"pins":{"btop":{"current":{"rev":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","narHash":"sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAB="}}}}"#.to_string(),
            format!(
                r#","tack":{{"pins":{{"btop":{{"current":{{"rev":"{rev}","narHash":"{hash}"}},"previous":{{"rev":"{}","narHash":"{hash}"}},"extra":true}}}}}}"#,
                "b".repeat(40)
            ),
            format!(
                r#","tack":{{"pins":{{"btop":{{"current":{{"rev":"{rev}","narHash":"{hash}","extra":true}}}}}}}}"#
            ),
            r#","tack":{"pins":{"btop":{"current":{"rev":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}}}"#.to_string(),
        ] {
            let errors = validate_manifest(&base(&bad)).unwrap_err();
            assert!(
                errors.iter().any(|e| e.contains("Tack")),
                "missing Tack error for {bad}: {errors:?}"
            );
        }

        let stale_previous = format!(
            r#","tack":{{"pins":{{"btop":{{"current":{{"rev":"{rev}","narHash":"{hash}"}},"previous":{{"rev":"{}","narHash":"{hash}"}}}}}}}}"#,
            "B".repeat(40)
        );
        assert!(validate_manifest(&base(&stale_previous)).is_err());
        assert!(validate_manifest(&base(r#","tack":null"#)).is_err());
    }

    #[test]
    fn property_manifest_contract_matrix_and_adversarial_rejection() {
        for edition in editions() {
            for profile in profiles() {
                for palette in palettes() {
                    let doc = JsonValue::parse(&format!(
                        r#"{{"schemaVersion":2,"edition":"{edition}","profile":"{profile}","theme":{{"palette":"{palette}"}},"storage":{{"disk":"/dev/vda"}}}}"#
                    ))
                    .unwrap();
                    assert_eq!(validate_manifest(&doc), Ok(()));
                    let once = normalize_to_v2(&doc);
                    let twice = normalize_to_v2(&once);
                    assert_eq!(once, twice);
                    assert_eq!(validate_manifest(&once), Ok(()));
                }
            }
        }

        for bad_user in reserved_usernames() {
            assert!(
                !is_valid_username(bad_user),
                "reserved username must be rejected: {bad_user}"
            );
        }
        for bad_pkg in [
            "",
            "-flag",
            "--arg",
            "foo bar",
            "foo;id",
            "foo/bar",
            "../etc",
            "a..b",
            "pkg$(whoami)",
        ] {
            assert!(
                !is_valid_pkg_attr(bad_pkg),
                "adversarial package attr must be rejected: {bad_pkg}"
            );
        }
        for bad_manifest in [
            r#"{"schemaVersion":99,"storage":{"disk":"/dev/vda"}}"#,
            r#"{"schemaVersion":2,"profile":"nonexistent","storage":{"disk":"/dev/vda"}}"#,
            r#"{"schemaVersion":2,"theme":{"palette":"unknown-theme"},"storage":{"disk":"/dev/vda"}}"#,
            r#"{"schemaVersion":2,"extraPackages":["--evil"],"storage":{"disk":"/dev/vda"}}"#,
            r#"{"schemaVersion":2,"storage":{"disk":"/dev/vda","tmpfsRootSize":"not-a-size"}}"#,
            r#"{"schemaVersion":2,"storage":{"disk":"/dev/vda"},"persistence":{"directories":["/etc/../shadow"]}}"#,
        ] {
            let doc = JsonValue::parse(bad_manifest).unwrap();
            assert!(
                validate_manifest(&doc).is_err(),
                "adversarial manifest unexpectedly accepted: {bad_manifest}"
            );
        }
    }
}
