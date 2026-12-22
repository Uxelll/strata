//! Usage profiles and optional features (`profiles`).

use super::design_system::{
    btn, icon, notice, row, row_text, rows_card, section_title, segment, segmented_bar,
    status_badge, switch, BadgeTone, BtnVariant,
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
use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, Window};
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

        let toolbar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(
                btn("pr-validate", "Validate configuration", BtnVariant::Regular, false, &t)
                    .on_click(cx.listener(|this, _, _, cx| {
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
                                doc.get_path(&["desktop", "environment"])
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("plasma"),
                            ),
                            pd.scheduler,
                            if spec.perf_tuning {
                                &spec.perf_scheduler
                            } else {
                                "disabled"
                            },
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
                            title: "Profile and feature validation".into(),
                            subtitle: format!(
                                "Profile '{}' · {} schema error(s) · {} advisory(s)",
                                spec.profile,
                                schema_errs.len(),
                                notes.len()
                            ),
                            body,
                        });
                        cx.notify();
                    })),
            )
            .child(
                btn("pr-import", "Import preset…", BtnVariant::Flat, false, &t).on_click(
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
                btn("pr-export", "Export preset…", BtnVariant::Flat, false, &t).on_click(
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
                btn("pr-reset", "Reset overrides…", BtnVariant::Flat, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.open_confirm(
                            "Reset feature overrides",
                            "Reset all features to the defaults for the currently active profile?",
                            None,
                            "Reset overrides",
                            true,
                            ConfirmAction::ResetFeatureOverrides,
                            cx,
                        );
                    }),
                ),
            )
            .when(rebuild_needed, |d| {
                d.child(
                    btn("pr-rebuild", "Review updates", BtnVariant::Suggested, false, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.switch_to_page("lifecycle", cx);
                        })),
                )
            })
            .into_any_element();

        // Advisory notices.
        let mut advisories: Vec<String> = Vec::new();
        if self.profiles.has_battery && spec.profile == "desktop" {
            advisories.push(
                "Battery hardware detected while using the desktop profile — laptop provides adaptive power management.".into(),
            );
        }
        if spec.profile == "server" && feat_list.iter().any(|f| f.name == "gaming" && f.enabled) {
            advisories.push(
                "Gaming is enabled on the headless server profile. Desktop features are not available there.".into(),
            );
        }
        if feat_list
            .iter()
            .any(|f| f.name == "virtualization" && f.enabled)
            && !self.profiles.has_kvm
        {
            advisories.push(
                "Virtualization is enabled, but /dev/kvm is not currently present on this host.".into(),
            );
        }

        // Profile choices.
        let mut profile_cards: Vec<AnyElement> = Vec::new();
        for p in prof_list {
            let pid = p.id;
            let selected = p.active;
            let fg_muted = t.fg_muted;
            let mut card = div()
                .w(px(282.0))
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .h(px(176.0))
                .p(px(13.0))
                .rounded(px(12.0))
                .bg(if selected { t.accent_softer } else { t.card_bg })
                .border_1()
                .border_color(if selected { t.accent } else { t.border })
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .size(px(18.0))
                                .flex()
                                .flex_shrink_0()
                                .items_center()
                                .justify_center()
                                .rounded(px(999.0))
                                .bg(if selected { t.accent } else { t.view_bg })
                                .border_1()
                                .border_color(if selected { t.accent } else { t.border_strong })
                                .when(selected, |d| {
                                    d.child(div().size(px(6.0)).rounded(px(999.0)).bg(t.accent_fg))
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.fg)
                                .child(p.title),
                        )
                        .when(selected, |d| {
                            d.child(status_badge("Active", BadgeTone::Ok, &t))
                        }),
                )
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(fg_muted)
                        .child(p.summary),
                )
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            div()
                                .w_full()
                                .min_w(px(0.0))
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .text_color(fg_muted)
                                .child(format!("{} · Power {}", p.scheduler, p.power_policy)),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w(px(0.0))
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .text_color(fg_muted)
                                .child(format!(
                                    "{} audio · {} persistence",
                                    p.default_audio, p.recommended_persistence
                                )),
                        ),
                )
                .child(div().flex_1());
            if !p.active {
                card = card.child(
                    div().w_full().flex().justify_end().child(
                        btn(
                            format!("pr-sel-{}", pid),
                            "Use this profile",
                            BtnVariant::Regular,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if pid == "server" {
                                this.open_confirm(
                                    "Switch to headless server profile?",
                                    "Switching to server disables desktop packages and the display manager on the next rebuild.",
                                    None,
                                    "Switch to server",
                                    true,
                                    ConfirmAction::SwitchToServerProfile,
                                    cx,
                                );
                            } else {
                                let cfg = this.cfg.clone();
                                this.run_save(None, move || set_profile(&cfg, pid), cx);
                            }
                        })),
                    ),
                );
            }
            profile_cards.push(card.into_any_element());
        }

        // Feature filters/search.
        let q = self
            .profiles
            .feature_search
            .read(cx)
            .text()
            .trim()
            .to_ascii_lowercase();
        let filter_bar = {
            let mut bar = segmented_bar(&t);
            for (fid, flbl, count) in [
                ("all", "All", feat_list.len()),
                (
                    "enabled",
                    "Enabled",
                    feat_list.iter().filter(|f| f.enabled).count(),
                ),
                (
                    "overrides",
                    "Overrides",
                    feat_list.iter().filter(|f| f.is_override).count(),
                ),
                (
                    "Desktop & Media",
                    "Desktop & media",
                    feat_list.iter().filter(|f| f.category == "Desktop & Media").count(),
                ),
                (
                    "Dev & Compute",
                    "Dev & compute",
                    feat_list.iter().filter(|f| f.category == "Dev & Compute").count(),
                ),
                (
                    "Hardware & Peripherals",
                    "Hardware",
                    feat_list
                        .iter()
                        .filter(|f| f.category == "Hardware & Peripherals")
                        .count(),
                ),
            ] {
                let active = self.profiles.feature_filter == fid;
                let target = fid.to_string();
                bar = bar.child(
                    segment(
                        format!("pr-fflt-{}", fid),
                        format!("{} {}", flbl, count),
                        active,
                        &t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.profiles.feature_filter = target.clone();
                        cx.notify();
                    })),
                );
            }
            bar
        };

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

        let mut feat_rows: Vec<Div> = Vec::new();
        if visible_feats.is_empty() {
            feat_rows.push(
                row(&t)
                    .child(icon("search", 16.0, t.fg_muted))
                    .child(row_text(
                        "No matching features",
                        "Clear the search field or choose “All” above.",
                        &t,
                    )),
            );
        } else {
            for f in visible_feats {
                let fname = f.name;
                let cur_en = f.enabled;
                let mut impacts = Vec::new();
                if !f.packages.is_empty() {
                    impacts.push(format!("packages: {}", f.packages.join(", ")));
                }
                if !f.services.is_empty() {
                    impacts.push(format!("services: {}", f.services.join(", ")));
                }
                if !f.persisted_paths.is_empty() {
                    impacts.push(format!("kept: {}", f.persisted_paths.join(", ")));
                }
                let mut tags = div().flex().flex_row().flex_wrap().items_center().gap(px(6.0));
                tags = tags.child(
                    div()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(5.0))
                        .bg(t.card_alt_bg)
                        .text_size(px(10.5))
                        .text_color(t.fg_muted)
                        .child(f.category),
                );
                if f.is_override {
                    tags = tags.child(status_badge("Override", BadgeTone::Info, &t));
                }
                if f.requires_desktop && !active_prof.desktop_enabled {
                    tags = tags.child(status_badge("Needs desktop", BadgeTone::Warn, &t));
                }
                let mut text = div()
                    .flex_1()
                    .min_w(px(220.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(7.0))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.fg)
                                    .child(match f.name {
                                        "projectTools" => "Developer tools",
                                        "waydroid" => "Waydroid (Android)",
                                        other => other,
                                    }),
                            )
                            .child(tags),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .text_size(px(12.0))
                            .line_height(px(17.0))
                            .text_color(t.fg_muted)
                            .child(f.description),
                    );
                if !impacts.is_empty() {
                    text = text.child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .font_family("JetBrains Mono")
                            .text_size(px(10.5))
                            .text_color(t.fg_muted)
                            .child(impacts.join(" · ")),
                    );
                }
                feat_rows.push(
                    row(&t)
                        .child(text)
                        .child(switch(
                            format!("pr-fsw-{}", fname),
                            f.enabled,
                            &t,
                            cx.listener(move |this, _, _, cx| {
                                let cfg = this.cfg.clone();
                                this.run_save(None, move || set_feature(&cfg, fname, !cur_en), cx);
                            }),
                        )),
                );
            }
        }

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(
                section_title(
                    "How do you use this computer?",
                    Some("Each profile sets defaults for power, performance, desktop, and persistence"),
                    Some(toolbar),
                    &t,
                ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_start()
                    .gap(px(10.0))
                    .children(profile_cards),
            )
            .children(advisories.into_iter().map(|adv| {
                notice(BadgeTone::Warn, "Before you change profiles", adv, None, &t)
            }))
            .child(
                section_title(
                    "Features",
                    Some("Turn capabilities on or off. Changes are saved as overrides on top of the active profile."),
                    Some(
                        div()
                            .w(px(240.0))
                            .flex()
                            .flex_col()
                            .child(self.profiles.feature_search.clone())
                            .into_any_element(),
                    ),
                    &t,
                ),
            )
            .child(filter_bar)
            .child(rows_card(&t, feat_rows))
            .into_any_element()
    }
}
