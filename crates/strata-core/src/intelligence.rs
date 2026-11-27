//! StrataOS Autonomous System Intelligence, Self-Healing, Forecasting & Security Correlation Engine.
//!
//! Shared zero-GUI core library powering both the confined `strata-watch` background engine
//! and the unprivileged `strata-desktop` Intelligence Control Center workspace.

use crate::hardware::{
    read_memory_telemetry, read_mount_usage, read_network_interfaces, read_psi_telemetry,
    read_system_load_telemetry, PsiTelemetry,
};
use crate::lock::{format_unix_timestamp_utc, sha256_hex, O_NOFOLLOW_FLAG};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

pub const HEALTH_SNAPSHOT_PATH: &str = "/run/strata/health-snapshot.json";
pub const SELF_HEAL_STATE_PATH: &str = "/run/strata/self-heal-state.json";
pub const INTEGRITY_BASELINE_PATH: &str = "/run/strata/integrity-baseline.json";
pub const TELEMETRY_RING_PATH: &str = "/var/log/strata-telemetry.jsonl";
pub const EVENT_LEDGER_PATH: &str = "/var/log/strata-events.jsonl";

pub const DEFAULT_TELEMETRY_CAP: usize = 720;
pub const DEFAULT_EVENT_CAP: usize = 500;

/// Strict static allowlist of non-destructive services permitted for autonomous self-healing.
pub const ALLOWLISTED_HEAL_UNITS: &[&str] = &[
    "NetworkManager.service",
    "systemd-resolved.service",
    "chronyd.service",
    "tailscaled.service",
    "bluetooth.service",
    "cups.service",
    "scx_loader.service",
    "power-profiles-daemon.service",
    "strata-persist-snapshot.service",
];

// ── Unified Events & Time-Series Ring Buffer ────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventSeverity {
    Info,
    Warn,
    Critical,
}

impl EventSeverity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Critical => "critical",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventDomain {
    SelfHeal,
    Security,
    Storage,
    Performance,
    Network,
    Anomaly,
}

impl EventDomain {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SelfHeal => "self-heal",
            Self::Security => "security",
            Self::Storage => "storage",
            Self::Performance => "performance",
            Self::Network => "network",
            Self::Anomaly => "anomaly",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthEvent {
    pub epoch_secs: u64,
    pub timestamp_utc: String,
    pub domain: EventDomain,
    pub severity: EventSeverity,
    pub code: String,
    pub summary: String,
    #[serde(default)]
    pub action_taken: Option<String>,
}

impl HealthEvent {
    pub fn new(
        epoch_secs: u64,
        domain: EventDomain,
        severity: EventSeverity,
        code: impl Into<String>,
        summary: impl Into<String>,
        action_taken: Option<String>,
    ) -> Self {
        Self {
            epoch_secs,
            timestamp_utc: format_unix_timestamp_utc(epoch_secs),
            domain,
            severity,
            code: code.into(),
            summary: summary.into(),
            action_taken,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySample {
    pub epoch_secs: u64,
    pub timestamp_utc: String,
    pub load1: f32,
    pub mem_used_pct: u8,
    pub swap_used_pct: u8,
    pub root_used_pct: u8,
    pub persist_used_mib: u64,
    pub persist_total_mib: u64,
    pub nix_used_mib: u64,
    pub nix_total_mib: u64,
    pub psi_cpu_avg10: f32,
    pub psi_mem_avg10: f32,
    pub psi_io_avg10: f32,
    pub peak_temp_c: Option<f32>,
    pub failed_units_count: usize,
}

/// Appends one JSONL item to a bounded ring-buffer file atomically, capping retained lines
/// at `max_lines` so persistent `/var/log` logs never cause unbounded disk growth.
pub fn append_ring_jsonl<T: Serialize>(
    path: &Path,
    item: &T,
    max_lines: usize,
) -> Result<(), String> {
    let cap = max_lines.max(1);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {}", parent.display(), e))?;
    }
    let mut lines: Vec<String> = fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    let encoded =
        serde_json::to_string(item).map_err(|e| format!("failed to encode jsonl item: {}", e))?;
    lines.push(encoded);
    if lines.len() > cap {
        let drop_n = lines.len() - cap;
        lines.drain(0..drop_n);
    }
    let mut payload = lines.join("\n");
    payload.push('\n');
    let tmp = path.with_extension("jsonl.tmp");
    fs::write(&tmp, payload.as_bytes())
        .map_err(|e| format!("failed to write {}: {}", tmp.display(), e))?;
    fs::rename(&tmp, path).map_err(|e| format!("failed to rename {}: {}", path.display(), e))?;
    Ok(())
}

/// Reads up to the newest `limit` parsed items from a JSONL ring buffer.
pub fn read_ring_jsonl<T: for<'de> Deserialize<'de>>(path: &Path, limit: usize) -> Vec<T> {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let mut parsed: Vec<T> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter_map(|l| serde_json::from_str::<T>(l).ok())
        .collect();
    if parsed.len() > limit && limit > 0 {
        let drop_n = parsed.len() - limit;
        parsed.drain(0..drop_n);
    }
    parsed
}

// ── Statistical Anomaly Detection ───────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnomalyFinding {
    pub metric: String,
    pub severity: EventSeverity,
    pub current: f32,
    pub baseline_mean: f32,
    pub detail: String,
}

fn mean_and_std(vals: &[f32]) -> (f32, f32) {
    if vals.is_empty() {
        return (0.0, 0.0);
    }
    let n = vals.len() as f32;
    let mean = vals.iter().sum::<f32>() / n;
    let var = vals.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n;
    (mean, var.sqrt())
}

/// Detects abnormal spikes in memory, PSI stalls, load average, and temperature
/// by combining hard safety ceilings with rolling baseline deviation (`>= 2.5σ`).
pub fn detect_anomalies(
    history: &[TelemetrySample],
    current: &TelemetrySample,
    thermal_guard_c: f32,
) -> Vec<AnomalyFinding> {
    let mut out = Vec::new();
    let baseline = if history.len() >= 5 { history } else { &[] };

    if current.mem_used_pct >= 92 {
        let (mean, _) = mean_and_std(
            &baseline
                .iter()
                .map(|s| s.mem_used_pct as f32)
                .collect::<Vec<_>>(),
        );
        out.push(AnomalyFinding {
            metric: "memory_used_pct".into(),
            severity: EventSeverity::Critical,
            current: current.mem_used_pct as f32,
            baseline_mean: mean,
            detail: format!("Memory utilization critical at {}%", current.mem_used_pct),
        });
    }

    if current.psi_mem_avg10 >= 15.0 {
        let mem_vals: Vec<f32> = baseline.iter().map(|s| s.psi_mem_avg10).collect();
        let (mean, std) = mean_and_std(&mem_vals);
        let sev = if current.psi_mem_avg10 >= 35.0 {
            EventSeverity::Critical
        } else {
            EventSeverity::Warn
        };
        if baseline.is_empty() || current.psi_mem_avg10 > mean + (2.5 * std).max(5.0) {
            out.push(AnomalyFinding {
                metric: "psi_memory_avg10".into(),
                severity: sev,
                current: current.psi_mem_avg10,
                baseline_mean: mean,
                detail: format!(
                    "Memory PSI stall spike: {:.1}% (baseline {:.1}%)",
                    current.psi_mem_avg10, mean
                ),
            });
        }
    }

    if current.psi_io_avg10 >= 25.0 {
        let io_vals: Vec<f32> = baseline.iter().map(|s| s.psi_io_avg10).collect();
        let (mean, std) = mean_and_std(&io_vals);
        if baseline.is_empty() || current.psi_io_avg10 > mean + (2.5 * std).max(8.0) {
            out.push(AnomalyFinding {
                metric: "psi_io_avg10".into(),
                severity: if current.psi_io_avg10 >= 50.0 {
                    EventSeverity::Critical
                } else {
                    EventSeverity::Warn
                },
                current: current.psi_io_avg10,
                baseline_mean: mean,
                detail: format!(
                    "Storage I/O PSI stall spike: {:.1}% (baseline {:.1}%)",
                    current.psi_io_avg10, mean
                ),
            });
        }
    }

    if let Some(temp) = current.peak_temp_c {
        if temp >= thermal_guard_c {
            let temps: Vec<f32> = baseline.iter().filter_map(|s| s.peak_temp_c).collect();
            let (mean, _) = mean_and_std(&temps);
            out.push(AnomalyFinding {
                metric: "peak_temp_c".into(),
                severity: if temp >= thermal_guard_c + 8.0 {
                    EventSeverity::Critical
                } else {
                    EventSeverity::Warn
                },
                current: temp,
                baseline_mean: mean,
                detail: format!(
                    "Thermal sensor reached {:.1}°C (guard threshold {:.0}°C)",
                    temp, thermal_guard_c
                ),
            });
        }
    }

    if !baseline.is_empty() {
        let loads: Vec<f32> = baseline.iter().map(|s| s.load1).collect();
        let (mean, std) = mean_and_std(&loads);
        if current.load1 >= 4.0 && current.load1 > mean + (3.0 * std).max(2.5) {
            out.push(AnomalyFinding {
                metric: "load1".into(),
                severity: EventSeverity::Warn,
                current: current.load1,
                baseline_mean: mean,
                detail: format!(
                    "Load average surge {:.2} vs rolling mean {:.2}",
                    current.load1, mean
                ),
            });
        }
    }

    out
}

// ── Circuit-Breaker Autonomous Self-Healing Engine ──────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SelfHealMode {
    Observe,
    Safe,
    Aggressive,
}

impl SelfHealMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "observe" => Some(Self::Observe),
            "safe" => Some(Self::Safe),
            "aggressive" => Some(Self::Aggressive),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Observe => "observe",
            Self::Safe => "safe",
            Self::Aggressive => "aggressive",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelfHealPolicy {
    pub enable: bool,
    pub mode: SelfHealMode,
    pub interval_secs: i64,
    pub cooldown_secs: i64,
    pub max_retries_per_hour: i64,
}

impl Default for SelfHealPolicy {
    fn default() -> Self {
        Self {
            enable: true,
            mode: SelfHealMode::Safe,
            interval_secs: 60,
            cooldown_secs: 300,
            max_retries_per_hour: 3,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitCircuitBreaker {
    pub unit: String,
    pub attempt_epochs: Vec<u64>,
    pub last_attempt_epoch: Option<u64>,
    pub quarantined: bool,
    pub last_outcome: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelfHealState {
    pub units: HashMap<String, UnitCircuitBreaker>,
    pub last_power_profile: Option<String>,
    pub last_power_change_epoch: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HealDecision {
    ExecuteRestart {
        unit: String,
        attempt_in_window: usize,
    },
    ObserveOnly {
        unit: String,
    },
    RejectedNotAllowlisted {
        unit: String,
    },
    SkippedCooldown {
        unit: String,
        remaining_secs: u64,
    },
    Quarantined {
        unit: String,
        attempts_in_hour: usize,
    },
}

pub fn is_allowlisted_heal_unit(unit: &str) -> bool {
    ALLOWLISTED_HEAL_UNITS.contains(&unit)
}

/// Evaluates whether a failed systemd unit may be safely restarted under the configured
/// allowlist, cooldown, and rolling 1-hour circuit-breaker budget.
pub fn evaluate_unit_recovery(
    unit: &str,
    now_epoch: u64,
    policy: &SelfHealPolicy,
    state: &mut SelfHealState,
) -> HealDecision {
    if !is_allowlisted_heal_unit(unit) {
        return HealDecision::RejectedNotAllowlisted {
            unit: unit.to_string(),
        };
    }
    if !policy.enable || policy.mode == SelfHealMode::Observe {
        return HealDecision::ObserveOnly {
            unit: unit.to_string(),
        };
    }

    let cooldown = policy.cooldown_secs.max(60) as u64;
    let max_per_hour = policy.max_retries_per_hour.max(1) as usize;
    let window_start = now_epoch.saturating_sub(3600);

    let entry = state
        .units
        .entry(unit.to_string())
        .or_insert_with(|| UnitCircuitBreaker {
            unit: unit.to_string(),
            ..Default::default()
        });

    entry.attempt_epochs.retain(|&ts| ts >= window_start);
    if entry.attempt_epochs.len() < max_per_hour {
        entry.quarantined = false;
    }

    if entry.attempt_epochs.len() >= max_per_hour {
        entry.quarantined = true;
        entry.last_outcome = format!(
            "quarantined after {} retries within 1h",
            entry.attempt_epochs.len()
        );
        return HealDecision::Quarantined {
            unit: unit.to_string(),
            attempts_in_hour: entry.attempt_epochs.len(),
        };
    }

    if let Some(last) = entry.last_attempt_epoch {
        let elapsed = now_epoch.saturating_sub(last);
        if elapsed < cooldown {
            return HealDecision::SkippedCooldown {
                unit: unit.to_string(),
                remaining_secs: cooldown - elapsed,
            };
        }
    }

    entry.attempt_epochs.push(now_epoch);
    entry.last_attempt_epoch = Some(now_epoch);
    let count = entry.attempt_epochs.len();
    entry.last_outcome = format!("restart scheduled (attempt {}/{})", count, max_per_hour);
    HealDecision::ExecuteRestart {
        unit: unit.to_string(),
        attempt_in_window: count,
    }
}

// ── Proactive Storage Intelligence & Exhaustion Forecasting ─────────────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MountForecast {
    pub mount_point: String,
    pub used_pct: u8,
    pub growth_mib_per_day: f32,
    pub days_until_95pct: Option<f32>,
    pub severity: EventSeverity,
}

/// Ordinary least-squares linear regression predicting days until a mount hits 95% capacity.
pub fn forecast_mount_exhaustion_days(
    mount_point: &str,
    samples: &[(u64, u64)],
    total_mib: u64,
) -> MountForecast {
    let latest_used = samples.last().map(|(_, u)| *u).unwrap_or(0);
    let used_pct = (latest_used * 100)
        .checked_div(total_mib)
        .unwrap_or(0)
        .min(100) as u8;

    if samples.len() < 3 || total_mib == 0 {
        let sev = if used_pct >= 92 {
            EventSeverity::Critical
        } else if used_pct >= 85 {
            EventSeverity::Warn
        } else {
            EventSeverity::Info
        };
        return MountForecast {
            mount_point: mount_point.to_string(),
            used_pct,
            growth_mib_per_day: 0.0,
            days_until_95pct: None,
            severity: sev,
        };
    }

    let t0 = samples[0].0 as f64;
    let t_span = (samples.last().unwrap().0 as f64) - t0;
    if t_span < 600.0 {
        // Require at least 10 minutes of time span before extrapolating daily growth.
        return MountForecast {
            mount_point: mount_point.to_string(),
            used_pct,
            growth_mib_per_day: 0.0,
            days_until_95pct: None,
            severity: if used_pct >= 92 {
                EventSeverity::Critical
            } else if used_pct >= 85 {
                EventSeverity::Warn
            } else {
                EventSeverity::Info
            },
        };
    }

    let n = samples.len() as f64;
    let mut sum_x = 0.0;
    let mut sum_y = 0.0;
    let mut sum_xx = 0.0;
    let mut sum_xy = 0.0;
    for &(ts, used) in samples {
        let x = ((ts as f64) - t0) / 86_400.0; // days
        let y = used as f64;
        sum_x += x;
        sum_y += y;
        sum_xx += x * x;
        sum_xy += x * y;
    }
    let denom = n * sum_xx - sum_x * sum_x;
    let slope_per_day = if denom.abs() > 1e-12 {
        (n * sum_xy - sum_x * sum_y) / denom
    } else {
        0.0
    };

    let target_95 = (total_mib as f64) * 0.95;
    let remaining_mib = (target_95 - (latest_used as f64)).max(0.0);
    let days_until_95pct = if slope_per_day > 1.0 {
        Some((remaining_mib / slope_per_day) as f32)
    } else {
        None
    };

    let severity = if used_pct >= 92 || days_until_95pct.is_some_and(|d| d < 3.0) {
        EventSeverity::Critical
    } else if used_pct >= 85 || days_until_95pct.is_some_and(|d| d < 14.0) {
        EventSeverity::Warn
    } else {
        EventSeverity::Info
    };

    MountForecast {
        mount_point: mount_point.to_string(),
        used_pct,
        growth_mib_per_day: slope_per_day.max(0.0) as f32,
        days_until_95pct,
        severity,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BtrfsErrorStats {
    pub write_io_errs: u64,
    pub read_io_errs: u64,
    pub flush_io_errs: u64,
    pub corruption_errs: u64,
    pub generation_errs: u64,
}

impl BtrfsErrorStats {
    pub fn total_errors(&self) -> u64 {
        self.write_io_errs
            + self.read_io_errs
            + self.flush_io_errs
            + self.corruption_errs
            + self.generation_errs
    }
}

/// Parses `btrfs device stats /persist` output into structured error counters.
pub fn parse_btrfs_dev_stats(raw: &str) -> BtrfsErrorStats {
    let mut stats = BtrfsErrorStats::default();
    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let Some(val) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        if key.ends_with(".write_io_errs") {
            stats.write_io_errs += val;
        } else if key.ends_with(".read_io_errs") {
            stats.read_io_errs += val;
        } else if key.ends_with(".flush_io_errs") {
            stats.flush_io_errs += val;
        } else if key.ends_with(".corruption_errs") {
            stats.corruption_errs += val;
        } else if key.ends_with(".generation_errs") {
            stats.generation_errs += val;
        }
    }
    stats
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSmartHealth {
    pub device: String,
    pub model: String,
    pub healthy: bool,
    pub temperature_c: Option<f32>,
    pub percentage_used: Option<u8>,
    pub media_errors: u64,
}

/// Parses `smartctl -H -A -j /dev/...` JSON output into structured drive health.
pub fn parse_smartctl_json(device: &str, raw: &str) -> Option<DiskSmartHealth> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let model = v
        .get("model_name")
        .and_then(|x| x.as_str())
        .unwrap_or("Unknown Disk")
        .to_string();
    let healthy = v
        .get("smart_status")
        .and_then(|s| s.get("passed"))
        .and_then(|b| b.as_bool())
        .unwrap_or(true);
    let temp = v
        .get("temperature")
        .and_then(|t| t.get("current"))
        .and_then(|n| n.as_f64())
        .map(|f| f as f32);
    let nvme = v.get("nvme_smart_health_information_log");
    let pct_used = nvme
        .and_then(|n| n.get("percentage_used"))
        .and_then(|p| p.as_u64())
        .map(|u| u.min(100) as u8);
    let media_errors = nvme
        .and_then(|n| n.get("media_errors"))
        .and_then(|e| e.as_u64())
        .unwrap_or(0);
    Some(DiskSmartHealth {
        device: device.to_string(),
        model,
        healthy: healthy && media_errors == 0 && pct_used.unwrap_or(0) < 95,
        temperature_c: temp,
        percentage_used: pct_used,
        media_errors,
    })
}

/// Zero-subprocess NVMe controller model & hwmon temperature discovery via `/sys/class/nvme`.
pub fn read_nvme_sysfs_health() -> Vec<DiskSmartHealth> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/nvme") else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let model = fs::read_to_string(path.join("model"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "NVMe Drive".into());
        let mut temp_c = None;
        if let Ok(subs) = fs::read_dir(&path) {
            for sub in subs.flatten() {
                let sname = sub.file_name().to_string_lossy().to_string();
                if sname.starts_with("hwmon") {
                    if let Ok(raw) = fs::read_to_string(sub.path().join("temp1_input")) {
                        if let Ok(mc) = raw.trim().parse::<f32>() {
                            temp_c = Some(mc / 1000.0);
                            break;
                        }
                    }
                }
            }
        }
        let healthy = temp_c.is_none_or(|t| t < 75.0);
        out.push(DiskSmartHealth {
            device: format!("/dev/{}", name),
            model,
            healthy,
            temperature_c: temp_c,
            percentage_used: None,
            media_errors: 0,
        });
    }
    out.sort_by(|a, b| a.device.cmp(&b.device));
    out
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageIntelligenceReport {
    pub forecasts: Vec<MountForecast>,
    pub disks: Vec<DiskSmartHealth>,
    pub btrfs_errors: BtrfsErrorStats,
    pub snapshot_count: usize,
    pub newest_snapshot_age_hours: Option<u64>,
    pub snapshot_sla_ok: bool,
}

// ── Runtime Security Integrity & Threat Correlation ─────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityFinding {
    pub target: String,
    pub severity: EventSeverity,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityBaseline {
    pub digests: HashMap<String, String>,
}

/// Computes SHA-256 of a file opened strictly with `OFlags::NOFOLLOW` (rejecting symlinks).
pub fn hash_file_nofollow(path: &Path) -> Result<String, String> {
    let mut f = OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW_FLAG)
        .open(path)
        .map_err(|e| format!("failed to open {}: {}", path.display(), e))?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)
        .map_err(|e| format!("failed to read {}: {}", path.display(), e))?;
    Ok(sha256_hex(&buf))
}

/// Compares critical files against the boot-time SHA-256 baseline, populating missing entries
/// on first run and reporting `Critical` drift if a tracked file changes unexpectedly.
pub fn check_integrity_baseline(
    targets: &[&Path],
    baseline: &mut IntegrityBaseline,
) -> Vec<IntegrityFinding> {
    let mut findings = Vec::new();
    for path in targets {
        if !path.exists() {
            continue;
        }
        let key = path.display().to_string();
        let digest = match fs::read(path) {
            Ok(bytes) => sha256_hex(&bytes),
            Err(e) => {
                findings.push(IntegrityFinding {
                    target: key,
                    severity: EventSeverity::Warn,
                    detail: format!("Unable to read tracked file: {}", e),
                });
                continue;
            }
        };
        if let Some(expected) = baseline.digests.get(&key) {
            if expected != &digest {
                findings.push(IntegrityFinding {
                    target: key.clone(),
                    severity: EventSeverity::Critical,
                    detail: format!(
                        "SHA-256 integrity drift detected (expected {}.., got {}..)",
                        &expected[..12.min(expected.len())],
                        &digest[..12.min(digest.len())]
                    ),
                });
            }
        } else {
            baseline.digests.insert(key, digest);
        }
    }
    findings
}

/// Audits `/persist/secrets` directory & `*.passwd` file permissions and symlink hygiene.
pub fn verify_secrets_permissions_in(secrets_dir: &Path) -> Vec<IntegrityFinding> {
    let mut findings = Vec::new();
    let Ok(meta) = fs::symlink_metadata(secrets_dir) else {
        return findings;
    };
    if meta.file_type().is_symlink() {
        findings.push(IntegrityFinding {
            target: secrets_dir.display().to_string(),
            severity: EventSeverity::Critical,
            detail: "Secrets directory is a symlink (forbidden)".into(),
        });
        return findings;
    }
    let dir_mode = meta.permissions().mode() & 0o7777;
    if dir_mode != 0o700 {
        findings.push(IntegrityFinding {
            target: secrets_dir.display().to_string(),
            severity: EventSeverity::Critical,
            detail: format!("Secrets directory mode is {:04o} (expected 0700)", dir_mode),
        });
    }
    if let Ok(entries) = fs::read_dir(secrets_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(em) = fs::symlink_metadata(&p) else {
                continue;
            };
            if em.file_type().is_symlink() {
                findings.push(IntegrityFinding {
                    target: p.display().to_string(),
                    severity: EventSeverity::Critical,
                    detail: "Secret entry is a symlink (forbidden)".into(),
                });
                continue;
            }
            let mode = em.permissions().mode() & 0o7777;
            if p.extension().and_then(|e| e.to_str()) == Some("passwd") && mode != 0o600 {
                findings.push(IntegrityFinding {
                    target: p.display().to_string(),
                    severity: EventSeverity::Critical,
                    detail: format!(
                        "Password hash file mode is {:04o} (uid={}, expected 0600)",
                        mode,
                        em.uid()
                    ),
                });
            }
        }
    }
    findings
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreatCorrelation {
    pub rule_id: String,
    pub severity: EventSeverity,
    pub count: usize,
    pub summary: String,
}

/// Correlates security-relevant log lines (SSH auth failures, `strata_secrets` audit hits,
/// `strata_priv_exec` privilege helper spikes) into actionable scored alerts.
pub fn correlate_security_log_lines(lines: &[String]) -> Vec<ThreatCorrelation> {
    let mut ssh_fails = 0usize;
    let mut secret_writes = 0usize;
    let mut priv_execs = 0usize;

    for line in lines {
        if line.contains("Failed password") || line.contains("Invalid user") {
            ssh_fails += 1;
        }
        if line.contains("key=\"strata_secrets\"") || line.contains("key=strata_secrets") {
            secret_writes += 1;
        }
        if line.contains("key=\"strata_priv_exec\"") || line.contains("key=strata_priv_exec") {
            priv_execs += 1;
        }
    }

    let mut alerts = Vec::new();
    if ssh_fails >= 5 {
        alerts.push(ThreatCorrelation {
            rule_id: "ssh_auth_burst".into(),
            severity: if ssh_fails >= 15 {
                EventSeverity::Critical
            } else {
                EventSeverity::Warn
            },
            count: ssh_fails,
            summary: format!(
                "{} failed SSH authentication attempts in recent window",
                ssh_fails
            ),
        });
    }
    if secret_writes >= 3 {
        alerts.push(ThreatCorrelation {
            rule_id: "secrets_audit_burst".into(),
            severity: EventSeverity::Warn,
            count: secret_writes,
            summary: format!(
                "{} auditd writes to /persist/secrets detected",
                secret_writes
            ),
        });
    }
    if priv_execs >= 10 {
        alerts.push(ThreatCorrelation {
            rule_id: "priv_helper_burst".into(),
            severity: EventSeverity::Warn,
            count: priv_execs,
            summary: format!(
                "{} strata-priv-helper privileged invocations in recent window",
                priv_execs
            ),
        });
    }
    alerts
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityIntelligenceReport {
    pub integrity_findings: Vec<IntegrityFinding>,
    pub threats: Vec<ThreatCorrelation>,
    pub baseline_tracked_files: usize,
}

// ── Adaptive Thermal & PSI Workload Management ──────────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThermalZoneReading {
    pub zone: String,
    pub sensor_type: String,
    pub temp_c: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThermalTelemetry {
    pub zones: Vec<ThermalZoneReading>,
    pub peak_temp_c: Option<f32>,
    pub ac_online: Option<bool>,
}

pub fn read_thermal_telemetry() -> ThermalTelemetry {
    let mut zones = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/class/thermal") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("thermal_zone") {
                continue;
            }
            let path = entry.path();
            let sensor_type = fs::read_to_string(path.join("type"))
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| name.clone());
            if let Ok(raw) = fs::read_to_string(path.join("temp")) {
                if let Ok(mc) = raw.trim().parse::<f32>() {
                    let temp_c = mc / 1000.0;
                    if (-20.0..=150.0).contains(&temp_c) {
                        zones.push(ThermalZoneReading {
                            zone: name,
                            sensor_type,
                            temp_c,
                        });
                    }
                }
            }
        }
    }
    zones.sort_by(|a, b| a.zone.cmp(&b.zone));
    let peak_temp_c = zones.iter().map(|z| z.temp_c).reduce(f32::max);
    let ac_online = is_ac_mains_online(Path::new("/sys/class/power_supply"));
    ThermalTelemetry {
        zones,
        peak_temp_c,
        ac_online,
    }
}

pub fn is_ac_mains_online(power_dir: &Path) -> Option<bool> {
    let entries = fs::read_dir(power_dir).ok()?;
    let mut found_mains = false;
    for entry in entries.flatten() {
        let p = entry.path();
        let kind = fs::read_to_string(p.join("type"))
            .unwrap_or_default()
            .trim()
            .to_string();
        if kind == "Mains" {
            found_mains = true;
            if fs::read_to_string(p.join("online"))
                .unwrap_or_default()
                .trim()
                == "1"
            {
                return Some(true);
            }
        }
    }
    found_mains.then_some(false)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkloadClass {
    Idle,
    Interactive,
    ComputeBurst,
    MemoryPressure,
    ThermalGuard,
}

impl WorkloadClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Interactive => "interactive",
            Self::ComputeBurst => "compute-burst",
            Self::MemoryPressure => "memory-pressure",
            Self::ThermalGuard => "thermal-guard",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdaptivePerformanceReport {
    pub workload: WorkloadClass,
    pub recommended_power_profile: String,
    pub peak_temp_c: Option<f32>,
    pub ac_online: Option<bool>,
    pub adaptive_enabled: bool,
    pub thermal_guard_c: i64,
    pub reason: String,
}

/// Classifies live workload from PSI, load average, thermal sensors, and AC power state,
/// recommending a safe power profile with thermal-guard priority.
pub fn classify_workload_and_power(
    psi: &PsiTelemetry,
    load1: f32,
    thermal: &ThermalTelemetry,
    adaptive_enabled: bool,
    thermal_guard_c: i64,
) -> AdaptivePerformanceReport {
    let guard_f = thermal_guard_c as f32;
    if let Some(temp) = thermal.peak_temp_c {
        if temp >= guard_f {
            return AdaptivePerformanceReport {
                workload: WorkloadClass::ThermalGuard,
                recommended_power_profile: "power-saver".into(),
                peak_temp_c: thermal.peak_temp_c,
                ac_online: thermal.ac_online,
                adaptive_enabled,
                thermal_guard_c,
                reason: format!(
                    "Peak thermal {:.1}°C >= guard {}°C — throttling to power-saver",
                    temp, thermal_guard_c
                ),
            };
        }
    }

    if psi.available && psi.memory_some.avg10 >= 15.0 {
        return AdaptivePerformanceReport {
            workload: WorkloadClass::MemoryPressure,
            recommended_power_profile: "balanced".into(),
            peak_temp_c: thermal.peak_temp_c,
            ac_online: thermal.ac_online,
            adaptive_enabled,
            thermal_guard_c,
            reason: format!(
                "Elevated memory PSI stall ({:.1}% avg10) — holding balanced policy",
                psi.memory_some.avg10
            ),
        };
    }

    let on_ac = thermal.ac_online.unwrap_or(true);
    if (psi.available && psi.cpu_some.avg10 >= 20.0) || load1 >= 2.5 {
        let profile = if on_ac { "performance" } else { "balanced" };
        return AdaptivePerformanceReport {
            workload: WorkloadClass::ComputeBurst,
            recommended_power_profile: profile.into(),
            peak_temp_c: thermal.peak_temp_c,
            ac_online: thermal.ac_online,
            adaptive_enabled,
            thermal_guard_c,
            reason: format!(
                "Sustained compute demand (load1={:.2}, CPU PSI={:.1}%, AC={})",
                load1, psi.cpu_some.avg10, on_ac
            ),
        };
    }

    if load1 >= 0.4 || (psi.available && psi.cpu_some.avg10 >= 2.0) {
        return AdaptivePerformanceReport {
            workload: WorkloadClass::Interactive,
            recommended_power_profile: if on_ac { "balanced" } else { "power-saver" }.into(),
            peak_temp_c: thermal.peak_temp_c,
            ac_online: thermal.ac_online,
            adaptive_enabled,
            thermal_guard_c,
            reason: format!("Normal interactive workload (load1={:.2})", load1),
        };
    }

    AdaptivePerformanceReport {
        workload: WorkloadClass::Idle,
        recommended_power_profile: if on_ac { "balanced" } else { "power-saver" }.into(),
        peak_temp_c: thermal.peak_temp_c,
        ac_online: thermal.ac_online,
        adaptive_enabled,
        thermal_guard_c,
        reason: "Low system utilization".into(),
    }
}

// ── Network Intelligence & Connectivity Watchdog ────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NetworkHealthKind {
    Healthy,
    OfflineNoCarrier,
    DegradedGateway,
    DegradedDns,
}

impl NetworkHealthKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::OfflineNoCarrier => "offline-no-carrier",
            Self::DegradedGateway => "degraded-gateway",
            Self::DegradedDns => "degraded-dns",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkWatchdogReport {
    pub state: NetworkHealthKind,
    pub active_interfaces: usize,
    pub has_default_route: bool,
    pub nameserver_count: usize,
    pub dns_latency_ms: Option<u64>,
    pub detail: String,
}

/// Checks `/proc/net/route` format for an IPv4 default gateway (`Destination == 00000000`).
pub fn has_default_ipv4_route(proc_net_route: &str) -> bool {
    proc_net_route.lines().skip(1).any(|line| {
        let mut cols = line.split_whitespace();
        let _iface = cols.next();
        let dest = cols.next();
        let _gw = cols.next();
        let flags = cols
            .next()
            .and_then(|f| u32::from_str_radix(f, 16).ok())
            .unwrap_or(0);
        dest == Some("00000000") && (flags & 0x1) != 0
    })
}

/// Counts configured nameservers in `/etc/resolv.conf`.
pub fn count_resolv_nameservers(resolv_conf: &str) -> usize {
    resolv_conf
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("nameserver "))
        .count()
}

pub fn evaluate_network_health(
    active_interfaces: usize,
    has_default_route: bool,
    nameserver_count: usize,
    dns_ok: Option<bool>,
    dns_latency_ms: Option<u64>,
) -> NetworkWatchdogReport {
    if active_interfaces == 0 {
        return NetworkWatchdogReport {
            state: NetworkHealthKind::OfflineNoCarrier,
            active_interfaces,
            has_default_route,
            nameserver_count,
            dns_latency_ms: None,
            detail: "No non-loopback network interface is UP (offline / airplane mode)".into(),
        };
    }
    if !has_default_route {
        return NetworkWatchdogReport {
            state: NetworkHealthKind::DegradedGateway,
            active_interfaces,
            has_default_route,
            nameserver_count,
            dns_latency_ms: None,
            detail: format!(
                "{} interface(s) UP but no default gateway route present",
                active_interfaces
            ),
        };
    }
    if nameserver_count == 0 || dns_ok == Some(false) {
        return NetworkWatchdogReport {
            state: NetworkHealthKind::DegradedDns,
            active_interfaces,
            has_default_route,
            nameserver_count,
            dns_latency_ms,
            detail: if nameserver_count == 0 {
                "Default route active but /etc/resolv.conf has zero nameservers".into()
            } else {
                "Default route active but local DNS resolution probe failed".into()
            },
        };
    }
    NetworkWatchdogReport {
        state: NetworkHealthKind::Healthy,
        active_interfaces,
        has_default_route,
        nameserver_count,
        dns_latency_ms,
        detail: match dns_latency_ms {
            Some(ms) => format!(
                "{} active link(s), default route OK, {} resolver(s) ({} ms)",
                active_interfaces, nameserver_count, ms
            ),
            None => format!(
                "{} active link(s), default route OK, {} resolver(s)",
                active_interfaces, nameserver_count
            ),
        },
    }
}

// ── Unified Live Health Snapshot ────────────────────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthSnapshot {
    pub epoch_secs: u64,
    pub timestamp_utc: String,
    pub health_score: u8,
    pub sample: TelemetrySample,
    pub anomalies: Vec<AnomalyFinding>,
    pub storage: StorageIntelligenceReport,
    pub security: SecurityIntelligenceReport,
    pub performance: AdaptivePerformanceReport,
    pub network: NetworkWatchdogReport,
    pub self_heal_policy: SelfHealPolicy,
    pub quarantined_units: Vec<String>,
    pub recent_actions: Vec<String>,
}

/// Computes a bounded 0..100 composite system health score from all intelligence domains.
pub fn compute_health_score(
    anomalies: &[AnomalyFinding],
    storage: &StorageIntelligenceReport,
    security: &SecurityIntelligenceReport,
    network: &NetworkWatchdogReport,
    quarantined_units: &[String],
    failed_units_count: usize,
) -> u8 {
    let mut score: i32 = 100;
    for a in anomalies {
        score -= match a.severity {
            EventSeverity::Critical => 18,
            EventSeverity::Warn => 8,
            EventSeverity::Info => 0,
        };
    }
    for f in &storage.forecasts {
        score -= match f.severity {
            EventSeverity::Critical => 20,
            EventSeverity::Warn => 8,
            EventSeverity::Info => 0,
        };
    }
    if storage.btrfs_errors.total_errors() > 0 {
        score -= 25;
    }
    for d in &storage.disks {
        if !d.healthy {
            score -= 20;
        }
    }
    for f in &security.integrity_findings {
        score -= match f.severity {
            EventSeverity::Critical => 25,
            EventSeverity::Warn => 10,
            EventSeverity::Info => 0,
        };
    }
    for t in &security.threats {
        score -= match t.severity {
            EventSeverity::Critical => 15,
            EventSeverity::Warn => 6,
            EventSeverity::Info => 0,
        };
    }
    match network.state {
        NetworkHealthKind::DegradedDns | NetworkHealthKind::DegradedGateway => score -= 12,
        NetworkHealthKind::Healthy | NetworkHealthKind::OfflineNoCarrier => {}
    }
    score -= (failed_units_count as i32 * 8).min(24);
    score -= (quarantined_units.len() as i32 * 15).min(30);
    score.clamp(0, 100) as u8
}

/// Collects a single point-in-time `TelemetrySample` using zero-subprocess `/proc`, `/sys`, and `statvfs`.
pub fn collect_telemetry_sample(
    epoch_secs: u64,
    persist_root: &Path,
    failed_units_count: usize,
) -> (TelemetrySample, PsiTelemetry, ThermalTelemetry) {
    let mem = read_memory_telemetry();
    let load = read_system_load_telemetry();
    let psi = read_psi_telemetry();
    let thermal = read_thermal_telemetry();

    let root_u = read_mount_usage(Path::new("/"));
    let persist_u = read_mount_usage(persist_root);
    let nix_u = read_mount_usage(Path::new("/nix"));

    let mem_used_pct = (mem.used_mib * 100)
        .checked_div(mem.total_mib)
        .unwrap_or(0)
        .min(100) as u8;
    let swap_used_pct = (mem.swap_used_mib * 100)
        .checked_div(mem.swap_total_mib)
        .unwrap_or(0)
        .min(100) as u8;

    let sample = TelemetrySample {
        epoch_secs,
        timestamp_utc: format_unix_timestamp_utc(epoch_secs),
        load1: load.load1.parse::<f32>().unwrap_or(0.0),
        mem_used_pct,
        swap_used_pct,
        root_used_pct: root_u.map(|m| m.used_percent).unwrap_or(0),
        persist_used_mib: persist_u
            .as_ref()
            .map(|m| (m.used_gib * 1024.0) as u64)
            .unwrap_or(0),
        persist_total_mib: persist_u
            .as_ref()
            .map(|m| (m.total_gib * 1024.0) as u64)
            .unwrap_or(0),
        nix_used_mib: nix_u
            .as_ref()
            .map(|m| (m.used_gib * 1024.0) as u64)
            .unwrap_or(0),
        nix_total_mib: nix_u
            .as_ref()
            .map(|m| (m.total_gib * 1024.0) as u64)
            .unwrap_or(0),
        psi_cpu_avg10: psi.cpu_some.avg10,
        psi_mem_avg10: psi.memory_some.avg10,
        psi_io_avg10: psi.io_some.avg10,
        peak_temp_c: thermal.peak_temp_c,
        failed_units_count,
    };

    (sample, psi, thermal)
}

/// Counts non-loopback network interfaces currently in `operstate == "up"`.
pub fn count_active_network_interfaces() -> usize {
    read_network_interfaces()
        .into_iter()
        .filter(|n| n.operstate == "up")
        .count()
}

pub fn read_health_snapshot_from(path: &Path) -> Option<HealthSnapshot> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<HealthSnapshot>(&raw).ok()
}

pub fn read_health_snapshot() -> Option<HealthSnapshot> {
    read_health_snapshot_from(Path::new(HEALTH_SNAPSHOT_PATH))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::PsiMetric;

    #[test]
    fn test_circuit_breaker_allowlist_cooldown_and_quarantine() {
        let policy = SelfHealPolicy {
            enable: true,
            mode: SelfHealMode::Safe,
            interval_secs: 60,
            cooldown_secs: 300,
            max_retries_per_hour: 2,
        };
        let mut state = SelfHealState::default();

        // Non-allowlisted unit is always rejected
        assert_eq!(
            evaluate_unit_recovery("systemd-journald.service", 1000, &policy, &mut state),
            HealDecision::RejectedNotAllowlisted {
                unit: "systemd-journald.service".into()
            }
        );

        // Observe mode never restarts
        let obs = SelfHealPolicy {
            mode: SelfHealMode::Observe,
            ..policy.clone()
        };
        assert_eq!(
            evaluate_unit_recovery("chronyd.service", 1000, &obs, &mut state),
            HealDecision::ObserveOnly {
                unit: "chronyd.service".into()
            }
        );

        // Attempt 1 succeeds
        assert_eq!(
            evaluate_unit_recovery("chronyd.service", 1000, &policy, &mut state),
            HealDecision::ExecuteRestart {
                unit: "chronyd.service".into(),
                attempt_in_window: 1
            }
        );
        // Within cooldown -> skipped
        assert_eq!(
            evaluate_unit_recovery("chronyd.service", 1120, &policy, &mut state),
            HealDecision::SkippedCooldown {
                unit: "chronyd.service".into(),
                remaining_secs: 180
            }
        );
        // After cooldown -> attempt 2 succeeds
        assert_eq!(
            evaluate_unit_recovery("chronyd.service", 1400, &policy, &mut state),
            HealDecision::ExecuteRestart {
                unit: "chronyd.service".into(),
                attempt_in_window: 2
            }
        );
        // Exceeds hourly budget -> quarantined
        assert_eq!(
            evaluate_unit_recovery("chronyd.service", 1800, &policy, &mut state),
            HealDecision::Quarantined {
                unit: "chronyd.service".into(),
                attempts_in_hour: 2
            }
        );
        assert!(state.units["chronyd.service"].quarantined);

        // After rolling 1h window expires -> quarantine lifts
        assert_eq!(
            evaluate_unit_recovery("chronyd.service", 5500, &policy, &mut state),
            HealDecision::ExecuteRestart {
                unit: "chronyd.service".into(),
                attempt_in_window: 1
            }
        );
        assert!(!state.units["chronyd.service"].quarantined);
    }

    #[test]
    fn test_storage_exhaustion_linear_regression_and_parsers() {
        // 100 GiB (102400 MiB) disk growing at 5120 MiB/day starting at 80000 MiB -> ~3.37 days to 95% (97280 MiB)
        let samples = vec![(0, 70_000), (86_400, 75_120), (172_800, 80_240)];
        let fc = forecast_mount_exhaustion_days("/persist", &samples, 102_400);
        assert!((fc.growth_mib_per_day - 5120.0).abs() < 5.0);
        let days = fc.days_until_95pct.expect("positive growth forecasts days");
        assert!(days > 3.0 && days < 3.7, "unexpected days={}", days);
        assert_eq!(fc.severity, EventSeverity::Warn);

        let btrfs_raw = "[/dev/mapper/cryptstrata].write_io_errs    0\n[/dev/mapper/cryptstrata].read_io_errs     2\n[/dev/mapper/cryptstrata].flush_io_errs    0\n[/dev/mapper/cryptstrata].corruption_errs  1\n[/dev/mapper/cryptstrata].generation_errs  0\n";
        let bs = parse_btrfs_dev_stats(btrfs_raw);
        assert_eq!(bs.read_io_errs, 2);
        assert_eq!(bs.corruption_errs, 1);
        assert_eq!(bs.total_errors(), 3);

        let smart_raw = r#"{"model_name":"Samsung 990 PRO","smart_status":{"passed":true},"temperature":{"current":41},"nvme_smart_health_information_log":{"percentage_used":4,"media_errors":0}}"#;
        let sh = parse_smartctl_json("/dev/nvme0n1", smart_raw).unwrap();
        assert!(sh.healthy);
        assert_eq!(sh.model, "Samsung 990 PRO");
        assert_eq!(sh.percentage_used, Some(4));
        assert_eq!(sh.temperature_c, Some(41.0));
    }

    #[test]
    fn test_security_integrity_baseline_secrets_and_threat_correlation() {
        let dir = std::env::temp_dir().join(format!("strata-intel-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let secrets = dir.join("secrets");
        fs::create_dir_all(&secrets).unwrap();
        fs::set_permissions(&secrets, fs::Permissions::from_mode(0o755)).unwrap();
        let pw = secrets.join("alice.passwd");
        fs::write(&pw, "$y$j9T$salt$hash\n").unwrap();
        fs::set_permissions(&pw, fs::Permissions::from_mode(0o644)).unwrap();

        let sec_findings = verify_secrets_permissions_in(&secrets);
        assert_eq!(sec_findings.len(), 2);

        let tracked = dir.join("policy.xml");
        fs::write(&tracked, "<policy>v1</policy>").unwrap();
        let mut baseline = IntegrityBaseline::default();
        assert!(check_integrity_baseline(&[tracked.as_path()], &mut baseline).is_empty());
        fs::write(&tracked, "<policy>TAMPERED</policy>").unwrap();
        let drift = check_integrity_baseline(&[tracked.as_path()], &mut baseline);
        assert_eq!(drift.len(), 1);
        assert_eq!(drift[0].severity, EventSeverity::Critical);

        let logs: Vec<String> = (0..6)
            .map(|i| format!("sshd[100]: Failed password for user from 10.0.0.{}", i))
            .chain((0..3).map(|_| "audit: type=SYSCALL key=\"strata_secrets\"".into()))
            .collect();
        let threats = correlate_security_log_lines(&logs);
        assert_eq!(threats.len(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_adaptive_workload_network_anomalies_and_ring_buffer() {
        let psi = PsiTelemetry {
            available: true,
            cpu_some: PsiMetric {
                avg10: 25.0,
                avg60: 15.0,
                avg300: 5.0,
                total_us: 1000,
            },
            ..Default::default()
        };
        let cool_ac = ThermalTelemetry {
            zones: Vec::new(),
            peak_temp_c: Some(58.0),
            ac_online: Some(true),
        };
        let burst = classify_workload_and_power(&psi, 3.2, &cool_ac, true, 85);
        assert_eq!(burst.workload, WorkloadClass::ComputeBurst);
        assert_eq!(burst.recommended_power_profile, "performance");

        let hot = ThermalTelemetry {
            zones: Vec::new(),
            peak_temp_c: Some(89.0),
            ac_online: Some(true),
        };
        let guard = classify_workload_and_power(&psi, 3.2, &hot, true, 85);
        assert_eq!(guard.workload, WorkloadClass::ThermalGuard);
        assert_eq!(guard.recommended_power_profile, "power-saver");

        // Network health classification
        let route_ok = "Iface\tDestination\tGateway\tFlags\neth0\t00000000\t0102A8C0\t0003\n";
        assert!(has_default_ipv4_route(route_ok));
        assert_eq!(
            count_resolv_nameservers("# comment\nnameserver 1.1.1.1\nnameserver 9.9.9.9\n"),
            2
        );
        assert_eq!(
            evaluate_network_health(0, false, 0, None, None).state,
            NetworkHealthKind::OfflineNoCarrier
        );
        assert_eq!(
            evaluate_network_health(1, true, 2, Some(false), None).state,
            NetworkHealthKind::DegradedDns
        );
        assert_eq!(
            evaluate_network_health(1, true, 2, Some(true), Some(12)).state,
            NetworkHealthKind::Healthy
        );

        // Ring buffer capping
        let ring = std::env::temp_dir().join(format!("strata-ring-{}.jsonl", std::process::id()));
        let _ = fs::remove_file(&ring);
        for i in 0..5u64 {
            let ev = HealthEvent::new(
                i,
                EventDomain::SelfHeal,
                EventSeverity::Info,
                "t",
                "ok",
                None,
            );
            append_ring_jsonl(&ring, &ev, 3).unwrap();
        }
        let read: Vec<HealthEvent> = read_ring_jsonl(&ring, 10);
        assert_eq!(read.len(), 3);
        assert_eq!(read[0].epoch_secs, 2);
        assert_eq!(read[2].epoch_secs, 4);
        let _ = fs::remove_file(&ring);

        // Anomaly detection
        let mut hist = Vec::new();
        for i in 0..6u64 {
            hist.push(TelemetrySample {
                epoch_secs: i * 60,
                mem_used_pct: 40,
                psi_mem_avg10: 1.0,
                load1: 0.5,
                peak_temp_c: Some(50.0),
                ..Default::default()
            });
        }
        let spike = TelemetrySample {
            epoch_secs: 600,
            mem_used_pct: 94,
            psi_mem_avg10: 42.0,
            load1: 6.5,
            peak_temp_c: Some(90.0),
            ..Default::default()
        };
        let anomalies = detect_anomalies(&hist, &spike, 85.0);
        assert!(anomalies.len() >= 4);
    }
}
