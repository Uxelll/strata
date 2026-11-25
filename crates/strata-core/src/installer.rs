//! StrataOS Graphical & Preseed Installer Engine:
//! Hardware/Disk Enumeration, Live-Media/Ventoy Protection, Automatic Hybrid GPU PRIME Detection,
//! Yescrypt Password Hashing, Git-Clean Flake Staging, Stateless `machine-id` Provisioning,
//! Preseed Import/Export, Dry-Run Staging, Real-Time 5-Phase Installation, and Repair Mode.

use crate::config::AppConfig;
use crate::contract::{dns_modes, palettes, profiles, reserved_usernames};
pub use crate::hardware::{
    compute_nix_resource_profile, detect_battery, detect_cpu_count, detect_live_gpus,
    detect_x86_64_uarch, is_live_cd_environment, is_live_cd_mounts, parse_meminfo,
    read_memory_telemetry, MemoryTelemetry, NixResourceProfile,
};
use crate::json::JsonValue;
use crate::lock::{
    can_passwordless_sudo, has_pkexec, is_root, priv_helper_command, write_private_file_atomic,
    write_secret_file_direct,
};
use crate::schema::{
    is_valid_hostname, is_valid_timezone, is_valid_username, normalize_to_v2, validate_manifest,
    validate_preseed,
};
use crate::ProgressEvent;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{chown, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub const INSTALL_LOG_PATH: &str = "/tmp/strata-install.log";
const O_NOFOLLOW: i32 = 0x20000;

struct LuksKeyGuard {
    path: PathBuf,
    len: usize,
}

impl Drop for LuksKeyGuard {
    fn drop(&mut self) {
        if let Ok(meta) = fs::symlink_metadata(&self.path) {
            if !meta.file_type().is_symlink() {
                let wipe_len = self.len.max(64);
                if let Ok(mut f) = OpenOptions::new()
                    .write(true)
                    .custom_flags(O_NOFOLLOW)
                    .open(&self.path)
                {
                    let _ = f.write_all(&vec![0u8; wipe_len]);
                    let _ = f.sync_all();
                }
                let _ = fs::remove_file(&self.path);
            }
        }
    }
}

struct TempDirGuard {
    path: PathBuf,
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if self.path.exists() {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

#[derive(Clone, Debug)]
pub struct DiskCandidate {
    pub path: String,
    pub name: String,
    pub model: String,
    pub size_bytes: u64,
    pub size_gib: String,
    pub transport: String,
    pub removable: bool,
    pub read_only: bool,
    pub partitions: Vec<String>,
    pub is_live_media: bool,
}

impl DiskCandidate {
    pub fn eligible(&self) -> bool {
        !self.is_live_media && !self.read_only && self.size_bytes > 0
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
    pub has_battery: bool,
    pub network_online: bool,
    pub network_interfaces: Vec<String>,
    pub flake_found: bool,
    pub flake_dir: String,
    pub disks: Vec<DiskCandidate>,
    pub gpus: Vec<String>,
    pub prime: Option<JsonValue>,
    pub resource_profile: NixResourceProfile,
}

#[derive(Clone, Debug)]
pub struct InstallerWizardState {
    pub disk: String,
    pub hostname: String,
    pub username: String,
    pub password: String,
    pub password_confirm: String,
    pub password_hash: String,
    pub profile: String,
    pub palette: String,
    pub encryption: bool,
    pub use_login_pw_for_luks: bool,
    pub luks_password: String,
    pub luks_password_confirm: String,
    pub locale: String,
    pub keyboard_layout: String,
    pub timezone: String,
    pub dns_mode: String,
    pub gpus: Vec<String>,
    pub prime: Option<JsonValue>,
    pub target_root: PathBuf,
}

impl InstallerWizardState {
    pub fn new_detected(_cfg: &AppConfig) -> Self {
        let mounts_content = fs::read_to_string("/proc/mounts").unwrap_or_default();
        let disks = discover_candidate_disks(&mounts_content);
        let has_battery = detect_battery();
        let (gpus, prime) = detect_live_gpu_topology();
        let default_disk = disks
            .iter()
            .find(|d| d.eligible())
            .map(|d| d.path.clone())
            .unwrap_or_else(|| "/dev/vda".to_string());

        Self {
            disk: default_disk,
            hostname: "strata".into(),
            username: "user".into(),
            password: String::new(),
            password_confirm: String::new(),
            password_hash: String::new(),
            profile: if has_battery { "laptop" } else { "desktop" }.into(),
            palette: "obsidian-cyan".into(),
            encryption: true,
            use_login_pw_for_luks: true,
            luks_password: String::new(),
            luks_password_confirm: String::new(),
            locale: detect_default_locale(),
            keyboard_layout: "us".into(),
            timezone: detect_default_timezone(),
            dns_mode: "system".into(),
            gpus,
            prime,
            target_root: PathBuf::from("/mnt"),
        }
    }

    pub fn validate(&self, mounts_content: &str, enforce_live_disk: bool) -> Result<(), Vec<String>> {
        let mut errs = Vec::new();
        let disk = self.disk.trim();
        if !is_whole_disk_target(disk) {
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

        let has_usable_hash = !self.password_hash.trim().is_empty() && self.password_hash.trim() != "!";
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

        if !profiles().contains(&self.profile.as_str()) {
            errs.push(format!("Invalid profile '{}'.", self.profile));
        }
        if !palettes().contains(&self.palette.as_str()) {
            errs.push(format!("Invalid palette '{}'.", self.palette));
        }
        if !dns_modes().contains(&self.dns_mode.as_str()) {
            errs.push(format!("Invalid DNS mode '{}'.", self.dns_mode));
        }
        if !is_valid_timezone(self.timezone.trim()) {
            errs.push("Timezone must be a valid IANA identifier (e.g. 'UTC', 'Europe/Berlin').".into());
        }
        let kb = self.keyboard_layout.trim();
        if kb.is_empty() || kb.contains('"') || kb.contains('\'') || kb.contains('\\') || kb.contains('\n') {
            errs.push("Keyboard layout must be a valid non-empty XKB code without quotes/backslashes.".into());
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

        let mut doc = JsonValue::Object(vec![
            ("schemaVersion".into(), JsonValue::Number(2.0)),
            ("hostname".into(), JsonValue::String(self.hostname.trim().to_string())),
            ("username".into(), JsonValue::String(self.username.trim().to_string())),
            ("passwordHash".into(), JsonValue::String(pw_hash)),
            ("timezone".into(), JsonValue::String(self.timezone.trim().to_string())),
            ("locale".into(), JsonValue::String(self.locale.trim().to_string())),
            ("profile".into(), JsonValue::String(self.profile.clone())),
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
                    ("disk".into(), JsonValue::String(self.disk.trim().to_string())),
                    ("encryption".into(), JsonValue::Bool(self.encryption)),
                ]),
            ),
            (
                "network".into(),
                JsonValue::Object(vec![("dns".into(), JsonValue::String(self.dns_mode.clone()))]),
            ),
            ("hardware".into(), JsonValue::Object(hw_obj)),
        ]);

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

        let gpus = norm
            .get_path(&["hardware", "gpu"])
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let prime = norm.get_path(&["hardware", "prime"]).cloned();

        let use_login_pw_for_luks = if password.is_empty() && !password_hash.is_empty() {
            false
        } else {
            luks_password.is_empty() || luks_password == password
        };
        let st = Self {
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
            profile: norm
                .get("profile")
                .and_then(|v| v.as_str())
                .unwrap_or("desktop")
                .to_string(),
            palette: norm
                .get_path(&["theme", "palette"])
                .and_then(|v| v.as_str())
                .unwrap_or("obsidian-cyan")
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
            dns_mode: norm
                .get_path(&["network", "dns"])
                .and_then(|v| v.as_str())
                .unwrap_or("system")
                .to_string(),
            gpus,
            prime,
            target_root: PathBuf::from("/mnt"),
        };
        Ok((st, warnings))
    }

    pub fn export_preseed_file(&self, path: &Path) -> Result<(), String> {
        let mut doc = self.to_preseed_doc().map_err(|errs| errs.join("\n"))?;
        doc.remove("password");
        doc.remove("luksPassword");
        write_private_file_atomic(path, format!("{}\n", doc.to_string_pretty()).as_bytes())
            .map_err(|e| format!("failed to write preseed to {}: {}", path.display(), e))?;
        Ok(())
    }
}

pub fn run_preflight(cfg: &AppConfig) -> PreflightReport {
    let mounts_content = fs::read_to_string("/proc/mounts").unwrap_or_default();
    let disks = discover_candidate_disks(&mounts_content);
    let uefi_booted = is_uefi_booted();
    let mem = read_memory_telemetry();
    let memory_gib = mem.total_gib_rounded();
    let cpu_count = detect_cpu_count();
    let cpu_uarch = detect_x86_64_uarch();
    let has_battery = detect_battery();
    let (network_online, network_interfaces) = detect_network_summary();
    let flake_found = cfg.flake_dir.value.join("flake.nix").exists();
    let (gpus, prime) = detect_live_gpu_topology();
    let root = is_root();
    let pwless_sudo = !root && can_passwordless_sudo();
    let can_elevate = root || pwless_sudo || has_pkexec();
    let resource_profile = compute_nix_resource_profile(&mem, cpu_count);

    PreflightReport {
        is_root: root,
        can_elevate,
        has_passwordless_sudo: pwless_sudo,
        is_live_cd: is_live_cd_environment(),
        uefi_booted,
        memory_gib,
        swap_mib: mem.swap_total_mib,
        cpu_count,
        cpu_uarch,
        has_battery,
        network_online,
        network_interfaces,
        flake_found,
        flake_dir: cfg.flake_dir.value.display().to_string(),
        disks,
        gpus,
        prime,
        resource_profile,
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

pub fn pci_bdf_to_decimal_bus_id(bdf: &str) -> Option<String> {
    let trimmed = bdf.trim();
    let without_domain = if trimmed.matches(':').count() == 2 {
        trimmed.split_once(':')?.1
    } else {
        trimmed
    };
    let (bus_hex, dev_fn) = without_domain.split_once(':')?;
    let (dev_hex, fn_hex) = dev_fn.split_once('.')?;
    let bus = u32::from_str_radix(bus_hex, 16).ok()?;
    let dev = u32::from_str_radix(dev_hex, 16).ok()?;
    let func = u32::from_str_radix(fn_hex, 16).ok()?;
    Some(format!("PCI:{}:{}:{}", bus, dev, func))
}

pub fn detect_live_gpu_topology() -> (Vec<String>, Option<JsonValue>) {
    let gpus = detect_live_gpus();
    let Ok(entries) = fs::read_dir("/sys/bus/pci/devices") else {
        return (gpus, None);
    };

    let mut intel_bus: Option<String> = None;
    let mut amd_bus: Option<String> = None;
    let mut nvidia_bus: Option<String> = None;

    let mut bdfs: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    bdfs.sort();

    for bdf in bdfs {
        let path = Path::new("/sys/bus/pci/devices").join(&bdf);
        let class = fs::read_to_string(path.join("class")).unwrap_or_default();
        if !class.trim().starts_with("0x03") {
            continue;
        }
        let vendor = fs::read_to_string(path.join("vendor")).unwrap_or_default();
        let Some(decimal_id) = pci_bdf_to_decimal_bus_id(&bdf) else {
            continue;
        };
        match vendor.trim() {
            "0x8086" if intel_bus.is_none() => intel_bus = Some(decimal_id),
            "0x1002" if amd_bus.is_none() => amd_bus = Some(decimal_id),
            "0x10de" if nvidia_bus.is_none() => nvidia_bus = Some(decimal_id),
            _ => {}
        }
    }

    let has_nvidia = gpus.iter().any(|g| g == "nvidia");
    let has_igpu = gpus.iter().any(|g| g == "amd" || g == "intel");
    if has_nvidia && has_igpu {
        if let Some(nv_id) = nvidia_bus {
            let mut prime_fields = Vec::new();
            if let Some(intel_id) = intel_bus {
                prime_fields.push(("intelBusId".into(), JsonValue::String(intel_id)));
            } else if let Some(amd_id) = amd_bus {
                prime_fields.push(("amdgpuBusId".into(), JsonValue::String(amd_id)));
            }
            if !prime_fields.is_empty() {
                prime_fields.push(("nvidiaBusId".into(), JsonValue::String(nv_id)));
                return (gpus, Some(JsonValue::Object(prime_fields)));
            }
        }
    }

    (gpus, None)
}

pub fn is_whole_disk_path(disk: &str) -> bool {
    if !disk.starts_with("/dev/")
        || disk.len() <= 5
        || disk.contains("..")
        || disk.contains("//")
        || !disk
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'.'))
    {
        return false;
    }
    let name = &disk[5..];
    if name.starts_with("loop")
        || name.starts_with("ram")
        || name.starts_with("zram")
        || name.starts_with("dm-")
        || name.starts_with("sr")
        || name.starts_with("fd")
    {
        return false;
    }
    if let Some((_, part)) = name.rsplit_once("-part") {
        if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    if (name.starts_with("nvme") || name.starts_with("mmcblk")) && name.contains('p') {
        let after_n = name.rsplit_once('p').map(|(_, s)| s).unwrap_or("");
        if !after_n.is_empty() && after_n.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    if (name.starts_with("sd")
        || name.starts_with("vd")
        || name.starts_with("hd")
        || name.starts_with("xvd"))
        && name.bytes().last().map(|b| b.is_ascii_digit()).unwrap_or(false)
    {
        return false;
    }
    true
}

fn is_whole_disk_resolved(raw: &str, canonical: Option<&str>) -> bool {
    if !is_whole_disk_path(raw) {
        return false;
    }
    match canonical {
        Some(canon) => is_whole_disk_path(canon),
        None => true,
    }
}

pub fn is_whole_disk_target(disk: &str) -> bool {
    if !is_whole_disk_path(disk) {
        return false;
    }
    let canon = fs::canonicalize(disk).ok().map(|p| p.display().to_string());
    is_whole_disk_resolved(disk, canon.as_deref())
}

pub fn dev_belongs_to_disk(dev: &str, disk: &str) -> bool {
    if dev == disk {
        return true;
    }
    let Some(suffix) = dev.strip_prefix(disk) else {
        return false;
    };
    if suffix.is_empty() {
        return true;
    }
    let disk_name = disk.rsplit('/').next().unwrap_or(disk);
    if disk_name.starts_with("nvme") || disk_name.starts_with("mmcblk") {
        if let Some(part) = suffix.strip_prefix('p') {
            return !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        }
        return false;
    }
    suffix.bytes().all(|b| b.is_ascii_digit())
}

fn collect_backing_dev_paths(dev: &str, visited: &mut Vec<String>, out: &mut Vec<String>) {
    if visited.iter().any(|v| v == dev) {
        return;
    }
    visited.push(dev.to_string());
    out.push(dev.to_string());

    let resolved = fs::canonicalize(dev)
        .ok()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| dev.to_string());
    if resolved != dev && !out.iter().any(|x| x == &resolved) {
        out.push(resolved.clone());
    }

    let kname = resolved.rsplit('/').next().unwrap_or("");
    if !kname.is_empty() {
        let slaves_dir = Path::new("/sys/block").join(kname).join("slaves");
        if let Ok(entries) = fs::read_dir(&slaves_dir) {
            for entry in entries.flatten() {
                if let Ok(slave_name) = entry.file_name().into_string() {
                    let slave_dev = format!("/dev/{}", slave_name);
                    collect_backing_dev_paths(&slave_dev, visited, out);
                }
            }
        }
    }
}

pub fn is_live_or_backing_disk(disk: &str, mounts_content: &str) -> bool {
    let protected_mounts = [
        "/",
        "/boot",
        "/persist",
        "/iso",
        "/nix",
        "/nix/store",
        "/nix/.ro-store",
        "/nix/.rw-store",
        "/run/archiso/bootmnt",
        "/Ventoy",
    ];
    let mut disk_aliases = vec![disk.to_string()];
    if let Ok(canon) = fs::canonicalize(disk) {
        let canon_str = canon.display().to_string();
        if canon_str != disk {
            disk_aliases.push(canon_str);
        }
    }
    for line in mounts_content.lines() {
        let mut parts = line.split_whitespace();
        let Some(dev) = parts.next() else { continue };
        let Some(mp) = parts.next() else { continue };
        if !protected_mounts.contains(&mp) || !dev.starts_with("/dev/") {
            continue;
        }
        let mut candidates = Vec::new();
        let mut visited = Vec::new();
        collect_backing_dev_paths(dev, &mut visited, &mut candidates);
        if candidates
            .iter()
            .any(|cand| disk_aliases.iter().any(|alias| dev_belongs_to_disk(cand, alias)))
        {
            return true;
        }
    }
    false
}

pub fn format_bytes_human(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".to_string();
    }
    let gib = (bytes as f64) / (1024.0 * 1024.0 * 1024.0);
    if gib >= 1000.0 {
        let tib = gib / 1024.0;
        format!("{:.1} GiB ({:.2} TiB)", gib, tib)
    } else if gib >= 1.0 {
        format!("{:.1} GiB", gib)
    } else {
        let mib = (bytes as f64) / (1024.0 * 1024.0);
        format!("{:.0} MiB", mib)
    }
}

pub fn discover_candidate_disks(mounts_content: &str) -> Vec<DiskCandidate> {
    let mut disks = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/block") else {
        return disks;
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();

    for name in names {
        let dev_path = format!("/dev/{}", name);
        if !is_whole_disk_path(&dev_path) {
            continue;
        }
        let sys_dir = Path::new("/sys/block").join(&name);
        let sectors: u64 = fs::read_to_string(sys_dir.join("size"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let size_bytes = sectors.saturating_mul(512);
        if size_bytes == 0 {
            continue;
        }

        let vendor = fs::read_to_string(sys_dir.join("device/vendor"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let model_raw = fs::read_to_string(sys_dir.join("device/model"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let model = match (vendor.is_empty(), model_raw.is_empty()) {
            (false, false) if !model_raw.starts_with(&vendor) => format!("{} {}", vendor, model_raw),
            (_, false) => model_raw,
            (false, true) => vendor,
            (true, true) => {
                if name.starts_with("vd") {
                    "VirtIO Block Disk".to_string()
                } else if name.starts_with("nvme") {
                    "NVMe Solid State Drive".to_string()
                } else {
                    "Block Storage Device".to_string()
                }
            }
        };

        let transport = if name.starts_with("nvme") {
            "NVMe".to_string()
        } else if name.starts_with("vd") {
            "VirtIO".to_string()
        } else if name.starts_with("mmcblk") {
            "MMC/SD".to_string()
        } else {
            "SATA/USB".to_string()
        };

        let removable = fs::read_to_string(sys_dir.join("removable"))
            .map(|s| s.trim() == "1")
            .unwrap_or(false);
        let read_only = fs::read_to_string(sys_dir.join("ro"))
            .map(|s| s.trim() == "1")
            .unwrap_or(false);

        let mut partitions = Vec::new();
        if let Ok(sub_entries) = fs::read_dir(&sys_dir) {
            let mut pnames: Vec<String> = sub_entries
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|sub| sub.starts_with(&name) && sub != &name)
                .collect();
            pnames.sort();
            for p in pnames {
                let p_sectors: u64 = fs::read_to_string(sys_dir.join(&p).join("size"))
                    .ok()
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .unwrap_or(0);
                let p_size = format_bytes_human(p_sectors.saturating_mul(512));
                partitions.push(format!("{} ({})", p, p_size));
            }
        }

        let is_live_media = is_live_or_backing_disk(&dev_path, mounts_content);
        disks.push(DiskCandidate {
            path: dev_path,
            name,
            model,
            size_bytes,
            size_gib: format_bytes_human(size_bytes),
            transport,
            removable,
            read_only,
            partitions,
            is_live_media,
        });
    }

    disks.sort_by_key(|d| {
        (
            d.is_live_media || d.read_only,
            d.removable,
            d.path.clone(),
        )
    });
    disks
}

pub fn hash_password(plaintext: &str) -> Result<String, String> {
    if plaintext.is_empty() {
        return Err("password must not be empty".to_string());
    }

    let mut candidates = Vec::new();
    if let Some(baked) = option_env!("STRATA_MKPASSWD_BIN") {
        if !baked.is_empty() {
            candidates.push(baked.to_string());
        }
    }
    candidates.push("mkpasswd".to_string());

    for bin in candidates {
        if let Ok(mut child) = Command::new(&bin)
            .args(["-m", "yescrypt", "-s"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut sin) = child.stdin.take() {
                let _ = sin.write_all(format!("{}\n", plaintext).as_bytes());
                let _ = sin.flush();
                drop(sin);
            }
            if let Ok(out) = child.wait_with_output() {
                if out.status.success() {
                    let h = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if h.starts_with("$y$") || h.starts_with('$') {
                        return Ok(h);
                    }
                }
            }
        }
    }

    if let Ok(mut child) = Command::new("openssl")
        .args(["passwd", "-6", "-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut sin) = child.stdin.take() {
            let _ = sin.write_all(format!("{}\n", plaintext).as_bytes());
            let _ = sin.flush();
            drop(sin);
        }
        if let Ok(out) = child.wait_with_output() {
            if out.status.success() {
                let h = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if h.starts_with("$6$") {
                    return Ok(h);
                }
            }
        }
    }

    Err("neither `mkpasswd` (yescrypt) nor `openssl passwd` is available to hash the password; refusing to create a weak or unauthenticated credential".to_string())
}

pub fn generate_machine_id() -> String {
    if let Ok(uuid) = fs::read_to_string("/proc/sys/kernel/random/uuid") {
        let hex: String = uuid
            .trim()
            .chars()
            .filter(|c| c.is_ascii_hexdigit())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        if hex.len() == 32 {
            return hex;
        }
    }
    if let Ok(mut f) = File::open("/dev/urandom") {
        let mut buf = [0u8; 16];
        if f.read_exact(&mut buf).is_ok() {
            let mut out = String::with_capacity(32);
            for b in &buf {
                out.push_str(&format!("{:02x}", b));
            }
            return out;
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    format!("{:032x}", nanos)
}

pub fn is_valid_machine_id_content(s: &str) -> bool {
    let trimmed = s.trim();
    trimmed.len() == 32 && trimmed.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn ensure_target_machine_id(target_root: &Path) -> Result<String, String> {
    let persist_etc = target_root.join("persist/etc");
    let root_etc = target_root.join("etc");
    fs::create_dir_all(&persist_etc)
        .map_err(|e| format!("failed to create {}: {}", persist_etc.display(), e))?;
    fs::create_dir_all(&root_etc)
        .map_err(|e| format!("failed to create {}: {}", root_etc.display(), e))?;

    let persist_mid_path = persist_etc.join("machine-id");
    let root_mid_path = root_etc.join("machine-id");

    let existing_persist = fs::read_to_string(&persist_mid_path).unwrap_or_default();
    let existing_root = fs::read_to_string(&root_mid_path).unwrap_or_default();

    let machine_id = if is_valid_machine_id_content(&existing_persist) {
        existing_persist.trim().to_ascii_lowercase()
    } else if is_valid_machine_id_content(&existing_root) {
        existing_root.trim().to_ascii_lowercase()
    } else {
        generate_machine_id()
    };

    let content = format!("{}\n", machine_id);
    fs::write(&persist_mid_path, &content)
        .map_err(|e| format!("failed to write {}: {}", persist_mid_path.display(), e))?;
    let _ = fs::set_permissions(&persist_mid_path, fs::Permissions::from_mode(0o444));

    fs::write(&root_mid_path, &content)
        .map_err(|e| format!("failed to write {}: {}", root_mid_path.display(), e))?;
    let _ = fs::set_permissions(&root_mid_path, fs::Permissions::from_mode(0o444));

    if is_root() {
        let _ = chown(&persist_mid_path, Some(0), Some(0));
        let _ = chown(&root_mid_path, Some(0), Some(0));
    }

    Ok(machine_id)
}

pub fn stage_clean_flake_copy(
    src_flake: &Path,
    dst_dir: &Path,
    manifest_doc: &JsonValue,
) -> Result<(), String> {
    if !src_flake.join("flake.nix").exists() {
        return Err(format!(
            "source directory '{}' does not contain a StrataOS flake.nix",
            src_flake.display()
        ));
    }
    fs::create_dir_all(dst_dir)
        .map_err(|e| format!("failed to create {}: {}", dst_dir.display(), e))?;

    let st = Command::new("cp")
        .args(["-a"])
        .arg(format!("{}/.", src_flake.display()))
        .arg(dst_dir)
        .status()
        .map_err(|e| format!("failed to copy flake {}: {}", src_flake.display(), e))?;
    if !st.success() {
        return Err(format!(
            "cp -a failed while copying flake from {} to {}",
            src_flake.display(),
            dst_dir.display()
        ));
    }

    // Ensure owner write permissions when copying from read-only Nix store (/etc/strata/flake)
    let chmod_st = Command::new("chmod")
        .args(["-R", "u+w"])
        .arg(dst_dir)
        .status()
        .map_err(|e| format!("failed to make copied flake writable at {}: {}", dst_dir.display(), e))?;
    if !chmod_st.success() {
        return Err(format!(
            "chmod -R u+w failed on staged flake directory {}",
            dst_dir.display()
        ));
    }

    let git_dir = dst_dir.join(".git");
    if git_dir.exists() {
        let _ = fs::remove_dir_all(&git_dir);
        let _ = fs::remove_file(&git_dir);
    }

    let mf_file = dst_dir.join("manifest.json");
    fs::write(&mf_file, format!("{}\n", manifest_doc.to_string_pretty()))
        .map_err(|e| format!("failed to write {}: {}", mf_file.display(), e))?;
    let _ = fs::set_permissions(&mf_file, fs::Permissions::from_mode(0o644));

    if is_root() {
        let _ = Command::new("chown")
            .args(["-R", "0:0"])
            .arg(dst_dir)
            .status();
    }

    Ok(())
}

pub fn sanitize_manifest_for_target(preseed_or_v2: &JsonValue) -> JsonValue {
    let mut clean = normalize_to_v2(preseed_or_v2);
    clean.remove("password");
    clean.remove("passwordHash");
    clean.remove("luksPassword");
    clean.remove("confirmDisk");
    if let Some(storage) = clean.get_mut("storage") {
        storage.remove("luksKeyFile");
    }
    clean.remove("luksKeyFile");
    clean
}

fn resolve_password_hash(raw_doc: &JsonValue) -> Result<String, String> {
    if let Some(h) = raw_doc.get("passwordHash").and_then(|v| v.as_str()) {
        let trimmed = h.trim();
        if !trimmed.is_empty() && trimmed != "!" {
            return Ok(trimmed.to_string());
        }
    }
    if let Some(pw) = raw_doc.get("password").and_then(|v| v.as_str()) {
        if !pw.is_empty() {
            return hash_password(pw);
        }
    }
    Ok("!".to_string())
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
        if !trimmed.is_empty() && trimmed != "C" && trimmed != "POSIX" {
            if trimmed.contains("UTF-8") || trimmed.contains("utf8") {
                return trimmed.replace("utf8", "UTF-8");
            }
        }
    }
    "en_US.UTF-8".to_string()
}

fn detect_network_summary() -> (bool, Vec<String>) {
    let mut online = false;
    let mut ifaces = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/net") else {
        return (false, ifaces);
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n != "lo")
        .collect();
    names.sort();

    for name in names {
        let state = fs::read_to_string(Path::new("/sys/class/net").join(&name).join("operstate"))
            .unwrap_or_else(|_| "unknown".into())
            .trim()
            .to_string();
        if state == "up" {
            online = true;
        }
        ifaces.push(format!("{} ({})", name, state));
    }
    (online, ifaces)
}

fn is_uefi_booted() -> bool {
    Path::new("/sys/firmware/efi").exists()
}

fn append_install_log(line: &str) {
    if let Ok(mut f) = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o640)
        .custom_flags(O_NOFOLLOW)
        .open(INSTALL_LOG_PATH)
    {
        let _ = writeln!(f, "{}", line);
    }
}

fn run_logged_command_with_progress(
    cmd: &mut Command,
    phase_label: &str,
    base_pct: usize,
    max_pct: usize,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<(), (i32, Vec<String>)> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| {
        let msg = format!("failed to spawn {}: {}", phase_label, e);
        append_install_log(&msg);
        (1, vec![msg])
    })?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = std::sync::mpsc::channel::<String>();

    if let Some(out) = stdout {
        let tx_out = tx.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(out);
            for l in reader.lines().map_while(Result::ok) {
                let _ = tx_out.send(l);
            }
        });
    }
    if let Some(err) = stderr {
        let tx_err = tx.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(err);
            for l in reader.lines().map_while(Result::ok) {
                let _ = tx_err.send(l);
            }
        });
    }
    drop(tx);

    let mut recent_lines: Vec<String> = Vec::new();
    let mut line_count: usize = 0;
    let start = Instant::now();

    for line in rx {
        line_count += 1;
        append_install_log(&line);
        if recent_lines.len() >= 50 {
            recent_lines.remove(0);
        }
        recent_lines.push(line.clone());

        let trimmed = line.trim();
        let milestone = if let Some(rest) = trimmed.strip_prefix("copying path '") {
            let pkg = rest
                .split('\'')
                .next()
                .and_then(|s| s.rsplit('/').next())
                .unwrap_or("store path");
            Some(format!("Copying {} ({} items)", pkg, line_count))
        } else if let Some(rest) = trimmed.strip_prefix("building '") {
            let drv = rest
                .split('\'')
                .next()
                .and_then(|s| s.rsplit('/').next())
                .unwrap_or("derivation");
            Some(format!("Building {}", drv))
        } else if trimmed.starts_with("downloading '") || trimmed.starts_with("fetching ") {
            Some(format!("Downloading binary cache substitutes ({})", line_count))
        } else if trimmed.contains("installing the boot loader") || trimmed.contains("systemd-boot") {
            Some("Installing systemd-boot EFI bootloader entries".to_string())
        } else if trimmed.contains("setting up /etc") {
            Some("Activating stateless /etc & /persist layout".to_string())
        } else if trimmed.contains("Formatting") || trimmed.contains("mkfs.") || trimmed.contains("btrfs") {
            Some("Formatting GPT partitions & Btrfs subvolumes".to_string())
        } else {
            None
        };

        let span = max_pct.saturating_sub(base_pct);
        let pct = base_pct + ((line_count.min(4000) * span) / 4000).min(span);
        let detail = milestone.unwrap_or_else(|| {
            format!(
                "Processed {} lines ({}s elapsed)",
                line_count,
                start.elapsed().as_secs()
            )
        });
        on_progress(ProgressEvent {
            percent: pct,
            phase: phase_label.to_string(),
            detail,
            log_line: Some(line),
        });
    }

    let status = child.wait().map_err(|e| {
        let msg = format!("failed waiting for {}: {}", phase_label, e);
        append_install_log(&msg);
        (1, recent_lines.clone())
    })?;

    if status.success() {
        on_progress(ProgressEvent {
            percent: max_pct,
            phase: phase_label.to_string(),
            detail: format!("Completed in {}s", start.elapsed().as_secs()),
            log_line: None,
        });
        Ok(())
    } else {
        Err((status.code().unwrap_or(1), recent_lines))
    }
}

pub fn is_transient_network_failure(recent_lines: &[String]) -> bool {
    let transient_markers = [
        "unable to download",
        "HTTP error",
        "Connection reset",
        "Connection timed out",
        "Temporary failure in name resolution",
        "SSL connect error",
        "curl error",
        "cached failure of attribute",
    ];
    let deterministic_markers = [
        "IndexError:",
        "Failed to install bootloader",
        "assertion",
        "syntax error",
        "permission denied",
        "No space left on device",
        "does not exist",
        "evaluation warning",
    ];
    let joined = recent_lines.join("\n");
    if deterministic_markers.iter().any(|m| joined.contains(m)) {
        return false;
    }
    transient_markers.iter().any(|m| joined.contains(m))
}

fn format_install_diagnosis(stage: &str, recent_lines: &[String], target_root: &Path) -> String {
    let joined = recent_lines.join("\n");
    let mut msg = format!("Installation failed during {}.\n", stage);
    if joined.contains("machine-id") || joined.contains("IndexError: list index out of range") {
        msg.push_str(&format!(
            "\nCause: systemd-boot encountered an empty /etc/machine-id inside target root.\nFix: Use 'Repair Existing Target' against '{}' to regenerate machine-id and finish bootloader setup.",
            target_root.display()
        ));
    } else if joined.contains("Failed to install bootloader") || joined.contains("bootctl") || joined.contains("efi") {
        msg.push_str(&format!(
            "\nCause: EFI bootloader installation failed (verify UEFI boot mode and /boot mount).\nFix: Verify {}/boot is mounted and use 'Repair Existing Target'.",
            target_root.display()
        ));
    } else if joined.contains("unable to download") || joined.contains("curl") {
        msg.push_str(&format!(
            "\nCause: Network download from binary cache was interrupted.\nFix: Verify network connectivity and use 'Repair Existing Target' against '{}'.",
            target_root.display()
        ));
    } else {
        msg.push_str(&format!(
            "\nFull installation log saved to {}.\nYou can resume without reformatting using 'Repair Existing Target' on '{}'.",
            INSTALL_LOG_PATH,
            target_root.display()
        ));
    }
    if !recent_lines.is_empty() {
        let start = recent_lines.len().saturating_sub(15);
        msg.push_str("\n\nLast error lines:\n");
        msg.push_str(&recent_lines[start..].join("\n"));
    }
    msg
}

pub fn stage_dry_run_install(
    _cfg: &AppConfig,
    raw_preseed: &JsonValue,
    target_root: &Path,
) -> Result<JsonValue, Vec<String>> {
    validate_preseed(raw_preseed)?;
    let clean_manifest = sanitize_manifest_for_target(raw_preseed);
    validate_manifest(&clean_manifest)?;

    let disk = clean_manifest
        .get_path(&["storage", "disk"])
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !is_whole_disk_path(disk) {
        return Err(vec![format!(
            "Target disk '{}' must be a whole-disk block device.",
            disk
        )]);
    }

    let username = clean_manifest
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("user");
    let passwd_hash = resolve_password_hash(raw_preseed).map_err(|e| vec![e])?;

    if target_root != Path::new("/mnt") {
        let staged_etc = target_root.join("persist/etc/nixos");
        let staged_secrets = target_root.join("persist/secrets");
        fs::create_dir_all(&staged_etc).map_err(|e| vec![e.to_string()])?;

        let pw_file = staged_secrets.join(format!("{}.passwd", username));
        write_secret_file_direct(&pw_file, format!("{}\n", passwd_hash).as_bytes())
            .map_err(|e| vec![e.to_string()])?;

        let mf_file = staged_etc.join("manifest.json");
        fs::write(&mf_file, format!("{}\n", clean_manifest.to_string_pretty()))
            .map_err(|e| vec![e.to_string()])?;
        let _ = fs::set_permissions(&mf_file, fs::Permissions::from_mode(0o644));

        ensure_target_machine_id(target_root).map_err(|e| vec![e])?;
    }

    Ok(clean_manifest)
}

pub fn execute_install_pipeline(
    cfg: &AppConfig,
    raw_preseed: &JsonValue,
    target_root: &Path,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    ensure_installer_runtime_env();

    if cfg.dry_run.value {
        let clean = stage_dry_run_install(cfg, raw_preseed, target_root)
            .map_err(|errs| errs.join("\n"))?;
        on_progress(ProgressEvent {
            percent: 100,
            phase: "Simulation Complete".into(),
            detail: format!(
                "Simulated installation plan staged for {}",
                target_root.display()
            ),
            log_line: Some(clean.to_string_pretty()),
        });
        return Ok(format!(
            "[Simulation Mode] Validated installation plan and staged layout for {}",
            target_root.display()
        ));
    }

    if target_root != Path::new("/mnt") {
        return Err(format!(
            "Live Disko installation requires target mount root '/mnt' (got '{}').",
            target_root.display()
        ));
    }

    validate_preseed(raw_preseed).map_err(|errs| errs.join("\n"))?;
    let clean_manifest = sanitize_manifest_for_target(raw_preseed);
    validate_manifest(&clean_manifest).map_err(|errs| errs.join("\n"))?;

    let disk = clean_manifest
        .get_path(&["storage", "disk"])
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if !is_whole_disk_target(&disk) {
        return Err(format!(
            "Target disk '{}' must be a whole-disk block device.",
            disk
        ));
    }
    let mounts_content = fs::read_to_string("/proc/mounts").unwrap_or_default();
    if is_live_or_backing_disk(&disk, &mounts_content) {
        return Err(format!(
            "Safety guard triggered: '{}' backs the running system or live media.",
            disk
        ));
    }

    on_progress(ProgressEvent {
        percent: 5,
        phase: "Phase 1/5: Preflight".into(),
        detail: "Verifying root privileges, target device, and source flake".into(),
        log_line: Some(":: Phase 1/5: Preflight Safety, Hardware & Flake Verification".into()),
    });

    if !is_root() {
        return Err(
            "System installation requires root privileges. Launch StrataOS Installer with elevated privileges (pkexec / sudo)."
                .into(),
        );
    }
    if !Path::new(&disk).exists() {
        return Err(format!("Target block device '{}' does not exist.", disk));
    }
    if !cfg.flake_dir.value.join("flake.nix").exists() {
        return Err(format!(
            "StrataOS flake.nix not found at '{}'. Configure Flake Directory first.",
            cfg.flake_dir.value.display()
        ));
    }

    let username = clean_manifest
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("user")
        .to_string();
    let passwd_hash = resolve_password_hash(raw_preseed)?;
    let ssh_keys_count = clean_manifest
        .get_path(&["security", "ssh", "authorizedKeys"])
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    if passwd_hash == "!" && ssh_keys_count == 0 {
        return Err(
            "Account lockout prevention: provide a user password or SSH authorizedKeys.".into(),
        );
    }

    let run_nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut luks_guard = LuksKeyGuard {
        path: env::temp_dir().join(format!(
            "strata-luks-{}-{}.key",
            std::process::id(),
            run_nonce
        )),
        len: 0,
    };
    let encryption = clean_manifest
        .get_path(&["storage", "encryption"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut disko_manifest = clean_manifest.clone();
    if encryption {
        let luks_pw = raw_preseed
            .get("luksPassword")
            .or_else(|| raw_preseed.get("password"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if luks_pw.is_empty() {
            return Err(
                "LUKS2 encryption is enabled, but no password or luksPassword was provided.".into(),
            );
        }
        luks_guard.len = luks_pw.len();
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&luks_guard.path)
            .and_then(|mut f| {
                f.write_all(luks_pw.as_bytes())?;
                f.set_permissions(fs::Permissions::from_mode(0o600))?;
                f.sync_all()
            })
            .map_err(|e| format!("failed to stage temporary LUKS keyfile: {}", e))?;
        disko_manifest.set_path(
            &["storage", "luksKeyFile"],
            JsonValue::String(luks_guard.path.display().to_string()),
        );
    }

    let stage_flake_guard = TempDirGuard {
        path: env::temp_dir().join(format!(
            "strata-install-flake-{}-{}",
            std::process::id(),
            run_nonce
        )),
    };
    stage_clean_flake_copy(&cfg.flake_dir.value, &stage_flake_guard.path, &disko_manifest)?;

    let staged_mf_raw =
        fs::read_to_string(stage_flake_guard.path.join("manifest.json")).unwrap_or_default();
    let staged_disk_ok = JsonValue::parse(&staged_mf_raw)
        .ok()
        .and_then(|d| {
            d.get_path(&["storage", "disk"])
                .and_then(|v| v.as_str())
                .map(|s| s == disk)
        })
        .unwrap_or(false);
    if !staged_disk_ok {
        return Err(format!(
            "internal safety check failed: staged manifest disk does not match '{}'",
            disk
        ));
    }

    let stage_flake_uri = format!("path:{}#strata", stage_flake_guard.path.display());
    let mem_before = read_memory_telemetry();
    let res_profile = compute_nix_resource_profile(&mem_before, detect_cpu_count());
    append_install_log(&format!(
        "=== Memory: {} | Nix profile: {} ===",
        mem_before.format_compact(),
        res_profile.summary
    ));
    ensure_live_zram_swap(on_progress);

    on_progress(ProgressEvent {
        percent: 15,
        phase: "Phase 2/5: Disko".into(),
        detail: format!("Partitioning & formatting {} (GPT + Btrfs)", disk),
        log_line: Some(format!(
            ":: Phase 2/5: Starting Disko on {} ({})",
            disk, res_profile.summary
        )),
    });
    append_install_log(&format!("=== Starting Disko on {} ({}) ===", disk, stage_flake_uri));

    let mut disko_cmd = Command::new("disko");
    disko_cmd.args([
        "--mode",
        "destroy,format,mount",
        "--yes-wipe-all-disks",
        "--flake",
        &stage_flake_uri,
    ]);
    let existing_nix_cfg = env::var("NIX_CONFIG").unwrap_or_default();
    let disko_nix_cfg = format!(
        "{}\nmax-jobs = {}\ncores = {}\nmax-substitution-jobs = {}\nhttp-connections = {}\ndownload-buffer-size = {}",
        existing_nix_cfg.trim_end(),
        res_profile.max_jobs,
        res_profile.cores,
        res_profile.max_substitution_jobs,
        res_profile.http_connections,
        res_profile.download_buffer_bytes
    );
    disko_cmd.env("NIX_CONFIG", disko_nix_cfg.trim());
    if let Err((_, recent)) =
        run_logged_command_with_progress(&mut disko_cmd, "Phase 2/5: Disko Partitioning", 20, 40, on_progress)
    {
        on_progress(ProgressEvent {
            percent: 24,
            phase: "Phase 2/5: Disko Fallback".into(),
            detail: "Building self-contained diskoScript via Nix".into(),
            log_line: Some(":: Building config.system.build.diskoScript via Nix...".into()),
        });
        let disko_attr = format!(
            "path:{}#nixosConfigurations.strata.config.system.build.diskoScript",
            stage_flake_guard.path.display()
        );
        let mut build_cmd = Command::new("nix");
        build_cmd.args([
            "--extra-experimental-features",
            "nix-command flakes",
            "build",
            "--no-link",
            "--print-out-paths",
        ]);
        apply_nix_resource_args(&mut build_cmd, &res_profile, None);
        build_cmd.arg(&disko_attr);
        let build_out = build_cmd
            .output()
            .map_err(|e| format!("failed to build diskoScript: {}", e))?;
        if !build_out.status.success() {
            return Err(format_install_diagnosis("Disko partitioning", &recent, target_root));
        }
        let script_path = String::from_utf8_lossy(&build_out.stdout).trim().to_string();
        let mut script_cmd = Command::new(&script_path);
        if let Err((_, s_recent)) = run_logged_command_with_progress(
            &mut script_cmd,
            "Phase 2/5: Disko Script",
            25,
            40,
            on_progress,
        ) {
            return Err(format_install_diagnosis("Disko script", &s_recent, target_root));
        }
    }

    // Immediately wipe and unlink the temporary LUKS2 keyfile now that Disko has finished.
    drop(luks_guard);

    on_progress(ProgressEvent {
        percent: 45,
        phase: "Phase 3/5: Secrets".into(),
        detail: "Writing 0600 yescrypt secret and 32-hex machine-id".into(),
        log_line: Some(":: Phase 3/5: Provisioning persistent secrets & machine-id".into()),
    });

    let secrets_dir = target_root.join("persist/secrets");
    let pw_file = secrets_dir.join(format!("{}.passwd", username));
    write_secret_file_direct(&pw_file, format!("{}\n", passwd_hash).as_bytes())
        .map_err(|e| format!("failed to write {}: {}", pw_file.display(), e))?;
    let _ = chown(&secrets_dir, Some(0), Some(0));
    let _ = chown(&pw_file, Some(0), Some(0));

    let machine_id = ensure_target_machine_id(target_root)?;

    on_progress(ProgressEvent {
        percent: 55,
        phase: "Phase 4/5: Target Flake".into(),
        detail: format!("Staging clean flake & hardware-configuration.nix (mid={})", &machine_id[..8]),
        log_line: Some(":: Phase 4/5: Writing target flake, hardware config & Schema v2 manifest".into()),
    });

    let target_etc = target_root.join("persist/etc/nixos");
    stage_clean_flake_copy(&cfg.flake_dir.value, &target_etc, &clean_manifest)?;

    if let Ok(hw_out) = Command::new("nixos-generate-config")
        .args(["--no-filesystems", "--show-hardware-config", "--root"])
        .arg(target_root)
        .output()
    {
        if hw_out.status.success() {
            let hw_file = target_etc.join("hardware-configuration.nix");
            let _ = fs::write(&hw_file, &hw_out.stdout);
            let _ = fs::set_permissions(&hw_file, fs::Permissions::from_mode(0o644));
            let _ = chown(&hw_file, Some(0), Some(0));
        }
    }

    // Redirect Nix build scratch & cache off RAM-backed `/mnt` tmpfs onto the Btrfs `/mnt/nix` disk partition.
    let disk_build_dir = prepare_disk_backed_build_dir(target_root);

    on_progress(ProgressEvent {
        percent: 60,
        phase: "Phase 5/5: nixos-install".into(),
        detail: format!(
            "Installing StrataOS closure ({})",
            res_profile.summary
        ),
        log_line: Some(format!(
            ":: Phase 5/5: Running nixos-install ({}, build-dir={})...",
            res_profile.summary,
            disk_build_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "default".into())
        )),
    });

    let flake_uri = format!("path:{}#strata", target_etc.display());
    let mut installed = false;
    let mut last_err_lines: Vec<String> = Vec::new();
    for attempt in 1..=3 {
        let _ = ensure_target_machine_id(target_root);
        let mut cmd = Command::new("nixos-install");
        cmd.args(["--no-root-passwd", "--no-channel-copy", "--root"])
            .arg(target_root)
            .args(["--flake", &flake_uri]);
        apply_nix_resource_args(&mut cmd, &res_profile, disk_build_dir.as_deref());
        match run_logged_command_with_progress(
            &mut cmd,
            &format!("Phase 5/5: nixos-install (attempt {}/3)", attempt),
            60,
            98,
            on_progress,
        ) {
            Ok(()) => {
                installed = true;
                break;
            }
            Err((_, recent)) => {
                last_err_lines = recent;
                if attempt < 3 && is_transient_network_failure(&last_err_lines) {
                    on_progress(ProgressEvent {
                        percent: 60,
                        phase: "Phase 5/5: Retry".into(),
                        detail: format!("Transient network failure on attempt {}/3; retrying...", attempt),
                        log_line: Some(format!("warning: transient network error on attempt {}; retrying", attempt)),
                    });
                    continue;
                }
                break;
            }
        }
    }

    if let Some(ref bdir) = disk_build_dir {
        cleanup_disk_build_dir(bdir);
    }

    if !installed {
        return Err(format_install_diagnosis(
            "nixos-install system closure & bootloader",
            &last_err_lines,
            target_root,
        ));
    }

    let target_log_dir = target_root.join("persist/var/log");
    let _ = fs::create_dir_all(&target_log_dir);
    if fs::symlink_metadata(INSTALL_LOG_PATH)
        .map(|m| m.file_type().is_file())
        .unwrap_or(false)
    {
        let _ = fs::copy(INSTALL_LOG_PATH, target_log_dir.join("strata-install.log"));
    }

    on_progress(ProgressEvent {
        percent: 100,
        phase: "Installation Complete".into(),
        detail: format!("StrataOS installed onto {} ({})", disk, target_root.display()),
        log_line: Some("✓ StrataOS 2.0 installation verified and ready for reboot.".into()),
    });

    Ok(format!(
        "StrataOS 2.0 installed successfully onto {} (mounted at {}). Remove installation media and reboot.",
        disk,
        target_root.display()
    ))
}

pub fn execute_repair_pipeline(
    cfg: &AppConfig,
    target_root: &Path,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    ensure_installer_runtime_env();

    if cfg.dry_run.value {
        return Ok(format!(
            "[Simulation Mode] Would repair machine-id and re-run nixos-install on {}",
            target_root.display()
        ));
    }
    if !is_root() {
        return Err("Repair mode requires root privileges.".into());
    }
    let target_etc = target_root.join("persist/etc/nixos");
    if !target_etc.join("flake.nix").exists() {
        return Err(format!(
            "No staged StrataOS flake found at {} (cannot repair unmounted target).",
            target_etc.display()
        ));
    }

    ensure_live_zram_swap(on_progress);
    let mem = read_memory_telemetry();
    let res_profile = compute_nix_resource_profile(&mem, detect_cpu_count());
    let disk_build_dir = prepare_disk_backed_build_dir(target_root);

    let git_dir = target_etc.join(".git");
    if git_dir.exists() {
        let _ = fs::remove_dir_all(&git_dir);
    }
    let _ = Command::new("chown")
        .args(["-R", "0:0"])
        .arg(&target_etc)
        .status();

    let mid = ensure_target_machine_id(target_root)?;
    on_progress(ProgressEvent {
        percent: 25,
        phase: "Repair: Machine-ID".into(),
        detail: format!("Verified machine-id ({})", &mid[..8]),
        log_line: Some(format!(":: Verified persistent & root machine-id {}", mid)),
    });

    let flake_uri = format!("path:{}#strata", target_etc.display());
    let mut cmd = Command::new("nixos-install");
    cmd.args(["--no-root-passwd", "--no-channel-copy", "--root"])
        .arg(target_root)
        .args(["--flake", &flake_uri]);
    apply_nix_resource_args(&mut cmd, &res_profile, disk_build_dir.as_deref());
    let res = run_logged_command_with_progress(&mut cmd, "Repair: nixos-install", 30, 100, on_progress)
        .map(|_| format!("StrataOS repair and bootloader recovery succeeded on {}", target_root.display()))
        .map_err(|(_, recent)| format_install_diagnosis("repair nixos-install", &recent, target_root));
    if let Some(ref bdir) = disk_build_dir {
        cleanup_disk_build_dir(bdir);
    }
    res
}

/// Configures a temporary compressed zram swap device on LiveCDs that boot with
/// zero swap, preventing kernel OOM livelocks / hard freezes during `nixos-install`.
pub fn ensure_live_zram_swap(on_progress: &mut dyn FnMut(ProgressEvent)) {
    if !is_root() {
        return;
    }
    let mem = read_memory_telemetry();
    if mem.swap_total_mib > 0 || mem.total_mib == 0 {
        return;
    }

    let _ = Command::new("modprobe")
        .arg("zram")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let zram_idx: Option<String> = if Path::new("/sys/block/zram0/disksize").exists() {
        let cur = fs::read_to_string("/sys/block/zram0/disksize").unwrap_or_default();
        if cur.trim() == "0" {
            Some("0".to_string())
        } else {
            fs::read_to_string("/sys/class/zram-control/hot_add")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        }
    } else {
        fs::read_to_string("/sys/class/zram-control/hot_add")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    };

    let Some(idx) = zram_idx else {
        return;
    };

    let sys_dir = PathBuf::from(format!("/sys/block/zram{}", idx));
    let dev_path = format!("/dev/zram{}", idx);
    if !sys_dir.exists() || !Path::new(&dev_path).exists() {
        return;
    }

    // 50% of physical RAM, clamped between 1 GiB and 4 GiB
    let target_bytes: u64 = ((mem.total_mib / 2) * 1024 * 1024)
        .clamp(1024 * 1024 * 1024, 4 * 1024 * 1024 * 1024);

    if fs::write(sys_dir.join("comp_algorithm"), b"zstd\n").is_err() {
        let _ = fs::write(sys_dir.join("comp_algorithm"), b"lz4\n");
    }
    if fs::write(sys_dir.join("disksize"), format!("{}\n", target_bytes)).is_err() {
        return;
    }

    let mk = Command::new("mkswap")
        .arg(&dev_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !mk {
        let _ = fs::write(sys_dir.join("reset"), b"1\n");
        return;
    }

    let on = Command::new("swapon")
        .args(["-p", "100", &dev_path])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if on {
        let gib = (target_bytes as f64) / (1024.0 * 1024.0 * 1024.0);
        let msg = format!(
            ":: Activated {:.1} GiB temporary zram swap ({}) to prevent LiveCD OOM freezes",
            gib, dev_path
        );
        append_install_log(&msg);
        on_progress(ProgressEvent {
            percent: 12,
            phase: "Memory Guard".into(),
            detail: format!("Enabled {:.1} GiB temporary zram swap", gib),
            log_line: Some(msg),
        });
    }
}

/// Prepares a build scratch & cache directory on the disk-backed target `/mnt/nix`
/// filesystem so Nix never writes build artifacts into StrataOS's RAM-backed `/mnt` tmpfs.
pub fn prepare_disk_backed_build_dir(target_root: &Path) -> Option<PathBuf> {
    let nix_dir = target_root.join("nix");
    if !nix_dir.exists() {
        return None;
    }
    let build_dir = nix_dir.join("var/nix/builds");
    let cache_dir = build_dir.join("cache");
    if fs::create_dir_all(&cache_dir).is_ok() {
        let _ = fs::set_permissions(&build_dir, fs::Permissions::from_mode(0o755));
        Some(build_dir)
    } else {
        None
    }
}

fn cleanup_disk_build_dir(build_dir: &Path) {
    if let Ok(entries) = fs::read_dir(build_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            let is_real_dir = fs::symlink_metadata(&p)
                .map(|m| m.file_type().is_dir())
                .unwrap_or(false);
            if is_real_dir {
                let _ = fs::remove_dir_all(&p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }
}

/// Applies RAM-safe Nix parallelism, substitution, and disk-backed scratch flags.
pub fn apply_nix_resource_args(
    cmd: &mut Command,
    profile: &NixResourceProfile,
    disk_build_dir: Option<&Path>,
) {
    cmd.args([
        "--max-jobs",
        &profile.max_jobs.to_string(),
        "--cores",
        &profile.cores.to_string(),
        "--option",
        "max-substitution-jobs",
        &profile.max_substitution_jobs.to_string(),
        "--option",
        "http-connections",
        &profile.http_connections.to_string(),
        "--option",
        "download-buffer-size",
        &profile.download_buffer_bytes.to_string(),
    ]);
    if let Some(bdir) = disk_build_dir {
        let cache_dir = bdir.join("cache");
        cmd.env("TMPDIR", bdir);
        cmd.env("XDG_CACHE_HOME", &cache_dir);
        cmd.args(["--option", "build-dir", &bdir.display().to_string()]);
    }
}

pub const IPC_PROGRESS_PREFIX: &str = "@@STRATA_PROGRESS@@";
pub const IPC_OK_PREFIX: &str = "@@STRATA_RESULT_OK@@";
pub const IPC_ERR_PREFIX: &str = "@@STRATA_RESULT_ERR@@";

fn run_elevated_helper_ipc(
    op: &str,
    args: &[&str],
    stdin_payload: Option<&[u8]>,
    default_phase: &str,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    let mut cmd = priv_helper_command(true, op, args)?;
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_payload.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "failed to elevate strata-priv-helper for '{}' (ensure sudo or pkexec is available): {}",
            op, e
        )
    })?;

    let mut write_err: Option<io::Error> = None;
    if let Some(payload) = stdin_payload {
        if let Some(mut sin) = child.stdin.take() {
            if let Err(e) = sin.write_all(payload) {
                if e.kind() != io::ErrorKind::BrokenPipe {
                    write_err = Some(e);
                }
            }
            let _ = sin.flush();
            drop(sin);
        }
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = std::sync::mpsc::channel::<String>();

    if let Some(out) = stdout {
        let tx_out = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tx_out.send(line);
            }
        });
    }
    if let Some(err) = stderr {
        let tx_err = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                let _ = tx_err.send(line);
            }
        });
    }
    drop(tx);

    let mut ok_result: Option<String> = None;
    let mut err_result: Option<String> = None;
    let mut recent: Vec<String> = Vec::new();
    let mut last_pct: usize = 5;
    let mut last_phase = default_phase.to_string();

    for line in rx {
        if let Some(rest) = line.strip_prefix(IPC_PROGRESS_PREFIX) {
            let mut parts = rest.splitn(4, '|');
            let pct = parts
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(last_pct);
            let phase = parts.next().unwrap_or(&last_phase).to_string();
            let detail = parts.next().unwrap_or("").to_string();
            let log_line = parts
                .next()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            last_pct = pct;
            last_phase = phase.clone();
            on_progress(ProgressEvent {
                percent: pct,
                phase,
                detail,
                log_line,
            });
        } else if let Some(msg) = line.strip_prefix(IPC_OK_PREFIX) {
            ok_result = Some(msg.replace("\\n", "\n"));
        } else if let Some(msg) = line.strip_prefix(IPC_ERR_PREFIX) {
            err_result = Some(msg.replace("\\n", "\n"));
        } else {
            if recent.len() >= 30 {
                recent.remove(0);
            }
            recent.push(line.clone());
            on_progress(ProgressEvent {
                percent: last_pct,
                phase: last_phase.clone(),
                detail: line.chars().take(120).collect(),
                log_line: Some(line),
            });
        }
    }

    let status = child
        .wait()
        .map_err(|e| format!("failed waiting for privileged installer helper: {}", e))?;

    if let Some(err) = err_result {
        return Err(err);
    }
    if status.success() {
        if let Some(e) = write_err {
            return Err(format!("failed to write install plan to privileged helper: {}", e));
        }
        return Ok(ok_result.unwrap_or_else(|| "Operation completed successfully.".into()));
    }
    let tail = if recent.is_empty() {
        if let Some(e) = write_err {
            format!("Privileged installer helper exited with status {} ({})", status, e)
        } else {
            format!("Privileged installer helper exited with status {}", status)
        }
    } else {
        recent.join("\n")
    };
    Err(tail)
}

/// Runs the installation pipeline directly when already root (or dry-run), or
/// automatically elevates ONLY the standalone zero-GUI `strata-priv-helper` backend
/// via passwordless `sudo -n` / `pkexec` while streaming the plan over stdin pipe.
pub fn execute_install_with_elevation(
    cfg: &AppConfig,
    raw_preseed: &JsonValue,
    target_root: &Path,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    if cfg.dry_run.value || is_root() {
        return execute_install_pipeline(cfg, raw_preseed, target_root, on_progress);
    }

    let payload = format!("{}\n", raw_preseed.to_string_pretty());

    on_progress(ProgressEvent {
        percent: 3,
        phase: "Privilege Elevation".into(),
        detail: "Launching zero-GUI privileged StrataOS installer helper...".into(),
        log_line: Some(":: Elevating zero-GUI strata-priv-helper (GUI remains unprivileged)".into()),
    });

    let target_str = target_root.display().to_string();
    let resolved_flake =
        fs::canonicalize(&cfg.flake_dir.value).unwrap_or_else(|_| cfg.flake_dir.value.clone());
    let flake_str = resolved_flake.display().to_string();
    run_elevated_helper_ipc(
        "exec-install",
        &["--target-root", &target_str, "--flake-dir", &flake_str],
        Some(payload.as_bytes()),
        "Installing StrataOS",
        on_progress,
    )
}

/// Runs the target repair pipeline directly when root (or dry-run), or elevates
/// the standalone zero-GUI `strata-priv-helper` backend automatically.
pub fn execute_repair_with_elevation(
    cfg: &AppConfig,
    target_root: &Path,
    on_progress: &mut dyn FnMut(ProgressEvent),
) -> Result<String, String> {
    if cfg.dry_run.value || is_root() {
        return execute_repair_pipeline(cfg, target_root, on_progress);
    }

    on_progress(ProgressEvent {
        percent: 5,
        phase: "Privilege Elevation".into(),
        detail: "Launching zero-GUI privileged StrataOS repair helper...".into(),
        log_line: Some(":: Elevating zero-GUI strata-priv-helper for repair".into()),
    });

    let target_str = target_root.display().to_string();
    let resolved_flake =
        fs::canonicalize(&cfg.flake_dir.value).unwrap_or_else(|_| cfg.flake_dir.value.clone());
    let flake_str = resolved_flake.display().to_string();
    run_elevated_helper_ipc(
        "exec-repair",
        &["--target-root", &target_str, "--flake-dir", &flake_str],
        None,
        "Repairing StrataOS",
        on_progress,
    )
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
        assert!(!is_whole_disk_resolved("/dev/disk/by-id/ata-Samsung_SSD", Some("/dev/sda1")));
        assert!(is_whole_disk_resolved("/dev/disk/by-id/ata-Samsung_SSD", Some("/dev/sda")));

        let mounts = "/dev/sda2 / btrfs rw 0 0\n/dev/sdb1 /iso iso9660 ro 0 0\n/dev/nvme0n1p2 /nix/store btrfs ro 0 0\n/dev/vdb1 /persist btrfs rw 0 0\n/dev/vdc1 /boot vfat rw 0 0\n";
        assert!(is_live_or_backing_disk("/dev/sda", mounts));
        assert!(!is_live_or_backing_disk("/dev/sdaa", mounts));
        assert!(is_live_or_backing_disk("/dev/sdb", mounts));
        assert!(is_live_or_backing_disk("/dev/nvme0n1", mounts));
        assert!(!is_live_or_backing_disk("/dev/nvme0n10", mounts));
        assert!(is_live_or_backing_disk("/dev/vdb", mounts));
        assert!(is_live_or_backing_disk("/dev/vdc", mounts));
        assert!(!is_live_or_backing_disk("/dev/vda", mounts));

        // Symlinked disk alias resolving to a protected mount device must be blocked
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
    fn test_preseed_encryption_import_password_override_and_target_root() {
        let dir = env::temp_dir().join(format!("strata-preseed-luks-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let cfg = AppConfig::resolve_with_env(&ConfigOverrides::default(), &BTreeMap::new()).unwrap();
        let mut wiz = InstallerWizardState::new_detected(&cfg);
        wiz.disk = "/dev/vda".into();
        wiz.encryption = true;
        wiz.use_login_pw_for_luks = true;
        wiz.password = "login-pass-1".into();
        wiz.password_confirm = "login-pass-1".into();

        let exported = dir.join("exported.json");
        wiz.export_preseed_file(&exported).unwrap();

        let (mut imported, _) = InstallerWizardState::from_preseed_file(&exported).unwrap();
        assert!(imported.encryption);
        assert!(!imported.password_hash.is_empty());
        assert!(!imported.use_login_pw_for_luks);
        assert!(imported.validate("", false).is_err(), "empty LUKS passphrase must fail");

        // Providing a dedicated LUKS passphrase makes imported state valid
        imported.luks_password = "luks-only-pass".into();
        imported.luks_password_confirm = "luks-only-pass".into();
        assert!(imported.validate("", false).is_ok());

        // Overriding password when cached password_hash is present must re-hash and check confirm
        let old_hash = imported.password_hash.clone();
        imported.password = "new-login-pass".into();
        imported.password_confirm = "mismatch".into();
        assert!(imported.validate("", false).is_err());
        imported.password_confirm = "new-login-pass".into();
        assert!(imported.validate("", false).is_ok());
        let doc = imported.to_preseed_doc().unwrap();
        assert_ne!(doc.get("passwordHash").and_then(|v| v.as_str()).unwrap(), old_hash);

        // Locked "!" hash with empty password must be rejected
        imported.password.clear();
        imported.password_confirm.clear();
        imported.password_hash = "!".into();
        assert!(imported.validate("", false).is_err());

        // Non-/mnt target_root fails live validation but succeeds dry-run staging validation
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
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(fs::metadata(&out).unwrap().permissions().mode() & 0o777, 0o600);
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
        let cfg = AppConfig::resolve_with_env(&ConfigOverrides::default(), &BTreeMap::new()).unwrap();
        let clean = stage_dry_run_install(&cfg, &raw_doc, &stage_root).unwrap();

        assert_eq!(clean.get("schemaVersion").and_then(|v| v.as_i64()), Some(2));
        assert!(clean.get("password").is_none());
        assert_eq!(
            clean.get_path(&["features", "gaming"]).and_then(|v| v.as_bool()),
            Some(true)
        );

        let pw_file = stage_root.join("persist/secrets/bob.passwd");
        let mf_file = stage_root.join("persist/etc/nixos/manifest.json");
        let mid_p = stage_root.join("persist/etc/machine-id");
        let mid_r = stage_root.join("etc/machine-id");
        assert!(pw_file.exists());
        assert!(mf_file.exists());
        assert!(is_valid_machine_id_content(&fs::read_to_string(&mid_p).unwrap()));
        assert!(is_valid_machine_id_content(&fs::read_to_string(&mid_r).unwrap()));
        assert_eq!(fs::metadata(&pw_file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&mf_file).unwrap().permissions().mode() & 0o777, 0o644);
        assert!(!fs::read_to_string(&mf_file).unwrap().contains("secret-plain-password"));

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
        assert_eq!(p4.max_substitution_jobs, 3);
        assert!(p4.low_memory_mode);

        let sample_16g = "MemTotal: 16777216 kB\nMemAvailable: 12582912 kB\nSwapTotal: 4194304 kB\nSwapFree: 4194304 kB\n";
        let m16 = parse_meminfo(sample_16g);
        assert_eq!(m16.total_gib_rounded(), 16);
        let p16 = compute_nix_resource_profile(&m16, 12);
        assert_eq!(p16.max_jobs, 1);
        assert_eq!(p16.cores, 4);
        assert!(!p16.low_memory_mode);

        let live = "none / tmpfs rw 0 0\n/dev/sr0 /iso iso9660 ro 0 0\n";
        assert!(is_live_cd_mounts(live));
        let installed = "/dev/nvme0n1p2 / btrfs rw 0 0\n/dev/nvme0n1p1 /boot vfat rw 0 0\n";
        assert!(!is_live_cd_mounts(installed));
    }
}
