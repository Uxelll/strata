//! Workspace 4: Autonomous System Intelligence, Self-Healing & Observability (`intelligence`).

use super::design_system::{
    badge, btn, code_pill, empty_state, kv_row, list_row, number_stepper, page_header, panel,
    progress_bar, section_header, split_two_col, toggle_switch, BadgeTone, BtnVariant,
};
use super::StrataApp;
use crate::autonomy::{
    read_decision_queue, read_runtime_audit, OrchestrationPolicy, ProposalActionKind,
    ProposalStatus, RiskTier,
};
use crate::contract::self_heal_modes;
use crate::intelligence::{
    read_health_snapshot, read_ring_jsonl, EventSeverity, HealthEvent, NetworkHealthKind,
    TelemetrySample, EVENT_LEDGER_PATH, TELEMETRY_RING_PATH,
};
use crate::resilience::{
    read_activation_verify, read_resilience_snapshot, ResiliencePolicy, SecurityIncident,
    INCIDENT_LEDGER_PATH,
};
use crate::state::{
    get_intelligence_policy, get_orchestration_policy, get_resilience_policy,
    load_or_default_manifest, update_intelligence_policy, update_orchestration_policy,
    update_resilience_policy, IntelligencePolicy,
};
use crate::theme::DesignTokens;
use gpui::{div, prelude::*, px, AnyElement, Context, Window};
use std::path::Path;
use std::process::Command;

fn intel_metric_card(
    title: &'static str,
    value: String,
    subtitle: String,
    tone: BadgeTone,
    t: &DesignTokens,
) -> AnyElement {
    div()
        .flex_1()
        .min_w(px(210.0))
        .p(px(14.0))
        .rounded(px(10.0))
        .bg(t.panel_bg)
        .border_1()
        .border_color(t.hairline)
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(t.fg_muted)
                        .child(title),
                )
                .child(badge(value, tone, t)),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(t.fg_muted)
                .child(subtitle),
        )
        .into_any_element()
}

fn run_local_watch_dry_tick() -> Result<String, String> {
    let bin = option_env!("STRATA_WATCH_BIN").unwrap_or("strata-watch");
    let dir = std::env::temp_dir().join(format!("strata-watch-ui-{}", std::process::id()));
    let state_dir = dir.join("run");
    let log_dir = dir.join("log");
    let out = Command::new(bin)
        .args(["tick", "--dry-run", "--state-dir"])
        .arg(&state_dir)
        .arg("--log-dir")
        .arg(&log_dir)
        .output()
        .or_else(|_| {
            Command::new("strata-watch")
                .args(["tick", "--dry-run", "--state-dir"])
                .arg(&state_dir)
                .arg("--log-dir")
                .arg(&log_dir)
                .output()
        })
        .map_err(|e| format!("failed to execute strata-watch: {}", e))?;
    let _ = std::fs::remove_dir_all(&dir);
    if out.status.success() {
        let msg = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok(if msg.is_empty() {
            "strata-watch dry-run tick completed.".into()
        } else {
            msg
        })
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

impl StrataApp {
    pub(super) fn refresh_intelligence_state(&mut self, cx: &mut Context<Self>) {
        let doc = load_or_default_manifest(&self.cfg);
        let pol = get_intelligence_policy(&doc);
        self.intelligence.self_heal_enable = pol.self_heal_enable;
        self.intelligence.self_heal_mode = pol.self_heal_mode;
        self.intelligence.interval_secs = pol.interval_secs;
        self.intelligence.cooldown_secs = pol.cooldown_secs;
        self.intelligence.max_retries_per_hour = pol.max_retries_per_hour;
        self.intelligence.storage_intelligence = pol.storage_intelligence;
        self.intelligence.security_integrity = pol.security_integrity_monitor;
        self.intelligence.perf_adaptive = pol.performance_adaptive;
        self.intelligence.thermal_guard_c = pol.thermal_guard_c;
        self.intelligence.network_watchdog = pol.network_watchdog;

        let orch = get_orchestration_policy(&doc);
        self.intelligence.orch_enable = orch.enable;
        self.intelligence.orch_bg_cpu = orch.background_cpu_weight;
        self.intelligence.orch_bg_io = orch.background_io_weight;
        self.intelligence.orch_bg_mem_high = orch.background_memory_high_pct;
        self.intelligence.orch_int_mem_low = orch.interactive_memory_low_pct;
        self.intelligence.orch_defer_bat = orch.defer_maintenance_on_battery;
        self.intelligence.orch_defer_psi = orch.defer_maintenance_psi_limit;
        self.intelligence.sec_runtime_audit = orch.runtime_process_audit;

        let res_pol = get_resilience_policy(&doc);
        self.intelligence.res_enable = res_pol.enable;
        self.intelligence.res_drift = res_pol.config_drift_check;
        self.intelligence.res_incidents = res_pol.incident_correlation;
        self.intelligence.res_hw_trends = res_pol.hardware_trends;
        self.intelligence.res_post_verify = res_pol.post_activation_verify;
        self.intelligence.res_max_rpo = res_pol.max_rpo_hours;
        self.intelligence.res_min_snaps = res_pol.min_verified_snapshots;
        self.intelligence.res_flap_thresh = res_pol.network_flap_threshold;
        self.intelligence.res_off_host_target = res_pol.off_host_target;

        self.intelligence.snapshot = read_health_snapshot();
        self.intelligence.decision_queue = read_decision_queue();
        self.intelligence.runtime_audit = read_runtime_audit();
        self.intelligence.resilience = read_resilience_snapshot();
        self.intelligence.activation_verify = read_activation_verify();
        self.intelligence.incidents =
            read_ring_jsonl::<SecurityIncident>(Path::new(INCIDENT_LEDGER_PATH), 20);
        self.intelligence.history =
            read_ring_jsonl::<TelemetrySample>(Path::new(TELEMETRY_RING_PATH), 24);
        self.intelligence.events = read_ring_jsonl::<HealthEvent>(Path::new(EVENT_LEDGER_PATH), 40);
        cx.notify();
    }

    pub(super) fn render_page_intelligence(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;

        let header_actions = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .child(
                btn(
                    "int-refresh",
                    "Refresh Live Data",
                    BtnVariant::Tonal,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.refresh_intelligence_state(cx);
                    this.set_status(true, "Refreshed autonomous intelligence telemetry.", cx);
                })),
            )
            .child(
                btn(
                    "int-dry-tick",
                    "Run Dry-Run Tick",
                    BtnVariant::Primary,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.run_action(
                        "Running strata-watch dry-run evaluation...",
                        None,
                        false,
                        run_local_watch_dry_tick,
                        cx,
                    );
                })),
            );

        let (
            score_val,
            score_sub,
            score_tone,
            wl_val,
            wl_sub,
            net_val,
            net_sub,
            net_tone,
            heal_val,
            heal_sub,
            heal_tone,
        ) = if let Some(ref snap) = self.intelligence.snapshot {
            let st = if snap.health_score >= 85 {
                BadgeTone::Ok
            } else if snap.health_score >= 65 {
                BadgeTone::Warn
            } else {
                BadgeTone::Err
            };
            let temp_txt = snap
                .performance
                .peak_temp_c
                .map(|c| format!("{:.0}°C peak", c))
                .unwrap_or_else(|| "no sensor".into());
            let nt = match snap.network.state {
                NetworkHealthKind::Healthy => BadgeTone::Ok,
                NetworkHealthKind::OfflineNoCarrier => BadgeTone::Muted,
                NetworkHealthKind::DegradedGateway | NetworkHealthKind::DegradedDns => {
                    BadgeTone::Warn
                }
            };
            let ht = if snap.quarantined_units.is_empty() {
                BadgeTone::Ok
            } else {
                BadgeTone::Err
            };
            (
                format!("{}/100", snap.health_score),
                format!(
                    "{} anomalies · {}",
                    snap.anomalies.len(),
                    snap.timestamp_utc
                ),
                st,
                snap.performance.workload.as_str().to_string(),
                format!(
                    "{} · {}",
                    temp_txt, snap.performance.recommended_power_profile
                ),
                snap.network.state.as_str().to_string(),
                snap.network.detail.clone(),
                nt,
                snap.self_heal_policy.mode.as_str().to_string(),
                format!("{} quarantined unit(s)", snap.quarantined_units.len()),
                ht,
            )
        } else {
            (
                "Pending".into(),
                "Waiting for first strata-watch.timer tick".into(),
                BadgeTone::Muted,
                "standby".into(),
                "No /run/strata/health-snapshot.json yet".into(),
                "unobserved".into(),
                "Run strata-watch tick or rebuild to enable timer".into(),
                BadgeTone::Muted,
                self.intelligence.self_heal_mode.clone(),
                if self.intelligence.self_heal_enable {
                    "Timer enabled in manifest".into()
                } else {
                    "Self-heal disabled".into()
                },
                BadgeTone::Info,
            )
        };

        let metrics_row = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(12.0))
            .child(intel_metric_card(
                "Health Score",
                score_val,
                score_sub,
                score_tone,
                &t,
            ))
            .child(intel_metric_card(
                "Workload & Thermal",
                wl_val,
                wl_sub,
                BadgeTone::Info,
                &t,
            ))
            .child(intel_metric_card(
                "Network Watchdog",
                net_val,
                net_sub,
                net_tone,
                &t,
            ))
            .child(intel_metric_card(
                "Self-Heal Guard",
                heal_val,
                heal_sub,
                heal_tone,
                &t,
            ));

        // Historical Telemetry Sparkline Bars
        let trend_body: AnyElement = if self.intelligence.history.is_empty() {
            empty_state(
                "No Historical Samples Yet",
                "Samples are appended every interval to /var/log/strata-telemetry.jsonl (capped at 720 entries).",
                &t,
            )
            .into_any_element()
        } else {
            let mem_bars = div()
                .flex()
                .flex_row()
                .items_end()
                .gap(px(3.0))
                .h(px(48.0))
                .children(self.intelligence.history.iter().map(|s| {
                    let h = ((s.mem_used_pct as f32 / 100.0) * 44.0).clamp(4.0, 44.0);
                    let col = if s.mem_used_pct >= 85 {
                        t.warn_fg
                    } else {
                        t.primary
                    };
                    div().w(px(8.0)).h(px(h)).rounded(px(2.0)).bg(col)
                }));
            let psi_bars = div()
                .flex()
                .flex_row()
                .items_end()
                .gap(px(3.0))
                .h(px(48.0))
                .children(self.intelligence.history.iter().map(|s| {
                    let peak_psi = s.psi_mem_avg10.max(s.psi_io_avg10).min(100.0);
                    let h = ((peak_psi / 100.0) * 44.0).clamp(4.0, 44.0);
                    let col = if peak_psi >= 25.0 {
                        t.err_fg
                    } else if peak_psi >= 10.0 {
                        t.warn_fg
                    } else {
                        t.ok_fg
                    };
                    div().w(px(8.0)).h(px(h)).rounded(px(2.0)).bg(col)
                }));
            let latest = self.intelligence.history.last().unwrap();
            split_two_col(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(div().text_size(px(12.0)).text_color(t.fg).child(format!(
                        "Memory Utilization Trend ({} samples · latest {}%)",
                        self.intelligence.history.len(),
                        latest.mem_used_pct
                    )))
                    .child(mem_bars)
                    .into_any_element(),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(div().text_size(px(12.0)).text_color(t.fg).child(format!(
                        "Peak PSI Stall Trend (Mem {:.1}% · I/O {:.1}%)",
                        latest.psi_mem_avg10, latest.psi_io_avg10
                    )))
                    .child(psi_bars)
                    .into_any_element(),
            )
            .into_any_element()
        };

        let trend_panel = panel(&t)
            .child(section_header(
                "Historical Telemetry & Anomaly Trends",
                Some("Bounded ring buffer at /var/log/strata-telemetry.jsonl"),
                None,
                &t,
            ))
            .child(trend_body);

        // Storage Intelligence & Security Correlation Two-Column Panel
        let storage_col = {
            let mut box_el = panel(&t).child(section_header(
                "Proactive Storage Intelligence",
                Some("Linear-regression exhaustion forecasts, NVMe sensors & Btrfs error counters"),
                None,
                &t,
            ));
            if let Some(ref snap) = self.intelligence.snapshot {
                for fc in &snap.storage.forecasts {
                    let detail = match fc.days_until_95pct {
                        Some(d) => format!(
                            "{}% used · +{:.1} MiB/day · ~{:.1}d to 95%",
                            fc.used_pct, fc.growth_mib_per_day, d
                        ),
                        None => format!("{}% used · stable growth", fc.used_pct),
                    };
                    box_el = box_el
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.fg)
                                        .child(fc.mount_point.clone()),
                                )
                                .child(
                                    div()
                                        .font_family("JetBrains Mono")
                                        .text_size(px(11.5))
                                        .text_color(t.fg_muted)
                                        .child(detail),
                                ),
                        )
                        .child(progress_bar(
                            (fc.used_pct as f32) / 100.0,
                            Some(fc.used_pct),
                            &t,
                        ));
                }
                box_el = box_el.child(kv_row(
                    "Btrfs Device Errors",
                    badge(
                        format!("{} total", snap.storage.btrfs_errors.total_errors()),
                        if snap.storage.btrfs_errors.total_errors() == 0 {
                            BadgeTone::Ok
                        } else {
                            BadgeTone::Err
                        },
                        &t,
                    )
                    .into_any_element(),
                    &t,
                ));
                box_el = box_el.child(kv_row(
                    "Snapshot SLA",
                    badge(
                        format!(
                            "{} snap(s){}",
                            snap.storage.snapshot_count,
                            snap.storage
                                .newest_snapshot_age_hours
                                .map(|h| format!(" · newest {}h ago", h))
                                .unwrap_or_default()
                        ),
                        if snap.storage.snapshot_sla_ok {
                            BadgeTone::Ok
                        } else {
                            BadgeTone::Warn
                        },
                        &t,
                    )
                    .into_any_element(),
                    &t,
                ));
                for d in &snap.storage.disks {
                    box_el = box_el.child(
                        list_row(&t).child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_row()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.fg)
                                        .child(format!("{} ({})", d.device, d.model)),
                                )
                                .child(badge(
                                    d.temperature_c
                                        .map(|c| format!("{:.0}°C", c))
                                        .unwrap_or_else(|| "OK".into()),
                                    if d.healthy {
                                        BadgeTone::Ok
                                    } else {
                                        BadgeTone::Warn
                                    },
                                    &t,
                                )),
                        ),
                    );
                }
            } else {
                box_el = box_el.child(empty_state(
                    "No Storage Snapshot Yet",
                    "Storage forecasts populate after strata-watch collects samples.",
                    &t,
                ));
            }
            box_el.into_any_element()
        };

        let security_col = {
            let mut box_el = panel(&t).child(section_header(
                "Security Integrity & Threat Correlation",
                Some("SHA-256 baseline verification, secrets permissions & auditd burst alerts"),
                None,
                &t,
            ));
            if let Some(ref snap) = self.intelligence.snapshot {
                box_el = box_el.child(kv_row(
                    "SHA-256 Tracked Files",
                    code_pill(
                        format!("{} baseline file(s)", snap.security.baseline_tracked_files),
                        &t,
                    )
                    .into_any_element(),
                    &t,
                ));
                if snap.security.integrity_findings.is_empty() && snap.security.threats.is_empty() {
                    box_el = box_el.child(kv_row(
                        "Runtime Integrity",
                        badge("No drift or threat bursts", BadgeTone::Ok, &t).into_any_element(),
                        &t,
                    ));
                } else {
                    for f in &snap.security.integrity_findings {
                        box_el = box_el.child(
                            list_row(&t)
                                .child(badge(f.severity.as_str(), BadgeTone::Err, &t))
                                .child(
                                    div()
                                        .flex_1()
                                        .text_size(px(12.0))
                                        .text_color(t.fg)
                                        .child(format!("{}: {}", f.target, f.detail)),
                                ),
                        );
                    }
                    for th in &snap.security.threats {
                        box_el = box_el.child(
                            list_row(&t)
                                .child(badge(th.severity.as_str(), BadgeTone::Warn, &t))
                                .child(
                                    div()
                                        .flex_1()
                                        .text_size(px(12.0))
                                        .text_color(t.fg)
                                        .child(th.summary.clone()),
                                ),
                        );
                    }
                }
            } else {
                box_el = box_el.child(empty_state(
                    "No Security Baseline Yet",
                    "Integrity digests are initialized on the first strata-watch tick.",
                    &t,
                ));
            }
            box_el.into_any_element()
        };

        // Declarative Policy Configuration Panel
        let mode_sel = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(5.0))
            .children(self_heal_modes().iter().map(|&m| {
                let active = self.intelligence.self_heal_mode == m;
                let mv = m.to_string();
                btn(
                    format!("int-mode-{}", m),
                    m,
                    if active {
                        BtnVariant::ChipActive
                    } else {
                        BtnVariant::ChipIdle
                    },
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.intelligence.self_heal_mode = mv.clone();
                    cx.notify();
                }))
            }))
            .into_any_element();

        let policy_panel = panel(&t)
            .child(section_header(
                "Autonomous Self-Healing & Intelligence Policy",
                Some("Declarative Schema v2 safeguards written atomically to manifest.json"),
                Some(
                    btn(
                        "int-save-pol",
                        "Save Intelligence Policy",
                        BtnVariant::Primary,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let cfg = this.cfg.clone();
                        let pol = IntelligencePolicy {
                            self_heal_enable: this.intelligence.self_heal_enable,
                            self_heal_mode: this.intelligence.self_heal_mode.clone(),
                            interval_secs: this.intelligence.interval_secs,
                            cooldown_secs: this.intelligence.cooldown_secs,
                            max_retries_per_hour: this.intelligence.max_retries_per_hour,
                            storage_intelligence: this.intelligence.storage_intelligence,
                            security_integrity_monitor: this.intelligence.security_integrity,
                            performance_adaptive: this.intelligence.perf_adaptive,
                            thermal_guard_c: this.intelligence.thermal_guard_c,
                            network_watchdog: this.intelligence.network_watchdog,
                        };
                        this.run_save(None, move || update_intelligence_policy(&cfg, &pol), cx);
                    }))
                    .into_any_element(),
                ),
                &t,
            ))
            .child(split_two_col(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(kv_row(
                        "Autonomous Self-Heal Timer",
                        toggle_switch(
                            "int-en",
                            self.intelligence.self_heal_enable,
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.intelligence.self_heal_enable =
                                    !this.intelligence.self_heal_enable;
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row("Recovery Policy Mode", mode_sel, &t))
                    .child(kv_row(
                        "Sampling Cadence",
                        number_stepper(
                            "int-iv",
                            self.intelligence.interval_secs,
                            "s",
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.intelligence.interval_secs =
                                    (this.intelligence.interval_secs - 15).max(30);
                                cx.notify();
                            }),
                            cx.listener(|this, _, _, cx| {
                                this.intelligence.interval_secs =
                                    (this.intelligence.interval_secs + 15).min(3600);
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Unit Restart Cooldown",
                        number_stepper(
                            "int-cd",
                            self.intelligence.cooldown_secs,
                            "s",
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.intelligence.cooldown_secs =
                                    (this.intelligence.cooldown_secs - 30).max(60);
                                cx.notify();
                            }),
                            cx.listener(|this, _, _, cx| {
                                this.intelligence.cooldown_secs =
                                    (this.intelligence.cooldown_secs + 30).min(3600);
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Max Retries / Hour (Quarantine)",
                        number_stepper(
                            "int-maxr",
                            self.intelligence.max_retries_per_hour,
                            "",
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.intelligence.max_retries_per_hour =
                                    (this.intelligence.max_retries_per_hour - 1).max(1);
                                cx.notify();
                            }),
                            cx.listener(|this, _, _, cx| {
                                this.intelligence.max_retries_per_hour =
                                    (this.intelligence.max_retries_per_hour + 1).min(10);
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .into_any_element(),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(kv_row(
                        "Storage Forecasting & SMART",
                        toggle_switch(
                            "int-sto",
                            self.intelligence.storage_intelligence,
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.intelligence.storage_intelligence =
                                    !this.intelligence.storage_intelligence;
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Security Integrity & Correlation",
                        toggle_switch(
                            "int-sec",
                            self.intelligence.security_integrity,
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.intelligence.security_integrity =
                                    !this.intelligence.security_integrity;
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Adaptive PSI / Thermal Power",
                        toggle_switch(
                            "int-adp",
                            self.intelligence.perf_adaptive,
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.intelligence.perf_adaptive = !this.intelligence.perf_adaptive;
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Thermal Guard Ceiling",
                        number_stepper(
                            "int-thg",
                            self.intelligence.thermal_guard_c,
                            "°C",
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.intelligence.thermal_guard_c =
                                    (this.intelligence.thermal_guard_c - 1).max(65);
                                cx.notify();
                            }),
                            cx.listener(|this, _, _, cx| {
                                this.intelligence.thermal_guard_c =
                                    (this.intelligence.thermal_guard_c + 1).min(100);
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Network & DNS Watchdog",
                        toggle_switch(
                            "int-net",
                            self.intelligence.network_watchdog,
                            &t,
                            cx.listener(|this, _, _, cx| {
                                this.intelligence.network_watchdog =
                                    !this.intelligence.network_watchdog;
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .into_any_element(),
            ));

        // Unified Event Ledger
        let filtered_events: Vec<&HealthEvent> = self
            .intelligence
            .events
            .iter()
            .rev()
            .filter(|e| {
                self.intelligence.event_filter == "all"
                    || e.domain.as_str() == self.intelligence.event_filter
            })
            .take(20)
            .collect();

        let ev_filters = div().flex().flex_row().flex_wrap().gap(px(5.0)).children(
            [
                "all",
                "self-heal",
                "security",
                "storage",
                "performance",
                "network",
                "anomaly",
            ]
            .into_iter()
            .map(|f| {
                let active = self.intelligence.event_filter == f;
                let fv = f.to_string();
                btn(
                    format!("int-ef-{}", f),
                    f,
                    if active {
                        BtnVariant::ChipActive
                    } else {
                        BtnVariant::ChipIdle
                    },
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.intelligence.event_filter = fv.clone();
                    cx.notify();
                }))
            }),
        );

        let ev_body: AnyElement = if filtered_events.is_empty() {
            empty_state(
                "No Correlated Events Recorded",
                "Anomalies, self-healing recoveries, and integrity events appear here from /var/log/strata-events.jsonl.",
                &t,
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(filtered_events.into_iter().map(|ev| {
                    let tone = match ev.severity {
                        EventSeverity::Critical => BadgeTone::Err,
                        EventSeverity::Warn => BadgeTone::Warn,
                        EventSeverity::Info => BadgeTone::Info,
                    };
                    list_row(&t)
                        .child(badge(ev.domain.as_str(), tone, &t))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(180.0))
                                .text_size(px(12.0))
                                .text_color(t.fg)
                                .child(match &ev.action_taken {
                                    Some(a) => format!("{} — Action: {}", ev.summary, a),
                                    None => ev.summary.clone(),
                                }),
                        )
                        .child(
                            div()
                                .font_family("JetBrains Mono")
                                .text_size(px(11.0))
                                .text_color(t.fg_muted)
                                .child(ev.timestamp_utc.clone()),
                        )
                }))
                .into_any_element()
        };

        let events_panel = panel(&t)
            .child(section_header(
                "Unified Event & Recovery Ledger",
                Some("Structured autonomous decisions & anomaly timeline (/var/log/strata-events.jsonl)"),
                Some(ev_filters.into_any_element()),
                &t,
            ))
            .child(ev_body);

        // Human-in-the-Loop Autonomous Decision Queue Panel
        let pending_n = self.intelligence.decision_queue.pending_count();
        let queue_body: AnyElement = if self.intelligence.decision_queue.proposals.is_empty() {
            empty_state(
                "No Autonomous Proposals Pending",
                "Cross-subsystem correlations (rollback intelligence, storage GC, zero-trust anomalies, EDAC RAM errors) appear here for human approval.",
                &t,
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .children(self.intelligence.decision_queue.proposals.iter().map(|prop| {
                    let pid = prop.id.clone();
                    let pid_def = prop.id.clone();
                    let pid_dis = prop.id.clone();
                    let action_kind = prop.action.clone();
                    let risk_tone = match prop.risk {
                        RiskTier::Low => BadgeTone::Ok,
                        RiskTier::Moderate => BadgeTone::Info,
                        RiskTier::High => BadgeTone::Warn,
                        RiskTier::Critical => BadgeTone::Err,
                    };
                    let st_tone = match prop.status {
                        ProposalStatus::Pending => BadgeTone::Warn,
                        ProposalStatus::Approved | ProposalStatus::Executed => BadgeTone::Ok,
                        ProposalStatus::Deferred | ProposalStatus::Dismissed => BadgeTone::Muted,
                    };
                    let mut row = div()
                        .w_full()
                        .p(px(12.0))
                        .rounded(px(8.0))
                        .bg(t.panel_bg)
                        .border_1()
                        .border_color(t.hairline)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(badge(prop.status.as_str(), st_tone, &t))
                                        .child(badge(
                                            format!(
                                                "{} · {}%",
                                                prop.risk.as_str(),
                                                prop.confidence_pct
                                            ),
                                            risk_tone,
                                            &t,
                                        ))
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(t.fg)
                                                .child(prop.title.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(6.0))
                                        .child(
                                            btn(
                                                format!("dec-rev-{}", pid),
                                                match action_kind {
                                                    ProposalActionKind::RollbackGeneration
                                                    | ProposalActionKind::RunStoreGc
                                                    | ProposalActionKind::RemediateDrift => {
                                                        "Open Lifecycle"
                                                    }
                                                    ProposalActionKind::PruneSnapshots
                                                    | ProposalActionKind::CreateRecoveryPoint => {
                                                        "Open Snapshots"
                                                    }
                                                    ProposalActionKind::HardenSecurityPolicy
                                                    | ProposalActionKind::ContainIncident => {
                                                        "Open Security"
                                                    }
                                                    _ => "Acknowledge",
                                                },
                                                BtnVariant::Tonal,
                                                false,
                                                &t,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                match action_kind {
                                                    ProposalActionKind::RollbackGeneration
                                                    | ProposalActionKind::RunStoreGc
                                                    | ProposalActionKind::RemediateDrift => {
                                                        this.switch_to_page("lifecycle", cx);
                                                    }
                                                    ProposalActionKind::PruneSnapshots
                                                    | ProposalActionKind::CreateRecoveryPoint => {
                                                        this.switch_to_page("snapshots", cx);
                                                    }
                                                    ProposalActionKind::HardenSecurityPolicy
                                                    | ProposalActionKind::ContainIncident => {
                                                        this.switch_to_page("security", cx);
                                                    }
                                                    _ => {
                                                        this.intelligence
                                                            .decision_queue
                                                            .set_status(&pid, ProposalStatus::Approved, 0);
                                                        let _ = Command::new("strata-watch")
                                                            .args(["decide", "--id", &pid, "--action", "approve"])
                                                            .status();
                                                        this.set_status(
                                                            true,
                                                            format!("Acknowledged proposal '{}'.", pid),
                                                            cx,
                                                        );
                                                    }
                                                }
                                            })),
                                        )
                                        .child(
                                            btn(
                                                format!("dec-def-{}", pid_def),
                                                "Defer",
                                                BtnVariant::ChipIdle,
                                                false,
                                                &t,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.intelligence.decision_queue.set_status(
                                                    &pid_def,
                                                    ProposalStatus::Deferred,
                                                    0,
                                                );
                                                let ok = Command::new("strata-watch")
                                                    .args(["decide", "--id", &pid_def, "--action", "defer"])
                                                    .status()
                                                    .is_ok_and(|s| s.success());
                                                this.set_status(
                                                    true,
                                                    if ok {
                                                        format!("Deferred proposal '{}'.", pid_def)
                                                    } else {
                                                        format!(
                                                            "Deferred '{}' in session (run 'sudo strata-watch decide --id {} --action defer' to persist system-wide).",
                                                            pid_def, pid_def
                                                        )
                                                    },
                                                    cx,
                                                );
                                            })),
                                        )
                                        .child(
                                            btn(
                                                format!("dec-dis-{}", pid_dis),
                                                "Dismiss",
                                                BtnVariant::ChipIdle,
                                                false,
                                                &t,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.intelligence.decision_queue.set_status(
                                                    &pid_dis,
                                                    ProposalStatus::Dismissed,
                                                    0,
                                                );
                                                let ok = Command::new("strata-watch")
                                                    .args(["decide", "--id", &pid_dis, "--action", "dismiss"])
                                                    .status()
                                                    .is_ok_and(|s| s.success());
                                                this.set_status(
                                                    true,
                                                    if ok {
                                                        format!("Dismissed proposal '{}'.", pid_dis)
                                                    } else {
                                                        format!(
                                                            "Dismissed '{}' in session (run 'sudo strata-watch decide --id {} --action dismiss' to persist system-wide).",
                                                            pid_dis, pid_dis
                                                        )
                                                    },
                                                    cx,
                                                );
                                            })),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(t.fg_muted)
                                .child(prop.summary.clone()),
                        );
                    if let Some(ref cmd) = prop.recommended_command {
                        row = row.child(code_pill(cmd.clone(), &t));
                    }
                    row
                }))
                .into_any_element()
        };

        let decision_panel = panel(&t)
            .child(section_header(
                "Cross-Subsystem Autonomous Decision Queue",
                Some("Explainable high-impact proposals requiring explicit human approval (high-privilege operations route through Polkit)"),
                Some(
                    badge(
                        format!("{} pending", pending_n),
                        if pending_n == 0 {
                            BadgeTone::Ok
                        } else {
                            BadgeTone::Warn
                        },
                        &t,
                    )
                    .into_any_element(),
                ),
                &t,
            ))
            .child(queue_body);

        // Zero-Trust Runtime Process, Hardware EDAC & DNS-Privacy Posture + Cgroup v2 Orchestration Two-Col
        let runtime_audit_col = {
            let mut box_el = panel(&t).child(section_header(
                "Zero-Trust Runtime, EDAC & DNS Privacy Posture",
                Some("Pure-Rust /proc behavioral audit, ECC/EDAC memory error telemetry & DNS/NTS privacy score"),
                None,
                &t,
            ));
            if let Some(ref ra) = self.intelligence.runtime_audit {
                let p_tone = if ra.security_posture_score >= 80 {
                    BadgeTone::Ok
                } else if ra.security_posture_score >= 60 {
                    BadgeTone::Warn
                } else {
                    BadgeTone::Err
                };
                box_el = box_el
                    .child(kv_row(
                        "Continuous Security Posture",
                        badge(format!("{}/100", ra.security_posture_score), p_tone, &t)
                            .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Zero-Trust /proc Scan",
                        badge(
                            format!(
                                "{} procs · {} finding(s)",
                                ra.scanned_processes,
                                ra.process_findings.len()
                            ),
                            if ra.process_findings.is_empty() {
                                BadgeTone::Ok
                            } else {
                                BadgeTone::Err
                            },
                            &t,
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Hardware RAM (EDAC/ECC)",
                        badge(
                            format!(
                                "{} ctrl · {} CE / {} UE",
                                ra.hardware_errors.edac_controllers,
                                ra.hardware_errors.edac_ce_count,
                                ra.hardware_errors.edac_ue_count
                            ),
                            if ra.hardware_errors.edac_ue_count > 0 {
                                BadgeTone::Err
                            } else if ra.hardware_errors.edac_ce_count >= 10 {
                                BadgeTone::Warn
                            } else {
                                BadgeTone::Ok
                            },
                            &t,
                        )
                        .into_any_element(),
                        &t,
                    ));
                if let Some(ref dns) = ra.dns_privacy {
                    box_el = box_el.child(kv_row(
                        "DNS & Time Privacy",
                        badge(
                            format!("{}/100 · {}", dns.score, dns.summary),
                            if dns.score >= 70 {
                                BadgeTone::Ok
                            } else {
                                BadgeTone::Warn
                            },
                            &t,
                        )
                        .into_any_element(),
                        &t,
                    ));
                }
                for rec in ra.posture_recommendations.iter().take(4) {
                    box_el = box_el.child(
                        list_row(&t).child(badge("tip", BadgeTone::Info, &t)).child(
                            div()
                                .flex_1()
                                .text_size(px(11.5))
                                .text_color(t.fg_muted)
                                .child(rec.clone()),
                        ),
                    );
                }
            } else {
                box_el = box_el.child(empty_state(
                    "No Runtime Audit Yet",
                    "Zero-trust process, EDAC, and DNS-privacy metrics populate after strata-watch.timer executes.",
                    &t,
                ));
            }
            box_el.into_any_element()
        };

        let orchestration_col = panel(&t)
            .child(section_header(
                "Cgroup v2 Resource Orchestration & Maintenance Gate",
                Some("Confines maintenance jobs in strata-background.slice & protects interactive user.slice"),
                Some(
                    btn(
                        "int-save-orch",
                        "Save Orchestration",
                        BtnVariant::Primary,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let cfg = this.cfg.clone();
                        let op = OrchestrationPolicy {
                            enable: this.intelligence.orch_enable,
                            background_cpu_weight: this.intelligence.orch_bg_cpu,
                            background_io_weight: this.intelligence.orch_bg_io,
                            background_memory_high_pct: this.intelligence.orch_bg_mem_high,
                            interactive_memory_low_pct: this.intelligence.orch_int_mem_low,
                            defer_maintenance_on_battery: this.intelligence.orch_defer_bat,
                            defer_maintenance_psi_limit: this.intelligence.orch_defer_psi,
                            runtime_process_audit: this.intelligence.sec_runtime_audit,
                        };
                        this.run_save(None, move || update_orchestration_policy(&cfg, &op), cx);
                    }))
                    .into_any_element(),
                ),
                &t,
            ))
            .child(kv_row(
                "Cgroup v2 Orchestration",
                toggle_switch(
                    "orch-en",
                    self.intelligence.orch_enable,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.orch_enable = !this.intelligence.orch_enable;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Zero-Trust /proc Runtime Audit",
                toggle_switch(
                    "orch-ra",
                    self.intelligence.sec_runtime_audit,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.sec_runtime_audit = !this.intelligence.sec_runtime_audit;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Background CPU / IO Weight",
                number_stepper(
                    "orch-cpuw",
                    self.intelligence.orch_bg_cpu,
                    "",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        let v = (this.intelligence.orch_bg_cpu - 5).max(10);
                        this.intelligence.orch_bg_cpu = v;
                        this.intelligence.orch_bg_io = v;
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        let v = (this.intelligence.orch_bg_cpu + 5).min(100);
                        this.intelligence.orch_bg_cpu = v;
                        this.intelligence.orch_bg_io = v;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Background MemoryHigh Cap",
                number_stepper(
                    "orch-memh",
                    self.intelligence.orch_bg_mem_high,
                    "%",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.orch_bg_mem_high =
                            (this.intelligence.orch_bg_mem_high - 5).max(15);
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.orch_bg_mem_high =
                            (this.intelligence.orch_bg_mem_high + 5).min(80);
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Interactive MemoryLow Floor",
                number_stepper(
                    "orch-meml",
                    self.intelligence.orch_int_mem_low,
                    "%",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.orch_int_mem_low =
                            (this.intelligence.orch_int_mem_low - 5).max(5);
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.orch_int_mem_low =
                            (this.intelligence.orch_int_mem_low + 5).min(50);
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Defer Maintenance on Battery",
                toggle_switch(
                    "orch-bat",
                    self.intelligence.orch_defer_bat,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.orch_defer_bat = !this.intelligence.orch_defer_bat;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Maintenance PSI Defer Ceiling",
                number_stepper(
                    "orch-psi",
                    self.intelligence.orch_defer_psi,
                    "%",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.orch_defer_psi =
                            (this.intelligence.orch_defer_psi - 5).max(5);
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.orch_defer_psi =
                            (this.intelligence.orch_defer_psi + 5).min(60);
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .into_any_element();

        // Round 4: Predictive Resilience, Config Drift, Incidents, Hardware & DR Panels
        let resilience_telemetry_col = {
            let mut box_el = panel(&t).child(section_header(
                "Runtime Drift, Incident Correlation & Network Resilience",
                Some("Live sysctl/mount/LSM drift with lifecycle attribution, multi-signal incidents & interface flap tracking"),
                None,
                &t,
            ));
            if let Some(ref res) = self.intelligence.resilience {
                box_el = box_el
                    .child(kv_row(
                        "Runtime Config Drift",
                        badge(
                            format!(
                                "{} unexpected · {} lifecycle pending",
                                res.config_drift.unexpected_count, res.config_drift.expected_count
                            ),
                            if res.config_drift.unexpected_count == 0 {
                                BadgeTone::Ok
                            } else {
                                BadgeTone::Err
                            },
                            &t,
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Correlated Security Incidents",
                        badge(
                            format!(
                                "{} active · {} in forensic ledger",
                                res.incidents.len(),
                                self.intelligence.incidents.len()
                            ),
                            if res.incidents.is_empty() {
                                BadgeTone::Ok
                            } else {
                                BadgeTone::Err
                            },
                            &t,
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Hardware Reliability Index",
                        badge(
                            format!(
                                "{}/100 · EDAC 24h +{} CE",
                                res.hardware_reliability.reliability_score,
                                res.hardware_reliability.edac_ce_delta_24h
                            ),
                            if res.hardware_reliability.degraded {
                                BadgeTone::Warn
                            } else {
                                BadgeTone::Ok
                            },
                            &t,
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Disaster Recovery & RPO",
                        badge(
                            format!(
                                "{}/100 · {} verified snap(s){}",
                                res.disaster_recovery.coverage_score,
                                res.disaster_recovery.verified_snapshots,
                                res.disaster_recovery
                                    .best_recovery_point
                                    .as_ref()
                                    .map(|n| format!(" · {}", n))
                                    .unwrap_or_default()
                            ),
                            if res.disaster_recovery.rpo_met
                                && res.disaster_recovery.gaps.is_empty()
                            {
                                BadgeTone::Ok
                            } else {
                                BadgeTone::Warn
                            },
                            &t,
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Network Link & Transitions",
                        badge(
                            format!(
                                "{} transitions/1h · +{} errs / +{} drops",
                                res.network_resilience.transitions_last_hour,
                                res.network_resilience.error_delta_total,
                                res.network_resilience.drop_delta_total
                            ),
                            if res.network_resilience.flapping
                                || !res.network_resilience.degraded_interfaces.is_empty()
                            {
                                BadgeTone::Warn
                            } else {
                                BadgeTone::Ok
                            },
                            &t,
                        )
                        .into_any_element(),
                        &t,
                    ))
                    .child(kv_row(
                        "Predicted Resource Contention",
                        badge(
                            format!(
                                "{} · proj RAM {}%",
                                res.resource_contention.pressure_risk.as_str(),
                                res.resource_contention.projected_mem_pct
                            ),
                            if res.resource_contention.predicted_contention {
                                BadgeTone::Warn
                            } else {
                                BadgeTone::Ok
                            },
                            &t,
                        )
                        .into_any_element(),
                        &t,
                    ));
                for df in res.config_drift.findings.iter().take(3) {
                    box_el = box_el.child(
                        list_row(&t)
                            .child(badge(df.attribution.as_str(), BadgeTone::Warn, &t))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(11.5))
                                    .text_color(t.fg_muted)
                                    .child(df.detail.clone()),
                            ),
                    );
                }
            } else {
                box_el = box_el.child(empty_state(
                    "No Resilience Snapshot Yet",
                    "Populates after strata-watch.timer writes /run/strata/resilience-snapshot.json.",
                    &t,
                ));
            }
            box_el.into_any_element()
        };

        let resilience_policy_col = panel(&t)
            .child(section_header(
                "Predictive Resilience & Recovery SLA Policy",
                Some("Declarative Schema v2 resilience controls (manifest.json -> strata.resilience.*)"),
                Some(
                    btn(
                        "int-save-res",
                        "Save Resilience Policy",
                        BtnVariant::Primary,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let cfg = this.cfg.clone();
                        let rp = ResiliencePolicy {
                            enable: this.intelligence.res_enable,
                            config_drift_check: this.intelligence.res_drift,
                            incident_correlation: this.intelligence.res_incidents,
                            hardware_trends: this.intelligence.res_hw_trends,
                            post_activation_verify: this.intelligence.res_post_verify,
                            max_rpo_hours: this.intelligence.res_max_rpo,
                            min_verified_snapshots: this.intelligence.res_min_snaps,
                            network_flap_threshold: this.intelligence.res_flap_thresh,
                            off_host_target: this.intelligence.res_off_host_target.clone(),
                        };
                        this.run_save(None, move || update_resilience_policy(&cfg, &rp), cx);
                    }))
                    .into_any_element(),
                ),
                &t,
            ))
            .child(kv_row(
                "Predictive Resilience Suite",
                toggle_switch(
                    "res-en",
                    self.intelligence.res_enable,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.res_enable = !this.intelligence.res_enable;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Runtime Config Drift Auditor",
                toggle_switch(
                    "res-drift",
                    self.intelligence.res_drift,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.res_drift = !this.intelligence.res_drift;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Multi-Signal Incident Correlation",
                toggle_switch(
                    "res-inc",
                    self.intelligence.res_incidents,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.res_incidents = !this.intelligence.res_incidents;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Post-Activation Health Guard",
                toggle_switch(
                    "res-post",
                    self.intelligence.res_post_verify,
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.res_post_verify = !this.intelligence.res_post_verify;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Disaster Recovery RPO Ceiling",
                number_stepper(
                    "res-rpo",
                    self.intelligence.res_max_rpo,
                    "h",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.res_max_rpo = (this.intelligence.res_max_rpo - 6).max(1);
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.res_max_rpo =
                            (this.intelligence.res_max_rpo + 6).min(720);
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Min Verified Snapshots",
                number_stepper(
                    "res-snaps",
                    self.intelligence.res_min_snaps,
                    "",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.res_min_snaps =
                            (this.intelligence.res_min_snaps - 1).max(1);
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.res_min_snaps =
                            (this.intelligence.res_min_snaps + 1).min(30);
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .child(kv_row(
                "Network Flap Alert Threshold",
                number_stepper(
                    "res-flap",
                    self.intelligence.res_flap_thresh,
                    "/h",
                    &t,
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.res_flap_thresh =
                            (this.intelligence.res_flap_thresh - 1).max(2);
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.intelligence.res_flap_thresh =
                            (this.intelligence.res_flap_thresh + 1).min(20);
                        cx.notify();
                    }),
                )
                .into_any_element(),
                &t,
            ))
            .into_any_element();

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "Autonomous System Intelligence",
                "Closed-loop telemetry trends, cross-subsystem human-approved decision queue, runtime drift & incident correlation, predictive resilience, cgroup v2 orchestration, and dependency-aware self-healing.",
                Some(header_actions.into_any_element()),
                &t,
            ))
            .child(metrics_row)
            .child(decision_panel)
            .child(split_two_col(resilience_telemetry_col, resilience_policy_col))
            .child(split_two_col(runtime_audit_col, orchestration_col))
            .child(trend_panel)
            .child(split_two_col(storage_col, security_col))
            .child(policy_panel)
            .child(events_panel)
            .into_any_element()
    }
}
