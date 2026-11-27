//! Block Storage Discovery, Partition Validation & Live-Media Erasure Guards.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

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
}
