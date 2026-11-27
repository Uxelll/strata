//! Host Hardware, Memory Telemetry, POSIX Mount Capacity, CPU/Network/GPU Enumeration,
//! LiveCD Detection, and Nix Resource Guard Probing.
//!
//! Zero-subprocess probing: uses direct sysfs/procfs reads and architecture-portable `rustix::fs::statvfs`.

use std::env;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryTelemetry {
    pub total_mib: u64,
    pub available_mib: u64,
    pub used_mib: u64,
    pub swap_total_mib: u64,
    pub swap_used_mib: u64,
}

impl MemoryTelemetry {
    pub fn total_gib_rounded(&self) -> u64 {
        (self.total_mib + 512) / 1024
    }

    pub fn format_compact(&self) -> String {
        let used_g = (self.used_mib as f64) / 1024.0;
        let tot_g = (self.total_mib as f64) / 1024.0;
        if self.swap_total_mib > 0 {
            let sw_used_g = (self.swap_used_mib as f64) / 1024.0;
            let sw_tot_g = (self.swap_total_mib as f64) / 1024.0;
            format!(
                "RAM {:.1}/{:.1} GiB · Swap {:.1}/{:.1} GiB",
                used_g, tot_g, sw_used_g, sw_tot_g
            )
        } else {
            format!("RAM {:.1}/{:.1} GiB · No Swap", used_g, tot_g)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NixResourceProfile {
    pub max_jobs: u32,
    pub cores: u32,
    pub max_substitution_jobs: u32,
    pub http_connections: u32,
    pub download_buffer_bytes: u64,
    pub low_memory_mode: bool,
    pub summary: String,
}

pub fn parse_meminfo(meminfo: &str) -> MemoryTelemetry {
    let (mut mem_total_kb, mut mem_avail_kb, mut mem_free_kb) = (0u64, 0u64, 0u64);
    let (mut swap_total_kb, mut swap_free_kb) = (0u64, 0u64);
    for line in meminfo.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let val = parts
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        match key {
            "MemTotal:" => mem_total_kb = val,
            "MemAvailable:" => mem_avail_kb = val,
            "MemFree:" => mem_free_kb = val,
            "SwapTotal:" => swap_total_kb = val,
            "SwapFree:" => swap_free_kb = val,
            _ => {}
        }
    }
    if mem_avail_kb == 0 {
        mem_avail_kb = mem_free_kb;
    }
    let total_mib = mem_total_kb / 1024;
    let available_mib = (mem_avail_kb / 1024).min(total_mib);
    let swap_total_mib = swap_total_kb / 1024;
    let swap_free_mib = (swap_free_kb / 1024).min(swap_total_mib);
    MemoryTelemetry {
        total_mib,
        available_mib,
        used_mib: total_mib.saturating_sub(available_mib),
        swap_total_mib,
        swap_used_mib: swap_total_mib.saturating_sub(swap_free_mib),
    }
}

pub fn read_memory_telemetry() -> MemoryTelemetry {
    parse_meminfo(&fs::read_to_string("/proc/meminfo").unwrap_or_default())
}

pub fn detect_cpu_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .max(1)
}

pub fn is_live_cd_mounts(mounts_content: &str) -> bool {
    let mut root_is_ephemeral = false;
    let mut has_live_store = false;
    for line in mounts_content.lines() {
        let mut parts = line.split_whitespace();
        let Some(_dev) = parts.next() else { continue };
        let Some(mp) = parts.next() else { continue };
        let Some(fstype) = parts.next() else { continue };
        if mp == "/" && matches!(fstype, "tmpfs" | "overlay" | "ramfs") {
            root_is_ephemeral = true;
        }
        if matches!(mp, "/iso" | "/nix/.ro-store" | "/nix/.rw-store") {
            has_live_store = true;
        }
    }
    has_live_store || (root_is_ephemeral && !Path::new("/persist/etc/nixos").exists())
}

pub fn is_live_cd_environment() -> bool {
    is_live_cd_mounts(&fs::read_to_string("/proc/mounts").unwrap_or_default())
}

pub fn compute_nix_resource_profile(mem: &MemoryTelemetry, cpu_count: usize) -> NixResourceProfile {
    let cpus = (cpu_count.max(1) as u32).min(64);
    let total_gib = mem.total_gib_rounded();
    let (mut max_jobs, mut cores, max_sub, http_conn, dl_buf, low_mem) = if total_gib <= 4 {
        (1u32, cpus.min(2), 6u32, 16u32, 32 * 1024 * 1024u64, true)
    } else if total_gib <= 8 {
        (1u32, cpus.min(4), 12u32, 24u32, 48 * 1024 * 1024u64, true)
    } else if total_gib <= 16 {
        (2u32, cpus.min(8), 24u32, 48u32, 64 * 1024 * 1024u64, false)
    } else {
        (
            (cpus / 2).clamp(2, 6),
            cpus.min(12),
            32u32,
            64u32,
            128 * 1024 * 1024u64,
            false,
        )
    };
    if let Ok(v) = env::var("STRATA_MAX_JOBS") {
        if let Ok(n) = v.trim().parse::<u32>() {
            if (1..=16).contains(&n) {
                max_jobs = n;
            }
        }
    }
    if let Ok(v) = env::var("STRATA_BUILD_CORES") {
        if let Ok(n) = v.trim().parse::<u32>() {
            if (1..=64).contains(&n) {
                cores = n;
            }
        }
    }
    let summary = format!(
        "max-jobs={}, cores={}, substitutes={} ({})",
        max_jobs,
        cores,
        max_sub,
        if low_mem {
            "low-RAM guard"
        } else {
            "balanced guard"
        }
    );
    NixResourceProfile {
        max_jobs,
        cores,
        max_substitution_jobs: max_sub,
        http_connections: http_conn,
        download_buffer_bytes: dl_buf,
        low_memory_mode: low_mem,
        summary,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CpuInfo {
    pub model_name: String,
    pub core_count: usize,
    pub uarch: &'static str,
}

pub fn parse_cpuinfo_model(raw: &str) -> String {
    for line in raw.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            if key == "model name" || key == "Model" || key == "Hardware" {
                let model = v.trim();
                if !model.is_empty() {
                    return model.to_string();
                }
            }
        }
    }
    "Generic Linux Processor".to_string()
}

pub fn detect_x86_64_uarch_from(cpuinfo: &str) -> &'static str {
    let flags_line = cpuinfo
        .lines()
        .find(|l| l.starts_with("flags"))
        .unwrap_or("");
    if flags_line.is_empty() && cpuinfo.lines().any(|l| l.starts_with("Features")) {
        return "aarch64";
    }
    let has = |f: &str| flags_line.split_whitespace().any(|tok| tok == f);

    let v2 = has("cx16")
        && has("lahf_lm")
        && has("popcnt")
        && has("sse4_1")
        && has("sse4_2")
        && has("ssse3");
    let v3 =
        v2 && has("avx") && has("avx2") && has("bmi1") && has("bmi2") && has("fma") && has("movbe");
    let v4 = v3
        && has("avx512f")
        && has("avx512bw")
        && has("avx512cd")
        && has("avx512dq")
        && has("avx512vl");

    if v4 {
        "x86-64-v4"
    } else if v3 {
        "x86-64-v3"
    } else if v2 {
        "x86-64-v2"
    } else {
        "x86-64-v1"
    }
}

pub fn detect_x86_64_uarch() -> &'static str {
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    detect_x86_64_uarch_from(&cpuinfo)
}

pub fn read_cpu_info() -> CpuInfo {
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    CpuInfo {
        model_name: parse_cpuinfo_model(&cpuinfo),
        core_count: detect_cpu_count(),
        uarch: detect_x86_64_uarch_from(&cpuinfo),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuDeviceInfo {
    pub vendor: String,
    pub bdf: String,
    pub decimal_bus_id: String,
    pub pci_device_id: String,
    pub driver: String,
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

/// Single-pass PCI VGA/3D/Display controller enumeration under `/sys/bus/pci/devices`.
pub fn detect_pci_gpu_devices() -> Vec<GpuDeviceInfo> {
    let mut gpus = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/bus/pci/devices") else {
        return gpus;
    };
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
        let vendor_hex = fs::read_to_string(path.join("vendor"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let vendor = match vendor_hex.as_str() {
            "0x8086" => "intel".to_string(),
            "0x1002" => "amd".to_string(),
            "0x10de" => "nvidia".to_string(),
            _ => continue,
        };
        let pci_device_id = fs::read_to_string(path.join("device"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let driver = fs::read_link(path.join("driver"))
            .ok()
            .and_then(|p| {
                p.file_name()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| "unbound".to_string());
        let decimal_bus_id = pci_bdf_to_decimal_bus_id(&bdf).unwrap_or_default();
        gpus.push(GpuDeviceInfo {
            vendor,
            bdf,
            decimal_bus_id,
            pci_device_id,
            driver,
        });
    }
    gpus
}

pub fn detect_live_gpus() -> Vec<String> {
    let mut vendors: Vec<String> = Vec::new();
    for dev in detect_pci_gpu_devices() {
        if !vendors.iter().any(|v| v == &dev.vendor) {
            vendors.push(dev.vendor);
        }
    }
    vendors.sort();
    vendors
}

pub fn detect_battery() -> bool {
    let Ok(entries) = fs::read_dir("/sys/class/power_supply") else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("BAT") {
            return true;
        }
    }
    false
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkIfaceInfo {
    pub name: String,
    pub operstate: String,
    pub kind: &'static str,
    pub speed_mbps: Option<u32>,
}

pub fn read_network_interfaces() -> Vec<NetworkIfaceInfo> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/net") else {
        return out;
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n != "lo")
        .collect();
    names.sort();

    for name in names {
        let dir = Path::new("/sys/class/net").join(&name);
        let operstate = fs::read_to_string(dir.join("operstate"))
            .unwrap_or_else(|_| "unknown".into())
            .trim()
            .to_string();
        let kind = if dir.join("wireless").exists() || dir.join("phy80211").exists() {
            "wifi"
        } else if !dir.join("device").exists() {
            "virtual"
        } else {
            "ethernet"
        };
        let speed_mbps = fs::read_to_string(dir.join("speed"))
            .ok()
            .and_then(|s| s.trim().parse::<i64>().ok())
            .filter(|&v| v > 0 && v <= 400_000)
            .map(|v| v as u32);
        out.push(NetworkIfaceInfo {
            name,
            operstate,
            kind,
            speed_mbps,
        });
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveDisplayOutput {
    pub connector: String,
    pub connected: bool,
    pub modes: Vec<String>,
}

/// Enumerates DRM display connectors under `/sys/class/drm/card*-*`.
pub fn detect_drm_outputs() -> Vec<LiveDisplayOutput> {
    let mut outputs = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return outputs;
    };
    for entry in entries.flatten() {
        let fname = entry.file_name().to_string_lossy().to_string();
        if !fname.starts_with("card") {
            continue;
        }
        let Some((card_part, connector)) = fname.split_once('-') else {
            continue;
        };
        let suffix = card_part.trim_start_matches("card");
        if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) || connector.is_empty()
        {
            continue;
        }
        let path = entry.path();
        let status = fs::read_to_string(path.join("status"))
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let connected = status == "connected";
        let mut modes = Vec::new();
        if let Ok(raw_modes) = fs::read_to_string(path.join("modes")) {
            for line in raw_modes.lines() {
                let m = line.trim();
                if !m.is_empty() && !modes.iter().any(|x| x == m) {
                    modes.push(m.to_string());
                    if modes.len() >= 8 {
                        break;
                    }
                }
            }
        }
        outputs.push(LiveDisplayOutput {
            connector: connector.to_string(),
            connected,
            modes,
        });
    }
    outputs.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| a.connector.cmp(&b.connector))
    });
    outputs
}

#[derive(Clone, Debug, PartialEq)]
pub struct MountUsage {
    pub mount_point: String,
    pub total_gib: f64,
    pub used_gib: f64,
    pub avail_gib: f64,
    pub used_percent: u8,
}

pub fn parse_df_mib_usage(mount_point: &str, df_output: &str) -> Option<MountUsage> {
    let line = df_output
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .nth(1)?;
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.len() < 6 {
        return None;
    }
    let total_mib = cols[1].parse::<f64>().ok()?;
    let used_mib = cols[2].parse::<f64>().ok()?;
    let avail_mib = cols[3].parse::<f64>().ok()?;
    let used_percent = cols[4].strip_suffix('%')?.parse::<u8>().ok()?.min(100);
    Some(MountUsage {
        mount_point: mount_point.to_string(),
        total_gib: total_mib / 1024.0,
        used_gib: used_mib / 1024.0,
        avail_gib: avail_mib / 1024.0,
        used_percent,
    })
}

/// Zero-subprocess filesystem capacity check via architecture-portable `rustix::fs::statvfs`.
pub fn read_mount_usage(path: &Path) -> Option<MountUsage> {
    if !path.exists() {
        return None;
    }
    let st = rustix::fs::statvfs(path).ok()?;
    let frag = if st.f_frsize > 0 {
        st.f_frsize
    } else {
        st.f_bsize
    } as f64;
    if frag <= 0.0 || st.f_blocks == 0 {
        return None;
    }
    let total_bytes = (st.f_blocks as f64) * frag;
    let free_bytes = (st.f_bfree as f64) * frag;
    let avail_bytes = (st.f_bavail as f64) * frag;
    let used_bytes = (total_bytes - free_bytes).max(0.0);
    let nonroot_total = (used_bytes + avail_bytes).max(1.0);
    let used_percent = ((used_bytes * 100.0) / nonroot_total)
        .round()
        .clamp(0.0, 100.0) as u8;
    let gib = 1024.0 * 1024.0 * 1024.0;
    Some(MountUsage {
        mount_point: path.display().to_string(),
        total_gib: total_bytes / gib,
        used_gib: used_bytes / gib,
        avail_gib: avail_bytes / gib,
        used_percent,
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemLoadTelemetry {
    pub load1: String,
    pub load5: String,
    pub load15: String,
    pub uptime_formatted: String,
    pub kernel_release: String,
    pub scx_state: String,
    pub scx_ops: String,
}

pub fn parse_loadavg(raw: &str) -> (String, String, String) {
    let mut parts = raw.split_whitespace();
    let l1 = parts.next().unwrap_or("0.00").to_string();
    let l5 = parts.next().unwrap_or("0.00").to_string();
    let l15 = parts.next().unwrap_or("0.00").to_string();
    (l1, l5, l15)
}

pub fn format_uptime_secs(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let mins = (secs % 3_600) / 60;
    if days > 0 {
        format!("{}d {}h {}m", days, hours, mins)
    } else if hours > 0 {
        format!("{}h {}m", hours, mins)
    } else {
        format!("{}m", mins)
    }
}

pub fn read_system_load_telemetry() -> SystemLoadTelemetry {
    let load_raw = fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let (load1, load5, load15) = parse_loadavg(&load_raw);

    let uptime_raw = fs::read_to_string("/proc/uptime").unwrap_or_default();
    let up_secs = uptime_raw
        .split_whitespace()
        .next()
        .and_then(|s| s.parse::<f64>().ok())
        .map(|v| v.max(0.0) as u64)
        .unwrap_or(0);

    let kernel_release = fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "linux".into());
    let scx_state = fs::read_to_string("/sys/kernel/sched_ext/state")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "unavailable".into());
    let scx_ops = fs::read_to_string("/sys/kernel/sched_ext/root/ops")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "none".into());

    SystemLoadTelemetry {
        load1,
        load5,
        load15,
        uptime_formatted: format_uptime_secs(up_secs),
        kernel_release,
        scx_state,
        scx_ops,
    }
}

/// Parsed Linux Kernel Pressure Stall Information (PSI) line metrics (`avg10`, `avg60`, `avg300`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PsiMetric {
    pub avg10: f32,
    pub avg60: f32,
    pub avg300: f32,
    pub total_us: u64,
}

/// Live Linux Kernel PSI pressure snapshot from `/proc/pressure/{cpu,memory,io}`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PsiTelemetry {
    pub available: bool,
    pub cpu_some: PsiMetric,
    pub memory_some: PsiMetric,
    pub memory_full: PsiMetric,
    pub io_some: PsiMetric,
    pub io_full: PsiMetric,
}

pub fn parse_psi_line(line: &str) -> Option<PsiMetric> {
    let mut avg10 = None;
    let mut avg60 = None;
    let mut avg300 = None;
    let mut total_us = 0u64;
    for tok in line.split_whitespace().skip(1) {
        if let Some((k, v)) = tok.split_once('=') {
            match k {
                "avg10" => avg10 = v.parse::<f32>().ok(),
                "avg60" => avg60 = v.parse::<f32>().ok(),
                "avg300" => avg300 = v.parse::<f32>().ok(),
                "total" => total_us = v.parse::<u64>().unwrap_or(0),
                _ => {}
            }
        }
    }
    Some(PsiMetric {
        avg10: avg10?,
        avg60: avg60?,
        avg300: avg300?,
        total_us,
    })
}

pub fn parse_psi_file(raw: &str) -> (Option<PsiMetric>, Option<PsiMetric>) {
    let mut some = None;
    let mut full = None;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("some ") {
            some = parse_psi_line(trimmed);
        } else if trimmed.starts_with("full ") {
            full = parse_psi_line(trimmed);
        }
    }
    (some, full)
}

/// Reads Linux Kernel PSI stall metrics from `/proc/pressure/{cpu,memory,io}` with zero subprocesses.
pub fn read_psi_telemetry() -> PsiTelemetry {
    let mut out = PsiTelemetry::default();
    if let Ok(raw) = fs::read_to_string("/proc/pressure/cpu") {
        let (some, _) = parse_psi_file(&raw);
        if let Some(m) = some {
            out.cpu_some = m;
            out.available = true;
        }
    }
    if let Ok(raw) = fs::read_to_string("/proc/pressure/memory") {
        let (some, full) = parse_psi_file(&raw);
        if let Some(m) = some {
            out.memory_some = m;
            out.available = true;
        }
        if let Some(m) = full {
            out.memory_full = m;
        }
    }
    if let Ok(raw) = fs::read_to_string("/proc/pressure/io") {
        let (some, full) = parse_psi_file(&raw);
        if let Some(m) = some {
            out.io_some = m;
            out.available = true;
        }
        if let Some(m) = full {
            out.io_full = m;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_loadavg_uptime_and_df_mib_parsers() {
        assert_eq!(
            parse_loadavg("0.42 0.35 0.28 1/512 12345\n"),
            ("0.42".into(), "0.35".into(), "0.28".into())
        );
        assert_eq!(format_uptime_secs(2700), "45m");
        assert_eq!(format_uptime_secs(90_000), "1d 1h 0m");

        let df = "Filesystem     1048576-blocks  Used Available Capacity Mounted on\n/dev/vda2        102400  20480     81920      20% /persist\n";
        let usage = parse_df_mib_usage("/persist", df).unwrap();
        assert_eq!(usage.mount_point, "/persist");
        assert_eq!(usage.used_percent, 20);
        assert!((usage.total_gib - 100.0).abs() < 0.01);
        assert!((usage.used_gib - 20.0).abs() < 0.01);
        assert!((usage.avail_gib - 80.0).abs() < 0.01);
        assert!(parse_df_mib_usage("/persist", "bad").is_none());
    }

    #[test]
    fn test_statvfs_mount_usage_and_cpu_net_helpers() {
        let root = read_mount_usage(Path::new("/")).expect("statvfs / succeeds");
        assert_eq!(root.mount_point, "/");
        assert!(root.total_gib > 0.0);
        assert!(root.used_percent <= 100);
        assert!(read_mount_usage(Path::new("/nonexistent/strata/mount")).is_none());

        let sample_cpu = "processor\t: 0\nvendor_id\t: AuthenticAMD\nmodel name\t: AMD Ryzen 7 7840U w/ Radeon 780M Graphics\nflags\t\t: cx16 lahf_lm popcnt sse4_1 sse4_2 ssse3 avx avx2 bmi1 bmi2 fma movbe\n";
        assert_eq!(
            parse_cpuinfo_model(sample_cpu),
            "AMD Ryzen 7 7840U w/ Radeon 780M Graphics"
        );
        assert_eq!(detect_x86_64_uarch_from(sample_cpu), "x86-64-v3");

        assert_eq!(
            pci_bdf_to_decimal_bus_id("0000:0a:1f.3"),
            Some("PCI:10:31:3".into())
        );

        let _ = read_network_interfaces();
    }

    #[test]
    fn test_psi_telemetry_parser() {
        let mem_raw = "some avg10=1.25 avg60=0.50 avg300=0.10 total=42000\nfull avg10=0.40 avg60=0.15 avg300=0.05 total=9500\n";
        let (some, full) = parse_psi_file(mem_raw);
        let s = some.expect("some line parsed");
        let f = full.expect("full line parsed");
        assert!((s.avg10 - 1.25).abs() < 1e-4);
        assert!((s.avg60 - 0.50).abs() < 1e-4);
        assert_eq!(s.total_us, 42_000);
        assert!((f.avg10 - 0.40).abs() < 1e-4);
        assert_eq!(f.total_us, 9_500);
        assert_eq!(parse_psi_file("malformed\n"), (None, None));
        let _ = read_psi_telemetry();
    }
}
