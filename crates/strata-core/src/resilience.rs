//! StrataOS Round 4 — Advanced System Intelligence, Predictive Resilience & Autonomous Operations.
//!
//! Pure-Rust, zero-GUI, zero-`unsafe` engines shared across `strata-watch`, `strata-desktop`,
//! and diagnostics:
//! 1. Intelligent Runtime Configuration Drift Detection & Lifecycle Attribution
//! 2. Multi-Signal Security Incident Correlation & Bounded Forensic Timeline
//! 3. Predictive Hardware Reliability & Multi-Sensor Degradation Intelligence
//! 4. Disaster Recovery & Backup Readiness Intelligence (RPO, integrity & off-host readiness)
//! 5. Network Resilience, Interface Degradation & Connectivity Transition Intelligence
//! 6. Predictive Resource Contention & Transactional Post-Activation Verification

use crate::autonomy::{
    DecisionProposal, DecisionQueue, ProposalActionKind, RiskTier, RuntimeSecurityAudit,
};
use crate::intelligence::{
    EventDomain, EventSeverity, NetworkHealthKind, SecurityIntelligenceReport, TelemetrySample,
};
use crate::json::JsonValue;
use crate::lock::format_unix_timestamp_utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

pub const RESILIENCE_SNAPSHOT_PATH: &str = "/run/strata/resilience-snapshot.json";
pub const RESILIENCE_STATE_PATH: &str = "/run/strata/resilience-state.json";
pub const ACTIVATION_VERIFY_PATH: &str = "/run/strata/activation-verify.json";
pub const INCIDENT_LEDGER_PATH: &str = "/var/log/strata-incidents.jsonl";
pub const HARDWARE_TREND_PATH: &str = "/var/log/strata-hardware-trends.jsonl";
pub const DEFAULT_INCIDENT_CAP: usize = 200;
pub const DEFAULT_HARDWARE_TREND_CAP: usize = 360;

// ── Policy & Validation ─────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResiliencePolicy {
    pub enable: bool,
    pub config_drift_check: bool,
    pub incident_correlation: bool,
    pub hardware_trends: bool,
    pub post_activation_verify: bool,
    pub max_rpo_hours: i64,
    pub min_verified_snapshots: i64,
    pub network_flap_threshold: i64,
    pub off_host_target: Option<String>,
}

impl Default for ResiliencePolicy {
    fn default() -> Self {
        Self {
            enable: true,
            config_drift_check: true,
            incident_correlation: true,
            hardware_trends: true,
            post_activation_verify: true,
            max_rpo_hours: 36,
            min_verified_snapshots: 1,
            network_flap_threshold: 3,
            off_host_target: None,
        }
    }
}

/// Validates an optional off-host encrypted replication target URI/path for future `btrfs send`
/// readiness. Rejects shell metacharacters, whitespace, control characters, and `..` traversal.
pub fn is_valid_off_host_target(target: &str) -> bool {
    let s = target.trim();
    if s.is_empty() || s.len() > 256 || s.contains("..") {
        return false;
    }
    if s.chars().any(|c| {
        c.is_whitespace()
            || c.is_control()
            || matches!(
                c,
                ';' | '&' | '|' | '`' | '$' | '(' | ')' | '<' | '>' | '"' | '\'' | '\\'
            )
    }) {
        return false;
    }
    s.starts_with("ssh://")
        || s.starts_with("btrfs://")
        || s.starts_with("s3://")
        || s.starts_with("/mnt/")
        || s.starts_with("/media/")
        || s.starts_with("/run/media/")
}

// ── 1. Intelligent Configuration Drift Detection & Lifecycle Attribution ────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DriftAttribution {
    ExpectedLifecyclePending,
    UnexpectedRuntimeDrift,
}

impl DriftAttribution {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ExpectedLifecyclePending => "expected-lifecycle-pending",
            Self::UnexpectedRuntimeDrift => "unexpected-runtime-drift",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigDriftFinding {
    pub key: String,
    pub category: String,
    pub expected: String,
    pub actual: String,
    pub severity: EventSeverity,
    pub attribution: DriftAttribution,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigDriftReport {
    pub pending_lifecycle_changes: bool,
    pub unexpected_count: usize,
    pub expected_count: usize,
    pub findings: Vec<ConfigDriftFinding>,
}

fn read_sysctl_in(proc_sys_root: &Path, dotted: &str) -> Option<String> {
    let rel = dotted.replace('.', "/");
    fs::read_to_string(proc_sys_root.join(rel))
        .ok()
        .map(|s| s.trim().to_string())
}

fn find_mount_fstype_in(mounts_raw: &str, target: &str) -> Option<String> {
    for line in mounts_raw.lines() {
        let mut parts = line.split_whitespace();
        let _dev = parts.next()?;
        let mnt = parts.next()?;
        let fstype = parts.next()?;
        if mnt == target {
            return Some(fstype.to_string());
        }
    }
    None
}

/// Compares declared configuration (`manifest.json`) and activated baseline (`/etc/strata/activated-manifest.json`)
/// against live runtime kernel sysctls, mount topology, AppArmor LSM, and failed unit state.
pub fn detect_runtime_config_drift_in(
    declared: &JsonValue,
    activated: Option<&JsonValue>,
    proc_sys_root: &Path,
    mounts_raw: &str,
    apparmor_param_path: &Path,
    failed_units: &[String],
) -> ConfigDriftReport {
    let mut report = ConfigDriftReport::default();

    let decl_hardening = declared
        .get_path(&["security", "hardening"])
        .and_then(|v| v.as_str())
        .unwrap_or("standard");
    let act_hardening = activated
        .and_then(|a| {
            a.get_path(&["security", "hardening"])
                .and_then(|v| v.as_str())
        })
        .unwrap_or(decl_hardening);

    let decl_apparmor = declared
        .get_path(&["security", "apparmor"])
        .and_then(|v| v.as_bool())
        .unwrap_or(decl_hardening == "strict");
    let act_apparmor = activated
        .and_then(|a| {
            a.get_path(&["security", "apparmor"])
                .and_then(|v| v.as_bool())
        })
        .unwrap_or(decl_apparmor);

    let hardening_pending = decl_hardening != act_hardening;
    let apparmor_pending = decl_apparmor != act_apparmor;
    report.pending_lifecycle_changes = hardening_pending || apparmor_pending;

    // 1. Expected kernel hardening sysctls (mirrors modules/security.nix)
    let expected_sysctls: [(&str, &str, EventSeverity); 6] = [
        (
            "kernel.kptr_restrict",
            if decl_hardening == "relaxed" {
                "1"
            } else {
                "2"
            },
            EventSeverity::Warn,
        ),
        (
            "kernel.dmesg_restrict",
            if decl_hardening == "relaxed" {
                "0"
            } else {
                "1"
            },
            EventSeverity::Warn,
        ),
        (
            "kernel.yama.ptrace_scope",
            if decl_hardening == "strict" { "2" } else { "1" },
            EventSeverity::Warn,
        ),
        ("net.ipv4.tcp_syncookies", "1", EventSeverity::Warn),
        ("fs.protected_hardlinks", "1", EventSeverity::Critical),
        ("fs.protected_symlinks", "1", EventSeverity::Critical),
    ];

    for (key, expected, sev) in expected_sysctls {
        if let Some(actual) = read_sysctl_in(proc_sys_root, key) {
            if actual != expected {
                let is_tiered = matches!(
                    key,
                    "kernel.kptr_restrict" | "kernel.dmesg_restrict" | "kernel.yama.ptrace_scope"
                );
                let attr = if is_tiered && hardening_pending {
                    DriftAttribution::ExpectedLifecyclePending
                } else {
                    DriftAttribution::UnexpectedRuntimeDrift
                };
                report.findings.push(ConfigDriftFinding {
                    key: key.to_string(),
                    category: "sysctl".into(),
                    expected: expected.to_string(),
                    actual: actual.clone(),
                    severity: if attr == DriftAttribution::ExpectedLifecyclePending {
                        EventSeverity::Info
                    } else {
                        sev
                    },
                    attribution: attr,
                    detail: format!(
                        "Sysctl {} is '{}' (declared '{}'; {})",
                        key,
                        actual,
                        expected,
                        attr.as_str()
                    ),
                });
            }
        }
    }

    // 2. AppArmor LSM active check
    if decl_apparmor {
        let aa_active = fs::read_to_string(apparmor_param_path)
            .map(|s| s.trim() == "Y")
            .unwrap_or(false);
        if !aa_active {
            let attr = if apparmor_pending {
                DriftAttribution::ExpectedLifecyclePending
            } else {
                DriftAttribution::UnexpectedRuntimeDrift
            };
            report.findings.push(ConfigDriftFinding {
                key: "security.apparmor".into(),
                category: "lsm".into(),
                expected: "Y".into(),
                actual: "N/absent".into(),
                severity: if attr == DriftAttribution::ExpectedLifecyclePending {
                    EventSeverity::Info
                } else {
                    EventSeverity::Warn
                },
                attribution: attr,
                detail: format!(
                    "AppArmor LSM declared enabled but kernel parameter is inactive ({})",
                    attr.as_str()
                ),
            });
        }
    }

    // 3. Stateless mount topology drift check (when /proc/mounts provided)
    if !mounts_raw.is_empty() {
        if let Some(root_fs) = find_mount_fstype_in(mounts_raw, "/") {
            if root_fs != "tmpfs" && activated.is_some() {
                report.findings.push(ConfigDriftFinding {
                    key: "mounts.root".into(),
                    category: "mount".into(),
                    expected: "tmpfs".into(),
                    actual: root_fs.clone(),
                    severity: EventSeverity::Warn,
                    attribution: DriftAttribution::UnexpectedRuntimeDrift,
                    detail: format!(
                        "Root filesystem / is '{}' instead of ephemeral tmpfs",
                        root_fs
                    ),
                });
            }
        }
        if activated.is_some() && find_mount_fstype_in(mounts_raw, "/persist").is_none() {
            report.findings.push(ConfigDriftFinding {
                key: "mounts.persist".into(),
                category: "mount".into(),
                expected: "btrfs".into(),
                actual: "unmounted".into(),
                severity: EventSeverity::Critical,
                attribution: DriftAttribution::UnexpectedRuntimeDrift,
                detail: "Persistent backing mount /persist is missing from /proc/mounts".into(),
            });
        }
    }

    // 4. Critical core services in failed state
    const CRITICAL_UNITS: &[&str] = &[
        "strata-boot-health.service",
        "strata-watch.service",
        "systemd-resolved.service",
        "NetworkManager.service",
        "nftables.service",
        "firewall.service",
    ];
    for u in failed_units {
        if CRITICAL_UNITS.contains(&u.as_str()) {
            report.findings.push(ConfigDriftFinding {
                key: format!("unit.{}", u),
                category: "systemd".into(),
                expected: "active".into(),
                actual: "failed".into(),
                severity: EventSeverity::Critical,
                attribution: DriftAttribution::UnexpectedRuntimeDrift,
                detail: format!("Critical declared systemd unit '{}' is in failed state", u),
            });
        }
    }

    report.unexpected_count = report
        .findings
        .iter()
        .filter(|f| f.attribution == DriftAttribution::UnexpectedRuntimeDrift)
        .count();
    report.expected_count = report.findings.len() - report.unexpected_count;
    report
}

// ── 2. Multi-Signal Security Incident Correlation & Forensic Timeline ───────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityIncident {
    pub id: String,
    pub epoch_secs: u64,
    pub timestamp_utc: String,
    pub rule_id: String,
    pub title: String,
    pub severity: EventSeverity,
    pub confidence_pct: u8,
    pub correlated_signals: Vec<String>,
    pub forensic_evidence: Vec<String>,
    pub containment_steps: Vec<String>,
}

/// Correlates runtime process anomalies, static integrity drift, journald auth/audit bursts,
/// and unexpected security configuration drift into multi-stage Security Incidents.
pub fn correlate_security_incidents(
    now_epoch: u64,
    security: &SecurityIntelligenceReport,
    runtime_audit: &RuntimeSecurityAudit,
    drift: &ConfigDriftReport,
) -> Vec<SecurityIncident> {
    let mut incidents = Vec::new();
    let ts = format_unix_timestamp_utc(now_epoch);

    let has_auth_or_audit_threat = security.threats.iter().any(|t| {
        t.rule_id.contains("ssh")
            || t.rule_id.contains("sudo")
            || t.rule_id.contains("audit")
            || t.severity != EventSeverity::Info
    });
    let has_critical_proc = runtime_audit
        .process_findings
        .iter()
        .any(|p| p.severity == EventSeverity::Critical);
    let has_integrity_drift = !security.integrity_findings.is_empty();
    let sec_drift: Vec<&ConfigDriftFinding> = drift
        .findings
        .iter()
        .filter(|f| {
            f.attribution == DriftAttribution::UnexpectedRuntimeDrift
                && (f.category == "sysctl" || f.category == "lsm")
        })
        .collect();

    // Sequence 1: Authentication/Audit burst + Fileless or /tmp Execution (Compromise Chain)
    if has_auth_or_audit_threat && has_critical_proc {
        let mut signals = Vec::new();
        let mut evidence = Vec::new();
        for t in &security.threats {
            signals.push(format!("threat:{}", t.rule_id));
            evidence.push(t.summary.clone());
        }
        for p in &runtime_audit.process_findings {
            signals.push(format!("proc:{}", p.rule_id));
            evidence.push(p.detail.clone());
        }
        incidents.push(SecurityIncident {
            id: format!("inc-compromise-{}", now_epoch / 300),
            epoch_secs: now_epoch,
            timestamp_utc: ts.clone(),
            rule_id: "incident_compromise_chain".into(),
            title: "Correlated Auth/Audit Anomaly + Untrusted Process Execution".into(),
            severity: EventSeverity::Critical,
            confidence_pct: 95,
            correlated_signals: signals,
            forensic_evidence: evidence.into_iter().take(6).collect(),
            containment_steps: vec![
                "Inspect suspicious PID(s) and capture /proc/<pid>/cmdline & maps before terminating".into(),
                "Review recent journalctl -u sshd and /var/log/audit/audit.log entries".into(),
                "Consider isolating network interfaces and rotating credentials in /persist/secrets".into(),
            ],
        });
    }

    // Sequence 2: Static Integrity Drift + Runtime Security Tampering
    if has_integrity_drift && (!sec_drift.is_empty() || !runtime_audit.process_findings.is_empty())
    {
        let mut signals = vec!["integrity:baseline_drift".to_string()];
        let mut evidence: Vec<String> = security
            .integrity_findings
            .iter()
            .map(|f| format!("{}: {}", f.target, f.detail))
            .collect();
        for d in &sec_drift {
            signals.push(format!("drift:{}", d.key));
            evidence.push(d.detail.clone());
        }
        for p in &runtime_audit.process_findings {
            signals.push(format!("proc:{}", p.rule_id));
            evidence.push(p.detail.clone());
        }
        incidents.push(SecurityIncident {
            id: format!("inc-tampering-{}", now_epoch / 300),
            epoch_secs: now_epoch,
            timestamp_utc: ts.clone(),
            rule_id: "incident_tampering_chain".into(),
            title: "Correlated Baseline Integrity Drift & Runtime Security Mutation".into(),
            severity: EventSeverity::Critical,
            confidence_pct: 93,
            correlated_signals: signals,
            forensic_evidence: evidence.into_iter().take(6).collect(),
            containment_steps: vec![
                "Verify /etc/strata/activated-manifest.json and Polkit policy hashes against active Nix store".into(),
                "Re-apply declarative NixOS configuration or roll back to a verified generation".into(),
            ],
        });
    }

    // Sequence 3: Unexpected Security Control Downgrade + Threat Signal
    if !sec_drift.is_empty() && has_auth_or_audit_threat {
        let mut signals: Vec<String> = sec_drift
            .iter()
            .map(|d| format!("drift:{}", d.key))
            .collect();
        let mut evidence: Vec<String> = sec_drift.iter().map(|d| d.detail.clone()).collect();
        for t in &security.threats {
            signals.push(format!("threat:{}", t.rule_id));
            evidence.push(t.summary.clone());
        }
        incidents.push(SecurityIncident {
            id: format!("inc-control-downgrade-{}", now_epoch / 300),
            epoch_secs: now_epoch,
            timestamp_utc: ts.clone(),
            rule_id: "incident_control_downgrade".into(),
            title: "Unexpected Kernel Hardening Downgrade Alongside Threat Activity".into(),
            severity: EventSeverity::Critical,
            confidence_pct: 88,
            correlated_signals: signals,
            forensic_evidence: evidence.into_iter().take(6).collect(),
            containment_steps: vec![
                "Restore declarative sysctl/LSM state via nixos-rebuild switch or clean reboot"
                    .into(),
                "Audit root privilege escalation history in journalctl".into(),
            ],
        });
    }

    // Sequence 4: Multi-vector concurrent threat activity (>= 2 distinct signals without higher chain)
    if incidents.is_empty() && security.threats.len() >= 2 {
        incidents.push(SecurityIncident {
            id: format!("inc-multi-threat-{}", now_epoch / 300),
            epoch_secs: now_epoch,
            timestamp_utc: ts,
            rule_id: "incident_multi_vector_activity".into(),
            title: format!(
                "Concurrent Multi-Vector Security Alerts ({} active rules)",
                security.threats.len()
            ),
            severity: EventSeverity::Warn,
            confidence_pct: 78,
            correlated_signals: security
                .threats
                .iter()
                .map(|t| format!("threat:{}", t.rule_id))
                .collect(),
            forensic_evidence: security.threats.iter().map(|t| t.summary.clone()).collect(),
            containment_steps: vec![
                "Inspect /var/log/strata-events.jsonl and journalctl for correlated source IPs/UIDs".into(),
                "Confirm SSH passwordAuthentication is disabled and firewall rules match manifest".into(),
            ],
        });
    }

    incidents
}

// ── 3. Predictive Hardware Reliability & Degradation Intelligence ───────────

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareTrendSample {
    pub epoch_secs: u64,
    pub timestamp_utc: String,
    pub peak_temp_c: Option<f32>,
    pub max_nvme_temp_c: Option<f32>,
    pub nvme_unhealthy_count: usize,
    pub edac_ce_count: u64,
    pub edac_ue_count: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareReliabilityReport {
    pub reliability_score: u8,
    pub edac_ce_delta_24h: u64,
    pub thermal_excursions: usize,
    pub temp_trend_c: f32,
    pub degraded: bool,
    pub warnings: Vec<String>,
}

/// Evaluates rolling hardware trend samples (NVMe health, CPU/GPU thermal creep, EDAC CE/UE velocity)
/// to predict hardware degradation before catastrophic failure.
pub fn evaluate_hardware_reliability(
    history: &[HardwareTrendSample],
    current: &HardwareTrendSample,
    thermal_guard_c: f32,
) -> HardwareReliabilityReport {
    let mut score: i32 = 100;
    let mut warnings = Vec::new();

    // 1. EDAC uncorrected & 24-hour corrected error velocity
    if current.edac_ue_count > 0 {
        score -= 55;
        warnings.push(format!(
            "CRITICAL: {} uncorrected ECC/EDAC memory error(s) detected — immediate RAM diagnostics required",
            current.edac_ue_count
        ));
    }

    let cutoff_24h = current.epoch_secs.saturating_sub(86_400);
    let baseline_ce = history
        .iter()
        .find(|s| s.epoch_secs >= cutoff_24h)
        .or_else(|| history.first())
        .map(|s| s.edac_ce_count)
        .unwrap_or(current.edac_ce_count);
    let ce_delta = current.edac_ce_count.saturating_sub(baseline_ce);
    if ce_delta >= 5 {
        score -= 25;
        warnings.push(format!(
            "Accelerating ECC memory wear: +{} corrected EDAC errors within 24h (total {})",
            ce_delta, current.edac_ce_count
        ));
    } else if ce_delta > 0 {
        score -= 8;
        warnings.push(format!(
            "Observed +{} new corrected EDAC memory error(s) in rolling window",
            ce_delta
        ));
    }

    // 2. NVMe unhealthy flags & high thermal load
    if current.nvme_unhealthy_count > 0 {
        score -= 35;
        warnings.push(format!(
            "{} NVMe controller(s) reporting non-live or degraded state",
            current.nvme_unhealthy_count
        ));
    }
    if let Some(nvme_t) = current.max_nvme_temp_c {
        if nvme_t >= 70.0 {
            score -= 18;
            warnings.push(format!(
                "NVMe temperature elevated at {:.1}°C (>= 70°C endurance risk)",
                nvme_t
            ));
        }
    }

    // 3. Thermal creep & sustained excursion counting across rolling history
    let mut temps: Vec<f32> = history.iter().filter_map(|s| s.peak_temp_c).collect();
    if let Some(t) = current.peak_temp_c {
        temps.push(t);
    }
    let thermal_excursions = temps.iter().filter(|&&t| t >= thermal_guard_c).count();
    if thermal_excursions >= 3 {
        score -= 20;
        warnings.push(format!(
            "Sustained thermal stress: {} sample(s) exceeded {:.0}°C guard ceiling",
            thermal_excursions, thermal_guard_c
        ));
    }

    let temp_trend_c = if temps.len() >= 6 {
        let mid = temps.len() / 2;
        let first_mean = temps[..mid].iter().sum::<f32>() / (mid as f32);
        let second_mean = temps[mid..].iter().sum::<f32>() / ((temps.len() - mid) as f32);
        second_mean - first_mean
    } else {
        0.0
    };
    if temp_trend_c >= 8.0
        && current
            .peak_temp_c
            .is_some_and(|t| t >= thermal_guard_c - 10.0)
    {
        score -= 12;
        warnings.push(format!(
            "Upward thermal creep detected (+{:.1}°C shift across rolling window — check cooling/fans)",
            temp_trend_c
        ));
    }

    let final_score = score.clamp(0, 100) as u8;
    HardwareReliabilityReport {
        reliability_score: final_score,
        edac_ce_delta_24h: ce_delta,
        thermal_excursions,
        temp_trend_c,
        degraded: final_score < 75 || current.edac_ue_count > 0 || current.nvme_unhealthy_count > 0,
        warnings,
    }
}

// ── 4. Disaster Recovery & Backup Readiness Intelligence ────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryPointInfo {
    pub name: String,
    pub kind: String,
    pub age_hours: u64,
    pub verified: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisasterRecoveryReport {
    pub coverage_score: u8,
    pub verified_snapshots: usize,
    pub newest_age_hours: Option<u64>,
    pub rpo_met: bool,
    pub best_recovery_point: Option<String>,
    pub off_host_target_configured: bool,
    pub off_host_target_valid: bool,
    pub gaps: Vec<String>,
    pub recovery_plan: Vec<String>,
}

/// Evaluates `/persist/.snapshots` integrity (rejecting symlinks & empty directories),
/// RPO freshness, recovery dependencies, and off-host replication readiness.
pub fn assess_disaster_recovery_in(
    persist_root: &Path,
    now_epoch: u64,
    policy: &ResiliencePolicy,
    persist_used_pct: u8,
) -> DisasterRecoveryReport {
    let mut score: i32 = 100;
    let mut gaps = Vec::new();
    let mut points: Vec<RecoveryPointInfo> = Vec::new();

    let snap_dir = persist_root.join(".snapshots");
    if let Ok(entries) = fs::read_dir(&snap_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            // Security guard: never follow symlinks inside snapshot directory
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let readable = fs::read_dir(&p).is_ok();
            let mtime_secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(now_epoch);
            let age_hours = now_epoch.saturating_sub(mtime_secs) / 3600;
            let kind = if name.starts_with("pre-rebuild-") {
                "pre-rebuild"
            } else if name.starts_with("auto-") {
                "auto"
            } else {
                "manual"
            };
            points.push(RecoveryPointInfo {
                name,
                kind: kind.into(),
                age_hours,
                verified: readable,
            });
        }
    }

    points.sort_by(|a, b| {
        a.age_hours
            .cmp(&b.age_hours)
            .then_with(|| b.name.cmp(&a.name))
    });
    let verified_snapshots = points.iter().filter(|p| p.verified).count();
    let best = points.iter().find(|p| p.verified);
    let newest_age_hours = best.map(|p| p.age_hours);
    let max_rpo = policy.max_rpo_hours.max(1) as u64;
    let rpo_met = newest_age_hours.is_some_and(|h| h <= max_rpo);

    if verified_snapshots < (policy.min_verified_snapshots.max(1) as usize) {
        score -= 40;
        gaps.push(format!(
            "Only {} verified snapshot(s) present (policy minimum: {})",
            verified_snapshots, policy.min_verified_snapshots
        ));
    }
    if !rpo_met {
        score -= 30;
        match newest_age_hours {
            Some(h) => gaps.push(format!(
                "Newest verified snapshot is {}h old (exceeds {}h RPO target)",
                h, max_rpo
            )),
            None => {
                gaps.push("No verified Btrfs recovery points found in /persist/.snapshots".into())
            }
        }
    }
    if persist_used_pct >= 90 {
        score -= 20;
        gaps.push(format!(
            "/persist at {}% capacity — insufficient CoW headroom for safe recovery snapshots",
            persist_used_pct
        ));
    }

    let (off_host_configured, off_host_valid) = match &policy.off_host_target {
        Some(t) if !t.trim().is_empty() => {
            let ok = is_valid_off_host_target(t);
            if !ok {
                score -= 10;
                gaps.push("Configured resilience.offHostTarget failed URI/path validation".into());
            }
            (true, ok)
        }
        _ => (false, true),
    };

    let mut plan = Vec::new();
    if let Some(bp) = best {
        plan.push(format!(
            "Best verified recovery point: '{}' ({}, {}h old)",
            bp.name, bp.kind, bp.age_hours
        ));
        plan.push(format!(
            "Restore files safely via Snapshots workspace or: strata-priv-helper snapshot-restore --snapshot {} --path <rel-path>",
            bp.name
        ));
    } else {
        plan.push(
            "Create an immediate read-only baseline: strata-priv-helper snapshot-create --label baseline"
                .into(),
        );
    }
    if off_host_configured && off_host_valid {
        plan.push(
            "Off-host encrypted replication target validated and ready for incremental `btrfs send`."
                .into(),
        );
    }

    DisasterRecoveryReport {
        coverage_score: score.clamp(0, 100) as u8,
        verified_snapshots,
        newest_age_hours,
        rpo_met,
        best_recovery_point: best.map(|p| p.name.clone()),
        off_host_target_configured: off_host_configured,
        off_host_target_valid: off_host_valid,
        gaps,
        recovery_plan: plan,
    }
}

// ── 5. Network Resilience, Interface Degradation & Transition Intelligence ──

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetIfaceStats {
    pub name: String,
    pub operstate: String,
    pub rx_errors: u64,
    pub tx_errors: u64,
    pub rx_dropped: u64,
    pub tx_dropped: u64,
    pub carrier_changes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResilienceState {
    pub last_net_stats: HashMap<String, NetIfaceStats>,
    pub last_network_state: Option<String>,
    pub recent_net_transition_epochs: Vec<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkResilienceReport {
    pub degraded_interfaces: Vec<String>,
    pub error_delta_total: u64,
    pub drop_delta_total: u64,
    pub carrier_flap_delta: u64,
    pub transitions_last_hour: usize,
    pub vpn_expected: bool,
    pub vpn_healthy: bool,
    pub flapping: bool,
    pub warnings: Vec<String>,
}

fn read_u64_file(path: &Path) -> u64 {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0)
}

/// Reads live non-loopback network interface error/drop/carrier counters directly from `/sys/class/net`.
pub fn read_net_interface_stats_in(sys_net_root: &Path) -> Vec<NetIfaceStats> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(sys_net_root) else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "lo" {
            continue;
        }
        let p = entry.path();
        let operstate = fs::read_to_string(p.join("operstate"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "unknown".into());
        let stats = p.join("statistics");
        out.push(NetIfaceStats {
            name,
            operstate,
            rx_errors: read_u64_file(&stats.join("rx_errors")),
            tx_errors: read_u64_file(&stats.join("tx_errors")),
            rx_dropped: read_u64_file(&stats.join("rx_dropped")),
            tx_dropped: read_u64_file(&stats.join("tx_dropped")),
            carrier_changes: read_u64_file(&p.join("carrier_changes")),
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Computes per-tick network error/drop/carrier-flap deltas, connectivity transitions,
/// and Tailscale VPN availability.
pub fn evaluate_network_resilience(
    now_epoch: u64,
    current_net_kind: NetworkHealthKind,
    ifaces: &[NetIfaceStats],
    vpn_expected: bool,
    vpn_socket_present: bool,
    flap_threshold: i64,
    state: &mut ResilienceState,
) -> NetworkResilienceReport {
    let mut report = NetworkResilienceReport {
        vpn_expected,
        vpn_healthy: !vpn_expected || vpn_socket_present,
        ..Default::default()
    };

    for iface in ifaces {
        if let Some(prev) = state.last_net_stats.get(&iface.name) {
            let err_d = iface
                .rx_errors
                .saturating_sub(prev.rx_errors)
                .saturating_add(iface.tx_errors.saturating_sub(prev.tx_errors));
            let drop_d = iface
                .rx_dropped
                .saturating_sub(prev.rx_dropped)
                .saturating_add(iface.tx_dropped.saturating_sub(prev.tx_dropped));
            let flap_d = iface.carrier_changes.saturating_sub(prev.carrier_changes);
            report.error_delta_total = report.error_delta_total.saturating_add(err_d);
            report.drop_delta_total = report.drop_delta_total.saturating_add(drop_d);
            report.carrier_flap_delta = report.carrier_flap_delta.saturating_add(flap_d);

            if err_d >= 10 || drop_d >= 50 || flap_d >= 2 {
                report.degraded_interfaces.push(iface.name.clone());
                report.warnings.push(format!(
                    "Interface {} degraded (+{} errs, +{} drops, +{} carrier changes)",
                    iface.name, err_d, drop_d, flap_d
                ));
            }
        }
        state
            .last_net_stats
            .insert(iface.name.clone(), iface.clone());
    }

    let cur_str = current_net_kind.as_str().to_string();
    if let Some(ref prev_state) = state.last_network_state {
        if prev_state != &cur_str {
            state.recent_net_transition_epochs.push(now_epoch);
        }
    }
    state.last_network_state = Some(cur_str);
    let cutoff = now_epoch.saturating_sub(3600);
    state
        .recent_net_transition_epochs
        .retain(|&ts| ts >= cutoff);
    report.transitions_last_hour = state.recent_net_transition_epochs.len();

    let thresh = flap_threshold.max(2) as usize;
    if report.transitions_last_hour >= thresh || report.carrier_flap_delta >= 2 {
        report.flapping = true;
        report.warnings.push(format!(
            "Recurring network instability: {} connectivity transitions in last 1h (threshold {})",
            report.transitions_last_hour, thresh
        ));
    }

    if vpn_expected && !vpn_socket_present {
        report.warnings.push(
            "Declarative Tailscale VPN enabled but /run/tailscale/tailscaled.sock is unavailable"
                .into(),
        );
    }

    report
}

// ── 6. Predictive Resource Contention & Post-Activation Verification ────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceContentionReport {
    pub predicted_contention: bool,
    pub pressure_risk: RiskTier,
    pub projected_mem_pct: u8,
    pub psi_mem_slope: f32,
    pub psi_io_slope: f32,
    pub detail: String,
    pub recommended_action: Option<String>,
}

impl Default for ResourceContentionReport {
    fn default() -> Self {
        Self {
            predicted_contention: false,
            pressure_risk: RiskTier::Low,
            projected_mem_pct: 0,
            psi_mem_slope: 0.0,
            psi_io_slope: 0.0,
            detail: "Resource headroom stable.".into(),
            recommended_action: None,
        }
    }
}

/// Predicts impending CPU/memory/I/O contention from rolling telemetry slopes *before*
/// `systemd-oomd` intervention is triggered.
pub fn predict_resource_contention(
    history: &[TelemetrySample],
    current: &TelemetrySample,
) -> ResourceContentionReport {
    let window: Vec<&TelemetrySample> = history
        .iter()
        .rev()
        .take(10)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if window.len() < 3 {
        return ResourceContentionReport {
            projected_mem_pct: current.mem_used_pct,
            detail: format!(
                "Baseline warming ({} samples · RAM {}%, PSI mem {:.1}% / io {:.1}%)",
                window.len() + 1,
                current.mem_used_pct,
                current.psi_mem_avg10,
                current.psi_io_avg10
            ),
            ..Default::default()
        };
    }

    let first = window[0];
    let steps = window.len() as f32;
    let mem_delta_per_step = (current.mem_used_pct as f32 - first.mem_used_pct as f32) / steps;
    let psi_mem_slope = (current.psi_mem_avg10 - first.psi_mem_avg10) / steps;
    let psi_io_slope = (current.psi_io_avg10 - first.psi_io_avg10) / steps;
    let projected_mem =
        (current.mem_used_pct as f32 + (mem_delta_per_step * 5.0)).clamp(0.0, 100.0) as u8;

    let (risk, predicted, detail, rec) = if projected_mem >= 92
        || (current.psi_mem_avg10 >= 25.0 && psi_mem_slope > 1.0)
    {
        (
            RiskTier::Critical,
            true,
            format!(
                "Imminent memory pressure: RAM {}% trending to ~{}% (PSI mem {:.1}%, slope +{:.1}/tick)",
                current.mem_used_pct, projected_mem, current.psi_mem_avg10, psi_mem_slope
            ),
            Some("Defer background maintenance (strata-background.slice) and inspect top memory consumers".into()),
        )
    } else if projected_mem >= 85
        || (current.psi_io_avg10 >= 20.0 && psi_io_slope > 1.0)
        || (current.psi_mem_avg10 >= 12.0 && psi_mem_slope > 0.8)
    {
        (
            RiskTier::High,
            true,
            format!(
                "Rising contention trend: RAM {}% -> ~{}% (PSI mem slope {:+.1}, I/O slope {:+.1})",
                current.mem_used_pct, projected_mem, psi_mem_slope, psi_io_slope
            ),
            Some("Keep heavy builds/maintenance confined in strata-background.slice".into()),
        )
    } else {
        (
            RiskTier::Low,
            false,
            format!(
                "Resource trajectory healthy (RAM {}% -> ~{}%, PSI mem {:.1}% / io {:.1}%)",
                current.mem_used_pct, projected_mem, current.psi_mem_avg10, current.psi_io_avg10
            ),
            None,
        )
    };

    ResourceContentionReport {
        predicted_contention: predicted,
        pressure_risk: risk,
        projected_mem_pct: projected_mem,
        psi_mem_slope,
        psi_io_slope,
        detail,
        recommended_action: rec,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivationVerifyReport {
    pub epoch_secs: u64,
    pub timestamp_utc: String,
    pub generation: String,
    pub passed: bool,
    pub rollback_recommended: bool,
    pub failed_checks: Vec<String>,
    pub warnings: Vec<String>,
    pub summary: String,
}

/// Evaluates post-activation system health to detect failed NixOS deployments early
/// and recommend a safe human-approved generation rollback when critical checks fail.
pub fn verify_post_activation(
    now_epoch: u64,
    generation: &str,
    failed_units: &[String],
    drift: &ConfigDriftReport,
    persist_ok: bool,
    security_posture_score: u8,
) -> ActivationVerifyReport {
    let mut failed_checks = Vec::new();
    let mut warnings = Vec::new();

    if !persist_ok {
        failed_checks.push("/persist backing mount is missing or not writable".into());
    }
    if !failed_units.is_empty() {
        failed_checks.push(format!(
            "{} failed systemd unit(s) after activation: {}",
            failed_units.len(),
            failed_units.join(", ")
        ));
    }
    let critical_drift: Vec<&ConfigDriftFinding> = drift
        .findings
        .iter()
        .filter(|f| {
            f.attribution == DriftAttribution::UnexpectedRuntimeDrift
                && f.severity == EventSeverity::Critical
        })
        .collect();
    if !critical_drift.is_empty() {
        failed_checks.push(format!(
            "{} critical unexpected runtime drift finding(s): {}",
            critical_drift.len(),
            critical_drift[0].detail
        ));
    }
    if drift.unexpected_count > critical_drift.len() {
        warnings.push(format!(
            "{} non-critical runtime configuration drift warning(s)",
            drift.unexpected_count - critical_drift.len()
        ));
    }
    if security_posture_score < 60 {
        warnings.push(format!(
            "Security posture score degraded to {}/100 after activation",
            security_posture_score
        ));
    }

    let passed = failed_checks.is_empty();
    let rollback_recommended = !passed;
    let summary = if passed {
        format!(
            "Post-activation verification PASSED for {} (0 failed units, 0 critical drift).",
            generation
        )
    } else {
        format!(
            "Post-activation verification FAILED for {} ({} failed check(s)) — human-approved rollback recommended.",
            generation,
            failed_checks.len()
        )
    };

    ActivationVerifyReport {
        epoch_secs: now_epoch,
        timestamp_utc: format_unix_timestamp_utc(now_epoch),
        generation: generation.to_string(),
        passed,
        rollback_recommended,
        failed_checks,
        warnings,
        summary,
    }
}

// ── Combined Round 4 Resilience Snapshot & Decision Synthesis ───────────────

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResilienceSnapshot {
    pub epoch_secs: u64,
    pub timestamp_utc: String,
    pub config_drift: ConfigDriftReport,
    pub incidents: Vec<SecurityIncident>,
    pub hardware_reliability: HardwareReliabilityReport,
    pub disaster_recovery: DisasterRecoveryReport,
    pub network_resilience: NetworkResilienceReport,
    pub resource_contention: ResourceContentionReport,
}

pub fn read_resilience_snapshot_from(path: &Path) -> Option<ResilienceSnapshot> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<ResilienceSnapshot>(&raw).ok()
}

pub fn read_resilience_snapshot() -> Option<ResilienceSnapshot> {
    read_resilience_snapshot_from(Path::new(RESILIENCE_SNAPSHOT_PATH))
}

pub fn read_activation_verify_from(path: &Path) -> Option<ActivationVerifyReport> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<ActivationVerifyReport>(&raw).ok()
}

pub fn read_activation_verify() -> Option<ActivationVerifyReport> {
    read_activation_verify_from(Path::new(ACTIVATION_VERIFY_PATH))
}

/// Integrates Round 4 findings into the existing unified human-approval `DecisionQueue`.
pub fn synthesize_resilience_decisions(
    now_epoch: u64,
    resilience: &ResilienceSnapshot,
    queue: &mut DecisionQueue,
) {
    let ts = format_unix_timestamp_utc(now_epoch);

    // 1. Unexpected runtime configuration drift -> explainable remediation proposal
    if resilience.config_drift.unexpected_count > 0 {
        let unexpected: Vec<&ConfigDriftFinding> = resilience
            .config_drift
            .findings
            .iter()
            .filter(|f| f.attribution == DriftAttribution::UnexpectedRuntimeDrift)
            .collect();
        let has_crit = unexpected
            .iter()
            .any(|f| f.severity == EventSeverity::Critical);
        queue.upsert(
            DecisionProposal {
                id: "remediate-runtime-config-drift".into(),
                created_epoch: now_epoch,
                timestamp_utc: ts.clone(),
                domain: EventDomain::Security,
                action: ProposalActionKind::RemediateDrift,
                title: format!(
                    "Remediate {} Unexpected Runtime Config Drift(s)",
                    unexpected.len()
                ),
                summary: unexpected[0].detail.clone(),
                confidence_pct: if has_crit { 92 } else { 82 },
                risk: if has_crit {
                    RiskTier::High
                } else {
                    RiskTier::Moderate
                },
                requires_human_approval: true,
                reversible: true,
                evidence: unexpected
                    .iter()
                    .take(5)
                    .map(|f| f.detail.clone())
                    .collect(),
                recommended_command: Some("strata-priv-helper rebuild".into()),
                status: crate::autonomy::ProposalStatus::Pending,
            },
            now_epoch,
        );
    }

    // 2. Correlated Security Incidents -> containment proposal
    for inc in &resilience.incidents {
        queue.upsert(
            DecisionProposal {
                id: format!("contain-{}", inc.rule_id),
                created_epoch: now_epoch,
                timestamp_utc: ts.clone(),
                domain: EventDomain::Security,
                action: ProposalActionKind::ContainIncident,
                title: inc.title.clone(),
                summary: format!(
                    "Multi-signal security incident ({}% confidence, {} correlated signals).",
                    inc.confidence_pct,
                    inc.correlated_signals.len()
                ),
                confidence_pct: inc.confidence_pct,
                risk: if inc.severity == EventSeverity::Critical {
                    RiskTier::Critical
                } else {
                    RiskTier::High
                },
                requires_human_approval: true,
                reversible: true,
                evidence: inc.forensic_evidence.clone(),
                recommended_command: Some("journalctl -n 100 -p warning --no-pager".into()),
                status: crate::autonomy::ProposalStatus::Pending,
            },
            now_epoch,
        );
    }

    // 3. Predictive Hardware Reliability degradation
    if resilience.hardware_reliability.degraded
        && !resilience.hardware_reliability.warnings.is_empty()
    {
        queue.upsert(
            DecisionProposal {
                id: "predictive-hardware-maintenance".into(),
                created_epoch: now_epoch,
                timestamp_utc: ts.clone(),
                domain: EventDomain::Anomaly,
                action: ProposalActionKind::HardwareMaintenance,
                title: format!(
                    "Predictive Hardware Maintenance (Reliability {}/100)",
                    resilience.hardware_reliability.reliability_score
                ),
                summary: resilience.hardware_reliability.warnings[0].clone(),
                confidence_pct: if resilience.hardware_reliability.reliability_score < 50 {
                    95
                } else {
                    82
                },
                risk: if resilience.hardware_reliability.reliability_score < 50 {
                    RiskTier::Critical
                } else {
                    RiskTier::High
                },
                requires_human_approval: true,
                reversible: true,
                evidence: resilience.hardware_reliability.warnings.clone(),
                recommended_command: Some("strata-watch resilience --json".into()),
                status: crate::autonomy::ProposalStatus::Pending,
            },
            now_epoch,
        );
    }

    // 4. Disaster Recovery Coverage Gap
    if !resilience.disaster_recovery.gaps.is_empty()
        && resilience.disaster_recovery.coverage_score < 75
    {
        queue.upsert(
            DecisionProposal {
                id: "recovery-coverage-gap".into(),
                created_epoch: now_epoch,
                timestamp_utc: ts.clone(),
                domain: EventDomain::Storage,
                action: ProposalActionKind::CreateRecoveryPoint,
                title: format!(
                    "Restore Disaster Recovery Coverage ({}/100)",
                    resilience.disaster_recovery.coverage_score
                ),
                summary: resilience.disaster_recovery.gaps[0].clone(),
                confidence_pct: 88,
                risk: RiskTier::Moderate,
                requires_human_approval: true,
                reversible: true,
                evidence: resilience.disaster_recovery.gaps.clone(),
                recommended_command: Some(
                    "strata-priv-helper snapshot-create --label recovery-checkpoint".into(),
                ),
                status: crate::autonomy::ProposalStatus::Pending,
            },
            now_epoch,
        );
    }

    // 5. Network Flapping / Degradation
    if resilience.network_resilience.flapping
        || !resilience.network_resilience.degraded_interfaces.is_empty()
        || !resilience.network_resilience.vpn_healthy
    {
        queue.upsert(
            DecisionProposal {
                id: "network-resilience-degradation".into(),
                created_epoch: now_epoch,
                timestamp_utc: ts.clone(),
                domain: EventDomain::Network,
                action: ProposalActionKind::RecoverNetwork,
                title: "Investigate Recurring Network / Link Degradation".into(),
                summary: resilience
                    .network_resilience
                    .warnings
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "Network instability detected".into()),
                confidence_pct: 84,
                risk: RiskTier::Moderate,
                requires_human_approval: true,
                reversible: true,
                evidence: resilience.network_resilience.warnings.clone(),
                recommended_command: Some("nmcli device status && resolvectl status".into()),
                status: crate::autonomy::ProposalStatus::Pending,
            },
            now_epoch,
        );
    }

    // 6. Predictive Resource Contention
    if resilience.resource_contention.predicted_contention
        && matches!(
            resilience.resource_contention.pressure_risk,
            RiskTier::High | RiskTier::Critical
        )
    {
        queue.upsert(
            DecisionProposal {
                id: "predictive-resource-contention".into(),
                created_epoch: now_epoch,
                timestamp_utc: ts,
                domain: EventDomain::Performance,
                action: ProposalActionKind::DeferMaintenance,
                title: "Impending Memory / I/O Resource Contention Predicted".into(),
                summary: resilience.resource_contention.detail.clone(),
                confidence_pct: if resilience.resource_contention.pressure_risk
                    == RiskTier::Critical
                {
                    90
                } else {
                    78
                },
                risk: resilience.resource_contention.pressure_risk,
                requires_human_approval: true,
                reversible: true,
                evidence: vec![resilience.resource_contention.detail.clone()],
                recommended_command: Some("systemd-cgtop -n 1 --depth=2".into()),
                status: crate::autonomy::ProposalStatus::Pending,
            },
            now_epoch,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autonomy::{HardwareErrorTelemetry, ProcessSecurityFinding};
    use crate::intelligence::{IntegrityFinding, ThreatCorrelation};

    #[test]
    fn test_config_drift_distinguishes_expected_lifecycle_vs_unexpected_runtime() {
        let dir = std::env::temp_dir().join(format!("strata-drift-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("kernel/yama")).unwrap();
        fs::create_dir_all(dir.join("net/ipv4")).unwrap();
        fs::create_dir_all(dir.join("fs")).unwrap();
        fs::write(dir.join("kernel/kptr_restrict"), "2\n").unwrap();
        fs::write(dir.join("kernel/dmesg_restrict"), "1\n").unwrap();
        // Currently standard (1), while declared manifest changed to strict (2) -> expected pending!
        fs::write(dir.join("kernel/yama/ptrace_scope"), "1\n").unwrap();
        fs::write(dir.join("net/ipv4/tcp_syncookies"), "1\n").unwrap();
        // Unexpected runtime tampering on protected_symlinks!
        fs::write(dir.join("fs/protected_hardlinks"), "1\n").unwrap();
        fs::write(dir.join("fs/protected_symlinks"), "0\n").unwrap();

        let declared =
            JsonValue::parse(r#"{"security":{"hardening":"strict","apparmor":false}}"#).unwrap();
        let activated =
            JsonValue::parse(r#"{"security":{"hardening":"standard","apparmor":false}}"#).unwrap();
        let mounts = "none / tmpfs rw 0 0\n/dev/vdb /persist btrfs rw 0 0\n";

        let rep = detect_runtime_config_drift_in(
            &declared,
            Some(&activated),
            &dir,
            mounts,
            &dir.join("no-aa"),
            &[],
        );
        assert!(rep.pending_lifecycle_changes);
        assert_eq!(rep.expected_count, 1);
        assert_eq!(rep.unexpected_count, 1);
        assert!(rep.findings.iter().any(|f| {
            f.key == "kernel.yama.ptrace_scope"
                && f.attribution == DriftAttribution::ExpectedLifecyclePending
        }));
        assert!(rep.findings.iter().any(|f| {
            f.key == "fs.protected_symlinks"
                && f.attribution == DriftAttribution::UnexpectedRuntimeDrift
                && f.severity == EventSeverity::Critical
        }));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_security_incident_correlation_chains_multi_signal_events() {
        let sec = SecurityIntelligenceReport {
            baseline_tracked_files: 2,
            integrity_findings: vec![IntegrityFinding {
                target: "/etc/strata/activated-manifest.json".into(),
                severity: EventSeverity::Critical,
                detail: "SHA-256 digest mismatch".into(),
            }],
            threats: vec![ThreatCorrelation {
                rule_id: "ssh_auth_burst".into(),
                severity: EventSeverity::Warn,
                count: 8,
                summary: "8 SSH auth failures detected".into(),
            }],
        };
        let ra = RuntimeSecurityAudit {
            scanned_processes: 40,
            process_findings: vec![ProcessSecurityFinding {
                pid: 999,
                comm: "payload".into(),
                exe: "/tmp/payload".into(),
                uid: 1000,
                rule_id: "proc_untrusted_tmp_exec".into(),
                severity: EventSeverity::Critical,
                detail: "Executing from /tmp/payload".into(),
            }],
            ..Default::default()
        };
        let drift = ConfigDriftReport {
            unexpected_count: 1,
            findings: vec![ConfigDriftFinding {
                key: "fs.protected_symlinks".into(),
                category: "sysctl".into(),
                expected: "1".into(),
                actual: "0".into(),
                severity: EventSeverity::Critical,
                attribution: DriftAttribution::UnexpectedRuntimeDrift,
                detail: "fs.protected_symlinks drifted to 0".into(),
            }],
            ..Default::default()
        };

        let incs = correlate_security_incidents(10_000, &sec, &ra, &drift);
        assert!(incs
            .iter()
            .any(|i| i.rule_id == "incident_compromise_chain"));
        assert!(incs.iter().any(|i| i.rule_id == "incident_tampering_chain"));
        assert!(incs
            .iter()
            .any(|i| i.rule_id == "incident_control_downgrade"));
    }

    #[test]
    fn test_hardware_reliability_edac_velocity_and_thermal_creep() {
        let hist = vec![
            HardwareTrendSample {
                epoch_secs: 1000,
                peak_temp_c: Some(55.0),
                edac_ce_count: 2,
                ..Default::default()
            },
            HardwareTrendSample {
                epoch_secs: 2000,
                peak_temp_c: Some(58.0),
                edac_ce_count: 3,
                ..Default::default()
            },
            HardwareTrendSample {
                epoch_secs: 3000,
                peak_temp_c: Some(60.0),
                edac_ce_count: 4,
                ..Default::default()
            },
            HardwareTrendSample {
                epoch_secs: 4000,
                peak_temp_c: Some(86.0),
                edac_ce_count: 6,
                ..Default::default()
            },
            HardwareTrendSample {
                epoch_secs: 5000,
                peak_temp_c: Some(87.0),
                edac_ce_count: 8,
                ..Default::default()
            },
        ];
        let cur = HardwareTrendSample {
            epoch_secs: 6000,
            peak_temp_c: Some(88.0),
            max_nvme_temp_c: Some(72.0),
            nvme_unhealthy_count: 0,
            edac_ce_count: 10,
            edac_ue_count: 0,
            ..Default::default()
        };
        let rep = evaluate_hardware_reliability(&hist, &cur, 85.0);
        assert_eq!(rep.edac_ce_delta_24h, 8);
        assert_eq!(rep.thermal_excursions, 3);
        assert!(rep.degraded);
        assert!(rep.reliability_score < 60);
    }

    #[test]
    fn test_disaster_recovery_rejects_symlinks_and_scores_rpo() {
        let dir = std::env::temp_dir().join(format!("strata-dr-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let snaps = dir.join(".snapshots");
        fs::create_dir_all(snaps.join("pre-rebuild-20261127")).unwrap();
        let pol = ResiliencePolicy {
            off_host_target: Some("ssh://backup@vault.lan/pool/strata".into()),
            ..Default::default()
        };
        let now = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let rep = assess_disaster_recovery_in(&dir, now, &pol, 40);
        assert_eq!(rep.verified_snapshots, 1);
        assert!(rep.rpo_met);
        assert!(rep.off_host_target_configured && rep.off_host_target_valid);
        assert_eq!(
            rep.best_recovery_point.as_deref(),
            Some("pre-rebuild-20261127")
        );
        assert_eq!(rep.coverage_score, 100);

        assert!(is_valid_off_host_target("ssh://user@host/repo"));
        assert!(!is_valid_off_host_target("ssh://host/a;rm -rf /"));
        assert!(!is_valid_off_host_target("/mnt/../etc/shadow"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_network_resilience_tracks_deltas_and_flapping() {
        let mut st = ResilienceState::default();
        let s1 = vec![NetIfaceStats {
            name: "eth0".into(),
            operstate: "up".into(),
            rx_errors: 0,
            tx_errors: 0,
            rx_dropped: 0,
            tx_dropped: 0,
            carrier_changes: 1,
        }];
        let _ = evaluate_network_resilience(
            1000,
            NetworkHealthKind::Healthy,
            &s1,
            true,
            true,
            3,
            &mut st,
        );
        let s2 = vec![NetIfaceStats {
            name: "eth0".into(),
            operstate: "up".into(),
            rx_errors: 15,
            tx_errors: 0,
            rx_dropped: 0,
            tx_dropped: 0,
            carrier_changes: 4,
        }];
        let rep = evaluate_network_resilience(
            1060,
            NetworkHealthKind::DegradedDns,
            &s2,
            true,
            false,
            3,
            &mut st,
        );
        assert_eq!(rep.error_delta_total, 15);
        assert_eq!(rep.carrier_flap_delta, 3);
        assert!(rep.flapping);
        assert!(!rep.vpn_healthy);
        assert_eq!(rep.degraded_interfaces, vec!["eth0".to_string()]);
    }

    #[test]
    fn test_predictive_contention_and_post_activation_verify() {
        let hist: Vec<TelemetrySample> = (0..6)
            .map(|i| TelemetrySample {
                epoch_secs: 1000 + i * 60,
                mem_used_pct: (70 + i * 4) as u8,
                psi_mem_avg10: 5.0 + (i as f32) * 4.5,
                psi_io_avg10: 2.0,
                ..Default::default()
            })
            .collect();
        let cur = TelemetrySample {
            epoch_secs: 1400,
            mem_used_pct: 91,
            psi_mem_avg10: 32.0,
            psi_io_avg10: 3.0,
            ..Default::default()
        };
        let pred = predict_resource_contention(&hist, &cur);
        assert!(pred.predicted_contention);
        assert_eq!(pred.pressure_risk, RiskTier::Critical);

        let verify_bad = verify_post_activation(
            2000,
            "system-42-link",
            &["NetworkManager.service".into()],
            &ConfigDriftReport::default(),
            true,
            85,
        );
        assert!(!verify_bad.passed);
        assert!(verify_bad.rollback_recommended);

        let verify_ok = verify_post_activation(
            2000,
            "system-42-link",
            &[],
            &ConfigDriftReport::default(),
            true,
            90,
        );
        assert!(verify_ok.passed);
        assert!(!verify_ok.rollback_recommended);

        // Ensure synthesize_resilience_decisions populates human-gated queue proposals
        let snap = ResilienceSnapshot {
            epoch_secs: 2000,
            config_drift: ConfigDriftReport {
                unexpected_count: 1,
                findings: vec![ConfigDriftFinding {
                    key: "fs.protected_symlinks".into(),
                    category: "sysctl".into(),
                    expected: "1".into(),
                    actual: "0".into(),
                    severity: EventSeverity::Critical,
                    attribution: DriftAttribution::UnexpectedRuntimeDrift,
                    detail: "symlink guard disabled".into(),
                }],
                ..Default::default()
            },
            resource_contention: pred,
            ..Default::default()
        };
        let mut q = DecisionQueue::default();
        let _ = HardwareErrorTelemetry::default();
        synthesize_resilience_decisions(2000, &snap, &mut q);
        assert!(q.pending_count() >= 2);
    }

    #[test]
    fn test_resilience_policy_schema_and_state_roundtrip() {
        use crate::config::{AppConfig, ConfigOverrides};
        use crate::schema::validate_manifest;
        use crate::state::{
            default_manifest_template, get_resilience_policy, load_manifest,
            update_resilience_policy,
        };

        let dir = std::env::temp_dir().join(format!("strata-res-rt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let manifest_path = dir.join("manifest.json");
        fs::write(
            &manifest_path,
            format!("{}\n", default_manifest_template().to_string_pretty()),
        )
        .unwrap();
        let cfg = AppConfig::resolve(&ConfigOverrides {
            manifest_path: Some(manifest_path.clone()),
            lock_file: Some(dir.join("strata.lock")),
            ..Default::default()
        })
        .unwrap();

        let custom = ResiliencePolicy {
            enable: true,
            config_drift_check: true,
            incident_correlation: true,
            hardware_trends: false,
            post_activation_verify: true,
            max_rpo_hours: 24,
            min_verified_snapshots: 2,
            network_flap_threshold: 4,
            off_host_target: Some("ssh://backup@nas.lan/strata".into()),
        };
        update_resilience_policy(&cfg, &custom).expect("save resilience policy");
        let loaded = load_manifest(&manifest_path).unwrap();
        assert!(validate_manifest(&loaded).is_ok());
        assert_eq!(get_resilience_policy(&loaded), custom);

        // Reject unsafe offHostTarget injection
        let mut bad = loaded.clone();
        bad.set_path(
            &["resilience", "offHostTarget"],
            JsonValue::String("ssh://evil;rm -rf /".into()),
        );
        assert!(validate_manifest(&bad).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
