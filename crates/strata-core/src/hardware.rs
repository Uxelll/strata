//! Host Hardware, Memory Telemetry, LiveCD Detection, and Nix Resource Guard Probing.
//!
//! Shared by both `doctor` (diagnostics) and `installer` (preflight & LiveCD OOM protection).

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
        let val = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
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
        (1u32, cpus.min(2), 3u32, 6u32, 16 * 1024 * 1024u64, true)
    } else if total_gib <= 8 {
        (1u32, cpus.min(2), 4u32, 8u32, 16 * 1024 * 1024u64, true)
    } else if total_gib <= 16 {
        (1u32, cpus.min(4), 6u32, 12u32, 32 * 1024 * 1024u64, false)
    } else {
        (2u32, cpus.min(4), 8u32, 16u32, 32 * 1024 * 1024u64, false)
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
        if low_mem { "low-RAM guard" } else { "balanced guard" }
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

pub fn detect_x86_64_uarch() -> &'static str {
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let flags_line = cpuinfo
        .lines()
        .find(|l| l.starts_with("flags"))
        .unwrap_or("");
    let has = |f: &str| flags_line.split_whitespace().any(|tok| tok == f);

    let v2 = has("cx16")
        && has("lahf_lm")
        && has("popcnt")
        && has("sse4_1")
        && has("sse4_2")
        && has("ssse3");
    let v3 = v2
        && has("avx")
        && has("avx2")
        && has("bmi1")
        && has("bmi2")
        && has("fma")
        && has("movbe");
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

pub fn detect_live_gpus() -> Vec<String> {
    let mut gpus = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/bus/pci/devices") else {
        return gpus;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let class = fs::read_to_string(path.join("class")).unwrap_or_default();
        if !class.trim().starts_with("0x03") {
            continue;
        }
        let vendor = fs::read_to_string(path.join("vendor")).unwrap_or_default();
        let v_name = match vendor.trim() {
            "0x8086" => Some("intel"),
            "0x1002" => Some("amd"),
            "0x10de" => Some("nvidia"),
            _ => None,
        };
        if let Some(v) = v_name {
            if !gpus.iter().any(|x| x == v) {
                gpus.push(v.to_string());
            }
        }
    }
    gpus.sort();
    gpus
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
