//! Overview (`overview`): calm status-first home for the device.

use super::design_system::{
    btn, clickable_row, code_inline, icon, notice, row, row_icon, row_text, rows_card, section_title,
    status_card, status_text, BadgeTone, BtnVariant,
};
use super::state::ConfirmAction;
use super::StrataApp;
use crate::lifecycle::{get_manifest_diff, get_system_status, PendingState};
use crate::state::{initialize_origin_manifest, set_edition};
use crate::theme::get_theme;
use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, Window};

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
        let is_origin = status.edition == "origin";
        let pending = match &diff_res {
            Ok(diff) => diff.pending_state,
            Err(_) => PendingState::NoBaseline,
        };

        let (icon_name, tone, headline, guidance, action, target) = if !status.manifest_exists {
            (
                "settings",
                BadgeTone::Warn,
                "Set up your system",
                "Create a configuration to start tracking changes.",
                "Open configuration",
                "settings",
            )
        } else if !status.manifest_valid {
            (
                "alert",
                BadgeTone::Err,
                "Check your configuration",
                "Fix the errors below before building a new version.",
                "Edit configuration",
                "settings",
            )
        } else {
            match pending {
                PendingState::Synced => (
                    "check-circle",
                    BadgeTone::Ok,
                    "Your settings are in sync",
                    "Your saved settings match the active system.",
                    "Explore apps",
                    "packages",
                ),
                PendingState::RebootRequired => (
                    "power",
                    BadgeTone::Warn,
                    "Restart to finish",
                    "A new version is ready for your next boot. Save your work before restarting.",
                    "View versions",
                    "lifecycle",
                ),
                PendingState::RebuildNeeded => (
                    "updates",
                    BadgeTone::Info,
                    "Changes are ready to review",
                    "New packages and settings are ready. Review the changes before switching.",
                    "Review updates",
                    "lifecycle",
                ),
                PendingState::NoBaseline => (
                    "updates",
                    BadgeTone::Info,
                    "Set up your first build",
                    "Build your saved configuration to establish a starting point.",
                    "View build options",
                    "lifecycle",
                ),
            }
        };

        let hero_actions = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(
                btn("ov-health", "Run diagnostics", BtnVariant::Flat, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.switch_to_page("diagnostics", cx);
                        this.trigger_async_diagnostics(
                            false,
                            false,
                            false,
                            Some("Health check complete."),
                            cx,
                        );
                    }),
                ),
            )
            .child(
                btn("ov-rebuild", action, BtnVariant::Suggested, false, &t).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.switch_to_page(target, cx);
                    }),
                ),
            )
            .into_any_element();

        let status_view = status_card(icon_name, tone, headline, guidance, Some(hero_actions), &t);

        let manifest_setup = (!status.manifest_exists).then(|| {
            div()
                .w_full()
                .min_w(px(0.0))
                .child(notice(
                    BadgeTone::Warn,
                    "No configuration file yet",
                    "Create an Origin configuration to track package, service, and appearance changes.",
                    Some(
                        btn(
                            "ov-init-manifest",
                            "Create Origin configuration",
                            BtnVariant::Suggested,
                            false,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let cfg = this.cfg.clone();
                            this.run_save(None, move || initialize_origin_manifest(&cfg), cx);
                        }))
                        .into_any_element(),
                    ),
                    &t,
                ))
        });

        let invalid_config = (!status.manifest_valid && !status.manifest_errors.is_empty())
            .then(|| {
                notice(
                    BadgeTone::Err,
                    "Configuration errors",
                    status.manifest_errors.join("; "),
                    None,
                    &t,
                )
            });

        // Pending changes group.
        let mut diff_actions = div().flex().flex_row().flex_wrap().gap(px(8.0));
        let mut has_diff_action = false;
        if let Ok(ref d) = diff_res {
            if d.pending_state == PendingState::RebuildNeeded {
                has_diff_action = true;
                diff_actions = diff_actions.child(
                    btn("ov-diff-rb", "View build options", BtnVariant::Regular, false, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.switch_to_page("lifecycle", cx);
                        })),
                );
            }
            if d.has_backup {
                has_diff_action = true;
                diff_actions = diff_actions.child(
                    btn("ov-diff-bak", "Restore backup", BtnVariant::Danger, false, &t).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.open_confirm(
                                "Restore backup manifest",
                                "Overwrite manifest.json with manifest.json.bak?",
                                None,
                                "Restore backup",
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
            Ok(d) if d.pending_state == PendingState::NoBaseline => "Saved configuration".into(),
            Ok(d) => format!("Comparing saved settings with {}", d.source.label()),
            Err(_) => format!("Target: {}", self.cfg.manifest_path.value.display()),
        };

        let diff_body: AnyElement = match &diff_res {
            Err(error) => card_error(error.clone(), &t),
            Ok(diff) => match diff.pending_state {
                PendingState::NoBaseline => card_message(
                    "check-circle",
                    BadgeTone::Info,
                    "No previous build yet",
                    "After your first build, changes to your configuration will appear here.",
                    &t,
                ),
                PendingState::Synced => card_message(
                    "check-circle",
                    BadgeTone::Ok,
                    "No pending changes",
                    "Your saved configuration matches the active system.",
                    &t,
                ),
                PendingState::RebootRequired if diff.changes.is_empty() => card_message(
                    "power",
                    BadgeTone::Warn,
                    "Staged for next boot",
                    diff.reason.clone(),
                    &t,
                ),
                PendingState::RebuildNeeded | PendingState::RebootRequired => {
                    let mut rows = Vec::new();
                    rows.push(
                        row(&t).child(row_text("Pending changes", diff.reason.clone(), &t)),
                    );
                    for change in diff.changes.iter() {
                        rows.push(
                            row(&t)
                                .items_start()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(code_inline(change.key.clone(), &t))
                                .child(
                                    div()
                                        .font_family("JetBrains Mono")
                                        .text_size(px(11.0))
                                        .text_color(t.error)
                                        .child(format!("− {}", change.before)),
                                )
                                .child(
                                    div()
                                        .font_family("JetBrains Mono")
                                        .text_size(px(11.0))
                                        .text_color(t.success)
                                        .child(format!("+ {}", change.after)),
                                ),
                        );
                    }
                    rows_card(&t, rows).into_any_element()
                }
            },
        };

        let changes_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title(
                "Changes to review",
                Some(&baseline_sub),
                Some(if has_diff_action {
                    diff_actions.into_any_element()
                } else {
                    div().into_any_element()
                }),
                &t,
            ))
            .child(diff_body);

        // At-a-glance group.
        let gen_label = super::design_system::generation_label(&status.current_generation);
        let update_sub = match &diff_res {
            Ok(d) => match d.pending_state {
                PendingState::RebuildNeeded => format!(
                    "Generation {} · {} change{} ready",
                    gen_label,
                    d.changes.len().max(1),
                    if d.changes.len() == 1 { "" } else { "s" }
                ),
                PendingState::RebootRequired => {
                    format!("Generation {} · Restart to finish", gen_label)
                }
                PendingState::Synced => format!("Generation {} · Up to date", gen_label),
                PendingState::NoBaseline => "No active configuration to compare yet".into(),
            },
            Err(_) => "Unable to compare configuration".into(),
        };
        let (update_text, update_tone) = match &diff_res {
            Ok(d) if d.pending_state == PendingState::Synced => ("Synced", BadgeTone::Ok),
            Ok(d) if d.pending_state == PendingState::RebuildNeeded => {
                ("Pending", BadgeTone::Warn)
            }
            Ok(d) if d.pending_state == PendingState::RebootRequired => {
                ("Restart needed", BadgeTone::Warn)
            }
            Ok(_) => ("First build", BadgeTone::Info),
            Err(_) => ("Unavailable", BadgeTone::Err),
        };
        let diag_summary = self.diag.report.as_ref().map(|r| {
            if r.fail_count > 0 {
                (format!("{} issue{} found", r.fail_count, if r.fail_count == 1 { "" } else { "s" }), BadgeTone::Err, "alert")
            } else if r.warn_count > 0 {
                (format!("{} warning{}", r.warn_count, if r.warn_count == 1 { "" } else { "s" }), BadgeTone::Warn, "alert")
            } else {
                ("No issues".into(), BadgeTone::Ok, "check-circle")
            }
        });

        let updates_row = clickable_row("ov-glance-updates", &t)
            .on_click(cx.listener(|this, _, _, cx| this.switch_to_page("lifecycle", cx)))
            .child(row_icon("updates", BadgeTone::Info, &t))
            .child(row_text("Updates", update_sub, &t))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(status_text("info", update_text, update_tone, &t))
                    .child(icon("chevron-right", 15.0, t.fg_muted)),
            );

        let snapshots_row = clickable_row("ov-glance-snapshots", &t)
            .on_click(cx.listener(|this, _, _, cx| this.switch_to_page("snapshots", cx)))
            .child(row_icon("history", BadgeTone::Muted, &t))
            .child(row_text(
                "Snapshots",
                format!(
                    "{} snapshot{} · {} preset",
                    status.snapshot_count,
                    if status.snapshot_count == 1 { "" } else { "s" },
                    status.persistence_preset
                ),
                &t,
            ))
            .child(icon("chevron-right", 15.0, t.fg_muted));

        let diagnostics_row = clickable_row("ov-glance-diagnostics", &t)
            .on_click(cx.listener(|this, _, _, cx| this.switch_to_page("diagnostics", cx)))
            .child(row_icon("health", BadgeTone::Ok, &t))
            .child(row_text(
                "Diagnostics",
                "System health and configuration checks",
                &t,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .children(diag_summary.map(|(label, tone, ic)| {
                        status_text(ic, label, tone, &t).into_any_element()
                    }))
                    .child(icon("chevron-right", 15.0, t.fg_muted)),
            );

        let glance_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title("At a glance", None, None, &t))
            .child(rows_card(
                &t,
                vec![
                    div().w_full().min_w(px(0.0)).child(updates_row),
                    div().w_full().min_w(px(0.0)).child(snapshots_row),
                    div().w_full().min_w(px(0.0)).child(diagnostics_row),
                ],
            ));

        // Quick links.
        let quick_targets = [
            ("Apps", "packages", "apps", "Declare software and browse new apps"),
            ("Usage & features", "profiles", "sliders", "Choose how this computer is used"),
            ("Appearance", "themes", "palette", "Choose colors, contrast, and style"),
            ("Persistence", "persistence", "archive", "Keep files across restarts"),
        ];
        let quick_rows: Vec<Div> = quick_targets
            .iter()
            .map(|(label, target, ic, sub)| {
                let target = *target;
                div().w_full().min_w(px(0.0)).child(
                    clickable_row(format!("ov-quick-{}", target), &t)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.switch_to_page(target, cx)
                        }))
                        .child(row_icon(ic, BadgeTone::Muted, &t))
                        .child(row_text(*label, *sub, &t))
                        .child(icon("chevron-right", 15.0, t.fg_muted)),
                )
            })
            .collect();
        let quick_section = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .child(section_title("Quick links", None, None, &t))
            .child(rows_card(&t, quick_rows));

        // Device details expander content.
        let meta_rows = [
            (
                "Distribution",
                format!("{} {}", status.distro, status.version),
            ),
            (
                "Hostname and user",
                format!("{} / {}", status.hostname, status.username),
            ),
            (
                "Configuration file",
                self.cfg.manifest_path.value.display().to_string(),
            ),
            ("Hardware profile", status.profile.clone()),
            ("Kernel track", status.kernel_track.clone()),
            ("Persistence preset", status.persistence_preset.clone()),
            (
                "Design palette",
                format!(
                    "{} ({} · {})",
                    active_theme.name, active_theme.mode, active_theme.contrast
                ),
            ),
            (
                "Flake directory",
                self.cfg.flake_dir.value.display().to_string(),
            ),
        ];
        let details_rows: Vec<Div> = meta_rows
            .into_iter()
            .map(|(k, v)| {
                row(&t)
                    .items_start()
                    .child(
                        div()
                            .w(px(150.0))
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
                            .line_height(px(17.0))
                            .text_color(t.fg)
                            .child(v),
                    )
            })
            .collect();
        let device_details = div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(rows_card(&t, details_rows))
            .into_any_element();

        let edition_actions = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .child(
                btn(
                    "ov-origin",
                    if is_origin {
                        "Restore Origin defaults"
                    } else {
                        "Switch to Origin"
                    },
                    BtnVariant::Regular,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    let cfg = this.cfg.clone();
                    this.run_save(None, move || set_edition(&cfg, "origin", true), cx);
                })),
            )
            .when(is_origin, |d| {
                d.child(
                    btn(
                        "ov-standard",
                        "Switch to Standard",
                        BtnVariant::Flat,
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

        div()
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(status_view)
            .children(manifest_setup)
            .children(invalid_config)
            .child(changes_section)
            .child(glance_section)
            .child(quick_section)
            .child(self.details("device-info", "Device and configuration details", device_details, cx))
            .child(self.details("edition", "Change or reset edition", edition_actions, cx))
            .into_any_element()
    }
}

fn card_message(
    icon_name: &str,
    tone: BadgeTone,
    title: impl Into<gpui::SharedString>,
    detail: impl Into<gpui::SharedString>,
    t: &crate::theme::DesignTokens,
) -> AnyElement {
    rows_card(
        t,
        vec![row(t)
            .child(row_icon(icon_name, tone, t))
            .child(row_text(title, detail, t))],
    )
    .into_any_element()
}

fn card_error(error: String, t: &crate::theme::DesignTokens) -> AnyElement {
    rows_card(
        t,
        vec![row(t)
            .items_start()
            .child(row_icon("alert", BadgeTone::Err, t))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Unable to compare settings"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.fg_muted)
                            .child(error),
                    ),
            )],
    )
    .into_any_element()
}
