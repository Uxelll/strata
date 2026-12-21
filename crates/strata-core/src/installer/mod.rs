//! StrataOS Graphical & Preseed Installer Engine:
//! Hardware/Disk Enumeration, Live-Media Protection, Single-Pass Hybrid GPU PRIME Detection,
//! Yescrypt Password Hashing, Fast Pure-Rust Flake Staging, Stateless `machine-id` Provisioning,
//! Preseed Import/Export, Dry-Run Staging, Concurrent 5-Phase Installation, and Repair Mode.

pub mod disks;
pub mod ipc;
pub mod pipeline;

use crate::config::AppConfig;
use crate::contract::{dns_modes, editions, palettes, profiles, reserved_usernames};
pub use crate::hardware::{
    compute_nix_resource_profile, detect_battery, detect_cpu_count, detect_live_gpus,
    detect_pci_gpu_devices, detect_x86_64_uarch, is_live_cd_environment, is_live_cd_mounts,
    parse_meminfo, pci_bdf_to_decimal_bus_id, read_cpu_info, read_memory_telemetry,
    read_network_interfaces, CpuInfo, GpuDeviceInfo, MemoryTelemetry, NetworkIfaceInfo,
    NixResourceProfile,
};
use crate::json::JsonValue;
use crate::lock::{can_passwordless_sudo, has_pkexec, is_root, write_private_file_atomic};
use crate::schema::{
    has_strict_dns_conflict, is_valid_hostname, is_valid_timezone, is_valid_username,
    normalize_to_v2, validate_preseed,
};
pub use disks::*;
pub use ipc::*;
pub use pipeline::*;
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub fn read_proc_mounts() -> String {
    fs::read_to_string("/proc/mounts").unwrap_or_default()
}

fn require_uefi(uefi_booted: bool) -> Result<(), String> {
    if uefi_booted {
        Ok(())
    } else {
        Err("UEFI boot mode is required. Reboot the live environment in UEFI mode before installing; no drive has been erased.".into())
    }
}

#[derive(Clone, Debug)]
pub struct PreflightReport {
    pub is_root: bool,
    pub can_elevate: bool,
    pub has_passwordless_sudo: bool,
    pub is_live_cd: bool,
    pub uefi_booted: bool,
    pub memory_gib: u64,
    pub swap_mib: u64,
    pub cpu_count: usize,
    pub cpu_uarch: &'static str,
    pub cpu_model: String,
    pub has_battery: bool,
    pub network_online: bool,
    pub network_interfaces: Vec<String>,
    pub network_details: Vec<NetworkIfaceInfo>,
    pub flake_found: bool,
    pub flake_dir: String,
    pub disks: Vec<DiskCandidate>,
    pub gpus: Vec<String>,
    pub gpu_details: Vec<GpuDeviceInfo>,
    pub prime: Option<JsonValue>,
    pub resource_profile: NixResourceProfile,
    pub preflight_ms: u64,
}

#[derive(Clone, Debug)]
pub struct InstallerWizardState {
    pub edition: String,
    pub disk: String,
    pub hostname: String,
    pub username: String,
    pub password: String,
    pub password_confirm: String,
    pub password_hash: String,
    pub profile: String,
    pub desktop_environment: String,
    pub palette: String,
    pub encryption: bool,
    pub use_login_pw_for_luks: bool,
    pub luks_password: String,
    pub luks_password_confirm: String,
    pub locale: String,
    pub keyboard_layout: String,
    pub timezone: String,
    pub dns_mode: String,
    pub network: JsonValue,
    pub gpus: Vec<String>,
    pub prime: Option<JsonValue>,
    pub target_root: PathBuf,
    pub disk_identity: Option<DiskIdentity>,
}

impl InstallerWizardState {
    pub fn new_detected(_cfg: &AppConfig) -> Self {
        let mounts_content = read_proc_mounts();
        let disks = discover_candidate_disks(&mounts_content);
        let has_battery = detect_battery();
        let (gpus, prime) = detect_live_gpu_topology();
        let default_disk = disks
            .iter()
            .find(|d| d.eligible())
            .map(|d| d.path.clone())
            .unwrap_or_else(|| "/dev/vda".to_string());

        let edition = match env::var("STRATA_EDITION").ok().as_deref() {
            Some("standard") => "standard".to_string(),
            _ => "origin".to_string(),
        };
        let is_origin = edition == "origin";

        Self {
            edition,
            disk: default_disk,
            hostname: if is_origin { "strata-origin" } else { "strata" }.into(),
            username: "user".into(),
            password: String::new(),
            password_confirm: String::new(),
            password_hash: String::new(),
            desktop_environment: "plasma".into(),
            profile: if has_battery { "laptop" } else { "desktop" }.into(),
            palette: if is_origin {
                "origin-stone"
            } else {
                "obsidian-cyan"
            }
            .into(),
            encryption: true,
            use_login_pw_for_luks: true,
            luks_password: String::new(),
            luks_password_confirm: String::new(),
            locale: detect_default_locale(),
            keyboard_layout: "us".into(),
            timezone: detect_default_timezone(),
            dns_mode: "system".into(),
            network: JsonValue::Object(Vec::new()),
            gpus,
            prime,
            target_root: PathBuf::from("/mnt"),
            disk_identity: None,
        }
    }

    pub fn validate(
        &self,
        mounts_content: &str,
        enforce_live_disk: bool,
    ) -> Result<(), Vec<String>> {
        let mut errs = Vec::new();
        if enforce_live_disk {
            if let Err(err) = require_uefi(Path::new("/sys/firmware/efi").is_dir()) {
                errs.push(err);
            }
        }
        let disk = self.disk.trim();
        if !is_whole_disk_path(disk) {
            errs.push(format!(
                "Target disk '{}' must be a whole-disk block device (not a partition or loop device).",
                disk
            ));
        } else if enforce_live_disk && is_live_or_backing_disk(disk, mounts_content) {
            errs.push(format!(
                "Safety guard: '{}' backs the running system or live media and cannot be erased.",
                disk
            ));
        }
        if enforce_live_disk && self.target_root != Path::new("/mnt") {
            errs.push(format!(
                "Live Disko installation requires target mount root '/mnt' (got '{}'; custom paths are only for dry-run staging or target repair).",
                self.target_root.display()
            ));
        }

        if !is_valid_hostname(self.hostname.trim()) {
            errs.push("Hostname must match RFC 1123 lowercase format (e.g. 'strata').".into());
        }
        let user = self.username.trim();
        if reserved_usernames().contains(&user) {
            errs.push(format!("Username '{}' is a reserved system account.", user));
        } else if !is_valid_username(user) {
            errs.push("Username must start with a lowercase letter/underscore and contain only a-z, 0-9, '_', '-'.".into());
        }

        let has_usable_hash =
            !self.password_hash.trim().is_empty() && self.password_hash.trim() != "!";
        if !self.password.is_empty() {
            if self.password != self.password_confirm {
                errs.push("User login passwords do not match.".into());
            }
        } else if !has_usable_hash {
            errs.push("A user login password is required to prevent account lockout.".into());
        }

        if self.encryption {
            if self.use_login_pw_for_luks {
                if self.password.is_empty() && self.luks_password.is_empty() {
                    errs.push("LUKS2 encryption requires a passphrase (enter user password or dedicated LUKS2 passphrase).".into());
                }
            } else if self.luks_password.is_empty() {
                errs.push("LUKS2 encryption is enabled, so a LUKS2 passphrase is required.".into());
            } else if self.luks_password != self.luks_password_confirm {
                errs.push("LUKS2 encryption passphrases do not match.".into());
            }
        }

        if !editions().contains(&self.edition.as_str()) {
            errs.push(format!("Invalid edition '{}'.", self.edition));
        }
        if !crate::contract::desktop_environments().contains(&self.desktop_environment.as_str()) {
            errs.push(format!(
                "Invalid desktop environment '{}'.",
                self.desktop_environment
            ));
        }
        if !profiles().contains(&self.profile.as_str()) {
            errs.push(format!("Invalid profile '{}'.", self.profile));
        }
        if !palettes().contains(&self.palette.as_str()) {
            errs.push(format!("Invalid palette '{}'.", self.palette));
        }
        if !dns_modes().contains(&self.dns_mode.as_str()) {
            errs.push(format!("Invalid DNS mode '{}'.", self.dns_mode));
        } else if has_strict_dns_conflict(
            Some(&self.dns_mode),
            self.network.str_at(&["dnsOverTls"]),
        ) {
            errs.push("Strict DNS over TLS requires a compatible provider. In Account & Region, set DNS Resolver to quad9, cloudflare, or mullvad.".into());
        }
        if !is_valid_timezone(self.timezone.trim()) {
            errs.push(
                "Timezone must be a valid IANA identifier (e.g. 'UTC', 'Europe/Berlin').".into(),
            );
        }
        let kb = self.keyboard_layout.trim();
        if kb.is_empty()
            || kb.contains('"')
            || kb.contains('\'')
            || kb.contains('\\')
            || kb.contains('\n')
        {
            errs.push(
                "Keyboard layout must be a valid non-empty XKB code without quotes/backslashes."
                    .into(),
            );
        }

        if errs.is_empty() {
            Ok(())
        } else {
            Err(errs)
        }
    }

    pub fn to_preseed_doc(&self) -> Result<JsonValue, Vec<String>> {
        let pw_hash = if !self.password.is_empty() {
            hash_password(&self.password).map_err(|e| vec![e])?
        } else if !self.password_hash.trim().is_empty() && self.password_hash.trim() != "!" {
            self.password_hash.trim().to_string()
        } else {
            return Err(vec!["User password or passwordHash is required.".into()]);
        };

        let mut hw_obj = vec![(
            "gpu".into(),
            JsonValue::Array(self.gpus.iter().cloned().map(JsonValue::String).collect()),
        )];
        if let Some(pr) = &self.prime {
            hw_obj.push(("prime".into(), pr.clone()));
        }

        let mut network = self.network.clone();
        network.set("dns", JsonValue::String(self.dns_mode.clone()));

        let mut doc = JsonValue::Object(vec![
            ("schemaVersion".into(), JsonValue::Number(2.0)),
            ("edition".into(), JsonValue::String(self.edition.clone())),
            (
                "hostname".into(),
                JsonValue::String(self.hostname.trim().to_string()),
            ),
            (
                "username".into(),
                JsonValue::String(self.username.trim().to_string()),
            ),
            ("passwordHash".into(), JsonValue::String(pw_hash)),
            (
                "timezone".into(),
                JsonValue::String(self.timezone.trim().to_string()),
            ),
            (
                "locale".into(),
                JsonValue::String(self.locale.trim().to_string()),
            ),
            ("profile".into(), JsonValue::String(self.profile.clone())),
            (
                "desktop".into(),
                JsonValue::Object(vec![(
                    "environment".into(),
                    JsonValue::String(self.desktop_environment.clone()),
                )]),
            ),
            (
                "keyboard".into(),
                JsonValue::Object(vec![(
                    "layout".into(),
                    JsonValue::String(self.keyboard_layout.trim().to_string()),
                )]),
            ),
            (
                "theme".into(),
                JsonValue::Object(vec![(
                    "palette".into(),
                    JsonValue::String(self.palette.clone()),
                )]),
            ),
            (
                "storage".into(),
                JsonValue::Object(vec![
                    (
                        "disk".into(),
                        JsonValue::String(self.disk.trim().to_string()),
                    ),
                    ("encryption".into(), JsonValue::Bool(self.encryption)),
                ]),
            ),
            ("network".into(), network),
            ("hardware".into(), JsonValue::Object(hw_obj)),
        ]);

        if let Some(identity) = &self.disk_identity {
            doc.set("diskIdentity", identity.to_json());
        }
        if self.encryption {
            let luks_pw = if self.use_login_pw_for_luks && !self.password.is_empty() {
                self.password.clone()
            } else {
                self.luks_password.clone()
            };
            if !luks_pw.is_empty() {
                doc.set("luksPassword", JsonValue::String(luks_pw));
            }
        }
        Ok(doc)
    }

    pub fn from_preseed_file(path: &Path) -> Result<(Self, Vec<String>), Vec<String>> {
        let raw = fs::read_to_string(path)
            .map_err(|e| vec![format!("Failed to read preseed {}: {}", path.display(), e)])?;
        let parsed = JsonValue::parse(&raw)
            .map_err(|e| vec![format!("Invalid JSON in {}: {}", path.display(), e)])?;
        validate_preseed(&parsed)?;

        let mut warnings = Vec::new();
        let has_plaintext_secret = parsed
            .get("password")
            .and_then(|v| v.as_str())
            .map(|s| !s.is_empty())
            .unwrap_or(false)
            || parsed
                .get("luksPassword")
                .and_then(|v| v.as_str())
                .map(|s| !s.is_empty())
                .unwrap_or(false);
        if has_plaintext_secret {
            if let Ok(meta) = fs::metadata(path) {
                let mode = meta.permissions().mode() & 0o777;
                if mode & 0o077 != 0 {
                    warnings.push(format!(
                        "Preseed file {} has permissions {:04o} and contains plaintext password; restrict with chmod 0600 or use passwordHash.",
                        path.display(),
                        mode
                    ));
                }
            }
        }

        let norm = normalize_to_v2(&parsed);
        let password = parsed
            .get("password")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let luks_password = parsed
            .get("luksPassword")
            .and_then(|v| v.as_str())
            .unwrap_or(&password)
            .to_string();
        let password_hash = parsed
            .get("passwordHash")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let gpus = norm.get_string_list(&["hardware", "gpu"]);
        let prime = norm.get_path(&["hardware", "prime"]).cloned();

        let use_login_pw_for_luks = if password.is_empty() && !password_hash.is_empty() {
            false
        } else {
            luks_password.is_empty() || luks_password == password
        };
        let edition = norm
            .get("edition")
            .and_then(|v| v.as_str())
            .filter(|s| editions().contains(s))
            .unwrap_or("standard")
            .to_string();
        let default_pal = if edition == "origin" {
            "origin-stone"
        } else {
            "obsidian-cyan"
        };
        let st = Self {
            edition,
            disk: norm
                .get_path(&["storage", "disk"])
                .and_then(|v| v.as_str())
                .unwrap_or("/dev/vda")
                .to_string(),
            hostname: norm
                .get("hostname")
                .and_then(|v| v.as_str())
                .unwrap_or("strata")
                .to_string(),
            username: norm
                .get("username")
                .and_then(|v| v.as_str())
                .unwrap_or("user")
                .to_string(),
            use_login_pw_for_luks,
            password_confirm: password.clone(),
            password,
            password_hash,
            desktop_environment: norm
                .get_path(&["desktop", "environment"])
                .and_then(JsonValue::as_str)
                .unwrap_or("plasma")
                .into(),
            profile: norm
                .get("profile")
                .and_then(|v| v.as_str())
                .unwrap_or("desktop")
                .to_string(),
            palette: norm
                .get_path(&["theme", "palette"])
                .and_then(|v| v.as_str())
                .unwrap_or(default_pal)
                .to_string(),
            encryption: norm
                .get_path(&["storage", "encryption"])
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            luks_password_confirm: luks_password.clone(),
            luks_password,
            locale: norm
                .get("locale")
                .and_then(|v| v.as_str())
                .unwrap_or("en_US.UTF-8")
                .to_string(),
            keyboard_layout: norm
                .get_path(&["keyboard", "layout"])
                .and_then(|v| v.as_str())
                .unwrap_or("us")
                .to_string(),
            timezone: norm
                .get("timezone")
                .and_then(|v| v.as_str())
                .unwrap_or("UTC")
                .to_string(),
            network: norm
                .get("network")
                .cloned()
                .unwrap_or_else(|| JsonValue::Object(Vec::new())),
            dns_mode: norm
                .get_path(&["network", "dns"])
                .and_then(|v| v.as_str())
                .unwrap_or("system")
                .to_string(),
            gpus,
            prime,
            target_root: PathBuf::from("/mnt"),
            disk_identity: parsed
                .get("diskIdentity")
                .map(DiskIdentity::from_json)
                .transpose()
                .map_err(|e| vec![e])?,
        };
        Ok((st, warnings))
    }

    pub fn export_preseed_file(&self, path: &Path) -> Result<(), String> {
        let mut doc = self.to_preseed_doc().map_err(|errs| errs.join("\n"))?;
        doc.remove("password");
        doc.remove("luksPassword");
        doc.remove("diskIdentity");
        write_private_file_atomic(path, format!("{}\n", doc.to_string_pretty()).as_bytes())
            .map_err(|e| format!("failed to write preseed to {}: {}", path.display(), e))?;
        Ok(())
    }
}

/// Computes GPU vendor list, detailed PCI device metadata, and optional Hybrid PRIME bus IDs
/// from a single `/sys/bus/pci/devices` scan.
pub fn gpu_topology_from_devices(devices: &[GpuDeviceInfo]) -> (Vec<String>, Option<JsonValue>) {
    let mut gpus: Vec<String> = Vec::new();
    let mut intel_bus: Option<&str> = None;
    let mut amd_bus: Option<&str> = None;
    let mut nvidia_bus: Option<&str> = None;

    for dev in devices {
        if !gpus.iter().any(|g| g == &dev.vendor) {
            gpus.push(dev.vendor.clone());
        }
        if dev.decimal_bus_id.is_empty() {
            continue;
        }
        match dev.vendor.as_str() {
            "intel" if intel_bus.is_none() => intel_bus = Some(&dev.decimal_bus_id),
            "amd" if amd_bus.is_none() => amd_bus = Some(&dev.decimal_bus_id),
            "nvidia" if nvidia_bus.is_none() => nvidia_bus = Some(&dev.decimal_bus_id),
            _ => {}
        }
    }
    gpus.sort();

    let has_nvidia = gpus.iter().any(|g| g == "nvidia");
    let has_igpu = gpus.iter().any(|g| g == "amd" || g == "intel");
    if has_nvidia && has_igpu {
        if let Some(nv_id) = nvidia_bus {
            let mut prime_fields = Vec::new();
            if let Some(intel_id) = intel_bus {
                prime_fields.push(("intelBusId".into(), JsonValue::String(intel_id.to_string())));
            } else if let Some(amd_id) = amd_bus {
                prime_fields.push(("amdgpuBusId".into(), JsonValue::String(amd_id.to_string())));
            }
            if !prime_fields.is_empty() {
                prime_fields.push(("nvidiaBusId".into(), JsonValue::String(nv_id.to_string())));
                return (gpus, Some(JsonValue::Object(prime_fields)));
            }
        }
    }

    (gpus, None)
}

pub fn detect_live_gpu_topology() -> (Vec<String>, Option<JsonValue>) {
    let devices = detect_pci_gpu_devices();
    gpu_topology_from_devices(&devices)
}

pub fn run_preflight(cfg: &AppConfig) -> PreflightReport {
    let t0 = Instant::now();
    let mounts_content = fs::read_to_string("/proc/mounts").unwrap_or_default();
    let is_live_cd = is_live_cd_mounts(&mounts_content);
    let disks = discover_candidate_disks(&mounts_content);
    let uefi_booted = Path::new("/sys/firmware/efi").is_dir();
    let mem = read_memory_telemetry();
    let memory_gib = mem.total_gib_rounded();
    let cpu = read_cpu_info();
    let has_battery = detect_battery();
    let network_details = read_network_interfaces();
    let network_online = network_details.iter().any(|n| n.operstate == "up");
    let network_interfaces: Vec<String> = network_details
        .iter()
        .map(|n| format!("{} ({})", n.name, n.operstate))
        .collect();
    let flake_found = cfg.flake_dir.value.join("flake.nix").exists();
    let gpu_details = detect_pci_gpu_devices();
    let (gpus, prime) = gpu_topology_from_devices(&gpu_details);
    let root = is_root();
    let pwless_sudo = !root && can_passwordless_sudo();
    let can_elevate = root || pwless_sudo || has_pkexec();
    let resource_profile = compute_nix_resource_profile(&mem, cpu.core_count);

    PreflightReport {
        is_root: root,
        can_elevate,
        has_passwordless_sudo: pwless_sudo,
        is_live_cd,
        uefi_booted,
        memory_gib,
        swap_mib: mem.swap_total_mib,
        cpu_count: cpu.core_count,
        cpu_uarch: cpu.uarch,
        cpu_model: cpu.model_name,
        has_battery,
        network_online,
        network_interfaces,
        network_details,
        flake_found,
        flake_dir: cfg.flake_dir.value.display().to_string(),
        disks,
        gpus,
        gpu_details,
        prime,
        resource_profile,
        preflight_ms: t0.elapsed().as_millis() as u64,
    }
}

/// Ensures runtime `PATH` includes bundled installer utilities (`mkpasswd`, `disko`, `util-linux`,
/// NixOS system tools) and `NIX_CONFIG` enables `nix-command` and `flakes` automatically.
pub fn ensure_installer_runtime_env() {
    let mut path_parts: Vec<String> = Vec::new();
    let trusted_dirs = [
        "/run/wrappers/bin",
        "/run/current-system/sw/bin",
        "/nix/var/nix/profiles/default/bin",
        "/root/.nix-profile/bin",
        "/usr/sbin",
        "/usr/bin",
        "/sbin",
        "/bin",
    ];
    let append_unique_dir = |parts: &mut Vec<String>, seg: &str| {
        if !seg.is_empty() && !parts.iter().any(|p| p.split(':').any(|x| x == seg)) {
            parts.push(seg.to_string());
        }
    };
    if let Some(baked) = option_env!("STRATA_RUNTIME_PATH") {
        if !baked.is_empty() {
            path_parts.push(baked.to_string());
        }
    }
    if is_root() {
        for dir in trusted_dirs {
            append_unique_dir(&mut path_parts, dir);
        }
        if let Ok(existing) = env::var("PATH") {
            for seg in existing.split(':') {
                if seg.starts_with('/') {
                    append_unique_dir(&mut path_parts, seg);
                }
            }
        }
    } else {
        if let Ok(existing) = env::var("PATH") {
            if !existing.is_empty() {
                path_parts.push(existing);
            }
        }
        for extra in trusted_dirs {
            append_unique_dir(&mut path_parts, extra);
        }
    }
    env::set_var("PATH", path_parts.join(":"));

    let existing_nix_cfg = env::var("NIX_CONFIG").unwrap_or_default();
    if !existing_nix_cfg.contains("experimental-features") {
        let new_cfg = if existing_nix_cfg.trim().is_empty() {
            "experimental-features = nix-command flakes".to_string()
        } else {
            format!(
                "{}\nexperimental-features = nix-command flakes",
                existing_nix_cfg.trim_end()
            )
        };
        env::set_var("NIX_CONFIG", new_cfg);
    }
}

fn detect_default_timezone() -> String {
    if let Ok(tz) = env::var("TZ") {
        let trimmed = tz.trim().trim_start_matches(':');
        if !trimmed.is_empty() && !trimmed.starts_with('/') && !trimmed.contains("..") {
            return trimmed.to_string();
        }
    }
    if let Ok(link) = fs::read_link("/etc/localtime") {
        let s = link.display().to_string();
        if let Some((_, after)) = s.split_once("zoneinfo/") {
            if !after.is_empty() && !after.contains("..") {
                return after.to_string();
            }
        }
    }
    "UTC".to_string()
}

fn detect_default_locale() -> String {
    if let Ok(lang) = env::var("LANG") {
        let trimmed = lang.trim();
        if !trimmed.is_empty()
            && trimmed != "C"
            && trimmed != "POSIX"
            && (trimmed.contains("UTF-8") || trimmed.contains("utf8"))
        {
            return trimmed.replace("utf8", "UTF-8");
        }
    }
    "en_US.UTF-8".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConfigOverrides;
    use std::collections::BTreeMap;

    #[test]
    fn test_pci_bdf_conversion() {
        assert_eq!(
            pci_bdf_to_decimal_bus_id("0000:00:02.0"),
            Some("PCI:0:2:0".into())
        );
        assert_eq!(
            pci_bdf_to_decimal_bus_id("0000:01:00.0"),
            Some("PCI:1:0:0".into())
        );
        assert_eq!(
            pci_bdf_to_decimal_bus_id("0000:0a:1f.3"),
            Some("PCI:10:31:3".into())
        );

        let hybrid = vec![
            GpuDeviceInfo {
                vendor: "intel".into(),
                bdf: "0000:00:02.0".into(),
                decimal_bus_id: "PCI:0:2:0".into(),
                pci_device_id: "0x9a49".into(),
                driver: "i915".into(),
            },
            GpuDeviceInfo {
                vendor: "nvidia".into(),
                bdf: "0000:01:00.0".into(),
                decimal_bus_id: "PCI:1:0:0".into(),
                pci_device_id: "0x25a2".into(),
                driver: "nvidia".into(),
            },
        ];
        let (vendors, prime) = gpu_topology_from_devices(&hybrid);
        assert_eq!(vendors, vec!["intel", "nvidia"]);
        let pr = prime.expect("prime object generated");
        assert_eq!(
            pr.get("intelBusId").and_then(|v| v.as_str()),
            Some("PCI:0:2:0")
        );
        assert_eq!(
            pr.get("nvidiaBusId").and_then(|v| v.as_str()),
            Some("PCI:1:0:0")
        );
    }

    #[test]
    fn uefi_requirement_accepts_uefi_and_rejects_legacy_boot() {
        assert!(require_uefi(true).is_ok());
        let error = require_uefi(false).unwrap_err();
        assert!(error.contains("Reboot"));
        assert!(error.contains("no drive has been erased"));
    }

    #[test]
    fn test_wizard_requires_custom_dns_only_for_explicit_strict_tls() {
        let cfg =
            AppConfig::resolve_with_env(&ConfigOverrides::default(), &BTreeMap::new()).unwrap();
        let mut wiz = InstallerWizardState::new_detected(&cfg);
        wiz.disk = "/dev/vda".into();
        wiz.encryption = false;
        wiz.password_hash = "test-hash".into();
        wiz.timezone = "UTC".into();
        wiz.edition = "origin".into();
        wiz.dns_mode = "system".into();
        assert_eq!(wiz.validate("", false), Ok(()));
        assert_eq!(validate_preseed(&wiz.to_preseed_doc().unwrap()), Ok(()));
        wiz.network
            .set("dnsOverTls", JsonValue::String("strict".into()));
        let errors = wiz.validate("", false).unwrap_err();
        assert!(errors
            .iter()
            .any(|e| e.contains("set DNS Resolver to quad9")));

        wiz.dns_mode = "quad9".into();
        assert_eq!(wiz.validate("", false), Ok(()));
        assert_eq!(validate_preseed(&wiz.to_preseed_doc().unwrap()), Ok(()));
        assert_eq!(
            wiz.to_preseed_doc()
                .unwrap()
                .str_at(&["network", "dnsOverTls"]),
            Some("strict")
        );
        wiz.network = JsonValue::Object(Vec::new());
        wiz.edition = "standard".into();
        wiz.dns_mode = "system".into();
        assert_eq!(wiz.validate("", false), Ok(()));
        assert_eq!(validate_preseed(&wiz.to_preseed_doc().unwrap()), Ok(()));
    }

    #[test]
    fn test_whole_disk_and_live_guard() {
        assert!(is_whole_disk_path("/dev/vda"));
        assert!(is_whole_disk_path("/dev/sda"));
        assert!(is_whole_disk_path("/dev/nvme0n1"));
        assert!(is_whole_disk_path("/dev/disk/by-id/ata-Samsung_SSD"));
        assert!(!is_whole_disk_path("/dev/disk/by-id/ata-Samsung_SSD-part1"));
        assert!(!is_whole_disk_path("/dev/sda1"));
        assert!(!is_whole_disk_path("/dev/nvme0n1p1"));
        assert!(!is_whole_disk_path("/dev/loop0"));
        assert!(!is_whole_disk_path("/dev/zram0"));
        assert!(!disks::is_whole_disk_resolved(
            "/dev/disk/by-id/ata-Samsung_SSD",
            Some("/dev/sda1")
        ));
        assert!(disks::is_whole_disk_resolved(
            "/dev/disk/by-id/ata-Samsung_SSD",
            Some("/dev/sda")
        ));

        let mounts = "/dev/sda2 / btrfs rw 0 0\n/dev/sdb1 /iso iso9660 ro 0 0\n/dev/nvme0n1p2 /nix/store btrfs ro 0 0\n/dev/vdb1 /persist btrfs rw 0 0\n/dev/vdc1 /boot vfat rw 0 0\n";
        assert!(is_live_or_backing_disk("/dev/sda", mounts));
        assert!(!is_live_or_backing_disk("/dev/sdaa", mounts));
        assert!(is_live_or_backing_disk("/dev/sdb", mounts));
        assert!(is_live_or_backing_disk("/dev/nvme0n1", mounts));
        assert!(!is_live_or_backing_disk("/dev/nvme0n10", mounts));
        assert!(is_live_or_backing_disk("/dev/vdb", mounts));
        assert!(is_live_or_backing_disk("/dev/vdc", mounts));
        assert!(!is_live_or_backing_disk("/dev/vda", mounts));

        let sym_dir = env::temp_dir().join(format!("strata-disk-sym-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&sym_dir);
        fs::create_dir_all(&sym_dir).unwrap();
        let sym_disk = sym_dir.join("by-id-live-alias");
        std::os::unix::fs::symlink("/dev/null", &sym_disk).unwrap();
        assert!(is_live_or_backing_disk(
            &sym_disk.display().to_string(),
            "/dev/null /persist btrfs rw 0 0\n"
        ));
        let _ = fs::remove_dir_all(&sym_dir);

        assert!(dev_belongs_to_disk("/dev/sda2", "/dev/sda"));
        assert!(!dev_belongs_to_disk("/dev/sdaa1", "/dev/sda"));
        assert!(dev_belongs_to_disk("/dev/nvme0n1p2", "/dev/nvme0n1"));
        assert!(!dev_belongs_to_disk("/dev/nvme0n10p1", "/dev/nvme0n1"));
    }

    #[test]
    fn test_pure_rust_stage_clean_flake_copy_skips_heavy_dirs_and_rejects_escape() {
        let dir = env::temp_dir().join(format!("strata-stage-flake-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let src = dir.join("src_flake");
        let dst = dir.join("dst_flake");
        fs::create_dir_all(src.join(".git/objects")).unwrap();
        fs::create_dir_all(src.join("target/debug")).unwrap();
        fs::create_dir_all(src.join("modules")).unwrap();
        fs::write(src.join("flake.nix"), "{ description = \"test\"; }\n").unwrap();
        fs::write(src.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(src.join("target/debug/blob"), "ignored\n").unwrap();
        fs::write(src.join("modules/core.nix"), "{ }\n").unwrap();
        fs::write(src.join("install.sh"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(src.join("install.sh"), fs::Permissions::from_mode(0o555)).unwrap();
        fs::set_permissions(
            src.join("modules/core.nix"),
            fs::Permissions::from_mode(0o444),
        )
        .unwrap();

        let doc = JsonValue::parse(r#"{"schemaVersion":2,"hostname":"strata"}"#).unwrap();
        stage_clean_flake_copy(&src, &dst, &doc).unwrap();
        assert!(dst.join("flake.nix").exists());
        assert!(dst.join("modules/core.nix").exists());
        assert!(dst.join("manifest.json").exists());
        assert!(!dst.join(".git").exists(), ".git must be skipped");
        assert!(!dst.join("target").exists(), "target must be skipped");
        assert_eq!(
            fs::metadata(dst.join("install.sh"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
        assert_eq!(
            fs::metadata(dst.join("modules/core.nix"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o644
        );

        // Symlink escaping outside src_flake must be rejected
        std::os::unix::fs::symlink("/etc/passwd", src.join("bad_link")).unwrap();
        let dst2 = dir.join("dst_flake_bad");
        assert!(stage_clean_flake_copy(&src, &dst2, &doc).is_err());
        let _ = fs::remove_file(src.join("bad_link"));

        // Internal recursive directory symlink cycle must be rejected (DoS guard)
        std::os::unix::fs::symlink(&src, src.join("modules/loop_to_root")).unwrap();
        let dst3 = dir.join("dst_flake_cycle");
        let cycle_err = stage_clean_flake_copy(&src, &dst3, &doc).unwrap_err();
        assert!(cycle_err.contains("symlink cycle"), "got: {}", cycle_err);

        let timings = vec![
            StageTiming {
                stage: "Preflight".into(),
                elapsed_ms: 150,
            },
            StageTiming {
                stage: "Disko".into(),
                elapsed_ms: 4200,
            },
        ];
        assert_eq!(
            format_stage_timings(&timings),
            "Preflight 0.1s · Disko 4.2s"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_preseed_encryption_import_password_override_and_target_root() {
        let dir = env::temp_dir().join(format!("strata-preseed-luks-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let cfg =
            AppConfig::resolve_with_env(&ConfigOverrides::default(), &BTreeMap::new()).unwrap();
        let mut wiz = InstallerWizardState::new_detected(&cfg);
        wiz.disk = "/dev/vda".into();
        wiz.encryption = true;
        wiz.use_login_pw_for_luks = true;
        wiz.password = "login-pass-1".into();
        wiz.password_confirm = "login-pass-1".into();

        assert_eq!(wiz.desktop_environment, "plasma");
        wiz.desktop_environment = "gnome".into();
        let exported = dir.join("exported.json");
        wiz.export_preseed_file(&exported).unwrap();

        let (mut imported, _) = InstallerWizardState::from_preseed_file(&exported).unwrap();
        assert_eq!(imported.desktop_environment, "gnome");
        assert!(imported.encryption);
        assert!(!imported.password_hash.is_empty());
        assert!(!imported.use_login_pw_for_luks);
        assert!(
            imported.validate("", false).is_err(),
            "empty LUKS passphrase must fail"
        );

        imported.luks_password = "luks-only-pass".into();
        imported.luks_password_confirm = "luks-only-pass".into();
        assert!(imported.validate("", false).is_ok());

        let old_hash = imported.password_hash.clone();
        imported.password = "new-login-pass".into();
        imported.password_confirm = "mismatch".into();
        assert!(imported.validate("", false).is_err());
        imported.password_confirm = "new-login-pass".into();
        assert!(imported.validate("", false).is_ok());
        let doc = imported.to_preseed_doc().unwrap();
        assert_ne!(
            doc.get("passwordHash").and_then(|v| v.as_str()).unwrap(),
            old_hash
        );

        imported.password.clear();
        imported.password_confirm.clear();
        imported.password_hash = "!".into();
        assert!(imported.validate("", false).is_err());

        let mut custom_root = wiz.clone();
        custom_root.target_root = PathBuf::from("/mnt/custom");
        assert!(custom_root.validate("", false).is_ok());
        assert!(custom_root.validate("", true).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_export_preseed_preserves_parent_dir_mode() {
        let dir = env::temp_dir().join(format!("strata-preseed-exp-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();

        let mut wiz = InstallerWizardState::new_detected(
            &AppConfig::resolve_with_env(&ConfigOverrides::default(), &BTreeMap::new()).unwrap(),
        );
        wiz.disk = "/dev/vda".into();
        wiz.encryption = false;
        wiz.password = "test-pw-123".into();
        wiz.password_confirm = "test-pw-123".into();

        let out = dir.join("preseed.json");
        wiz.export_preseed_file(&out).unwrap();
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(
            fs::metadata(&out).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let raw = fs::read_to_string(&out).unwrap();
        assert!(!raw.contains("test-pw-123"));
        assert!(raw.contains("passwordHash"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_dry_run_staging_v2_and_0644_warning() {
        let dir = env::temp_dir().join(format!("strata-installer-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let preseed_v2_path = dir.join("preseed-v2.json");
        fs::write(
            &preseed_v2_path,
            r#"{
              "schemaVersion": 2,
              "hostname": "strata-box",
              "username": "bob",
              "password": "secret-plain-password",
              "storage": { "disk": "/dev/vda", "encryption": false },
              "hardware": { "gpu": ["amd"] },
              "features": { "gaming": true }
            }"#,
        )
        .unwrap();
        fs::set_permissions(&preseed_v2_path, fs::Permissions::from_mode(0o644)).unwrap();

        let (state, warnings) = InstallerWizardState::from_preseed_file(&preseed_v2_path).unwrap();
        assert_eq!(state.hostname, "strata-box");
        assert_eq!(state.disk, "/dev/vda");
        assert!(warnings.iter().any(|w| w.contains("0644")));

        let raw_doc = JsonValue::parse(&fs::read_to_string(&preseed_v2_path).unwrap()).unwrap();
        let stage_root = dir.join("mnt");
        let cfg =
            AppConfig::resolve_with_env(&ConfigOverrides::default(), &BTreeMap::new()).unwrap();
        let clean = stage_dry_run_install(&cfg, &raw_doc, &stage_root).unwrap();

        assert_eq!(clean.get("schemaVersion").and_then(|v| v.as_i64()), Some(2));
        assert!(clean.get("password").is_none());
        assert_eq!(
            clean
                .get_path(&["features", "gaming"])
                .and_then(|v| v.as_bool()),
            Some(true)
        );

        let pw_file = stage_root.join("persist/secrets/bob.passwd");
        let mf_file = stage_root.join("persist/etc/nixos/manifest.json");
        let mid_p = stage_root.join("persist/etc/machine-id");
        let mid_r = stage_root.join("etc/machine-id");
        assert!(pw_file.exists());
        assert!(mf_file.exists());
        assert!(is_valid_machine_id_content(
            &fs::read_to_string(&mid_p).unwrap()
        ));
        assert!(is_valid_machine_id_content(
            &fs::read_to_string(&mid_r).unwrap()
        ));
        assert_eq!(
            fs::metadata(&pw_file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&mf_file).unwrap().permissions().mode() & 0o777,
            0o644
        );
        assert!(!fs::read_to_string(&mf_file)
            .unwrap()
            .contains("secret-plain-password"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_password_hashing_never_returns_locked_bang() {
        let h = hash_password("correct-horse-battery-staple").expect("hash succeeds");
        assert!(!h.is_empty());
        assert_ne!(h, "!");
        assert!(h.starts_with('$'));
    }

    #[test]
    fn test_parse_meminfo_and_resource_tiers() {
        let sample_4g = "MemTotal: 4096000 kB\nMemFree: 512000 kB\nMemAvailable: 2048000 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n";
        let m4 = parse_meminfo(sample_4g);
        assert_eq!(m4.total_gib_rounded(), 4);
        assert_eq!(m4.swap_total_mib, 0);
        let p4 = compute_nix_resource_profile(&m4, 8);
        assert_eq!(p4.max_jobs, 1);
        assert_eq!(p4.cores, 2);
        assert_eq!(p4.max_substitution_jobs, 6);
        assert!(p4.low_memory_mode);

        let sample_16g = "MemTotal: 16777216 kB\nMemAvailable: 12582912 kB\nSwapTotal: 4194304 kB\nSwapFree: 4194304 kB\n";
        let m16 = parse_meminfo(sample_16g);
        assert_eq!(m16.total_gib_rounded(), 16);
        let p16 = compute_nix_resource_profile(&m16, 12);
        assert_eq!(p16.max_jobs, 2);
        assert_eq!(p16.cores, 8);
        assert_eq!(p16.max_substitution_jobs, 24);
        assert!(!p16.low_memory_mode);

        let sample_32g =
            "MemTotal: 33554432 kB\nMemAvailable: 25165824 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n";
        let m32 = parse_meminfo(sample_32g);
        let p32 = compute_nix_resource_profile(&m32, 16);
        assert_eq!(p32.max_jobs, 6);
        assert_eq!(p32.cores, 12);
        assert_eq!(p32.max_substitution_jobs, 32);
        assert!(!p32.low_memory_mode);

        let live = "none / tmpfs rw 0 0\n/dev/sr0 /iso iso9660 ro 0 0\n";
        assert!(is_live_cd_mounts(live));
        let installed = "/dev/nvme0n1p2 / btrfs rw 0 0\n/dev/nvme0n1p1 /boot vfat rw 0 0\n";
        assert!(!is_live_cd_mounts(installed));
    }

    #[test]
    fn test_verify_installed_target_checks_all_artifacts() {
        let dir = env::temp_dir().join(format!("strata-verify-target-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // Empty target must fail verification with actionable errors
        let err = verify_installed_target(&dir).unwrap_err();
        assert!(err.contains("system profile"));
        assert!(err.contains("manifest"));
        assert!(err.contains("machine-id"));
        assert!(err.contains("bootloader"));

        // Populate all required post-install artifacts
        fs::create_dir_all(dir.join("nix/var/nix/profiles")).unwrap();
        std::os::unix::fs::symlink(
            "/nix/store/fake-system",
            dir.join("nix/var/nix/profiles/system"),
        )
        .unwrap();
        fs::create_dir_all(dir.join("persist/etc/nixos")).unwrap();
        fs::write(dir.join("persist/etc/nixos/manifest.json"), "{}\n").unwrap();
        ensure_target_machine_id(&dir).unwrap();
        fs::create_dir_all(dir.join("boot/loader")).unwrap();
        fs::write(dir.join("boot/loader/loader.conf"), "timeout 2\n").unwrap();

        let verified = verify_installed_target(&dir).expect("complete target passes verification");
        assert_eq!(verified.len(), 4);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_disk_identity_preseed_is_validated_and_stripped() {
        let mut doc = JsonValue::parse(include_str!(env!("STRATA_MANIFEST_EXAMPLE_JSON"))).unwrap();
        let identity = JsonValue::parse(
            r#"{
              "path": "/dev/vda",
              "rdev": 65024,
              "major": 254,
              "minor": 0,
              "diskseq": 7,
              "serial": "chosen",
              "wwid": null,
              "model": "VirtIO Block Disk",
              "sizeBytes": 42949672960
            }"#,
        )
        .unwrap();
        doc.set("diskIdentity", identity);
        assert_eq!(validate_preseed(&doc), Ok(()));
        assert!(sanitize_manifest_for_target(&doc)
            .get("diskIdentity")
            .is_none());
    }
}
