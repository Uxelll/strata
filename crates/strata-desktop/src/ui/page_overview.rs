//! Workspace 1: System Overview (`overview`).

use super::design_system::{
    badge, btn, callout, code_pill, empty_state, inset_box, list_row, loading_state, metric_tile,
    page_header, panel, progress_bar, section_header, split_two_col, BadgeTone, BtnVariant,
};
use super::state::ConfirmAction;
use super::StrataApp;
use crate::lifecycle::{get_manifest_diff, get_system_status, PendingState};
use crate::state::{evaluate_origin_posture, initialize_origin_manifest, set_edition};
use crate::theme::get_theme;
use gpui::{div, prelude::*, px, AnyElement, Context, Window};

impl StrataApp {
    pub(super) fn render_page_overview(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let (status, diff_res) = if let Some(ref snap) = self.cached_shell {
            (snap.status.clone(), snap.diff.clone())
        } else {
            (get_system_status(&self.cfg), get_manifest_diff(&self.cfg))
        };
        let active_theme = get_theme(&status.palette);

        let hdr_actions = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .child(
                btn("ov-health", "Health Audit", BtnVariant::Tonal, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.switch_to_page("diagnostics", cx);
                        this.trigger_async_diagnostics(false, false, false, None, cx);
                    }),
                ),
            )
            .child(
                btn(
                    "ov-rebuild",
                    "Rebuild & Preview",
                    BtnVariant::Primary,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.switch_to_page("lifecycle", cx);
                })),
            )
            .into_any_element();

        // 3-Stage Pipeline Tiles
        let s1_tone = if status.manifest_valid {
            BadgeTone::Ok
        } else if !status.manifest_exists {
            BadgeTone::Warn
        } else {
            BadgeTone::Err
        };
        let s1_tile = metric_tile(
            "1 · DESIRED MANIFEST",
            status.hostname.clone(),
            format!(
                "{} · User {} · Profile {} · Kernel {}",
                status.distro, status.username, status.profile, status.kernel_track
            ),
            s1_tone,
            &t,
        )
        .when(!status.manifest_exists, |d| {
            d.child(
                div().px(px(12.0)).pb(px(12.0)).child(
                    btn(
                        "ov-init-manifest",
                        "Initialize Origin manifest.json",
                        BtnVariant::Primary,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let cfg = this.cfg.clone();
                        this.run_save(None, move || initialize_origin_manifest(&cfg), cx);
                    })),
                ),
            )
        });

        let (s2_val, s2_sub, s2_tone) = match &diff_res {
            Ok(d) => match d.pending_state {
                PendingState::RebuildNeeded => (
                    format!("{} pending", d.changes.len().max(1)),
                    d.reason.clone(),
                    BadgeTone::Warn,
                ),
                PendingState::RebootRequired => {
                    ("Staged (--boot)".into(), d.reason.clone(), BadgeTone::Warn)
                }
                PendingState::Synced => ("0 pending".into(), d.reason.clone(), BadgeTone::Ok),
                PendingState::NoBaseline => ("Initial".into(), d.reason.clone(), BadgeTone::Info),
            },
            Err(e) => ("Unavailable".into(), e.clone(), BadgeTone::Err),
        };
        let s2_tile = metric_tile("2 · PENDING CHANGES", s2_val, s2_sub, s2_tone, &t);

        let s3_tile = metric_tile(
            "3 · ACTIVATED SYSTEM",
            format!("Gen {}", status.current_generation),
            format!(
                "Persistence: {} · {} Btrfs snapshot(s)",
                status.persistence_preset, status.snapshot_count
            ),
            BadgeTone::Info,
            &t,
        );

        let pipeline = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(12.0))
            .child(s1_tile)
            .child(s2_tile)
            .child(s3_tile);

        // Diff Left Panel
        let mut has_diff_action = false;
        let mut diff_btns = div().flex().flex_row().flex_wrap().gap(px(8.0));
        if let Ok(ref d) = diff_res {
            if d.pending_state == PendingState::RebuildNeeded {
                has_diff_action = true;
                diff_btns = diff_btns.child(
                    btn(
                        "ov-diff-rb",
                        "Rebuild & Switch",
                        BtnVariant::Primary,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.switch_to_page("lifecycle", cx);
                    })),
                );
            }
            if d.has_backup {
                has_diff_action = true;
                diff_btns = diff_btns.child(
                    btn("ov-diff-bak", "Restore .bak", BtnVariant::Danger, false, &t).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.open_confirm(
                                "Restore Backup Manifest",
                                "Overwrite manifest.json with manifest.json.bak?",
                                None,
                                "Restore Backup",
                                true,
                                ConfirmAction::RestoreManifestBackup,
                                cx,
                            );
                        }),
                    ),
                );
            }
        }
        let baseline_sub = match &diff_res {
            Ok(d) => format!(
                "Target: {} · Baseline: {}",
                self.cfg.manifest_path.value.display(),
                d.source.label()
            ),
            Err(_) => format!("Target: {}", self.cfg.manifest_path.value.display()),
        };

        let diff_body: AnyElement = match &diff_res {
            Ok(diff) => match diff.pending_state {
                PendingState::NoBaseline => {
                    empty_state("No Baseline Snapshot Yet", diff.reason.clone(), &t)
                        .into_any_element()
                }
                PendingState::Synced => {
                    empty_state("Manifest Synchronized", diff.reason.clone(), &t).into_any_element()
                }
                PendingState::RebootRequired if diff.changes.is_empty() => {
                    empty_state("Staged for Next Boot", diff.reason.clone(), &t).into_any_element()
                }
                PendingState::RebuildNeeded | PendingState::RebootRequired => div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.fg_muted)
                            .child(diff.reason.clone()),
                    )
                    .children(diff.changes.iter().map(|ch| {
                        list_row(&t).child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(div().flex().child(code_pill(ch.key.clone(), &t)))
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .font_family("JetBrains Mono")
                                        .text_size(px(11.5))
                                        .text_color(t.err_fg)
                                        .child(format!("− {}", ch.before)),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .font_family("JetBrains Mono")
                                        .text_size(px(11.5))
                                        .text_color(t.ok_fg)
                                        .child(format!("+ {}", ch.after)),
                                ),
                        )
                    }))
                    .into_any_element(),
            },
            Err(e) => div()
                .text_size(px(12.0))
                .text_color(t.err_fg)
                .child(e.clone())
                .into_any_element(),
        };

        let left_panel = panel(&t)
            .child(section_header(
                "Pending Manifest Diff",
                Some(&baseline_sub),
                if has_diff_action {
                    Some(diff_btns.into_any_element())
                } else {
                    None
                },
                &t,
            ))
            .child(diff_body);

        // Right Column: System Inspector + Quick Workflows
        let meta_rows = [
            (
                "Distribution",
                format!("{} {}", status.distro, status.version),
            ),
            (
                "Hostname / User",
                format!("{} / {}", status.hostname, status.username),
            ),
            ("Hardware Profile", status.profile.clone()),
            ("Kernel Track", status.kernel_track.clone()),
            ("Persistence Tier", status.persistence_preset.clone()),
            (
                "Design Palette",
                format!(
                    "{} ({} · {})",
                    active_theme.name, active_theme.mode, active_theme.contrast
                ),
            ),
            (
                "Flake Directory",
                self.cfg.flake_dir.value.display().to_string(),
            ),
        ];

        let insp_panel = panel(&t)
            .child(section_header(
                "System Inspector",
                Some("Resolved runtime & manifest metadata"),
                None,
                &t,
            ))
            .children(meta_rows.into_iter().map(|(k, v)| {
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(130.0))
                            .flex_shrink_0()
                            .text_size(px(12.0))
                            .text_color(t.fg_muted)
                            .child(k),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(150.0))
                            .font_family("JetBrains Mono")
                            .text_size(px(11.5))
                            .text_color(t.fg)
                            .child(v),
                    )
            }));

        let wf_panel = panel(&t)
            .child(section_header(
                "Direct Workflows",
                Some("Jump to common operations"),
                None,
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(8.0))
                    .children(
                        [
                            ("Packages", "packages"),
                            ("Nix Profiles", "nix_profiles"),
                            ("Profiles & Features", "profiles"),
                            ("Persistence", "persistence"),
                            ("Themes", "themes"),
                            ("Installer", "installer"),
                        ]
                        .into_iter()
                        .map(|(lbl, target)| {
                            btn(
                                format!("ov-wf-{}", target),
                                lbl,
                                BtnVariant::Tonal,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.switch_to_page(target, cx);
                                },
                            ))
                        }),
                    ),
            );

        let right_col = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(insp_panel)
            .child(wf_panel);

        // Live Telemetry & Core Services Split
        let tel_refresh = btn(
            "ov-tel-ref",
            "Refresh Telemetry",
            BtnVariant::Tonal,
            false,
            &t,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.trigger_async_overview_telemetry(cx);
        }));

        let tel_body: AnyElement = if let Some(ref tel) = self.overview.telemetry {
            let mut col = div().flex().flex_col().gap(px(10.0));
            if !tel.warnings.is_empty() {
                col = col.child(callout(
                    BadgeTone::Warn,
                    format!("Active System Alerts ({})", tel.warnings.len()),
                    tel.warnings
                        .iter()
                        .map(|w| format!("• {}", w))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    Some(
                        btn(
                            "ov-warn-diag",
                            "Open Diagnostics →",
                            BtnVariant::Tonal,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.switch_to_page("diagnostics", cx);
                        }))
                        .into_any_element(),
                    ),
                    &t,
                ));
            }

            let gpu_desc = if tel.gpus.is_empty() {
                "Framebuffer / Integrated".to_string()
            } else {
                tel.gpus
                    .iter()
                    .map(|g| format!("{} ({} · {})", g.vendor, g.driver, g.bdf))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let disp_conn: Vec<String> = tel
                .displays
                .iter()
                .filter(|d| d.connected)
                .map(|d| match d.modes.first() {
                    Some(m) => format!("{} ({})", d.connector, m),
                    None => d.connector.clone(),
                })
                .collect();
            let net_desc = if tel.network_ifaces.is_empty() {
                "None detected".to_string()
            } else {
                tel.network_ifaces
                    .iter()
                    .map(|n| match n.speed_mbps {
                        Some(sp) => format!("{} [{}/{} {}Mb/s]", n.name, n.kind, n.operstate, sp),
                        None => format!("{} [{}/{}]", n.name, n.kind, n.operstate),
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };

            col = col.child(
                inset_box(&t)
                    .child(super::design_system::eyebrow(
                        "HOST HARDWARE & NETWORK TOPOLOGY",
                        &t,
                    ))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(px(11.5))
                            .line_height(px(17.0))
                            .text_color(t.fg)
                            .child(format!(
                                "CPU: {} ({} cores · {})\nGPUs: {}\nDisplays: {}\nNetwork: {}",
                                tel.cpu.model_name,
                                tel.cpu.core_count,
                                tel.cpu.uarch,
                                gpu_desc,
                                if disp_conn.is_empty() {
                                    "None connected / headless".into()
                                } else {
                                    disp_conn.join(", ")
                                },
                                net_desc,
                            )),
                    ),
            );

            col = col.child(
                inset_box(&t).child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(11.5))
                        .line_height(px(17.0))
                        .text_color(t.fg_muted)
                        .child(format!(
                            "Load Avg: {} · {} · {}   |   Uptime: {}   |   Kernel {} · scx {} ({})",
                            tel.load.load1,
                            tel.load.load5,
                            tel.load.load15,
                            tel.load.uptime_formatted,
                            tel.load.kernel_release,
                            tel.load.scx_state,
                            tel.load.scx_ops
                        )),
                ),
            );

            let mk_meter = |label: String, pct: u8, detail: String| {
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .justify_between()
                            .gap(px(6.0))
                            .child(div().text_size(px(12.0)).text_color(t.fg).child(label))
                            .child(
                                div()
                                    .font_family("JetBrains Mono")
                                    .text_size(px(11.5))
                                    .text_color(t.fg_muted)
                                    .child(detail),
                            ),
                    )
                    .child(progress_bar((pct.min(100) as f32) / 100.0, Some(pct), &t))
            };

            if let Some(pct) = (tel.memory.used_mib * 100).checked_div(tel.memory.total_mib) {
                let pct = pct as u8;
                col = col.child(mk_meter(
                    "System Memory".into(),
                    pct,
                    format!(
                        "{} / {} MiB ({}%)",
                        tel.memory.used_mib, tel.memory.total_mib, pct
                    ),
                ));
            }
            if let Some(pct) =
                (tel.memory.swap_used_mib * 100).checked_div(tel.memory.swap_total_mib)
            {
                let pct = pct as u8;
                col = col.child(mk_meter(
                    "Swap / Zram".into(),
                    pct,
                    format!(
                        "{} / {} MiB ({}%)",
                        tel.memory.swap_used_mib, tel.memory.swap_total_mib, pct
                    ),
                ));
            }
            for m in [&tel.root_usage, &tel.persist_usage, &tel.nix_usage]
                .into_iter()
                .flatten()
            {
                col = col.child(mk_meter(
                    format!("Mount {}", m.mount_point),
                    m.used_percent,
                    format!(
                        "{:.1} / {:.1} GiB ({}%)",
                        m.used_gib, m.total_gib, m.used_percent
                    ),
                ));
            }
            if tel.psi.available {
                let psi = tel.psi;
                col = col.child(
                    list_row(&t)
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(t.fg)
                                .child("Kernel PSI Stall (avg10 / avg60)"),
                        )
                        .child(
                            div()
                                .font_family("JetBrains Mono")
                                .text_size(px(11.5))
                                .text_color(t.fg_muted)
                                .child(format!(
                                    "CPU {:.1}%/{:.1}% · Mem {:.1}%/{:.1}% · I/O {:.1}%/{:.1}%",
                                    psi.cpu_some.avg10,
                                    psi.cpu_some.avg60,
                                    psi.memory_some.avg10,
                                    psi.memory_some.avg60,
                                    psi.io_some.avg10,
                                    psi.io_some.avg60,
                                )),
                        ),
                );
            }
            if let Some(ref bh) = tel.boot_health {
                col = col.child(
                    list_row(&t)
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(t.fg)
                                .child("Boot Health Guard"),
                        )
                        .child(badge(
                            if bh.ok {
                                format!("Verified ({})", bh.timestamp_utc)
                            } else {
                                format!("Degraded ({} failed)", bh.failed_units.len())
                            },
                            if bh.ok {
                                BadgeTone::Ok
                            } else {
                                BadgeTone::Warn
                            },
                            &t,
                        )),
                );
            }
            col.into_any_element()
        } else {
            loading_state(
                "Collecting live memory, load, CPU/GPU, and storage metrics...",
                &t,
            )
            .into_any_element()
        };

        let tel_panel = panel(&t)
            .child(section_header(
                "Live System Telemetry & Mount Capacity",
                Some("Kernel memory, load average, hardware & storage partitions"),
                Some(tel_refresh.into_any_element()),
                &t,
            ))
            .child(tel_body);

        let svc_body: AnyElement = if let Some(ref tel) = self.overview.telemetry {
            let active_nix = if tel.active_nix_profile.is_empty() {
                "none detected"
            } else {
                tel.active_nix_profile.as_str()
            };
            let fc = tel.failed_units.len();
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(div().flex().flex_row().flex_wrap().gap(px(6.0)).children(
                    tel.services.iter().map(|s| {
                        let tone = BadgeTone::from_status(match s.state.as_str() {
                            "active" => "ok",
                            "failed" | "activating" | "deactivating" => "warn",
                            _ => "muted",
                        });
                        div()
                            .px(px(9.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(t.inset_bg)
                            .border_1()
                            .border_color(match tone {
                                BadgeTone::Ok => t.ok_border,
                                BadgeTone::Warn => t.warn_border,
                                _ => t.hairline,
                            })
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().text_size(px(12.0)).text_color(t.fg).child(s.label))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(t.fg_muted)
                                    .child(s.state.clone()),
                            )
                    }),
                ))
                .child(
                    list_row(&t)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(180.0))
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(badge("NIX PROFILES", BadgeTone::Info, &t))
                                .child(code_pill(active_nix.to_string(), &t))
                                .child(div().text_size(px(11.5)).text_color(t.fg_muted).child(
                                    format!(
                                        "{} profile(s) · {} pkg(s)",
                                        tel.nix_profiles_count, tel.nix_profile_packages_count
                                    ),
                                )),
                        )
                        .child(
                            btn(
                                "ov-open-nixp",
                                "Manage Profiles",
                                BtnVariant::Tonal,
                                false,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.switch_to_page("nix_profiles", cx);
                            })),
                        ),
                )
                .child(
                    list_row(&t).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(badge(
                                format!("{} failed", fc),
                                if fc == 0 {
                                    BadgeTone::Ok
                                } else {
                                    BadgeTone::Err
                                },
                                &t,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(160.0))
                                    .text_size(px(12.0))
                                    .text_color(t.fg_muted)
                                    .child(if tel.failed_units.is_empty() {
                                        "All active systemd units nominal.".to_string()
                                    } else {
                                        tel.failed_units.join(", ")
                                    }),
                            ),
                    ),
                )
                .into_any_element()
        } else {
            loading_state("Checking systemd services and active Nix profiles...", &t)
                .into_any_element()
        };

        let svc_panel = panel(&t)
            .child(section_header(
                "Core Services & Nix Profile Status",
                Some("Systemd daemon states, failed units, and active Nix profiles"),
                None,
                &t,
            ))
            .child(svc_body);

        // Activity Feed
        let filtered_records: Vec<_> = self
            .cached_history()
            .iter()
            .take(20)
            .filter(|r| match self.overview.activity_filter.as_str() {
                "ok" => r.ok,
                "err" => !r.ok,
                _ => true,
            })
            .take(10)
            .cloned()
            .collect();

        let act_controls = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(6.0))
            .children(
                [("all", "All"), ("ok", "OK"), ("err", "Errors")]
                    .into_iter()
                    .map(|(fid, lbl)| {
                        let active = self.overview.activity_filter == fid;
                        let target = fid.to_string();
                        btn(
                            format!("ov-act-flt-{}", fid),
                            lbl,
                            if active {
                                BtnVariant::ChipActive
                            } else {
                                BtnVariant::ChipIdle
                            },
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.overview.activity_filter = target.clone();
                            cx.notify();
                        }))
                    }),
            )
            .child(
                btn("ov-clr-hist", "Clear History", BtnVariant::Tonal, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.open_confirm(
                            "Clear Operation History",
                            "Clear all recorded Control Center operation logs?",
                            None,
                            "Clear History",
                            true,
                            ConfirmAction::ClearHistory,
                            cx,
                        );
                    }),
                ),
            )
            .into_any_element();

        let act_body: AnyElement = if filtered_records.is_empty() {
            empty_state(
                "No Operations Recorded Yet",
                "Configuration saves, Nix profile edits, snapshots, and system builds appear here automatically.",
                &t,
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(filtered_records.into_iter().map(|rec| {
                    list_row(&t)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(220.0))
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(badge(
                                    if rec.ok { "OK" } else { "ERR" },
                                    if rec.ok {
                                        BadgeTone::Ok
                                    } else {
                                        BadgeTone::Err
                                    },
                                    &t,
                                ))
                                .child(code_pill(rec.category, &t))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(t.fg)
                                        .child(rec.action),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(160.0))
                                        .text_size(px(11.5))
                                        .text_color(t.fg_muted)
                                        .child(rec.summary),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(11.0))
                                .text_color(t.fg_muted)
                                .child(rec.timestamp_utc),
                        )
                }))
                .into_any_element()
        };

        let act_panel = panel(&t)
            .child(section_header(
                "Recent Control Center Activity",
                Some("Persistent audit trail of Control Center saves, builds, and Nix operations"),
                Some(act_controls),
                &t,
            ))
            .child(act_body);

        let doc = self.cached_doc();
        let posture = evaluate_origin_posture(&doc);
        let is_origin = posture.edition == "origin";
        let posture_actions = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(badge(
                format!(
                    "{}/{} safeguards",
                    posture.active_count, posture.total_count
                ),
                if posture.active_count == posture.total_count {
                    BadgeTone::Ok
                } else {
                    BadgeTone::Info
                },
                &t,
            ))
            .when(!is_origin || posture.active_count < posture.total_count, |d| {
                d.child(
                    btn(
                        "ov-adopt-origin",
                        if is_origin {
                            "Restore Origin Defaults"
                        } else {
                            "Switch to Origin"
                        },
                        BtnVariant::Tonal,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let cfg = this.cfg.clone();
                        this.run_save(None, move || set_edition(&cfg, "origin", true), cx);
                    })),
                )
            })
            .when(is_origin, |d| {
                d.child(
                    btn(
                        "ov-switch-standard",
                        "Switch to Standard",
                        BtnVariant::ChipIdle,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let cfg = this.cfg.clone();
                        this.run_save(None, move || set_edition(&cfg, "standard", true), cx);
                    })),
                )
            })
            .into_any_element();

        let origin_posture_panel = panel(&t)
            .child(section_header(
                if is_origin {
                    "StrataOS Origin — Essential Safeguards"
                } else {
                    "Edition & Origin Safeguards (Standard Mode)"
                },
                Some(if is_origin {
                    "Focused, privacy-first, quiet operating system posture — every safeguard remains fully user-overridable."
                } else {
                    "Full autonomous StrataOS suite active. Adopt Origin anytime for quiet, encrypted-DNS, minimal-persistence defaults."
                }),
                Some(posture_actions),
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(8.0))
                    .children(posture.pillars.into_iter().map(|p| {
                        inset_box(&t)
                            .flex_1()
                            .min_w(px(195.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(t.fg)
                                            .child(p.label),
                                    )
                                    .child(badge(
                                        if p.active { "ACTIVE" } else { "CUSTOM" },
                                        if p.active {
                                            BadgeTone::Ok
                                        } else {
                                            BadgeTone::Muted
                                        },
                                        &t,
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(t.fg_muted)
                                    .child(p.detail),
                            )
                    })),
            );

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                if is_origin {
                    "StrataOS Origin"
                } else {
                    "System Overview"
                },
                if is_origin {
                    "Return to the essential layer: ephemeral root, declarative state, privacy-first defaults, and reversible generations."
                } else {
                    "Declarative state pipeline comparing desired manifest.json, pending changes, and the active NixOS generation."
                },
                Some(hdr_actions),
                &t,
            ))
            .child(pipeline)
            .child(origin_posture_panel)
            .when(!status.manifest_valid && !status.manifest_errors.is_empty(), |d| {
                d.child(callout(
                    BadgeTone::Err,
                    "SCHEMA v2 ERROR",
                    status.manifest_errors.join("; "),
                    None,
                    &t,
                ))
            })
            .child(split_two_col(left_panel.into_any_element(), right_col.into_any_element()))
            .child(split_two_col(tel_panel.into_any_element(), svc_panel.into_any_element()))
            .child(act_panel)
            .into_any_element()
    }
}
