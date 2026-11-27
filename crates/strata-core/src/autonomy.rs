//! StrataOS Round 3 Autonomous Subsystems (`strata_core::autonomy`):
//!
//! 1. Unified Cross-Subsystem Decision Engine & Human-in-the-Loop Approval Queue
//!    (explainable evidence chains, confidence scoring, risk tiers, reversible proposals).
//! 2. Dependency-Aware Multi-Stage Recovery & Rollback Decision Intelligence.
//! 3. Zero-Trust Runtime Process, Capability & Hardware EDAC/MCE + DNS-Privacy Posture Auditor.
//! 4. Predictive Maintenance Gate & Cgroup v2 Resource Orchestration Policy.
//! 5. System Lifecycle Deployment Risk Assessment Engine.

use crate::hardware::PsiTelemetry;
use crate::intelligence::{
    evaluate_unit_recovery, EventDomain, EventSeverity, HealDecision, HealthSnapshot,
    SelfHealPolicy, SelfHealState, ThermalTelemetry,
};
use crate::json::JsonValue;
use crate::lock::format_unix_timestamp_utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub const DECISION_QUEUE_PATH: &str = "/run/strata/decision-queue.json";
pub const RUNTIME_AUDIT_PATH: &str = "/run/strata/runtime-audit.json";

// ── 1. Cross-Subsystem Decision Engine & Human-Approval Queue ───────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskTier {
    Low,
    Moderate,
    High,
    Critical,
}

impl RiskTier {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Moderate => "moderate",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProposalStatus {
    Pending,
    Approved,
    Deferred,
    Dismissed,
    Executed,
}

impl ProposalStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Deferred => "deferred",
            Self::Dismissed => "dismissed",
            Self::Executed => "executed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProposalActionKind {
    RollbackGeneration,
    RunStoreGc,
    PruneSnapshots,
    HardenSecurityPolicy,
    ResetQuarantine,
    DeferMaintenance,
    InvestigateProcess,
    InspectHardwareMemory,
    RemediateDrift,
    ContainIncident,
    HardwareMaintenance,
    CreateRecoveryPoint,
    RecoverNetwork,
}

impl ProposalActionKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::RollbackGeneration => "rollback-generation",
            Self::RunStoreGc => "run-store-gc",
            Self::PruneSnapshots => "prune-snapshots",
            Self::HardenSecurityPolicy => "harden-security-policy",
            Self::ResetQuarantine => "reset-quarantine",
            Self::DeferMaintenance => "defer-maintenance",
            Self::InvestigateProcess => "investigate-process",
            Self::InspectHardwareMemory => "inspect-hardware-memory",
            Self::RemediateDrift => "remediate-drift",
            Self::ContainIncident => "contain-incident",
            Self::HardwareMaintenance => "hardware-maintenance",
            Self::CreateRecoveryPoint => "create-recovery-point",
            Self::RecoverNetwork => "recover-network",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionProposal {
    pub id: String,
    pub created_epoch: u64,
    pub timestamp_utc: String,
    pub domain: EventDomain,
    pub action: ProposalActionKind,
    pub title: String,
    pub summary: String,
    /// 0..=100 confidence score derived from corroborated signals.
    pub confidence_pct: u8,
    pub risk: RiskTier,
    pub requires_human_approval: bool,
    pub reversible: bool,
    pub evidence: Vec<String>,
    pub recommended_command: Option<String>,
    pub status: ProposalStatus,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionQueue {
    pub updated_epoch: u64,
    pub proposals: Vec<DecisionProposal>,
}

impl DecisionQueue {
    /// Upserts a proposal by stable `id`, preserving human `Dismissed`/`Deferred`/`Executed`
    /// decisions so dismissed advisories do not re-spam the user on every timer tick.
    pub fn upsert(&mut self, incoming: DecisionProposal, now_epoch: u64) {
        self.updated_epoch = now_epoch;
        if let Some(existing) = self.proposals.iter_mut().find(|p| p.id == incoming.id) {
            match existing.status {
                ProposalStatus::Dismissed | ProposalStatus::Deferred | ProposalStatus::Executed => {
                    // Refresh evidence/confidence silently without overriding human choice.
                    existing.evidence = incoming.evidence;
                    existing.confidence_pct = incoming.confidence_pct;
                }
                ProposalStatus::Pending | ProposalStatus::Approved => {
                    let prev_status = existing.status;
                    *existing = incoming;
                    existing.status = prev_status;
                }
            }
        } else {
            self.proposals.push(incoming);
        }
        // Bound queue size deterministically.
        if self.proposals.len() > 64 {
            let drop_n = self.proposals.len() - 64;
            self.proposals.drain(0..drop_n);
        }
    }

    pub fn set_status(&mut self, id: &str, status: ProposalStatus, now_epoch: u64) -> bool {
        self.updated_epoch = now_epoch;
        if let Some(p) = self.proposals.iter_mut().find(|p| p.id == id) {
            p.status = status;
            true
        } else {
            false
        }
    }

    pub fn pending_count(&self) -> usize {
        self.proposals
            .iter()
            .filter(|p| p.status == ProposalStatus::Pending)
            .count()
    }
}

pub fn read_decision_queue_from(path: &Path) -> DecisionQueue {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<DecisionQueue>(&raw).ok())
        .unwrap_or_default()
}

pub fn read_decision_queue() -> DecisionQueue {
    read_decision_queue_from(Path::new(DECISION_QUEUE_PATH))
}

// ── 2. Dependency-Aware Multi-Stage Recovery & Rollback Intelligence ────────

/// Static directed dependency edges `(dependent_unit, upstream_dependencies)`.
/// When a leaf service fails, StrataOS heals failed upstream dependencies first.
pub const SERVICE_DEPENDENCIES: &[(&str, &[&str])] = &[
    (
        "tailscaled.service",
        &["NetworkManager.service", "systemd-resolved.service"],
    ),
    (
        "chronyd.service",
        &["NetworkManager.service", "systemd-resolved.service"],
    ),
    ("cups.service", &["NetworkManager.service"]),
    ("systemd-resolved.service", &["NetworkManager.service"]),
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryStepPlan {
    pub stage: usize,
    pub unit: String,
    pub reason: String,
    pub decision: HealDecision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryVerificationResult {
    pub unit: String,
    pub restart_invoked: bool,
    pub post_state: String,
    pub verified_healthy: bool,
    pub detail: String,
}

/// Computes an ordered, cycle-safe, dependency-aware multi-stage recovery plan for a set
/// of failed units using the existing Round 2 allowlist & circuit-breaker safeguards.
pub fn plan_dependency_aware_recovery(
    failed_units: &[String],
    now_epoch: u64,
    policy: &SelfHealPolicy,
    state: &mut SelfHealState,
) -> Vec<RecoveryStepPlan> {
    let failed_set: BTreeSet<&str> = failed_units.iter().map(String::as_str).collect();
    let mut ordered: Vec<(String, String)> = Vec::new();
    let mut visited: BTreeSet<String> = BTreeSet::new();

    fn visit(
        unit: &str,
        failed_set: &BTreeSet<&str>,
        visited: &mut BTreeSet<String>,
        ordered: &mut Vec<(String, String)>,
        depth: usize,
    ) {
        if depth > 6 || visited.contains(unit) {
            return;
        }
        visited.insert(unit.to_string());
        if let Some((_, deps)) = SERVICE_DEPENDENCIES.iter().find(|(u, _)| *u == unit) {
            for &dep in *deps {
                if failed_set.contains(dep) {
                    visit(dep, failed_set, visited, ordered, depth + 1);
                }
            }
        }
        let reason = if SERVICE_DEPENDENCIES
            .iter()
            .any(|(_, deps)| deps.contains(&unit))
        {
            "upstream dependency root-cause recovery".to_string()
        } else {
            "failed service recovery".to_string()
        };
        ordered.push((unit.to_string(), reason));
    }

    let mut sorted_failed: Vec<&str> = failed_set.iter().copied().collect();
    sorted_failed.sort_unstable();
    for u in sorted_failed {
        visit(u, &failed_set, &mut visited, &mut ordered, 0);
    }

    ordered
        .into_iter()
        .enumerate()
        .map(|(idx, (unit, reason))| {
            let decision = evaluate_unit_recovery(&unit, now_epoch, policy, state);
            RecoveryStepPlan {
                stage: idx + 1,
                unit,
                reason,
                decision,
            }
        })
        .collect()
}

/// Evaluates cross-boot health history, quarantined services, and active failures to determine
/// whether to emit a human-approved NixOS generation rollback proposal.
pub fn evaluate_rollback_intelligence(
    now_epoch: u64,
    recent_degraded_boots: usize,
    quarantined_units: &[String],
    failed_units_count: usize,
    previous_generation: Option<u64>,
) -> Option<DecisionProposal> {
    let mut confidence: u8 = 0;
    let mut evidence: Vec<String> = Vec::new();

    if recent_degraded_boots >= 2 {
        confidence = confidence.saturating_add(45);
        evidence.push(format!(
            "{} consecutive degraded boot attestations in /var/log/strata-boot-health.jsonl",
            recent_degraded_boots
        ));
    } else if recent_degraded_boots == 1 {
        confidence = confidence.saturating_add(20);
        evidence.push("Latest boot health attestation reported degraded state".into());
    }

    if !quarantined_units.is_empty() {
        confidence = confidence.saturating_add((quarantined_units.len() as u8 * 25).min(45));
        evidence.push(format!(
            "{} service(s) exhausted retry budget and entered quarantine: {}",
            quarantined_units.len(),
            quarantined_units.join(", ")
        ));
    }

    if failed_units_count >= 2 {
        confidence = confidence.saturating_add(15);
        evidence.push(format!(
            "{} systemd units currently failed",
            failed_units_count
        ));
    }

    if confidence < 55 {
        return None;
    }

    let target_desc = previous_generation
        .map(|g| format!("generation #{}", g))
        .unwrap_or_else(|| "previous healthy NixOS generation".into());

    Some(DecisionProposal {
        id: "rollback-degraded-generation".into(),
        created_epoch: now_epoch,
        timestamp_utc: format_unix_timestamp_utc(now_epoch),
        domain: EventDomain::SelfHeal,
        action: ProposalActionKind::RollbackGeneration,
        title: format!("Recommend Rollback to {}", target_desc),
        summary: format!(
            "Correlated boot degradation and quarantined service failures ({}% confidence). Human approval required before switching generation.",
            confidence
        ),
        confidence_pct: confidence.min(99),
        risk: RiskTier::High,
        requires_human_approval: true,
        reversible: true,
        evidence,
        recommended_command: Some(match previous_generation {
            Some(g) => format!("strata-priv-helper rollback --generation {}", g),
            None => "strata-priv-helper rollback".into(),
        }),
        status: ProposalStatus::Pending,
    })
}

// ── 3. Zero-Trust Runtime Process, Capability, EDAC & DNS-Privacy Auditor ───

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessSecurityFinding {
    pub pid: u32,
    pub comm: String,
    pub exe: String,
    pub uid: u32,
    pub rule_id: String,
    pub severity: EventSeverity,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareErrorTelemetry {
    pub edac_ce_count: u64,
    pub edac_ue_count: u64,
    pub edac_controllers: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DnsPrivacyAssessment {
    pub score: u8,
    pub provider: String,
    pub dns_over_tls: String,
    pub dnssec: String,
    pub nts_enabled: bool,
    pub summary: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeSecurityAudit {
    pub epoch_secs: u64,
    pub timestamp_utc: String,
    pub scanned_processes: usize,
    pub process_findings: Vec<ProcessSecurityFinding>,
    pub hardware_errors: HardwareErrorTelemetry,
    pub dns_privacy: Option<DnsPrivacyAssessment>,
    pub security_posture_score: u8,
    pub posture_recommendations: Vec<String>,
}

/// Evaluates a single parsed `/proc/<pid>` entry for zero-trust behavioral anomalies:
/// 1. Deleted executable still running (`(deleted)`) — fileless/in-memory execution indicator.
/// 2. Execution from ephemeral writable paths (`/tmp/`, `/dev/shm/`, `/var/tmp/`).
/// 3. Root process executing outside immutable NixOS store/wrapper paths with elevated `CapEff`.
pub fn evaluate_proc_entry(
    pid: u32,
    comm: &str,
    exe: &str,
    uid: u32,
    cap_eff_hex: &str,
    no_new_privs: bool,
) -> Vec<ProcessSecurityFinding> {
    let mut findings = Vec::new();
    if exe.is_empty() {
        return findings;
    }

    if exe.ends_with(" (deleted)") && !exe.starts_with("/nix/store/") {
        findings.push(ProcessSecurityFinding {
            pid,
            comm: comm.to_string(),
            exe: exe.to_string(),
            uid,
            rule_id: "proc_deleted_exe".into(),
            severity: EventSeverity::Critical,
            detail: format!(
                "Process '{}' (pid={}, uid={}) executing from deleted binary '{}'",
                comm, pid, uid, exe
            ),
        });
    }

    if exe.starts_with("/tmp/") || exe.starts_with("/dev/shm/") || exe.starts_with("/var/tmp/") {
        findings.push(ProcessSecurityFinding {
            pid,
            comm: comm.to_string(),
            exe: exe.to_string(),
            uid,
            rule_id: "proc_untrusted_tmp_exec".into(),
            severity: EventSeverity::Critical,
            detail: format!(
                "Process '{}' (pid={}, uid={}) executing from writable temporary directory '{}'",
                comm, pid, uid, exe
            ),
        });
    }

    let cap_bits = u64::from_str_radix(cap_eff_hex.trim(), 16).unwrap_or(0);
    let trusted_nix_path = exe.starts_with("/nix/store/")
        || exe.starts_with("/run/current-system/")
        || exe.starts_with("/run/wrappers/");
    if uid == 0 && !trusted_nix_path && cap_bits != 0 && !no_new_privs {
        findings.push(ProcessSecurityFinding {
            pid,
            comm: comm.to_string(),
            exe: exe.to_string(),
            uid,
            rule_id: "proc_untrusted_root_caps".into(),
            severity: EventSeverity::Warn,
            detail: format!(
                "Root process '{}' (pid={}) outside /nix/store holds CapEff=0x{:x} without NoNewPrivs",
                comm, pid, cap_bits
            ),
        });
    }

    findings
}

fn parse_proc_status_fields(raw: &str) -> (String, u32, String, bool) {
    let mut comm = String::new();
    let mut uid = u32::MAX;
    let mut cap_eff = String::new();
    let mut nnp = false;
    for line in raw.lines() {
        if let Some(v) = line.strip_prefix("Name:") {
            comm = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Uid:") {
            if let Some(euid) = v
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse::<u32>().ok())
            {
                uid = euid;
            }
        } else if let Some(v) = line.strip_prefix("CapEff:") {
            cap_eff = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("NoNewPrivs:") {
            nnp = v.trim() == "1";
        }
    }
    (comm, uid, cap_eff, nnp)
}

/// Scans `/proc` in pure Rust with zero subprocesses to detect zero-trust process anomalies.
pub fn scan_proc_zero_trust(proc_root: &Path) -> (usize, Vec<ProcessSecurityFinding>) {
    let mut scanned = 0usize;
    let mut findings = Vec::new();
    let Ok(entries) = fs::read_dir(proc_root) else {
        return (0, findings);
    };
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let Some(pid) = fname.to_str().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let p = entry.path();
        let Ok(status_raw) = fs::read_to_string(p.join("status")) else {
            continue;
        };
        let exe = fs::read_link(p.join("exe"))
            .map(|e| e.display().to_string())
            .unwrap_or_default();
        if exe.is_empty() {
            // Kernel thread (no userland executable)
            continue;
        }
        scanned += 1;
        let (comm, uid, cap_eff, nnp) = parse_proc_status_fields(&status_raw);
        let fallback_uid = if uid == u32::MAX {
            fs::metadata(&p).map(|m| m.uid()).unwrap_or(0)
        } else {
            uid
        };
        findings.extend(evaluate_proc_entry(
            pid,
            &comm,
            &exe,
            fallback_uid,
            &cap_eff,
            nnp,
        ));
    }
    (scanned, findings)
}

/// Reads Linux EDAC hardware memory controller corrected/uncorrected error counters (zero subprocesses).
pub fn read_edac_memory_errors_in(edac_root: &Path) -> HardwareErrorTelemetry {
    let mut out = HardwareErrorTelemetry::default();
    let Ok(entries) = fs::read_dir(edac_root) else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("mc") {
            continue;
        }
        let p = entry.path();
        out.edac_controllers += 1;
        if let Ok(ce) = fs::read_to_string(p.join("ce_count")) {
            out.edac_ce_count += ce.trim().parse::<u64>().unwrap_or(0);
        }
        if let Ok(ue) = fs::read_to_string(p.join("ue_count")) {
            out.edac_ue_count += ue.trim().parse::<u64>().unwrap_or(0);
        }
    }
    out
}

/// Assesses declarative DNS & time-sync privacy/security posture from `manifest.json`.
pub fn assess_dns_privacy(doc: &JsonValue) -> DnsPrivacyAssessment {
    let hardening = doc
        .get_path(&["security", "hardening"])
        .and_then(|v| v.as_str())
        .unwrap_or("standard");
    let provider = doc
        .get_path(&["network", "dns"])
        .and_then(|v| v.as_str())
        .unwrap_or("system")
        .to_string();
    let dot = doc
        .get_path(&["network", "dnsOverTls"])
        .and_then(|v| v.as_str())
        .unwrap_or("opportunistic")
        .to_string();
    let dnssec = doc
        .get_path(&["network", "dnssec"])
        .and_then(|v| v.as_str())
        .unwrap_or("allow-downgrade")
        .to_string();
    let nts = doc
        .get_path(&["network", "nts"])
        .and_then(|v| v.as_bool())
        .unwrap_or(hardening == "strict");

    let mut score: u8 = 25;
    if provider != "system" {
        score += 15;
    }
    score += match dot.as_str() {
        "strict" => 30,
        "opportunistic" => 15,
        _ => 0,
    };
    score += match dnssec.as_str() {
        "strict" => 15,
        "allow-downgrade" => 8,
        _ => 0,
    };
    if nts {
        score += 15;
    }

    let summary = format!(
        "DNS={} · DoT={} · DNSSEC={} · Chrony NTS={}",
        provider,
        dot,
        dnssec,
        if nts { "on" } else { "off" }
    );
    DnsPrivacyAssessment {
        score: score.min(100),
        provider,
        dns_over_tls: dot,
        dnssec,
        nts_enabled: nts,
        summary,
    }
}

/// Computes continuous 0..100 Security Posture score and actionable recommendations.
pub fn assess_security_posture(
    doc: &JsonValue,
    process_findings: &[ProcessSecurityFinding],
    integrity_findings_count: usize,
) -> (u8, Vec<String>) {
    let mut score: i32 = 100;
    let mut recs = Vec::new();

    let profile = doc
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop");
    let hardening = doc
        .get_path(&["security", "hardening"])
        .and_then(|v| v.as_str())
        .unwrap_or("standard");
    let fw = doc
        .get_path(&["security", "firewall"])
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let apparmor = doc
        .get_path(&["security", "apparmor"])
        .and_then(|v| v.as_bool())
        .unwrap_or(hardening == "strict");
    let auditd = doc
        .get_path(&["security", "auditd"])
        .and_then(|v| v.as_bool())
        .unwrap_or(hardening == "strict");
    let ssh_on = doc
        .get_path(&["security", "ssh", "enable"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let ssh_pw = doc
        .get_path(&["security", "ssh", "passwordAuthentication"])
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let ssh_keys = doc.get_string_list(&["security", "ssh", "authorizedKeys"]);

    if !fw {
        score -= 25;
        recs.push("Re-enable nftables host firewall (security.firewall = true)".into());
    }
    if hardening == "relaxed" {
        score -= 15;
        recs.push("Elevate kernel hardening from 'relaxed' to 'standard' or 'strict'".into());
    }
    if !apparmor {
        score -= 8;
        recs.push("Enable AppArmor MAC confinement (security.apparmor = true)".into());
    }
    if !auditd && (profile == "server" || hardening == "strict") {
        score -= 8;
        recs.push(
            "Enable Linux Audit Framework (security.auditd = true) for secrets/manifest trails"
                .into(),
        );
    }
    if ssh_on && ssh_pw {
        score -= 12;
        if !ssh_keys.is_empty() {
            recs.push(
                "SSH keys are configured — disable security.ssh.passwordAuthentication".into(),
            );
        } else {
            recs.push("Add an Ed25519 SSH key and disable passwordAuthentication".into());
        }
    }

    let dns_priv = assess_dns_privacy(doc);
    if dns_priv.score < 55 {
        score -= 6;
        recs.push(
            "Configure DNS-over-TLS + Chrony NTS to eliminate plaintext DNS/NTP MITM risk".into(),
        );
    }

    score -= (integrity_findings_count as i32 * 20).min(40);
    for pf in process_findings {
        score -= match pf.severity {
            EventSeverity::Critical => 20,
            EventSeverity::Warn => 8,
            EventSeverity::Info => 0,
        };
    }

    (score.clamp(0, 100) as u8, recs)
}

pub fn read_runtime_audit_from(path: &Path) -> Option<RuntimeSecurityAudit> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<RuntimeSecurityAudit>(&raw).ok()
}

pub fn read_runtime_audit() -> Option<RuntimeSecurityAudit> {
    read_runtime_audit_from(Path::new(RUNTIME_AUDIT_PATH))
}

// ── 4. Predictive Maintenance Gate & Cgroup v2 Resource Orchestration ───────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrchestrationPolicy {
    pub enable: bool,
    pub background_cpu_weight: i64,
    pub background_io_weight: i64,
    pub background_memory_high_pct: i64,
    pub interactive_memory_low_pct: i64,
    pub defer_maintenance_on_battery: bool,
    pub defer_maintenance_psi_limit: i64,
    pub runtime_process_audit: bool,
}

impl Default for OrchestrationPolicy {
    fn default() -> Self {
        Self {
            enable: true,
            background_cpu_weight: 25,
            background_io_weight: 25,
            background_memory_high_pct: 40,
            interactive_memory_low_pct: 20,
            defer_maintenance_on_battery: true,
            defer_maintenance_psi_limit: 15,
            runtime_process_audit: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaintenanceGateDecision {
    pub allowed: bool,
    pub reasons: Vec<String>,
}

/// Decides whether heavy background maintenance (`strata-btrfs-balance`, `nix-gc`, `fstrim`)
/// should execute now or defer to protect interactive responsiveness, battery, and thermals.
pub fn evaluate_maintenance_gate(
    psi: &PsiTelemetry,
    thermal: &ThermalTelemetry,
    load1: f32,
    policy: &OrchestrationPolicy,
    thermal_guard_c: i64,
) -> MaintenanceGateDecision {
    let mut blockers = Vec::new();
    if policy.defer_maintenance_on_battery && thermal.ac_online == Some(false) {
        blockers.push("running on battery power (AC Mains offline)".into());
    }
    let psi_lim = policy.defer_maintenance_psi_limit as f32;
    if psi.available && psi.cpu_some.avg10 >= psi_lim {
        blockers.push(format!(
            "CPU PSI stall {:.1}% >= gate limit {:.0}%",
            psi.cpu_some.avg10, psi_lim
        ));
    }
    if psi.available && psi.io_some.avg10 >= psi_lim {
        blockers.push(format!(
            "I/O PSI stall {:.1}% >= gate limit {:.0}%",
            psi.io_some.avg10, psi_lim
        ));
    }
    if psi.available && psi.memory_some.avg10 >= psi_lim {
        blockers.push(format!(
            "Memory PSI stall {:.1}% >= gate limit {:.0}%",
            psi.memory_some.avg10, psi_lim
        ));
    }
    if let Some(temp) = thermal.peak_temp_c {
        let soft_cap = (thermal_guard_c - 5).max(60) as f32;
        if temp >= soft_cap {
            blockers.push(format!(
                "Peak temperature {:.1}°C >= maintenance ceiling {:.0}°C",
                temp, soft_cap
            ));
        }
    }
    if load1 >= 3.5 {
        blockers.push(format!("Elevated system load1 ({:.2} >= 3.50)", load1));
    }
    MaintenanceGateDecision {
        allowed: blockers.is_empty(),
        reasons: blockers,
    }
}

// ── 5. System Lifecycle Deployment Risk Assessment ──────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentRiskFactor {
    pub key: String,
    pub weight: u8,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentRiskAssessment {
    pub score: u8,
    pub tier: RiskTier,
    pub recommend_boot_only: bool,
    pub require_pre_rebuild_snapshot: bool,
    pub factors: Vec<DeploymentRiskFactor>,
    pub summary: String,
}

/// Analyzes pending canonical manifest change keys `(key, before, after)` to score
/// deployment blast radius and recommend safe activation strategies (`--boot` vs `switch`).
pub fn assess_deployment_risk(changes: &[(String, String, String)]) -> DeploymentRiskAssessment {
    if changes.is_empty() {
        return DeploymentRiskAssessment {
            score: 0,
            tier: RiskTier::Low,
            recommend_boot_only: false,
            require_pre_rebuild_snapshot: false,
            factors: Vec::new(),
            summary: "No pending configuration drift detected.".into(),
        };
    }

    let mut score: u16 = 0;
    let mut boot_only = false;
    let mut need_snap = false;
    let mut factors = Vec::new();

    for (key, before, after) in changes {
        let (w, msg, b_only, snap) = if key.starts_with("storage.disk")
            || key.starts_with("storage.encryption")
            || key.starts_with("storage.tpm2Unlock")
        {
            (
                40u8,
                format!(
                    "Storage/LUKS/TPM change ({}: {} -> {}) affects early boot initrd",
                    key, before, after
                ),
                true,
                true,
            )
        } else if key == "hardware.kernel"
            || key.starts_with("hardware.gpu")
            || key.starts_with("hardware.prime")
        {
            (
                30,
                format!(
                    "Kernel/GPU driver change ({}: {} -> {}) requires clean reboot",
                    key, before, after
                ),
                true,
                true,
            )
        } else if key == "security.firewall" && after == "false" {
            (
                35,
                "Disabling host nftables firewall widens inbound attack surface".into(),
                false,
                true,
            )
        } else if key.starts_with("security.ssh")
            || key == "security.hardening"
            || key == "security.apparmor"
        {
            (
                22,
                format!(
                    "Security/SSH posture mutation ({}: {} -> {})",
                    key, before, after
                ),
                false,
                true,
            )
        } else if key == "profile" || key == "desktop.enable" {
            (
                28,
                format!(
                    "System role/desktop switch ({}: {} -> {}) alters active services",
                    key, before, after
                ),
                true,
                true,
            )
        } else if key.starts_with("persistence.") {
            (
                20,
                format!("Stateless persistence topology change ({})", key),
                true,
                true,
            )
        } else if key.starts_with("network.dns")
            || key == "network.nts"
            || key == "network.tailscale"
        {
            (
                14,
                format!("Network resolver/VPN topology change ({})", key),
                false,
                false,
            )
        } else if key == "extraPackages" {
            (
                6,
                "Declarative system package set updated".into(),
                false,
                false,
            )
        } else {
            (4, format!("Configuration update ({})", key), false, false)
        };

        score += w as u16;
        boot_only |= b_only;
        need_snap |= snap;
        factors.push(DeploymentRiskFactor {
            key: key.clone(),
            weight: w,
            detail: msg,
        });
    }

    let final_score = score.min(100) as u8;
    let tier = if final_score >= 65 {
        RiskTier::Critical
    } else if final_score >= 35 {
        RiskTier::High
    } else if final_score >= 15 {
        RiskTier::Moderate
    } else {
        RiskTier::Low
    };
    let summary = if boot_only {
        format!(
            "{} deployment risk ({}/100 across {} change(s)) — staged --boot activation + pre-rebuild snapshot recommended.",
            tier.as_str().to_uppercase(),
            final_score,
            changes.len()
        )
    } else {
        format!(
            "{} deployment risk ({}/100 across {} change(s)) — safe for live switch activation.",
            tier.as_str().to_uppercase(),
            final_score,
            changes.len()
        )
    };

    DeploymentRiskAssessment {
        score: final_score,
        tier,
        recommend_boot_only: boot_only,
        require_pre_rebuild_snapshot: need_snap,
        factors,
        summary,
    }
}

/// Synthesizes cross-subsystem proposals from a live `HealthSnapshot`, `RuntimeSecurityAudit`,
/// and boot-health history into the human-approval `DecisionQueue`.
pub fn synthesize_cross_subsystem_decisions(
    now_epoch: u64,
    snapshot: &HealthSnapshot,
    runtime_audit: &RuntimeSecurityAudit,
    recent_degraded_boots: usize,
    previous_generation: Option<u64>,
    queue: &mut DecisionQueue,
) {
    // 1. Rollback decision intelligence
    if let Some(rb) = evaluate_rollback_intelligence(
        now_epoch,
        recent_degraded_boots,
        &snapshot.quarantined_units,
        snapshot.sample.failed_units_count,
        previous_generation,
    ) {
        queue.upsert(rb, now_epoch);
    }

    // 2. Correlated storage exhaustion -> Store GC or Snapshot Prune proposal
    for fc in &snapshot.storage.forecasts {
        if fc.severity != EventSeverity::Info {
            let is_nix = fc.mount_point == "/nix";
            let (id, action, title, cmd) = if is_nix {
                (
                    "gc-nix-store-forecast".to_string(),
                    ProposalActionKind::RunStoreGc,
                    "Run Nix Store Garbage Collection".to_string(),
                    "strata-priv-helper clean-generations --keep 5 --optimise".to_string(),
                )
            } else {
                (
                    "prune-persist-snapshots-forecast".to_string(),
                    ProposalActionKind::PruneSnapshots,
                    "Prune Oldest /persist Btrfs Snapshots".to_string(),
                    "strata-priv-helper snapshot-prune --keep 7".to_string(),
                )
            };
            queue.upsert(
                DecisionProposal {
                    id,
                    created_epoch: now_epoch,
                    timestamp_utc: format_unix_timestamp_utc(now_epoch),
                    domain: EventDomain::Storage,
                    action,
                    title,
                    summary: format!(
                        "{} at {}% capacity ({:.1} MiB/day growth). Reclaim space proactively before exhaustion.",
                        fc.mount_point, fc.used_pct, fc.growth_mib_per_day
                    ),
                    confidence_pct: if fc.severity == EventSeverity::Critical { 94 } else { 80 },
                    risk: RiskTier::Moderate,
                    requires_human_approval: true,
                    reversible: false,
                    evidence: vec![format!(
                        "Forecast severity={} · days_to_95%={:?}",
                        fc.severity.as_str(),
                        fc.days_until_95pct
                    )],
                    recommended_command: Some(cmd),
                    status: ProposalStatus::Pending,
                },
                now_epoch,
            );
        }
    }

    // 3. Zero-trust runtime process anomaly proposal
    if !runtime_audit.process_findings.is_empty() {
        let top = &runtime_audit.process_findings[0];
        queue.upsert(
            DecisionProposal {
                id: format!("proc-anomaly-{}-{}", top.rule_id, top.pid),
                created_epoch: now_epoch,
                timestamp_utc: format_unix_timestamp_utc(now_epoch),
                domain: EventDomain::Security,
                action: ProposalActionKind::InvestigateProcess,
                title: format!(
                    "Investigate Suspicious Process '{}' (PID {})",
                    top.comm, top.pid
                ),
                summary: top.detail.clone(),
                confidence_pct: if top.severity == EventSeverity::Critical {
                    92
                } else {
                    76
                },
                risk: RiskTier::High,
                requires_human_approval: true,
                reversible: true,
                evidence: runtime_audit
                    .process_findings
                    .iter()
                    .take(4)
                    .map(|f| f.detail.clone())
                    .collect(),
                recommended_command: Some(format!(
                    "ps -fp {} && ls -l /proc/{}/exe",
                    top.pid, top.pid
                )),
                status: ProposalStatus::Pending,
            },
            now_epoch,
        );
    }

    // 4. Hardware EDAC memory error correlation
    if runtime_audit.hardware_errors.edac_ue_count > 0
        || runtime_audit.hardware_errors.edac_ce_count >= 10
    {
        let ue = runtime_audit.hardware_errors.edac_ue_count;
        let ce = runtime_audit.hardware_errors.edac_ce_count;
        queue.upsert(
            DecisionProposal {
                id: "hardware-edac-memory-errors".into(),
                created_epoch: now_epoch,
                timestamp_utc: format_unix_timestamp_utc(now_epoch),
                domain: EventDomain::Anomaly,
                action: ProposalActionKind::InspectHardwareMemory,
                title: "Hardware Memory (EDAC/ECC) Errors Detected".into(),
                summary: format!(
                    "Kernel EDAC reported {} uncorrected and {} corrected memory errors across {} controller(s).",
                    ue, ce, runtime_audit.hardware_errors.edac_controllers
                ),
                confidence_pct: if ue > 0 { 98 } else { 82 },
                risk: if ue > 0 { RiskTier::Critical } else { RiskTier::High },
                requires_human_approval: true,
                reversible: true,
                evidence: vec![format!("edac_ue_count={}, edac_ce_count={}", ue, ce)],
                recommended_command: Some("dmesg | grep -iE 'edac|mce|hardware error'".into()),
                status: ProposalStatus::Pending,
            },
            now_epoch,
        );
    }

    // 5. Security posture advisory when posture < 75
    if runtime_audit.security_posture_score < 75
        && !runtime_audit.posture_recommendations.is_empty()
    {
        queue.upsert(
            DecisionProposal {
                id: "security-posture-hardening".into(),
                created_epoch: now_epoch,
                timestamp_utc: format_unix_timestamp_utc(now_epoch),
                domain: EventDomain::Security,
                action: ProposalActionKind::HardenSecurityPolicy,
                title: format!(
                    "Strengthen Host Security Posture ({}/100)",
                    runtime_audit.security_posture_score
                ),
                summary: runtime_audit.posture_recommendations[0].clone(),
                confidence_pct: 86,
                risk: RiskTier::Moderate,
                requires_human_approval: true,
                reversible: true,
                evidence: runtime_audit.posture_recommendations.clone(),
                recommended_command: None,
                status: ProposalStatus::Pending,
            },
            now_epoch,
        );
    }

    // 6. Quarantined unit reset advisory
    if !snapshot.quarantined_units.is_empty() {
        queue.upsert(
            DecisionProposal {
                id: format!("reset-quarantine-{}", snapshot.quarantined_units.join(",")),
                created_epoch: now_epoch,
                timestamp_utc: format_unix_timestamp_utc(now_epoch),
                domain: EventDomain::SelfHeal,
                action: ProposalActionKind::ResetQuarantine,
                title: format!(
                    "Inspect & Reset {} Quarantined Service(s)",
                    snapshot.quarantined_units.len()
                ),
                summary: format!(
                    "Automated restarts halted for: {}",
                    snapshot.quarantined_units.join(", ")
                ),
                confidence_pct: 90,
                risk: RiskTier::Moderate,
                requires_human_approval: true,
                reversible: true,
                evidence: snapshot.quarantined_units.clone(),
                recommended_command: Some(format!(
                    "systemctl status {}",
                    snapshot.quarantined_units.join(" ")
                )),
                status: ProposalStatus::Pending,
            },
            now_epoch,
        );
    }
}

/// Counts trailing consecutive degraded boots from `/var/log/strata-boot-health.jsonl`.
pub fn count_recent_degraded_boots(boot_health_jsonl: &str) -> usize {
    let mut degraded = 0usize;
    for line in boot_health_jsonl.lines().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if v.get("ok").and_then(|b| b.as_bool()) == Some(false) {
                degraded += 1;
            } else {
                break;
            }
        }
    }
    degraded
}

/// Helper map for quick lookup of dependency chains in tests and UI.
pub fn dependency_map() -> HashMap<&'static str, &'static [&'static str]> {
    SERVICE_DEPENDENCIES.iter().copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::PsiMetric;

    #[test]
    fn test_dependency_aware_recovery_orders_upstream_before_leaf() {
        let policy = SelfHealPolicy::default();
        let mut state = SelfHealState::default();
        let failed = vec![
            "tailscaled.service".to_string(),
            "systemd-resolved.service".to_string(),
            "NetworkManager.service".to_string(),
        ];
        let plan = plan_dependency_aware_recovery(&failed, 2000, &policy, &mut state);
        assert_eq!(plan.len(), 3);
        assert_eq!(plan[0].unit, "NetworkManager.service");
        assert_eq!(plan[1].unit, "systemd-resolved.service");
        assert_eq!(plan[2].unit, "tailscaled.service");
        assert!(matches!(
            plan[0].decision,
            HealDecision::ExecuteRestart { .. }
        ));
    }

    #[test]
    fn test_rollback_intelligence_and_decision_queue_human_override() {
        let log = "{\"ok\":true}\n{\"ok\":false}\n{\"ok\":false}\n";
        assert_eq!(count_recent_degraded_boots(log), 2);

        let rb = evaluate_rollback_intelligence(
            5000,
            2,
            &["NetworkManager.service".into()],
            2,
            Some(41),
        )
        .expect("should propose rollback");
        assert!(rb.requires_human_approval && rb.confidence_pct >= 80);
        assert_eq!(rb.action, ProposalActionKind::RollbackGeneration);

        let mut q = DecisionQueue::default();
        q.upsert(rb.clone(), 5000);
        assert_eq!(q.pending_count(), 1);
        assert!(q.set_status(&rb.id, ProposalStatus::Dismissed, 5010));
        assert_eq!(q.pending_count(), 0);
        // Re-upserting must respect human dismissal
        q.upsert(rb, 5060);
        assert_eq!(q.pending_count(), 0);
    }

    #[test]
    fn test_zero_trust_process_edac_dns_privacy_and_posture() {
        let f1 = evaluate_proc_entry(
            4242,
            "dropper",
            "/tmp/payload",
            1000,
            "0000000000000000",
            false,
        );
        assert!(f1.iter().any(|f| f.rule_id == "proc_untrusted_tmp_exec"));

        let f2 = evaluate_proc_entry(
            4243,
            "ghost",
            "/usr/bin/foo (deleted)",
            0,
            "0000003fffffffff",
            false,
        );
        assert!(f2.iter().any(|f| f.rule_id == "proc_deleted_exe"));
        assert!(f2.iter().any(|f| f.rule_id == "proc_untrusted_root_caps"));

        let clean = evaluate_proc_entry(
            1,
            "systemd",
            "/nix/store/abc-systemd/lib/systemd/systemd",
            0,
            "0000003fffffffff",
            false,
        );
        assert!(clean.is_empty());

        let doc = JsonValue::parse(
            r#"{
              "profile": "server",
              "security": { "hardening": "relaxed", "firewall": false, "ssh": { "enable": true, "passwordAuthentication": true, "authorizedKeys": ["ssh-ed25519 AAAA test@host"] } },
              "network": { "dns": "system", "dnsOverTls": "off", "dnssec": "off", "nts": false }
            }"#,
        )
        .unwrap();
        let dns = assess_dns_privacy(&doc);
        assert_eq!(dns.score, 25);
        let (posture, recs) = assess_security_posture(&doc, &f1, 0);
        assert!(posture < 50);
        assert!(recs.len() >= 4);

        // Synthetic EDAC sysfs check
        let dir = std::env::temp_dir().join(format!("strata-edac-{}", std::process::id()));
        let mc0 = dir.join("mc0");
        fs::create_dir_all(&mc0).unwrap();
        fs::write(mc0.join("ce_count"), "12\n").unwrap();
        fs::write(mc0.join("ue_count"), "1\n").unwrap();
        let edac = read_edac_memory_errors_in(&dir);
        assert_eq!(edac.edac_controllers, 1);
        assert_eq!(edac.edac_ce_count, 12);
        assert_eq!(edac.edac_ue_count, 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_maintenance_gate_and_deployment_risk_assessment() {
        let pol = OrchestrationPolicy::default();
        let idle_psi = PsiTelemetry {
            available: true,
            cpu_some: PsiMetric {
                avg10: 2.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let ac_cool = ThermalTelemetry {
            zones: Vec::new(),
            peak_temp_c: Some(52.0),
            ac_online: Some(true),
        };
        assert!(evaluate_maintenance_gate(&idle_psi, &ac_cool, 0.5, &pol, 85).allowed);

        let battery_hot = ThermalTelemetry {
            zones: Vec::new(),
            peak_temp_c: Some(82.0),
            ac_online: Some(false),
        };
        let blocked = evaluate_maintenance_gate(&idle_psi, &battery_hot, 4.0, &pol, 85);
        assert!(!blocked.allowed);
        assert!(blocked.reasons.len() >= 3);

        let high_risk = assess_deployment_risk(&[
            (
                "hardware.kernel".into(),
                "\"lts\"".into(),
                "\"latest\"".into(),
            ),
            ("storage.encryption".into(), "false".into(), "true".into()),
        ]);
        assert_eq!(high_risk.tier, RiskTier::Critical);
        assert!(high_risk.recommend_boot_only);
        assert!(high_risk.require_pre_rebuild_snapshot);

        let low_risk = assess_deployment_risk(&[(
            "extraPackages".into(),
            "[]".into(),
            "[\"ripgrep\"]".into(),
        )]);
        assert_eq!(low_risk.tier, RiskTier::Low);
        assert!(!low_risk.recommend_boot_only);
    }

    #[test]
    fn test_orchestration_policy_schema_and_state_roundtrip() {
        use crate::config::{AppConfig, ConfigOverrides};
        use crate::schema::validate_manifest;
        use crate::state::{
            default_manifest_template, get_orchestration_policy, load_manifest,
            update_orchestration_policy,
        };

        let dir = std::env::temp_dir().join(format!("strata-orch-rt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let manifest_path = dir.join("manifest.json");
        fs::write(
            &manifest_path,
            format!("{}\n", default_manifest_template().to_string_pretty()),
        )
        .unwrap();
        let lock_path = dir.join("strata.lock");
        let cfg = AppConfig::resolve(&ConfigOverrides {
            manifest_path: Some(manifest_path.clone()),
            lock_file: Some(lock_path),
            ..Default::default()
        })
        .unwrap();

        let custom = OrchestrationPolicy {
            enable: true,
            background_cpu_weight: 20,
            background_io_weight: 15,
            background_memory_high_pct: 35,
            interactive_memory_low_pct: 25,
            defer_maintenance_on_battery: false,
            defer_maintenance_psi_limit: 20,
            runtime_process_audit: false,
        };
        update_orchestration_policy(&cfg, &custom).expect("roundtrip save succeeds");
        let loaded = load_manifest(&manifest_path).unwrap();
        assert!(validate_manifest(&loaded).is_ok());
        assert_eq!(get_orchestration_policy(&loaded), custom);

        // Out-of-range orchestration field must be rejected by schema validator
        let mut invalid = loaded.clone();
        invalid.set_path(
            &["orchestration", "backgroundMemoryHighPct"],
            JsonValue::Number(95.0),
        );
        assert!(validate_manifest(&invalid).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
