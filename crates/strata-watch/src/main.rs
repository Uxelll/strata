//! StrataOS Autonomous Intelligence, Self-Healing, Zero-Trust Audit & Resource Orchestration Engine (`strata-watch`).
//!
//! Zero-GUI Rust binary invoked periodically by `strata-watch.timer`, on-demand by
//! `strata-watch-heal@.service` (`OnFailure=`), and as an `ExecCondition=` predictive
//! maintenance gate for heavy background services (`strata-btrfs-balance`, `fstrim`).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use strata_core::autonomy::{
    assess_dns_privacy, assess_security_posture, count_recent_degraded_boots,
    evaluate_maintenance_gate, plan_dependency_aware_recovery, read_decision_queue_from,
    read_edac_memory_errors_in, read_runtime_audit_from, scan_proc_zero_trust,
    synthesize_cross_subsystem_decisions, DecisionProposal, ProposalActionKind, ProposalStatus,
    RiskTier, RuntimeSecurityAudit, DECISION_QUEUE_PATH,
};
use strata_core::config::{AppConfig, ConfigOverrides};
use strata_core::intelligence::{
    append_ring_jsonl, check_integrity_baseline, classify_workload_and_power,
    collect_telemetry_sample, compute_health_score, correlate_security_log_lines,
    count_active_network_interfaces, count_resolv_nameservers, detect_anomalies,
    evaluate_network_health, evaluate_unit_recovery, forecast_mount_exhaustion_days,
    has_default_ipv4_route, parse_btrfs_dev_stats, read_health_snapshot_from,
    read_nvme_sysfs_health, read_ring_jsonl, verify_secrets_permissions_in, BtrfsErrorStats,
    EventDomain, EventSeverity, HealDecision, HealthEvent, HealthSnapshot, IntegrityBaseline,
    NetworkHealthKind, SecurityIntelligenceReport, SelfHealMode, SelfHealPolicy, SelfHealState,
    StorageIntelligenceReport, TelemetrySample, DEFAULT_EVENT_CAP, DEFAULT_TELEMETRY_CAP,
    HEALTH_SNAPSHOT_PATH,
};
use strata_core::lock::format_unix_timestamp_utc;
use strata_core::resilience::{
    assess_disaster_recovery_in, correlate_security_incidents, detect_runtime_config_drift_in,
    evaluate_hardware_reliability, evaluate_network_resilience, predict_resource_contention,
    read_activation_verify_from, read_net_interface_stats_in, read_resilience_snapshot_from,
    synthesize_resilience_decisions, verify_post_activation, ActivationVerifyReport,
    ConfigDriftReport, HardwareReliabilityReport, HardwareTrendSample, ResilienceSnapshot,
    ResilienceState, ACTIVATION_VERIFY_PATH, DEFAULT_HARDWARE_TREND_CAP, DEFAULT_INCIDENT_CAP,
    RESILIENCE_SNAPSHOT_PATH,
};
use strata_core::state::{
    get_intelligence_policy, get_orchestration_policy, get_recovery_policy, get_resilience_policy,
    load_or_default_manifest, IntelligencePolicy,
};
use strata_core::VERSION;

struct TickPaths {
    manifest_override: Option<PathBuf>,
    persist_root: PathBuf,
    state_dir: PathBuf,
    log_dir: PathBuf,
    dry_run: bool,
    json_out: bool,
}

impl Default for TickPaths {
    fn default() -> Self {
        Self {
            manifest_override: None,
            persist_root: PathBuf::from("/persist"),
            state_dir: PathBuf::from("/run/strata"),
            log_dir: PathBuf::from("/var/log"),
            dry_run: false,
            json_out: false,
        }
    }
}

struct ParsedArgs {
    paths: TickPaths,
    unit: Option<String>,
    proposal_id: Option<String>,
    action: Option<String>,
    strict: bool,
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_json_atomic<T: serde::Serialize>(path: &Path, val: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {}", parent.display(), e))?;
    }
    let body = serde_json::to_string_pretty(val)
        .map_err(|e| format!("failed to serialize json: {}", e))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, format!("{}\n", body).as_bytes())
        .map_err(|e| format!("failed to write {}: {}", tmp.display(), e))?;
    fs::rename(&tmp, path).map_err(|e| format!("failed to rename {}: {}", path.display(), e))?;
    Ok(())
}

fn query_failed_units() -> Vec<String> {
    match Command::new("systemctl")
        .args(["--failed", "--no-legend", "--plain"])
        .output()
    {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let clean = line.trim().trim_start_matches('●').trim();
                clean.split_whitespace().next().map(str::to_string)
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn verify_unit_active(unit: &str) -> (String, bool) {
    match Command::new("systemctl").args(["is-active", unit]).output() {
        Ok(out) => {
            let st = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let healthy = out.status.success() && st == "active";
            (if st.is_empty() { "unknown".into() } else { st }, healthy)
        }
        Err(_) => ("unavailable".into(), false),
    }
}

fn read_previous_nixos_generation() -> Option<u64> {
    let profiles_dir = Path::new("/nix/var/nix/profiles");
    let current_num = fs::read_link(profiles_dir.join("system"))
        .ok()
        .and_then(|p| p.file_name().and_then(|s| s.to_str()).map(str::to_string))
        .and_then(|name| {
            name.strip_prefix("system-")
                .and_then(|s| s.strip_suffix("-link"))
                .and_then(|n| n.parse::<u64>().ok())
        });
    let mut gens: Vec<u64> = fs::read_dir(profiles_dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.strip_prefix("system-")
                .and_then(|s| s.strip_suffix("-link"))
                .and_then(|n| n.parse::<u64>().ok())
        })
        .collect();
    gens.sort_unstable();
    gens.dedup();
    match current_num {
        Some(cur) => gens.into_iter().rfind(|&g| g < cur),
        None => {
            if gens.len() >= 2 {
                Some(gens[gens.len() - 2])
            } else {
                None
            }
        }
    }
}

fn read_btrfs_errors(persist_root: &Path) -> BtrfsErrorStats {
    if !persist_root.exists() {
        return BtrfsErrorStats::default();
    }
    match Command::new("btrfs")
        .args(["device", "stats"])
        .arg(persist_root)
        .output()
    {
        Ok(out) if out.status.success() => {
            parse_btrfs_dev_stats(&String::from_utf8_lossy(&out.stdout))
        }
        _ => BtrfsErrorStats::default(),
    }
}

fn inspect_snapshots_sla(
    persist_root: &Path,
    schedule: &str,
    now: u64,
) -> (usize, Option<u64>, bool) {
    let snap_dir = persist_root.join(".snapshots");
    let Ok(entries) = fs::read_dir(&snap_dir) else {
        return (0, None, true);
    };
    let mut count = 0usize;
    let mut newest_epoch = 0u64;
    for entry in entries.flatten() {
        if entry.path().is_dir() {
            count += 1;
            if let Ok(meta) = entry.metadata() {
                if let Ok(m) = meta.modified() {
                    if let Ok(dur) = m.duration_since(UNIX_EPOCH) {
                        newest_epoch = newest_epoch.max(dur.as_secs());
                    }
                }
            }
        }
    }
    if count == 0 || newest_epoch == 0 {
        return (count, None, count > 0);
    }
    let age_hours = now.saturating_sub(newest_epoch) / 3600;
    let max_hours = match schedule {
        "hourly" => 4,
        "weekly" => 240,
        _ => 36,
    };
    (count, Some(age_hours), age_hours <= max_hours)
}

fn collect_recent_security_logs() -> Vec<String> {
    match Command::new("journalctl")
        .args(["-n", "120", "--no-pager", "-o", "cat"])
        .output()
    {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

fn probe_local_dns_health() -> (Option<bool>, Option<u64>) {
    let started = Instant::now();
    match Command::new("resolvectl").args(["status"]).output() {
        Ok(out) if out.status.success() => {
            let ms = started.elapsed().as_millis() as u64;
            let text = String::from_utf8_lossy(&out.stdout);
            let ok = text.contains("DNS Servers:") || text.contains("Current DNS Server:");
            (Some(ok), Some(ms))
        }
        _ => (None, None),
    }
}

fn to_self_heal_policy(ip: &IntelligencePolicy) -> SelfHealPolicy {
    SelfHealPolicy {
        enable: ip.self_heal_enable,
        mode: SelfHealMode::parse(&ip.self_heal_mode).unwrap_or(SelfHealMode::Safe),
        interval_secs: ip.interval_secs,
        cooldown_secs: ip.cooldown_secs,
        max_retries_per_hour: ip.max_retries_per_hour,
    }
}

fn load_self_heal_state(path: &Path) -> SelfHealState {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<SelfHealState>(&raw).ok())
        .unwrap_or_default()
}

fn load_integrity_baseline(path: &Path) -> IntegrityBaseline {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<IntegrityBaseline>(&raw).ok())
        .unwrap_or_default()
}

fn load_resilience_state(path: &Path) -> ResilienceState {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<ResilienceState>(&raw).ok())
        .unwrap_or_default()
}

fn load_activated_manifest() -> Option<strata_core::json::JsonValue> {
    let raw = fs::read_to_string("/etc/strata/activated-manifest.json").ok()?;
    strata_core::json::JsonValue::parse(&raw).ok()
}

fn read_current_nixos_generation() -> String {
    fs::read_link("/nix/var/nix/profiles/system")
        .ok()
        .and_then(|p| p.file_name().and_then(|s| s.to_str()).map(str::to_string))
        .unwrap_or_else(|| "current-system".into())
}

fn run_emergency_snapshot_reclaim(persist_root: &Path, dry_run: bool) -> Option<String> {
    let snap_dir = persist_root.join(".snapshots");
    let Ok(entries) = fs::read_dir(&snap_dir) else {
        return None;
    };
    let mut autos: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("auto-"))
        })
        .collect();
    autos.sort();
    if autos.len() <= 2 {
        return None;
    }
    let oldest = &autos[0];
    if dry_run {
        return Some(format!(
            "[dry-run] would reclaim oldest snapshot {}",
            oldest.display()
        ));
    }
    match Command::new("btrfs")
        .args(["subvolume", "delete"])
        .arg(oldest)
        .output()
    {
        Ok(out) if out.status.success() => Some(format!(
            "reclaimed oldest auto snapshot {}",
            oldest.display()
        )),
        _ => None,
    }
}

fn run_tick(paths: &TickPaths) -> Result<HealthSnapshot, String> {
    let now = now_epoch_secs();
    let mut cfg = AppConfig::resolve(&ConfigOverrides::default()).map_err(|e| e.to_string())?;
    if let Some(ref mp) = paths.manifest_override {
        cfg.manifest_path.value = mp.clone();
    }
    let doc = load_or_default_manifest(&cfg);
    let intel_pol = get_intelligence_policy(&doc);
    let orch_pol = get_orchestration_policy(&doc);
    let rec_pol = get_recovery_policy(&doc);
    let heal_pol = to_self_heal_policy(&intel_pol);

    let telemetry_ring_path = paths.log_dir.join("strata-telemetry.jsonl");
    let event_ledger_path = paths.log_dir.join("strata-events.jsonl");
    let boot_health_log_path = paths.log_dir.join("strata-boot-health.jsonl");
    let heal_state_path = paths.state_dir.join("self-heal-state.json");
    let baseline_path = paths.state_dir.join("integrity-baseline.json");
    let snapshot_path = paths.state_dir.join("health-snapshot.json");
    let runtime_audit_path = paths.state_dir.join("runtime-audit.json");
    let decision_queue_path = paths.state_dir.join("decision-queue.json");

    let mut heal_state = load_self_heal_state(&heal_state_path);
    let mut baseline = load_integrity_baseline(&baseline_path);
    let mut decision_queue = read_decision_queue_from(&decision_queue_path);
    let history: Vec<TelemetrySample> =
        read_ring_jsonl(&telemetry_ring_path, DEFAULT_TELEMETRY_CAP);

    let failed_units = query_failed_units();
    let (sample, psi, thermal) =
        collect_telemetry_sample(now, &paths.persist_root, failed_units.len());

    let mut events: Vec<HealthEvent> = Vec::new();
    let mut recent_actions: Vec<String> = Vec::new();

    // 1. Statistical Anomaly Detection
    let anomalies = detect_anomalies(&history, &sample, intel_pol.thermal_guard_c as f32);
    for a in &anomalies {
        events.push(HealthEvent::new(
            now,
            EventDomain::Anomaly,
            a.severity,
            format!("anomaly_{}", a.metric),
            a.detail.clone(),
            None,
        ));
    }

    // 2. Proactive Storage Intelligence & Exhaustion Forecasting
    let mut storage_report = StorageIntelligenceReport::default();
    if intel_pol.storage_intelligence {
        let mut persist_series: Vec<(u64, u64)> = history
            .iter()
            .filter(|s| s.persist_total_mib > 0)
            .map(|s| (s.epoch_secs, s.persist_used_mib))
            .collect();
        if sample.persist_total_mib > 0 {
            persist_series.push((sample.epoch_secs, sample.persist_used_mib));
            storage_report
                .forecasts
                .push(forecast_mount_exhaustion_days(
                    &paths.persist_root.display().to_string(),
                    &persist_series,
                    sample.persist_total_mib,
                ));
        }

        let mut nix_series: Vec<(u64, u64)> = history
            .iter()
            .filter(|s| s.nix_total_mib > 0)
            .map(|s| (s.epoch_secs, s.nix_used_mib))
            .collect();
        if sample.nix_total_mib > 0 {
            nix_series.push((sample.epoch_secs, sample.nix_used_mib));
            storage_report
                .forecasts
                .push(forecast_mount_exhaustion_days(
                    "/nix",
                    &nix_series,
                    sample.nix_total_mib,
                ));
        }

        storage_report.disks = read_nvme_sysfs_health();
        storage_report.btrfs_errors = read_btrfs_errors(&paths.persist_root);
        let (snap_cnt, snap_age, sla_ok) =
            inspect_snapshots_sla(&paths.persist_root, &rec_pol.schedule, now);
        storage_report.snapshot_count = snap_cnt;
        storage_report.newest_snapshot_age_hours = snap_age;
        storage_report.snapshot_sla_ok = sla_ok;

        if storage_report.btrfs_errors.total_errors() > 0 {
            events.push(HealthEvent::new(
                now,
                EventDomain::Storage,
                EventSeverity::Critical,
                "btrfs_device_errors",
                format!(
                    "Btrfs reported {} I/O or corruption error(s) on {}",
                    storage_report.btrfs_errors.total_errors(),
                    paths.persist_root.display()
                ),
                None,
            ));
        }
        for fc in &storage_report.forecasts {
            if fc.severity != EventSeverity::Info {
                let mut action = None;
                if fc.mount_point == paths.persist_root.display().to_string()
                    && fc.severity == EventSeverity::Critical
                    && heal_pol.enable
                    && heal_pol.mode == SelfHealMode::Aggressive
                {
                    if let Some(msg) =
                        run_emergency_snapshot_reclaim(&paths.persist_root, paths.dry_run)
                    {
                        recent_actions.push(msg.clone());
                        action = Some(msg);
                    }
                }
                events.push(HealthEvent::new(
                    now,
                    EventDomain::Storage,
                    fc.severity,
                    "storage_capacity_forecast",
                    match fc.days_until_95pct {
                        Some(d) => format!(
                            "{} at {}% ({:.1} MiB/day, ~{:.1} days until 95% full)",
                            fc.mount_point, fc.used_pct, fc.growth_mib_per_day, d
                        ),
                        None => format!("{} at {}% capacity", fc.mount_point, fc.used_pct),
                    },
                    action,
                ));
            }
        }
    }

    // 3. Runtime Security Integrity & Threat Correlation
    let mut security_report = SecurityIntelligenceReport::default();
    if intel_pol.security_integrity_monitor {
        let secrets_dir = paths.persist_root.join("secrets");
        security_report
            .integrity_findings
            .extend(verify_secrets_permissions_in(&secrets_dir));
        let tracked = [
            Path::new("/run/current-system/sw/share/polkit-1/actions/org.strataos.desktop.policy"),
            Path::new("/etc/strata/activated-manifest.json"),
        ];
        security_report
            .integrity_findings
            .extend(check_integrity_baseline(&tracked, &mut baseline));
        security_report.baseline_tracked_files = baseline.digests.len();

        let logs = collect_recent_security_logs();
        security_report.threats = correlate_security_log_lines(&logs);

        for f in &security_report.integrity_findings {
            events.push(HealthEvent::new(
                now,
                EventDomain::Security,
                f.severity,
                "integrity_drift",
                format!("{}: {}", f.target, f.detail),
                None,
            ));
        }
        for t in &security_report.threats {
            events.push(HealthEvent::new(
                now,
                EventDomain::Security,
                t.severity,
                t.rule_id.clone(),
                t.summary.clone(),
                None,
            ));
        }
    }

    // 4. Adaptive Thermal & PSI Workload Management
    let perf_report = classify_workload_and_power(
        &psi,
        sample.load1,
        &thermal,
        intel_pol.performance_adaptive,
        intel_pol.thermal_guard_c,
    );
    if intel_pol.performance_adaptive {
        let min_dwell = 180u64;
        let is_thermal_guard =
            perf_report.workload == strata_core::intelligence::WorkloadClass::ThermalGuard;
        let dwell_ok = heal_state
            .last_power_change_epoch
            .is_none_or(|t| now.saturating_sub(t) >= min_dwell);
        let changed = heal_state.last_power_profile.as_deref()
            != Some(perf_report.recommended_power_profile.as_str());
        if changed && (is_thermal_guard || dwell_ok) {
            let applied = if paths.dry_run {
                true
            } else {
                Command::new("powerprofilesctl")
                    .args(["set", &perf_report.recommended_power_profile])
                    .status()
                    .is_ok_and(|s| s.success())
            };
            if applied {
                heal_state.last_power_profile = Some(perf_report.recommended_power_profile.clone());
                heal_state.last_power_change_epoch = Some(now);
                let act = format!(
                    "{}set power profile -> {}",
                    if paths.dry_run { "[dry-run] " } else { "" },
                    perf_report.recommended_power_profile
                );
                recent_actions.push(act.clone());
                events.push(HealthEvent::new(
                    now,
                    EventDomain::Performance,
                    if is_thermal_guard {
                        EventSeverity::Warn
                    } else {
                        EventSeverity::Info
                    },
                    "adaptive_power_profile",
                    perf_report.reason.clone(),
                    Some(act),
                ));
            }
        }
    }

    // 5. Network Intelligence & Connectivity Watchdog
    let active_ifaces = count_active_network_interfaces();
    let route_raw = fs::read_to_string("/proc/net/route").unwrap_or_default();
    let has_route = has_default_ipv4_route(&route_raw);
    let resolv_raw = fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    let ns_count = count_resolv_nameservers(&resolv_raw);
    let (dns_ok, dns_ms) = if intel_pol.network_watchdog && active_ifaces > 0 && has_route {
        probe_local_dns_health()
    } else {
        (None, None)
    };
    let net_report = evaluate_network_health(active_ifaces, has_route, ns_count, dns_ok, dns_ms);
    if intel_pol.network_watchdog && net_report.state == NetworkHealthKind::DegradedDns {
        let mut act: Option<String> = None;
        if heal_pol.enable && heal_pol.mode != SelfHealMode::Observe {
            if paths.dry_run {
                act = Some("[dry-run] resolvectl flush-caches".into());
            } else if Command::new("resolvectl")
                .arg("flush-caches")
                .status()
                .is_ok_and(|s| s.success())
            {
                act = Some("flushed systemd-resolved DNS cache".into());
            }
        }
        if let Some(ref a) = act {
            recent_actions.push(a.clone());
        }
        events.push(HealthEvent::new(
            now,
            EventDomain::Network,
            EventSeverity::Warn,
            "network_dns_degraded",
            net_report.detail.clone(),
            act,
        ));
    }

    // 6. Dependency-Aware Multi-Stage Self-Healing with Post-Recovery Verification
    let recovery_plan =
        plan_dependency_aware_recovery(&failed_units, now, &heal_pol, &mut heal_state);
    for step in &recovery_plan {
        match &step.decision {
            HealDecision::ExecuteRestart {
                unit,
                attempt_in_window,
            } => {
                if paths.dry_run {
                    let outcome = format!(
                        "[dry-run] stage {} ({}) would restart {} (attempt {})",
                        step.stage, step.reason, unit, attempt_in_window
                    );
                    recent_actions.push(outcome.clone());
                    events.push(HealthEvent::new(
                        now,
                        EventDomain::SelfHeal,
                        EventSeverity::Warn,
                        "unit_auto_restart",
                        format!("Stage {} recovery planned for {}", step.stage, unit),
                        Some(outcome),
                    ));
                } else {
                    let restart_ok = Command::new("systemctl")
                        .args(["restart", unit])
                        .status()
                        .is_ok_and(|s| s.success());
                    let (post_state, verified) = verify_unit_active(unit);
                    let outcome = if restart_ok && verified {
                        format!(
                            "stage {} restarted {} (attempt {}) — verified active",
                            step.stage, unit, attempt_in_window
                        )
                    } else {
                        format!(
                            "stage {} restarted {} (attempt {}) — post-check state={}",
                            step.stage, unit, attempt_in_window, post_state
                        )
                    };
                    recent_actions.push(outcome.clone());
                    events.push(HealthEvent::new(
                        now,
                        EventDomain::SelfHeal,
                        if verified {
                            EventSeverity::Warn
                        } else {
                            EventSeverity::Critical
                        },
                        if verified {
                            "unit_recovery_verified"
                        } else {
                            "unit_recovery_unverified"
                        },
                        format!(
                            "Dependency-aware recovery stage {} ({}) for {}",
                            step.stage, step.reason, unit
                        ),
                        Some(outcome),
                    ));
                }
            }
            HealDecision::Quarantined {
                unit,
                attempts_in_hour,
            } => {
                events.push(HealthEvent::new(
                    now,
                    EventDomain::SelfHeal,
                    EventSeverity::Critical,
                    "unit_quarantined",
                    format!(
                        "Quarantined {} after {} restarts within 1h — manual intervention required",
                        unit, attempts_in_hour
                    ),
                    None,
                ));
            }
            HealDecision::ObserveOnly { unit } => {
                events.push(HealthEvent::new(
                    now,
                    EventDomain::SelfHeal,
                    EventSeverity::Warn,
                    "unit_failed_observe",
                    format!("Detected failed unit {} (observe-only mode)", unit),
                    None,
                ));
            }
            HealDecision::RejectedNotAllowlisted { .. } | HealDecision::SkippedCooldown { .. } => {}
        }
    }

    // 7. Zero-Trust Runtime Process, Capability, EDAC Hardware & DNS-Privacy Posture Audit
    let (scanned_processes, process_findings) = if orch_pol.runtime_process_audit {
        scan_proc_zero_trust(Path::new("/proc"))
    } else {
        (0, Vec::new())
    };
    let hardware_errors = read_edac_memory_errors_in(Path::new("/sys/devices/system/edac/mc"));
    let dns_privacy = Some(assess_dns_privacy(&doc));
    let (security_posture_score, posture_recommendations) = assess_security_posture(
        &doc,
        &process_findings,
        security_report.integrity_findings.len(),
    );

    for pf in &process_findings {
        events.push(HealthEvent::new(
            now,
            EventDomain::Security,
            pf.severity,
            pf.rule_id.clone(),
            pf.detail.clone(),
            None,
        ));
    }
    if hardware_errors.edac_ue_count > 0 || hardware_errors.edac_ce_count >= 10 {
        events.push(HealthEvent::new(
            now,
            EventDomain::Anomaly,
            if hardware_errors.edac_ue_count > 0 {
                EventSeverity::Critical
            } else {
                EventSeverity::Warn
            },
            "hardware_edac_errors",
            format!(
                "EDAC reported {} uncorrected / {} corrected RAM errors across {} controller(s)",
                hardware_errors.edac_ue_count,
                hardware_errors.edac_ce_count,
                hardware_errors.edac_controllers
            ),
            None,
        ));
    }

    let runtime_audit = RuntimeSecurityAudit {
        epoch_secs: now,
        timestamp_utc: format_unix_timestamp_utc(now),
        scanned_processes,
        process_findings,
        hardware_errors,
        dns_privacy,
        security_posture_score,
        posture_recommendations,
    };

    let mut quarantined_units: Vec<String> = heal_state
        .units
        .values()
        .filter(|u| u.quarantined)
        .map(|u| u.unit.clone())
        .collect();
    quarantined_units.sort();

    let health_score = compute_health_score(
        &anomalies,
        &storage_report,
        &security_report,
        &net_report,
        &quarantined_units,
        failed_units.len(),
    );

    let snapshot = HealthSnapshot {
        epoch_secs: now,
        timestamp_utc: format_unix_timestamp_utc(now),
        health_score,
        sample: sample.clone(),
        anomalies,
        storage: storage_report,
        security: security_report,
        performance: perf_report,
        network: net_report,
        self_heal_policy: heal_pol,
        quarantined_units,
        recent_actions,
    };

    // 8. Round 4 Predictive Resilience, Drift, Incident Correlation, DR & Contention
    let res_pol = get_resilience_policy(&doc);
    let res_state_path = paths.state_dir.join("resilience-state.json");
    let res_snap_path = paths.state_dir.join("resilience-snapshot.json");
    let hw_trend_path = paths.log_dir.join("strata-hardware-trends.jsonl");
    let incident_ledger_path = paths.log_dir.join("strata-incidents.jsonl");

    let mut res_state = load_resilience_state(&res_state_path);
    let activated_doc = load_activated_manifest();
    let mounts_raw = fs::read_to_string("/proc/mounts").unwrap_or_default();

    let config_drift = if res_pol.enable && res_pol.config_drift_check {
        detect_runtime_config_drift_in(
            &doc,
            activated_doc.as_ref(),
            Path::new("/proc/sys"),
            &mounts_raw,
            Path::new("/sys/module/apparmor/parameters/enabled"),
            &failed_units,
        )
    } else {
        ConfigDriftReport::default()
    };

    for df in &config_drift.findings {
        if df.attribution == strata_core::resilience::DriftAttribution::UnexpectedRuntimeDrift {
            events.push(HealthEvent::new(
                now,
                EventDomain::Security,
                df.severity,
                "runtime_config_drift",
                df.detail.clone(),
                None,
            ));
        }
    }

    let incidents = if res_pol.enable && res_pol.incident_correlation {
        correlate_security_incidents(now, &snapshot.security, &runtime_audit, &config_drift)
    } else {
        Vec::new()
    };
    for inc in &incidents {
        events.push(HealthEvent::new(
            now,
            EventDomain::Security,
            inc.severity,
            inc.rule_id.clone(),
            inc.title.clone(),
            None,
        ));
        let _ = append_ring_jsonl(&incident_ledger_path, inc, DEFAULT_INCIDENT_CAP);
    }

    let max_nvme_temp_c = snapshot
        .storage
        .disks
        .iter()
        .filter_map(|d| d.temperature_c)
        .reduce(f32::max);
    let nvme_unhealthy_count = snapshot.storage.disks.iter().filter(|d| !d.healthy).count();
    let hw_sample = HardwareTrendSample {
        epoch_secs: now,
        timestamp_utc: format_unix_timestamp_utc(now),
        peak_temp_c: thermal.peak_temp_c,
        max_nvme_temp_c,
        nvme_unhealthy_count,
        edac_ce_count: runtime_audit.hardware_errors.edac_ce_count,
        edac_ue_count: runtime_audit.hardware_errors.edac_ue_count,
    };
    let hardware_reliability = if res_pol.enable && res_pol.hardware_trends {
        let hw_hist: Vec<HardwareTrendSample> =
            read_ring_jsonl(&hw_trend_path, DEFAULT_HARDWARE_TREND_CAP);
        let rep =
            evaluate_hardware_reliability(&hw_hist, &hw_sample, intel_pol.thermal_guard_c as f32);
        let _ = append_ring_jsonl(&hw_trend_path, &hw_sample, DEFAULT_HARDWARE_TREND_CAP);
        rep
    } else {
        HardwareReliabilityReport {
            reliability_score: 100,
            ..Default::default()
        }
    };

    let persist_used_pct = sample
        .persist_used_mib
        .saturating_mul(100)
        .checked_div(sample.persist_total_mib)
        .unwrap_or(0)
        .min(100) as u8;
    let disaster_recovery =
        assess_disaster_recovery_in(&paths.persist_root, now, &res_pol, persist_used_pct);

    let net_ifaces = read_net_interface_stats_in(Path::new("/sys/class/net"));
    let vpn_expected = doc
        .get_path(&["network", "tailscale"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let vpn_sock = Path::new("/run/tailscale/tailscaled.sock").exists();
    let network_resilience = evaluate_network_resilience(
        now,
        snapshot.network.state,
        &net_ifaces,
        vpn_expected,
        vpn_sock,
        res_pol.network_flap_threshold,
        &mut res_state,
    );
    if network_resilience.flapping {
        events.push(HealthEvent::new(
            now,
            EventDomain::Network,
            EventSeverity::Warn,
            "network_resilience_flapping",
            network_resilience
                .warnings
                .first()
                .cloned()
                .unwrap_or_else(|| "Recurring network instability detected".into()),
            None,
        ));
    }

    let resource_contention = predict_resource_contention(&history, &sample);

    let resilience_snap = ResilienceSnapshot {
        epoch_secs: now,
        timestamp_utc: format_unix_timestamp_utc(now),
        config_drift,
        incidents,
        hardware_reliability,
        disaster_recovery,
        network_resilience,
        resource_contention,
    };

    // 9. Cross-Subsystem Decision Engine & Rollback Intelligence
    let boot_health_raw = fs::read_to_string(&boot_health_log_path).unwrap_or_default();
    let recent_degraded_boots = count_recent_degraded_boots(&boot_health_raw);
    let prev_gen = read_previous_nixos_generation();
    synthesize_cross_subsystem_decisions(
        now,
        &snapshot,
        &runtime_audit,
        recent_degraded_boots,
        prev_gen,
        &mut decision_queue,
    );
    if res_pol.enable {
        synthesize_resilience_decisions(now, &resilience_snap, &mut decision_queue);
    }

    // Persist state & bounded ring buffers (best-effort on log_dir if unprivileged)
    write_json_atomic(&heal_state_path, &heal_state)?;
    write_json_atomic(&baseline_path, &baseline)?;
    write_json_atomic(&snapshot_path, &snapshot)?;
    write_json_atomic(&runtime_audit_path, &runtime_audit)?;
    write_json_atomic(&res_state_path, &res_state)?;
    write_json_atomic(&res_snap_path, &resilience_snap)?;
    write_json_atomic(&decision_queue_path, &decision_queue)?;
    let _ = append_ring_jsonl(&telemetry_ring_path, &sample, DEFAULT_TELEMETRY_CAP);
    for ev in &events {
        let _ = append_ring_jsonl(&event_ledger_path, ev, DEFAULT_EVENT_CAP);
    }

    Ok(snapshot)
}

fn run_verify_activation(paths: &TickPaths) -> Result<ActivationVerifyReport, String> {
    let now = now_epoch_secs();
    let mut cfg = AppConfig::resolve(&ConfigOverrides::default()).map_err(|e| e.to_string())?;
    if let Some(ref mp) = paths.manifest_override {
        cfg.manifest_path.value = mp.clone();
    }
    let doc = load_or_default_manifest(&cfg);
    let activated_doc = load_activated_manifest();
    let failed_units = query_failed_units();
    let mounts_raw = fs::read_to_string("/proc/mounts").unwrap_or_default();
    let drift = detect_runtime_config_drift_in(
        &doc,
        activated_doc.as_ref(),
        Path::new("/proc/sys"),
        &mounts_raw,
        Path::new("/sys/module/apparmor/parameters/enabled"),
        &failed_units,
    );
    let persist_ok = paths.persist_root.exists() && fs::read_dir(&paths.persist_root).is_ok();
    let audit_path = paths.state_dir.join("runtime-audit.json");
    let posture = read_runtime_audit_from(&audit_path)
        .map(|a| a.security_posture_score)
        .unwrap_or_else(|| assess_security_posture(&doc, &[], 0).0);
    let gen = read_current_nixos_generation();

    let report = verify_post_activation(now, &gen, &failed_units, &drift, persist_ok, posture);
    let out_path = if paths.state_dir == Path::new("/run/strata") {
        PathBuf::from(ACTIVATION_VERIFY_PATH)
    } else {
        paths.state_dir.join("activation-verify.json")
    };
    write_json_atomic(&out_path, &report)?;

    if !report.passed {
        let q_path = if paths.state_dir == Path::new("/run/strata") {
            PathBuf::from(DECISION_QUEUE_PATH)
        } else {
            paths.state_dir.join("decision-queue.json")
        };
        let mut q = read_decision_queue_from(&q_path);
        let prev_gen = read_previous_nixos_generation();
        q.upsert(
            DecisionProposal {
                id: "rollback-failed-activation".into(),
                created_epoch: now,
                timestamp_utc: format_unix_timestamp_utc(now),
                domain: EventDomain::SelfHeal,
                action: ProposalActionKind::RollbackGeneration,
                title: format!("Post-Activation Failed for {} — Recommend Rollback", gen),
                summary: report.summary.clone(),
                confidence_pct: 94,
                risk: RiskTier::High,
                requires_human_approval: true,
                reversible: true,
                evidence: report.failed_checks.clone(),
                recommended_command: Some(match prev_gen {
                    Some(g) => format!("strata-priv-helper rollback --generation {}", g),
                    None => "strata-priv-helper rollback".into(),
                }),
                status: ProposalStatus::Pending,
            },
            now,
        );
        let _ = write_json_atomic(&q_path, &q);
        let ev = HealthEvent::new(
            now,
            EventDomain::SelfHeal,
            EventSeverity::Critical,
            "activation_verify_failed",
            report.summary.clone(),
            None,
        );
        let _ = append_ring_jsonl(
            &paths.log_dir.join("strata-events.jsonl"),
            &ev,
            DEFAULT_EVENT_CAP,
        );
    }

    Ok(report)
}

fn run_heal_unit(unit: &str, paths: &TickPaths) -> Result<String, String> {
    let now = now_epoch_secs();
    let mut cfg = AppConfig::resolve(&ConfigOverrides::default()).map_err(|e| e.to_string())?;
    if let Some(ref mp) = paths.manifest_override {
        cfg.manifest_path.value = mp.clone();
    }
    let doc = load_or_default_manifest(&cfg);
    let intel_pol = get_intelligence_policy(&doc);
    let heal_pol = to_self_heal_policy(&intel_pol);
    let heal_state_path = paths.state_dir.join("self-heal-state.json");
    let event_ledger_path = paths.log_dir.join("strata-events.jsonl");

    let mut state = load_self_heal_state(&heal_state_path);
    let decision = evaluate_unit_recovery(unit, now, &heal_pol, &mut state);
    write_json_atomic(&heal_state_path, &state)?;

    let (sev, code, msg, act) = match decision {
        HealDecision::ExecuteRestart {
            unit,
            attempt_in_window,
        } => {
            let outcome = if paths.dry_run {
                format!(
                    "[dry-run] would restart {} (attempt {})",
                    unit, attempt_in_window
                )
            } else {
                let restarted = Command::new("systemctl")
                    .args(["restart", &unit])
                    .status()
                    .is_ok_and(|s| s.success());
                let (post_state, verified) = verify_unit_active(&unit);
                if restarted && verified {
                    format!(
                        "restarted {} (attempt {}) — verified active",
                        unit, attempt_in_window
                    )
                } else {
                    format!(
                        "restarted {} (attempt {}) — post-check state={}",
                        unit, attempt_in_window, post_state
                    )
                }
            };
            (
                EventSeverity::Warn,
                "onfailure_auto_restart",
                format!("OnFailure hook handled {}", unit),
                Some(outcome),
            )
        }
        HealDecision::Quarantined {
            unit,
            attempts_in_hour,
        } => (
            EventSeverity::Critical,
            "onfailure_quarantined",
            format!(
                "Unit {} quarantined ({} retries/1h)",
                unit, attempts_in_hour
            ),
            None,
        ),
        HealDecision::SkippedCooldown {
            unit,
            remaining_secs,
        } => (
            EventSeverity::Info,
            "onfailure_cooldown",
            format!("Unit {} in cooldown ({}s remaining)", unit, remaining_secs),
            None,
        ),
        HealDecision::ObserveOnly { unit } => (
            EventSeverity::Warn,
            "onfailure_observe",
            format!("Unit {} failed (observe-only mode)", unit),
            None,
        ),
        HealDecision::RejectedNotAllowlisted { unit } => (
            EventSeverity::Info,
            "onfailure_not_allowlisted",
            format!("Unit {} is not in self-heal allowlist", unit),
            None,
        ),
    };

    let ev = HealthEvent::new(
        now,
        EventDomain::SelfHeal,
        sev,
        code,
        msg.clone(),
        act.clone(),
    );
    let _ = append_ring_jsonl(&event_ledger_path, &ev, DEFAULT_EVENT_CAP);
    Ok(match act {
        Some(a) => format!("{}: {}", msg, a),
        None => msg,
    })
}

fn run_maintenance_gate(paths: &TickPaths) -> Result<(bool, String), String> {
    let now = now_epoch_secs();
    let mut cfg = AppConfig::resolve(&ConfigOverrides::default()).map_err(|e| e.to_string())?;
    if let Some(ref mp) = paths.manifest_override {
        cfg.manifest_path.value = mp.clone();
    }
    let doc = load_or_default_manifest(&cfg);
    let intel_pol = get_intelligence_policy(&doc);
    let orch_pol = get_orchestration_policy(&doc);
    let (sample, psi, thermal) = collect_telemetry_sample(now, &paths.persist_root, 0);
    let gate = evaluate_maintenance_gate(
        &psi,
        &thermal,
        sample.load1,
        &orch_pol,
        intel_pol.thermal_guard_c,
    );
    let out = if paths.json_out {
        serde_json::to_string_pretty(&gate).unwrap_or_else(|_| "{}".into())
    } else if gate.allowed {
        format!(
            "maintenance-gate ALLOW (load1={:.2}, psi_io={:.1}%, psi_mem={:.1}%)",
            sample.load1, psi.io_some.avg10, psi.memory_some.avg10
        )
    } else {
        format!("maintenance-gate DEFER: {}", gate.reasons.join("; "))
    };
    Ok((gate.allowed, out))
}

fn run_decide(paths: &TickPaths, id: &str, action: &str) -> Result<String, String> {
    let status = match action {
        "approve" => ProposalStatus::Approved,
        "defer" => ProposalStatus::Deferred,
        "dismiss" => ProposalStatus::Dismissed,
        other => {
            return Err(format!(
                "invalid --action '{}' (expected approve, defer, or dismiss)",
                other
            ))
        }
    };
    let now = now_epoch_secs();
    let queue_path = if paths.state_dir == Path::new("/run/strata") {
        PathBuf::from(DECISION_QUEUE_PATH)
    } else {
        paths.state_dir.join("decision-queue.json")
    };
    let mut queue = read_decision_queue_from(&queue_path);
    if !queue.set_status(id, status, now) {
        return Err(format!(
            "proposal '{}' not found in {}",
            id,
            queue_path.display()
        ));
    }
    write_json_atomic(&queue_path, &queue)?;
    let event_ledger_path = paths.log_dir.join("strata-events.jsonl");
    let ev = HealthEvent::new(
        now,
        EventDomain::SelfHeal,
        EventSeverity::Info,
        "human_decision_override",
        format!(
            "Human operator marked proposal '{}' as {}",
            id,
            status.as_str()
        ),
        Some(action.to_string()),
    );
    let _ = append_ring_jsonl(&event_ledger_path, &ev, DEFAULT_EVENT_CAP);
    Ok(format!("Proposal '{}' marked {}.", id, status.as_str()))
}

fn parse_common_flags(args: &[String]) -> Result<ParsedArgs, String> {
    let mut paths = TickPaths::default();
    let mut unit = None;
    let mut proposal_id = None;
    let mut action = None;
    let mut strict = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--manifest" => {
                i += 1;
                paths.manifest_override = Some(PathBuf::from(
                    args.get(i).ok_or("--manifest requires a path")?,
                ));
            }
            "--persist-root" => {
                i += 1;
                paths.persist_root =
                    PathBuf::from(args.get(i).ok_or("--persist-root requires a path")?);
            }
            "--state-dir" => {
                i += 1;
                paths.state_dir = PathBuf::from(args.get(i).ok_or("--state-dir requires a path")?);
            }
            "--log-dir" => {
                i += 1;
                paths.log_dir = PathBuf::from(args.get(i).ok_or("--log-dir requires a path")?);
            }
            "--unit" => {
                i += 1;
                unit = Some(args.get(i).ok_or("--unit requires a unit name")?.clone());
            }
            "--id" => {
                i += 1;
                proposal_id = Some(args.get(i).ok_or("--id requires a proposal id")?.clone());
            }
            "--action" => {
                i += 1;
                action = Some(
                    args.get(i)
                        .ok_or("--action requires approve|defer|dismiss")?
                        .clone(),
                );
            }
            "--dry-run" => paths.dry_run = true,
            "--json" => paths.json_out = true,
            "--strict" => strict = true,
            other => return Err(format!("unknown flag '{}'", other)),
        }
        i += 1;
    }
    Ok(ParsedArgs {
        paths,
        unit,
        proposal_id,
        action,
        strict,
    })
}

fn run_self_test() -> Result<String, String> {
    let dir = env::temp_dir().join(format!("strata-watch-selftest-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let persist_dir = dir.join("persist");
    fs::create_dir_all(&persist_dir).map_err(|e| e.to_string())?;
    let paths = TickPaths {
        manifest_override: None,
        persist_root: persist_dir,
        state_dir: dir.join("run"),
        log_dir: dir.join("log"),
        dry_run: true,
        json_out: false,
    };
    let snap = run_tick(&paths)?;
    let reloaded = read_health_snapshot_from(&paths.state_dir.join("health-snapshot.json"))
        .ok_or("failed to reload written health-snapshot.json")?;
    assert_eq!(reloaded.health_score, snap.health_score);

    let audit = read_runtime_audit_from(&paths.state_dir.join("runtime-audit.json"))
        .ok_or("failed to reload written runtime-audit.json")?;
    assert!(audit.security_posture_score <= 100);

    let res_snap = read_resilience_snapshot_from(&paths.state_dir.join("resilience-snapshot.json"))
        .ok_or("failed to reload written resilience-snapshot.json")?;
    assert!(res_snap.hardware_reliability.reliability_score <= 100);

    let act_rep = run_verify_activation(&paths)?;
    let reloaded_act = read_activation_verify_from(&paths.state_dir.join("activation-verify.json"))
        .ok_or("failed to reload written activation-verify.json")?;
    assert_eq!(reloaded_act.generation, act_rep.generation);

    // Seed synthetic decision proposal and exercise human `decide` override roundtrip
    let q_path = paths.state_dir.join("decision-queue.json");
    let mut q = read_decision_queue_from(&q_path);
    q.upsert(
        DecisionProposal {
            id: "selftest-proposal".into(),
            created_epoch: snap.epoch_secs,
            timestamp_utc: snap.timestamp_utc.clone(),
            domain: EventDomain::SelfHeal,
            action: ProposalActionKind::DeferMaintenance,
            title: "Self-Test Proposal".into(),
            summary: "Verifies human approval queue persistence".into(),
            confidence_pct: 90,
            risk: RiskTier::Low,
            requires_human_approval: true,
            reversible: true,
            evidence: vec!["self-test".into()],
            recommended_command: None,
            status: ProposalStatus::Pending,
        },
        snap.epoch_secs,
    );
    write_json_atomic(&q_path, &q)?;
    let decide_msg = run_decide(&paths, "selftest-proposal", "dismiss")?;
    assert!(decide_msg.contains("dismissed"));

    let (_gate_allowed, gate_msg) = run_maintenance_gate(&paths)?;
    let heal_msg = run_heal_unit("chronyd.service", &paths)?;
    let _ = fs::remove_dir_all(&dir);
    Ok(format!(
        "strata-watch {} self-test OK (score={}, posture={}/100, hw={}/100, procs={}, workload={}, net={}, gate='{}', heal='{}')",
        VERSION,
        snap.health_score,
        audit.security_posture_score,
        res_snap.hardware_reliability.reliability_score,
        audit.scanned_processes,
        snap.performance.workload.as_str(),
        snap.network.state.as_str(),
        gate_msg,
        heal_msg
    ))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        eprintln!(
            "Usage: strata-watch <tick|heal-unit|status|resilience|verify-activation|maintenance-gate|decisions|decide|self-test> [flags]"
        );
        return ExitCode::from(2);
    };

    match cmd {
        "self-test" => match run_self_test() {
            Ok(msg) => {
                println!("{}", msg);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("strata-watch self-test failed: {}", e);
                ExitCode::FAILURE
            }
        },
        "tick" => match parse_common_flags(&args[1..]).and_then(|parsed| {
            let json_out = parsed.paths.json_out;
            run_tick(&parsed.paths).map(|s| (s, json_out))
        }) {
            Ok((snap, json_out)) => {
                if json_out {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&snap).unwrap_or_else(|_| "{}".into())
                    );
                } else {
                    println!(
                        "strata-watch tick OK (score={}, anomalies={}, workload={}, net={}, actions={})",
                        snap.health_score,
                        snap.anomalies.len(),
                        snap.performance.workload.as_str(),
                        snap.network.state.as_str(),
                        snap.recent_actions.len()
                    );
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("strata-watch tick error: {}", e);
                ExitCode::FAILURE
            }
        },
        "heal-unit" => match parse_common_flags(&args[1..]).and_then(|parsed| {
            let u = parsed.unit.ok_or("heal-unit requires --unit <service>")?;
            run_heal_unit(&u, &parsed.paths)
        }) {
            Ok(msg) => {
                println!("{}", msg);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("strata-watch heal-unit error: {}", e);
                ExitCode::FAILURE
            }
        },
        "maintenance-gate" => match parse_common_flags(&args[1..])
            .and_then(|parsed| run_maintenance_gate(&parsed.paths))
        {
            Ok((allowed, msg)) => {
                println!("{}", msg);
                if allowed {
                    ExitCode::SUCCESS
                } else {
                    // EX_TEMPFAIL (75): systemd ExecCondition cleanly skips the maintenance job without failure
                    ExitCode::from(75)
                }
            }
            Err(e) => {
                eprintln!("strata-watch maintenance-gate error: {}", e);
                ExitCode::FAILURE
            }
        },
        "decisions" => match parse_common_flags(&args[1..]) {
            Ok(parsed) => {
                let q_path = if parsed.paths.state_dir == Path::new("/run/strata") {
                    PathBuf::from(DECISION_QUEUE_PATH)
                } else {
                    parsed.paths.state_dir.join("decision-queue.json")
                };
                let q = read_decision_queue_from(&q_path);
                if parsed.paths.json_out {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&q).unwrap_or_else(|_| "{}".into())
                    );
                } else if q.proposals.is_empty() {
                    println!("No autonomous decision proposals queued.");
                } else {
                    for p in &q.proposals {
                        println!(
                            "[{}|{}|{}%] {} — {} ({})",
                            p.status.as_str(),
                            p.risk.as_str(),
                            p.confidence_pct,
                            p.id,
                            p.title,
                            p.summary
                        );
                    }
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("strata-watch decisions error: {}", e);
                ExitCode::FAILURE
            }
        },
        "decide" => match parse_common_flags(&args[1..]).and_then(|parsed| {
            let id = parsed
                .proposal_id
                .ok_or("decide requires --id <proposal-id>")?;
            let act = parsed
                .action
                .ok_or("decide requires --action <approve|defer|dismiss>")?;
            run_decide(&parsed.paths, &id, &act)
        }) {
            Ok(msg) => {
                println!("{}", msg);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("strata-watch decide error: {}", e);
                ExitCode::FAILURE
            }
        },
        "resilience" => match parse_common_flags(&args[1..]) {
            Ok(parsed) => {
                let r_path = if parsed.paths.state_dir == Path::new("/run/strata") {
                    PathBuf::from(RESILIENCE_SNAPSHOT_PATH)
                } else {
                    parsed.paths.state_dir.join("resilience-snapshot.json")
                };
                match read_resilience_snapshot_from(&r_path) {
                    Some(res) => {
                        if parsed.paths.json_out {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&res).unwrap_or_else(|_| "{}".into())
                            );
                        } else {
                            println!(
                                "StrataOS Resilience ({})\nConfig Drift: {} unexpected / {} expected pending\nIncidents: {} | Hardware Reliability: {}/100 | DR Coverage: {}/100 (RPO met={})\nNetwork Flapping: {} (transitions/1h={}) | Contention Risk: {}",
                                res.timestamp_utc,
                                res.config_drift.unexpected_count,
                                res.config_drift.expected_count,
                                res.incidents.len(),
                                res.hardware_reliability.reliability_score,
                                res.disaster_recovery.coverage_score,
                                res.disaster_recovery.rpo_met,
                                res.network_resilience.flapping,
                                res.network_resilience.transitions_last_hour,
                                res.resource_contention.pressure_risk.as_str()
                            );
                        }
                        ExitCode::SUCCESS
                    }
                    None => {
                        eprintln!("No resilience snapshot found at {}", r_path.display());
                        ExitCode::FAILURE
                    }
                }
            }
            Err(e) => {
                eprintln!("strata-watch resilience error: {}", e);
                ExitCode::FAILURE
            }
        },
        "verify-activation" => match parse_common_flags(&args[1..]).and_then(|parsed| {
            let json_out = parsed.paths.json_out;
            let strict = parsed.strict;
            run_verify_activation(&parsed.paths).map(|r| (r, json_out, strict))
        }) {
            Ok((rep, json_out, strict)) => {
                if json_out {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into())
                    );
                } else {
                    println!("{}", rep.summary);
                }
                if strict && !rep.passed {
                    ExitCode::FAILURE
                } else {
                    ExitCode::SUCCESS
                }
            }
            Err(e) => {
                eprintln!("strata-watch verify-activation error: {}", e);
                ExitCode::FAILURE
            }
        },
        "status" => match parse_common_flags(&args[1..]) {
            Ok(parsed) => {
                let snap_path = if parsed.paths.state_dir == Path::new("/run/strata") {
                    PathBuf::from(HEALTH_SNAPSHOT_PATH)
                } else {
                    parsed.paths.state_dir.join("health-snapshot.json")
                };
                match read_health_snapshot_from(&snap_path) {
                    Some(snap) => {
                        if parsed.paths.json_out {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&snap).unwrap_or_else(|_| "{}".into())
                            );
                        } else {
                            println!(
                                "StrataOS Health Score: {}/100 ({})\nWorkload: {} (recommended: {})\nNetwork: {} — {}\nAnomalies: {} | Quarantined: {}",
                                snap.health_score,
                                snap.timestamp_utc,
                                snap.performance.workload.as_str(),
                                snap.performance.recommended_power_profile,
                                snap.network.state.as_str(),
                                snap.network.detail,
                                snap.anomalies.len(),
                                snap.quarantined_units.len()
                            );
                        }
                        ExitCode::SUCCESS
                    }
                    None => {
                        eprintln!("No health snapshot found at {}", snap_path.display());
                        ExitCode::FAILURE
                    }
                }
            }
            Err(e) => {
                eprintln!("strata-watch status error: {}", e);
                ExitCode::FAILURE
            }
        },
        other => {
            eprintln!("Unknown strata-watch subcommand '{}'", other);
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_watch_end_to_end_self_test_and_flag_parser() {
        let msg = run_self_test().expect("self-test succeeds");
        assert!(msg.contains("strata-watch 2.0.0 self-test OK"));
        assert!(msg.contains("posture="));

        let parsed = parse_common_flags(&[
            "--state-dir".into(),
            "/tmp/s".into(),
            "--unit".into(),
            "chronyd.service".into(),
            "--id".into(),
            "rollback-degraded-generation".into(),
            "--action".into(),
            "defer".into(),
            "--dry-run".into(),
            "--json".into(),
        ])
        .unwrap();
        assert_eq!(parsed.paths.state_dir, PathBuf::from("/tmp/s"));
        assert_eq!(parsed.unit.as_deref(), Some("chronyd.service"));
        assert_eq!(
            parsed.proposal_id.as_deref(),
            Some("rollback-degraded-generation")
        );
        assert_eq!(parsed.action.as_deref(), Some("defer"));
        assert!(parsed.paths.dry_run && parsed.paths.json_out);
        assert!(parse_common_flags(&["--bogus".into()]).is_err());
    }
}
