//! Live Control Center Telemetry Collector.
//!
//! Aggregates real host memory/swap, CPU load & uptime, mount capacity (`/`, `/persist`, `/nix`),
//! systemd service health & failed unit checks, Nix profile inventory, and flake input freshness
//! off the GPUI main thread for the System Overview Dashboard.

use crate::config::AppConfig;
use crate::contract::features;
use crate::hardware::{
    detect_drm_outputs, detect_pci_gpu_devices, read_cpu_info, read_memory_telemetry,
    read_mount_usage, read_network_interfaces, read_psi_telemetry, read_system_load_telemetry,
    CpuInfo, GpuDeviceInfo, LiveDisplayOutput, MemoryTelemetry, MountUsage, NetworkIfaceInfo,
    PsiTelemetry, SystemLoadTelemetry,
};
use crate::lifecycle::check_flake_inputs;
use crate::nix_profiles::{discover_nix_profiles, ProfileFormat};
use crate::state::{list_features, list_packages, load_or_default_manifest};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;

type SystemdUnitTuple = (
    String,
    String,
    String,
    String,
    String,
    String,
    zbus::zvariant::OwnedObjectPath,
    u32,
    String,
    zbus::zvariant::OwnedObjectPath,
);

#[zbus::proxy(
    interface = "org.freedesktop.systemd1.Manager",
    default_service = "org.freedesktop.systemd1",
    default_path = "/org/freedesktop/systemd1",
    gen_async = false,
    gen_blocking = true
)]
trait SystemdManager {
    fn list_units_by_names(&self, names: &[&str]) -> zbus::Result<Vec<SystemdUnitTuple>>;
    fn list_units_filtered(&self, states: &[&str]) -> zbus::Result<Vec<SystemdUnitTuple>>;
}

/// Queries systemd unit active states via `org.freedesktop.systemd1` over D-Bus (`zbus`),
/// falling back to `systemctl is-active` only when the system D-Bus is unavailable.
pub fn query_systemd_unit_states(
    monitored: &[(&'static str, &'static str, bool)],
) -> Vec<ServiceHealthItem> {
    let unit_names: Vec<&str> = monitored.iter().map(|(u, _, _)| *u).collect();

    if let Ok(conn) = zbus::blocking::Connection::system() {
        if let Ok(proxy) = SystemdManagerProxy::new(&conn) {
            if let Ok(units) = proxy.list_units_by_names(&unit_names) {
                let state_map: HashMap<String, String> = units
                    .into_iter()
                    .map(|(name, _, _, active_state, _, _, _, _, _, _)| (name, active_state))
                    .collect();
                return monitored
                    .iter()
                    .map(|(unit, label, expected)| {
                        let state = state_map
                            .get(*unit)
                            .cloned()
                            .unwrap_or_else(|| "inactive".to_string());
                        let active = state == "active";
                        ServiceHealthItem {
                            unit,
                            label,
                            state,
                            active,
                            expected: *expected,
                        }
                    })
                    .collect();
            }
        }
    }

    match Command::new("systemctl")
        .arg("is-active")
        .args(&unit_names)
        .output()
    {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            if stdout.lines().count() >= monitored.len() {
                parse_systemctl_is_active(monitored, &stdout)
            } else {
                Vec::new()
            }
        }
        Err(_) => Vec::new(),
    }
}

/// Queries failed systemd units via `org.freedesktop.systemd1.Manager.ListUnitsFiltered(["failed"])`
/// over D-Bus (`zbus`), falling back to `systemctl --failed` when the system bus is unavailable.
pub fn query_failed_systemd_units() -> Option<Vec<String>> {
    if let Ok(conn) = zbus::blocking::Connection::system() {
        if let Ok(proxy) = SystemdManagerProxy::new(&conn) {
            if let Ok(units) = proxy.list_units_filtered(&["failed"]) {
                let mut names: Vec<String> = units.into_iter().map(|(name, ..)| name).collect();
                names.sort();
                return Some(names);
            }
        }
    }

    match Command::new("systemctl")
        .args(["--failed", "--no-legend", "--plain"])
        .output()
    {
        Ok(out) if out.status.success() => {
            Some(parse_failed_units(&String::from_utf8_lossy(&out.stdout)))
        }
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceHealthItem {
    pub unit: &'static str,
    pub label: &'static str,
    pub state: String,
    pub active: bool,
    pub expected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootHealthReport {
    pub ok: bool,
    pub timestamp_utc: String,
    pub kernel: String,
    pub root_fs: String,
    pub persist_fs: String,
    pub persist_ok: bool,
    #[serde(default)]
    pub failed_units: Vec<String>,
}

pub fn parse_boot_health_json(raw: &str) -> Option<BootHealthReport> {
    serde_json::from_str::<BootHealthReport>(raw).ok()
}

pub fn read_boot_health() -> Option<BootHealthReport> {
    let raw = fs::read_to_string("/run/strata/boot-health.json").ok()?;
    parse_boot_health_json(&raw)
}

#[derive(Clone, Debug)]
pub struct OverviewTelemetry {
    pub memory: MemoryTelemetry,
    pub load: SystemLoadTelemetry,
    pub psi: PsiTelemetry,
    pub boot_health: Option<BootHealthReport>,
    pub cpu: CpuInfo,
    pub gpus: Vec<GpuDeviceInfo>,
    pub displays: Vec<LiveDisplayOutput>,
    pub network_ifaces: Vec<NetworkIfaceInfo>,
    pub root_usage: Option<MountUsage>,
    pub persist_usage: Option<MountUsage>,
    pub nix_usage: Option<MountUsage>,
    pub services: Vec<ServiceHealthItem>,
    pub failed_units: Vec<String>,
    pub nix_profiles_count: usize,
    pub nix_profile_packages_count: usize,
    pub active_nix_profile: String,
    pub declared_packages_count: usize,
    pub enabled_features_count: usize,
    pub total_features_count: usize,
    pub flake_oldest_days: Option<u64>,
    pub warnings: Vec<String>,
}

pub fn parse_systemctl_is_active(
    units: &[(&'static str, &'static str, bool)],
    stdout: &str,
) -> Vec<ServiceHealthItem> {
    let lines: Vec<&str> = stdout.lines().collect();
    units
        .iter()
        .enumerate()
        .map(|(idx, (unit, label, expected))| {
            let state = lines
                .get(idx)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("unknown")
                .to_string();
            let active = state == "active";
            ServiceHealthItem {
                unit,
                label,
                state,
                active,
                expected: *expected,
            }
        })
        .collect()
}

pub fn parse_failed_units(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            // Strip optional bullet character `●` if present
            let clean = trimmed.trim_start_matches('●').trim();
            clean.split_whitespace().next().map(|s| s.to_string())
        })
        .collect()
}

pub fn collect_overview_telemetry(cfg: &AppConfig) -> OverviewTelemetry {
    let doc = load_or_default_manifest(cfg);
    let memory = read_memory_telemetry();
    let load = read_system_load_telemetry();
    let psi = read_psi_telemetry();
    let boot_health = read_boot_health();
    let cpu = read_cpu_info();
    let gpus = detect_pci_gpu_devices();
    let displays = detect_drm_outputs();
    let network_ifaces = read_network_interfaces();
    let root_usage = read_mount_usage(Path::new("/"));
    let persist_usage = read_mount_usage(&cfg.persist_root.value);
    let nix_usage = read_mount_usage(Path::new("/nix"));

    let declared_packages_count = list_packages(&doc).len();
    let feat_list = list_features(&doc);
    let enabled_features_count = feat_list.iter().filter(|f| f.enabled).count();
    let total_features_count = features().len();

    let profiles = discover_nix_profiles();
    let nix_profiles_count = profiles.len();
    let (active_nix_profile, nix_profile_packages_count) = profiles
        .iter()
        .find(|p| p.is_active)
        .or_else(|| profiles.first())
        .map(|p| (p.name.clone(), p.package_count))
        .unwrap_or_else(|| ("none".into(), 0));

    let flake_oldest_days = check_flake_inputs(cfg)
        .ok()
        .and_then(|inputs| inputs.into_iter().map(|i| i.age_days).max());

    let ssh_on = doc
        .get_path(&["security", "ssh", "enable"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let tailscale_on = doc
        .get_path(&["network", "tailscale"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let virt_on = doc
        .get_path(&["features", "virtualization"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let bt_on = doc
        .get_path(&["features", "bluetooth"])
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let print_on = doc
        .get_path(&["features", "printing"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let rec_on = doc
        .get_path(&["recovery", "enable"])
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let hardening = doc
        .get_path(&["security", "hardening"])
        .and_then(|v| v.as_str())
        .unwrap_or("standard");
    let auditd_on = doc
        .get_path(&["security", "auditd"])
        .and_then(|v| v.as_bool())
        .unwrap_or(hardening == "strict");
    let nts_on = doc
        .get_path(&["network", "nts"])
        .and_then(|v| v.as_bool())
        .unwrap_or(hardening == "strict");
    let balance_on = doc
        .get_path(&["storage", "btrfsAutoBalance"])
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let dot_on = doc
        .get_path(&["network", "dnsOverTls"])
        .and_then(|v| v.as_str())
        .unwrap_or("opportunistic")
        != "off";
    let sched = doc
        .get_path(&["performance", "scheduler"])
        .and_then(|v| v.as_str())
        .unwrap_or("auto");
    let scx_expected = doc
        .get_path(&["performance", "tuning"])
        .and_then(|v| v.as_bool())
        .unwrap_or(true)
        && sched != "none";

    let monitored: Vec<(&'static str, &'static str, bool)> = vec![
        ("nix-daemon.service", "Nix Daemon", true),
        ("NetworkManager.service", "NetworkManager", true),
        ("systemd-resolved.service", "DNS Resolver", dot_on),
        ("chronyd.service", "Chrony NTS", nts_on),
        ("auditd.service", "Linux Auditd", auditd_on),
        ("systemd-oomd.service", "PSI OOM Guard", true),
        ("scx_loader.service", "sched_ext BPF", scx_expected),
        ("sshd.service", "OpenSSH", ssh_on),
        ("tailscaled.service", "Tailscale VPN", tailscale_on),
        ("libvirtd.service", "Libvirt KVM", virt_on),
        ("bluetooth.service", "Bluetooth", bt_on),
        ("cups.service", "CUPS Printing", print_on),
        ("strata-persist-snapshot.timer", "Btrfs Snapshots", rec_on),
        ("strata-btrfs-balance.timer", "Btrfs Balance", balance_on),
    ];

    let services = query_systemd_unit_states(&monitored);
    let failed_units = query_failed_systemd_units().unwrap_or_default();

    let mut warnings = Vec::new();
    if !failed_units.is_empty() {
        warnings.push(format!(
            "{} failed systemd unit(s): {}",
            failed_units.len(),
            failed_units.join(", ")
        ));
    }
    for m in [&root_usage, &persist_usage, &nix_usage]
        .into_iter()
        .flatten()
    {
        if m.used_percent >= 85 {
            warnings.push(format!(
                "Mount {} is {}% full ({:.1} GiB free)",
                m.mount_point, m.used_percent, m.avail_gib
            ));
        }
    }
    let broken_profs: Vec<&str> = profiles
        .iter()
        .filter(|p| p.format == ProfileFormat::Broken)
        .map(|p| p.name.as_str())
        .collect();
    if !broken_profs.is_empty() {
        warnings.push(format!(
            "Broken Nix profile(s): {}",
            broken_profs.join(", ")
        ));
    }
    if !network_ifaces.is_empty() && network_ifaces.iter().all(|n| n.operstate != "up") {
        warnings.push("No active non-loopback network interface is currently UP.".into());
    }
    if let Some(days) = flake_oldest_days {
        if days >= 60 {
            warnings.push(format!(
                "Flake lock input is {} days old — consider updating in Lifecycle.",
                days
            ));
        }
    }

    if let Some(ref bh) = boot_health {
        if !bh.ok {
            warnings.push(format!(
                "Boot Health Guard flagged degraded boot ({}, persistOk={}, failed={})",
                bh.timestamp_utc,
                bh.persist_ok,
                bh.failed_units.len()
            ));
        }
    }
    if psi.available && psi.memory_full.avg60 >= 10.0 {
        warnings.push(format!(
            "Elevated Kernel PSI memory stall (full avg60={:.1}%)",
            psi.memory_full.avg60
        ));
    }

    OverviewTelemetry {
        memory,
        load,
        psi,
        boot_health,
        cpu,
        gpus,
        displays,
        network_ifaces,
        root_usage,
        persist_usage,
        nix_usage,
        services,
        failed_units,
        nix_profiles_count,
        nix_profile_packages_count,
        active_nix_profile,
        declared_packages_count,
        enabled_features_count,
        total_features_count,
        flake_oldest_days,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_systemctl_parsers() {
        let units = [
            ("nix-daemon.service", "Nix Daemon", true),
            ("sshd.service", "OpenSSH", false),
            ("scx_loader.service", "sched_ext BPF", true),
        ];
        let parsed = parse_systemctl_is_active(&units, "active\ninactive\nfailed\n");
        assert_eq!(parsed.len(), 3);
        assert!(parsed[0].active && parsed[0].expected);
        assert!(!parsed[1].active && !parsed[1].expected);
        assert!(!parsed[2].active && parsed[2].expected);
        assert_eq!(parsed[2].state, "failed");

        let failed = parse_failed_units("  strata-foo.service loaded failed failed Foo\n● bar.service loaded failed failed Bar\n");
        assert_eq!(failed, vec!["strata-foo.service", "bar.service"]);
        assert!(parse_failed_units("\n  \n").is_empty());

        let bh_raw = r#"{"ok":true,"timestampUtc":"2026-11-27T22:00:00Z","kernel":"7.3.1","rootFs":"tmpfs","persistFs":"btrfs","persistOk":true,"failedUnits":[]}"#;
        let bh = parse_boot_health_json(bh_raw).expect("valid boot health json");
        assert!(bh.ok && bh.persist_ok && bh.failed_units.is_empty());
        assert_eq!(bh.root_fs, "tmpfs");
        assert_eq!(bh.persist_fs, "btrfs");
        assert!(parse_boot_health_json("not json").is_none());
    }
}
