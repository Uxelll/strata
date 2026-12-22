//! Block Storage Discovery, Partition Validation & Live-Media Erasure Guards.

use crate::json::JsonValue;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskIdentity {
    pub path: String,
    pub rdev: u64,
    pub major: u32,
    pub minor: u32,
    pub diskseq: u64,
    pub serial: Option<String>,
    pub wwid: Option<String>,
    pub model: Option<String>,
    pub size_bytes: u64,
}

fn read_optional_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn disk_major_minor(rdev: u64) -> (u32, u32) {
    let major = (((rdev >> 8) & 0xfff) | ((rdev >> 32) & !0xfff)) as u32;
    let minor = ((rdev & 0xff) | ((rdev >> 12) & !0xff)) as u32;
    (major, minor)
}

fn read_diskseq(dev_path: &Path, kname: &str) -> Result<u64, String> {
    let sysfs = Path::new("/sys/block").join(kname).join("diskseq");
    if let Ok(raw) = fs::read_to_string(&sysfs) {
        if let Ok(seq) = raw.trim().parse::<u64>() {
            return Ok(seq);
        }
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .open(dev_path)
        .map_err(|e| {
            format!(
                "failed to open {} for BLKGETDISKSEQ: {}",
                dev_path.display(),
                e
            )
        })?;
    #[allow(unsafe_code)]
    unsafe {
        let ctl = rustix::ioctl::Getter::<0x8008_1280u32, u64>::new();
        rustix::ioctl::ioctl(&file, ctl).map_err(|e| {
            format!(
                "failed to read disk sequence number for {}: {}",
                dev_path.display(),
                e
            )
        })
    }
}

fn parse_disk_identity_fields(
    path: String,
    rdev: u64,
    diskseq: u64,
    serial: Option<String>,
    wwid: Option<String>,
    model: Option<String>,
    size_bytes: u64,
) -> DiskIdentity {
    let (major, minor) = disk_major_minor(rdev);
    DiskIdentity {
        path,
        rdev,
        major,
        minor,
        diskseq,
        serial,
        wwid,
        model,
        size_bytes,
    }
}

pub fn capture_disk_identity(disk: &str) -> Result<DiskIdentity, String> {
    if !is_whole_disk_target(disk) {
        return Err(format!(
            "Target disk '{}' must be a whole-disk block device.",
            disk
        ));
    }
    let canon = fs::canonicalize(disk)
        .map_err(|e| format!("cannot resolve target disk '{}': {}", disk, e))?;
    let canon_str = canon.display().to_string();
    if !is_whole_disk_path(&canon_str) {
        return Err(format!(
            "Target disk '{}' does not resolve to a whole-disk block device.",
            disk
        ));
    }
    let meta = fs::metadata(&canon)
        .map_err(|e| format!("cannot stat target disk '{}': {}", canon_str, e))?;
    let rdev = {
        use std::os::unix::fs::MetadataExt;
        meta.rdev()
    };
    let kname = canonical_block_name(&canon, &canon_str)?;
    let sys_dir = Path::new("/sys/block").join(&kname);
    let diskseq = read_diskseq(&canon, &kname)?;
    let serial = read_optional_trimmed(&sys_dir.join("serial"))
        .or_else(|| read_optional_trimmed(&sys_dir.join("device/serial")));
    let wwid = read_optional_trimmed(&sys_dir.join("device/wwid"))
        .or_else(|| read_optional_trimmed(&sys_dir.join("wwid")));
    let model = read_optional_trimmed(&sys_dir.join("device/model"));
    let size_bytes = fs::read_to_string(sys_dir.join("size"))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|sectors| sectors.saturating_mul(512))
        .unwrap_or(0);
    if size_bytes == 0 {
        return Err(format!(
            "Cannot determine disk size for target '{}'.",
            canon_str
        ));
    }
    Ok(parse_disk_identity_fields(
        canon_str, rdev, diskseq, serial, wwid, model, size_bytes,
    ))
}

fn canonical_block_name(canon: &Path, canon_str: &str) -> Result<String, String> {
    let Some(name) = canon_str.strip_prefix("/dev/") else {
        return Err(format!("Target '{}' is not under /dev.", canon_str));
    };
    if name.is_empty() || name.contains('/') {
        return Err(format!(
            "Target '{}' does not resolve to a direct block device.",
            canon.display()
        ));
    }
    Ok(name.to_string())
}

impl DiskIdentity {
    pub fn from_json(doc: &JsonValue) -> Result<Self, String> {
        let entries = doc
            .as_object()
            .ok_or_else(|| "diskIdentity must be a JSON object".to_string())?;
        let allowed = [
            "path",
            "rdev",
            "major",
            "minor",
            "diskseq",
            "serial",
            "wwid",
            "model",
            "sizeBytes",
        ];
        for (k, _) in entries {
            if !allowed.contains(&k.as_str()) {
                return Err(format!("unknown diskIdentity field '{}'", k));
            }
        }
        let string_field = |key: &str| -> Result<String, String> {
            doc.get(key)
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .ok_or_else(|| format!("diskIdentity.{} must be a non-empty string", key))
        };
        let u64_field = |key: &str| -> Result<u64, String> {
            doc.get(key)
                .and_then(JsonValue::as_i64)
                .filter(|n| *n >= 0)
                .map(|n| n as u64)
                .ok_or_else(|| format!("diskIdentity.{} must be a non-negative integer", key))
        };
        let opt_field = |key: &str| -> Result<Option<String>, String> {
            match doc.get(key) {
                None | Some(JsonValue::Null) => Ok(None),
                Some(v) => v
                    .as_str()
                    .map(|s| Some(s.to_string()))
                    .ok_or_else(|| format!("diskIdentity.{} must be a string or null", key)),
            }
        };
        let path = string_field("path")?;
        if !is_whole_disk_path(&path) {
            return Err("diskIdentity.path must be a whole-disk path under /dev".into());
        }
        let rdev = u64_field("rdev")?;
        let major = u64_field("major")? as u32;
        let minor = u64_field("minor")? as u32;
        let (expected_major, expected_minor) = disk_major_minor(rdev);
        if (major, minor) != (expected_major, expected_minor) {
            return Err("diskIdentity major/minor do not match rdev".into());
        }
        let size_bytes = u64_field("sizeBytes")?;
        if size_bytes == 0 {
            return Err("diskIdentity.sizeBytes must be greater than zero".into());
        }
        Ok(Self {
            path, rdev, major, minor, diskseq: u64_field("diskseq")?,
            serial: opt_field("serial")?, wwid: opt_field("wwid")?,
            model: opt_field("model")?, size_bytes,
        })
    }

    pub fn to_json(&self) -> JsonValue {
        let opt = |v: &Option<String>| {
            v.as_ref()
                .map(|s| JsonValue::String(s.clone()))
                .unwrap_or(JsonValue::Null)
        };
        JsonValue::Object(vec![
            ("path".into(), JsonValue::String(self.path.clone())),
            ("rdev".into(), JsonValue::Number(self.rdev as f64)),
            ("major".into(), JsonValue::Number(self.major as f64)),
            ("minor".into(), JsonValue::Number(self.minor as f64)),
            ("diskseq".into(), JsonValue::Number(self.diskseq as f64)),
            ("serial".into(), opt(&self.serial)),
            ("wwid".into(), opt(&self.wwid)),
            ("model".into(), opt(&self.model)),
            (
                "sizeBytes".into(),
                JsonValue::Number(self.size_bytes as f64),
            ),
        ])
    }

    pub fn mismatch_description(&self, current: &Self) -> Option<String> {
        if self.path != current.path {
            return Some(format!("path {} -> {}", self.path, current.path));
        }
        if self.rdev != current.rdev {
            return Some(format!("device number {} -> {}", self.rdev, current.rdev));
        }
        if (self.major, self.minor) != (current.major, current.minor) {
            return Some(format!(
                "major:minor {}:{} -> {}:{}",
                self.major, self.minor, current.major, current.minor
            ));
        }
        if self.diskseq != current.diskseq {
            return Some(format!("diskseq {} -> {}", self.diskseq, current.diskseq));
        }
        if self.serial != current.serial {
            return Some(format!("serial {:?} -> {:?}", self.serial, current.serial));
        }
        if self.wwid != current.wwid {
            return Some(format!("wwid {:?} -> {:?}", self.wwid, current.wwid));
        }
        if self.model != current.model {
            return Some(format!("model {:?} -> {:?}", self.model, current.model));
        }
        if self.size_bytes != current.size_bytes {
            return Some(format!(
                "size {} -> {} bytes",
                self.size_bytes, current.size_bytes
            ));
        }
        None
    }
}

pub fn verify_unchanged_disk(
    confirmed: &DiskIdentity,
    disk: &str,
    mounts_content: &str,
) -> Result<(), String> {
    if !is_whole_disk_target(disk) {
        return Err("Target disk is no longer a whole-disk block device. Disk unchanged.".into());
    }
    if is_live_or_backing_disk(disk, mounts_content) {
        return Err(format!(
            "Safety guard triggered: '{}' now backs the running system or live media. Disk unchanged.",
            disk
        ));
    }
    let current = capture_disk_identity(disk)
        .map_err(|e| format!("Target disk identity check failed: {}. Disk unchanged.", e))?;
    if let Some(diff) = confirmed.mismatch_description(&current) {
        return Err(format!(
            "Target disk identity changed since confirmation ({}). Disk unchanged; rescan and confirm installation again.",
            diff
        ));
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct DiskCandidate {
    pub identity: Option<DiskIdentity>,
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
        && name
            .bytes()
            .last()
            .map(|b| b.is_ascii_digit())
            .unwrap_or(false)
    {
        return false;
    }
    true
}

/// Parses a Linux sysfs `uevent` file for `DEVTYPE=<value>`.
pub fn parse_sysfs_devtype(uevent_content: &str) -> Option<&str> {
    for line in uevent_content.lines() {
        if let Some(val) = line.trim().strip_prefix("DEVTYPE=") {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

/// Checks `/sys/class/block/<kname>/uevent` when present to verify `DEVTYPE=disk`.
/// Returns `None` if the sysfs node does not exist on the host (e.g. offline/dry-run validation).
pub fn sysfs_block_is_disk(kname: &str) -> Option<bool> {
    if kname.is_empty() || kname.contains('/') || kname.contains("..") {
        return None;
    }
    let uevent_path = Path::new("/sys/class/block").join(kname).join("uevent");
    let raw = fs::read_to_string(uevent_path).ok()?;
    parse_sysfs_devtype(&raw).map(|dt| dt == "disk")
}

pub(crate) fn is_whole_disk_resolved(raw: &str, canonical: Option<&str>) -> bool {
    if !is_whole_disk_path(raw) {
        return false;
    }
    match canonical {
        Some(canon) => {
            if !is_whole_disk_path(canon) {
                return false;
            }
            if let Some(kname) = canon.strip_prefix("/dev/") {
                if let Some(is_disk) = sysfs_block_is_disk(kname) {
                    return is_disk;
                }
            }
            true
        }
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

fn collect_backing_dev_paths(dev: &str, visited: &mut HashSet<String>, out: &mut Vec<String>) {
    if !visited.insert(dev.to_string()) {
        return;
    }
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

/// Precomputes all block device paths backing protected mounts once (O(M)).
fn collect_protected_backing_devices(mounts_content: &str) -> HashSet<String> {
    const PROTECTED_MOUNTS: &[&str] = &[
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
    let mut visited = HashSet::new();
    let mut backing = Vec::new();
    for line in mounts_content.lines() {
        let mut parts = line.split_whitespace();
        let Some(dev) = parts.next() else { continue };
        let Some(mp) = parts.next() else { continue };
        if !PROTECTED_MOUNTS.contains(&mp) || !dev.starts_with("/dev/") {
            continue;
        }
        collect_backing_dev_paths(dev, &mut visited, &mut backing);
    }
    backing.into_iter().collect()
}

fn matches_protected_set(disk: &str, protected_devs: &HashSet<String>) -> bool {
    if protected_devs.is_empty() {
        return false;
    }
    let mut disk_aliases = vec![disk.to_string()];
    if let Ok(canon) = fs::canonicalize(disk) {
        let canon_str = canon.display().to_string();
        if canon_str != disk {
            disk_aliases.push(canon_str);
        }
    }
    protected_devs.iter().any(|cand| {
        disk_aliases
            .iter()
            .any(|alias| dev_belongs_to_disk(cand, alias))
    })
}

pub fn is_live_or_backing_disk(disk: &str, mounts_content: &str) -> bool {
    let protected_devs = collect_protected_backing_devices(mounts_content);
    matches_protected_set(disk, &protected_devs)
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
    let protected_devs = collect_protected_backing_devices(mounts_content);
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
        if let Ok(uevent) = fs::read_to_string(sys_dir.join("uevent")) {
            if let Some(dt) = parse_sysfs_devtype(&uevent) {
                if dt != "disk" {
                    continue;
                }
            }
        }
        let identity = capture_disk_identity(&dev_path).ok();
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
            (false, false) if !model_raw.starts_with(&vendor) => {
                format!("{} {}", vendor, model_raw)
            }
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

        let transport = detect_disk_transport(&name, &sys_dir);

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

        let is_live_media = matches_protected_set(&dev_path, &protected_devs);
        disks.push(DiskCandidate {
            identity,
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

    disks.sort_by_key(|d| (d.is_live_media || d.read_only, d.removable, d.path.clone()));
    disks
}

fn detect_disk_transport(name: &str, sys_dir: &Path) -> String {
    if name.starts_with("nvme") {
        return "NVMe".to_string();
    }
    if name.starts_with("vd") {
        return "VirtIO".to_string();
    }
    if name.starts_with("mmcblk") {
        return "MMC/SD".to_string();
    }
    if let Ok(canon) = fs::canonicalize(sys_dir) {
        let path_str = canon.to_string_lossy();
        if path_str.contains("/usb") {
            return "USB".to_string();
        }
        if path_str.contains("/nvme") {
            return "NVMe".to_string();
        }
        if path_str.contains("/virtio") {
            return "VirtIO".to_string();
        }
        if path_str.contains("/ata") {
            return "SATA".to_string();
        }
        if path_str.contains("/mmc") {
            return "MMC/SD".to_string();
        }
    }
    "SATA/SCSI".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_sysfs_devtype() {
        let disk_uevent = "MAJOR=259\nMINOR=0\nDEVNAME=nvme0n1\nDEVTYPE=disk\n";
        let part_uevent = "MAJOR=259\nMINOR=1\nDEVNAME=nvme0n1p1\nDEVTYPE=partition\n";
        assert_eq!(parse_sysfs_devtype(disk_uevent), Some("disk"));
        assert_eq!(parse_sysfs_devtype(part_uevent), Some("partition"));
        assert_eq!(parse_sysfs_devtype("MAJOR=1\n"), None);
    }

    fn identity(diskseq: u64) -> DiskIdentity {
        DiskIdentity {
            path: "/dev/vda".into(),
            rdev: 0xfe00,
            major: 254,
            minor: 0,
            diskseq,
            serial: Some("chosen".into()),
            wwid: None,
            model: Some("VirtIO Block Disk".into()),
            size_bytes: 40 * 1024 * 1024 * 1024,
        }
    }

    #[test]
    fn test_identity_rejects_same_rdev_replacement_disk() {
        let original = identity(1);
        let replacement = identity(3);
        assert_eq!(original.rdev, replacement.rdev);
        assert_eq!((original.major, original.minor), (254, 0));
        let diff = original
            .mismatch_description(&replacement)
            .expect("diskseq replacement must differ");
        assert!(diff.contains("diskseq 1 -> 3"), "got {diff}");
        let mut changed_serial = original.clone();
        changed_serial.diskseq = 1;
        changed_serial.serial = Some("other".into());
        assert!(original
            .mismatch_description(&changed_serial)
            .unwrap()
            .contains("serial"));
        assert_eq!(original.mismatch_description(&original), None);
    }

    #[test]
    fn test_identity_json_roundtrip_and_validation() {
        let original = identity(1);
        let encoded = original.to_json();
        assert_eq!(DiskIdentity::from_json(&encoded).unwrap(), original);
        let mut bad = encoded.clone();
        bad.set("diskseq", JsonValue::Number(1.5));
        assert!(DiskIdentity::from_json(&bad).is_err());
        let mut wrong_major = encoded.clone();
        wrong_major.set("major", JsonValue::Number(1.0));
        assert!(DiskIdentity::from_json(&wrong_major).is_err());
        let mut unknown = encoded;
        unknown.set("extra", JsonValue::Bool(true));
        assert!(DiskIdentity::from_json(&unknown).is_err());
    }

    #[test]
    fn property_disk_identity_mutation_matrix_and_eligibility() {
        let mut seed: u64 = 0x57a7_a051_2026_u64;
        let mut next_u64 = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };

        for i in 0..256u64 {
            let major = ((next_u64() % 250) + 1) as u32;
            let minor = (next_u64() % 240) as u32;
            let rdev = ((u64::from(major) & 0xfff) << 8) | (u64::from(minor) & 0xff);
            let diskseq = (next_u64() % 100_000) + 1;
            let size_bytes = ((next_u64() % 2048) + 1) * 1024 * 1024 * 1024;
            let id = DiskIdentity {
                path: format!("/dev/vd{}", (b'a' + (i % 26) as u8) as char),
                rdev,
                major,
                minor,
                diskseq,
                serial: Some(format!("SER-{i:04x}")),
                wwid: (i % 2 == 0).then(|| format!("wwn-{i:08x}")),
                model: Some(format!("DiskModel-{}", i % 11)),
                size_bytes,
            };

            let encoded = id.to_json();
            assert_eq!(DiskIdentity::from_json(&encoded).unwrap(), id);
            assert_eq!(id.mismatch_description(&id), None);

            let mut diff_seq = id.clone();
            diff_seq.diskseq = id.diskseq + 1;
            assert!(id.mismatch_description(&diff_seq).is_some());

            let mut diff_serial = id.clone();
            diff_serial.serial = Some(format!("OTHER-{i:04x}"));
            assert!(id.mismatch_description(&diff_serial).is_some());

            let mut diff_size = id.clone();
            diff_size.size_bytes = id.size_bytes + 4096;
            assert!(id.mismatch_description(&diff_size).is_some());

            let mut diff_rdev = id.clone();
            diff_rdev.minor = (id.minor + 1) % 240;
            diff_rdev.rdev =
                ((u64::from(diff_rdev.major) & 0xfff) << 8) | (u64::from(diff_rdev.minor) & 0xff);
            assert!(id.mismatch_description(&diff_rdev).is_some());

            let mut bad_zero_size = encoded.clone();
            bad_zero_size.set("sizeBytes", JsonValue::Number(0.0));
            assert!(DiskIdentity::from_json(&bad_zero_size).is_err());
        }

        for is_live_media in [false, true] {
            for read_only in [false, true] {
                for size_bytes in [0u64, 1, 16 * 1024 * 1024 * 1024] {
                    let candidate = DiskCandidate {
                        identity: None,
                        path: "/dev/vda".into(),
                        name: "vda".into(),
                        model: "Test".into(),
                        size_bytes,
                        size_gib: "16.0 GiB".into(),
                        transport: "VirtIO".into(),
                        removable: false,
                        read_only,
                        partitions: Vec::new(),
                        is_live_media,
                    };
                    let expected = !is_live_media && !read_only && size_bytes > 0;
                    assert_eq!(candidate.eligible(), expected);
                }
            }
        }

        for bad_path in [
            "",
            "/tmp/disk",
            "/dev/",
            "/dev/../sda",
            "/dev//sda",
            "/dev/loop0",
            "/dev/ram0",
            "/dev/zram0",
            "/dev/dm-0",
            "/dev/sda;rm",
            "/dev/nvme0n1p1",
            "/dev/vda1",
        ] {
            assert!(!is_whole_disk_path(bad_path), "unexpectedly accepted {bad_path}");
        }
        for good_path in ["/dev/vda", "/dev/sda", "/dev/nvme0n1", "/dev/mmcblk0"] {
            assert!(is_whole_disk_path(good_path), "unexpectedly rejected {good_path}");
        }
    }
}
