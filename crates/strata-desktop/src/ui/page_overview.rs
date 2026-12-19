//! System Overview (`overview`).

use super::design_system::{
    btn, callout, code_pill, empty_state, list_row, metric_tile, page_header, panel,
    section_header, split_two_col, BadgeTone, BtnVariant,
};
use super::state::ConfirmAction;
use super::StrataApp;
use crate::lifecycle::{get_manifest_diff, get_system_status, PendingState};
use crate::state::{initialize_origin_manifest, set_edition};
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
        let is_origin = status.edition == "origin";
        let edition_actions = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .child(
                btn(
                    "ov-origin",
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
            .when(is_origin, |d| {
                d.child(
                    btn(
                        "ov-standard",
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

        let (headline, guidance, action, target) = if !status.manifest_exists {
            ("Set up your system", "Create a configuration below to start tracking changes.", "Open configuration", "settings")
        } else if !status.manifest_valid {
            ("Check your configuration", "Fix the errors below before building a new version.", "Edit configuration", "settings")
        } else {
            match diff_res.as_ref().map(|d| d.pending_state) {
                Ok(PendingState::Synced) => ("Your settings are in sync", "Your saved settings match the active system.", "Explore packages", "packages"),
                Ok(PendingState::RebootRequired) => ("Restart to finish", "A new version is ready for your next boot. Save your work before restarting.", "View versions", "lifecycle"),
                Ok(PendingState::RebuildNeeded) => ("Changes are ready to review", "Check the changes below, then build a preview before switching.", "Review updates", "lifecycle"),
                Ok(PendingState::NoBaseline) => ("Set up your first build", "Build your saved configuration to establish a starting point.", "View build options", "lifecycle"),
                Err(_) => ("Unable to compare settings", "Check the configuration file and review the error below.", "Open configuration", "settings"),
            }
        };
        let hdr_actions = div()
            .flex()
            .flex_wrap()
            .gap(px(10.0))
            .child(
                btn("ov-health", "Run diagnostics", BtnVariant::Tonal, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.switch_to_page("diagnostics", cx);
                        this.trigger_async_diagnostics(false, false, false, None, cx);
                    }),
                ),
            )
            .child(
                btn(
                    "ov-rebuild",
                    action,
                    BtnVariant::Primary,
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.switch_to_page(target, cx);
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
            "DEVICE",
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
                        "Create Origin configuration",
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
                    ("Restart needed".into(), d.reason.clone(), BadgeTone::Warn)
                }
                PendingState::Synced => ("In sync".into(), d.reason.clone(), BadgeTone::Ok),
                PendingState::NoBaseline => ("First build".into(), "No active configuration to compare yet.".into(), BadgeTone::Info),
            },
            Err(e) => ("Unavailable".into(), e.clone(), BadgeTone::Err),
        };
        let s2_tile = metric_tile("CONFIGURATION", s2_val, s2_sub, s2_tone, &t);

        let s3_tile = metric_tile(
            "RUNNING VERSION",
            format!("Generation {}", super::design_system::generation_label(&status.current_generation)),
            format!(
                "{} · Snapshots: {}",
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
                        "View build options",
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
                    btn("ov-diff-bak", "Restore backup", BtnVariant::Danger, false, &t).on_click(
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
            Ok(d) if d.pending_state == PendingState::NoBaseline => "Saved configuration".into(),
            Ok(d) => format!("Comparing saved settings with {}", d.source.label()),
            Err(_) => format!("Target: {}", self.cfg.manifest_path.value.display()),
        };

        let diff_body: AnyElement = match &diff_res {
            Ok(diff) => match diff.pending_state {
                PendingState::NoBaseline => {
                    empty_state("No previous build", "After your first build, changes to your configuration will appear here.", &t)
                        .into_any_element()
                }
                PendingState::Synced => {
                    empty_state("No pending changes", "You can keep using this version.", &t).into_any_element()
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
                "Changes to review",
                Some(&baseline_sub),
                if has_diff_action {
                    Some(diff_btns.into_any_element())
                } else {
                    None
                },
                &t,
            ))
            .child(diff_body);

        // Right Column: System details + Quick Workflows
        let meta_rows = [
            (
                "Distribution",
                format!("{} {}", status.distro, status.version),
            ),
            (
                "Hostname / User",
                format!("{} / {}", status.hostname, status.username),
            ),
            ("Configuration file", self.cfg.manifest_path.value.display().to_string()),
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
                "System details",
                Some("Current settings and configuration paths"),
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
                "Quick links",
                None,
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
                            ("Profiles & features", "profiles"),
                            ("Persistence", "persistence"),
                            ("Themes", "themes"),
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
            .child(wf_panel)
            .child(self.details("device-info", "Device and configuration details", insp_panel, cx))
            .child(self.details("edition", "Change or reset edition", edition_actions, cx));

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(page_header(
                headline,
                guidance,
                Some(hdr_actions),
                &t,
            ))
            .child(pipeline)
            .when(
                !status.manifest_valid && !status.manifest_errors.is_empty(),
                |d| {
                    d.child(callout(
                        BadgeTone::Err,
                        "Configuration errors",
                        status.manifest_errors.join("; "),
                        None,
                        &t,
                    ))
                },
            )
            .child(split_two_col(
                left_panel.into_any_element(),
                right_col.into_any_element(),
            ))
            .into_any_element()
    }
}
