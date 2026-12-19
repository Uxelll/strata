//! Profiles & Optional features (`profiles`).

use super::design_system::{
    badge, btn, callout, code_pill, empty_state, list_row, metric_tile, page_header, panel,
    panel_active, section_header, toggle_switch, BadgeTone, BtnVariant,
};
use super::state::{ConfirmAction, ModalState, PathTarget};
use super::StrataApp;
use crate::hardware::{detect_battery, detect_live_gpus};
use crate::lifecycle::{get_manifest_diff, PendingState};
use crate::schema::validate_manifest;
use crate::state::{
    extract_setup_spec, list_features, list_profiles, load_or_default_manifest, profile_detail_for,
    set_feature, set_profile,
};
use gpui::{div, prelude::*, px, AnyElement, Context, Window};
use std::path::Path;

impl StrataApp {
    pub(super) fn refresh_profiles_state(&mut self, cx: &mut Context<Self>) {
        self.profiles.has_battery = detect_battery();
        self.profiles.has_kvm = Path::new("/dev/kvm").exists();
        cx.notify();
    }

    pub(super) fn render_page_profiles(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens;
        let doc = self.cached_doc();
        let spec = extract_setup_spec(&doc);
        let prof_list = list_profiles(&doc);
        let feat_list = list_features(&doc);
        let active_prof = profile_detail_for(&spec.profile, &spec.profile);
        let rebuild_needed = self
            .cached_shell
            .as_ref()
            .and_then(|s| s.diff.as_ref().ok())
            .map(|d| d.pending_state == PendingState::RebuildNeeded)
            .unwrap_or_else(|| {
                get_manifest_diff(&self.cfg)
                    .map(|d| d.pending_state == PendingState::RebuildNeeded)
                    .unwrap_or(false)
            });

        let hdr_actions = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .child(
                btn("pr-validate", "Validate Config", BtnVariant::Tonal, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        let doc = load_or_default_manifest(&this.cfg);
                        let spec = extract_setup_spec(&doc);
                        let feat_list = list_features(&doc);
                        let pd = profile_detail_for(&spec.profile, &spec.profile);
                        let schema_errs = validate_manifest(&doc).err().unwrap_or_default();

                        let mut notes: Vec<String> = Vec::new();
                        for f in &feat_list {
                            if f.enabled && f.requires_desktop && !pd.desktop_enabled {
                                notes.push(format!(
                                    "Compatibility warning: feature '{}' requires a desktop stack, which is disabled on the '{}' profile.",
                                    f.name, spec.profile
                                ));
                            }
                        }
                        if feat_list.iter().any(|f| f.name == "gaming" && f.enabled)
                            && detect_live_gpus().is_empty()
                        {
                            notes.push("Advisory: 'gaming' feature is enabled, but no PCI GPU device was detected.".into());
                        }
                        if feat_list.iter().any(|f| f.name == "virtualization" && f.enabled)
                            && !Path::new("/dev/kvm").exists()
                        {
                            notes.push("Advisory: 'virtualization' feature is enabled, but /dev/kvm is unavailable on this host.".into());
                        }
                        if detect_battery() && spec.profile == "desktop" {
                            notes.push("Power tip: system has a battery, consider switching from 'desktop' to 'laptop' or 'powersave'.".into());
                        }

                        let mut body = format!(
                            "Active Profile: {} ({})\nDesktop Stack: {}\nDefault Scheduler: {} (effective: {})\nSchema v2 Validation: {}\n",
                            pd.title,
                            pd.id,
                            super::page_installer::desktop_label(
                                &spec.profile,
                                doc.get_path(&["desktop", "environment"]).and_then(|v| v.as_str()).unwrap_or("plasma"),
                            ),
                            pd.scheduler,
                            if spec.perf_tuning { &spec.perf_scheduler } else { "disabled" },
                            if schema_errs.is_empty() { "PASSED" } else { "FAILED" }
                        );
                        if !schema_errs.is_empty() {
                            body.push_str("\nSchema Errors:\n");
                            for e in &schema_errs {
                                body.push_str(&format!("  • {}\n", e));
                            }
                        }
                        if !notes.is_empty() {
                            body.push_str("\nCompatibility & Hardware Checks:\n");
                            for n in &notes {
                                body.push_str(&format!("  • {}\n", n));
                            }
                        } else if schema_errs.is_empty() {
                            body.push_str("\nNo compatibility conflicts or hardware mismatches detected.");
                        }

                        this.active_modal = Some(ModalState::Info {
                            title: "Profile & Feature Configuration Validation".into(),
                            subtitle: format!(
                                "Profile '{}' · {} schema error(s) · {} advisory(s)",
                                spec.profile,
                                schema_errs.len(),
                                notes.len()
                            ),
                            body,
                        });
                        cx.notify();
                    }),
                ),
            )
            .child(
                btn("pr-import", "Import Preset...", BtnVariant::Secondary, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.prompt_open_path(
                            "Import Profile & Feature Preset (.json)",
                            PathTarget::ImportProfilePreset,
                            cx,
                        );
                    }),
                ),
            )
            .child(
                btn("pr-export", "Export Preset...", BtnVariant::Secondary, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.prompt_save_path(
                            "Export Profile & Feature Preset (.json)",
                            "strata-profile-preset.json",
                            PathTarget::ExportProfilePreset,
                            cx,
                        );
                    }),
                ),
            )
            .child(
                btn("pr-reset", "Reset Overrides", BtnVariant::Danger, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.open_confirm(
                            "Reset Feature Overrides",
                            "Reset all 9 subsystem features to the defaults for the currently active profile?",
                            None,
                            "Reset Overrides",
                            true,
                            ConfirmAction::ResetFeatureOverrides,
                            cx,
                        );
                    }),
                ),
            )
            .when(rebuild_needed, |d| {
                d.child(
                    btn("pr-rebuild", "Rebuild & Switch →", BtnVariant::Primary, false, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.switch_to_page("lifecycle", cx);
                        })),
                )
            })
            .into_any_element();

        // Summary Row
        let enabled_n = feat_list.iter().filter(|f| f.enabled).count();
        let override_n = feat_list.iter().filter(|f| f.is_override).count();
        let eff_sched = if !spec.perf_tuning {
            "none (EEVDF)".to_string()
        } else if spec.perf_scheduler == "auto" {
            active_prof.scheduler.to_string()
        } else {
            spec.perf_scheduler.clone()
        };

        let summary_row = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(12.0))
            .child(metric_tile(
                "ACTIVE PROFILE",
                active_prof.title,
                format!("Power: {}", active_prof.power_policy),
                BadgeTone::Ok,
                &t,
            ))
            .child(metric_tile(
                "SCHEDULER",
                eff_sched,
                if spec.perf_tuning {
                    "Tuning active"
                } else {
                    "Tuning disabled"
                },
                BadgeTone::Info,
                &t,
            ))
            .child(metric_tile(
                "DESKTOP STACK",
                super::page_installer::desktop_label(
                    &spec.profile,
                    doc.get_path(&["desktop", "environment"])
                        .and_then(|v| v.as_str())
                        .unwrap_or("plasma"),
                ),
                if active_prof.desktop_enabled {
                    "Wayland + PipeWire"
                } else {
                    "Server footprint"
                },
                BadgeTone::Muted,
                &t,
            ))
            .child(metric_tile(
                "FEATURES",
                format!("{}/{}", enabled_n, feat_list.len()),
                if override_n > 0 {
                    format!("{} custom override(s)", override_n)
                } else {
                    "Matches profile defaults".into()
                },
                if override_n > 0 {
                    BadgeTone::Info
                } else {
                    BadgeTone::Ok
                },
                &t,
            ));

        // Diagnostics Advisories
        let mut advisories: Vec<String> = Vec::new();
        if self.profiles.has_battery && spec.profile == "desktop" {
            advisories.push(
                "Battery hardware detected while using 'desktop' profile — switch to 'laptop' for adaptive AC/battery power & scx_lavd."
                    .into(),
            );
        }
        if spec.profile == "server" && feat_list.iter().any(|f| f.name == "gaming" && f.enabled) {
            advisories.push(
                "Feature 'gaming' is enabled on the headless 'server' profile (Steam/Gamescope require desktop graphical support)."
                    .into(),
            );
        }
        if feat_list
            .iter()
            .any(|f| f.name == "virtualization" && f.enabled)
            && !self.profiles.has_kvm
        {
            advisories.push(
                "Feature 'virtualization' is enabled, but /dev/kvm is not currently present on this host."
                    .into(),
            );
        }

        // Role Profiles Grid
        let prof_panel = panel(&t)
            .child(section_header(
                "Choose a profile",
                Some("Each profile sets defaults for power, performance and storage."),
                None,
                &t,
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(10.0))
                    .children(prof_list.into_iter().map(|p| {
                        let pid = p.id;
                        let card = if p.active {
                            panel_active(&t)
                        } else {
                            panel(&t).bg(t.inset_bg)
                        };
                        card.flex_1()
                            .min_w(px(290.0))
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(t.fg)
                                            .child(p.title),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .flex_wrap()
                                            .gap(px(6.0))
                                            .child(code_pill(p.scheduler, &t))
                                            .when(p.active, |d| {
                                                d.child(badge("ACTIVE", BadgeTone::Ok, &t))
                                            }),
                                    ),
                            )
                            .child(div().w_full().min_w_0().text_size(px(12.0)).line_height(px(17.0)).text_color(t.fg_muted).child(p.summary))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(5.0))
                                    .child(code_pill(
                                        if p.desktop_enabled { "Desktop UI" } else { "Headless" },
                                        &t,
                                    ))
                                    .child(code_pill(format!("power: {}", p.power_policy), &t))
                                    .child(code_pill(format!("audio: {}", p.default_audio), &t))
                                    .child(code_pill(
                                        format!("persist: {}", p.recommended_persistence),
                                        &t,
                                    )),
                            )
                            .when(!p.active, |d| {
                                d.child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .flex_row()
                                        .justify_end()
                                        .gap(px(8.0))
                                        .child(
                                            btn(
                                                format!("pr-sel-{}", pid),
                                                "Select",
                                                BtnVariant::Tonal,
                                                false,
                                                &t,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if pid == "server" {
                                                    this.open_confirm(
                                                        "Switch to Headless Server Profile",
                                                        "Switching to 'server' disables desktop packages and display manager on next rebuild. Continue?",
                                                        None,
                                                        "Switch to Server",
                                                        true,
                                                        ConfirmAction::SwitchToServerProfile,
                                                        cx,
                                                    );
                                                } else {
                                                    let cfg = this.cfg.clone();
                                                    this.run_save(
                                                        None,
                                                        move || set_profile(&cfg, pid),
                                                        cx,
                                                    );
                                                }
                                            })),
                                        ),
                                )
                            })
                    })),
            );

        // Optional features Filter + List
        let q = self
            .profiles
            .feature_search
            .read(cx)
            .text()
            .trim()
            .to_ascii_lowercase();
        let filter_chips = div().flex().flex_row().flex_wrap().gap(px(6.0)).children(
            [
                ("all", "All"),
                ("enabled", "Enabled"),
                ("overrides", "Overrides"),
                ("Desktop & Media", "Desktop & Media"),
                ("Dev & Compute", "Dev & Compute"),
                ("Hardware & Peripherals", "Hardware"),
            ]
            .into_iter()
            .map(|(fid, flbl)| {
                let count = match fid {
                    "enabled" => feat_list.iter().filter(|f| f.enabled).count(),
                    "overrides" => feat_list.iter().filter(|f| f.is_override).count(),
                    "Desktop & Media" | "Dev & Compute" | "Hardware & Peripherals" => {
                        feat_list.iter().filter(|f| f.category == fid).count()
                    }
                    _ => feat_list.len(),
                };
                let active = self.profiles.feature_filter == fid;
                let tgt = fid.to_string();
                btn(
                    format!("pr-fflt-{}", fid),
                    format!("{} ({})", flbl, count),
                    if active {
                        BtnVariant::ChipActive
                    } else {
                        BtnVariant::ChipIdle
                    },
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.profiles.feature_filter = tgt.clone();
                    cx.notify();
                }))
            }),
        );

        let visible_feats: Vec<_> = feat_list
            .into_iter()
            .filter(|f| {
                let cat_ok = match self.profiles.feature_filter.as_str() {
                    "enabled" => f.enabled,
                    "overrides" => f.is_override,
                    "Desktop & Media" | "Dev & Compute" | "Hardware & Peripherals" => {
                        f.category == self.profiles.feature_filter
                    }
                    _ => true,
                };
                if !cat_ok {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                f.name.to_ascii_lowercase().contains(&q)
                    || f.description.to_ascii_lowercase().contains(&q)
                    || f.packages
                        .iter()
                        .any(|p| p.to_ascii_lowercase().contains(&q))
                    || f.services
                        .iter()
                        .any(|s| s.to_ascii_lowercase().contains(&q))
            })
            .collect();

        let feat_body: AnyElement = if visible_feats.is_empty() {
            empty_state(
                "No Matching Optional features",
                "Clear the search filter or choose 'All' above.",
                &t,
            )
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .children(visible_feats.into_iter().map(|f| {
                    let fname = f.name;
                    let cur_en = f.enabled;
                    let mut impacts = Vec::new();
                    if !f.packages.is_empty() {
                        impacts.push(format!("pkgs: {}", f.packages.join(", ")));
                    }
                    if !f.services.is_empty() {
                        impacts.push(format!("svcs: {}", f.services.join(", ")));
                    }
                    if !f.persisted_paths.is_empty() {
                        impacts.push(format!("persist: {}", f.persisted_paths.join(", ")));
                    }
                    list_row(&t)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(220.0))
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
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(t.fg)
                                                .child(f.name),
                                        )
                                        .child(code_pill(f.category, &t))
                                        .when(f.is_override, |d| {
                                            d.child(badge("OVERRIDE", BadgeTone::Info, &t))
                                        })
                                        .when(!f.is_override && f.default_enabled, |d| {
                                            d.child(badge("DEFAULT ON", BadgeTone::Ok, &t))
                                        })
                                        .when(
                                            f.requires_desktop && !active_prof.desktop_enabled,
                                            |d| {
                                                d.child(badge("NEEDS DESKTOP", BadgeTone::Warn, &t))
                                            },
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .text_size(px(12.0))
                                        .line_height(px(17.0))
                                        .text_color(t.fg_muted)
                                        .child(f.description),
                                )
                                .when(!impacts.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .w_full()
                                            .min_w_0()
                                            .font_family("JetBrains Mono")
                                            .text_size(px(11.0))
                                            .text_color(t.fg_muted)
                                            .child(impacts.join(" · ")),
                                    )
                                }),
                        )
                        .child(toggle_switch(
                            format!("pr-fsw-{}", fname),
                            f.enabled,
                            &t,
                            cx.listener(move |this, _, _, cx| {
                                let cfg = this.cfg.clone();
                                this.run_save(None, move || set_feature(&cfg, fname, !cur_en), cx);
                            }),
                        ))
                }))
                .into_any_element()
        };

        let feat_panel = panel(&t)
            .child(section_header(
                "Optional features",
                Some("Check what each feature needs before turning it on."),
                Some(
                    div()
                        .w(px(230.0))
                        .child(self.profiles.feature_search.clone())
                        .into_any_element(),
                ),
                &t,
            ))
            .child(filter_chips)
            .child(feat_body);

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                "Profiles & features",
                "Choose how you use this computer, then adjust individual features.",
                Some(hdr_actions),
                &t,
            ))
            .child(summary_row)
            .children(advisories.into_iter().map(|adv| {
                callout(BadgeTone::Warn, "Before you change profiles", adv, None, &t)
            }))
            .child(prof_panel)
            .child(feat_panel)
            .into_any_element()
    }
}
