//! StrataOS Unified Schema v1/v2 Validator & Canonical Normalizer.
//! Enforces strict parity with `modules/contract.nix` and `modules/core.nix`.

use crate::json::JsonValue;

pub const RESERVED_USERNAMES: &[&str] = &[
    "root",
    "nixos",
    "strata",
    "daemon",
    "bin",
    "sys",
    "sync",
    "games",
    "man",
    "lp",
    "mail",
    "news",
    "uucp",
    "proxy",
    "www-data",
    "backup",
    "list",
    "irc",
    "gnats",
    "nobody",
    "systemd-network",
    "systemd-resolve",
    "systemd-timesync",
    "messagebus",
    "sshd",
    "polkitd",
    "rtkit",
    "colord",
    "flatpak",
    "geoclue",
    "nm-openvpn",
    "pipewire",
    "pulse",
    "sddm",
    "gdm",
    "lightdm",
    "qemu-libvirtd",
    "tss",
];

pub const PROFILES: &[&str] = &[
    "desktop",
    "laptop",
    "gaming",
    "workstation",
    "server",
    "powersave",
];

pub const PALETTES: &[&str] = &[
    "obsidian-cyan",
    "nordic-aurora",
    "carbon-violet",
    "evergreen-mist",
    "titanium-amber",
    "alabaster-ink",
    "solar-parchment",
];

pub const GPU_VENDORS: &[&str] = &["intel", "amd", "nvidia"];

pub const VIRT_TYPES: &[&str] = &["none", "kvm", "qemu", "vmware", "virtualbox", "hyperv"];

pub const KERNELS: &[&str] = &["latest", "lts"];

pub const HARDENING_LEVELS: &[&str] = &["relaxed", "standard", "strict"];

pub const PERSISTENCE_PRESETS: &[&str] = &["minimal", "workstation", "developer"];

pub const SCHEDULERS: &[&str] = &["auto", "scx_bpfland", "scx_lavd", "scx_cake", "none"];

pub const DNS_MODES: &[&str] = &["system", "cloudflare", "quad9", "mullvad"];

pub const FEATURES: &[&str] = &[
    "gaming",
    "containers",
    "flatpak",
    "printing",
    "bluetooth",
    "shell",
];

pub const ALLOWED_PRESEED_KEYS: &[&str] = &[
    "schemaVersion",
    "hostname",
    "username",
    "password",
    "passwordHash",
    "timezone",
    "locale",
    "formatsLocale",
    "profile",
    "keyboard",
    "desktop",
    "theme",
    "hardware",
    "storage",
    "security",
    "features",
    "network",
    "performance",
    "persistence",
    "extraUsers",
    "extraPackages",
    "disk",
    "encryption",
    "gpu",
    "nvidiaOpen",
    "prime",
    "virtualization",
    "kernel",
    "gaming",
    "containers",
    "flatpak",
    "printing",
    "bluetooth",
    "shell",
    "ssh",
    "monitors",
    "persistenceProfile",
];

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
    if s.is_empty() || s.len() > 32 {
        return false;
    }
    if RESERVED_USERNAMES.contains(&s) {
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
    if s.is_empty() || s.contains('\n') || s.contains('\r') {
        return false;
    }
    let mut parts = s.split_whitespace();
    let Some(key_type) = parts.next() else {
        return false;
    };
    let Some(blob) = parts.next() else {
        return false;
    };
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

pub fn is_valid_port_spec(s: &str) -> bool {
    if let Some((lo_s, hi_s)) = s.split_once('-') {
        let Ok(lo) = lo_s.parse::<u32>() else {
            return false;
        };
        let Ok(hi) = hi_s.parse::<u32>() else {
            return false;
        };
        (1..=65535).contains(&lo) && (1..=65535).contains(&hi) && lo <= hi
    } else {
        let Ok(p) = s.parse::<u32>() else {
            return false;
        };
        (1..=65535).contains(&p)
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

pub fn validate_manifest(doc: &JsonValue) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let Some(entries) = doc.as_object() else {
        return Err(vec!["manifest root must be a JSON object".into()]);
    };
    let _ = entries;

    // 1. schemaVersion
    if let Some(sv) = doc.get("schemaVersion") {
        match sv.as_i64() {
            Some(1) | Some(2) => {}
            _ => errors.push("schemaVersion must be integer 1 or 2".into()),
        }
    }

    // 2. hostname
    if let Some(h) = doc.get("hostname") {
        match h.as_str() {
            Some(s) if is_valid_hostname(s) => {}
            _ => errors.push("hostname must match RFC 1123 lowercase format (e.g. 'strata')".into()),
        }
    }

    // 3. username
    if let Some(u) = doc.get("username") {
        match u.as_str() {
            Some(s) if is_valid_username(s) => {}
            Some(s) if RESERVED_USERNAMES.contains(&s) => {
                errors.push(format!("username '{}' is a reserved system account", s));
            }
            _ => errors.push(
                "username must match ^[a-z_][a-z0-9_-]{0,31}$ and not be reserved".into(),
            ),
        }
    }

    // 4. timezone
    if let Some(tz) = doc.get("timezone") {
        match tz.as_str() {
            Some(s) if !s.is_empty() && !s.starts_with('/') && !s.contains("..") => {}
            _ => errors.push("timezone must be a valid relative IANA identifier without '..'".into()),
        }
    }

    // 5. profile
    if let Some(p) = doc.get("profile") {
        match p.as_str() {
            Some(s) if PROFILES.contains(&s) => {}
            _ => errors.push(format!("profile must be one of: {}", PROFILES.join(", "))),
        }
    }

    // 6. storage.disk or disk
    let disk_val = doc
        .get_path(&["storage", "disk"])
        .or_else(|| doc.get("disk"));
    match disk_val.and_then(|v| v.as_str()) {
        Some(d) if d.starts_with("/dev/") && d.len() > 5 && !d.contains("..") => {}
        _ => errors.push("storage.disk (or disk) must be a valid block device path under /dev/".into()),
    }

    // 7. theme.palette
    if let Some(pal) = doc.get_path(&["theme", "palette"]) {
        match pal.as_str() {
            Some(s) if PALETTES.contains(&s) => {}
            _ => errors.push(format!(
                "theme.palette must be one of: {}",
                PALETTES.join(", ")
            )),
        }
    }

    // 8. hardware.gpu / prime
    let gpu_val = doc.get_path(&["hardware", "gpu"]).or_else(|| doc.get("gpu"));
    let mut has_nvidia = false;
    let mut has_igpu = false;
    if let Some(arr) = gpu_val.and_then(|v| v.as_array()) {
        for item in arr {
            match item.as_str() {
                Some(g) if GPU_VENDORS.contains(&g) => {
                    if g == "nvidia" {
                        has_nvidia = true;
                    }
                    if g == "intel" || g == "amd" {
                        has_igpu = true;
                    }
                }
                _ => errors.push("hardware.gpu entries must be 'intel', 'amd', or 'nvidia'".into()),
            }
        }
    } else if gpu_val.is_some() {
        errors.push("hardware.gpu must be an array of strings".into());
    }

    let prime_obj = doc
        .get_path(&["hardware", "prime"])
        .or_else(|| doc.get("prime"));
    let mut nvidia_bus_ok = false;
    let mut igpu_bus_ok = false;
    if let Some(p) = prime_obj {
        for field in ["intelBusId", "amdgpuBusId", "nvidiaBusId"] {
            if let Some(val) = p.get(field) {
                if !val.is_null() {
                    if let Some(s) = val.as_str() {
                        if is_valid_pci_bus_id(s) {
                            if field == "nvidiaBusId" {
                                nvidia_bus_ok = true;
                            } else {
                                igpu_bus_ok = true;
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
    if has_nvidia && has_igpu && !(nvidia_bus_ok && igpu_bus_ok) {
        errors.push(
            "Hybrid GPU (nvidia + intel/amd) requires hardware.prime.nvidiaBusId and intelBusId/amdgpuBusId"
                .into(),
        );
    }

    // 9. hardware.virtualization
    if let Some(v) = doc
        .get_path(&["hardware", "virtualization"])
        .or_else(|| doc.get("virtualization"))
    {
        match v.as_str() {
            Some(s) if VIRT_TYPES.contains(&s) => {}
            _ => errors.push(format!(
                "hardware.virtualization must be one of: {}",
                VIRT_TYPES.join(", ")
            )),
        }
    }

    // 10. hardware.kernel
    if let Some(k) = doc
        .get_path(&["hardware", "kernel"])
        .or_else(|| doc.get("kernel"))
    {
        if !k.is_null() {
            match k.as_str() {
                Some(s) if KERNELS.contains(&s) => {}
                _ => errors.push("hardware.kernel must be 'latest' or 'lts'".into()),
            }
        }
    }

    // 11. security.hardening & ssh
    if let Some(h) = doc.get_path(&["security", "hardening"]) {
        match h.as_str() {
            Some(s) if HARDENING_LEVELS.contains(&s) => {}
            _ => errors.push(format!(
                "security.hardening must be one of: {}",
                HARDENING_LEVELS.join(", ")
            )),
        }
    }

    let ssh_val = doc.get_path(&["security", "ssh"]).or_else(|| doc.get("ssh"));
    if let Some(ssh) = ssh_val {
        if let Some(obj) = ssh.as_object() {
            let _ = obj;
            let enabled = ssh.get("enable").and_then(|v| v.as_bool()).unwrap_or(false);
            let pw_auth = ssh
                .get("passwordAuthentication")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let mut key_count = 0usize;
            if let Some(keys) = ssh.get("authorizedKeys").and_then(|v| v.as_array()) {
                for k in keys {
                    match k.as_str() {
                        Some(s) if is_valid_ssh_key(s) => key_count += 1,
                        _ => errors.push(
                            "security.ssh.authorizedKeys contains an invalid OpenSSH public key"
                                .into(),
                        ),
                    }
                }
            }
            if enabled && !pw_auth && key_count == 0 {
                errors.push(
                    "SSH lockout prevention: passwordAuthentication cannot be false when authorizedKeys is empty"
                        .into(),
                );
            }
        } else if !matches!(ssh, JsonValue::Bool(_)) {
            errors.push("security.ssh must be a boolean or object".into());
        }
    }

    // 12. persistence paths
    if let Some(preset) = doc.get_path(&["persistence", "preset"]) {
        match preset.as_str() {
            Some(s) if PERSISTENCE_PRESETS.contains(&s) => {}
            _ => errors.push(format!(
                "persistence.preset must be one of: {}",
                PERSISTENCE_PRESETS.join(", ")
            )),
        }
    }
    for sys_field in ["directories", "files"] {
        if let Some(arr) = doc
            .get_path(&["persistence", sys_field])
            .and_then(|v| v.as_array())
        {
            for item in arr {
                match item.as_str() {
                    Some(p) if p.starts_with('/') && !p.contains("..") && p.len() > 1 => {}
                    _ => errors.push(format!(
                        "persistence.{} entries must be absolute paths without '..'",
                        sys_field
                    )),
                }
            }
        }
    }
    for usr_field in ["directories", "files"] {
        if let Some(arr) = doc
            .get_path(&["persistence", "user", usr_field])
            .and_then(|v| v.as_array())
        {
            for item in arr {
                match item.as_str() {
                    Some(p) if !p.is_empty() && !p.starts_with('/') && !p.contains("..") => {}
                    _ => errors.push(format!(
                        "persistence.user.{} entries must be relative paths without leading '/' or '..'",
                        usr_field
                    )),
                }
            }
        }
    }

    // 13. network
    if let Some(dns) = doc.get_path(&["network", "dns"]) {
        match dns.as_str() {
            Some(s) if DNS_MODES.contains(&s) => {}
            _ => errors.push(format!("network.dns must be one of: {}", DNS_MODES.join(", "))),
        }
    }
    if let Some(rtt) = doc.get_path(&["network", "sqm", "rtt"]) {
        match rtt.as_str() {
            Some(s) if is_valid_rtt(s) => {}
            _ => errors.push("network.sqm.rtt must match '<integer>(us|ms|s)'".into()),
        }
    }
    if let Some(ports) = doc
        .get_path(&["network", "qos", "udpPorts"])
        .and_then(|v| v.as_array())
    {
        if ports.is_empty() {
            errors.push("network.qos.udpPorts must not be empty".into());
        }
        for p in ports {
            match p.as_str() {
                Some(s) if is_valid_port_spec(s) => {}
                _ => errors.push("network.qos.udpPorts contains an invalid port or range".into()),
            }
        }
    }

    // 14. performance.scheduler
    if let Some(sched) = doc.get_path(&["performance", "scheduler"]) {
        match sched.as_str() {
            Some(s) if SCHEDULERS.contains(&s) => {}
            _ => errors.push(format!(
                "performance.scheduler must be one of: {}",
                SCHEDULERS.join(", ")
            )),
        }
    }

    // 15. keyboard quote/newline safety
    for kf in ["layout", "variant", "options"] {
        if let Some(s) = doc.get_path(&["keyboard", kf]).and_then(|v| v.as_str()) {
            if s.contains('"') || s.contains('\'') || s.contains('\\') || s.contains('\n') {
                errors.push(format!(
                    "keyboard.{} must not contain quotes, backslashes, or newlines",
                    kf
                ));
            }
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
    for (k, _) in entries {
        if !ALLOWED_PRESEED_KEYS.contains(&k.as_str()) {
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

/// Converts a Schema v1 or partial manifest into a canonical Schema v2 JSON object.
pub fn normalize_to_v2(doc: &JsonValue) -> JsonValue {
    let mut out = doc.clone();
    out.set("schemaVersion", JsonValue::Number(2.0));

    let hostname = doc
        .get("hostname")
        .and_then(|v| v.as_str())
        .unwrap_or("strata")
        .to_string();
    out.set("hostname", JsonValue::String(hostname));

    let username = doc
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("user")
        .to_string();
    out.set("username", JsonValue::String(username));

    let timezone = doc
        .get("timezone")
        .and_then(|v| v.as_str())
        .unwrap_or("UTC")
        .to_string();
    out.set("timezone", JsonValue::String(timezone));

    let locale = doc
        .get("locale")
        .and_then(|v| v.as_str())
        .unwrap_or("en_US.UTF-8")
        .to_string();
    out.set("locale", JsonValue::String(locale));

    let profile = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop")
        .to_string();
    out.set("profile", JsonValue::String(profile));

    // Migrate top-level v1 keys into v2 domains if present
    if let Some(disk) = out.remove("disk") {
        if out.get_path(&["storage", "disk"]).is_none() {
            out.set_path(&["storage", "disk"], disk);
        }
    }
    if let Some(enc) = out.remove("encryption") {
        if out.get_path(&["storage", "encryption"]).is_none() {
            out.set_path(&["storage", "encryption"], enc);
        }
    }
    if let Some(gpu) = out.remove("gpu") {
        if out.get_path(&["hardware", "gpu"]).is_none() {
            out.set_path(&["hardware", "gpu"], gpu);
        }
    }
    if let Some(nv) = out.remove("nvidiaOpen") {
        if out.get_path(&["hardware", "nvidiaOpen"]).is_none() {
            out.set_path(&["hardware", "nvidiaOpen"], nv);
        }
    }
    if let Some(prime) = out.remove("prime") {
        if out.get_path(&["hardware", "prime"]).is_none() {
            out.set_path(&["hardware", "prime"], prime);
        }
    }
    if let Some(virt) = out.remove("virtualization") {
        if out.get_path(&["hardware", "virtualization"]).is_none() {
            out.set_path(&["hardware", "virtualization"], virt);
        }
    }
    if let Some(kern) = out.remove("kernel") {
        if out.get_path(&["hardware", "kernel"]).is_none() {
            let k = kern.as_str().unwrap_or("latest");
            out.set_path(&["hardware", "kernel"], JsonValue::String(k.to_string()));
        }
    }
    for feat in FEATURES {
        if let Some(fval) = out.remove(feat) {
            let enabled = match &fval {
                JsonValue::Bool(b) => *b,
                JsonValue::Object(_) => fval.get("enable").and_then(|v| v.as_bool()).unwrap_or(false),
                _ => false,
            };
            if out.get_path(&["features", feat]).is_none() {
                out.set_path(&["features", feat], JsonValue::Bool(enabled));
            }
        }
    }

    if out.get_path(&["theme", "palette"]).is_none() {
        out.set_path(
            &["theme", "palette"],
            JsonValue::String("obsidian-cyan".into()),
        );
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_v2_manifest() {
        let raw = include_str!("../../../manifest.example.json");
        let val = JsonValue::parse(raw).expect("example manifest parses");
        assert_eq!(validate_manifest(&val), Ok(()));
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
}
